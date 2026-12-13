//! High-DPI GPU-rendered showcase generator for Glint's README.md.
//! Renders all 6 expanded pages, the collapsed lyrics+orbs island, and the Settings Center.
//!
//! Usage:
//!   cargo run --example readme_showcase -p glint-ui --offline -- target/readme_shots

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use glint_core::music::{LyricLine, MediaSource};
use glint_core::{
    ActiveTransferSnapshot, AgentPhase, AgentProvider, AgentSession, AppSnapshot, ClipEntry,
    Color4, CompactPart, CompactPartPref, ControlSwitchState, CoreTier, CpuCoreSample,
    DeviceBattery, DiskVolume, FrameSample, GlintConfig, GpuAdapterSample, GpuEngineSample,
    GpuKind, IslandState, LocalSendPeerInfo, MachineBattery, PageKind, PowerPart, PowerPlan,
    PowerSample, ProcEntry, ProviderSnapshot, ProviderUsage, ReadingState, StagedFile, ThemeKind,
    TransferPhase, UsageMetric, UsageMetricKind, UsageProviderId, UsageSnapshot,
};
use glint_render::{GlassDrawParams, GlassEffects, render_ui_offscreen};
use glint_ui::{
    UiViewState, compact_config_extent, compact_width_hint, compute_layout, compute_orb_uniforms,
    draw_island_ui,
};

/// Composite premultiplied BGRA onto a rich dark macOS/Win11-style ambient desktop gradient
/// so the Liquid Glass refraction, specular rim, and LocalSend conduit glow pop clearly.
fn write_bmp(path: &Path, w: u32, h: u32, bgra: &[u8]) {
    let mut rgb_topdown = vec![0u8; (w * h * 3) as usize];
    let wf = (w.max(1) - 1).max(1) as f32;
    let hf = (h.max(1) - 1).max(1) as f32;
    for y in 0..h as usize {
        let ny = y as f32 / hf;
        for x in 0..w as usize {
            let nx = x as f32 / wf;
            // Smooth midnight indigo-slate backdrop with two gentle aurora blooms
            let d1 = ((nx - 0.24).powi(2) + (ny - 0.22).powi(2)).sqrt();
            let d2 = ((nx - 0.78).powi(2) + (ny - 0.78).powi(2)).sqrt();
            let g1 = (-d1 * d1 * 4.2).exp();
            let g2 = (-d2 * d2 * 3.8).exp();
            let bg_r = (0.065 + 0.045 * nx + 0.095 * g1 + 0.045 * g2).clamp(0.0, 1.0);
            let bg_g = (0.082 + 0.032 * (1.0 - ny) + 0.068 * g1 + 0.085 * g2).clamp(0.0, 1.0);
            let bg_b = (0.135 + 0.065 * (1.0 - nx * 0.5) + 0.145 * g1 + 0.125 * g2).clamp(0.0, 1.0);

            let si = (y * w as usize + x) * 4;
            let b = bgra[si] as f32 / 255.0;
            let g = bgra[si + 1] as f32 / 255.0;
            let r = bgra[si + 2] as f32 / 255.0;
            let a = bgra[si + 3] as f32 / 255.0;
            let inv = 1.0 - a;

            let or = ((r + bg_r * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
            let og = ((g + bg_g * inv).clamp(0.0, 1.0) * 255.0).round() as u8;
            let ob = ((b + bg_b * inv).clamp(0.0, 1.0) * 255.0).round() as u8;

            let di = ((h as usize - 1 - y) * w as usize + x) * 3;
            rgb_topdown[di] = ob;
            rgb_topdown[di + 1] = og;
            rgb_topdown[di + 2] = or;
        }
    }
    let row_stride = ((w * 3 + 3) & !3) as usize;
    let img_size = row_stride * h as usize;
    let file_size = 54 + img_size;
    let mut hdr = [0u8; 54];
    hdr[0..2].copy_from_slice(b"BM");
    hdr[2..6].copy_from_slice(&(file_size as u32).to_le_bytes());
    hdr[10..14].copy_from_slice(&54u32.to_le_bytes());
    hdr[14..18].copy_from_slice(&40u32.to_le_bytes());
    hdr[18..22].copy_from_slice(&w.to_le_bytes());
    hdr[22..26].copy_from_slice(&h.to_le_bytes());
    hdr[26..28].copy_from_slice(&1u16.to_le_bytes());
    hdr[28..30].copy_from_slice(&24u16.to_le_bytes());
    hdr[34..38].copy_from_slice(&(img_size as u32).to_le_bytes());
    let mut f = File::create(path).unwrap();
    f.write_all(&hdr).unwrap();
    let pad = [0u8; 4];
    let pad_len = row_stride - (w * 3) as usize;
    for y in 0..h as usize {
        let start = y * (w * 3) as usize;
        f.write_all(&rgb_topdown[start..start + (w * 3) as usize])
            .unwrap();
        if pad_len > 0 {
            f.write_all(&pad[..pad_len]).unwrap();
        }
    }
}

/// Synthesize a crisp 128x128 gradient album cover (premultiplied BGRA) so the music card
/// and music page look rich without needing external asset files.
fn synth_album_cover(size: u32) -> std::sync::Arc<[u8]> {
    let mut buf = vec![0u8; (size * size * 4) as usize];
    let sf = size as f32;
    for y in 0..size {
        for x in 0..size {
            let nx = x as f32 / sf;
            let ny = y as f32 / sf;
            let dx = nx - 0.5;
            let dy = ny - 0.5;
            let r_dist = (dx * dx + dy * dy).sqrt();
            // Warm sunset magenta-to-indigo vinyl glow
            let disc = ((0.38 - r_dist) * 14.0).clamp(0.0, 1.0);
            let ring = (1.0 - ((r_dist - 0.14).abs() * 32.0).clamp(0.0, 1.0)) * 0.45;
            let red = (0.18 + 0.68 * (1.0 - ny) + 0.22 * disc + ring).clamp(0.0, 1.0);
            let grn = (0.12 + 0.30 * nx + 0.28 * (1.0 - r_dist) + ring * 0.8).clamp(0.0, 1.0);
            let blu = (0.36 + 0.52 * ny + 0.25 * (1.0 - nx) + ring).clamp(0.0, 1.0);
            let idx = ((y * size + x) * 4) as usize;
            buf[idx] = (blu * 255.0) as u8;
            buf[idx + 1] = (grn * 255.0) as u8;
            buf[idx + 2] = (red * 255.0) as u8;
            buf[idx + 3] = 255;
        }
    }
    buf.into()
}

fn showcase_snapshot() -> AppSnapshot {
    let mut d = AppSnapshot::default();
    d.clock_hhmm = "21:30".into();
    d.clock_hhmmss = "21:30:18".into();
    d.clock_date = "12月13日 周日".into();

    // ── Audio & Music ──────────────────────────────────────────────────────
    d.audio.sound_active = true;
    d.audio.levels = [0.42, 0.78, 0.94, 0.66, 0.82, 0.48];
    d.audio.playing = true;
    d.audio.has_session = true;
    d.audio.title = "夜に駆ける".into();
    d.audio.artist = "YOASOBI".into();
    d.audio.source_app = "网易云音乐".into();
    d.audio.cover_w = 128;
    d.audio.cover_h = 128;
    d.audio.cover_bgra = Some(synth_album_cover(128));
    d.audio.media.source_id = "cloudmusic.exe".into();
    d.audio.media.sources = vec![MediaSource {
        id: "cloudmusic.exe".into(),
        name: "网易云音乐".into(),
        playing: true,
    }];
    d.audio.media.album = "THE BOOK".into();
    d.audio.media.position_sec = 86.0;
    d.audio.media.duration_sec = 261.0;
    d.audio.media.track_age_sec = 12.0;
    d.audio.media.can_seek = true;
    d.audio.media.can_prev = true;
    d.audio.media.can_next = true;
    d.audio.media.can_play_pause = true;
    d.audio.media.lyrics = vec![
        LyricLine {
            time_ms: 72_000,
            text: "沈むように溶けてゆくように".into(),
        },
        LyricLine {
            time_ms: 79_000,
            text: "二人だけの空が広がる夜に".into(),
        },
        LyricLine {
            time_ms: 84_000,
            text: "騒がしい日々に笑えない君に 思い付く限り眩しい明日を".into(),
        },
        LyricLine {
            time_ms: 92_000,
            text: "明けない夜に落ちてゆく前に 僕の手を掴んでほら".into(),
        },
        LyricLine {
            time_ms: 100_000,
            text: "忘れてしまいたくて閉じ込めた日々も".into(),
        },
    ];

    // ── Controls ───────────────────────────────────────────────────────────
    d.controls.wifi_label = "Studio-5G".into();
    d.controls.wifi_connected = true;
    d.controls.wifi_state = ControlSwitchState::On;
    d.controls.bluetooth_on = true;
    d.controls.bluetooth_state = ControlSwitchState::On;
    d.controls.bt_connected_count = 2;
    d.controls.airplane_on = false;
    d.controls.airplane_state = ControlSwitchState::Off;
    d.controls.hotspot_on = false;
    d.controls.hotspot_state = ControlSwitchState::Off;
    d.controls.brightness_percent = 78;
    d.controls.brightness_supported = true;
    d.controls.brightness_reading = false;
    d.controls.dark_mode_on = true;
    d.controls.volume_percent = 64;
    d.controls.volume_muted = false;
    d.controls.power_plan = PowerPlan::Balanced;
    d.controls.batteries = vec![
        DeviceBattery {
            name: "PRO 2 LIGHTSPEED".into(),
            percent: 74,
            charging: false,
            kind_label: "鼠标".into(),
        },
        DeviceBattery {
            name: "WH-1000XM5".into(),
            percent: 88,
            charging: true,
            kind_label: "耳机".into(),
        },
    ];

    // ── Hardware Monitor ───────────────────────────────────────────────────
    d.monitor.sampled_at = 100.0;
    d.monitor.cpu_state = ReadingState::Ready;
    d.monitor.cpu_name = "AMD Ryzen 9 7945HX · 16 Cores".into();
    d.monitor.cpu_percent = 34.0;
    d.monitor.cpu_frequency_mhz = Some(4650.0);
    d.monitor.cpu_temperature = Some(61.0);
    d.monitor.cpu_cores = vec![
        42.0, 26.0, 54.0, 24.0, 31.0, 28.0, 38.0, 22.0, 19.0, 33.0, 27.0, 41.0, 58.0, 29.0, 35.0,
        44.0,
    ];
    d.monitor.cpu_history = (0..40)
        .map(|i| 0.28 + 0.12 * ((i as f32) * 0.35).sin())
        .collect();
    d.monitor.cpu_topology = d
        .monitor
        .cpu_cores
        .iter()
        .enumerate()
        .map(|(i, v)| CpuCoreSample {
            id: i,
            processor_group: 0,
            logical_number: i as u8,
            group: usize::from(i >= 12),
            number: if i < 12 { i / 2 + 1 } else { i - 11 },
            tier: if i < 12 {
                CoreTier::Performance
            } else {
                CoreTier::Efficiency
            },
            thread: if i < 12 { Some(i % 2 + 1) } else { None },
            usage_percent: Some(*v),
            frequency_mhz: Some(if i < 12 { 4650.0 } else { 3100.0 }),
            ..Default::default()
        })
        .collect();

    d.monitor.mem_state = ReadingState::Ready;
    d.monitor.mem_used_gb = 16.4;
    d.monitor.mem_total_gb = 32.0;
    d.monitor.mem_percent = 51.2;
    d.monitor.mem_cached_gb = Some(6.1);
    d.monitor.mem_commit_used_gb = Some(20.8);
    d.monitor.mem_commit_limit_gb = Some(40.0);
    d.monitor.mem_history = (0..40).map(|i| 0.49 + 0.03 * ((i as f32) * 0.2).sin()).collect();

    d.monitor.gpus = vec![GpuAdapterSample {
        key: "rtx-4070".into(),
        kind: GpuKind::Discrete,
        state: ReadingState::Ready,
        source: "NVML · 显卡驱动".into(),
        name: "NVIDIA GeForce RTX 4070".into(),
        short_name: "RTX 4070".into(),
        util_percent: 24.0,
        driver_percent: Some(24.0),
        windows_percent: Some(22.0),
        vram_used_gb: 3.8,
        vram_total_gb: 12.0,
        vram_available: true,
        temperature: Some(54.0),
        board_watts: Some(46.0),
        history: (0..40)
            .map(|i| 0.22 + 0.07 * ((i as f32) * 0.28).cos())
            .collect(),
        engines: vec![
            GpuEngineSample {
                name: "3D".into(),
                percent: 22.0,
            },
            GpuEngineSample {
                name: "复制".into(),
                percent: 4.0,
            },
            GpuEngineSample {
                name: "视频解码".into(),
                percent: 9.0,
            },
        ],
        ..Default::default()
    }];

    d.monitor.net_state = ReadingState::Ready;
    d.monitor.net_down_kbps = 14_800.0;
    d.monitor.net_up_kbps = 1_920.0;
    d.monitor.net_totals = Some((4.82e9, 6.4e8));
    d.monitor.net_down_history = (0..40)
        .map(|i| 0.18 + 0.28 * (((i as f32) * 0.42).sin().abs()))
        .collect();
    d.monitor.net_up_history = (0..40)
        .map(|i| 0.06 + 0.12 * (((i as f32) * 0.31).cos().abs()))
        .collect();

    d.monitor.disk_state = ReadingState::Ready;
    d.monitor.disks = vec![
        DiskVolume {
            mount: "C:".into(),
            name: "系统 NVMe".into(),
            used_gb: 248.0,
            total_gb: 512.0,
            physical_id: Some(0),
            temperature: Some(42.0),
            ..Default::default()
        },
        DiskVolume {
            mount: "D:".into(),
            name: "工程盘".into(),
            used_gb: 386.0,
            total_gb: 1024.0,
            physical_id: Some(1),
            temperature: Some(39.0),
            ..Default::default()
        },
    ];

    d.monitor.process_state = ReadingState::Ready;
    d.monitor.top_cpu_procs = [
        ("rust-analyzer", 11.4, 840.0),
        ("Glint", 1.8, 42.0),
        ("CloudMusic", 2.4, 290.0),
        ("Chrome", 6.2, 1120.0),
    ]
    .iter()
    .enumerate()
    .map(|(i, (name, cpu, mem))| ProcEntry {
        pid: 1000 + i as u32,
        name: (*name).into(),
        exe_path: String::new(),
        cpu_percent: *cpu,
        mem_mb: *mem,
        icon_bgra: None,
        created_at: 100 + i as u64,
        members: vec![(1000 + i as u32, 100 + i as u64)],
        cpu_available: true,
        memory_available: true,
    })
    .collect();
    d.monitor.top_mem_procs = d.monitor.top_cpu_procs.clone();

    d.monitor.power = PowerSample {
        state: ReadingState::Ready,
        watts: 82.0,
        estimated: false,
        parts: vec![
            PowerPart {
                key: "cpu".into(),
                name: "CPU".into(),
                watts: 36.0,
                source: "RAPL".into(),
            },
            PowerPart {
                key: "gpu".into(),
                name: "GPU".into(),
                watts: 46.0,
                source: "NVML".into(),
            },
        ],
        ..Default::default()
    };
    d.monitor.battery = Some(MachineBattery {
        percent: 86.0,
        charging: true,
        on_ac: true,
        ..Default::default()
    });
    d.monitor.frames = FrameSample {
        state: ReadingState::Ready,
        fps: 165.0,
        app: "Desktop DWM".into(),
        refresh_hz: Some(165.0),
        ..Default::default()
    };
    for i in 0..60 {
        let at = 41.0 + i as f64;
        let t = i as f32;
        d.monitor.cpu_track.push(at, Some(34.0 + (t * 0.35).sin() * 10.0));
        d.monitor.gpus[0]
            .track
            .push(at, Some(24.0 + (t * 0.28).cos() * 6.0));
        d.monitor.gpus[0]
            .windows_track
            .push(at, Some(22.0 + (t * 0.28).cos() * 5.0));
        d.monitor
            .net_down_track
            .push(at, Some(1.48e7 + (t * 0.25).sin() * 6.0e6));
        d.monitor
            .net_up_track
            .push(at, Some(1.92e6 + (t * 0.22).cos() * 6.0e5));
        d.monitor
            .power
            .history
            .push(at, Some(82.0 + (t * 0.25).sin() * 11.0));
        d.monitor
            .frames
            .history
            .push(at, Some(165.0 - (t * 0.2).sin().abs() * 4.0));
    }

    // ── Hub & LocalSend ────────────────────────────────────────────────────
    d.hub.localsend_active = true;
    d.hub.localsend_alias = "Glint-PC".into();
    d.hub.localsend_port = 53317;
    d.hub.localsend_peers = vec![
        LocalSendPeerInfo {
            fingerprint: "peer-iphone".into(),
            alias: "iPhone 16 Pro".into(),
            device_model: "iOS".into(),
            mobile: true,
            ip: "192.168.1.42".into(),
            port: 53317,
            https: true,
        },
        LocalSendPeerInfo {
            fingerprint: "peer-mac".into(),
            alias: "MacBook Pro".into(),
            device_model: "macOS".into(),
            mobile: false,
            ip: "192.168.1.18".into(),
            port: 53317,
            https: true,
        },
    ];
    d.hub.active_transfer = Some(ActiveTransferSnapshot {
        peer_fingerprint: "peer-iphone".into(),
        peer_alias: "iPhone 16 Pro".into(),
        incoming: true,
        phase: TransferPhase::Running,
        fraction: 0.68,
        label: "正在接收 Glint_v0.9_Demo.mp4 (68%)".into(),
        outcome: String::new(),
    });
    d.hub.files = vec![
        StagedFile {
            id: 1,
            name: "liquid_glass.hlsl".into(),
            path: PathBuf::from(r"D:\PRJ\Glint\shaders\liquid_glass.hlsl"),
            size_bytes: 18_432,
            is_dir: false,
            item_count: 0,
            date_label: "刚刚".into(),
            fresh_label: Some("新".into()),
            missing: false,
            accent_hex: 0x38BDF8,
        },
        StagedFile {
            id: 2,
            name: "Glint_Release_x64.zip".into(),
            path: PathBuf::from(r"D:\PRJ\Glint\Glint_Release_x64.zip"),
            size_bytes: 4_820_000,
            is_dir: false,
            item_count: 0,
            date_label: "5 分钟前".into(),
            fresh_label: None,
            missing: false,
            accent_hex: 0xF59E0B,
        },
    ];
    d.hub.clips = vec![
        ClipEntry {
            id: 1,
            preview: "cargo build --release -p glint-app".into(),
            full_text: "cargo build --release -p glint-app".into(),
            time_label: "2 分钟前".into(),
            kind_label: "代码".into(),
            source_app: "Windows Terminal".into(),
            lines: 1,
            pinned: true,
            ..Default::default()
        },
        ClipEntry {
            id: 2,
            preview: "https://github.com/Yoasobisong/Glint".into(),
            full_text: "https://github.com/Yoasobisong/Glint".into(),
            time_label: "12 分钟前".into(),
            kind_label: "链接".into(),
            source_app: "Edge".into(),
            lines: 1,
            ..Default::default()
        },
    ];

    // ── AI Usage ───────────────────────────────────────────────────────────
    d.usage = UsageSnapshot {
        providers: vec![
            ProviderUsage {
                name: "Claude".into(),
                plan_badge: "Max".into(),
                color: Color4::from_hex(0xE5A385, 1.0),
                today_tokens: 482_000,
                week_tokens: 3_120_000,
                month_tokens: 11_400_000,
                today_cost_usd: 4.82,
                week_cost_usd: 31.40,
                month_cost_usd: 112.60,
                sessions_7d: 18,
                quota_fraction: Some(0.42),
                status_label: "5h 窗口 42% · 2h 后重置".into(),
                primary_label: "5h 窗口".into(),
                primary_value: "42%".into(),
                primary_sub: "2h 15m 后重置".into(),
                primary_frac: Some(0.42),
                secondary_label: "7日额度".into(),
                secondary_value: "61%".into(),
                secondary_sub: "周四重置".into(),
                secondary_frac: Some(0.61),
                top_models: Vec::new(),
            },
            ProviderUsage {
                name: "Codex".into(),
                plan_badge: "Plus".into(),
                color: Color4::from_hex(0x98DBB0, 1.0),
                today_tokens: 215_000,
                week_tokens: 1_540_000,
                month_tokens: 5_200_000,
                today_cost_usd: 1.95,
                week_cost_usd: 14.20,
                month_cost_usd: 48.90,
                sessions_7d: 11,
                quota_fraction: Some(0.28),
                status_label: "5h 窗口 28%".into(),
                primary_label: "5h 窗口".into(),
                primary_value: "28%".into(),
                primary_sub: "3h 40m 后重置".into(),
                primary_frac: Some(0.28),
                secondary_label: "7日额度".into(),
                secondary_value: "35%".into(),
                secondary_sub: "周一重置".into(),
                secondary_frac: Some(0.35),
                top_models: Vec::new(),
            },
            ProviderUsage {
                name: "Antigravity".into(),
                plan_badge: "Pro".into(),
                color: Color4::from_hex(0x9CB9FF, 1.0),
                today_tokens: 640_000,
                week_tokens: 4_280_000,
                month_tokens: 14_800_000,
                today_cost_usd: 0.0,
                week_cost_usd: 0.0,
                month_cost_usd: 0.0,
                sessions_7d: 26,
                quota_fraction: Some(0.31),
                status_label: "Gemini Pro 剩余 69%".into(),
                primary_label: "Gemini Pro".into(),
                primary_value: "69%".into(),
                primary_sub: "配额充足".into(),
                primary_frac: Some(0.69),
                secondary_label: "Flash".into(),
                secondary_value: "88%".into(),
                secondary_sub: "高速通道".into(),
                secondary_frac: Some(0.88),
                top_models: Vec::new(),
            },
        ],
        total_today_tokens: 1_337_000,
        total_week_tokens: 8_940_000,
        total_month_tokens: 31_400_000,
        total_week_cost_usd: 45.60,
        first_read_ended: true,
        providers_v2: vec![
            ProviderSnapshot {
                id: UsageProviderId::Claude,
                plan: "Max".into(),
                status: "ready".into(),
                status_label: "实时同步".into(),
                live_quota: true,
                usage_available: true,
                usage_complete: true,
                metrics: vec![
                    UsageMetric {
                        id: "5h".into(),
                        kind: UsageMetricKind::Percent,
                        label: "5 小时窗口".into(),
                        window_minutes: Some(300),
                        percent: Some(42.0),
                        note: "2h 15m 后重置".into(),
                        ..Default::default()
                    },
                    UsageMetric {
                        id: "7d".into(),
                        kind: UsageMetricKind::Percent,
                        label: "每周额度".into(),
                        window_minutes: Some(10080),
                        percent: Some(61.0),
                        note: "周四重置".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            ProviderSnapshot {
                id: UsageProviderId::Codex,
                plan: "Plus".into(),
                status: "ready".into(),
                status_label: "实时同步".into(),
                live_quota: true,
                usage_available: true,
                usage_complete: true,
                metrics: vec![
                    UsageMetric {
                        id: "5h".into(),
                        kind: UsageMetricKind::Percent,
                        label: "5 小时窗口".into(),
                        window_minutes: Some(300),
                        percent: Some(28.0),
                        note: "3h 40m 后重置".into(),
                        ..Default::default()
                    },
                    UsageMetric {
                        id: "7d".into(),
                        kind: UsageMetricKind::Percent,
                        label: "每周额度".into(),
                        window_minutes: Some(10080),
                        percent: Some(35.0),
                        note: "周一重置".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            ProviderSnapshot {
                id: UsageProviderId::Antigravity,
                plan: "Pro".into(),
                status: "ready".into(),
                status_label: "实时同步".into(),
                live_quota: true,
                usage_available: true,
                usage_complete: true,
                metrics: vec![
                    UsageMetric {
                        id: "pro".into(),
                        kind: UsageMetricKind::Percent,
                        label: "Gemini Pro".into(),
                        window_minutes: Some(300),
                        percent: Some(31.0),
                        note: "剩余 69%".into(),
                        ..Default::default()
                    },
                    UsageMetric {
                        id: "flash".into(),
                        kind: UsageMetricKind::Percent,
                        label: "Flash".into(),
                        window_minutes: Some(300),
                        percent: Some(12.0),
                        note: "高速通道".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    // ── AI Agents ──────────────────────────────────────────────────────────
    d.agents.sessions = vec![
        AgentSession {
            key: "ag-1".into(),
            provider: AgentProvider::Claude,
            phase: AgentPhase::Tool,
            title: "优化液态玻璃 LocalSend 底部光带着色器".into(),
            directory: "D:\\PRJ\\Glint".into(),
            model: "Claude Opus 4".into(),
            effort: "high".into(),
            status_detail: "cargo test -p glint-render".into(),
            resume_command: "claude --resume ag-1".into(),
            duration_sec: 42,
            age_sec: 1,
            updated_epoch_sec: 1000,
            output_tokens_per_sec: Some(68.4),
            reported_progress: Some(0.72),
            ..Default::default()
        },
        AgentSession {
            key: "ag-2".into(),
            provider: AgentProvider::Codex,
            phase: AgentPhase::Thinking,
            title: "全盘快速搜索 ReadDirectoryChangesW 增量监听".into(),
            directory: "D:\\PRJ\\Glint".into(),
            model: "Codex".into(),
            effort: "medium".into(),
            status_detail: "正在检查索引缓存持久化".into(),
            resume_command: "codex resume ag-2".into(),
            duration_sec: 28,
            age_sec: 2,
            updated_epoch_sec: 999,
            output_tokens_per_sec: Some(92.1),
            reported_progress: Some(0.55),
            ..Default::default()
        },
        AgentSession {
            key: "ag-3".into(),
            provider: AgentProvider::Antigravity,
            phase: AgentPhase::Done,
            title: "网易云 CDP 实时歌词同步与封面刷新修复".into(),
            directory: "D:\\PRJ\\Glint".into(),
            model: "Gemini Pro".into(),
            effort: "".into(),
            status_detail: "已完成 · 127 tests passed".into(),
            resume_command: "agy open ag-3".into(),
            duration_sec: 95,
            age_sec: 180,
            updated_epoch_sec: 820,
            ..Default::default()
        },
    ];

    d
}

fn build_state(cfg: &GlintConfig, data: &AppSnapshot, page: PageKind, expanded: bool) -> IslandState {
    let mut state = IslandState::new(cfg.theme, cfg.expanded_refraction, cfg.music_page_enabled);
    state.hover_to_expand = cfg.hover_to_expand;
    state.set_visible_pages(&cfg.ordered_visible_pages());
    state.set_page_sizes(
        &cfg.page_sizes
            .iter()
            .map(|p| (p.kind, p.width_dip, p.height_dip))
            .collect::<Vec<_>>(),
    );
    state.apply_motion_prefs(
        cfg.animations_enabled,
        cfg.anim_duration_ms,
        cfg.expand_delay_ms,
        cfg.collapse_delay_ms,
        cfg.collapsed_height_dip,
    );
    state.apply_compact_style(cfg.compact_style, cfg.collapsed_width_dip);
    state.set_compact_width(compact_width_hint(data, cfg));
    state.set_edge_frame(cfg.collapsed_pref().edge, 1920.0, 1080.0);
    state.set_compact_depth(compact_config_extent(data, cfg).1);
    state.set_live_audio(cfg.audio_wave_enabled && data.audio.sound_active, data.audio.levels);
    state.switch_page(page, false);
    if expanded {
        state.set_expanded(true);
    }
    // Settle all springs cleanly
    for _ in 0..90 {
        state.tick(1.0 / 60.0);
    }
    state
}

fn render_shot(
    out_dir: &Path,
    name: &str,
    state: &IslandState,
    data: &AppSnapshot,
    cfg: &GlintConfig,
    ui: &UiViewState,
    transfer_uniform: [f32; 4],
) {
    let dpi = 192u32; // Crisp 2x HiDPI
    let s = dpi as f32 / 96.0;
    let w = (state.canvas_width_dip * s).round() as u32;
    let h = (state.canvas_height_dip * s).round() as u32;
    let active_orbs =
        if cfg.agent_show_orbs && (!state.expanded || cfg.agent_expanded_vertical_orbs) {
            data.agents.active_count()
        } else {
            0
        };
    let layout = compute_layout(state, active_orbs);
    let pal = cfg.panel_palette();
    let m = state.metrics();
    let orbs = compute_orb_uniforms(state, data, cfg, s, 1.2);
    let mut effects = GlassEffects::from_palette(pal, state.edge, state.theme.is_glass());
    effects.transfer = transfer_uniform;
    let params = GlassDrawParams {
        canvas_w_px: w as f32,
        canvas_h_px: h as f32,
        dpi_scale: s,
        tall_factor: m.tall_factor,
        time_sec: 1.2,
        rect_left_px: layout.island.x * s,
        rect_top_px: layout.island.y * s,
        rect_w_px: layout.island.w * s,
        rect_h_px: layout.island.h * s,
        radius_top_px: layout.radius_top * s,
        radius_bot_px: layout.radius_bot * s,
        shoulder_px: layout.shoulder * s,
        refraction_mix: 0.45,
        is_glass: state.theme.is_glass(),
        is_light: state.theme.is_light(),
        shadow_opacity: 0.85,
        surface_top: pal.surface_top,
        surface_bot: pal.surface_bottom,
        rim_color: pal.rim,
        ripples: state.ripple_uniforms(),
        orbs,
        effects,
    };

    let bgra = render_ui_offscreen(w, h, dpi, &params, |f, d2d, p| {
        draw_island_ui(f, d2d, p, state, data, cfg, ui, cfg.wave_color(), 1.2);
    })
    .unwrap();

    // Generous breathing padding so liquid glass rim, orbs, and bottom conduit glow aren't clipped
    let pad_x = 28.0;
    let pad_top = 18.0;
    let pad_bot = 28.0;
    let cx = ((layout.hit_bounds.x - pad_x) * s).floor().max(0.0) as u32;
    let cy = ((layout.hit_bounds.y - pad_top) * s).floor().max(0.0) as u32;
    let right = ((layout.hit_bounds.x + layout.hit_bounds.w + pad_x) * s)
        .ceil()
        .min(w as f32) as u32;
    let bottom = ((layout.hit_bounds.y + layout.hit_bounds.h + pad_bot) * s)
        .ceil()
        .min(h as f32) as u32;
    let cw = right - cx;
    let ch = bottom - cy;
    let mut cropped = vec![0u8; (cw * ch * 4) as usize];
    for row in 0..ch {
        let src_off = (((cy + row) * w + cx) * 4) as usize;
        let dst_off = (row * cw * 4) as usize;
        cropped[dst_off..dst_off + (cw * 4) as usize]
            .copy_from_slice(&bgra[src_off..src_off + (cw * 4) as usize]);
    }
    let path = out_dir.join(format!("{name}.bmp"));
    write_bmp(&path, cw, ch, &cropped);
    println!("rendered {name}.bmp ({cw}x{ch})");
}

fn main() {
    let out_dir = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target/readme_shots"));
    std::fs::create_dir_all(&out_dir).unwrap();

    let mut cfg = GlintConfig::default();
    cfg.theme = ThemeKind::Glass;
    cfg.music_page_enabled = true;
    cfg.music.show_lyrics = true;
    cfg.music.compact_cover = true;
    cfg.music.lyric_auto_width = true;
    cfg.music.netease_full_control = true;
    cfg.agent_show_orbs = true;
    cfg.agent_expanded_vertical_orbs = true;
    cfg.audio_wave_enabled = true;

    let data = showcase_snapshot();
    let ui = UiViewState::default();

    // 1. Controls
    let st_ctrl = build_state(&cfg, &data, PageKind::Controls, true);
    render_shot(&out_dir, "01-controls", &st_ctrl, &data, &cfg, &ui, [0.0; 4]);

    // 2. Hardware Monitor
    let st_mon = build_state(&cfg, &data, PageKind::Monitor, true);
    render_shot(&out_dir, "02-monitor", &st_mon, &data, &cfg, &ui, [0.0; 4]);

    // 3. Hub & LocalSend with active GPU Liquid Conduit glow along the bottom edge
    let st_hub = build_state(&cfg, &data, PageKind::Hub, true);
    render_shot(
        &out_dir,
        "03-hub-localsend",
        &st_hub,
        &data,
        &cfg,
        &ui,
        [2.0, 0.68, 1.0, 0.0],
    );

    // 4. AI Usage Dashboard
    let st_usage = build_state(&cfg, &data, PageKind::Usage, true);
    render_shot(&out_dir, "04-usage", &st_usage, &data, &cfg, &ui, [0.0; 4]);

    // 5. AI Agents + 3D Liquid Glass Orbs
    let st_agents = build_state(&cfg, &data, PageKind::Agents, true);
    render_shot(&out_dir, "05-agents", &st_agents, &data, &cfg, &ui, [0.0; 4]);

    // 6. Dedicated Music Page with Synced Lyrics
    let st_music = build_state(&cfg, &data, PageKind::Music, true);
    render_shot(&out_dir, "06-music", &st_music, &data, &cfg, &ui, [0.0; 4]);

    // 7. Collapsed Dynamic Island (Synced Lyrics + Audio Wave + Clock + AI Rings + Floating Orbs)
    let mut cfg_col = cfg.clone();
    cfg_col.collapsed_width_dip = 480.0;
    if let Some(cp) = cfg_col.basic.collapsed.first_mut() {
        cp.width = 480.0;
        cp.parts = vec![
            CompactPartPref {
                part: CompactPart::Music,
                shown: true,
            },
            CompactPartPref {
                part: CompactPart::Equalizer,
                shown: true,
            },
            CompactPartPref {
                part: CompactPart::Clock,
                shown: true,
            },
            CompactPartPref {
                part: CompactPart::Rings,
                shown: true,
            },
        ];
    }
    let st_col = build_state(&cfg_col, &data, PageKind::Controls, false);
    render_shot(
        &out_dir,
        "07-collapsed-lyrics",
        &st_col,
        &data,
        &cfg_col,
        &ui,
        [0.0; 4],
    );

}
