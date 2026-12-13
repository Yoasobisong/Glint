mod app_icon;
pub mod audio;
pub mod capture;
pub mod clipboard;
pub mod control_popups;
pub mod controls;
pub mod dpi;
pub mod drag_watch;
mod drop_target;
pub mod hid_batteries;
pub mod hotkey;
pub mod fonts;
pub mod localsend;
pub mod monitor;
pub mod motion;
pub mod quick_search;
pub mod screen_policy;
pub mod settings_win;
pub mod settings_files;
pub mod tray;
pub mod usage;
pub mod window;

pub use audio::AudioBackend;
pub use capture::GpuBackdropCapture;
pub use clipboard::{ClipboardHistory, open_url_in_browser, write_clipboard_text};
pub use control_popups::{
    ControlPopupAction, ControlPopupKind, ControlPopupWindow, PopupKindTag,
    render_popup_preview_bgra,
};
pub use controls::{SystemControls, activate_agent_window};
pub mod agents;
mod agents_claude;
pub use dpi::{MonitorGeometry, enable_per_monitor_dpi, primary_monitor_geometry, trim_working_set};
pub use drag_watch::DragWatcher;
pub use hotkey::{
    HOTKEY_ASSISTANT_QUICK, HOTKEY_TOGGLE_ISLAND, is_foreground_fullscreen, local_clock_hhmm,
    local_clock_hhmmss, register_global_hotkeys, unregister_global_hotkeys,
};
pub use localsend::{
    LocalSendDiscovery, LocalSendItem, build_clip_items, build_file_items, default_downloads_dir,
    resolve_alias, resolve_save_folder,
};
pub use monitor::HardwareMonitor;
pub use quick_search::QuickSearchHost;
pub use settings_win::{
    SettingsWindow, WM_GLINT_SETTINGS_CHANGED, WM_GLINT_SETTINGS_CLOSED,
    render_settings_preview_on_target,
    render_settings_preview_with_controls,
    render_settings_preview_with_options, SettingsPreviewOptions, SettingsPreviewPopup, SettingsPreviewReport,
};
pub use tray::{TrayAction, TrayIcon};
pub use window::{PlatformEvent, SingleInstanceGuard, WindowHost};
