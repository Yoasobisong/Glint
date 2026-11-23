use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use glint_core::AudioSnapshot;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eConsole, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, STGM_READ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    KEYEVENTF_KEYUP, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, keybd_event,
};

#[derive(Debug, Clone, Default)]
struct SmtcInfo {
    has_session: bool,
    playing: bool,
    title: String,
    artist: String,
    source_app: String,
}

/// Native Windows Core Audio (WASAPI) + real WinRT SMTC media metadata + Microphone mute controller.
pub struct AudioBackend {
    meter: Option<IAudioMeterInformation>,
    volume: Option<IAudioEndpointVolume>,
    mic_volume: Option<IAudioEndpointVolume>,
    output_name: String,
    smtc: Arc<Mutex<SmtcInfo>>,
    last_smtc_refresh: Instant,
    phase: f32,
    smoothed_peak: f32,
    bands: [f32; 6],
}

impl AudioBackend {
    pub fn new() -> Self {
        let smtc = Arc::new(Mutex::new(SmtcInfo::default()));
        spawn_smtc_read(Arc::clone(&smtc));
        let mut me = Self {
            meter: None,
            volume: None,
            mic_volume: None,
            output_name: "默认音频输出".to_string(),
            smtc,
            last_smtc_refresh: Instant::now(),
            phase: 0.0,
            smoothed_peak: 0.0,
            bands: [0.0; 6],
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
        if self.last_smtc_refresh.elapsed() >= Duration::from_secs(2) {
            self.last_smtc_refresh = Instant::now();
            spawn_smtc_read(Arc::clone(&self.smtc));
        }

        let mut peak = 0.0_f32;
        if let Some(m) = self.meter.as_ref() {
            if let Ok(v) = unsafe { m.GetPeakValue() } {
                peak = v.clamp(0.0, 1.0);
            } else {
                self.reconnect();
            }
        }
        let blend = (dt_sec * 16.0).clamp(0.05, 1.0);
        self.smoothed_peak += (peak - self.smoothed_peak) * blend;
        let sound_active = self.smoothed_peak > 0.012;

        self.phase =
            (self.phase + dt_sec * (3.2 + self.smoothed_peak * 4.5)) % std::f32::consts::TAU;
        for (i, slot) in self.bands.iter_mut().enumerate() {
            let target = if sound_active {
                let harmonic = ((self.phase * (1.0 + i as f32 * 0.28) + i as f32 * 1.05).sin()
                    * 0.5
                    + 0.5)
                    * 0.55
                    + 0.45;
                (self.smoothed_peak.powf(0.65) * harmonic).clamp(0.05, 1.0)
            } else {
                0.0
            };
            *slot += (target - *slot) * blend;
        }

        let smtc = self
            .smtc
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        AudioSnapshot {
            sound_active,
            levels: self.bands,
            playing: smtc.playing || sound_active,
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
        }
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

    pub fn media_play_pause() {
        send_vk(VK_MEDIA_PLAY_PAUSE.0 as u8);
    }

    pub fn media_next() {
        send_vk(VK_MEDIA_NEXT_TRACK.0 as u8);
    }

    pub fn media_prev() {
        send_vk(VK_MEDIA_PREV_TRACK.0 as u8);
    }
}

fn spawn_smtc_read(slot: Arc<Mutex<SmtcInfo>>) {
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let info = read_smtc_once().unwrap_or_default();
        if let Ok(mut g) = slot.lock() {
            *g = info;
        }
        unsafe {
            CoUninitialize();
        }
    });
}

fn read_smtc_once() -> windows::core::Result<SmtcInfo> {
    let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?.get()?;
    let session = mgr.GetCurrentSession()?;
    let pb = session.GetPlaybackInfo()?;
    let playing = pb.PlaybackStatus()?
        == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let source_raw = session.SourceAppUserModelId()?.to_string();
    let source_app = clean_app_name(&source_raw);
    let props = session.TryGetMediaPropertiesAsync()?.get()?;
    let title = props.Title()?.to_string();
    let artist = props.Artist()?.to_string();
    Ok(SmtcInfo {
        has_session: !title.is_empty(),
        playing,
        title,
        artist,
        source_app,
    })
}

fn clean_app_name(aumid: &str) -> String {
    let s = aumid.rsplit(['\\', '/']).next().unwrap_or(aumid);
    let s = s.split('!').next().unwrap_or(s);
    let s = s.strip_suffix(".exe").unwrap_or(s);
    if s.to_ascii_lowercase().contains("cloudmusic") {
        "网易云音乐".to_string()
    } else if s.to_ascii_lowercase().contains("qqmusic") {
        "QQ 音乐".to_string()
    } else if s.to_ascii_lowercase().contains("spotify") {
        "Spotify".to_string()
    } else if s.to_ascii_lowercase().contains("applemusic") {
        "Apple Music".to_string()
    } else if s.to_ascii_lowercase().contains("msedge") {
        "Edge".to_string()
    } else if s.to_ascii_lowercase().contains("chrome") {
        "Chrome".to_string()
    } else {
        s.chars().take(18).collect()
    }
}

fn send_vk(vk: u8) {
    unsafe {
        keybd_event(vk, 0, Default::default(), 0);
        keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
    }
}
