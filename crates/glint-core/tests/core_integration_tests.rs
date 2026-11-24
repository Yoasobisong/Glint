use glint_core::{
    GlintConfig, IslandState, PageKind, ThemeKind, UnconfiguredVoiceProvider, VoiceProvider,
    VoiceState,
};

#[test]
fn config_round_trips_on_disk() {
    let dir = std::env::temp_dir().join(format!("glint_cfg_test_{}", std::process::id()));
    let path = dir.join("config.json");
    let cfg = GlintConfig {
        theme: ThemeKind::Dark,
        expanded_refraction: false,
        music_page_enabled: true,
        hover_to_expand: false,
        notch_mode: true,
        wave_color_hex: 0x5CE1E6,
        top_margin_dip: 4.0,
        hide_in_fullscreen: false,
        ..GlintConfig::default()
    };
    cfg.save(&path).expect("save config");
    let loaded = GlintConfig::load_or_default(&path);
    assert_eq!(loaded.theme, ThemeKind::Dark);
    assert!(!loaded.expanded_refraction);
    assert!(loaded.music_page_enabled);
    assert!(!loaded.hover_to_expand);
    assert!(loaded.notch_mode);
    assert_eq!(loaded.wave_color_hex, 0x5CE1E6);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn audio_wave_stays_collapsed_only_and_dissolves_smoothly_on_expand() {
    let mut state = IslandState::new(ThemeKind::Glass, true, false);
    state.set_live_audio(true, [0.6, 0.8, 0.9, 0.7, 0.6, 0.5]);
    for _ in 0..25 {
        state.tick(0.016);
    }
    assert!(state.wave.opacity > 0.95);

    // Expanding must trigger smooth dissolve (~180 ms), not hard cut
    state.set_expanded(true);
    for _ in 0..5 {
        state.tick(0.016);
    }
    assert!(
        state.wave.opacity > 0.3 && state.wave.opacity < 0.8,
        "wave should still be fading smoothly at ~80ms, got {}",
        state.wave.opacity
    );
    for _ in 0..12 {
        state.tick(0.016);
    }
    assert!(!state.wave.is_visible(), "wave must be fully dissolved on expanded dock");

    // Collapsing back while audio is active blooms the wave cleanly back in
    state.set_expanded(false);
    for _ in 0..15 {
        state.tick(0.016);
    }
    assert!(state.wave.opacity > 0.85);
}

#[test]
fn assistant_voice_provider_slot_is_cleanly_reserved() {
    let mut provider = UnconfiguredVoiceProvider;
    assert_eq!(provider.state(), VoiceState::Idle);
    assert!(provider.provider_name().contains("deepseek-voice"));
    assert!(provider.start_listening().is_err());
    assert_eq!(provider.stop_listening().unwrap(), None);
}

#[test]
fn music_page_remains_hidden_until_explicitly_enabled() {
    let mut state = IslandState::new(ThemeKind::Glass, true, false);
    assert_eq!(state.visible_pages().len(), 6);
    state.switch_page(PageKind::Music, false);
    assert_eq!(state.current_page, PageKind::Controls);

    state.set_music_page_enabled(true);
    assert_eq!(state.visible_pages().len(), 7);
    state.switch_page(PageKind::Music, false);
    assert_eq!(state.current_page, PageKind::Music);
}

#[test]
fn hover_dwell_expands_and_leave_grace_collapses_cleanly() {
    let mut state = IslandState::new(ThemeKind::Glass, true, false);
    state.set_hovered(true);
    for _ in 0..10 {
        state.step_hover_auto(0.02, false);
    }
    assert!(state.expanded, "hovering for ~200ms should auto-expand");

    state.set_hovered(false);
    // While holding (dragging slider), it must stay open
    for _ in 0..25 {
        state.step_hover_auto(0.02, true);
    }
    assert!(state.expanded, "hold=true must keep island open");

    // Once released and pointer outside for ~320ms, it collapses cleanly
    for _ in 0..20 {
        state.step_hover_auto(0.02, false);
    }
    assert!(!state.expanded, "leaving for ~300ms should auto-collapse");
}
