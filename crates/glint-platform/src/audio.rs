use glint_core::AudioSnapshot;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{
    IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    KEYEVENTF_KEYUP, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, keybd_event,
};

/// Native Windows Core Audio (WASAPI) endpoint controller & zero-overhead peak meter.
pub struct AudioBackend {
    meter: Option<IAudioMeterInformation>,
    volume: Option<IAudioEndpointVolume>,
    phase: f32,
    smoothed_peak: f32,
    bands: [f32; 6],
}

impl AudioBackend {
    pub fn new() -> Self {
        let mut me = Self {
            meter: None,
            volume: None,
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
        unsafe {
            let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
            else {
                return;
            };
            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
                return;
            };
            self.meter = device.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok();
            self.volume = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok();
        }
    }

    /// Reads real-time Windows audio peak and synthesizes 6 organic fluid wave bands.
    pub fn sample(&mut self, dt_sec: f32) -> AudioSnapshot {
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

        self.phase = (self.phase + dt_sec * (3.2 + self.smoothed_peak * 4.5)) % std::f32::consts::TAU;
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

        AudioSnapshot {
            sound_active,
            levels: self.bands,
            playing: sound_active,
            title: if sound_active {
                "正在播放系统音频".to_string()
            } else {
                "暂无播放媒体".to_string()
            },
            artist: "Windows 音频输出".to_string(),
            source_app: "系统媒体".to_string(),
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

fn send_vk(vk: u8) {
    unsafe {
        keybd_event(vk, 0, Default::default(), 0);
        keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
    }
}
