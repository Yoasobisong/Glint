//! One MTA worker owns the manager and subscriptions. Callbacks only set dirty bits;
//! browser sessions are rejected before playback/property queries or subscriptions.
use super::{
    MusicCandidate, MusicCommand, SmtcInfo, clean_app_name, decode_smtc_thumbnail, is_music_player,
    read_local_lyrics, select_music_session_index,
};
use glint_core::music::MusicSettings;
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
        mpsc::{self, SyncSender},
    },
    time::{Duration, Instant},
};
use windows::{
    Foundation::{
        AsyncOperationCompletedHandler, AsyncStatus, EventRegistrationToken, IAsyncOperation,
        TypedEventHandler,
    },
    Media::{
        Control::{
            CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession as Session,
            GlobalSystemMediaTransportControlsSessionManager as Manager,
            GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
            MediaPropertiesChangedEventArgs, PlaybackInfoChangedEventArgs,
            SessionsChangedEventArgs, TimelinePropertiesChangedEventArgs,
        },
        MediaPlaybackType,
    },
    Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
    core::{HRESULT, RuntimeType},
};

const LIST: u8 = 1;
const CURRENT: u8 = 2;
const POLICY: u8 = 4;
const META: u8 = 1;
const PLAY: u8 = 2;
const TIME: u8 = 4;
const ALL: u8 = META | PLAY | TIME;
const EVENT_MS: u64 = 250;
const LIST_COOLDOWN_MS: u64 = 1000;
const CURRENT_COOLDOWN_MS: u64 = 1000;
const TIMELINE_MS: u64 = 1000;
const PLAYING_POLL_MS: u64 = 2000;
const PAUSED_POLL_MS: u64 = 6000;
const METADATA_POLL_MS: u64 = 30_000;
const LIST_POLL_MS: u64 = 30_000;

#[derive(Default, Clone, Debug, serde::Serialize)]
pub struct MediaQueryDiagnostics {
    pub manager_requests: u64,
    pub list_reads: u64,
    pub current_reads: u64,
    pub browser_skips: u64,
    pub metadata_reads: u64,
    pub playback_reads: u64,
    pub timeline_reads: u64,
    pub events: u64,
    pub commands: u64,
    pub errors: u64,
    pub slow_reads: u64,
}

#[derive(Clone)]
struct Signal {
    bits: Arc<AtomicU8>,
    wake: SyncSender<()>,
}
impl Signal {
    fn mark(&self, bits: u8) {
        // A burst needs only one wakeup; dirty bits retain its strongest signals.
        if self.bits.fetch_or(bits, Ordering::AcqRel) == 0 {
            let _ = self.wake.try_send(());
        }
    }
    fn take(&self) -> u8 {
        self.bits.swap(0, Ordering::AcqRel)
    }
}
struct Command {
    target: String,
    command: MusicCommand,
    policy: MusicSettings,
}

pub(super) struct Worker {
    signal: Signal,
    commands: SyncSender<Command>,
    has_cmd: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    stats: Arc<Mutex<MediaQueryDiagnostics>>,
}
impl Worker {
    pub fn new(slot: Arc<Mutex<SmtcInfo>>, policy: Arc<Mutex<MusicSettings>>) -> Self {
        let (wake, rx) = mpsc::sync_channel(1);
        let signal = Signal {
            bits: Arc::new(AtomicU8::new(LIST | CURRENT | POLICY)),
            wake,
        };
        let (commands, cmd_rx) = mpsc::sync_channel::<Command>(16);
        let has_cmd = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let stats = Arc::new(Mutex::new(MediaQueryDiagnostics::default()));
        let (notify, end, report, pending_cmd) = (
            signal.clone(),
            stop.clone(),
            stats.clone(),
            has_cmd.clone(),
        );
        let _ = std::thread::Builder::new()
            .name("glint-media".into())
            .spawn(move || {
                let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                if hr.is_err() {
                    write_log("COM initialization failed");
                    return;
                }
                struct Com;
                impl Drop for Com {
                    fn drop(&mut self) {
                        unsafe {
                            CoUninitialize();
                        }
                    }
                }
                let _com = Com;
                let mut native: Option<Native> = None;
                let mut diag = Diagnostics::new(report);
                let mut retry = Instant::now();
                let mut failures = 0u32;
                let mut selected = String::new();
                let mut published = false;
                while !end.load(Ordering::Acquire) {
                    let mut flags = notify.take();
                    let wanted = policy.lock().map(|p| p.clone()).unwrap_or_default();
                    if native.is_none() && Instant::now() >= retry {
                        let start = Instant::now();
                        diag.count.manager_requests += 1;
                        match Manager::RequestAsync().and_then(|op| wait_async(op, &end)) {
                            Ok(manager) => {
                                native = Some(Native::new(manager, &notify));
                                flags |= LIST | CURRENT | POLICY;
                                published = false;
                            }
                            Err(_) => {
                                diag.count.errors += 1;
                                failures = failures.saturating_add(1);
                                retry = Instant::now() + Duration::from_millis(retry_ms(failures));
                            }
                        }
                        diag.elapsed("manager", start);
                    }
                    let mut changed = !published;
                    if let Some(n) = native.as_mut() {
                        let now = Instant::now();
                        if flags & POLICY != 0 {
                            changed = true;
                            n.entries.retain(|e| !wanted.ignores(&e.id));
                            for e in &n.entries {
                                e.signal.mark(ALL);
                            }
                            n.pending_list = true;
                        }
                        if flags & LIST != 0 {
                            n.pending_list = true;
                        }
                        let list_interval = n.list_interval_ms();
                        let scan_due = n.pending_list
                            || now.duration_since(n.last_list).as_millis() as u64 >= list_interval;
                        if scan_due
                            && now.duration_since(n.last_list)
                                >= Duration::from_millis(LIST_COOLDOWN_MS)
                        {
                            let start = Instant::now();
                            if n.rescan(&wanted, &notify, &mut diag).is_err() {
                                diag.count.errors += 1;
                                native = None;
                                published = false;
                                failures = failures.saturating_add(1);
                                retry = Instant::now() + Duration::from_millis(retry_ms(failures));
                                if let Ok(mut g) = slot.lock() {
                                    *g = SmtcInfo::default();
                                }
                            } else {
                                failures = 0;
                                n.pending_list = false;
                                changed = true;
                                if should_track_current(n.entries.len(), &wanted.preferred_source) {
                                    flags |= CURRENT;
                                }
                            }
                            diag.elapsed("sessions", start);
                        }
                    }
                    if let Some(n) = native.as_mut() {
                        let track_current =
                            should_track_current(n.entries.len(), &wanted.preferred_source);
                        n.watch_current.store(track_current, Ordering::Release);
                        if !track_current {
                            if n.current.take().is_some() {
                                changed = true;
                            }
                            n.pending_current = false;
                        } else {
                            if flags & CURRENT != 0 {
                                n.pending_current = true;
                            }
                            if n.pending_current
                                && Instant::now().duration_since(n.last_current)
                                    >= Duration::from_millis(CURRENT_COOLDOWN_MS)
                            {
                                // Only identity is read here, and only when 2+ music players compete.
                                let start = Instant::now();
                                diag.count.current_reads += 1;
                                n.last_current = Instant::now();
                                n.pending_current = false;
                                n.current = n
                                    .manager
                                    .GetCurrentSession()
                                    .ok()
                                    .and_then(|s| s.SourceAppUserModelId().ok())
                                    .map(|s| s.to_string());
                                changed = true;
                                diag.elapsed("current", start);
                            }
                        }
                        for e in &mut n.entries {
                            if e.refresh(&wanted, &end, &mut diag) {
                                changed = true;
                            }
                        }
                        // Commands share this worker/manager; they never launch more threads.
                        let commands = coalesce_commands(cmd_rx.try_iter().take(16).collect());
                        pending_cmd.store(false, Ordering::Release);
                        if !commands.is_empty() {
                            changed = true;
                        }
                        for c in commands {
                            if c.policy != wanted
                                || wanted.ignores(&c.target)
                                || (!wanted.preferred_source.is_empty()
                                    && !wanted.preferred_source.eq_ignore_ascii_case(&c.target))
                            {
                                continue;
                            }
                            if let Some(e) = n.entries.iter_mut().find(|e| {
                                e.id.eq_ignore_ascii_case(&c.target) && e.info.has_session
                            }) {
                                let start = Instant::now();
                                diag.count.commands += 1;
                                if !super::send_smtc_music_command(&e.session, c.command, &end) {
                                    diag.count.errors += 1;
                                }
                                e.signal.mark(ALL);
                                diag.elapsed("command", start);
                            }
                        }
                        if changed {
                            let info = n.select(&wanted, &selected);
                            selected = info.source_aumid.clone();
                            // A changed setting cannot receive the old worker's snapshot.
                            if let Ok(p) = policy.lock() {
                                if *p == wanted {
                                    if let Ok(mut g) = slot.lock() {
                                        *g = info;
                                    }
                                    published = true;
                                }
                            }
                        }
                    } else {
                        while cmd_rx.try_recv().is_ok() {}
                        pending_cmd.store(false, Ordering::Release);
                    }
                    if changed || diag.should_log() {
                        diag.publish();
                    }
                    let wait = next_wait_duration(Instant::now(), native.as_ref(), retry);
                    // Sleep until the exact next deadline or an event/command wakeup.
                    // Event floods are coalesced to EVENT_MS while user commands and shutdown wake immediately.
                    match rx.recv_timeout(wait) {
                        Ok(()) => {
                            if !end.load(Ordering::Acquire) && !pending_cmd.load(Ordering::Acquire)
                            {
                                let remaining = Duration::from_millis(EVENT_MS)
                                    .saturating_sub(diag.last_cycle.elapsed());
                                if !remaining.is_zero() {
                                    let _ = rx.recv_timeout(remaining);
                                }
                            }
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                    }
                    diag.last_cycle = Instant::now();
                }
                drop(native); // unsubscribe and release WinRT objects before CoUninitialize
                diag.publish();
            });
        Self {
            signal,
            commands,
            has_cmd,
            stop,
            stats,
        }
    }
    pub fn refresh_policy(&self) {
        self.signal.mark(POLICY | LIST | CURRENT);
    }
    pub fn command(&self, target: String, command: MusicCommand, policy: MusicSettings) {
        if self
            .commands
            .try_send(Command {
                target,
                command,
                policy,
            })
            .is_ok()
        {
            self.has_cmd.store(true, Ordering::Release);
            let _ = self.signal.wake.try_send(());
        }
    }
    pub fn diagnostics(&self) -> MediaQueryDiagnostics {
        self.stats.lock().map(|s| s.clone()).unwrap_or_default()
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.signal.wake.try_send(());
    }
}

struct Native {
    manager: Manager,
    list_token: Option<EventRegistrationToken>,
    current_token: Option<EventRegistrationToken>,
    watch_current: Arc<AtomicBool>,
    entries: Vec<Entry>,
    last_list: Instant,
    last_current: Instant,
    pending_list: bool,
    pending_current: bool,
    current: Option<String>,
}
impl Native {
    fn new(manager: Manager, signal: &Signal) -> Self {
        let watch_current = Arc::new(AtomicBool::new(false));
        let s = signal.clone();
        let list_token = manager
            .SessionsChanged(
                &TypedEventHandler::<Manager, SessionsChangedEventArgs>::new(move |_, _| {
                    s.mark(LIST);
                    Ok(())
                }),
            )
            .ok();
        let s = signal.clone();
        let track = watch_current.clone();
        let current_token = manager
            .CurrentSessionChanged(
                &TypedEventHandler::<Manager, CurrentSessionChangedEventArgs>::new(move |_, _| {
                    if track.load(Ordering::Acquire) {
                        s.mark(CURRENT);
                    }
                    Ok(())
                }),
            )
            .ok();
        let old = Instant::now() - Duration::from_secs(31);
        Self {
            manager,
            list_token,
            current_token,
            watch_current,
            entries: Vec::new(),
            last_list: old,
            last_current: old,
            pending_list: true,
            pending_current: false,
            current: None,
        }
    }
    fn list_interval_ms(&self) -> u64 {
        if self.list_token.is_some() {
            LIST_POLL_MS
        } else {
            PAUSED_POLL_MS
        }
    }
    fn next_deadline(&self, now: Instant) -> Instant {
        let mut next = if self.pending_list {
            self.last_list + Duration::from_millis(LIST_COOLDOWN_MS)
        } else {
            self.last_list + Duration::from_millis(self.list_interval_ms())
        };
        if self.pending_current {
            next = next.min(self.last_current + Duration::from_millis(CURRENT_COOLDOWN_MS));
        }
        for e in &self.entries {
            next = next.min(e.next_deadline(now));
        }
        next
    }
    fn rescan(
        &mut self,
        policy: &MusicSettings,
        wake: &Signal,
        diag: &mut Diagnostics,
    ) -> windows::core::Result<()> {
        self.last_list = Instant::now();
        diag.count.list_reads += 1;
        let sessions = self.manager.GetSessions()?;
        let mut old = std::mem::take(&mut self.entries);
        for i in 0..sessions.Size()?.min(128) {
            let Ok(session) = sessions.GetAt(i) else {
                continue;
            };
            let Ok(id) = session.SourceAppUserModelId() else {
                continue;
            };
            let id = id.to_string();
            let name = clean_app_name(&id);
            if !allowed(&id, &name, policy) {
                diag.count.browser_skips += 1;
                continue;
            }
            if let Some(index) = old.iter().position(|e| e.session == session) {
                self.entries.push(old.swap_remove(index));
            } else {
                self.entries.push(Entry::new(session, id, name, wake));
            }
        }
        Ok(())
    }
    fn select(&self, policy: &MusicSettings, previous: &str) -> SmtcInfo {
        let valid: Vec<_> = self
            .entries
            .iter()
            .filter(|e| e.info.has_session && !policy.ignores(&e.id))
            .collect();
        let sources = valid
            .iter()
            .map(|e| glint_core::music::MediaSource {
                id: e.id.clone(),
                name: e.name.clone(),
                playing: e.info.playing,
            })
            .collect();
        let metas: Vec<_> = valid
            .iter()
            .map(|e| MusicCandidate {
                aumid: e.id.clone(),
                playing: e.info.playing,
                paused_or_opened: e.paused,
            })
            .collect();
        let index = if policy.preferred_source.is_empty() {
            select_music_session_index(&metas, self.current.as_deref(), Some(previous))
        } else {
            valid
                .iter()
                .position(|e| e.id.eq_ignore_ascii_case(&policy.preferred_source))
        };
        let mut info = index.map(|i| valid[i].info.clone()).unwrap_or_default();
        info.media.sources = sources;
        info
    }
}
impl Drop for Native {
    fn drop(&mut self) {
        self.entries.clear();
        if let Some(t) = self.list_token.take() {
            let _ = self.manager.RemoveSessionsChanged(t);
        }
        if let Some(t) = self.current_token.take() {
            let _ = self.manager.RemoveCurrentSessionChanged(t);
        }
    }
}

struct Entry {
    session: Session,
    id: String,
    name: String,
    signal: Signal,
    meta_token: Option<EventRegistrationToken>,
    play_token: Option<EventRegistrationToken>,
    time_token: Option<EventRegistrationToken>,
    info: SmtcInfo,
    paused: bool,
    eligible: bool,
    can_seek: bool,
    cover_attempted: bool,
    pending: u8,
    last_meta: Instant,
    last_light: Instant,
    last_time: Instant,
    retry: Instant,
    failures: u32,
    lyrics_dir: String,
}
impl Entry {
    fn new(session: Session, id: String, name: String, wake: &Signal) -> Self {
        let signal = Signal {
            bits: Arc::new(AtomicU8::new(0)),
            wake: wake.wake.clone(),
        };
        let s = signal.clone();
        let meta_token = session
            .MediaPropertiesChanged(
                &TypedEventHandler::<Session, MediaPropertiesChangedEventArgs>::new(move |_, _| {
                    s.mark(META | PLAY | TIME);
                    Ok(())
                }),
            )
            .ok();
        let s = signal.clone();
        let play_token = session
            .PlaybackInfoChanged(
                &TypedEventHandler::<Session, PlaybackInfoChangedEventArgs>::new(move |_, _| {
                    s.mark(PLAY | TIME);
                    Ok(())
                }),
            )
            .ok();
        let s = signal.clone();
        let time_token = session
            .TimelinePropertiesChanged(&TypedEventHandler::<
                Session,
                TimelinePropertiesChangedEventArgs,
            >::new(move |_, _| {
                s.mark(TIME);
                Ok(())
            }))
            .ok();
        let old = Instant::now() - Duration::from_secs(31);
        Self {
            session,
            id,
            name,
            signal,
            meta_token,
            play_token,
            time_token,
            info: SmtcInfo::default(),
            paused: false,
            eligible: false,
            can_seek: false,
            cover_attempted: false,
            pending: ALL,
            last_meta: old,
            last_light: old,
            last_time: old,
            retry: Instant::now(),
            failures: 0,
            lyrics_dir: String::new(),
        }
    }
    fn next_deadline(&self, now: Instant) -> Instant {
        if now < self.retry {
            return self.retry;
        }
        entry_next_deadline(
            self.pending,
            self.eligible,
            self.info.playing,
            self.info.title.trim().is_empty(),
            self.last_meta,
            self.last_light,
            self.last_time,
        )
    }
    fn refresh(&mut self, policy: &MusicSettings, stop: &AtomicBool, diag: &mut Diagnostics) -> bool {
        let bits = self.signal.take();
        if bits != 0 {
            diag.count.events += 1;
            self.pending |= bits;
        }
        let now = Instant::now();
        if now < self.retry {
            return false;
        }
        let meta_event = self.pending & META != 0;
        let meta_age = now.duration_since(self.last_meta).as_millis() as u64;
        // A just-opened player may publish an empty title before raising any event.
        if self.eligible && self.info.title.trim().is_empty() && meta_age >= PAUSED_POLL_MS {
            self.pending |= META;
        }
        let light_age = now.duration_since(self.last_light).as_millis() as u64;
        let time_age = now.duration_since(self.last_time).as_millis() as u64;
        let plan = read_plan(
            self.pending,
            self.info.playing,
            meta_age,
            light_age,
            time_age,
        );
        if plan == 0 {
            return false;
        }
        let start = Instant::now();
        let result = (|| -> windows::core::Result<()> {
            if plan & (META | PLAY) != 0 {
                self.light(diag)?;
                self.last_light = Instant::now();
            }
            if !self.eligible {
                self.last_meta = Instant::now();
                self.last_time = Instant::now();
                return Ok(());
            }
            if plan & META != 0 {
                self.metadata(policy, meta_event, stop, diag)?;
                self.last_meta = Instant::now();
            }
            if plan & TIME != 0 {
                self.timeline(diag)?;
                self.last_time = Instant::now();
            }
            if self.lyrics_dir != policy.lyrics_directory {
                self.lyrics_dir = policy.lyrics_directory.clone();
                self.info.media.lyrics =
                    read_local_lyrics(&self.lyrics_dir, &self.info.title, &self.info.artist);
            }
            Ok(())
        })();
        if result.is_ok() {
            self.failures = 0;
            self.pending &= !plan;
        } else {
            diag.count.errors += 1;
            self.failures = self.failures.saturating_add(1);
            self.retry = Instant::now() + Duration::from_millis(retry_ms(self.failures));
            self.pending |= ALL;
            self.info.has_session = false;
            self.info.playing = false;
        }
        diag.elapsed("session", start);
        true
    }
    fn light(&mut self, diag: &mut Diagnostics) -> windows::core::Result<()> {
        diag.count.playback_reads += 1;
        let pb = self.session.GetPlaybackInfo()?;
        let status = pb.PlaybackStatus()?;
        let video =
            pb.PlaybackType().ok().and_then(|r| r.Value().ok()) == Some(MediaPlaybackType::Video);
        self.eligible = !video && status != Status::Closed;
        self.info.has_session = self.eligible && !self.info.title.trim().is_empty();
        self.info.playing = !video && status == Status::Playing;
        self.paused = matches!(status, Status::Paused | Status::Opened);
        let controls = pb.Controls().ok();
        let m = &mut self.info.media;
        self.can_seek = controls
            .as_ref()
            .and_then(|c| c.IsPlaybackPositionEnabled().ok())
            .unwrap_or(false);
        m.can_seek = m.duration_sec > 0.0 && self.can_seek;
        m.can_prev = controls
            .as_ref()
            .and_then(|c| c.IsPreviousEnabled().ok())
            .unwrap_or(false);
        m.can_next = controls
            .as_ref()
            .and_then(|c| c.IsNextEnabled().ok())
            .unwrap_or(false);
        m.can_play_pause = controls
            .as_ref()
            .and_then(|c| c.IsPlayPauseToggleEnabled().ok())
            .unwrap_or(false)
            || controls
                .as_ref()
                .and_then(|c| {
                    if self.info.playing {
                        c.IsPauseEnabled()
                    } else {
                        c.IsPlayEnabled()
                    }
                    .ok()
                })
                .unwrap_or(false);
        m.can_repeat = controls
            .as_ref()
            .and_then(|c| c.IsRepeatEnabled().ok())
            .unwrap_or(false);
        m.can_shuffle = controls
            .as_ref()
            .and_then(|c| c.IsShuffleEnabled().ok())
            .unwrap_or(false);
        m.repeat = pb
            .AutoRepeatMode()
            .ok()
            .and_then(|r| r.Value().ok())
            .map(|r| {
                if r == windows::Media::MediaPlaybackAutoRepeatMode::List {
                    1
                } else if r == windows::Media::MediaPlaybackAutoRepeatMode::Track {
                    2
                } else {
                    0
                }
            })
            .unwrap_or(0);
        m.shuffle = pb
            .IsShuffleActive()
            .ok()
            .and_then(|r| r.Value().ok())
            .unwrap_or(false);
        // Retain the old time anchor until a timeline read; a status-only refresh must not rewind it.
        Ok(())
    }
    fn metadata(
        &mut self,
        policy: &MusicSettings,
        meta_event: bool,
        stop: &AtomicBool,
        diag: &mut Diagnostics,
    ) -> windows::core::Result<()> {
        diag.count.metadata_reads += 1;
        let props = wait_async(self.session.TryGetMediaPropertiesAsync()?, stop)?;
        let title = props.Title()?.to_string();
        let artist = props.Artist()?.to_string();
        let key = format!("{}\0{}\0{}", title, artist, self.id);
        let changed = key != self.info.cover_key;
        if changed {
            self.info.cover_bgra = None;
            self.info.cover_w = 0;
            self.info.cover_h = 0;
            self.cover_attempted = false;
        }
        // Decode cover when track changes, on explicit MediaPropertiesChanged events (players like
        // NetEase push the new title with the previous song's thumbnail first, then fire a second
        // MediaPropertiesChanged once the new cover finishes downloading), or on first attempt.
        // Never re-read thumbnail streams on 30s fallback polls.
        if should_decode_cover(
            changed,
            self.info.cover_bgra.is_some(),
            self.cover_attempted,
            meta_event,
        ) {
            self.cover_attempted = true;
            if let Ok(thumb) = props.Thumbnail() {
                if let Some((w, h, pixels)) = decode_smtc_thumbnail(&thumb, stop) {
                    self.info.cover_w = w;
                    self.info.cover_h = h;
                    self.info.cover_bgra = pixels;
                }
            }
        }
        self.info.title = title;
        self.info.artist = artist;
        self.info.cover_key = key;
        self.info.source_aumid = self.id.clone();
        self.info.source_app = self.name.clone();
        self.info.media.source_id = self.id.clone();
        self.info.media.album = props
            .AlbumTitle()
            .map(|s| s.to_string())
            .unwrap_or_default();
        if changed || self.lyrics_dir != policy.lyrics_directory {
            self.lyrics_dir = policy.lyrics_directory.clone();
            self.info.media.lyrics =
                read_local_lyrics(&self.lyrics_dir, &self.info.title, &self.info.artist);
        }
        // light() has already rejected closed/video sessions, even when their title is stale.
        self.info.has_session = self.eligible && !self.info.title.trim().is_empty();
        Ok(())
    }
    fn timeline(&mut self, diag: &mut Diagnostics) -> windows::core::Result<()> {
        diag.count.timeline_reads += 1;
        let timeline = self.session.GetTimelineProperties().ok();
        let start = timeline
            .as_ref()
            .and_then(|t| t.StartTime().ok())
            .map(|t| t.Duration)
            .unwrap_or(0);
        let seconds = |value: i64| value.max(0) as f64 / 10_000_000.0;
        let mut position = timeline
            .as_ref()
            .and_then(|t| t.Position().ok())
            .map(|t| seconds(t.Duration.saturating_sub(start)))
            .unwrap_or(0.0);
        let duration = timeline
            .as_ref()
            .and_then(|t| t.EndTime().ok())
            .map(|t| seconds(t.Duration.saturating_sub(start)))
            .unwrap_or(0.0);
        let duration = if duration <= 604800.0 { duration } else { 0.0 };
        if self.info.playing && duration > 0.0 {
            let ticks = timeline
                .as_ref()
                .and_then(|t| t.LastUpdatedTime().ok())
                .map(|t| t.UniversalTime)
                .unwrap_or(0);
            let utc = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|t| (t.as_nanos() / 100) as i64 + 116444736000000000)
                .unwrap_or(0);
            if ticks >= 116444736000000000 && ticks <= utc {
                position += (utc - ticks) as f64 / 10_000_000.0;
            }
        }
        self.info.media.position_sec = position.min(duration);
        self.info.media.duration_sec = duration;
        self.info.media.can_seek = self.can_seek && duration > 0.0;
        self.info.updated_at = Some(Instant::now());
        Ok(())
    }
}
impl Drop for Entry {
    fn drop(&mut self) {
        if let Some(t) = self.meta_token.take() {
            let _ = self.session.RemoveMediaPropertiesChanged(t);
        }
        if let Some(t) = self.play_token.take() {
            let _ = self.session.RemovePlaybackInfoChanged(t);
        }
        if let Some(t) = self.time_token.take() {
            let _ = self.session.RemoveTimelinePropertiesChanged(t);
        }
    }
}

fn allowed(id: &str, name: &str, policy: &MusicSettings) -> bool {
    !policy.ignores(id) && is_music_player(id, name)
}
fn should_track_current(music_entry_count: usize, preferred_source: &str) -> bool {
    music_entry_count >= 2 && preferred_source.is_empty()
}
fn should_decode_cover(
    changed: bool,
    has_cover: bool,
    cover_attempted: bool,
    meta_event: bool,
) -> bool {
    changed || meta_event || (!has_cover && !cover_attempted)
}
fn entry_next_deadline(
    pending: u8,
    eligible: bool,
    playing: bool,
    empty_title: bool,
    last_meta: Instant,
    last_light: Instant,
    last_time: Instant,
) -> Instant {
    let mut next = last_meta + Duration::from_millis(METADATA_POLL_MS);
    if eligible && empty_title {
        next = next.min(last_meta + Duration::from_millis(PAUSED_POLL_MS));
    }
    if pending & META != 0 {
        next = next.min(last_meta + Duration::from_millis(EVENT_MS));
    }
    let light_poll = if playing {
        PLAYING_POLL_MS
    } else {
        PAUSED_POLL_MS
    };
    next = next.min(last_light + Duration::from_millis(light_poll));
    if pending & PLAY != 0 {
        next = next.min(last_light + Duration::from_millis(EVENT_MS));
    }
    if pending & TIME != 0 {
        let time_wait = if playing { TIMELINE_MS } else { PAUSED_POLL_MS };
        next = next.min(last_time + Duration::from_millis(time_wait));
    }
    next
}
fn next_wait_duration(now: Instant, native: Option<&Native>, retry: Instant) -> Duration {
    let target = match native {
        Some(n) => n.next_deadline(now),
        None => retry,
    };
    let wait = target.saturating_duration_since(now);
    if wait.is_zero() {
        Duration::from_millis(5)
    } else {
        (wait + Duration::from_millis(1)).min(Duration::from_secs(30))
    }
}
fn read_plan(pending: u8, playing: bool, meta_age: u64, light_age: u64, time_age: u64) -> u8 {
    let mut plan = 0;
    if meta_age >= METADATA_POLL_MS || pending & META != 0 && meta_age >= EVENT_MS {
        plan |= ALL;
    }
    if light_age
        >= if playing {
            PLAYING_POLL_MS
        } else {
            PAUSED_POLL_MS
        }
        || pending & PLAY != 0 && light_age >= EVENT_MS
    {
        plan |= PLAY | TIME;
    }
    // Some paused publishers still raise timeline events. They must not restore
    // the playing cadence; explicit seeks/transport commands set ALL instead.
    if pending & TIME != 0 && time_age >= if playing { TIMELINE_MS } else { PAUSED_POLL_MS } {
        plan |= TIME;
    }
    plan
}
fn retry_ms(failures: u32) -> u64 {
    (2000u64.saturating_mul(1u64 << failures.saturating_sub(1).min(4))).min(30_000)
}

pub(super) fn wait_async<T: RuntimeType + 'static>(
    op: IAsyncOperation<T>,
    stop: &AtomicBool,
) -> windows::core::Result<T> {
    if op.Status()? != AsyncStatus::Started {
        return op.GetResults();
    }
    let done = Arc::new((Mutex::new(false), Condvar::new()));
    let signal = Arc::clone(&done);
    let handler = AsyncOperationCompletedHandler::<T>::new(move |_, _| {
        if let Ok(mut ready) = signal.0.lock() {
            *ready = true;
            signal.1.notify_all();
        }
        Ok(())
    });
    let deadline = Instant::now() + Duration::from_secs(3);
    if op.SetCompleted(&handler).is_ok() {
        let (lock, cv) = &*done;
        let mut ready = lock.lock().unwrap_or_else(|e| e.into_inner());
        while !*ready {
            if stop.load(Ordering::Acquire) || Instant::now() >= deadline {
                let _ = op.Cancel();
                return Err(HRESULT(0x800705B4u32 as i32).into());
            }
            let wait = deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_millis(200));
            let (guard, _) = cv.wait_timeout(ready, wait).unwrap_or_else(|e| e.into_inner());
            ready = guard;
        }
        return op.GetResults();
    }
    loop {
        if op.Status()? != AsyncStatus::Started {
            return op.GetResults();
        }
        if stop.load(Ordering::Acquire) || Instant::now() >= deadline {
            let _ = op.Cancel();
            return Err(HRESULT(0x800705B4u32 as i32).into());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

struct Diagnostics {
    count: MediaQueryDiagnostics,
    slot: Arc<Mutex<MediaQueryDiagnostics>>,
    last_log: Instant,
    last_slow: Instant,
    last_cycle: Instant,
}
impl Diagnostics {
    fn new(slot: Arc<Mutex<MediaQueryDiagnostics>>) -> Self {
        write_log("worker started: cached manager; filtered subscriptions; bounded commands");
        Self {
            count: Default::default(),
            slot,
            last_log: Instant::now(),
            last_slow: Instant::now() - Duration::from_secs(31),
            last_cycle: Instant::now(),
        }
    }
    fn should_log(&self) -> bool {
        self.last_log.elapsed() >= Duration::from_secs(300)
    }
    fn elapsed(&mut self, phase: &str, start: Instant) {
        let ms = start.elapsed().as_millis();
        if ms >= 250 {
            self.count.slow_reads += 1;
            if self.last_slow.elapsed() >= Duration::from_secs(30) {
                self.last_slow = Instant::now();
                write_log(&format!("slow phase={phase} elapsed_ms={ms}"));
            }
        }
    }
    fn publish(&mut self) {
        if let Ok(mut s) = self.slot.lock() {
            *s = self.count.clone();
        }
        if self.should_log() {
            self.last_log = Instant::now();
            if let Ok(s) = serde_json::to_string(&self.count) {
                write_log(&s);
            }
        }
    }
}
fn write_log(message: &str) {
    use std::io::Write;
    let dir = glint_core::GlintConfig::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("media-diagnostics.log");
    // At most two 256 KiB files; no song titles, URLs, screenshots or audio are logged.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024) {
        let prev = dir.join("media-diagnostics.previous.log");
        let _ = std::fs::remove_file(&prev);
        if std::fs::rename(&path, prev).is_err() {
            return;
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let utc = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|t| t.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "{utc} {message}");
    }
}

fn coalesce_commands(commands: Vec<Command>) -> Vec<Command> {
    let mut result: Vec<Command> = Vec::with_capacity(commands.len());
    for command in commands {
        if matches!(command.command, MusicCommand::Seek(_))
            && result.last().is_some_and(|last| {
                matches!(last.command, MusicCommand::Seek(_))
                    && last.target == command.target
                    && last.policy == command.policy
            })
        {
            result.pop();
        }
        result.push(command);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn seek_drag_coalesces_without_dropping_transport_buttons() {
        let cmd = |command| Command {
            target: "Spotify.exe".into(),
            command,
            policy: MusicSettings::default(),
        };
        let commands = coalesce_commands(vec![
            cmd(MusicCommand::Seek(1.0)),
            cmd(MusicCommand::Seek(2.0)),
            cmd(MusicCommand::Next),
            cmd(MusicCommand::Seek(3.0)),
            cmd(MusicCommand::Seek(4.0)),
        ]);
        assert_eq!(
            commands.iter().map(|c| c.command).collect::<Vec<_>>(),
            vec![
                MusicCommand::Seek(2.0),
                MusicCommand::Next,
                MusicCommand::Seek(4.0)
            ]
        );
    }
    #[test]
    fn browsers_rejected_before_native_reads() {
        let policy = MusicSettings::default();
        for id in [
            "Chrome",
            "chrome.exe",
            "MSEdge",
            "firefox.exe",
            "308046b0af4a39cb",
        ] {
            assert!(!allowed(id, &clean_app_name(id), &policy));
        }
        assert!(allowed("Spotify.exe", "Spotify", &policy));
    }
    #[test]
    fn ignored_apps_also_have_no_subscriptions() {
        let mut p = MusicSettings::default();
        p.ignored_apps.push("Spotify.exe".into());
        assert!(!allowed("C:\\Apps\\Spotify.exe", "Spotify", &p));
    }
    #[test]
    fn timeline_flood_never_reads_metadata_or_playback() {
        for age in 0..1000 {
            assert_eq!(read_plan(TIME, true, age, age, age), 0);
        }
        assert_eq!(read_plan(TIME, true, 1000, 1000, 1000), TIME);
    }
    #[test]
    fn paused_netease_timeline_flood_stays_on_slow_cadence() {
        for age in 0..6000 {
            assert_eq!(read_plan(TIME, false, age, age, age), 0);
        }
        assert_eq!(read_plan(TIME, false, 6000, 6000, 6000), PLAY | TIME);
        assert_eq!(read_plan(PLAY, false, 250, 250, 250), PLAY | TIME);
        assert_eq!(read_plan(META, false, 250, 250, 250), ALL);
    }
    #[test]
    fn playback_changes_are_not_waiting_for_metadata_poll() {
        assert_eq!(read_plan(PLAY, false, 400, 400, 400), PLAY | TIME);
    }
    #[test]
    fn change_track_reads_all_after_burst_coalescing() {
        assert_eq!(read_plan(META, true, 249, 249, 249), 0);
        assert_eq!(read_plan(META, true, 250, 250, 250), ALL);
    }
    #[test]
    fn fallback_is_light_and_paused_is_slower() {
        assert_eq!(read_plan(0, true, 2000, 2000, 2000), PLAY | TIME);
        assert_eq!(read_plan(0, false, 2000, 2000, 2000), 0);
        assert_eq!(read_plan(0, false, 6000, 6000, 6000), PLAY | TIME);
    }
    #[test]
    fn no_event_publishers_eventually_refresh_metadata() {
        assert_eq!(read_plan(0, false, 30_000, 30_000, 30_000), ALL);
    }
    #[test]
    fn dirty_bursts_use_one_bounded_wakeup() {
        let (tx, rx) = mpsc::sync_channel(1);
        let s = Signal {
            bits: Arc::new(AtomicU8::new(0)),
            wake: tx,
        };
        for _ in 0..10000 {
            s.mark(TIME);
            s.mark(PLAY);
        }
        assert_eq!(s.take(), PLAY | TIME);
        assert_eq!(rx.try_iter().count(), 1);
        s.mark(META);
        assert_eq!(s.take(), META);
        assert_eq!(rx.try_iter().count(), 1);
    }
    #[test]
    fn retry_is_bounded_and_not_reset_by_event_flood() {
        assert_eq!(
            (1..=8).map(retry_ms).collect::<Vec<_>>(),
            vec![2000, 4000, 8000, 16000, 30000, 30000, 30000, 30000]
        );
    }
    #[test]
    fn cover_decode_skips_cached_and_coverless_fallback_but_allows_late_meta_event() {
        // Track change always decodes cover.
        assert!(should_decode_cover(true, true, true, false));
        assert!(should_decode_cover(true, false, false, false));
        // Explicit MediaPropertiesChanged refreshes cover even if an earlier stale thumbnail was cached
        // (e.g. NetEase emits new title with old thumbnail first, then updates thumbnail asynchronously).
        assert!(should_decode_cover(false, true, true, true));
        // 30s fallback polls never re-decode already-cached or already-attempted covers.
        assert!(!should_decode_cover(false, true, true, false));
        // Missing cover is retried on an explicit MediaPropertiesChanged event, not on 30s fallback.
        assert!(should_decode_cover(false, false, true, true));
        assert!(!should_decode_cover(false, false, true, false));
        // First attempt before cover_attempted is always allowed.
        assert!(should_decode_cover(false, false, false, false));
    }
    #[test]
    fn current_session_tracking_skipped_with_zero_or_one_music_player() {
        assert!(!should_track_current(0, ""));
        assert!(!should_track_current(1, ""));
        assert!(should_track_current(2, ""));
        assert!(!should_track_current(2, "Spotify.exe"));
    }
    #[test]
    fn entry_deadline_matches_read_plan_without_busy_spin() {
        let now = Instant::now();
        // Idle paused entry sleeps full 6s light poll interval.
        assert_eq!(
            entry_next_deadline(0, true, false, false, now, now, now).duration_since(now),
            Duration::from_millis(PAUSED_POLL_MS)
        );
        // Idle playing entry sleeps 2s light poll interval.
        assert_eq!(
            entry_next_deadline(0, true, true, false, now, now, now).duration_since(now),
            Duration::from_millis(PLAYING_POLL_MS)
        );
        // Pending timeline event on playing entry schedules at 1s.
        assert_eq!(
            entry_next_deadline(TIME, true, true, false, now, now, now).duration_since(now),
            Duration::from_millis(TIMELINE_MS)
        );
        // Pending metadata event schedules at 250ms coalesce window.
        assert_eq!(
            entry_next_deadline(META, true, false, false, now, now, now).duration_since(now),
            Duration::from_millis(EVENT_MS)
        );
    }
}
