use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    actual: Option<u8>,
    initialized: bool,
    goal: u8,
    pending: Option<(u64, u8)>,
    revision: u64,
    completed: u64,
    stop: bool,
    error: Option<String>,
}
pub(super) struct Brightness {
    shared: Arc<(Mutex<State>, Condvar)>,
}
pub(super) struct Snapshot {
    pub percent: u8,
    pub supported: bool,
    pub reading: bool,
    pub updating: bool,
}
impl Brightness {
    pub fn new() -> Self {
        Self::with_backend(read, write)
    }
    fn with_backend(
        read: impl Fn() -> Option<u8> + Send + 'static,
        write: impl Fn(u8) -> bool + Send + 'static,
    ) -> Self {
        let shared = Arc::new((Mutex::new(State::default()), Condvar::new()));
        let worker = shared.clone();
        let task = std::thread::Builder::new()
            .name("Glint display brightness".into())
            .spawn(move || {
                let mut actual = read();
                if let Ok(mut s) = worker.0.lock() {
                    s.actual = actual;
                    s.initialized = true;
                    worker.1.notify_all();
                }
                loop {
                    let ticket = {
                        let (lock, wake) = &*worker;
                        let Ok(s) = lock.lock() else {
                            return;
                        };
                        let Ok((mut s, _)) =
                            wake.wait_timeout_while(s, Duration::from_secs(12), |s| {
                                s.pending.is_none() && !s.stop
                            })
                        else {
                            return;
                        };
                        if s.stop {
                            return;
                        }
                        s.pending.take()
                    };
                    if let Some((revision, percent)) = ticket {
                        let success = write(percent);
                        let verified = if success { read() } else { None };
                        if let Some(value) = verified {
                            actual = Some(value);
                        }
                        if let Ok(mut s) = worker.0.lock() {
                            s.completed = revision;
                            s.actual = actual;
                            if revision == s.revision && (!success || verified.is_none()) {
                                s.error =
                                    Some("亮度调整失败或未能确认实际亮度，已保留上次读数".into());
                            }
                            worker.1.notify_all();
                        }
                    } else {
                        actual = read();
                        if let Ok(mut s) = worker.0.lock() {
                            s.actual = actual;
                        }
                    }
                }
            });
        if task.is_err() {
            if let Ok(mut s) = shared.0.lock() {
                s.initialized = true;
                s.stop = true;
                s.error = Some("无法启动亮度读取任务".into());
            }
        }
        Self { shared }
    }
    pub fn request(&self, percent: u8) {
        if let Ok(mut s) = self.shared.0.lock() {
            if s.stop || s.actual.is_none() {
                s.error = Some("尚未读取到可控制的显示器亮度".into());
                return;
            }
            s.revision += 1;
            let ticket = (s.revision, percent.min(100));
            s.goal = ticket.1;
            s.pending = Some(ticket);
            self.shared.1.notify_one();
        }
    }
    pub fn snapshot(&self) -> Snapshot {
        self.shared
            .0
            .try_lock()
            .map(|s| Snapshot {
                percent: if s.revision > s.completed {
                    s.goal
                } else {
                    s.actual.unwrap_or(0)
                },
                supported: s.actual.is_some(),
                reading: !s.initialized,
                updating: s.revision > s.completed,
            })
            .unwrap_or(Snapshot {
                percent: 0,
                supported: false,
                reading: true,
                updating: false,
            })
    }
    pub fn take_error(&self) -> Option<String> {
        self.shared.0.try_lock().ok()?.error.take()
    }
}
impl Drop for Brightness {
    fn drop(&mut self) {
        if let Ok(mut s) = self.shared.0.lock() {
            s.stop = true;
            self.shared.1.notify_all();
        }
    }
}

fn powershell(script: &str) -> Option<String> {
    let mut child = Command::new("powershell")
        .creation_flags(super::CREATE_NO_WINDOW)
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                let mut output = String::new();
                child
                    .stdout
                    .take()?
                    .take(4096)
                    .read_to_string(&mut output)
                    .ok()?;
                return Some(output);
            }
            Ok(None) if start.elapsed() < Duration::from_secs(4) => {
                std::thread::sleep(Duration::from_millis(25))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}
fn read() -> Option<u8> {
    super::read_ddc_brightness().filter(|(_,ok)|*ok).map(|(n,_)|n)
        .or_else(||powershell("$ErrorActionPreference='Stop'; (Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightness | Select-Object -First 1).CurrentBrightness").and_then(|s|s.trim().parse::<u8>().ok()).filter(|n|*n<=100))
}
fn write(percent: u8) -> bool {
    super::write_ddc_brightness(percent)||powershell(&format!("$ErrorActionPreference='Stop'; $m=Get-CimInstance -Namespace root/WMI -ClassName WmiMonitorBrightnessMethods | Select-Object -First 1; if ($null -eq $m) {{ exit 1 }}; $r=Invoke-CimMethod -InputObject $m -MethodName WmiSetBrightness -Arguments @{{Timeout=[uint32]1;Brightness=[byte]{percent}}}; if ($r.ReturnValue -ne 0) {{exit 1}}; 'ok'" )).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writes_are_serial_and_pending_targets_are_coalesced() {
        use std::sync::mpsc;
        let value = Arc::new(Mutex::new(50));
        let read_value = value.clone();
        let writes = Arc::new(Mutex::new(Vec::new()));
        let out = writes.clone();
        let (tx, rx) = mpsc::channel();
        let (release, gate) = mpsc::channel();
        let gate = Mutex::new(gate);
        let writer = Brightness::with_backend(
            move || Some(*read_value.lock().unwrap()),
            move |n| {
                out.lock().unwrap().push(n);
                if n == 10 {
                    tx.send(()).unwrap();
                    gate.lock().unwrap().recv().unwrap();
                }
                *value.lock().unwrap() = n;
                true
            },
        );
        let start = Instant::now();
        while writer.snapshot().reading {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(5));
        }
        writer.request(10);
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        writer.request(20);
        writer.request(30);
        release.send(()).unwrap();
        while writer.snapshot().updating {
            assert!(start.elapsed() < Duration::from_secs(3));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(*writes.lock().unwrap(), vec![10, 30]);
        assert_eq!(writer.snapshot().percent, 30);
    }
    #[test]
    fn failed_write_keeps_actual_value_and_reports_error() {
        let writer = Brightness::with_backend(|| Some(42), |_| false);
        let start = Instant::now();
        while writer.snapshot().reading {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(5));
        }
        writer.request(90);
        while writer.snapshot().updating {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(writer.snapshot().percent, 42);
        assert!(writer.take_error().is_some());
    }
    #[test]
    fn failed_verification_keeps_last_reading_not_the_requested_value() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let reads = AtomicUsize::new(0);
        let writer = Brightness::with_backend(
            move || (reads.fetch_add(1, Ordering::Relaxed) == 0).then_some(42),
            |_| true,
        );
        let start = Instant::now();
        while writer.snapshot().reading {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(5));
        }
        writer.request(90);
        while writer.snapshot().updating {
            assert!(start.elapsed() < Duration::from_secs(2));
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(writer.snapshot().percent, 42);
        assert!(writer.snapshot().supported);
        assert!(writer.take_error().is_some());
    }
}
