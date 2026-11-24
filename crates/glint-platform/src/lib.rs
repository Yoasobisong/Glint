pub mod audio;
pub mod capture;
pub mod clipboard;
pub mod controls;
pub mod dpi;
pub mod drag_watch;
pub mod hotkey;
pub mod localsend;
pub mod monitor;
pub mod settings_win;
pub mod tray;
pub mod window;

pub use audio::AudioBackend;
pub use capture::GpuBackdropCapture;
pub use clipboard::{ClipboardHistory, write_clipboard_text};
pub use controls::{SystemControls, activate_agent_window};
pub use dpi::{MonitorGeometry, enable_per_monitor_dpi, primary_monitor_geometry, trim_working_set};
pub use drag_watch::DragWatcher;
pub use hotkey::{
    HOTKEY_ASSISTANT_QUICK, HOTKEY_TOGGLE_ISLAND, is_foreground_fullscreen, local_clock_hhmm,
    local_clock_hhmmss, register_global_hotkeys, unregister_global_hotkeys,
};
pub use localsend::LocalSendDiscovery;
pub use monitor::HardwareMonitor;
pub use settings_win::{
    SettingsWindow, WM_GLINT_SETTINGS_CHANGED, WM_GLINT_SETTINGS_CLOSED,
    render_settings_preview_on_target,
};
pub use tray::{TrayAction, TrayIcon};
pub use window::{PlatformEvent, SingleInstanceGuard, WindowHost};
