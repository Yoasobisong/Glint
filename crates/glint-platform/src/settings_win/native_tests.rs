//! Process-isolated native regression: a blocked STA must fail, not hang cargo test.
//! All HWNDs stay hidden; default in-memory configuration is never saved.
use super::*;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, IsWindow, IsWindowVisible, MSG, PM_REMOVE, PeekMessageW, SendMessageW,
};

struct Sta;
impl Sta {
    fn new() -> Self {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .ok()
                .expect("initialize UI STA");
        }
        Self
    }
}
impl Drop for Sta {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

struct HiddenOwner(HWND);
impl HiddenOwner {
    fn new() -> Self {
        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("Glint settings test owner"),
                Default::default(),
                0,
                0,
                64,
                32,
                None,
                None,
                HINSTANCE::from(GetModuleHandleW(None).unwrap()),
                None,
            )
            .expect("hidden owner")
        };
        assert!(!unsafe { IsWindowVisible(hwnd) }.as_bool());
        Self(hwnd)
    }
}
impl Drop for HiddenOwner {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn pump_messages() {
    let mut msg = MSG::default();
    for _ in 0..1000 {
        if !unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            return;
        }
        unsafe {
            DispatchMessageW(&msg);
        }
    }
    panic!("native settings message queue never became idle");
}

fn check_native_settings() {
    let _sta = Sta::new();
    let controller = HiddenOwner::new();
    let panel = HiddenOwner::new();
    for (entry, owner) in [("panel", panel.0), ("tray controller", controller.0)] {
        for locale in ["zh-CN", "en-US"] {
            let cfg = GlintConfig {
                language: locale.into(),
                music_page_enabled: false,
                compact_show_music: true,
                music_compact_text: 2,
                ..Default::default()
            };
            let before = serde_json::to_value(&cfg).unwrap();
            println!("Opening settings from {entry}, {locale}, on STA");
            let started = Instant::now();
            let window = SettingsWindow::create_with_controls(
                owner,
                &cfg,
                &ControlSnapshot::default(),
                false,
            )
            .expect("create native settings");
            let hwnd = window.hwnd;
            assert!(!unsafe { IsWindowVisible(hwnd) }.as_bool());
            let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SettingsState;
            assert!(!ptr.is_null());
            assert!(
                unsafe { &*ptr }.basic_ui.music_sources.is_empty(),
                "opening settings must not synchronously query the media service"
            );

            // This is the same snapshot feed as Services::bind_new_settings / audio refresh.
            let sources = vec![glint_core::music::MediaSource {
                id: "cloudmusic.exe".into(),
                name: "网易云音乐".into(),
                playing: true,
            }];
            window.update_music_sources(&sources);
            assert_eq!(unsafe { &*ptr }.basic_ui.music_sources, sources);
            for tab in [0, 1, 2, 6, 12, 16, 17, 0] {
                assert!(
                    !apply_setting_action(unsafe { &mut *ptr }, SettingAction::SelectTab(tab)),
                    "navigation must not save configuration"
                );
                unsafe {
                    SendMessageW(hwnd, WM_PAINT, WPARAM(0), LPARAM(0));
                }
                pump_messages();
                assert_eq!(unsafe { &*ptr }.active_tab, tab);
                assert!(
                    !unsafe { &*ptr }.hits.is_empty(),
                    "native page {tab} has no hit zones"
                );
            }

            // Live refresh must not reorder an already-open player selection menu.
            unsafe { &mut *ptr }.popup = Some(Popup {
                anchor: RectF::new(200.0, 100.0, 230.0, 30.0),
                kind: PopupKind::Choice(ChoiceId::Music(music::Choice::Source)),
            });
            window.update_music_sources(&[]);
            assert_eq!(unsafe { &*ptr }.basic_ui.music_sources, sources);
            unsafe { &mut *ptr }.popup = None;
            window.update_music_sources(&[]);
            assert!(unsafe { &*ptr }.basic_ui.music_sources.is_empty());
            assert_eq!(
                serde_json::to_value(&unsafe { &*ptr }.config).unwrap(),
                before
            );

            window.close();
            pump_messages();
            assert!(!unsafe { IsWindow(hwnd) }.as_bool());
            println!(
                "Opened, painted 8 pages and closed: {:?}",
                started.elapsed()
            );
        }
    }
}

#[test]
fn settings_open_on_sta_remains_responsive() {
    const CHILD: &str = "GLINT_NATIVE_SETTINGS_STA_TEST_CHILD";
    if std::env::var_os(CHILD).is_some() {
        check_native_settings();
        return;
    }
    // WinRT's synchronous .get() can block forever on STA. Isolate that failure
    // in a child we own so the normal test runner has a hard 20-second deadline.
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "settings_win::native_tests::settings_open_on_sta_remains_responsive",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .expect("start native settings test child");
    let deadline = Instant::now() + Duration::from_secs(20);
    let timed_out = loop {
        if child.try_wait().unwrap().is_some() {
            break false;
        }
        if Instant::now() >= deadline {
            break true;
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    if timed_out {
        let _ = child.kill();
    }
    let output = child.wait_with_output().unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    println!("{stdout}");
    assert!(
        !timed_out,
        "settings STA blocked for over 20 seconds\n{stdout}\n{stderr}"
    );
    assert!(
        output.status.success(),
        "native settings failed\n{stdout}\n{stderr}"
    );
    assert_eq!(
        stdout
            .matches("Opened, painted 8 pages and closed:")
            .count(),
        4,
        "native child did not exercise both entry points and locales"
    );
}
