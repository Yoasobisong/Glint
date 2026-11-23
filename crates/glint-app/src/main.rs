#![windows_subsystem = "windows"]

use std::time::Instant;

use glint_core::{GlintConfig, IslandState};
use glint_platform::{
    DragWatcher, PlatformEvent, SingleInstanceGuard, TrayAction, TrayIcon, WindowHost,
    enable_per_monitor_dpi,
};
use glint_render::{GlassDrawParams, RenderContext};
use glint_ui::shell::compute_layout;
use glint_ui::{HitTarget, draw_island_ui, hit_test};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::WindowsAndMessaging::{
    MsgWaitForMultipleObjects, QS_ALLINPUT,
};

fn log_line(msg: &str) {
    let path = GlintConfig::default_path()
        .parent()
        .map(|p| p.join("glint.log"))
        .unwrap_or_else(|| std::path::PathBuf::from("glint.log"));
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        use std::io::Write;
        let _ = writeln!(f, "{msg}");
    }
}

fn main() {
    let _instance = match SingleInstanceGuard::acquire() {
        Some(g) => g,
        None => {
            log_line("Already running; exiting duplicate instance.");
            return;
        }
    };

    enable_per_monitor_dpi();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    log_line("=== Glint startup ===");
    if let Err(err) = run_app() {
        log_line(&format!("FATAL run_app error: {err:?}"));
    }

    unsafe {
        CoUninitialize();
    }
}

fn run_app() -> windows::core::Result<()> {
    let config_path = GlintConfig::default_path();
    let mut config = GlintConfig::load_or_default(&config_path);

    let mut host = WindowHost::create(
        IslandState::MAX_CANVAS_WIDTH,
        IslandState::MAX_CANVAS_HEIGHT,
        config.top_margin_dip,
    )?;
    let _drag_watcher = DragWatcher::install(host.hwnd());
    let tray = TrayIcon::new(host.hwnd());

    let (px_w, px_h) = host.pixel_size();
    let (sx0, sy0) = host.screen_origin();
    log_line(&format!(
        "Window created hwnd={:?} origin=({},{}) px={}x{} dpi={}",
        host.hwnd().0,
        sx0,
        sy0,
        px_w,
        px_h,
        host.monitor().dpi
    ));
    let mut renderer = RenderContext::new(host.hwnd(), px_w, px_h, host.monitor().dpi)?;
    log_line(&format!(
        "RenderContext ready; live_backdrop={}",
        renderer.has_live_backdrop()
    ));
    let mut state = IslandState::new(
        config.theme,
        config.expanded_refraction,
        config.music_page_enabled,
    );

    let start_time = Instant::now();
    let mut last_tick = Instant::now();
    let mut events = Vec::with_capacity(16);
    let mut hovered_pt: Option<(f32, f32)> = None;
    let mut dirty = true;
    let mut animating = true;
    let mut running = true;
    let mut frames_rendered: u64 = 0;

    while running {
        if !host.pump_events(&mut events) {
            break;
        }

        for ev in events.drain(..) {
            match ev {
                PlatformEvent::Quit => {
                    running = false;
                }
                PlatformEvent::MouseMove { x_dip, y_dip } => {
                    hovered_pt = Some((x_dip, y_dip));
                    let over = hit_test(&state, x_dip, y_dip) != HitTarget::Outside;
                    if state.hovered != over {
                        state.set_hovered(over);
                        dirty = true;
                    } else if state.expanded {
                        dirty = true;
                    }
                }
                PlatformEvent::MouseLeave => {
                    hovered_pt = None;
                    if state.hovered {
                        state.set_hovered(false);
                        dirty = true;
                    }
                }
                PlatformEvent::LeftClick { x_dip, y_dip } => {
                    match hit_test(&state, x_dip, y_dip) {
                        HitTarget::CollapsedPill => {
                            let layout = compute_layout(&state);
                            let u = ((x_dip - layout.island.x) / layout.island.w).clamp(0.0, 1.0);
                            let v = ((y_dip - layout.island.y) / layout.island.h).clamp(0.0, 1.0);
                            state.trigger_click_ripple(u, v);
                            state.set_expanded(true);
                            host.set_outside_click_watch(true);
                            dirty = true;
                        }
                        HitTarget::Tab(page) => {
                            // Strictly NO click ripple on page switch!
                            state.switch_page(page, false);
                            dirty = true;
                        }
                        HitTarget::CycleTheme => {
                            config.theme = state.cycle_theme();
                            let _ = config.save(&config_path);
                            dirty = true;
                        }
                        HitTarget::ToggleWave => {
                            state.demo_audio_active = !state.demo_audio_active;
                            dirty = true;
                        }
                        HitTarget::Collapse => {
                            state.set_expanded(false);
                            host.set_outside_click_watch(false);
                            dirty = true;
                        }
                        HitTarget::Body { u, v } => {
                            state.trigger_click_ripple(u, v);
                            dirty = true;
                        }
                        HitTarget::Outside => {}
                    }
                }
                PlatformEvent::RightClick { .. } | PlatformEvent::TrayRightClick => {
                    if let Some(action) = tray.show_context_menu(
                        state.expanded,
                        state.theme,
                        state.expanded_refraction,
                        state.music_page_enabled,
                        state.demo_audio_active,
                    ) {
                        match action {
                            TrayAction::ToggleExpand => {
                                let next = !state.expanded;
                                state.set_expanded(next);
                                host.set_outside_click_watch(next);
                            }
                            TrayAction::SetTheme(t) => {
                                state.theme = t;
                                config.theme = t;
                                let _ = config.save(&config_path);
                            }
                            TrayAction::ToggleExpandedRefraction => {
                                state.expanded_refraction = !state.expanded_refraction;
                                config.expanded_refraction = state.expanded_refraction;
                                let _ = config.save(&config_path);
                            }
                            TrayAction::ToggleMusicPage => {
                                let next = !state.music_page_enabled;
                                state.set_music_page_enabled(next);
                                config.music_page_enabled = next;
                                let _ = config.save(&config_path);
                            }
                            TrayAction::ToggleDemoWave => {
                                state.demo_audio_active = !state.demo_audio_active;
                            }
                            TrayAction::Quit => {
                                running = false;
                            }
                        }
                        dirty = true;
                    }
                }
                PlatformEvent::TrayLeftClick => {
                    let next = !state.expanded;
                    state.set_expanded(next);
                    host.set_outside_click_watch(next);
                    dirty = true;
                }
                PlatformEvent::MouseWheel { delta_steps } => {
                    state.step_page_wheel(delta_steps as isize);
                    host.set_outside_click_watch(state.expanded);
                    dirty = true;
                }
                PlatformEvent::OutsideClick => {
                    if state.expanded {
                        state.set_expanded(false);
                        host.set_outside_click_watch(false);
                        dirty = true;
                    }
                }
                PlatformEvent::DragChanged(dragging) => {
                    state.set_drag_suspended(dragging);
                    if !dragging {
                        renderer.invalidate_backdrop();
                    }
                    dirty = true;
                }
                PlatformEvent::DpiOrDisplayChanged => {
                    let resized = host.refresh_monitor_placement();
                    let (w, h) = host.pixel_size();
                    let _ = renderer.resize(w, h, host.monitor().dpi);
                    if resized {
                        renderer.invalidate_backdrop();
                    }
                    dirty = true;
                }
            }
        }

        if !running {
            break;
        }

        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f32();
        last_tick = now;

        let was_animating = animating;
        animating = state.tick(dt);
        if animating || was_animating {
            dirty = true;
        }

        let wants_backdrop = state.wants_live_refraction();
        let (sx, sy) = host.screen_origin();
        let backdrop_updated = renderer.refresh_backdrop(sx, sy, wants_backdrop);
        if backdrop_updated {
            dirty = true;
        }

        if dirty {
            dirty = false;
            let layout = compute_layout(&state);
            host.update_hit_region(
                layout.island.x,
                layout.island.y,
                layout.island.w,
                layout.island.h,
                layout.radius,
            );

            let mon = host.monitor();
            let s = mon.scale;
            let (cw, ch) = host.pixel_size();
            let pal = state.theme.palette();
            let mut rip_arr = [[0.0_f32; 4]; 3];
            for (idx, r) in state.ripples.iter().take(3).enumerate() {
                rip_arr[idx] = [r.origin_u, r.origin_v, r.progress(), r.strength];
            }

            let glass_params = GlassDrawParams {
                canvas_w_px: cw as f32,
                canvas_h_px: ch as f32,
                dpi_scale: s,
                time_sec: start_time.elapsed().as_secs_f32(),
                rect_left_px: layout.island.x * s,
                rect_top_px: layout.island.y * s,
                rect_w_px: layout.island.w * s,
                rect_h_px: layout.island.h * s,
                radius_px: layout.radius * s,
                refraction_mix: state.refraction_mix,
                is_glass: state.theme.is_glass(),
                surface_top: pal.surface_top,
                surface_bot: pal.surface_bottom,
                rim_top: pal.rim_top,
                rim_bot: pal.rim_bottom,
                ripples: rip_arr,
            };

            let wave_color = config.wave_color();
            let (end_res, pres_res) =
                renderer.render_frame(&glass_params, |factory, d2d, painter| {
                    draw_island_ui(factory, d2d, painter, &state, wave_color, hovered_pt);
                });
            frames_rendered += 1;
            if frames_rendered <= 3 || end_res.is_err() || pres_res.is_err() {
                log_line(&format!(
                    "Frame #{frames_rendered}: rect=({:.1},{:.1},{:.1}x{:.1}) backdrop={} end={end_res:?} present={pres_res:?}",
                    layout.island.x,
                    layout.island.y,
                    layout.island.w,
                    layout.island.h,
                    renderer.has_live_backdrop()
                ));
            }
        }

        // Dynamic Frame Pacing:
        // - During animations: Present(1, 0) already VSync-paced; yield immediately for next frame
        // - Idle + live glass refraction: low-cost 33ms wake (0 CPU draw if desktop unchanged)
        // - Idle + solid theme: INFINITE sleep -> literally 0.00% CPU, 0 wakes/sec!
        if !animating {
            let wait_ms = if wants_backdrop {
                if renderer.has_live_backdrop() { 33 } else { 120 }
            } else {
                windows::Win32::System::Threading::INFINITE
            };
            unsafe {
                let _ = MsgWaitForMultipleObjects(None, false, wait_ms, QS_ALLINPUT);
            }
            last_tick = Instant::now();
        }
    }

    Ok(())
}
