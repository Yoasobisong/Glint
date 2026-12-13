//! Read-only native diagnostics: no windows, screenshots, ETW authorization or service installation.
use std::time::{Duration, Instant};
use glint_core::{MonitorDemand as D, MonitorRequest};
use glint_platform::HardwareMonitor;
use serde_json::{Value, json};
use windows::core::PCWSTR;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::System::Performance::{
    PdhOpenQueryW, PdhAddEnglishCounterW, PdhCollectQueryData, PdhCloseQuery,
    PdhGetFormattedCounterArrayW, PDH_FMT, PDH_FMT_DOUBLE, PDH_FMT_COUNTERVALUE_ITEM_W,
};

fn native_counters() -> Value {
    unsafe {
        let mut query = 0;
        let opened = PdhOpenQueryW(PCWSTR::null(), 0, &mut query);
        if opened != 0 { return json!({"open_status": format!("{opened:08x}")}); }
        let mut handles = Vec::new();
        for path in [r"\GPU Engine(*)\Utilization Percentage", r"\GPU Adapter Memory(*)\Dedicated Usage", r"\GPU Adapter Memory(*)\Shared Usage"] {
            let text: Vec<u16> = path.encode_utf16().chain(Some(0)).collect();
            let mut handle = 0;
            let status = PdhAddEnglishCounterW(query, PCWSTR(text.as_ptr()), 0, &mut handle);
            handles.push((path, handle, status));
        }
        let first_collect = PdhCollectQueryData(query);
        std::thread::sleep(Duration::from_millis(650));
        let second_collect = PdhCollectQueryData(query);
        let mut rows = Vec::new();
        for (path, handle, added) in handles {
            if added != 0 { rows.push(json!({"path":path,"add_status":format!("{added:08x}")})); continue; }
            let format = PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000);
            let mut bytes = 0;
            let mut count = 0;
            let sizing_status = PdhGetFormattedCounterArrayW(handle, format, &mut bytes, &mut count, None);
            let sizing_count = count;
            let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
            let ptr = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let array_status = if !buffer.is_empty() && bytes <= 16 * 1024 * 1024 {
                PdhGetFormattedCounterArrayW(handle, format, &mut bytes, &mut count, Some(ptr))
            } else { u32::MAX };
            let mut examples = Vec::new();
            let mut valid = 0usize;
            if array_status == 0 && count as usize <= buffer.len() * 8 / std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() {
                for item in std::slice::from_raw_parts(ptr, count as usize) {
                    if !matches!(item.FmtValue.CStatus, 0 | 1) { continue; }
                    valid += 1;
                    if examples.len() >= 3 { continue; }
                    let p = item.szName.0 as usize;
                    let start = ptr as usize;
                    let end = start + buffer.len() * 8;
                    if p < start || p >= end || p % 2 != 0 { continue; }
                    let name = std::slice::from_raw_parts(item.szName.0, ((end - p) / 2).min(1024));
                    let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
                    examples.push(json!({"name":String::from_utf16_lossy(&name[..len]),"value":item.FmtValue.Anonymous.doubleValue}));
                }
            }
            rows.push(json!({"path":path,"sizing_status":format!("{sizing_status:08x}"),"sizing_count":sizing_count,
                "bytes":bytes,"array_status":format!("{array_status:08x}"),"array_count":count,"valid":valid,"examples":examples}));
        }
        let _ = PdhCloseQuery(query);
        json!({"first_collect":format!("{first_collect:08x}"),"second_collect":format!("{second_collect:08x}"),"counters":rows})
    }
}
fn native_adapters() -> Value {
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return json!([]); };
        let mut adapters = Vec::new();
        for i in 0..32 {
            let Ok(adapter) = factory.EnumAdapters1(i) else { break; };
            let Ok(d) = adapter.GetDesc1() else { continue; };
            let len = d.Description.iter().position(|c| *c == 0).unwrap_or(d.Description.len());
            adapters.push(json!({"name":String::from_utf16_lossy(&d.Description[..len]),"flags":d.Flags,
                "luid":format!("{:08x}:{:08x}",d.AdapterLuid.HighPart as u32,d.AdapterLuid.LowPart),
                "dedicated_gb":d.DedicatedVideoMemory as f64 / 1_073_741_824.0}));
        }
        json!(adapters)
    }
}
fn main() {
    let adapters = native_adapters();
    let counters = native_counters();
    let mut reader = HardwareMonitor::new();
    reader.request(MonitorRequest { demand: D(D::CPU | D::GPU | D::MEMORY | D::NETWORK | D::DISKS), ..Default::default() });
    let until = Instant::now() + Duration::from_secs(6);
    while Instant::now() < until { reader.poll(); std::thread::sleep(Duration::from_millis(100)); }
    let s = reader.snapshot();
    let report = json!({"native_adapters":adapters,"native":counters,"revision":s.revision,"cpu":{"state":format!("{:?}",s.cpu_state),"percent":s.cpu_percent,"logical_processors":s.cpu_topology.len()},
        "memory":{"total_gb":s.mem_total_gb,"used_gb":s.mem_used_gb,"cached_gb":s.mem_cached_gb,"commit_used_gb":s.mem_commit_used_gb,"commit_limit_gb":s.mem_commit_limit_gb},
        "gpu":s.gpus.iter().map(|g|json!({"key":g.key,"name":g.name,"kind":format!("{:?}",g.kind),"state":format!("{:?}",g.state),"source":g.source,"driver_percent":g.driver_percent,
            "windows_percent":g.windows_percent,"engine_count":g.engines.len(),"vram_available":g.vram_available,"vram_used_gb":g.vram_used_gb,"vram_total_gb":g.vram_total_gb})).collect::<Vec<_>>(),
        "disk_count":s.disks.len()});
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
    if let Some(path) = std::env::args().nth(1) { std::fs::write(path, serde_json::to_vec_pretty(&report).unwrap()).unwrap(); }
}
