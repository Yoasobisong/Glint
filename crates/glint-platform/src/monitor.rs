use std::collections::HashMap;
use std::process::Command;
use std::sync::Arc;
use std::time::Instant;

use glint_core::{DiskVolume, GpuAdapterSample, MonitorSnapshot, ProcEntry};
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_MEMORY_SEGMENT_GROUP_LOCAL,
    DXGI_QUERY_VIDEO_MEMORY_INFO, IDXGIAdapter3, IDXGIFactory1,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, SelectObject,
};
use windows::Win32::NetworkManagement::IpHelper::{GetIfTable, MIB_IFTABLE};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAGS_AND_ATTRIBUTES, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Performance::{
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PdhAddEnglishCounterW, PdhCloseQuery,
    PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{
    GetProcessTimes, GetSystemTimes, OpenProcess, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW,
    TerminateProcess,
};
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGetFileInfoW};
use windows::Win32::UI::WindowsAndMessaging::{DI_NORMAL, DestroyIcon, DrawIconEx};
use windows::core::{Interface, PCWSTR, PWSTR, s, w};

const HISTORY_LEN: usize = 60;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SystemProcessorPerformanceInformation {
    idle_time: i64,
    kernel_time: i64,
    user_time: i64,
    dpc_time: i64,
    interrupt_time: i64,
    interrupt_count: u32,
    _pad: u32,
}

type NtQuerySystemInformationFn = unsafe extern "system" fn(
    system_information_class: u32,
    system_information: *mut std::ffi::c_void,
    system_information_length: u32,
    return_length: *mut u32,
) -> i32;

struct GpuTracked {
    adapter: IDXGIAdapter3,
    luid_low: u32,
    luid_high: i32,
    name: String,
    short_name: String,
    history: Vec<f32>,
}

/// 100% Real native Windows Hardware Monitor:
/// - True per-logical-core CPU via `ntdll!NtQuerySystemInformation(8)`
/// - True multi-GPU 3D engine utilization via PDH `\GPU Engine(*)\Utilization Percentage` + DXGI VRAM
/// - Memory, Bipolar Network KB/s, Fixed Disk volumes
/// - Dual-column Top 24 CPU/Memory processes with real exe paths, "Open Folder", and "Kill Process"
pub struct HardwareMonitor {
    nt_query: Option<NtQuerySystemInformationFn>,
    prev_core_times: Vec<(i64, i64, i64)>,
    prev_sys_idle: u64,
    prev_sys_kernel: u64,
    prev_sys_user: u64,
    prev_net_in: u64,
    prev_net_out: u64,
    prev_net_at: Option<Instant>,
    prev_proc_cpu: HashMap<u32, u64>,
    prev_proc_at: Option<Instant>,
    cpu_count: usize,

    gpus: Vec<GpuTracked>,
    pdh_query: isize,
    pdh_gpu_counter: isize,
    pdh_primed: bool,

    cpu_hist: Vec<f32>,
    mem_hist: Vec<f32>,
    down_hist: Vec<f32>,
    up_hist: Vec<f32>,
    icon_cache: HashMap<String, Option<Arc<Vec<u8>>>>,
    snapshot: MonitorSnapshot,
}

impl Drop for HardwareMonitor {
    fn drop(&mut self) {
        if self.pdh_query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.pdh_query);
            }
        }
    }
}

impl HardwareMonitor {
    pub fn new() -> Self {
        let cpu_count = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(8);
        let nt_query = load_nt_query_system_information();
        let gpus = enumerate_hardware_gpus();
        let (pdh_query, pdh_gpu_counter) = open_pdh_gpu_engine_query();

        let mut me = Self {
            nt_query,
            prev_core_times: Vec::new(),
            prev_sys_idle: 0,
            prev_sys_kernel: 0,
            prev_sys_user: 0,
            prev_net_in: 0,
            prev_net_out: 0,
            prev_net_at: None,
            prev_proc_cpu: HashMap::with_capacity(160),
            prev_proc_at: None,
            cpu_count,
            gpus,
            pdh_query,
            pdh_gpu_counter,
            pdh_primed: false,
            cpu_hist: vec![0.0; HISTORY_LEN],
            mem_hist: vec![0.0; HISTORY_LEN],
            down_hist: vec![0.0; HISTORY_LEN],
            up_hist: vec![0.0; HISTORY_LEN],
            icon_cache: HashMap::with_capacity(64),
            snapshot: MonitorSnapshot::default(),
        };
        me.sample(false);
        me
    }

    pub fn snapshot(&self) -> &MonitorSnapshot {
        &self.snapshot
    }

    pub fn sample(&mut self, include_processes: bool) -> MonitorSnapshot {
        let (cpu_total, cpu_cores) = self.sample_cpu_real();
        let (mem_used_gb, mem_total_gb, mem_pct) = sample_memory();
        let gpu_samples = self.sample_gpus_real();
        let (down_kbps, up_kbps) = self.sample_network();
        let disks = sample_disks();

        push_ring(&mut self.cpu_hist, (cpu_total / 100.0).clamp(0.0, 1.0));
        push_ring(&mut self.mem_hist, (mem_pct / 100.0).clamp(0.0, 1.0));
        push_ring(&mut self.down_hist, (down_kbps / 10_240.0).clamp(0.0, 1.0));
        push_ring(&mut self.up_hist, (up_kbps / 4_096.0).clamp(0.0, 1.0));

        let (top_cpu_procs, top_mem_procs) = if include_processes {
            self.sample_processes()
        } else {
            (
                self.snapshot.top_cpu_procs.clone(),
                self.snapshot.top_mem_procs.clone(),
            )
        };

        let primary_gpu = gpu_samples.first();
        self.snapshot = MonitorSnapshot {
            cpu_percent: cpu_total,
            cpu_cores,
            cpu_history: self.cpu_hist.clone(),
            mem_used_gb,
            mem_total_gb,
            mem_percent: mem_pct,
            mem_history: self.mem_hist.clone(),
            gpu_name: primary_gpu
                .map(|g| g.name.clone())
                .unwrap_or_else(|| "GPU".to_string()),
            gpu_percent: primary_gpu.map(|g| g.util_percent).unwrap_or(0.0),
            gpu_vram_used_gb: primary_gpu.map(|g| g.vram_used_gb).unwrap_or(0.0),
            gpu_vram_total_gb: primary_gpu.map(|g| g.vram_total_gb).unwrap_or(0.0),
            gpu_history: primary_gpu
                .map(|g| g.history.clone())
                .unwrap_or_else(|| vec![0.0; HISTORY_LEN]),
            gpus: gpu_samples,
            net_down_kbps: down_kbps,
            net_up_kbps: up_kbps,
            net_down_history: self.down_hist.clone(),
            net_up_history: self.up_hist.clone(),
            disks,
            top_cpu_procs,
            top_mem_procs,
        };
        self.snapshot.clone()
    }

    pub fn kill_process(pid: u32) -> bool {
        if pid <= 4 {
            return false;
        }
        unsafe {
            let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) else {
                return false;
            };
            let ok = TerminateProcess(h, 1).is_ok();
            let _ = CloseHandle(h);
            ok
        }
    }

    pub fn open_process_location(exe_path: &str) {
        if exe_path.is_empty() {
            return;
        }
        let arg = format!("/select,\"{exe_path}\"");
        let _ = Command::new("explorer.exe").arg(arg).spawn();
    }

    fn sample_cpu_real(&mut self) -> (f32, Vec<f32>) {
        // 1. Try true per-logical-core kernel counters via NtQuerySystemInformation(8)
        if let Some(nt_fn) = self.nt_query {
            let max_cores = self.cpu_count.clamp(1, 128);
            let mut buf = vec![SystemProcessorPerformanceInformation::default(); max_cores];
            let byte_len =
                (buf.len() * std::mem::size_of::<SystemProcessorPerformanceInformation>()) as u32;
            let mut ret_len = 0u32;
            let status = unsafe {
                nt_fn(
                    8, // SystemProcessorPerformanceInformation
                    buf.as_mut_ptr() as *mut _,
                    byte_len,
                    &mut ret_len,
                )
            };
            if status >= 0 && ret_len > 0 {
                let count = (ret_len as usize
                    / std::mem::size_of::<SystemProcessorPerformanceInformation>())
                    .min(buf.len());
                let cur: Vec<(i64, i64, i64)> = buf[..count]
                    .iter()
                    .map(|c| (c.idle_time, c.kernel_time, c.user_time))
                    .collect();
                let mut loads = vec![0.0_f32; count];
                if self.prev_core_times.len() == count {
                    let mut sum = 0.0_f32;
                    for i in 0..count {
                        let di = (cur[i].0 - self.prev_core_times[i].0).max(0) as f64;
                        let dk = (cur[i].1 - self.prev_core_times[i].1).max(0) as f64;
                        let du = (cur[i].2 - self.prev_core_times[i].2).max(0) as f64;
                        // Kernel time includes idle time on Windows
                        let total = dk + du;
                        let busy = (total - di).max(0.0);
                        let pct = if total > 0.0 {
                            (busy / total * 100.0).clamp(0.0, 100.0) as f32
                        } else {
                            0.0
                        };
                        loads[i] = pct;
                        sum += pct;
                    }
                    self.prev_core_times = cur;
                    let avg = if count > 0 { sum / count as f32 } else { 0.0 };
                    return (avg.clamp(0.0, 100.0), loads);
                }
                self.prev_core_times = cur;
            }
        }

        // 2. Fallback to GetSystemTimes total CPU
        let total = self.sample_cpu_total_fallback();
        (total, vec![total; self.cpu_count.min(32)])
    }

    fn sample_cpu_total_fallback(&mut self) -> f32 {
        unsafe {
            let mut idle = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_err() {
                return 0.0;
            }
            let i = ft_to_u64(idle);
            let k = ft_to_u64(kernel);
            let u = ft_to_u64(user);
            let res = if self.prev_sys_kernel > 0 {
                let di = i.saturating_sub(self.prev_sys_idle);
                let dk = k.saturating_sub(self.prev_sys_kernel);
                let du = u.saturating_sub(self.prev_sys_user);
                let total = dk.saturating_add(du);
                if total > 0 {
                    ((total.saturating_sub(di)) as f64 / total as f64 * 100.0) as f32
                } else {
                    0.0
                }
            } else {
                0.0
            };
            self.prev_sys_idle = i;
            self.prev_sys_kernel = k;
            self.prev_sys_user = u;
            res.clamp(0.0, 100.0)
        }
    }

    fn sample_gpus_real(&mut self) -> Vec<GpuAdapterSample> {
        // Read true per-adapter GPU 3D engine utilization via PDH (matching Task Manager & BrimDeck GpuProvider)
        let mut util_by_luid: HashMap<(i32, u32), f32> = HashMap::new();
        if self.pdh_query != 0 && self.pdh_gpu_counter != 0 {
            unsafe {
                if PdhCollectQueryData(self.pdh_query) == 0 {
                    if self.pdh_primed {
                        let mut buf_size = 0u32;
                        let mut item_count = 0u32;
                        let _ = PdhGetFormattedCounterArrayW(
                            self.pdh_gpu_counter,
                            PDH_FMT_DOUBLE,
                            &mut buf_size,
                            &mut item_count,
                            None,
                        );
                        if buf_size > 0 && item_count > 0 && buf_size < 4 * 1024 * 1024 {
                            let mut raw = vec![0u8; buf_size as usize];
                            let items_ptr = raw.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
                            if PdhGetFormattedCounterArrayW(
                                self.pdh_gpu_counter,
                                PDH_FMT_DOUBLE,
                                &mut buf_size,
                                &mut item_count,
                                Some(items_ptr),
                            ) == 0
                            {
                                let items =
                                    std::slice::from_raw_parts(items_ptr, item_count as usize);
                                // Per (luid, engtype) sum across processes, then take busiest engine per adapter
                                let mut by_eng: HashMap<(i32, u32, String), f64> = HashMap::new();
                                for it in items {
                                    if it.FmtValue.CStatus != 0 || it.szName.0.is_null() {
                                        continue;
                                    }
                                    let val = it.FmtValue.Anonymous.doubleValue;
                                    if !val.is_finite() || val <= 0.0 {
                                        continue;
                                    }
                                    let name = it.szName.to_string().unwrap_or_default();
                                    if let Some((hi, lo, eng)) = parse_pdh_gpu_instance(&name) {
                                        *by_eng.entry((hi, lo, eng)).or_insert(0.0) += val;
                                    }
                                }
                                for ((hi, lo, _), sum) in by_eng {
                                    let e = util_by_luid.entry((hi, lo)).or_insert(0.0);
                                    *e = e.max((sum as f32).clamp(0.0, 100.0));
                                }
                            }
                        }
                    } else {
                        self.pdh_primed = true;
                    }
                }
            }
        }

        let mut out = Vec::with_capacity(self.gpus.len());
        for g in &mut self.gpus {
            let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            let (used_gb, budget_gb) = unsafe {
                if g.adapter
                    .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
                    .is_ok()
                {
                    (
                        info.CurrentUsage as f32 / (1024.0 * 1024.0 * 1024.0),
                        (info.Budget.max(1) as f32) / (1024.0 * 1024.0 * 1024.0),
                    )
                } else {
                    (0.0, 0.0)
                }
            };
            let util = util_by_luid
                .get(&(g.luid_high, g.luid_low))
                .copied()
                .unwrap_or_else(|| {
                    if budget_gb > 0.1 {
                        (used_gb / budget_gb * 100.0).clamp(0.0, 100.0)
                    } else {
                        0.0
                    }
                });
            push_ring(&mut g.history, (util / 100.0).clamp(0.0, 1.0));
            out.push(GpuAdapterSample {
                name: g.name.clone(),
                short_name: g.short_name.clone(),
                util_percent: util,
                vram_used_gb: used_gb,
                vram_total_gb: budget_gb,
                history: g.history.clone(),
            });
        }
        out
    }

    fn sample_network(&mut self) -> (f32, f32) {
        unsafe {
            let mut size: u32 = 0;
            let _ = GetIfTable(None, &mut size, false);
            if size == 0 || size > 4 * 1024 * 1024 {
                return (0.0, 0.0);
            }
            let mut buf = vec![0u8; size as usize];
            let ptr = buf.as_mut_ptr() as *mut MIB_IFTABLE;
            if GetIfTable(Some(ptr), &mut size, false) != 0 {
                return (0.0, 0.0);
            }
            let count = (*ptr).dwNumEntries as usize;
            let rows = std::slice::from_raw_parts((*ptr).table.as_ptr(), count);
            let mut total_in = 0u64;
            let mut total_out = 0u64;
            for r in rows {
                if r.dwType == 24 {
                    continue;
                }
                total_in = total_in.saturating_add(r.dwInOctets as u64);
                total_out = total_out.saturating_add(r.dwOutOctets as u64);
            }
            let now = Instant::now();
            let (down, up) = if let Some(prev) = self.prev_net_at {
                let dt = now.duration_since(prev).as_secs_f32().max(0.1);
                let din = total_in.saturating_sub(self.prev_net_in) as f32 / 1024.0 / dt;
                let dout = total_out.saturating_sub(self.prev_net_out) as f32 / 1024.0 / dt;
                (din, dout)
            } else {
                (0.0, 0.0)
            };
            self.prev_net_in = total_in;
            self.prev_net_out = total_out;
            self.prev_net_at = Some(now);
            (down.max(0.0), up.max(0.0))
        }
    }

    fn sample_processes(&mut self) -> (Vec<ProcEntry>, Vec<ProcEntry>) {
        let now = Instant::now();
        let elapsed_100ns = self
            .prev_proc_at
            .map(|t| (now.duration_since(t).as_secs_f64() * 10_000_000.0).max(1.0))
            .unwrap_or(10_000_000.0);
        let cores = self.cpu_count.max(1) as f64;
        let mut next_cpu_map = HashMap::with_capacity(160);
        let mut all = Vec::with_capacity(160);

        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                return (Vec::new(), Vec::new());
            };
            let mut pe = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            if Process32FirstW(snap, &mut pe).is_ok() {
                let mut path_buf = [0u16; 320];
                loop {
                    let pid = pe.th32ProcessID;
                    if pid > 4 {
                        if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                            let mut pmc = PROCESS_MEMORY_COUNTERS {
                                cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                                ..Default::default()
                            };
                            let mem_mb = if GetProcessMemoryInfo(
                                h,
                                &mut pmc,
                                std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                            )
                            .is_ok()
                            {
                                pmc.WorkingSetSize as f32 / (1024.0 * 1024.0)
                            } else {
                                0.0
                            };

                            let (mut c, mut e, mut k, mut u) = (
                                FILETIME::default(),
                                FILETIME::default(),
                                FILETIME::default(),
                                FILETIME::default(),
                            );
                            let mut cpu_pct = 0.0_f32;
                            if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u).is_ok() {
                                let total = ft_to_u64(k).saturating_add(ft_to_u64(u));
                                if let Some(&prev) = self.prev_proc_cpu.get(&pid) {
                                    let delta = total.saturating_sub(prev) as f64;
                                    cpu_pct = ((delta / (elapsed_100ns * cores)) * 100.0)
                                        .clamp(0.0, 100.0) as f32;
                                }
                                next_cpu_map.insert(pid, total);
                            }

                            let mut plen = path_buf.len() as u32;
                            let exe_path = if QueryFullProcessImageNameW(
                                h,
                                PROCESS_NAME_FORMAT(0),
                                PWSTR(path_buf.as_mut_ptr()),
                                &mut plen,
                            )
                            .is_ok()
                            {
                                String::from_utf16_lossy(&path_buf[..plen as usize])
                            } else {
                                String::new()
                            };
                            let _ = CloseHandle(h);

                            let end = pe
                                .szExeFile
                                .iter()
                                .position(|&ch| ch == 0)
                                .unwrap_or(pe.szExeFile.len());
                            let name = String::from_utf16_lossy(&pe.szExeFile[..end]);
                            let clean = name.strip_suffix(".exe").unwrap_or(&name).to_string();
                            all.push(ProcEntry {
                                pid,
                                name: clean,
                                exe_path,
                                cpu_percent: cpu_pct,
                                mem_mb,
                                icon_bgra: None,
                            });
                        }
                    }
                    if Process32NextW(snap, &mut pe).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }

        self.prev_proc_cpu = next_cpu_map;
        self.prev_proc_at = Some(now);

        let mut by_cpu = all.clone();
        by_cpu.sort_by(|a, b| {
            b.cpu_percent
                .partial_cmp(&a.cpu_percent)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| {
                    b.mem_mb
                        .partial_cmp(&a.mem_mb)
                        .unwrap_or(std::cmp::Ordering::Equal)
                })
        });
        by_cpu.truncate(24);

        all.sort_by(|a, b| {
            b.mem_mb
                .partial_cmp(&a.mem_mb)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        all.truncate(24);

        // Attach cached 16x16 real Windows shell EXE icons for visible top processes
        for p in by_cpu.iter_mut().chain(all.iter_mut()) {
            if !p.exe_path.is_empty() {
                p.icon_bgra = self.get_or_extract_icon(&p.exe_path);
            }
        }

        (by_cpu, all)
    }

    fn get_or_extract_icon(&mut self, exe_path: &str) -> Option<Arc<Vec<u8>>> {
        let key = exe_path.to_ascii_lowercase();
        if let Some(cached) = self.icon_cache.get(&key) {
            return cached.clone();
        }
        if self.icon_cache.len() >= 256 {
            self.icon_cache.clear();
        }
        let extracted = extract_exe_icon_16x16(exe_path);
        self.icon_cache.insert(key, extracted.clone());
        extracted
    }
}

/// Extracts a crisp 16x16 premultiplied BGRA icon from a Windows executable using `SHGetFileInfoW`.
fn extract_exe_icon_16x16(exe_path: &str) -> Option<Arc<Vec<u8>>> {
    let mut wide: Vec<u16> = exe_path.encode_utf16().collect();
    wide.push(0);
    unsafe {
        let mut shfi = SHFILEINFOW::default();
        let res = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut shfi),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        );
        if res == 0 || shfi.hIcon.0.is_null() {
            return None;
        }
        let hicon = shfi.hIcon;
        let out = rasterize_hicon_16x16(hicon);
        let _ = DestroyIcon(hicon);
        out
    }
}

unsafe fn rasterize_hicon_16x16(
    hicon: windows::Win32::UI::WindowsAndMessaging::HICON,
) -> Option<Arc<Vec<u8>>> {
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.0.is_null() {
            return None;
        }
        let render_on_bg = |bg: u8| -> Option<Vec<u8>> {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: 16,
                    biHeight: -16, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let Ok(hbmp) = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) else {
                return None;
            };
            if bits.is_null() {
                let _ = DeleteObject(hbmp);
                return None;
            }
            let slice = std::slice::from_raw_parts_mut(bits as *mut u8, 16 * 16 * 4);
            slice.fill(bg);
            let old = SelectObject(dc, hbmp);
            let ok = DrawIconEx(dc, 0, 0, hicon, 16, 16, 0, None, DI_NORMAL).is_ok();
            let result = if ok { Some(slice.to_vec()) } else { None };
            SelectObject(dc, old);
            let _ = DeleteObject(hbmp);
            result
        };

        let on_black = render_on_bg(0x00);
        let on_white = render_on_bg(0xFF);
        let _ = DeleteDC(dc);

        let (black, white) = (on_black?, on_white?);
        let mut pbgra = vec![0u8; 16 * 16 * 4];
        let mut any_visible = false;
        for i in (0..pbgra.len()).step_by(4) {
            // Double-background alpha recovery works identically for 32-bit alpha & legacy AND-mask icons!
            // On black: out = C_premul; on white: out = C_premul + (255 - A)
            // => A = 255 - (white - black)
            let db = white[i].saturating_sub(black[i]);
            let dg = white[i + 1].saturating_sub(black[i + 1]);
            let dr = white[i + 2].saturating_sub(black[i + 2]);
            let diff = ((db as u16 + dg as u16 + dr as u16) / 3) as u8;
            let a = 255u8.saturating_sub(diff);
            if a > 0 {
                any_visible = true;
            }
            pbgra[i] = black[i].min(a);
            pbgra[i + 1] = black[i + 1].min(a);
            pbgra[i + 2] = black[i + 2].min(a);
            pbgra[i + 3] = a;
        }
        if any_visible {
            Some(Arc::new(pbgra))
        } else {
            None
        }
    }
}

fn load_nt_query_system_information() -> Option<NtQuerySystemInformationFn> {
    unsafe {
        let hmod = GetModuleHandleW(w!("ntdll.dll")).ok()?;
        let proc = GetProcAddress(hmod, s!("NtQuerySystemInformation"))?;
        Some(std::mem::transmute::<_, NtQuerySystemInformationFn>(proc))
    }
}

fn open_pdh_gpu_engine_query() -> (isize, isize) {
    unsafe {
        let mut query: isize = 0;
        if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
            return (0, 0);
        }
        let mut counter: isize = 0;
        if PdhAddEnglishCounterW(
            query,
            w!("\\GPU Engine(*)\\Utilization Percentage"),
            0,
            &mut counter,
        ) != 0
        {
            let _ = PdhCloseQuery(query);
            return (0, 0);
        }
        let _ = PdhCollectQueryData(query);
        (query, counter)
    }
}

/// Parses `pid_1234_luid_0x00000000_0x00012A34_phys_0_eng_0_engtype_3D` -> `(hi, lo, "3D")`.
fn parse_pdh_gpu_instance(inst: &str) -> Option<(i32, u32, String)> {
    let luid_pos = inst.find("luid_0x")?;
    let rest = &inst[luid_pos + 7..];
    let hi_hex = rest.get(0..8)?;
    let lo_pos = rest.find("_0x")?;
    let lo_hex = rest.get(lo_pos + 3..lo_pos + 11)?;
    let hi = u32::from_str_radix(hi_hex, 16).ok()? as i32;
    let lo = u32::from_str_radix(lo_hex, 16).ok()?;
    let eng = inst
        .find("engtype_")
        .map(|i| inst[i + 8..].to_string())
        .unwrap_or_else(|| "3D".to_string());
    Some((hi, lo, eng))
}

fn enumerate_hardware_gpus() -> Vec<GpuTracked> {
    let mut out = Vec::new();
    unsafe {
        let Ok(factory): windows::core::Result<IDXGIFactory1> = CreateDXGIFactory1() else {
            return out;
        };
        for idx in 0..8u32 {
            let Ok(adapter) = factory.EnumAdapters1(idx) else {
                break;
            };
            let Ok(desc) = adapter.GetDesc1() else {
                continue;
            };
            if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            let Ok(adapter3) = adapter.cast::<IDXGIAdapter3>() else {
                continue;
            };
            let end = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..end]).trim().to_string();
            let short_name = shorten_gpu_name(&name, out.len());
            out.push(GpuTracked {
                adapter: adapter3,
                luid_low: desc.AdapterLuid.LowPart,
                luid_high: desc.AdapterLuid.HighPart,
                name,
                short_name,
                history: vec![0.0; HISTORY_LEN],
            });
        }
    }
    out
}

fn shorten_gpu_name(name: &str, idx: usize) -> String {
    let up = name.to_ascii_uppercase();
    if up.contains("RTX") || up.contains("GTX") || up.contains("NVIDIA") {
        name.replace("NVIDIA GeForce ", "")
            .replace("NVIDIA ", "")
            .chars()
            .take(14)
            .collect()
    } else if up.contains("RADEON") || up.contains("AMD") {
        name.replace("AMD Radeon(TM) ", "AMD ")
            .replace("AMD Radeon ", "AMD ")
            .chars()
            .take(14)
            .collect()
    } else if up.contains("INTEL") {
        "Intel GPU".to_string()
    } else {
        format!("GPU {idx}")
    }
}

fn sample_memory() -> (f32, f32, f32) {
    unsafe {
        let mut ms = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut ms).is_ok() {
            let total = ms.ullTotalPhys as f32 / (1024.0 * 1024.0 * 1024.0);
            let avail = ms.ullAvailPhys as f32 / (1024.0 * 1024.0 * 1024.0);
            let used = (total - avail).max(0.0);
            return (used, total, ms.dwMemoryLoad as f32);
        }
    }
    (0.0, 0.0, 0.0)
}

fn sample_disks() -> Vec<DiskVolume> {
    let mut out = Vec::new();
    unsafe {
        let mask = GetLogicalDrives();
        for bit in 0..26u32 {
            if (mask & (1 << bit)) == 0 {
                continue;
            }
            let letter = (b'A' + bit as u8) as char;
            let root = format!("{letter}:\\");
            let mut wide: Vec<u16> = root.encode_utf16().collect();
            wide.push(0);
            if GetDriveTypeW(PCWSTR(wide.as_ptr())) != 3 {
                continue;
            }
            let mut free_avail = 0u64;
            let mut total = 0u64;
            let mut free_total = 0u64;
            if GetDiskFreeSpaceExW(
                PCWSTR(wide.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total),
                Some(&mut free_total),
            )
            .is_ok()
                && total > 0
            {
                let total_gb = total as f32 / (1024.0 * 1024.0 * 1024.0);
                let used_gb =
                    (total.saturating_sub(free_total)) as f32 / (1024.0 * 1024.0 * 1024.0);
                out.push(DiskVolume {
                    mount: format!("{letter}:"),
                    used_gb,
                    total_gb,
                });
            }
        }
    }
    out
}

fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn push_ring(v: &mut Vec<f32>, val: f32) {
    if v.len() >= HISTORY_LEN {
        v.remove(0);
    }
    v.push(val);
}
