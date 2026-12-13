use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use glint_core::{
    AppAudioGroup, AudioDetailsSnapshot, AudioOutputEndpoint, AudioOutputShape, AudioSessionTarget,
    AudioSnapshot,
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Storage::Streams::{DataReader, InputStreamOptions};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapInterpolationModeFant, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE_ACTIVE,
    IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
    ISimpleAudioVolume, MMDeviceEnumerator, PKEY_AudioEndpoint_FormFactor, eCapture, eConsole,
    eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, CLSCTX_INPROC_SERVER, CoCreateInstance,
    CoTaskMemFree, STGM_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{GUID, HRESULT, Interface, PCWSTR, PWSTR};
#[path="audio/qq.rs"] mod qq;
#[path="audio/netease.rs"] mod netease;
#[path="audio/lyrics.rs"] mod lyrics;
#[path="audio/smtc.rs"] mod smtc;
pub use netease::restart_netease_with_debug_port;
pub use smtc::MediaQueryDiagnostics;

#[derive(Debug, Clone, Default)]
struct SmtcInfo {
    media: glint_core::music::MediaState,
    updated_at: Option<Instant>,
    has_session: bool,
    playing: bool,
    title: String,
    artist: String,
    source_app: String,
    source_aumid: String,
    cover_key: String,
    cover_w: u32,
    cover_h: u32,
    cover_bgra: Option<Arc<[u8]>>,
}

/// Native Windows Core Audio (WASAPI) + real WinRT SMTC media metadata + Microphone mute controller.
pub struct AudioBackend {
    qq:qq::QqPipe,
    netease:netease::NeteaseBridge,
    lyrics:lyrics::LyricLookup,
    need_lyrics:bool,
    selected:SmtcInfo,
    selected_qq:bool,
    selected_netease:bool,
    qq_lrc:(String,Vec<glint_core::music::LyricLine>),
    music_policy: Arc<Mutex<glint_core::music::MusicSettings>>,
    media_worker: smtc::Worker,
    track_key: String,
    track_since: Instant,
    fallback_pos_sec: f64,
    fallback_clock_at: Option<Instant>,
    smtc_raw_pos_seen: f64,
    smtc_has_live_timeline: bool,
    meter: Option<IAudioMeterInformation>,
    volume: Option<IAudioEndpointVolume>,
    mic_volume: Option<IAudioEndpointVolume>,
    output_name: String,
    smtc: Arc<Mutex<SmtcInfo>>,
    bands: [f32; 6],
    wave_time:f32,
}

impl AudioBackend {
    pub fn new() -> Self {
        let smtc = Arc::new(Mutex::new(SmtcInfo::default()));
        let music_policy=Arc::new(Mutex::new(glint_core::music::MusicSettings::default()));
        let media_worker=smtc::Worker::new(Arc::clone(&smtc),Arc::clone(&music_policy));
        let mut me = Self {
            qq:qq::QqPipe::new(),netease:netease::NeteaseBridge::new(),selected:SmtcInfo::default(),selected_qq:false,selected_netease:false,qq_lrc:Default::default(),
            lyrics:lyrics::LyricLookup::new(),need_lyrics:false,
            music_policy,media_worker,track_key:String::new(),track_since:Instant::now(),
            fallback_pos_sec: 0.0,
            fallback_clock_at: None,
            smtc_raw_pos_seen: 0.0,
            smtc_has_live_timeline: false,
            meter: None,
            volume: None,
            mic_volume: None,
            output_name: "默认音频输出".to_string(),
            smtc,
            bands: [0.0; 6],
            wave_time:0.0,
        };
        me.reconnect();
        me
    }

    pub fn reconnect(&mut self) {
        self.meter = None;
        self.volume = None;
        self.mic_volume = None;
        unsafe {
            let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return;
            };
            if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                self.meter = device
                    .Activate::<IAudioMeterInformation>(CLSCTX_ALL, None)
                    .ok();
                self.volume = device
                    .Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None)
                    .ok();
                if let Ok(store) = device.OpenPropertyStore(STGM_READ) {
                    if let Ok(prop) = store.GetValue(&PKEY_Device_FriendlyName) {
                        let s = prop.to_string();
                        if !s.trim().is_empty() {
                            self.output_name = s;
                        }
                    }
                }
            }
            if let Ok(mic) = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole) {
                self.mic_volume = mic.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok();
            }
        }
    }

    pub fn output_device_name(&self) -> &str {
        &self.output_name
    }

    pub fn sample(&mut self, dt_sec: f32) -> AudioSnapshot {
        let mut peak = 0.0_f32;
        if let Some(m) = self.meter.as_ref() {
            if let Ok(v) = unsafe { m.GetPeakValue() } {
                peak = v.clamp(0.0, 1.0);
            } else {
                self.reconnect();
            }
        }
        self.wave_time+=dt_sec.clamp(0.0,0.5);
        let sound_active=peak>0.012;
        // AudioWave fallback from MainWindow.Music: actual output peak modulates
        // six harmonics when no process-loopback spectrum is available.
        for (i,band) in self.bands.iter_mut().enumerate(){let harmonic=0.55+0.45*(self.wave_time*(3.2+i as f32*0.55)+i as f32*1.15).sin();*band=(peak*1.45*harmonic).clamp(0.0,1.0);}

        let smtc = self
            .smtc
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        let policy=self.music_policy.lock().map(|p|p.clone()).unwrap_or_default();
        let (mut smtc,native)=merge_qq(smtc,self.qq.snapshot(),&policy);
        if native {
            let key=format!("{}\0{}",policy.lyrics_directory,smtc.cover_key);
            if key!=self.qq_lrc.0{self.qq_lrc=(key,read_local_lyrics(&policy.lyrics_directory,&smtc.title,&smtc.artist));}
            if !self.qq_lrc.1.is_empty(){smtc.media.lyrics=self.qq_lrc.1.clone();}
        }
        let is_netease = !native && smtc.has_session && {
            let lo = smtc.source_aumid.to_ascii_lowercase();
            lo.contains("cloudmusic") || lo.contains("netease") || smtc.source_app.contains("网易云")
        };
        let ncm_snap = if is_netease { self.netease.snapshot() } else { None };
        self.selected_netease = ncm_snap.is_some();
        if let Some(ncm) = ncm_snap {
            smtc.playing = ncm.playing;
            smtc.media.position_sec = ncm.position_sec;
            smtc.media.duration_sec = ncm.duration_sec;
            smtc.media.playback_rate = ncm.playback_rate;
            smtc.media.can_seek = ncm.duration_sec > 0.0;
            smtc.media.can_repeat = true;
            smtc.media.can_shuffle = true;
            smtc.media.repeat = ncm.repeat;
            smtc.media.shuffle = ncm.shuffle;
            smtc.updated_at = Some(ncm.updated_at);
        }

        let raw_smtc_dur = smtc.media.duration_sec;
        let raw_smtc_pos = smtc.media.position_sec;
        self.lyrics.update(&mut smtc,self.need_lyrics);
        self.selected=smtc.clone();self.selected_qq=native;

        let mut media=smtc.media.clone();
        let now = Instant::now();
        media.sampled_at=Some(now);media.advancing=smtc.playing;
        if smtc.cover_key!=self.track_key {
            self.track_key=smtc.cover_key.clone();
            self.track_since=now;
            self.fallback_pos_sec=if self.selected_netease { media.position_sec } else { 0.0 };
            self.fallback_clock_at=Some(now);
            self.smtc_raw_pos_seen=raw_smtc_pos;
            self.smtc_has_live_timeline=self.selected_netease||(raw_smtc_dur>0.0&&raw_smtc_pos>0.05);
        } else if self.selected_netease||(raw_smtc_dur>0.0&&(raw_smtc_pos>0.05||(raw_smtc_pos-self.smtc_raw_pos_seen).abs()>0.05)) {
            self.smtc_has_live_timeline=true;
        }
        self.smtc_raw_pos_seen=raw_smtc_pos;
        media.track_age_sec=self.track_since.elapsed().as_secs_f32();
        let dt_clock=self.fallback_clock_at.replace(now).map(|t|now.saturating_duration_since(t).as_secs_f64()).unwrap_or(0.0).clamp(0.0,2.0);
        if self.smtc_has_live_timeline {
            if smtc.playing && media.duration_sec>0.0 {
                let rate = if media.playback_rate.is_finite() && media.playback_rate > 0.1 { media.playback_rate.clamp(0.25, 4.0) } else { 1.0 };
                media.position_sec=(media.position_sec+smtc.updated_at.map(|t|t.elapsed().as_secs_f64()).unwrap_or(0.0)*rate).min(media.duration_sec);
            }
            self.fallback_pos_sec=media.position_sec;
        } else if smtc.has_session {
            if smtc.playing {
                self.fallback_pos_sec+=dt_clock;
                if media.duration_sec>0.0 {
                    self.fallback_pos_sec=self.fallback_pos_sec.min(media.duration_sec);
                }
            }
            media.position_sec=self.fallback_pos_sec;
        }
        AudioSnapshot {
            media,
            sound_active,
            levels: self.bands,
            playing: smtc.playing,
            has_session: smtc.has_session,
            title: if !smtc.title.is_empty() {
                smtc.title
            } else if sound_active {
                "正在播放系统音频".to_string()
            } else {
                "暂无播放媒体".to_string()
            },
            artist: if !smtc.artist.is_empty() {
                smtc.artist
            } else {
                self.output_name.clone()
            },
            source_app: if !smtc.source_app.is_empty() {
                smtc.source_app
            } else {
                "系统媒体".to_string()
            },
            cover_w: smtc.cover_w,
            cover_h: smtc.cover_h,
            cover_bgra: smtc.cover_bgra,
        }
    }

    pub fn configure_music(&mut self,music:&glint_core::music::MusicSettings,need_lyrics:bool) {
        self.need_lyrics=need_lyrics;
        self.netease.set_enabled(music.netease_full_control);
        if let Ok(mut policy)=self.music_policy.lock() {
            if *policy!=*music{
                *policy=music.clone();self.media_worker.refresh_policy();
            }
        }
    }
    pub fn media_seek(&mut self,seconds:f64) {if seconds.is_finite(){self.dispatch_music_command(MusicCommand::Seek(seconds.max(0.0)));}}
    pub fn media_cycle_mode(&mut self) {self.dispatch_music_command(MusicCommand::CycleMode);}
    pub fn cycle_music_source(&mut self,forward:bool)->Option<String> {
        let info=self.selected.clone();let sources=info.media.sources;
        if sources.is_empty(){return None;}
        let mut policy=self.music_policy.lock().ok()?;
        let current=sources.iter().position(|s|s.id==info.source_aumid).unwrap_or(0);
        let next=if forward{(current+1)%sources.len()}else{(current+sources.len()-1)%sources.len()};
        policy.preferred_source=sources[next].id.clone();self.media_worker.refresh_policy();
        Some(policy.preferred_source.clone())
    }
    pub fn select_music_source(&mut self,id:&str) {
        if let Ok(mut policy)=self.music_policy.lock(){policy.preferred_source=id.to_string();}
        self.media_worker.refresh_policy();
    }

    pub fn get_volume(&mut self) -> (u8, bool) {
        if self.volume.is_none() {
            self.reconnect();
        }
        let Some(vol) = self.volume.as_ref() else {
            return (50, false);
        };
        unsafe {
            let scalar = vol.GetMasterVolumeLevelScalar().unwrap_or(0.5);
            let muted = vol.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            ((scalar * 100.0).round().clamp(0.0, 100.0) as u8, muted)
        }
    }

    pub fn set_volume(&mut self, percent: u8) {
        if self.volume.is_none() {
            self.reconnect();
        }
        if let Some(vol) = self.volume.as_ref() {
            let scalar = (percent.min(100) as f32) / 100.0;
            unsafe {
                let _ = vol.SetMasterVolumeLevelScalar(scalar, std::ptr::null());
                if percent > 0 {
                    let _ = vol.SetMute(false, std::ptr::null());
                }
            }
        }
    }

    pub fn toggle_mute(&mut self) -> bool {
        let (_, muted) = self.get_volume();
        if let Some(vol) = self.volume.as_ref() {
            unsafe {
                let _ = vol.SetMute(!muted, std::ptr::null());
            }
        }
        !muted
    }

    pub fn get_mic_muted(&self) -> (bool, bool) {
        let Some(mic) = self.mic_volume.as_ref() else {
            return (false, false);
        };
        let muted = unsafe { mic.GetMute().map(|b| b.as_bool()).unwrap_or(false) };
        (muted, true)
    }

    pub fn toggle_mic_mute(&mut self) -> bool {
        if self.mic_volume.is_none() {
            self.reconnect();
        }
        let Some(mic) = self.mic_volume.as_ref() else {
            return false;
        };
        unsafe {
            let cur = mic.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let _ = mic.SetMute(!cur, std::ptr::null());
            !cur
        }
    }

    pub fn media_play_pause(&mut self) {
        self.dispatch_music_command(MusicCommand::TogglePlayPause);
    }

    pub fn media_next(&mut self) {
        self.dispatch_music_command(MusicCommand::Next);
    }

    pub fn media_prev(&mut self) {
        self.dispatch_music_command(MusicCommand::Prev);
    }

    /// Brings the currently active music player window to the foreground (or wakes it from the system tray).
    pub fn open_active_player(&self) {
        let aumid = if !self.selected.source_aumid.is_empty() {
            self.selected.source_aumid.clone()
        } else if self.selected_qq {
            "QQMusic.exe".to_string()
        } else {
            return;
        };
        std::thread::Builder::new()
            .name("glint-open-music".into())
            .spawn(move || activate_music_player(&aumid))
            .ok();
    }

    pub fn media_query_diagnostics(&self)->MediaQueryDiagnostics {self.media_worker.diagnostics()}

    fn dispatch_music_command(&mut self, cmd: MusicCommand) {
        if !self.smtc_has_live_timeline {
            match cmd {
                MusicCommand::Prev | MusicCommand::Next => {
                    self.fallback_pos_sec = 0.0;
                    self.fallback_clock_at = Some(Instant::now());
                }
                MusicCommand::Seek(s) => {
                    self.fallback_pos_sec = s.max(0.0);
                    self.fallback_clock_at = Some(Instant::now());
                }
                _ => {}
            }
        }
        let policy=self.music_policy.lock().map(|p|p.clone()).unwrap_or_default();
        if self.selected_qq {if !policy.ignores("QQMusic.exe")&&(policy.preferred_source.is_empty()||policy.preferred_source.to_ascii_lowercase().contains("qqmusic")){let _=self.qq.send(cmd);}return;}
        if self.selected_netease && self.netease.is_connected() {
            if self.netease.send(cmd) {
                return;
            }
        }
        let target=self.smtc.lock().ok().map(|g|g.source_aumid.clone()).filter(|s|!s.is_empty());
        if let Some(target)=target {self.media_worker.command(target,cmd,policy);}
    }

    /// Enumerates all active WASAPI render endpoints and per-application audio sessions
    /// (BrimDeck `ReadAudioDetailsNow` parity: never touches master volume or capture streams).
    pub fn list_audio_details(&self) -> AudioDetailsSnapshot {
        unsafe {
            let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return AudioDetailsSnapshot::default();
            };

            let default_id = enumerator
                .GetDefaultAudioEndpoint(eRender, eMultimedia)
                .or_else(|_| enumerator.GetDefaultAudioEndpoint(eRender, eConsole))
                .ok()
                .and_then(|d| device_id_string(&d))
                .unwrap_or_default();

            let Ok(collection) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) else {
                return AudioDetailsSnapshot::default();
            };
            let count = collection.GetCount().unwrap_or(0);
            let mut outputs = Vec::with_capacity(count as usize);

            struct RawSession {
                target: AudioSessionTarget,
                app_id: String,
                name: String,
                output_name: String,
                volume: f32,
                muted: bool,
                active: bool,
            }
            let mut raw_sessions = Vec::new();
            let mut pid_name_cache: HashMap<u32, (String, String)> = HashMap::new();

            for i in 0..count {
                let Ok(device) = collection.Item(i) else {
                    continue;
                };
                let Some(dev_id) = device_id_string(&device) else {
                    continue;
                };
                let name = device_friendly_name(&device).unwrap_or_else(|| "音频设备".to_string());
                let shape = device_output_shape(&device, &name);
                let is_default = !default_id.is_empty() && dev_id == default_id;
                outputs.push(AudioOutputEndpoint {
                    id: dev_id.clone(),
                    name: name.clone(),
                    shape,
                    is_default,
                });

                // Per-app sessions on this render endpoint
                if let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)
                    && let Ok(se) = mgr.GetSessionEnumerator()
                {
                    let scount = se.GetCount().unwrap_or(0);
                    for si in 0..scount {
                        let Ok(ctrl) = se.GetSession(si) else {
                            continue;
                        };
                        let Ok(state) = ctrl.GetState() else {
                            continue;
                        };
                        if state == AudioSessionStateExpired {
                            continue;
                        }
                        let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                            continue;
                        };
                        let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() else {
                            continue;
                        };
                        let Ok(inst_pw) = ctrl2.GetSessionInstanceIdentifier() else {
                            continue;
                        };
                        let inst_id = pwstr_to_string_and_free(inst_pw);
                        if inst_id.is_empty() {
                            continue;
                        }

                        let (app_id, app_name) = if ctrl2.IsSystemSoundsSession() == S_OK {
                            ("system".to_string(), "系统声音".to_string())
                        } else {
                            let pid = ctrl2.GetProcessId().unwrap_or(0);
                            if let Some((aid, aname)) = pid_name_cache.get(&pid) {
                                (aid.clone(), aname.clone())
                            } else {
                                let (aid, aname) = resolve_process_app_identity(pid);
                                pid_name_cache.insert(pid, (aid.clone(), aname.clone()));
                                (aid, aname)
                            }
                        };
                        if app_name.eq_ignore_ascii_case("audiodg") {
                            continue;
                        }

                        let vol = simple.GetMasterVolume().unwrap_or(1.0).clamp(0.0, 1.0);
                        let muted = simple.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                        raw_sessions.push(RawSession {
                            target: AudioSessionTarget {
                                device_id: dev_id.clone(),
                                session_id: inst_id,
                            },
                            app_id,
                            name: app_name,
                            output_name: name.clone(),
                            volume: vol,
                            muted,
                            active: state == AudioSessionStateActive,
                        });
                    }
                }
            }

            // Group sessions by (app_id, device_id), matching BrimDeck `AudioMixer.Groups`.
            let mut order: Vec<String> = Vec::new();
            let mut grouped: HashMap<String, Vec<RawSession>> = HashMap::new();
            for s in raw_sessions {
                let key = format!("{}|{}", s.app_id, s.target.device_id);
                if !grouped.contains_key(&key) {
                    order.push(key.clone());
                }
                grouped.entry(key).or_default().push(s);
            }

            let mut apps: Vec<AppAudioGroup> = Vec::with_capacity(order.len());
            for key in order {
                if let Some(items) = grouped.remove(&key)
                    && let Some(first) = items.first()
                {
                    let active = items.iter().any(|x| x.active);
                    let muted = items.iter().all(|x| x.muted);
                    let min_v = items.iter().map(|x| x.volume).fold(1.0_f32, f32::min);
                    let max_v = items.iter().map(|x| x.volume).fold(0.0_f32, f32::max);
                    let mixed = (max_v - min_v) > 0.02;
                    let volume = items
                        .iter()
                        .find(|x| x.active)
                        .map(|x| x.volume)
                        .unwrap_or(first.volume);
                    apps.push(AppAudioGroup {
                        key,
                        name: first.name.clone(),
                        output_name: first.output_name.clone(),
                        volume,
                        muted,
                        mixed,
                        active,
                        targets: items.into_iter().map(|x| x.target).collect(),
                    });
                }
            }

            // Keep system sounds first (matching BrimDeck screenshot), then active apps, then inactive apps.
            apps.sort_by(|a, b| {
                let a_sys = a.key.starts_with("system|");
                let b_sys = b.key.starts_with("system|");
                b_sys
                    .cmp(&a_sys)
                    .then_with(|| b.active.cmp(&a.active))
                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            });

            AudioDetailsSnapshot {
                available: true,
                outputs,
                apps,
            }
        }
    }

    /// Switches Windows default playback endpoint (`eConsole` + `eMultimedia`) via COM `IPolicyConfig`.
    pub fn set_default_output(&mut self, device_id: &str) -> bool {
        if device_id.is_empty() {
            return false;
        }
        let ok = set_default_endpoint_policy(device_id);
        if ok {
            self.reconnect();
        }
        ok
    }

    /// Adjusts an application's `ISimpleAudioVolume` level without changing master system volume.
    pub fn set_app_volume(&self, targets: &[AudioSessionTarget], level: f32) -> bool {
        apply_app_session_change(targets, Some(level.clamp(0.0, 1.0)), None)
    }

    /// Toggles an application's `ISimpleAudioVolume` mute state without changing master system volume.
    pub fn set_app_mute(&self, targets: &[AudioSessionTarget], muted: bool) -> bool {
        apply_app_session_change(targets, None, Some(muted))
    }
}

fn pwstr_to_string_and_free(pw: PWSTR) -> String {
    if pw.0.is_null() {
        return String::new();
    }
    unsafe {
        let s = pw.to_string().unwrap_or_default();
        CoTaskMemFree(Some(pw.0 as *const std::ffi::c_void));
        s
    }
}

fn device_id_string(device: &IMMDevice) -> Option<String> {
    let pw = unsafe { device.GetId().ok()? };
    let s = pwstr_to_string_and_free(pw);
    (!s.is_empty()).then_some(s)
}

fn device_friendly_name(device: &IMMDevice) -> Option<String> {
    unsafe {
        let store = device.OpenPropertyStore(STGM_READ).ok()?;
        let prop = store.GetValue(&PKEY_Device_FriendlyName).ok()?;
        let s = prop.to_string();
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_string())
    }
}

fn device_output_shape(device: &IMMDevice, name: &str) -> AudioOutputShape {
    let lower = name.to_ascii_lowercase();
    let form_factor: Option<u32> = unsafe {
        device
            .OpenPropertyStore(STGM_READ)
            .ok()
            .and_then(|store| store.GetValue(&PKEY_AudioEndpoint_FormFactor).ok())
            .and_then(|prop| u32::try_from(&prop).ok())
    };
    let is_bt = lower.contains("bluetooth")
        || lower.contains("hands-free")
        || lower.contains("a2dp")
        || lower.contains("wh-")
        || lower.contains("wf-")
        || lower.contains("airpods")
        || lower.contains("buds")
        || name.contains("蓝牙");
    match form_factor {
        Some(9) => AudioOutputShape::Display, // DigitalAudioDisplayDevice (HDMI/DP)
        Some(3 | 5) => {
            if lower.contains("buds") || lower.contains("airpods") || lower.contains("wf-") {
                AudioOutputShape::Earbuds
            } else if is_bt {
                AudioOutputShape::BluetoothHeadphones
            } else {
                AudioOutputShape::Headphones
            }
        }
        _ => {
            if lower.contains("nvidia high definition")
                || lower.contains("amd high definition")
                || lower.contains("intel(r) display")
                || lower.contains("hdmi")
                || lower.contains("displayport")
                || lower.contains("monitor")
            {
                AudioOutputShape::Display
            } else if is_bt {
                AudioOutputShape::BluetoothHeadphones
            } else if lower.contains("headphone")
                || lower.contains("headset")
                || name.contains("耳机")
            {
                AudioOutputShape::Headphones
            } else {
                AudioOutputShape::Speaker
            }
        }
    }
}

fn resolve_process_app_identity(pid: u32) -> (String, String) {
    if pid == 0 {
        return ("system".to_string(), "系统声音".to_string());
    }
    let path = unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return (format!("pid:{pid}"), format!("应用 ({pid})"));
        };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if ok && len > 0 {
            String::from_utf16_lossy(&buf[..len as usize])
        } else {
            String::new()
        }
    };
    if path.is_empty() {
        return (format!("pid:{pid}"), format!("应用 ({pid})"));
    }
    let stem = std::path::Path::new(&path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("App");
    let display = friendly_process_name(stem);
    (path.to_ascii_lowercase(), display)
}

fn friendly_process_name(stem: &str) -> String {
    match stem.to_ascii_lowercase().as_str() {
        "chrome" => "Google Chrome".to_string(),
        "msedge" => "Microsoft Edge".to_string(),
        "firefox" => "Firefox".to_string(),
        "brave" => "Brave".to_string(),
        "cloudmusic" => "网易云音乐".to_string(),
        "qqmusic" => "QQ 音乐".to_string(),
        "kugou" => "酷狗音乐".to_string(),
        "kuwo" => "酷我音乐".to_string(),
        "spotify" => "Spotify".to_string(),
        "applemusic" => "Apple Music".to_string(),
        "wechat" | "weixin" => "微信".to_string(),
        "qq" => "QQ".to_string(),
        "discord" => "Discord".to_string(),
        "steam" | "steamwebhelper" => "Steam".to_string(),
        "code" => "Visual Studio Code".to_string(),
        "antigravity" => "Antigravity".to_string(),
        "bilibili" => "哔哩哔哩".to_string(),
        "potplayermini64" | "potplayermini" => "PotPlayer".to_string(),
        "vlc" => "VLC".to_string(),
        "obs64" | "obs32" => "OBS Studio".to_string(),
        "feishu" | "lark" => "飞书".to_string(),
        "dingtalk" => "钉钉".to_string(),
        "wemeetapp" => "腾讯会议".to_string(),
        _ => {
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => "应用".to_string(),
            }
        }
    }
}

fn apply_app_session_change(
    targets: &[AudioSessionTarget],
    level: Option<f32>,
    muted: Option<bool>,
) -> bool {
    if targets.is_empty() {
        return false;
    }
    unsafe {
        let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return false;
        };
        let mut by_device: HashMap<&str, Vec<&str>> = HashMap::new();
        for t in targets {
            by_device
                .entry(t.device_id.as_str())
                .or_default()
                .push(t.session_id.as_str());
        }
        let mut changed = false;
        for (dev_id, session_ids) in by_device {
            let mut wide: Vec<u16> = dev_id.encode_utf16().collect();
            wide.push(0);
            let Ok(device) = enumerator.GetDevice(PCWSTR(wide.as_ptr())) else {
                continue;
            };
            let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(se) = mgr.GetSessionEnumerator() else {
                continue;
            };
            let scount = se.GetCount().unwrap_or(0);
            for si in 0..scount {
                let Ok(ctrl) = se.GetSession(si) else {
                    continue;
                };
                if ctrl.GetState().ok() == Some(AudioSessionStateExpired) {
                    continue;
                }
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let Ok(inst_pw) = ctrl2.GetSessionInstanceIdentifier() else {
                    continue;
                };
                let inst = pwstr_to_string_and_free(inst_pw);
                if !session_ids.iter().any(|&s| s == inst) {
                    continue;
                }
                if let Ok(simple) = ctrl.cast::<ISimpleAudioVolume>() {
                    if let Some(v) = level
                        && simple.SetMasterVolume(v.clamp(0.0, 1.0), std::ptr::null()).is_ok()
                    {
                        changed = true;
                    }
                    if let Some(m) = muted
                        && simple.SetMute(m, std::ptr::null()).is_ok()
                    {
                        changed = true;
                    }
                }
            }
        }
        changed
    }
}

/// Calls undocumented Windows `IPolicyConfig::SetDefaultEndpoint` (vtable slot 13)
/// for `eConsole (0)` and `eMultimedia (1)` — exact same COM object Windows Sound Settings uses.
fn set_default_endpoint_policy(device_id: &str) -> bool {
    const CLSID_POLICY_CONFIG_CLIENT: GUID =
        GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_IPOLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoCreateInstance(
            rclsid: *const GUID,
            punkouter: *mut std::ffi::c_void,
            dwclscontext: u32,
            riid: *const GUID,
            ppv: *mut *mut std::ffi::c_void,
        ) -> HRESULT;
    }

    let mut wide: Vec<u16> = device_id.encode_utf16().collect();
    wide.push(0);

    unsafe {
        let mut raw: *mut std::ffi::c_void = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_POLICY_CONFIG_CLIENT,
            std::ptr::null_mut(),
            CLSCTX_ALL.0,
            &IID_IPOLICY_CONFIG,
            &mut raw,
        );
        if hr.is_err() || raw.is_null() {
            return false;
        }
        let vtbl = *(raw as *const *const *const std::ffi::c_void);
        let set_default: unsafe extern "system" fn(
            *mut std::ffi::c_void,
            PCWSTR,
            i32,
        ) -> HRESULT = std::mem::transmute(*vtbl.add(13));
        let release: unsafe extern "system" fn(*mut std::ffi::c_void) -> u32 =
            std::mem::transmute(*vtbl.add(2));

        let hr0 = set_default(raw, PCWSTR(wide.as_ptr()), 0); // eConsole
        let hr1 = set_default(raw, PCWSTR(wide.as_ptr()), 1); // eMultimedia
        release(raw);
        hr0.is_ok() && hr1.is_ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum MusicCommand {
    TogglePlayPause,
    Next,
    Prev,
    Seek(f64),
    CycleMode,
}

/// Exact BrimDeck `MediaAppTarget.NotMusic` blocklist plus explicit browser executables:
/// only dedicated music players may appear on the Music card / lyrics / transport controls.
/// Browsers and video/streaming apps are strictly excluded even if they report `MediaPlaybackType::Music`.
const NOT_MUSIC_KEYWORDS: &[&str] = &[
    "chrome",
    "chromium",
    "msedge",
    "microsoft edge",
    "firefox",
    "brave",
    "vivaldi",
    "opera",
    "browser",
    "浏览器",
    "360se",
    "360chrome",
    "sogouexplorer",
    "iexplore",
    "maxthon",
    "liebao",
    "quark",
    "夸克",
    "librewolf",
    "waterfox",
    "thorium",
    "thebrowsercompany",
    "qqbrowser",
    "ucbrowser",
    "arc.exe",
    "zen.exe",
    // Known Firefox Win32 hashed AUMIDs (64-bit, 32-bit, Nightly, Developer Edition)
    "308046b0af4a39cb",
    "e7cf176e110c211b",
    "6f193ccc56814779",
    "a8c765c0edb633c1",
    "video",
    "视频",
    "影音",
    "movies",
    "qiyi",
    "爱奇艺",
    "bilibili",
    "哔哩",
    "youku",
    "优酷",
    "qqlive",
    "mgtv",
    "芒果",
    "netflix",
    "disney",
    "douyin",
    "抖音",
    "kuaishou",
    "快手",
    "twitch",
    "vlc",
    "potplayer",
    "mpc-hc",
    "mpc-be",
    "mpv",
    "kmplayer",
    "gomplayer",
];

/// Port of BrimDeck `MediaAppTarget.PlaysMusic(appId, name)`: rejects browsers and video/streaming apps.
pub fn is_music_player(app_id: &str, display_name: &str) -> bool {
    let text = format!("{app_id}\n{display_name}").to_lowercase();
    !NOT_MUSIC_KEYWORDS.iter().any(|kw| text.contains(kw))
}

/// Port of BrimDeck `MediaPlaybackSelection.IsMusic`: rejects both `MediaPlaybackType::Video` and non-music apps.
pub fn is_music_session(app_id: &str, display_name: &str, is_video: bool) -> bool {
    !is_video && is_music_player(app_id, display_name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MusicCandidate {
    aumid: String,
    playing: bool,
    paused_or_opened: bool,
}

/// Port of BrimDeck `MediaPlaybackSelection.Choose` + `MediaPlaybackStack`:
/// prioritizes actively playing music apps (letting a newly playing music app supersede a previously
/// paused one), keeps the previously displayed music app sticky while paused, and ignores all browsers/streams.
fn select_music_session_index(
    candidates: &[MusicCandidate],
    system_current_aumid: Option<&str>,
    prev_aumid: Option<&str>,
) -> Option<usize> {
    if candidates.is_empty() {
        return None;
    }
    let eq_id = |a: &str, b: &str| !a.is_empty() && a.eq_ignore_ascii_case(b);

    // 1. Playing music session that is also Windows' current session
    if let Some(cur) = system_current_aumid {
        if let Some(idx) = candidates
            .iter()
            .position(|c| c.playing && eq_id(&c.aumid, cur))
        {
            return Some(idx);
        }
    }
    // 2. Newly playing music session supersedes a previously displayed session
    if let Some(prev) = prev_aumid.filter(|s| !s.is_empty()) {
        if let Some(idx) = candidates
            .iter()
            .position(|c| c.playing && !eq_id(&c.aumid, prev))
        {
            return Some(idx);
        }
    }
    // 3. Any playing music session
    if let Some(idx) = candidates.iter().position(|c| c.playing) {
        return Some(idx);
    }
    // 4. Previously shown music session stays sticky when paused/opened
    if let Some(prev) = prev_aumid.filter(|s| !s.is_empty()) {
        if let Some(idx) = candidates
            .iter()
            .position(|c| c.paused_or_opened && eq_id(&c.aumid, prev))
        {
            return Some(idx);
        }
    }
    // 5. Paused/opened music session that matches Windows' current session
    if let Some(cur) = system_current_aumid {
        if let Some(idx) = candidates
            .iter()
            .position(|c| c.paused_or_opened && eq_id(&c.aumid, cur))
        {
            return Some(idx);
        }
    }
    // 6. Any paused/opened music session, else first non-closed music session
    candidates
        .iter()
        .position(|c| c.paused_or_opened)
        .or(Some(0))
}

fn merge_qq(mut smtc:SmtcInfo,qq:Option<SmtcInfo>,policy:&glint_core::music::MusicSettings)->(SmtcInfo,bool) {
    let Some(mut qq)=qq.filter(|_|!policy.ignores("QQMusic.exe"))else{return (smtc,false);};
    let is_qq=|id:&str|id.to_ascii_lowercase().contains("qqmusic");
    let mut sources=smtc.media.sources.clone();
    sources.retain(|s|!is_qq(&s.id));sources.push(glint_core::music::MediaSource{id:qq.source_aumid.clone(),name:qq.source_app.clone(),playing:qq.playing});
    let use_native=if !policy.preferred_source.is_empty(){is_qq(&policy.preferred_source)}else{
        is_qq(&smtc.source_aumid)||(qq.playing&&!smtc.playing)||!smtc.has_session
    };
    if use_native {
        if qq.title==smtc.title&&qq.artist==smtc.artist&&is_qq(&smtc.source_aumid){
            qq.cover_w=smtc.cover_w;qq.cover_h=smtc.cover_h;qq.cover_bgra=smtc.cover_bgra;
            if qq.media.lyrics.is_empty(){qq.media.lyrics=smtc.media.lyrics;}
        }
        qq.media.sources=sources;(qq,true)
    }else{smtc.media.sources=sources;(smtc,false)}
}

/// Sends play/pause/next/prev directly to the chosen music-only SMTC session (never hijacking a
/// background browser video tab). Returns `true` if a music session accepted the command.
fn send_smtc_music_command(session: &GlobalSystemMediaTransportControlsSession, cmd: MusicCommand, stop:&std::sync::atomic::AtomicBool) -> bool {
    let res = match cmd {
        MusicCommand::TogglePlayPause => {
            let pb = session.GetPlaybackInfo().ok();
            let controls = pb.as_ref().and_then(|p| p.Controls().ok());
            let toggle_ok = controls
                .as_ref()
                .and_then(|c| c.IsPlayPauseToggleEnabled().ok())
                .unwrap_or(true);
            if toggle_ok {
                session.TryTogglePlayPauseAsync().and_then(|op| smtc::wait_async(op,stop))
            } else if pb
                .as_ref()
                .and_then(|p| p.PlaybackStatus().ok())
                == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
            {
                session.TryPauseAsync().and_then(|op| smtc::wait_async(op,stop))
            } else {
                session.TryPlayAsync().and_then(|op| smtc::wait_async(op,stop))
            }
        }
        MusicCommand::Next => session.TrySkipNextAsync().and_then(|op| smtc::wait_async(op,stop)),
        MusicCommand::Prev => session.TrySkipPreviousAsync().and_then(|op| smtc::wait_async(op,stop)),
        MusicCommand::Seek(seconds)=> {
            let start=session.GetTimelineProperties().ok().and_then(|t|t.StartTime().ok()).map(|t|t.Duration).unwrap_or(0);
            session.TryChangePlaybackPositionAsync(start.saturating_add((seconds*10_000_000.0) as i64)).and_then(|op|smtc::wait_async(op,stop))
        },
        MusicCommand::CycleMode=>{
            use windows::Media::MediaPlaybackAutoRepeatMode as Mode;
            let Ok(pb)=session.GetPlaybackInfo()else{return false;};
            let Ok(controls)=pb.Controls()else{return false;};
            let repeat=pb.AutoRepeatMode().ok().and_then(|r|r.Value().ok()).unwrap_or(Mode::None);
            let shuffle=pb.IsShuffleActive().ok().and_then(|v|v.Value().ok()).unwrap_or(false);
            let can_repeat=controls.IsRepeatEnabled().unwrap_or(false);let can_shuffle=controls.IsShuffleEnabled().unwrap_or(false);
            if !can_repeat&&!can_shuffle{return false;}
            if shuffle {session.TryChangeShuffleActiveAsync(false).and_then(|op|smtc::wait_async(op,stop))}
            else if can_repeat&&repeat==Mode::None{session.TryChangeAutoRepeatModeAsync(Mode::List).and_then(|op|smtc::wait_async(op,stop))}
            else if can_repeat&&repeat==Mode::List{session.TryChangeAutoRepeatModeAsync(Mode::Track).and_then(|op|smtc::wait_async(op,stop))}
            else {
                if can_repeat{let _=session.TryChangeAutoRepeatModeAsync(Mode::None).and_then(|op|smtc::wait_async(op,stop));}
                if can_shuffle{session.TryChangeShuffleActiveAsync(true).and_then(|op|smtc::wait_async(op,stop))}else{Ok(true)}
            }
        },
    };
    res.unwrap_or(false)
}


/// The list is snapshotted before entering the modal menu: a background session reorder
/// cannot make a click select a different player. Empty ID restores automatic selection.
pub fn show_music_sources(owner:windows::Win32::Foundation::HWND,sources:&[glint_core::music::MediaSource],preferred:&str,english:bool)->Option<String> {
    use windows::Win32::UI::WindowsAndMessaging::{CreatePopupMenu,AppendMenuW,DestroyMenu,GetCursorPos,TrackPopupMenu,MF_STRING,MF_CHECKED,MF_SEPARATOR,TPM_RETURNCMD,TPM_RIGHTALIGN,TPM_TOPALIGN};
    unsafe {
        let menu=CreatePopupMenu().ok()?;
        let labels=std::iter::once((String::new(),if english{"Automatic".to_string()}else{"自动选择".to_string()}))
            .chain(sources.iter().take(64).map(|s|(s.id.clone(),format!("{}{}",s.name,if s.playing{if english{" · Playing"}else{" · 正在播放"}}else{""})))).collect::<Vec<_>>();
        for (i,(id,label)) in labels.iter().enumerate(){
            if i==1{let _=AppendMenuW(menu,MF_SEPARATOR,0,PCWSTR::null());}
            let text=label.replace('&',"&&").encode_utf16().chain(Some(0)).collect::<Vec<_>>();
            let flags=if id.eq_ignore_ascii_case(preferred){MF_STRING|MF_CHECKED}else{MF_STRING};
            let _=AppendMenuW(menu,flags,i+1,PCWSTR(text.as_ptr()));
        }
        let mut point=windows::Win32::Foundation::POINT::default();let _=GetCursorPos(&mut point);
        let cmd=TrackPopupMenu(menu,TPM_RETURNCMD|TPM_RIGHTALIGN|TPM_TOPALIGN,point.x,point.y,0,owner,None).0;
        let _=DestroyMenu(menu);
        labels.get((cmd as usize).checked_sub(1)?).map(|v|v.0.clone())
    }
}
fn read_local_lyrics(directory:&str,title:&str,artist:&str)->Vec<glint_core::music::LyricLine> {
    if directory.trim().is_empty(){return Vec::new();}
    let safe=|s:&str|s.chars().filter(|c|!"<>:\"/\\|?*".contains(*c)&&!c.is_control()).take(180).collect::<String>();
    let dir=std::path::Path::new(directory);let title=safe(title);let artist=safe(artist);
    if title.is_empty(){return Vec::new();}
    for name in [format!("{artist} - {title}.lrc"),format!("{title}.lrc")] {
        let p=dir.join(name);if std::fs::metadata(&p).map(|m|m.len()>2_000_000).unwrap_or(true){continue;}
        if let Ok(text)=std::fs::read_to_string(p){return glint_core::music::parse_lrc(&text);}
    }
    Vec::new()
}

fn decode_smtc_thumbnail(
    thumb_ref: &windows::Storage::Streams::IRandomAccessStreamReference,
    stop:&std::sync::atomic::AtomicBool,
) -> Option<(u32, u32, Option<Arc<[u8]>>)> {
    let stream = smtc::wait_async(thumb_ref.OpenReadAsync().ok()?,stop).ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 4 * 1024 * 1024 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream).ok()?;
    let _ = reader.SetInputStreamOptions(InputStreamOptions::ReadAhead);
    let loaded = smtc::wait_async(reader.LoadAsync(size as u32).ok()?.cast::<windows::Foundation::IAsyncOperation<u32>>().ok()?,stop).ok()?;
    if loaded == 0 {
        return None;
    }
    let mut raw = vec![0u8; loaded as usize];
    reader.ReadBytes(&mut raw).ok()?;
    decode_image_bytes_to_pbgra(&raw, 96)
}

/// Decodes PNG/JPEG/BMP/WebP bytes via Windows Imaging Component (WIC) into scaled premultiplied BGRA.
fn decode_image_bytes_to_pbgra(bytes: &[u8], max_side: u32) -> Option<(u32, u32, Option<Arc<[u8]>>)> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let wic_stream = factory.CreateStream().ok()?;
        wic_stream.InitializeFromMemory(bytes).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&wic_stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let scale = (max_side as f32 / w.max(h) as f32).min(1.0);
        let dw = ((w as f32 * scale).round() as u32).max(1);
        let dh = ((h as f32 * scale).round() as u32).max(1);

        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(&frame, dw, dh, WICBitmapInterpolationModeFant)
            .ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(
                &scaler,
                &GUID_WICPixelFormat32bppPBGRA,
                windows::Win32::Graphics::Imaging::WICBitmapDitherTypeNone,
                None,
                0.0,
                windows::Win32::Graphics::Imaging::WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let stride = dw * 4;
        let mut pixels = vec![0u8; (stride * dh) as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut pixels).ok()?;
        Some((dw, dh, Some(pixels.into())))
    }
}

fn clean_app_name(aumid: &str) -> String {
    let lower_full = aumid.to_ascii_lowercase();
    if lower_full.contains("cloudmusic") || lower_full.contains("netease") {
        return "网易云音乐".to_string();
    }
    if lower_full.contains("qqmusic") {
        return "QQ 音乐".to_string();
    }
    if lower_full.contains("kugou") {
        return "酷狗音乐".to_string();
    }
    if lower_full.contains("kuwo") {
        return "酷我音乐".to_string();
    }
    if lower_full.contains("sodamusic") || lower_full.contains("qishui") {
        return "汽水音乐".to_string();
    }
    if lower_full.contains("spotify") {
        return "Spotify".to_string();
    }
    if lower_full.contains("applemusic") || lower_full.contains("itunes") {
        return "Apple Music".to_string();
    }
    if lower_full == "bronekox.quemusic" {
        return "QueMusic".to_string();
    }
    if lower_full.contains("lx-music") || lower_full.contains("lxmusic") {
        return "洛雪音乐".to_string();
    }
    if lower_full.contains("yesplaymusic") {
        return "YesPlayMusic".to_string();
    }
    if lower_full.contains("msedge") {
        return "Microsoft Edge".to_string();
    }
    if lower_full.contains("chrome") {
        return "Google Chrome".to_string();
    }
    if lower_full.contains("qiyi") {
        return "爱奇艺".to_string();
    }
    let s = aumid.rsplit(['\\', '/']).next().unwrap_or(aumid);
    let s = s.split('!').next().unwrap_or(s);
    let s = s
        .strip_suffix(".exe")
        .or_else(|| s.strip_suffix(".EXE"))
        .unwrap_or(s);
    s.chars().take(18).collect()
}

fn activate_music_player(aumid: &str) {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
        SW_RESTORE, SW_SHOW, SetForegroundWindow, ShowWindow,
    };

    let trimmed = aumid.trim();
    if trimmed.is_empty() {
        return;
    }
    // UWP / Microsoft Store app (e.g. Apple Music): launch via shell:AppsFolder\<AUMID>
    if trimmed.contains('!') {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("shell:AppsFolder\\{trimmed}"))
            .spawn();
        return;
    }

    let target_exe = trimmed
        .rsplit(['\\', '/'])
        .next()
        .unwrap_or(trimmed)
        .to_ascii_lowercase();

    // 1. Collect PIDs + executable path for matching running processes
    let mut pids: Vec<u32> = Vec::new();
    let mut exe_path: Option<std::path::PathBuf> = None;
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut entry).is_ok() {
                loop {
                    let len = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_ascii_lowercase();
                    if name == target_exe
                        || name.strip_suffix(".exe") == Some(target_exe.trim_end_matches(".exe"))
                    {
                        pids.push(entry.th32ProcessID);
                        if exe_path.is_none() {
                            if let Ok(h) = OpenProcess(
                                PROCESS_QUERY_LIMITED_INFORMATION,
                                false,
                                entry.th32ProcessID,
                            ) {
                                let mut buf = [0u16; 1024];
                                let mut sz = buf.len() as u32;
                                if QueryFullProcessImageNameW(
                                    h,
                                    PROCESS_NAME_WIN32,
                                    PWSTR(buf.as_mut_ptr()),
                                    &mut sz,
                                )
                                .is_ok()
                                {
                                    let p = std::path::PathBuf::from(String::from_utf16_lossy(
                                        &buf[..sz as usize],
                                    ));
                                    if p.is_file() {
                                        exe_path = Some(p);
                                    }
                                }
                                let _ = CloseHandle(h);
                            }
                        }
                    }
                    if Process32NextW(snap, &mut entry).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
    }

    // 2. Try restoring an existing visible/minimized top-level window first
    if !pids.is_empty() {
        struct SearchCtx<'a> {
            pids: &'a [u32],
            found: Option<HWND>,
        }
        unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = unsafe { &mut *(lparam.0 as *mut SearchCtx<'_>) };
            let mut pid = 0u32;
            unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
            if ctx.pids.contains(&pid)
                && unsafe { IsWindowVisible(hwnd).as_bool() }
                && unsafe { GetWindowTextLengthW(hwnd) } > 0
            {
                ctx.found = Some(hwnd);
                return BOOL(0);
            }
            BOOL(1)
        }
        let mut ctx = SearchCtx {
            pids: &pids,
            found: None,
        };
        unsafe {
            let _ = EnumWindows(Some(enum_cb), LPARAM((&mut ctx as *mut SearchCtx<'_>) as isize));
        }
        if let Some(hwnd) = ctx.found {
            unsafe {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                } else {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
                let _ = SetForegroundWindow(hwnd);
            }
            return;
        }
    }

    // 3. Player is minimized to system tray (no visible window, e.g. NetEase / QQ Music):
    // re-launching its own exe triggers its single-instance handler to pop its window out of tray.
    if let Some(path) = exe_path {
        let _ = std::process::Command::new(path).spawn();
    } else if std::path::Path::new(trimmed).is_file() {
        let _ = std::process::Command::new(trimmed).spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn native_qq_does_not_replace_a_fixed_missing_player_and_deduplicates_sources(){
        let mut policy=glint_core::music::MusicSettings::default();policy.preferred_source="Spotify.exe".into();
        let q=SmtcInfo{has_session:true,playing:true,source_aumid:"QQMusic.exe".into(),title:"Song".into(),..Default::default()};
        let (missing,native)=merge_qq(SmtcInfo::default(),Some(q.clone()),&policy);assert!(!native);assert!(!missing.has_session);assert_eq!(missing.media.sources.len(),1);
        policy.preferred_source="QQMusic.exe".into();let (selected,native)=merge_qq(SmtcInfo::default(),Some(q.clone()),&policy);assert!(native&&selected.has_session);
        policy.ignored_apps.push("C:\\QQ\\QQMusic.exe".into());let (ignored,native)=merge_qq(SmtcInfo::default(),Some(q),&policy);assert!(!native&&!ignored.has_session);
    }

    #[test]
    fn music_filter_rejects_browsers_video_players_and_video_playback_type() {
        for (app_id, name) in [
            ("MSEdge", "Microsoft Edge"),
            ("chrome.exe", "Google Chrome"),
            ("308046B0AF4A39CB", "Firefox Browser"),
            ("bilibili.exe", "哔哩哔哩"),
            ("Douyin.exe", "抖音"),
            ("PotPlayerMini64.exe", "PotPlayer"),
            ("vlc.exe", "VLC"),
            ("QyClient.exe", "爱奇艺"),
            ("Quark.exe", "夸克浏览器"),
            ("TheBrowserCompany.Arc", "Arc"),
        ] {
            assert!(
                !is_music_session(app_id, name, false),
                "browser/streaming app `{app_id}` (`{name}`) must be filtered out"
            );
        }
        // Even a music player reporting Video playback type is filtered out
        assert!(!is_music_session("cloudmusic.exe", "网易云音乐", true));

        for (app_id, name) in [
            ("cloudmusic.exe", "网易云音乐"),
            ("QQMusic.exe", "QQ 音乐"),
            ("Spotify.exe", "Spotify"),
            ("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App", "Apple Music"),
            ("kugou", "酷狗音乐"),
            ("SodaMusic.exe", "汽水音乐"),
            ("foobar2000.exe", "foobar2000"),
            ("lx-music-desktop.exe", "洛雪音乐"),
        ] {
            assert!(
                is_music_session(app_id, name, false),
                "music player `{app_id}` (`{name}`) must be allowed"
            );
        }
    }

    #[test]
    fn music_selection_prefers_playing_music_even_when_system_current_was_browser() {
        // Browser session is already stripped before selection; system_current points to MSEdge.
        let candidates = vec![
            MusicCandidate {
                aumid: "Spotify.exe".into(),
                playing: false,
                paused_or_opened: true,
            },
            MusicCandidate {
                aumid: "cloudmusic.exe".into(),
                playing: true,
                paused_or_opened: false,
            },
        ];
        // Playing NetEase Music must win immediately even when MSEdge was Windows' current session
        // and Spotify was previously shown!
        assert_eq!(
            select_music_session_index(&candidates, Some("MSEdge"), Some("Spotify.exe")),
            Some(1)
        );

        // Once NetEase pauses, it stays sticky as prev_aumid rather than snapping back to Spotify
        let paused = vec![
            MusicCandidate {
                aumid: "Spotify.exe".into(),
                playing: false,
                paused_or_opened: true,
            },
            MusicCandidate {
                aumid: "cloudmusic.exe".into(),
                playing: false,
                paused_or_opened: true,
            },
        ];
        assert_eq!(
            select_music_session_index(&paused, Some("MSEdge"), Some("cloudmusic.exe")),
            Some(1)
        );
    }
}
