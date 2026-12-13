//! Music appearance and playback semantics shared by the compact row and settings.
//! Values follow BrimDeck SettingsMusic/MusicGestures; the equalizer is intentionally absent.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MusicSettings {
    pub compact_cover: bool,
    pub lyric_auto_width: bool,
    pub title_auto_width: bool,
    pub track_notice: bool,
    pub show_lyrics: bool,
    pub centered: bool,
    pub lyric_color: Option<u32>,
    pub lyric_cover_color: bool,
    pub indicator_progress: bool,
    pub ignored_apps: Vec<String>,
    pub preferred_source: String,
    pub swipe_left: u8,
    pub swipe_right: u8,
    /// Optional local LRC directory. No lyrics are invented when a player supplies none.
    pub lyrics_directory: String,
    /// Connect to NetEase Cloud Music's local CEF remote-debugging port (127.0.0.1:19222)
    /// for real-time position, playback rate, seek, and play mode.
    pub netease_full_control: bool,
}
impl Default for MusicSettings {
    fn default() -> Self {
        Self {
            compact_cover: true,
            lyric_auto_width: false,
            title_auto_width: false,
            track_notice: true,
            show_lyrics: true,
            centered: false,
            lyric_color: None,
            lyric_cover_color: false,
            indicator_progress: false,
            ignored_apps: Vec::new(),
            preferred_source: String::new(),
            swipe_left: 1,
            swipe_right: 2,
            lyrics_directory: String::new(),
            netease_full_control: false,
        }
    }
}
impl MusicSettings {
    pub fn normalize(&mut self) {
        self.swipe_left = self.swipe_left.min(7);
        self.swipe_right = self.swipe_right.min(7);
        let mut seen = std::collections::HashSet::new();
        self.ignored_apps.retain_mut(|s| {
            *s = s.trim().chars().take(500).collect();
            !s.is_empty() && seen.insert(s.to_lowercase())
        });
        self.ignored_apps.truncate(64);
    }
    pub fn ignores(&self, id: &str) -> bool {
        let id = id.to_lowercase();
        self.ignored_apps.iter().any(|app| {
            let app = app.to_lowercase();
            id == app || id.rsplit(['\\', '/']).next() == app.rsplit(['\\', '/']).next()
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MediaSource {
    pub id: String,
    pub name: String,
    pub playing: bool,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
}
#[derive(Debug, Clone, Default)]
pub struct MediaState {
    pub source_id: String,
    pub sources: Vec<MediaSource>,
    pub album: String,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub track_age_sec: f32,
    pub can_seek: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub can_play_pause: bool,
    pub can_repeat: bool,
    pub can_shuffle: bool,
    pub repeat: u8,
    pub shuffle: bool,
    pub lyrics: Vec<LyricLine>,
    /// Monotonic presentation clock. Never serialized into user settings.
    pub sampled_at: Option<std::time::Instant>,
    pub advancing: bool,
    /// Live playback speed multiplier (0.0 or 1.0 means normal 1x speed).
    pub playback_rate: f64,
}
impl MediaState {
    /// Sampling anchors advance even when no displayed media content has changed.
    pub fn same_content(&self,other:&Self)->bool {
        self.source_id==other.source_id && self.sources==other.sources && self.album==other.album
            && self.duration_sec==other.duration_sec && self.can_seek==other.can_seek
            && self.can_prev==other.can_prev && self.can_next==other.can_next
            && self.can_play_pause==other.can_play_pause && self.can_repeat==other.can_repeat
            && self.can_shuffle==other.can_shuffle && self.repeat==other.repeat
            && self.shuffle==other.shuffle && self.lyrics==other.lyrics
    }
    pub fn display_position(&self) -> f64 {
        let rate = if self.playback_rate.is_finite() && self.playback_rate > 0.1 {
            self.playback_rate.clamp(0.25, 4.0)
        } else {
            1.0
        };
        let elapsed = if self.advancing {
            self.sampled_at
                .map(|t| t.elapsed().as_secs_f64())
                .unwrap_or(0.0)
                .min(2.0)
                * rate
        } else {
            0.0
        };
        let pos = (self.position_sec + elapsed).max(0.0);
        if self.duration_sec > 0.0 {
            pos.min(self.duration_sec)
        } else {
            pos
        }
    }
    pub fn display_age(&self) -> f32 {
        self.track_age_sec
            + self
                .sampled_at
                .map(|t| t.elapsed().as_secs_f32())
                .unwrap_or(0.0)
    }
    pub fn lyric_index(&self, offset_ms: i32) -> Option<usize> {
        let position = (self.display_position() * 1000.0 - offset_ms as f64).max(0.0) as u64;
        self.lyrics.iter().rposition(|l| l.time_ms <= position)
    }
    pub fn lyric(&self, offset_ms: i32) -> Option<&str> {
        self.lyric_index(offset_ms)
            .map(|i| self.lyrics[i].text.as_str())
    }
}
pub fn compact_text<'a>(
    audio: &'a crate::AudioSnapshot,
    cfg: &crate::GlintConfig,
) -> Option<&'a str> {
    if !cfg.compact_show_music
        || !audio.has_session
        || cfg.music_compact_text == 0
        || (!audio.playing && matches!(cfg.music_pause_hide, 1 | 3))
    {
        return None;
    }
    if cfg.music_compact_text == 1 || (cfg.music.track_notice && audio.media.display_age() < 3.0) {
        return (!audio.title.is_empty()).then_some(audio.title.as_str());
    }
    // Absence of lyrics is not a reliable instrumental signal: do not label a song as one.
    audio
        .media
        .lyric(cfg.lyrics_offset_ms)
        .filter(|s| !s.is_empty())
        .or_else(|| {
            cfg.music_pure_show_title
                .then_some(audio.title.as_str())
                .filter(|s| !s.is_empty())
        })
}
pub fn compact_cover(audio: &crate::AudioSnapshot, cfg: &crate::GlintConfig) -> bool {
    cfg.compact_show_music
        && cfg.music.compact_cover
        && audio.has_session
        && (audio.playing || !matches!(cfg.music_pause_hide, 2 | 3))
}
pub fn time_label(seconds: f64) -> String {
    let s = if seconds.is_finite() {
        seconds.max(0.0) as u64
    } else {
        0
    };
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}
pub fn marquee_offset(travel: f32, age: f32) -> f32 {
    if !travel.is_finite() || travel <= 1.0 || !age.is_finite() {
        return 0.0;
    }
    let leg = travel / 24.0;
    let t = age.max(0.0) % (leg * 2.0 + 4.0);
    if t < 2.0 {
        0.0
    } else if t < 2.0 + leg {
        (t - 2.0) * 24.0
    } else if t < 4.0 + leg {
        travel
    } else {
        travel - (t - 4.0 - leg) * 24.0
    }
}
/// Standard LRC: multiple stamps per line, hundredths/milliseconds and an optional file offset.
pub fn parse_lrc(text: &str) -> Vec<LyricLine> {
    let mut out = Vec::new();
    let mut offset = 0i64;
    for line in text.lines().take(20_000) {
        if let Some(n) = line
            .trim()
            .strip_prefix("[offset:")
            .and_then(|s| s.strip_suffix(']'))
            .and_then(|s| s.parse().ok())
        {
            offset = n;
        }
        let mut tail = line.trim();
        let mut stamps = Vec::new();
        while let Some(next) = tail.strip_prefix('[') {
            let Some((stamp, rest)) = next.split_once(']') else {
                break;
            };
            tail = rest;
            if let Some((m, s)) = stamp.split_once(':') {
                if let (Ok(m), Ok(s)) = (m.parse::<u64>(), s.parse::<f64>()) {
                    if s.is_finite() && (0.0..60.0).contains(&s) && m < 1440 {
                        stamps.push(m * 60_000 + (s * 1000.0).round() as u64);
                    }
                }
            }
        }
        let text = tail.trim().chars().take(2000).collect::<String>();
        for time_ms in stamps {
            out.push(LyricLine {
                time_ms,
                text: text.clone(),
            });
        }
    }
    for l in &mut out {
        l.time_ms = (l.time_ms as i64).saturating_add(offset).max(0) as u64;
    }
    out.sort_by_key(|l| l.time_ms);
    out
}
pub const GESTURES: [&str; 8] = [
    "无操作",
    "上一首",
    "下一首",
    "上一个播放器",
    "下一个播放器",
    "播放/暂停",
    "增大音量",
    "减小音量",
];

/// One action for one continuous precision-touchpad swipe, not one skip per tiny wheel packet.
#[derive(Debug, Clone, Default)]
pub struct MusicSwipe {
    sum: i32,
    last: Option<std::time::Instant>,
    fired: bool,
}
impl MusicSwipe {
    pub fn push(&mut self, delta: i32, now: std::time::Instant) -> Option<bool> {
        if delta == 0 {
            return None;
        }
        if self.last.is_none_or(|t| {
            now.saturating_duration_since(t) > std::time::Duration::from_millis(250)
        }) || (self.sum != 0 && self.sum.signum() != delta.signum())
        {
            self.sum = 0;
            self.fired = false;
        }
        self.last = Some(now);
        self.sum = self.sum.saturating_add(delta);
        if self.fired || self.sum.unsigned_abs() < 120 {
            return None;
        }
        self.fired = true;
        Some(self.sum > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]fn marquee_keeps_the_original_speed_and_pauses_at_both_ends(){
        assert_eq!(marquee_offset(48.0,1.0),0.0);assert_eq!(marquee_offset(48.0,3.0),24.0);
        assert_eq!(marquee_offset(48.0,5.0),48.0);assert_eq!(marquee_offset(48.0,7.0),24.0);assert_eq!(marquee_offset(48.0,8.0),0.0);
    }
    #[test]
    fn presentation_clock_advances_only_during_playback_and_never_past_end() {
        let clock = std::time::Instant::now() - std::time::Duration::from_secs(1);
        let mut m = MediaState {
            position_sec: 10.0,
            duration_sec: 20.0,
            sampled_at: Some(clock),
            advancing: true,
            ..Default::default()
        };
        assert!(m.display_position() >= 11.0 && m.display_position() < 12.0);
        m.advancing = false;
        assert_eq!(m.display_position(), 10.0);
        m.advancing = true;
        m.position_sec = 19.5;
        assert_eq!(m.display_position(), 20.0);
    }
    #[test]
    fn touchpad_swipe_accumulates_and_fires_once_until_the_next_gesture() {
        let now = std::time::Instant::now();
        let mut s = MusicSwipe::default();
        assert_eq!(s.push(40, now), None);
        assert_eq!(s.push(40, now), None);
        assert_eq!(s.push(40, now), Some(true));
        assert_eq!(s.push(120, now), None);
        assert_eq!(s.push(-120, now), Some(false));
        assert_eq!(
            s.push(-120, now + std::time::Duration::from_millis(300)),
            Some(false)
        );
    }
    #[test]
    fn malformed_large_lrc_offsets_do_not_overflow() {
        assert_eq!(
            parse_lrc("[offset:9223372036854775807]\n[00:01.00]line")[0].time_ms,
            i64::MAX as u64
        );
    }
    #[test]
    fn lrc_multiple_stamps_offsets_and_unknown_tags() {
        let v = parse_lrc("[ar:Example]\n[offset:-50]\n[00:01.25][00:03.500]你好\n[00:99]bad");
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].time_ms, 1200);
        assert_eq!(v[1].time_ms, 3450);
    }
    #[test]
    fn lyric_offset_has_the_same_direction_on_both_surfaces() {
        let m = MediaState {
            position_sec: 1.2,
            lyrics: parse_lrc("[00:01.00]line"),
            ..Default::default()
        };
        assert_eq!(m.lyric(300), None);
        assert_eq!(m.lyric(-300), Some("line"));
    }
    #[test]
    fn paused_text_and_cover_are_independent() {
        let mut c = crate::GlintConfig::default();
        c.music_compact_text = 1;
        let a = crate::AudioSnapshot {
            has_session: true,
            title: "Song".into(),
            ..Default::default()
        };
        c.music_pause_hide = 1;
        assert_eq!(compact_text(&a, &c), None);
        assert!(compact_cover(&a, &c));
        c.music_pause_hide = 2;
        assert_eq!(compact_text(&a, &c), Some("Song"));
        assert!(!compact_cover(&a, &c));
        c.music_pause_hide = 3;
        assert_eq!(compact_text(&a, &c), None);
        assert!(!compact_cover(&a, &c));
    }
    #[test]
    fn middle_none_does_not_get_overridden_by_track_notice() {
        let mut c = crate::GlintConfig::default();
        c.music_compact_text = 0;
        assert_eq!(
            compact_text(
                &crate::AudioSnapshot {
                    has_session: true,
                    title: "Song".into(),
                    ..Default::default()
                },
                &c
            ),
            None
        );
    }
    #[test]
    fn collapsed_lyrics_do_not_depend_on_the_separate_music_page() {
        let mut cfg=crate::GlintConfig::default();cfg.compact_show_music=true;cfg.music_compact_text=2;
        cfg.music_page_enabled=false;cfg.music.show_lyrics=false;cfg.music.track_notice=false;cfg.lyrics_offset_ms=0;
        let mut audio=crate::AudioSnapshot{has_session:true,playing:true,title:"Song".into(),..Default::default()};
        audio.media=MediaState{source_id:"cloudmusic.exe".into(),position_sec:20.0,duration_sec:200.0,
            lyrics:parse_lrc("[00:10.00]前一行\n[00:20.00]当前歌词\n[00:30.00]下一行"),..Default::default()};
        assert_eq!(compact_text(&audio,&cfg),Some("当前歌词"));
        audio.media.position_sec=30.0;assert_eq!(compact_text(&audio,&cfg),Some("下一行"));
    }
    #[test]
    fn preferences_roundtrip_and_ignore_ids_are_case_insensitive() {
        let mut m = MusicSettings::default();
        m.ignored_apps = vec![" Spotify.exe ".into(), "spotify.exe".into()];
        m.normalize();
        assert_eq!(m.ignored_apps.len(), 1);
        assert!(m.ignores("C:\\Apps\\SPOTIFY.EXE"));
        assert!(
            serde_json::from_str::<MusicSettings>(&serde_json::to_string(&m).unwrap())
                .unwrap()
                .compact_cover
        );
    }
}
