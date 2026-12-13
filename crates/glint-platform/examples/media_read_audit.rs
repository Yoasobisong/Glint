//! Read-only media worker audit: no windows, commands, player launches or setting writes.
use glint_platform::AudioBackend;
use std::time::{Duration, Instant};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
fn main() {
    let seconds = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(12)
        .clamp(3, 90);
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED)
            .ok()
            .expect("COM");
    }
    let mut audio = AudioBackend::new();
    let start = Instant::now();
    let mut samples = 0u64;
    let mut paused_samples = 0u64;
    let mut playing_samples = 0u64;
    while start.elapsed() < Duration::from_secs(seconds) {
        let snapshot = audio.sample(0.1);
        if snapshot.has_session {
            if snapshot.playing {
                playing_samples += 1;
            } else {
                paused_samples += 1;
            }
        }
        samples += 1;
        std::thread::sleep(Duration::from_millis(100));
    }
    let diagnostics = audio.media_query_diagnostics();
    println!(
        "{}",
        serde_json::json!({"seconds":seconds,"ui_samples":samples,"paused_samples":paused_samples,"playing_samples":playing_samples,"media_queries":diagnostics})
    );
    drop(audio);
    unsafe {
        CoUninitialize();
    }
}
