//! On-demand Windows readings. Native objects live on the worker, never on the
//! animation thread. Ported from BrimDeck's sampler rules; see THIRD_PARTY_NOTICES.
mod counters;
mod cpu;
pub mod frames;
mod gpu;
mod icons;
pub mod location;
mod network;
mod processes;
mod rate_gate;
mod sensors;
mod storage;

use glint_core::{MonitorDemand as D, MonitorRequest, MonitorSnapshot, ProcEntry, ReadingState};
use rate_gate::rate_read_due;
use std::ffi::c_void;
use std::ops::Deref;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::{s, w};

pub(super) type NtQuery = unsafe extern "system" fn(u32, *mut c_void, u32, *mut u32) -> i32;
pub(super) fn now_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}
/// Charts, rates and retry deadlines follow elapsed time even if Windows corrects
/// its clock. Traffic database queries still use the real wall clock above.
pub(super) fn sample_seconds() -> f64 {
    static ORIGIN: OnceLock<(Instant, f64)> = OnceLock::new();
    let origin = ORIGIN.get_or_init(|| (Instant::now(), now_seconds()));
    origin.1 + origin.0.elapsed().as_secs_f64()
}
/// Own the original aligned allocation: the NT process table contains pointers
/// into it. Copying its bytes to a new Vec would invalidate those strings.
pub(super) struct QueryBuffer {
    data: Vec<u64>,
    used: usize,
}
impl Deref for QueryBuffer {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.data.as_ptr().cast(), self.used) }
    }
}
pub(super) fn query_bytes(
    nt: Option<NtQuery>,
    class: u32,
    initial: usize,
    maximum: usize,
) -> Option<QueryBuffer> {
    let query = nt?;
    let mut size = initial.min(maximum).max(8);
    for _ in 0..5 {
        let mut data = vec![0u64; size.div_ceil(8)];
        let mut used = 0;
        let status = unsafe {
            query(
                class,
                data.as_mut_ptr().cast(),
                (data.len() * 8) as u32,
                &mut used,
            )
        };
        if status >= 0 && used > 0 && used as usize <= data.len() * 8 {
            return Some(QueryBuffer {
                data,
                used: used as usize,
            });
        }
        if status as u32 != 0xc0000004 {
            return None;
        }
        size = size.checked_mul(2)?.max(used as usize + 256 * 1024);
        if size > maximum {
            return None;
        }
    }
    None
}
fn nt_query() -> Option<NtQuery> {
    unsafe {
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            NtQuery,
        >(GetProcAddress(
            GetModuleHandleW(w!("ntdll.dll")).ok()?,
            s!("NtQuerySystemInformation"),
        )?))
    }
}

#[derive(Default)]
struct Shared {
    request: MonitorRequest,
    stopped: bool,
    snapshot: MonitorSnapshot,
}
pub struct HardwareMonitor {
    shared: Arc<(Mutex<Shared>, Condvar)>,
    snapshot: MonitorSnapshot,
    worker: Option<std::thread::JoinHandle<()>>,
    failed_worker_reported: bool,
}
impl Default for HardwareMonitor {
    fn default() -> Self {
        Self::new()
    }
}
impl HardwareMonitor {
    pub fn new() -> Self {
        let shared = Arc::new((Mutex::new(Shared::default()), Condvar::new()));
        let work = shared.clone();
        let worker = std::thread::Builder::new()
            .name("Glint system readings".into())
            .spawn(move || run_worker(work))
            .ok();
        Self {
            shared,
            snapshot: MonitorSnapshot::default(),
            worker,
            failed_worker_reported: false,
        }
    }
    pub fn request(&mut self, request: MonitorRequest) {
        let (lock, wake) = &*self.shared;
        if let Ok(mut s) = lock.lock() {
            if s.request != request {
                s.request = request;
                wake.notify_one();
            }
        }
    }
    /// A non-blocking handoff; None means the worker has not published a newer sample.
    pub fn poll(&mut self) -> Option<MonitorSnapshot> {
        if self.worker.as_ref().is_some_and(|w| w.is_finished()) || self.worker.is_none() {
            if !self.failed_worker_reported {
                self.failed_worker_reported = true;
                self.snapshot.revision = self.snapshot.revision.wrapping_add(1).max(1);
                self.snapshot.cpu_state = ReadingState::Unavailable("监控读取任务已停止，当前不是实时读数".into());
                self.snapshot.mem_state = self.snapshot.cpu_state.clone();
                self.snapshot.net_state = self.snapshot.cpu_state.clone();
                self.snapshot.disk_state = self.snapshot.cpu_state.clone();
                self.snapshot.process_state = self.snapshot.cpu_state.clone();
                self.snapshot.gpus.clear(); self.snapshot.cpu_temperature = None;
                self.snapshot.power = Default::default(); self.snapshot.frames = Default::default();
                return Some(self.snapshot.clone());
            }
            return None;
        }
        let (lock, _) = &*self.shared;
        let shared = lock.try_lock().ok()?;
        if shared.snapshot.revision == self.snapshot.revision {
            return None;
        }
        self.snapshot = shared.snapshot.clone();
        Some(self.snapshot.clone())
    }
    pub fn snapshot(&self) -> &MonitorSnapshot {
        &self.snapshot
    }
    /// Compatibility with callers outside the island. It schedules a reading,
    /// but never waits for hardware on the caller's thread.
    pub fn sample(&mut self, include_processes: bool) -> MonitorSnapshot {
        self.request(MonitorRequest {
            demand: D(D::CPU
                | D::GPU
                | D::MEMORY
                | D::NETWORK
                | D::DISKS
                | if include_processes { D::PROCESSES } else { 0 }),
            ..Default::default()
        });
        self.poll();
        self.snapshot.clone()
    }
    pub fn terminate_selected(entry: &ProcEntry) -> Result<usize, String> {
        processes::terminate_selected(entry)
    }
    pub fn open_process_location(exe_path: &str) -> Result<location::LocationTask, String> {
        location::request(exe_path)
    }
}
impl Drop for HardwareMonitor {
    fn drop(&mut self) {
        let (lock, wake) = &*self.shared;
        if let Ok(mut s) = lock.lock() {
            s.stopped = true;
            wake.notify_one();
        }
        // A storage/shell provider may be slow. Do not block app shutdown on it.
        if self.worker.as_ref().is_some_and(|w| w.is_finished()) {
            if let Some(w) = self.worker.take() {
                let _ = w.join();
            }
        }
    }
}
pub fn gpu_choices() -> Vec<(String, String)> {
    gpu::choices()
}
pub fn drive_choices() -> Vec<String> {
    storage::choices()
}

struct Sampler {
    nt: Option<NtQuery>,
    cpu: cpu::CpuReader,
    // BrimDeck keeps these queries independent: adding GPU/power counters must
    // not re-prime CPU deltas or let a slow provider invalidate another one.
    cpu_pdh: counters::Counters,
    gpu_pdh: counters::Counters,
    power_pdh: counters::Counters,
    cpu_at: Option<f64>,
    gpu_at: Option<f64>,
    power_at: Option<f64>,
    gpu: gpu::GpuReader,
    network: network::NetworkReader,
    sensors: sensors::SensorReader,
    storage: storage::StorageReader,
    processes: processes::ProcessReader,
    frames: frames::FrameReader,
    old: MonitorRequest,
    snapshot: MonitorSnapshot,
}
impl Sampler {
    fn new() -> Self {
        Self {
            nt: nt_query(),
            cpu: cpu::CpuReader::new(),
            cpu_pdh: Default::default(),
            gpu_pdh: Default::default(),
            power_pdh: Default::default(),
            cpu_at: None,
            gpu_at: None,
            power_at: None,
            gpu: Default::default(),
            network: Default::default(),
            sensors: Default::default(),
            storage: Default::default(),
            processes: Default::default(),
            frames: Default::default(),
            old: Default::default(),
            snapshot: MonitorSnapshot {
                cpu_name: cpu::cpu_name(),
                ..Default::default()
            },
        }
    }
    fn rest(&mut self) {
        self.cpu_pdh.close();
        self.gpu_pdh.close();
        self.power_pdh.close();
        self.cpu_at = None;
        self.gpu_at = None;
        self.power_at = None;
        self.cpu.prime(self.nt);
        self.network.prime();
        self.processes.rest();
        self.gpu.rest();
        self.sensors.rest();
        self.storage.rest();
        self.frames.stop();
        self.old = MonitorRequest::default();
    }
    #[cfg(test)]
    fn read(&mut self, request: MonitorRequest) -> bool {
        self.read_with_publish(request,|_|{})
    }
    fn read_with_publish(&mut self, request: MonitorRequest, mut publish_base:impl FnMut(&MonitorSnapshot)) -> bool {
        let d = request.demand;
        let added = d.0 & !self.old.demand.0;
        if added & D::CPU != 0 {
            self.cpu.prime(self.nt);
            self.cpu_at = None;
            // Keep real readings/history across idle and page switches.
            if !self.snapshot.cpu_state.ready(){self.snapshot.cpu_state = ReadingState::Waiting;}
        }
        if added & D::NETWORK != 0 {
            self.network.prime();
            self.snapshot.net_down_track.clear();
            self.snapshot.net_up_track.clear();
        }
        if added & D::PROCESSES != 0 {
            self.processes.rest();
        }
        if added & D::POWER != 0 {
            self.snapshot.power = Default::default();
            self.power_at = None;
        }
        if added & D::FRAMES != 0 {
            self.snapshot.frames = Default::default();
        }
        self.snapshot.sampled_at = sample_seconds();
        if d.has(D::PROCESSES) {
            if self.processes.read(self.nt,self.cpu.count,&mut self.snapshot,request.hold_processes) {
                if !self.processes.needs_prime()&&d.has(D::CPU)&&!self.snapshot.cpu_state.ready()
                    &&rate_read_due(&mut self.cpu_at,self.snapshot.sampled_at) {
                    // The same initial 300 ms window already warmed the kernel
                    // CPU baseline. Show it alongside process CPU before PDH joins.
                    self.cpu.read(self.nt,&mut self.cpu_pdh,false,&mut self.snapshot);
                }
                if d.has(D::MEMORY){sample_memory(&mut self.snapshot);}
                self.snapshot.revision=self.snapshot.revision.wrapping_add(1).max(1);
                publish_base(&self.snapshot);
            }
            if self.processes.needs_prime() {
                // Establish the process delta window first. Counter attachment,
                // sensors and icon extraction must not delay its second sample.
                self.old=request;
                return true;
            }
        } else if self.old.demand.has(D::PROCESSES) {
            self.processes.rest();
            // Keep the last real rows while off-page; a returning page can
            // paint them immediately while a fresh, identity-checked delta warms.
        }
        let mut cpu_paths = Vec::new();
        if d.has(D::CPU) {
            cpu_paths.extend([counters::CPU, counters::PERF, counters::FREQ]);
            if self.cpu.hypervisor {
                cpu_paths.push(counters::HV);
            }
        } else {
            self.cpu_at = None;
        }
        let gpu_paths: &[&str] = if d.has(D::GPU) || d.has(D::POWER) {
            &[counters::GPU, counters::VRAM, counters::SHARED]
        } else {
            self.gpu_at = None;
            &[]
        };
        let power_paths: &[&str] = if d.has(D::POWER) {
            &[counters::ENERGY, counters::POWER]
        } else {
            self.power_at = None;
            &[]
        };
        let mut prime = self.cpu_pdh.set(&cpu_paths);
        prime |= self.gpu_pdh.set(gpu_paths);
        prime |= self.power_pdh.set(power_paths);
        self.snapshot.sampled_at = sample_seconds();
        let now = self.snapshot.sampled_at;
        if d.has(D::CPU) && rate_read_due(&mut self.cpu_at, now) {
            let collected = self.cpu_pdh.collect();
            self.cpu
                .read(self.nt, &mut self.cpu_pdh, collected, &mut self.snapshot);
        }
        if d.has(D::MEMORY) {
            sample_memory(&mut self.snapshot);
        }
        // A slow optional provider must not hold the cheap CPU/memory figures.
        if d.has(D::CPU)||d.has(D::MEMORY) {
            self.snapshot.revision=self.snapshot.revision.wrapping_add(1).max(1);
            publish_base(&self.snapshot);
        }
        if (d.has(D::GPU) || d.has(D::POWER)) && rate_read_due(&mut self.gpu_at, now) {
            let collected = self.gpu_pdh.collect();
            self.snapshot.gpus = self.gpu.read(
                &mut self.gpu_pdh,
                collected,
                self.snapshot.sampled_at,
                request.gpu_source,
                d.has(D::TEMPERATURES),
                d.has(D::POWER),
            );
            self.snapshot.automatic_gpu_key = self.gpu.automatic_gpu_key();
            if let Some(g) = glint_core::select_monitor_gpu(&self.snapshot.gpus, self.snapshot.automatic_gpu_key.as_deref()) {
                self.snapshot.gpu_name = g.name.clone();
                self.snapshot.gpu_percent = g.util_percent;
                self.snapshot.gpu_vram_used_gb = g.vram_used_gb;
                self.snapshot.gpu_vram_total_gb = g.vram_total_gb;
                self.snapshot.gpu_history = g.history.clone();
            }
        }
        if d.has(D::NETWORK) {
            self.network.sample(
                &mut self.snapshot,
                request.traffic_period,
                request.traffic_periods,
            );
        }
        if d.has(D::DISKS) {
            self.storage
                .sample(&mut self.snapshot, d.has(D::TEMPERATURES));
        }
        let extra_bridge = self.snapshot.gpus.iter().any(|g| {
            d.has(D::TEMPERATURES) && g.temperature.is_none()
                || d.has(D::POWER)
                    && g.kind == glint_core::GpuKind::Discrete
                    && g.board_watts.is_none()
        });
        let sensor = self.sensors.read(
            self.snapshot.sampled_at,
            d.has(D::TEMPERATURES) && d.has(D::CPU),
            d.has(D::POWER),
            extra_bridge && (d.has(D::GPU) || d.has(D::POWER)),
        );
        self.snapshot.cpu_temperature = sensor.cpu_temperature;
        self.snapshot.cpu_temperature_source = sensor.source.clone();
        if d.has(D::TEMPERATURES) || d.has(D::POWER) {
            sensors::apply_bridge_gpus(&sensor, &mut self.snapshot.gpus);
        }
        if !d.has(D::TEMPERATURES) {
            for g in &mut self.snapshot.gpus {
                g.temperature = None;
            }
        }
        if d.has(D::POWER) || d.has(D::BATTERY) {
            self.snapshot.battery = sensors::battery();
        }
        if d.has(D::POWER) && rate_read_due(&mut self.power_at, now) {
            let collected = self.power_pdh.collect();
            let energy = self.power_pdh.read(counters::ENERGY, collected);
            let meter = self.power_pdh.read(counters::POWER, collected);
            sensors::resolve_power(&mut self.snapshot, &sensor, &energy, &meter);
        }
        if d.has(D::PROCESSES) {self.processes.resolve(&mut self.snapshot);}
        if d.has(D::FRAMES) {
            self.frames.sample(&mut self.snapshot);
        } else {
            self.frames.stop();
        }
        self.old = request;
        self.snapshot.revision = self.snapshot.revision.wrapping_add(1).max(1);
        // A network-only collapsed row also needs a second, fast sample after
        // priming; it must not wait for the normal one/two-second interval.
        prime || added & (D::CPU | D::NETWORK | D::PROCESSES) != 0
    }
}

fn run_worker(shared: Arc<(Mutex<Shared>, Condvar)>) {
    let initialized = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
    {
        let mut sampler = Sampler::new();
        let mut due = Instant::now();
        let mut previous = MonitorRequest::default();
        loop {
            let (lock, wake) = &*shared;
            let Ok(mut s) = lock.lock() else {
                break;
            };
            if s.stopped {
                break;
            }
            if s.request.demand.empty() {
                if !previous.demand.empty() {
                    drop(s);
                    sampler.rest();
                    previous = Default::default();
                    continue;
                }
                s = match wake.wait(s) {
                    Ok(s) => s,
                    Err(_) => break,
                };
                if s.stopped {
                    break;
                }
                drop(s);
                continue;
            }
            let request = s.request;
            let new_demand = request.demand != previous.demand;
            if !new_demand && Instant::now() < due {
                let wait = due.saturating_duration_since(Instant::now());
                drop(wake.wait_timeout(s, wait));
                continue;
            }
            drop(s);
            let started = Instant::now();
            let prime = sampler.read_with_publish(request,|snapshot| {
                if let Ok(mut s)=lock.lock(){s.snapshot=snapshot.clone();}
            });
            if let Ok(mut s) = lock.lock() {
                s.snapshot = sampler.snapshot.clone();
                if s.stopped {
                    break;
                }
            }
            previous = request;
            due = started
                + Duration::from_millis(if prime {
                    300
                } else {
                    request.interval_ms.clamp(1000, 2000)
                });
        }
    }
    if initialized {
        unsafe {
            RoUninitialize();
        }
    }
}
fn sample_memory(s: &mut MonitorSnapshot) {
    unsafe {
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut status).is_err() || status.ullTotalPhys == 0 {
            s.mem_state = ReadingState::Unavailable("Windows 内存读数暂不可用".into());
            return;
        }
        let gb = 1_073_741_824.0;
        s.mem_total_gb = (status.ullTotalPhys as f64 / gb) as f32;
        s.mem_used_gb =
            (status.ullTotalPhys.saturating_sub(status.ullAvailPhys) as f64 / gb) as f32;
        // BrimDeck MemorySample uses the exact used/total fraction. Windows'
        // dwMemoryLoad is truncated to an integer and could disagree with the GBs.
        s.mem_percent = s.mem_used_gb / s.mem_total_gb * 100.0;
        s.mem_state = ReadingState::Ready;
        s.mem_commit_used_gb = Some(
            (status
                .ullTotalPageFile
                .saturating_sub(status.ullAvailPageFile) as f64
                / gb) as f32,
        );
        s.mem_commit_limit_gb = Some((status.ullTotalPageFile as f64 / gb) as f32);
        let mut perf = PERFORMANCE_INFORMATION {
            cb: std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32,
            ..Default::default()
        };
        s.mem_cached_gb = K32GetPerformanceInfo(&mut perf, std::mem::size_of_val(&perf) as u32)
            .as_bool()
            .then(|| (perf.SystemCache as f64 * perf.PageSize as f64 / gb) as f32);
        s.mem_history.push(s.mem_percent / 100.0);
        if s.mem_history.len() > 60 {
            s.mem_history.remove(0);
        }
    }
}

#[cfg(test)]
mod tests {
    #[test] fn stopped_worker_invalidates_existing_readings_once_without_restoring_them(){
        use super::*;
        let mut monitor=HardwareMonitor{shared:Arc::new((Mutex::new(Shared::default()),Condvar::new())),snapshot:MonitorSnapshot{
            revision:10,cpu_state:ReadingState::Ready,mem_state:ReadingState::Ready,process_state:ReadingState::Ready,..Default::default()},worker:None,failed_worker_reported:false};
        let failed=monitor.poll().unwrap();assert!(!failed.cpu_state.ready());assert!(!failed.mem_state.ready());assert!(!failed.process_state.ready());
        assert!(monitor.poll().is_none());assert!(!monitor.snapshot().cpu_state.ready());
    }
    use super::*;
    #[test]
    fn network_only_startup_is_primed_without_a_pdh_query() {
        let mut sampler = Sampler::new();
        assert!(sampler.read(MonitorRequest { demand: D(D::NETWORK), ..Default::default() }));
    }
    #[test]
    fn adding_expanded_page_readings_never_blanks_warm_cpu_or_network() {
        let mut monitor = HardwareMonitor::new();
        let compact = MonitorRequest { demand: D(D::CPU | D::NETWORK), ..Default::default() };
        monitor.request(compact);
        let deadline = Instant::now() + Duration::from_secs(12);
        let before = loop {
            if let Some(s) = monitor.poll() {
                if s.cpu_state.ready() && s.net_state.ready() { break s; }
            }
            assert!(Instant::now() < deadline, "CPU/network baseline never warmed");
            std::thread::sleep(Duration::from_millis(25));
        };
        monitor.request(MonitorRequest { demand: D(compact.demand.0 | D::GPU | D::POWER | D::PROCESSES), ..compact });
        let deadline = Instant::now() + Duration::from_secs(12);
        let mut seen = 0;
        while seen < 2 {
            if let Some(s) = monitor.poll() {
                if s.revision > before.revision {
                    assert!(s.cpu_state.ready(), "CPU was re-primed by another provider");
                    assert!(s.net_state.ready(), "A short network interval erased a good reading");
                    assert!(s.cpu_track.points.len() >= before.cpu_track.points.len());
                    assert!(s.net_down_track.points.len() >= before.net_down_track.points.len());
                    seen += 1;
                }
            }
            assert!(Instant::now() < deadline, "Expanded readings were not published");
            std::thread::sleep(Duration::from_millis(25));
        }
        let expanded_revision = monitor.snapshot().revision;
        monitor.request(compact);
        let deadline = Instant::now() + Duration::from_secs(12);
        loop {
            if let Some(s) = monitor.poll() {
                if s.revision > expanded_revision {
                    assert!(s.cpu_state.ready() && s.net_state.ready(), "Collapsing cleared a warm base reading");
                    break;
                }
            }
            assert!(Instant::now() < deadline, "Collapsed readings were not published");
            std::thread::sleep(Duration::from_millis(25));
        }
    }
    #[test]
    fn real_readings_are_delivered_without_blocking_the_caller() {
        let t = Instant::now();
        let mut m = HardwareMonitor::new();
        m.request(MonitorRequest {
            demand: D(D::CPU | D::MEMORY),
            ..Default::default()
        });
        assert!(t.elapsed() < Duration::from_secs(1));
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            if let Some(s) = m.poll() {
                if s.cpu_state.ready() && s.mem_state.ready() {
                    assert!(s.mem_total_gb > 0.0);
                    assert!((0.0..=100.0).contains(&s.cpu_percent));
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!(
            "Windows CPU/memory readings did not arrive: {:?}",
            m.snapshot()
        );
    }
    #[test]
    fn brief_page_switch_keeps_actual_worker_history_continuous() {
        let mut monitor = HardwareMonitor::new();
        let mut linger = glint_core::monitor_linger::MonitorLinger::default();
        let page = MonitorRequest { demand: D(D::CPU | D::MEMORY | D::NETWORK), ..Default::default() };
        monitor.request(linger.request(0, Some(page), page, 2));
        fn await_history(m: &mut HardwareMonitor, after: u64) -> MonitorSnapshot {
            let deadline = Instant::now() + Duration::from_secs(12);
            while Instant::now() < deadline {
                if let Some(s) = m.poll() {
                    if s.revision > after && s.cpu_state.ready() && s.cpu_track.points.len() >= 2 { return s; }
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            panic!("CPU history did not become ready");
        }
        let before = await_history(&mut monitor, 0);
        let first_at = before.cpu_track.points[0].at;
        // This is the native host's off-page request, not an empty demand/rest.
        monitor.request(linger.request(200, None, page, 2));
        let off_page = await_history(&mut monitor, before.revision);
        monitor.request(linger.request(800, Some(page), page, 2));
        let returned = await_history(&mut monitor, off_page.revision);
        assert!(returned.cpu_track.points.iter().any(|p| p.at == first_at));
        assert!(returned.cpu_track.points.len() > before.cpu_track.points.len());
        assert!(returned.net_down_track.points.len() >= before.net_down_track.points.len());
    }
    #[test]
    fn empty_demand_pauses_sampling_and_resume_keeps_warm_cpu_readings() {
        let mut m = HardwareMonitor::new();
        let request = MonitorRequest {
            demand: D(D::CPU | D::MEMORY),
            ..Default::default()
        };
        m.request(request);
        fn await_ready(m: &mut HardwareMonitor, after: u64) -> MonitorSnapshot {
            let deadline = Instant::now() + Duration::from_secs(12);
            while Instant::now() < deadline {
                if let Some(s) = m.poll() {
                    if s.revision > after && s.cpu_state.ready() && s.mem_state.ready() {
                        return s;
                    }
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            panic!("CPU reading did not resume");
        }
        let first = await_ready(&mut m, 0);
        assert!(!first.cpu_track.points.is_empty());
        m.request(MonitorRequest::default());
        std::thread::sleep(Duration::from_millis(350));
        m.poll();
        let paused = m.snapshot().revision;
        std::thread::sleep(Duration::from_millis(350));
        m.poll();
        assert_eq!(m.snapshot().revision, paused);
        m.request(request);
        let resumed = await_ready(&mut m, paused);
        assert!(resumed.revision > first.revision);
        assert!(resumed.cpu_state.ready());
        assert!(resumed.cpu_track.points.len() >= first.cpu_track.points.len());
        assert!(resumed.cpu_track.points.iter().any(|p|p.at==first.cpu_track.points[0].at));
    }
    #[test]
    fn cpu_base_snapshot_is_published_before_expensive_expanded_reads() {
        let mut sampler=Sampler::new();let request=MonitorRequest{demand:D(D::CPU|D::MEMORY|D::GPU|D::DISKS),..Default::default()};
        let mut observed=false;
        sampler.read_with_publish(request,|snapshot|{observed=true;assert!(snapshot.mem_state.ready());assert!(!snapshot.disks.iter().any(|d|d.total_gb>0.0));});
        assert!(observed);
    }
    #[test]
    fn first_cpu_reading_uses_the_primed_kernel_baseline() {
        let start=Instant::now();let mut monitor=HardwareMonitor::new();
        monitor.request(MonitorRequest{demand:D(D::CPU|D::MEMORY),..Default::default()});
        while start.elapsed()<Duration::from_secs(3){
            if let Some(s)=monitor.poll(){if s.cpu_state.ready(){assert!(!s.cpu_cores.is_empty());println!("First CPU Ready: {} ms",start.elapsed().as_millis());return;}}
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("Primed CPU reading still waits more than three seconds");
    }
}
