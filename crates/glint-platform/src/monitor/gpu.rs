//! DXGI identities and Windows GPU counters; vendor readings are optional fallbacks.
#[path = "gpu_drivers.rs"]
mod drivers;

use std::collections::HashMap;
use std::ffi::c_void;
use glint_core::{GpuAdapterSample, GpuEngineSample, GpuKind, GpuUsageSource, ReadingState};
use windows::core::{s, w};
use windows::Win32::Foundation::{FreeLibrary, LUID};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_ADAPTER_FLAG_REMOTE};
use windows::Win32::Graphics::DXCore::{DXCoreCreateAdapterFactory, IDXCoreAdapterFactory, IDXCoreAdapter, IsIntegrated, IsHardware};
use windows::Win32::System::LibraryLoader::{LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32, GetProcAddress};
use super::counters::{Counters, GPU, VRAM, SHARED, gpu_instance};

type Location = (u32, u32, u32);
struct Adapter {
    luid: (i32, u32), vendor: u32, location: Option<Location>,
    sample: GpuAdapterSample, last_busy: f64,
}
#[derive(Default)]
pub struct GpuReader {
    adapters: Vec<Adapter>, last_list: Option<f64>, drivers: drivers::Drivers,
    automatic_gpu_key: Option<String>,
}
impl GpuReader {
    pub fn read(&mut self, pdh: &mut Counters, valid: bool, now: f64, source: GpuUsageSource,
        temperatures: bool, power: bool) -> Vec<GpuAdapterSample> {
        let readings = pdh.read(GPU, valid);
        let memory = pdh.read(VRAM, valid);
        let shared = pdh.read(SHARED, valid);
        if self.last_list.is_none() || self.last_list.is_some_and(|t| now - t >= 30.0)
            || readings.iter().filter_map(|(n,_)| gpu_instance(n)).any(|(hi,lo,_)|
                !self.adapters.iter().any(|a| a.luid == (hi,lo))) {
            if let Some(mut listed) = enumerate() {
                for a in &mut listed {
                    if let Some(old) = self.adapters.iter().find(|old| old.sample.key == a.sample.key) {
                        a.sample.track = old.sample.track.clone();
                        a.sample.windows_track = old.sample.windows_track.clone();
                        a.last_busy = old.last_busy;
                    }
                }
                self.adapters = listed;
            }
            self.last_list = Some(now);
        }
        let by_engine = sum_engines(&readings);
        let mut dedicated = HashMap::new();
        let mut shared_mem = HashMap::new();
        for (name,value) in memory {
            if let Some((hi,lo,_)) = gpu_instance(&name) {
                *dedicated.entry((hi,lo)).or_insert(0.0) += value;
            }
        }
        for (name,value) in shared {
            if let Some((hi,lo,_)) = gpu_instance(&name) {
                *shared_mem.entry((hi,lo)).or_insert(0.0) += value;
            }
        }
        for a in &mut self.adapters {
            let mut engines: Vec<_> = by_engine.iter().filter(|((hi,lo,_),_)| (*hi,*lo) == a.luid)
                .map(|((_,_,name),v)| GpuEngineSample {name: name.clone(), percent: (*v as f32).clamp(0.0,100.0)}).collect();
            engines.sort_by_key(|e| match e.name.as_str() {
                "3D" => 0, "Copy" => 1, "VideoDecode" => 2, "VideoEncode" => 3, "Compute" => 4, _ => 5,
            });
            let windows_percent = engines.iter().map(|e|e.percent).max_by(f32::total_cmp);
            if windows_percent.is_some_and(|v| v >= 3.0) { a.last_busy = now; }
            // Never wake a sleeping discrete GPU merely to display its sleeping watts.
            let awake = a.sample.kind != GpuKind::Discrete || windows_percent.is_some_and(|v|v > 0.0)
                || now - a.last_busy <= 8.0;
            let driver = if awake { self.drivers.read(a.vendor, a.luid, a.location, now,
                source == GpuUsageSource::Driver, temperatures, power) } else { Default::default() };
            let s = &mut a.sample;
            s.engines = engines;
            s.driver_percent = driver.percent;
            s.windows_percent = windows_percent;
            s.source = if driver.percent.is_some() { drivers::label(a.vendor) } else { "Windows · 最忙引擎" }.into();
            s.state = if driver.percent.or(windows_percent).is_some() { ReadingState::Ready }
                else { ReadingState::Unavailable("Windows 和驱动暂未提供 GPU 占用率".into()) };
            s.util_percent = driver.percent.or(windows_percent).unwrap_or(0.0);
            s.temperature = driver.temperature;
            s.board_watts = driver.watts;
            s.vram_available = dedicated.contains_key(&a.luid) && s.vram_total_gb > 0.0;
            s.vram_used_gb = dedicated.get(&a.luid).map(|b|(*b / 1_073_741_824.0) as f32).unwrap_or(0.0);
            s.shared_used_gb = shared_mem.get(&a.luid).map(|b|(*b / 1_073_741_824.0) as f32);
            s.track.push(now, driver.percent.or(windows_percent));
            s.windows_track.push(now, windows_percent);
            s.history = s.track.points.iter().filter_map(|p|p.value.map(|v|v / 100.0)).collect();
        }
        let samples: Vec<_> = self.adapters.iter().map(|a|a.sample.clone()).collect();
        self.automatic_gpu_key = glint_core::select_monitor_gpu_with_previous(
            &samples, None, self.automatic_gpu_key.as_deref(),
        ).map(|g| g.key.clone());
        samples
    }
    pub fn automatic_gpu_key(&self) -> Option<String> { self.automatic_gpu_key.clone() }
    pub fn rest(&mut self) {
        self.last_list = None;
        self.drivers.prime();
        // Missing DLLs are attempted only once per app, not on every hover/open.
        for a in &mut self.adapters { a.sample.track.clear(); a.sample.windows_track.clear(); }
    }
}

/// Sum each hardware node across processes, then take the busiest node of each type.
/// Two 3D nodes running at 40% are not an 80%-busy GPU.
pub fn sum_engines(readings: &[(String,f64)]) -> HashMap<(i32,u32,String),f64> {
    let mut nodes: HashMap<(i32,u32,u32,u32,String),f64> = HashMap::new();
    for (name,value) in readings {
        if !value.is_finite() || *value < 0.0 { continue; }
        if let Some((hi,lo,engine)) = gpu_instance(name) {
            if engine.is_empty() { continue; }
            let index = |marker: &str| -> Option<u32> {
                name.split_once(marker)?.1.split('_').next()?.parse().ok()
            };
            let physical = index("_phys_").unwrap_or(0);
            let node = index("_eng_").unwrap_or(0);
            *nodes.entry((hi,lo,physical,node,engine)).or_insert(0.0) += value;
        }
    }
    let mut out: HashMap<(i32,u32,String),f64> = HashMap::new();
    for ((hi,lo,_,_,engine),value) in nodes {
        let value = value.clamp(0.0,100.0);
        let v = out.entry((hi,lo,engine)).or_insert(0.0);
        *v = (*v).max(value);
    }
    out
}

fn enumerate() -> Option<Vec<Adapter>> {
    let mut out = Vec::new();
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let core: Option<IDXCoreAdapterFactory> = DXCoreCreateAdapterFactory().ok();
        for i in 0..32u32 {
            let Ok(a) = factory.EnumAdapters1(i) else { break; };
            let Ok(d) = a.GetDesc1() else { continue; };
            if !hardware_adapter(d.Flags) { continue; }
            let mut integrated = None;
            if let Some(core) = &core {
                if let Ok(adapter) = core.GetAdapterByLuid::<IDXCoreAdapter>(&d.AdapterLuid) {
                    let mut hw = 0u8; let mut ig = 0u8;
                    if adapter.GetProperty(IsHardware,1,&mut hw as *mut _ as *mut c_void).is_ok() && hw == 0 { continue; }
                    if adapter.GetProperty(IsIntegrated,1,&mut ig as *mut _ as *mut c_void).is_ok() { integrated = Some(ig != 0); }
                }
            }
            let end = d.Description.iter().position(|c|*c == 0).unwrap_or(d.Description.len());
            let name = String::from_utf16_lossy(&d.Description[..end]);
            let location = pci_location(d.AdapterLuid);
            let kind = match integrated { Some(true) => GpuKind::Integrated, Some(false) => GpuKind::Discrete,
                None => if d.DedicatedVideoMemory > 512*1024*1024 {GpuKind::Discrete} else {GpuKind::Unknown} };
            let key = format!("{:04x}:{:04x}:{:08x}:{}",d.VendorId,d.DeviceId,d.SubSysId,
                location.map(|(b,d,f)|format!("{b}:{d}.{f}")).unwrap_or_else(||format!("dxgi-{i}")));
            let short = name.replace("NVIDIA GeForce ","").replace("AMD Radeon(TM) ","")
                .replace("Intel(R) ","").replace(" Graphics","");
            out.push(Adapter {luid: (d.AdapterLuid.HighPart,d.AdapterLuid.LowPart), vendor: d.VendorId,
                location, last_busy: f64::NEG_INFINITY,
                sample: GpuAdapterSample {key, name, short_name: short, kind,
                    vram_total_gb: d.DedicatedVideoMemory as f32 / 1_073_741_824.0,
                    shared_total_gb: (d.SharedSystemMemory > 0).then_some(d.SharedSystemMemory as f32 / 1_073_741_824.0),
                    ..Default::default()}});
        }
    }
    Some(out)
}
fn hardware_adapter(flags: u32) -> bool {
    flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 | DXGI_ADAPTER_FLAG_REMOTE.0) as u32 == 0
}
pub fn choices() -> Vec<(String,String)> {
    enumerate().unwrap_or_default().into_iter().map(|a| (a.sample.key,
        format!("{} {}",a.sample.kind.label(),a.sample.name))).collect()
}

#[repr(C)] struct OpenAdapter {luid: LUID, handle: u32}
#[repr(C)] struct QueryAdapter {handle: u32, kind: u32, data: *mut c_void, size: u32}
fn pci_location(luid: LUID) -> Option<Location> {
    unsafe {
        let module = LoadLibraryExW(w!("gdi32.dll"),None,LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let result = (|| {
            let open: unsafe extern "system" fn(*mut OpenAdapter)->i32 = std::mem::transmute(GetProcAddress(module,s!("D3DKMTOpenAdapterFromLuid"))?);
            let query: unsafe extern "system" fn(*mut QueryAdapter)->i32 = std::mem::transmute(GetProcAddress(module,s!("D3DKMTQueryAdapterInfo"))?);
            let close: unsafe extern "system" fn(*const u32)->i32 = std::mem::transmute(GetProcAddress(module,s!("D3DKMTCloseAdapter"))?);
            let mut a = OpenAdapter {luid,handle: 0};
            if open(&mut a) != 0 {return None;}
            let mut data = [u32::MAX;3];
            let mut q = QueryAdapter {handle: a.handle,kind: 6,data: data.as_mut_ptr().cast(),size: 12};
            let ok = query(&mut q) == 0;
            close(&a.handle);
            (ok && data[0] <= 255 && data[1] <= 31 && data[2] <= 7).then_some((data[0],data[1],data[2]))
        })();
        let _ = FreeLibrary(module);
        result
    }
}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn remote_and_software_adapters_are_not_hardware_monitor_choices() {
        assert!(hardware_adapter(0));
        assert!(!hardware_adapter(DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32));
        assert!(!hardware_adapter(DXGI_ADAPTER_FLAG_REMOTE.0 as u32));
        assert!(!hardware_adapter(3));
    }
    #[test] fn busiest_engine_sums_processes_but_not_independent_hardware_nodes() {
        let row = |pid,node,physical,kind: &str,value| (format!("pid_{pid}_luid_0x00000000_0x00000001_phys_{physical}_eng_{node}_engtype_{kind}"),value);
        let e = sum_engines(&[row(1,0,0,"3D",20.0),row(2,0,0,"3D",30.0),row(1,1,0,"3D",40.0),
            row(3,0,1,"3D",45.0),row(2,2,0,"Copy",10.0)]);
        assert_eq!(e[&(0,1,"3D".into())],50.0);
        assert_eq!(e[&(0,1,"Copy".into())],10.0);
    }
    #[test] fn invalid_engines_are_ignored_and_sum_cannot_exceed_one_hundred() {
        let name = "pid_1_luid_0x00000000_0x00000001_phys_0_eng_0_engtype_3D";
        let e = sum_engines(&[(name.into(),80.0),(name.replace("pid_1","pid_2"),60.0),
            (name.into(),f64::NAN),(name.into(),-10.0), ("luid_0x00000000_0x00000001_phys_0".into(),1e9)]);
        assert_eq!(e.len(),1); assert_eq!(e[&(0,1,"3D".into())],100.0);
    }
}
