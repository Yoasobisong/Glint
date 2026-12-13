use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use glint_core::usage_spec::{OffPeakPeriod, UsageSettings};
use glint_core::{
    AppSnapshot, GlintConfig, IslandState, PageKind, PricingTable, ProviderSnapshot, ThemeKind,
    TokenEntry, UsageAppEntry, UsageMetric, UsageMetricKind, UsageProviderId, UsageSnapshot,
};
use glint_platform::{SettingsPreviewOptions, render_settings_preview_with_options};
use glint_render::{GlassDrawParams, render_ui_offscreen};
use glint_ui::{
    UiViewState, compact_width_hint, compute_layout, compute_orb_uniforms, draw_island_ui,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory,
    ID2D1Factory1, ID2D1RenderTarget,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL_11_0};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_MAP_READ, D3D11_MAPPED_SUBRESOURCE, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING, D3D11CreateDevice,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGISurface};
use windows::core::Interface;

fn out_dir() -> PathBuf {
    if let Some(arg) = std::env::args().nth(1) {
        PathBuf::from(arg)
    } else {
        PathBuf::from(r"D:\PRJ\Glint\target\usage_audit")
    }
}

fn write_bmp(path: &Path, w: u32, h: u32, bgra: &[u8], backdrop: (u8, u8, u8)) {
    let mut rgb_topdown = vec![0u8; (w * h * 3) as usize];
    for y in 0..h as usize {
        for x in 0..w as usize {
            let si = (y * w as usize + x) * 4;
            let b = bgra[si] as f32 / 255.0;
            let g = bgra[si + 1] as f32 / 255.0;
            let r = bgra[si + 2] as f32 / 255.0;
            let a = bgra[si + 3] as f32 / 255.0;
            let inv = 1.0 - a;
            let ob = ((b + (backdrop.2 as f32 / 255.0) * inv).clamp(0.0, 1.0) * 255.0) as u8;
            let og = ((g + (backdrop.1 as f32 / 255.0) * inv).clamp(0.0, 1.0) * 255.0) as u8;
            let or = ((r + (backdrop.0 as f32 / 255.0) * inv).clamp(0.0, 1.0) * 255.0) as u8;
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

fn pct(id: &str, label: &str, percent: f64, reset_text: &str) -> UsageMetric {
    UsageMetric {
        id: id.into(),
        kind: UsageMetricKind::Percent,
        label: label.into(),
        percent: Some(percent),
        reset_text: reset_text.into(),
        ..Default::default()
    }
}

fn build_fixture() -> (GlintConfig, AppSnapshot) {
    let mut cfg = GlintConfig {
        theme: ThemeKind::Dark,
        ui_theme_mode: 2,
        ..GlintConfig::default()
    };
    cfg.usage_settings = UsageSettings::default();
    // Set nice wide size for AI Usage page (matching BrimDeck usage.png / details.png)
    for p in &mut cfg.page_sizes {
        if p.kind == PageKind::Usage {
            p.width_dip = 860.0;
            p.height_dip = 310.0;
        }
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(1_760_000_000);

    let mut claude = ProviderSnapshot::new(UsageProviderId::Claude);
    claude.plan = "max".into();
    claude.metrics = vec![
        pct("5h", "5 小时", 68.0, "2小时14分"),
        pct("7d", "7 天", 42.0, "4天6小时"),
    ];
    claude.entries = vec![
        TokenEntry {
            key: "c1".into(),
            timestamp_sec: now - 300,
            model: "claude-opus-4-6".into(),
            price_model: None,
            input: 320_000,
            cache_write: 140_000,
            cache_write_hour: 0,
            cache_read: 4_850_000,
            output: 92_000,
            reported_cost_usd: None,
        },
        TokenEntry {
            key: "c2".into(),
            timestamp_sec: now - 1_200,
            model: "claude-sonnet-4-6".into(),
            price_model: None,
            input: 410_000,
            cache_write: 95_000,
            cache_write_hour: 0,
            cache_read: 3_120_000,
            output: 128_000,
            reported_cost_usd: None,
        },
        TokenEntry {
            key: "c3".into(),
            timestamp_sec: now - 86_400 * 2,
            model: "claude-haiku-4-5".into(),
            price_model: None,
            input: 210_000,
            cache_write: 15_000,
            cache_write_hour: 0,
            cache_read: 640_000,
            output: 44_000,
            reported_cost_usd: None,
        },
    ];
    claude.usage_available = true;
    claude.last_seen_at_epoch = Some(now - 25);

    let mut codex = ProviderSnapshot::new(UsageProviderId::Codex);
    codex.plan = "plus".into();
    codex.metrics = vec![
        pct("5h", "5 小时", 24.0, "3小时42分"),
        pct("7d", "7 天", 19.0, "5天"),
    ];
    codex.entries = vec![
        TokenEntry {
            key: "x1".into(),
            timestamp_sec: now - 600,
            model: "gpt-5.4".into(),
            price_model: None,
            input: 280_000,
            cache_write: 0,
            cache_write_hour: 0,
            cache_read: 1_940_000,
            output: 65_000,
            reported_cost_usd: None,
        },
        TokenEntry {
            key: "x2".into(),
            timestamp_sec: now - 86_400 * 3,
            model: "gpt-5.3-codex".into(),
            price_model: None,
            input: 520_000,
            cache_write: 0,
            cache_write_hour: 0,
            cache_read: 4_200_000,
            output: 112_000,
            reported_cost_usd: None,
        },
    ];
    codex.usage_available = true;
    codex.last_seen_at_epoch = Some(now - 90);

    let mut ag = ProviderSnapshot::new(UsageProviderId::Antigravity);
    ag.plan = "pro".into();
    ag.metrics = vec![
        pct("gemini-pro", "Gemini · Pro", 35.0, "3小时12分"),
        pct("gemini-flash", "Gemini · Flash", 12.0, "3小时12分"),
        pct("claude-sonnet", "Claude · Sonnet", 76.0, "1小时40分"),
    ];
    ag.last_seen_at_epoch = Some(now - 15);

    let mut cursor = ProviderSnapshot::new(UsageProviderId::Cursor);
    cursor.plan = "pro".into();
    cursor.metrics = vec![
        pct("auto", "Auto", 55.0, "12天"),
        UsageMetric {
            id: "api".into(),
            kind: UsageMetricKind::Spend,
            label: "API 额度".into(),
            amount: Some(12.40),
            total: Some(20.0),
            currency: "USD".into(),
            reset_text: "12天".into(),
            ..Default::default()
        },
    ];
    cursor.last_seen_at_epoch = Some(now - 45);

    let mut ds_entry_ref = UsageAppEntry::new(5, UsageProviderId::DeepSeek);
    ds_entry_ref.balance_target = None;
    let mut deepseek = ProviderSnapshot::new(UsageProviderId::DeepSeek);
    deepseek.configurations = vec![ds_entry_ref.configuration_key()];
    deepseek.metrics = vec![UsageMetric {
        id: "balance".into(),
        kind: UsageMetricKind::Balance,
        label: "账户余额".into(),
        amount: Some(86.45),
        currency: "CNY".into(),
        ..Default::default()
    }];
    deepseek.last_seen_at_epoch = Some(now - 10);

    let mut snap = AppSnapshot::default();
    snap.clock_hhmm = "14:28".into();
    snap.usage = UsageSnapshot {
        providers_v2: vec![claude, codex, ag, cursor, deepseek],
        first_read_ended: true,
        pricing: PricingTable::default(),
        ..Default::default()
    };
    (cfg, snap)
}

fn dump_island(name: &str, cfg: &GlintConfig, data: &AppSnapshot, ui: &UiViewState, w_dip: f32, h_dip: f32) {
    dump_island_at(name,cfg,data,ui,w_dip,h_dip,0.5);
}

fn dump_island_at(name: &str, cfg: &GlintConfig, data: &AppSnapshot, ui: &UiViewState, w_dip: f32, h_dip: f32, time_sec:f32) {
    let mut cfg = cfg.clone();
    let mut found = false;
    for p in &mut cfg.page_sizes {
        if p.kind == PageKind::Usage {
            p.width_dip = w_dip;
            p.height_dip = h_dip;
            found = true;
        }
    }
    if !found {
        cfg.page_sizes.push(glint_core::PageSizePref {
            kind: PageKind::Usage,
            width_dip: w_dip,
            height_dip: h_dip,
        });
    }
    let mut state = IslandState::new(cfg.theme, cfg.expanded_refraction, cfg.music_page_enabled);
    state.set_visible_pages(&cfg.ordered_visible_pages());
    state.set_page_sizes(
        &cfg.page_sizes
            .iter()
            .map(|p| (p.kind, p.width_dip, p.height_dip))
            .collect::<Vec<_>>(),
    );
    state.set_compact_width(compact_width_hint(data, &cfg));
    state.set_edge_frame(cfg.collapsed_pref().edge, 1920.0, 1080.0);
    state.animations_enabled = cfg.animations_enabled;
    state.switch_page(PageKind::Usage, false);
    state.set_expanded(true);
    for _ in 0..80 {
        state.tick(0.016);
    }

    let dpi = 144u32; // 1.5x crisp DPI
    let s = dpi as f32 / 96.0;
    let cw = (state.canvas_width_dip * s).round() as u32;
    let ch = (state.canvas_height_dip * s).round() as u32;
    let layout = compute_layout(&state, 0);
    let pal = cfg.panel_palette();
    let m = state.metrics();
    let orbs = compute_orb_uniforms(&state, data, &cfg, s, time_sec);
    let params = GlassDrawParams {
        canvas_w_px: cw as f32,
        canvas_h_px: ch as f32,
        dpi_scale: s,
        tall_factor: m.tall_factor,
        time_sec,
        rect_left_px: layout.island.x * s,
        rect_top_px: layout.island.y * s,
        rect_w_px: layout.island.w * s,
        rect_h_px: layout.island.h * s,
        radius_top_px: layout.radius_top * s,
        radius_bot_px: layout.radius_bot * s,
        shoulder_px: layout.shoulder * s,
        refraction_mix: 0.0,
        is_glass: state.theme.is_glass(),
        is_light: state.theme.is_light(),
        shadow_opacity: 0.0,
        surface_top: pal.surface_top,
        surface_bot: pal.surface_bottom,
        rim_color: pal.rim,
        ripples: state.ripple_uniforms(),
        orbs,
        effects: glint_render::GlassEffects::from_palette(pal, state.edge, state.theme.is_glass()),
    };
    let bgra = render_ui_offscreen(cw, ch, dpi, &params, |f, d2d, p| {
        draw_island_ui(f, d2d, p, &state, data, &cfg, ui, cfg.wave_color(), time_sec);
    })
    .unwrap();

    let cx = ((layout.hit_bounds.x - 12.0) * s).floor().max(0.0) as u32;
    let cy = ((layout.hit_bounds.y - 6.0) * s).floor().max(0.0) as u32;
    let right = ((layout.hit_bounds.x + layout.hit_bounds.w + 12.0) * s)
        .ceil()
        .min(cw as f32) as u32;
    let bottom = ((layout.hit_bounds.y + layout.hit_bounds.h + 12.0) * s)
        .ceil()
        .min(ch as f32) as u32;
    let rw = right - cx;
    let rh = bottom - cy;
    let mut cropped = vec![0u8; (rw * rh * 4) as usize];
    for row in 0..rh {
        let src = (((cy + row) * cw + cx) * 4) as usize;
        let dst = (row * rw * 4) as usize;
        cropped[dst..dst + (rw * 4) as usize].copy_from_slice(&bgra[src..src + (rw * 4) as usize]);
    }
    let dir = out_dir();
    std::fs::create_dir_all(&dir).unwrap();
    write_bmp(&dir.join(format!("{name}.bmp")), rw, rh, &cropped, (0x1E, 0x22, 0x2B));
}

fn dump_settings(name: &str, cfg: &GlintConfig, tab: usize, scroll_y: f32, opts: &SettingsPreviewOptions) {
    unsafe {
        let w = 960u32;
        let h = 760u32;
        let mut dev = None;
        let mut ctx = None;
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            None,
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut dev),
            None,
            Some(&mut ctx),
        )
        .unwrap();
        let dev = dev.unwrap();
        let ctx = ctx.unwrap();
        let tex_desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            ..Default::default()
        };
        let mut tex = None;
        dev.CreateTexture2D(&tex_desc, None, Some(&mut tex)).unwrap();
        let tex = tex.unwrap();
        let dxgi_dev: IDXGIDevice = dev.cast().unwrap();
        let d2d_factory: ID2D1Factory1 =
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).unwrap();
        let d2d_dev = d2d_factory.CreateDevice(&dxgi_dev).unwrap();
        let d2d_ctx = d2d_dev
            .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
            .unwrap();
        let surf: IDXGISurface = tex.cast().unwrap();
        let bmp_props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
            ..Default::default()
        };
        let target_bmp = d2d_ctx.CreateBitmapFromDxgiSurface(&surf, Some(&bmp_props)).unwrap();
        d2d_ctx.SetTarget(&target_bmp);
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
        let rt: ID2D1RenderTarget = d2d_ctx.cast().unwrap();
        render_settings_preview_with_options(
            &rt,
            &dwrite,
            cfg,
            &Default::default(),
            tab,
            scroll_y,
            w as f32,
            h as f32,
            opts,
        )
        .unwrap();

        let mut staging_desc = tex_desc;
        staging_desc.Usage = D3D11_USAGE_STAGING;
        staging_desc.BindFlags = 0;
        staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut staging = None;
        dev.CreateTexture2D(&staging_desc, None, Some(&mut staging))
            .unwrap();
        let staging = staging.unwrap();
        ctx.CopyResource(&staging, &tex);
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .unwrap();
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        for row in 0..h as usize {
            let src = std::slice::from_raw_parts(
                (mapped.pData as *const u8).add(row * mapped.RowPitch as usize),
                (w * 4) as usize,
            );
            bgra[row * (w * 4) as usize..(row + 1) * (w * 4) as usize].copy_from_slice(src);
        }
        ctx.Unmap(&staging, 0);
        let dir = out_dir();
        std::fs::create_dir_all(&dir).unwrap();
        write_bmp(&dir.join(format!("{name}.bmp")), w, h, &bgra, (0x18, 0x18, 0x1A));
    }
}

fn now_for_fixture() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as i64
}

fn main() {
    let (mut cfg, data) = build_fixture();
    let ui = UiViewState::default();

    // 1. Expanded AI Usage: 4-column BrimDeck parity (Claude, Codex, Antigravity, Cursor)
    dump_island("01_usage_4cols_dark", &cfg, &data, &ui, 860.0, 310.0);

    // Live readings must not be dimmed by the restored-cache presentation.
    let mut live = data.clone();
    for provider in &mut live.usage.providers_v2 {
        provider.last_seen_at_epoch = None;
        provider.live_quota = true;
    }
    dump_island("10_usage_live_dark", &cfg, &live, &ui, 860.0, 310.0);

    // Footer regression: a missing price hangs a separate '+' next to the disclosure arrow.
    let mut unpriced = live.clone();
    let mut unknown = unpriced.usage.providers_v2[0].entries[0].clone();
    unknown.key = "unpriced-test".into();
    unknown.timestamp_sec = now_for_fixture();
    unknown.model = "unpriced-fixture-model".into();
    unknown.price_model = None;
    unpriced.usage.providers_v2[0].entries.push(unknown);
    let mut two = cfg.clone();
    two.usage_settings.apps.truncate(2);
    dump_island("11_footer_roomy_priced", &two, &live, &ui, 790.0, 310.0);
    dump_island("12_footer_roomy_unpriced", &two, &unpriced, &ui, 790.0, 310.0);
    dump_island("13_footer_default_unpriced", &cfg, &unpriced, &ui, 860.0, 310.0);
    dump_island("14_footer_dense_unpriced", &cfg, &unpriced, &ui, 760.0, 270.0);

    let mut syncing = live.clone();
    syncing.usage.syncing = true;
    dump_island_at("15_refresh_syncing_0", &cfg, &syncing, &ui, 860.0, 310.0, 0.0);
    dump_island_at("16_refresh_syncing_90", &cfg, &syncing, &ui, 860.0, 310.0, 0.25);
    dump_island_at("17_refresh_idle_0", &cfg, &live, &ui, 860.0, 310.0, 0.0);
    dump_island_at("18_refresh_idle_90", &cfg, &live, &ui, 860.0, 310.0, 0.25);
    let mut no_motion = cfg.clone();
    no_motion.animations_enabled = false;
    dump_island_at("19_refresh_no_motion_0", &no_motion, &syncing, &ui, 860.0, 310.0, 0.0);
    dump_island_at("20_refresh_no_motion_90", &no_motion, &syncing, &ui, 860.0, 310.0, 0.25);

    // 2. Expanded AI Usage with DeepSeek `充值 ›` + Claude active Off-Peak badge
    let mut cfg_ds = cfg.clone();
    cfg_ds.usage_settings.apps[0].off_peak = vec![OffPeakPeriod {
        start: 0,
        end: 24 * 60,
    }];
    let mut ds_entry = UsageAppEntry::new(5, UsageProviderId::DeepSeek);
    ds_entry.balance_target = None;
    ds_entry.enabled = true;
    cfg_ds.usage_settings.apps = vec![
        cfg_ds.usage_settings.apps[0].clone(),
        cfg_ds.usage_settings.apps[2].clone(),
        ds_entry,
    ];
    dump_island("02_usage_deepseek_offpeak", &cfg_ds, &data, &ui, 780.0, 290.0);

    // 3. Model Details wide 8-column table (details.png parity)
    let mut ui_details = UiViewState::default();
    ui_details.usage_model_details_open = true;
    ui_details.usage_model_days = 7;
    dump_island("03_model_details_wide", &cfg, &data, &ui_details, 840.0, 310.0);

    // 4. Model Details narrow 4-column table
    dump_island("04_model_details_narrow", &cfg, &data, &ui_details, 520.0, 240.0);

    // 5. Settings Page 8 (`配额与统计`): collapsed apps + expanded DeepSeek app
    let mut ds_cfg_entry = UsageAppEntry::new(5, UsageProviderId::DeepSeek);
    ds_cfg_entry.enabled = true;
    cfg.usage_settings.apps.push(ds_cfg_entry);
    dump_settings("05_settings_usage_page", &cfg, 8, 0.0, &SettingsPreviewOptions::default());

    let mut exp_opts = SettingsPreviewOptions::default();
    exp_opts.expanded_usage_app = Some(5);
    dump_settings("06_settings_usage_expanded", &cfg, 8, 340.0, &exp_opts);

    // 5b. Settings HSV Color Picker popup open on Codex (#98DBB0)
    let codex_id = cfg.usage_settings.apps[1].instance_id;
    let mut color_opts = SettingsPreviewOptions::default();
    color_opts.popup = Some(glint_platform::SettingsPreviewPopup::UsageAppTheme(codex_id));
    dump_settings("09_settings_hsv_color_picker", &cfg, 8, 220.0, &color_opts);

    // 6. Settings Page 15 (`模型价格`)
    dump_settings("07_settings_pricing_page", &cfg, 15, 0.0, &SettingsPreviewOptions::default());

    // 7. Collapsed pill: Claude & Codex as Rings + DeepSeek Harness (Dsh) as Figures (`¥86.45`)!
    let mut cfg_compact = cfg.clone();
    cfg_compact.compact_show_quota = true;
    cfg_compact.compact_show_clock = true;
    cfg_compact.compact_show_music = false;
    cfg_compact.compact_auto_width = true;
    let mut dsh_entry = UsageAppEntry::new(9, UsageProviderId::Dsh);
    dsh_entry.quota_appearance = glint_core::AppQuotaAppearance::Figures;
    dsh_entry.enabled = true;
    cfg_compact.usage_settings.apps = vec![
        cfg_compact.usage_settings.apps[0].clone(),
        cfg_compact.usage_settings.apps[1].clone(),
        dsh_entry,
    ];
    let mut data_compact = data.clone();
    let mut dsh_snap = ProviderSnapshot::new(UsageProviderId::Dsh);
    dsh_snap.live_quota = true;
    dsh_snap.metrics = vec![UsageMetric {
        id: "total:CNY".into(),
        kind: UsageMetricKind::Balance,
        label: "账户余额".into(),
        amount: Some(86.45),
        currency: "CNY".into(),
        ..Default::default()
    }];
    data_compact.usage.providers_v2.push(dsh_snap);
    {
        let mut st = IslandState::new(cfg_compact.theme, cfg_compact.expanded_refraction, cfg_compact.music_page_enabled);
        st.set_visible_pages(&cfg_compact.ordered_visible_pages());
        st.set_compact_width(compact_width_hint(&data_compact, &cfg_compact));
        st.set_edge_frame(cfg_compact.collapsed_pref().edge, 1920.0, 1080.0);
        st.set_expanded(false);
        for _ in 0..40 { st.tick(0.016); }
        let dpi = 144u32;
        let s = dpi as f32 / 96.0;
        let cw = (st.canvas_width_dip * s).round() as u32;
        let ch = (st.canvas_height_dip * s).round() as u32;
        let layout = compute_layout(&st, 0);
        let pal = cfg_compact.panel_palette();
        let m = st.metrics();
        let params = GlassDrawParams {
            canvas_w_px: cw as f32,
            canvas_h_px: ch as f32,
            dpi_scale: s,
            tall_factor: m.tall_factor,
            time_sec: 0.5,
            rect_left_px: layout.island.x * s,
            rect_top_px: layout.island.y * s,
            rect_w_px: layout.island.w * s,
            rect_h_px: layout.island.h * s,
            radius_top_px: layout.radius_top * s,
            radius_bot_px: layout.radius_bot * s,
            shoulder_px: layout.shoulder * s,
            refraction_mix: 0.0,
            is_glass: st.theme.is_glass(),
            is_light: st.theme.is_light(),
            shadow_opacity: 0.0,
            surface_top: pal.surface_top,
            surface_bot: pal.surface_bottom,
            rim_color: pal.rim,
            ripples: st.ripple_uniforms(),
            orbs: compute_orb_uniforms(&st, &data_compact, &cfg_compact, s, 0.5),
            effects: glint_render::GlassEffects::from_palette(pal, st.edge, st.theme.is_glass()),
        };
        let bgra = render_ui_offscreen(cw, ch, dpi, &params, |f, d2d, p| {
            draw_island_ui(f, d2d, p, &st, &data_compact, &cfg_compact, &ui, cfg_compact.wave_color(), 0.5);
        }).unwrap();
        let cx = ((layout.hit_bounds.x - 16.0) * s).floor().max(0.0) as u32;
        let cy = ((layout.hit_bounds.y - 4.0) * s).floor().max(0.0) as u32;
        let right = ((layout.hit_bounds.x + layout.hit_bounds.w + 16.0) * s).ceil().min(cw as f32) as u32;
        let bottom = ((layout.hit_bounds.y + layout.hit_bounds.h + 16.0) * s).ceil().min(ch as f32) as u32;
        let rw = right - cx;
        let rh = bottom - cy;
        let mut cropped = vec![0u8; (rw * rh * 4) as usize];
        for row in 0..rh {
            let src = (((cy + row) * cw + cx) * 4) as usize;
            let dst = (row * rw * 4) as usize;
            cropped[dst..dst + (rw * 4) as usize].copy_from_slice(&bgra[src..src + (rw * 4) as usize]);
        }
        let dir = out_dir();
        std::fs::create_dir_all(&dir).unwrap();
        write_bmp(&dir.join("08_compact_figures_and_rings.bmp"), rw, rh, &cropped, (0x1E, 0x22, 0x2B));
    }

    println!("Wrote AI Usage visual audit images to {}", out_dir().display());
}
