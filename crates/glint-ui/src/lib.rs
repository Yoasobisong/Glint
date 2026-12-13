pub mod shell;
mod compact;
mod compact_devices;
mod device_notice;
pub use device_notice::DeviceNoticeMotion;
/// Per-display notices temporarily own the compact row's width, even when the
/// user's normal row uses a fixed width; the saved preference stays unchanged.
pub fn compact_content_extent_with_ui(state:&glint_core::IslandState,data:&glint_core::AppSnapshot,cfg:&glint_core::GlintConfig,ui:&UiViewState)->(f32,f32) {
    if !state.expanded&&!state.line_mode {
        if let Some(extent)=ui.device_notice.extent(cfg){return extent;}
    }
    compact_content_extent(state,data,cfg)
}
mod startup;
pub use startup::startup_layout;
pub fn compact_music_overflows(data:&glint_core::AppSnapshot,cfg:&glint_core::GlintConfig)->bool {
    let Some(text)=glint_core::music::compact_text(&data.audio,cfg)else{return false;};
    let width=text.chars().map(|c|if c.is_ascii(){6.0}else{11.5}).sum::<f32>();
    compact::plan(data,cfg).slots.iter().find(|s|s.item==compact::Item::Music).is_some_and(|s|width>s.width+1.0)
}
mod compact_monitor;
pub mod state;
mod agent_dock;
mod bubble_motion;
pub mod gestures;
pub mod views;

pub use shell::{
    DockGlassState, IslandLayout, begin_hub_drag, begin_slider_drag, compact_width_hint,
    compact_content_extent, compact_config_extent, compute_dock_glass_state, compute_layout,
    compute_orb_uniforms, control_tile_rect, double_click_hub_file, draw_island_ui, handle_wheel,
    hit_hub_drop_target, hit_test_click, hit_test_click_with_mods, hit_test_drag, hit_test_point,
    hub_tray_target_width, panel_resize_grip, panel_resize_edge, collapsed_resize_edge,
    input_regions, target_crop_bounds, scroll_content, fluid_motion_visible,
    hit_test_point_with_ui, input_regions_with_ui, orb_at_point, compute_layout_with_ui,
    music_wave_visible,
};
pub use state::{
    AgentFilter, HubDrag, HubDragSource, PanelResize, RectDip, SliderDrag, SliderKind, UiAction,
    UiViewState,
};
pub use views::hub::HubDropTarget;
pub use gestures::{CollapsedDrag, CollapsedDragKind, ResizeEdge};
