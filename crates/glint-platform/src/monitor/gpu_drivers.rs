//! Read-only vendor APIs, ported from BrimDeck/Native/GpuDrivers.cs.
//! No DLLs or GPU drivers are installed. Missing libraries are tried once per run.
use std::collections::HashMap;
use std::ffi::c_void;
use glint_core::{plausible_temperature, plausible_watts};
use windows::core::{s, w, PCSTR, PCWSTR, GUID};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Memory::{LocalAlloc, LMEM_FIXED};
use super::Location;

#[derive(Default)]
pub(super) struct DriverReading {
    pub percent: Option<f32>, pub temperature: Option<f32>, pub watts: Option<f32>,
}
impl DriverReading {
    fn sanitized(mut self) -> Self {
        self.percent = self.percent.filter(|v|v.is_finite() && (0.0..=100.0).contains(v));
        self.temperature = self.temperature.filter(|v|plausible_temperature(*v));
        self.watts = self.watts.filter(|v|plausible_watts(*v));
        self
    }
}
pub(super) fn label(vendor:u32) -> &'static str {
    match vendor {0x10de=>"NVIDIA 驱动",0x1002=>"AMD 驱动",0x8086=>"Intel 驱动",_=>"Windows · 最忙引擎"}
}
#[derive(Default)]
pub(super) struct Drivers {
    nvidia:Option<Nvidia>, nvidia_tried:bool,
    amd:Option<Amd>, amd_tried:bool,
    intel:Option<Intel>, intel_tried:bool,
}
impl Drivers {
    pub fn read(&mut self,vendor:u32,luid:(i32,u32),location:Option<Location>,now:f64,
        usage:bool,temp:bool,power:bool)->DriverReading {
        if !usage && !temp && !power {return Default::default();}
        let result = match vendor {
            0x10de=>{
                if !self.nvidia_tried {self.nvidia_tried=true; self.nvidia=Nvidia::new();}
                self.nvidia.as_mut().map(|n|n.read(location,now,usage,temp,power))
            },
            0x1002=>{
                if !self.amd_tried {self.amd_tried=true; self.amd=Amd::new();}
                self.amd.as_mut().map(|n|n.read(location,now,usage,temp,power))
            },
            0x8086=>{
                if !self.intel_tried {self.intel_tried=true; self.intel=Intel::new();}
                self.intel.as_mut().map(|n|n.read(luid,now,usage,temp,power))
            },
            _=>None,
        };
        result.unwrap_or_default().sanitized()
    }
    pub fn prime(&mut self) {
        if let Some(intel)=&mut self.intel {intel.last.clear();}
    }
}
struct SystemDll(HMODULE);
impl SystemDll {
    fn load(name:PCWSTR)->Option<Self> {
        unsafe {LoadLibraryExW(name,None,LOAD_LIBRARY_SEARCH_SYSTEM32).ok().map(Self)}
    }
    fn get(&self,name:PCSTR)->Option<unsafe extern "system" fn()->isize> {
        unsafe {GetProcAddress(self.0,name)}
    }
}
impl Drop for SystemDll {fn drop(&mut self) {unsafe {let _=FreeLibrary(self.0);}}}

/// Adapter enumeration recovers after a driver reset, with bounded retries.
struct Backoff {at:f64,pause:f64}
impl Default for Backoff {fn default()->Self {Self {at:f64::NEG_INFINITY,pause:5.0}}}
impl Backoff {
    fn due(&self,now:f64)->bool {now-self.at>=self.pause}
    fn listed(&mut self,now:f64,found:bool) {
        self.at=now; self.pause=if found {5.0} else {(self.pause*2.0).min(600.0)};
    }
}

type NvInit=unsafe extern "C" fn()->i32;
type NvEnum=unsafe extern "C" fn(*mut *mut c_void,*mut i32)->i32;
type NvBus=unsafe extern "C" fn(*mut c_void,*mut u32)->i32;
type NvPstate=unsafe extern "C" fn(*mut c_void,*mut u32)->i32;
type NvThermal=unsafe extern "C" fn(*mut c_void,i32,*mut i32)->i32;
struct Nvidia {
    _library:SystemDll, gpus:HashMap<u32,*mut c_void>, enumerate:NvEnum, bus:NvBus,
    pstate:Option<NvPstate>, thermal:Option<NvThermal>, unload:Option<NvInit>,
    backoff:Backoff, nvml:Option<Nvml>, nvml_tried:bool,
}
impl Nvidia {
    fn new()->Option<Self> {
        unsafe {
            let library=SystemDll::load(w!("nvapi64.dll"))?;
            let query:unsafe extern "C" fn(u32)->*mut c_void=std::mem::transmute(library.get(s!("nvapi_QueryInterface"))?);
            let init=query(0x0150E828); let en=query(0xE5AC921F); let bus=query(0x1BE0B8E5);
            if [init,en,bus].iter().any(|p|p.is_null()) {return None;}
            let init:NvInit=std::mem::transmute(init);
            if init()!=0 {return None;}
            let pst=query(0x60DED2ED); let thermal=query(0xE3640A56); let unload=query(0xD22BDD7E);
            Some(Self {_library:library, gpus:HashMap::new(),enumerate:std::mem::transmute(en),bus:std::mem::transmute(bus),
                pstate:(!pst.is_null()).then(||std::mem::transmute::<*mut c_void,NvPstate>(pst)),
                thermal:(!thermal.is_null()).then(||std::mem::transmute::<*mut c_void,NvThermal>(thermal)),
                unload:(!unload.is_null()).then(||std::mem::transmute::<*mut c_void,NvInit>(unload)),
                backoff:Default::default(),nvml:None,nvml_tried:false})
        }
    }
    fn handle(&self,location:Option<Location>)->Option<*mut c_void> {
        match location {Some((bus,_,_))=>self.gpus.get(&bus).copied(),
            None=>(self.gpus.len()==1).then(||*self.gpus.values().next().unwrap())}
    }
    fn list(&mut self) {
        self.gpus.clear();
        let mut handles=[std::ptr::null_mut();64]; let mut count=0;
        unsafe {
            if (self.enumerate)(handles.as_mut_ptr(),&mut count)!=0 || !(0..=64).contains(&count) {return;}
            for handle in handles.into_iter().take(count as usize) {
                let mut bus=0;
                if !handle.is_null() && (self.bus)(handle,&mut bus)==0 {self.gpus.entry(bus).or_insert(handle);}
            }
        }
    }
    fn read(&mut self,location:Option<Location>,now:f64,usage:bool,temp:bool,power:bool)->DriverReading {
        if self.handle(location).is_none() && self.backoff.due(now) {
            self.list(); self.backoff.listed(now,self.handle(location).is_some());
        }
        let mut r=DriverReading::default();
        if let Some(handle)=self.handle(location) {
            unsafe {
                if usage {
                    if let Some(pstates)=self.pstate {
                        let mut info=[0u32;18]; info[0]=72|(1<<16);
                        if pstates(handle,info.as_mut_ptr())==0 && info[2]&1!=0 && info[3]<=100 {
                            r.percent=Some(info[3] as f32);
                        }
                    }
                }
                if temp {
                    if let Some(thermal)=self.thermal {
                        let mut info=[0i32;17]; info[0]=68|(2<<16);
                        if thermal(handle,15,info.as_mut_ptr())==0 {
                            for i in 0..info[1].clamp(0,3) as usize {
                                if info[2+i*5+4]==1 {r.temperature=Some(info[2+i*5+3] as f32);break;}
                            }
                        }
                    }
                }
            }
        }
        if power {
            if !self.nvml_tried {self.nvml_tried=true; self.nvml=Nvml::new();}
            r.watts=self.nvml.as_mut().and_then(|n|n.power(location));
        }
        if r.percent.is_none() && r.temperature.is_none() && r.watts.is_none() {self.gpus.clear();}
        r
    }
}
impl Drop for Nvidia {fn drop(&mut self) {if let Some(unload)=self.unload {unsafe {unload();}}}}

type NvmlByBus=unsafe extern "C" fn(*const u8,*mut *mut c_void)->i32;
type NvmlPower=unsafe extern "C" fn(*mut c_void,*mut u32)->i32;
struct Nvml {
    _library:SystemDll,get:NvmlByBus,power:NvmlPower,shutdown:NvInit,devices:HashMap<Location,*mut c_void>,
}
fn pci_bus_id((bus,device,function):Location)->Option<String> {
    (bus<=255 && device<=31 && function<=7).then(||format!("0000:{bus:02X}:{device:02X}.{function}\0"))
}
impl Nvml {
    fn new()->Option<Self> {
        unsafe {
            let library=SystemDll::load(w!("nvml.dll"))?;
            let init:NvInit=std::mem::transmute(library.get(s!("nvmlInit_v2"))?);
            let get:NvmlByBus=std::mem::transmute(library.get(s!("nvmlDeviceGetHandleByPciBusId_v2"))?);
            let power:NvmlPower=std::mem::transmute(library.get(s!("nvmlDeviceGetPowerUsage"))?);
            let shutdown:NvInit=std::mem::transmute(library.get(s!("nvmlShutdown"))?);
            if init()!=0 {return None;}
            Some(Self {_library:library,get,power,shutdown,devices:HashMap::new()})
        }
    }
    fn power(&mut self,location:Option<Location>)->Option<f32> {
        let location=location?; let id=pci_bus_id(location)?;
        let mut handle=self.devices.get(&location).copied().unwrap_or(std::ptr::null_mut());
        let mut watts=0u32;
        unsafe {
            if handle.is_null() && (self.get)(id.as_ptr(),&mut handle)!=0 {return None;}
            if handle.is_null() || (self.power)(handle,&mut watts)!=0 {self.devices.remove(&location);return None;}
        }
        self.devices.insert(location,handle);
        Some(watts as f32/1000.0)
    }
}
impl Drop for Nvml {fn drop(&mut self) {unsafe {(self.shutdown)();}}}

type AdlCreate=unsafe extern "C" fn(unsafe extern "system" fn(i32)->*mut c_void,i32,*mut *mut c_void)->i32;
type AdlDestroy=unsafe extern "C" fn(*mut c_void)->i32;
type AdlCount=unsafe extern "C" fn(*mut c_void,*mut i32)->i32;
type AdlInfo=unsafe extern "C" fn(*mut c_void,*mut c_void,i32)->i32;
type AdlLog=unsafe extern "C" fn(*mut c_void,i32,*mut i32)->i32;
type AdlActivity=unsafe extern "C" fn(*mut c_void,i32,*mut i32)->i32;
type AdlPower=unsafe extern "C" fn(*mut c_void,i32,i32,*mut i32)->i32;
// ADL retains this function pointer. A static callback outlives every context.
unsafe extern "system" fn adl_allocate(size:i32)->*mut c_void {
    if size<=0 || size>64*1024*1024 {return std::ptr::null_mut();}
    unsafe {LocalAlloc(LMEM_FIXED,size as usize).map(|p|p.0).unwrap_or(std::ptr::null_mut())}
}
struct Amd {
    _library:SystemDll,context:*mut c_void,destroy:AdlDestroy,count:AdlCount,info:AdlInfo,
    log:Option<AdlLog>,activity:Option<AdlActivity>,power:Option<AdlPower>,
    adapters:HashMap<Location,i32>,backoff:Backoff,
}
const ADL_INFO_SIZE:usize=1572;
fn adl_adapters(data:&[i32])->HashMap<Location,i32> {
    let mut out=HashMap::new();
    for entry in data.chunks_exact(ADL_INFO_SIZE/4) {
        if !matches!(entry[276/4],0x1002|1002) || entry[4/4]<0 {continue;}
        let (bus,device,function)=(entry[264/4],entry[268/4],entry[272/4]);
        if (0..=255).contains(&bus) && (0..=31).contains(&device) && (0..=7).contains(&function) {
            out.entry((bus as u32,device as u32,function as u32)).or_insert(entry[4/4]);
        }
    }
    out
}
fn adl_sensor(log:&[i32],sensor:usize)->Option<f32> {
    if log.get(1+sensor*2).copied()?==0 {return None;}
    Some(*log.get(2+sensor*2)? as f32)
}
impl Amd {
    fn new()->Option<Self> {
        unsafe {
            let library=SystemDll::load(w!("atiadlxx.dll"))?;
            let create:AdlCreate=std::mem::transmute(library.get(s!("ADL2_Main_Control_Create"))?);
            let destroy:AdlDestroy=std::mem::transmute(library.get(s!("ADL2_Main_Control_Destroy"))?);
            let count:AdlCount=std::mem::transmute(library.get(s!("ADL2_Adapter_NumberOfAdapters_Get"))?);
            let info:AdlInfo=std::mem::transmute(library.get(s!("ADL2_Adapter_AdapterInfo_Get"))?);
            let log=library.get(s!("ADL2_New_QueryPMLogData_Get")).map(|p|std::mem::transmute::<_,AdlLog>(p));
            let activity=library.get(s!("ADL2_Overdrive5_CurrentActivity_Get")).map(|p|std::mem::transmute::<_,AdlActivity>(p));
            let power=library.get(s!("ADL2_Overdrive6_CurrentPower_Get")).map(|p|std::mem::transmute::<_,AdlPower>(p));
            let mut context=std::ptr::null_mut();
            if create(adl_allocate,1,&mut context)!=0 || context.is_null() {
                if !context.is_null() {destroy(context);} return None;
            }
            Some(Self {_library:library,context,destroy,count,info,log,activity,power,
                adapters:HashMap::new(),backoff:Default::default()})
        }
    }
    fn index(&self,location:Option<Location>)->Option<i32> {
        match location {Some(location)=>self.adapters.get(&location).copied(),
            None=>(self.adapters.len()==1).then(||*self.adapters.values().next().unwrap())}
    }
    fn list(&mut self) {
        self.adapters.clear();let mut count=0;
        unsafe {
            if (self.count)(self.context,&mut count)!=0 || !(1..=256).contains(&count) {return;}
            let mut data=vec![0i32;count as usize*(ADL_INFO_SIZE/4)];
            for entry in data.chunks_exact_mut(ADL_INFO_SIZE/4) {entry[0]=ADL_INFO_SIZE as i32;}
            if (self.info)(self.context,data.as_mut_ptr().cast(),(data.len()*4) as i32)==0 {
                self.adapters=adl_adapters(&data);
            }
        }
    }
    fn read(&mut self,location:Option<Location>,now:f64,usage:bool,temp:bool,power:bool)->DriverReading {
        if self.index(location).is_none() && self.backoff.due(now) {
            self.list(); self.backoff.listed(now,self.index(location).is_some());
        }
        let Some(index)=self.index(location) else {return Default::default();};
        let mut r=DriverReading::default();
        unsafe {
            if let Some(log)=self.log {
                let mut data=[0i32;513]; data[0]=(data.len()*4) as i32;
                if log(self.context,index,data.as_mut_ptr())==0 {
                    if usage {r.percent=adl_sensor(&data,19);}
                    if power {r.watts=adl_sensor(&data,73).filter(|v|*v>0.0).or_else(||adl_sensor(&data,23));}
                    if temp {r.temperature=adl_sensor(&data,8).filter(|v|*v>0.0).or_else(||adl_sensor(&data,28));}
                }
            }
            if usage && r.percent.is_none() {
                if let Some(activity)=self.activity {
                    let mut data=[0i32;10]; data[0]=40;
                    if activity(self.context,index,data.as_mut_ptr())==0 {r.percent=Some(data[4] as f32);}
                }
            }
            if power && r.watts.is_none() {
                if let Some(power)=self.power {
                    let mut value=0;
                    if power(self.context,index,0,&mut value)==0 {r.watts=Some(value as f32/256.0);}
                }
            }
        }
        if r.percent.is_none() && r.temperature.is_none() && r.watts.is_none() {self.adapters.clear();}
        r
    }
}
impl Drop for Amd {fn drop(&mut self) {unsafe {(self.destroy)(self.context);}}}

#[repr(C)]
#[derive(Default)]
struct CtlInitArgs {size:u32,version:u8,app_version:u32,flags:u32,supported_version:u32,application_uid:GUID}
type CtlInit=unsafe extern "C" fn(*mut CtlInitArgs,*mut *mut c_void)->i32;
type CtlClose=unsafe extern "C" fn(*mut c_void)->i32;
type CtlEnum=unsafe extern "C" fn(*mut c_void,*mut u32,*mut *mut c_void)->i32;
type CtlProperties=unsafe extern "C" fn(*mut c_void,*mut c_void)->i32;
type CtlTelemetry=unsafe extern "C" fn(*mut c_void,*mut c_void)->i32;
struct Intel {
    _library:SystemDll,api:*mut c_void,close:CtlClose,enumerate:CtlEnum,properties:CtlProperties,telemetry:CtlTelemetry,
    devices:HashMap<(i32,u32),*mut c_void>,last:HashMap<(i32,u32),Telemetry>,backoff:Backoff,
}
#[derive(Clone,Copy,Default)]
struct Telemetry {at:Option<f64>,busy:Option<f64>,card:Option<f64>,chip:Option<f64>,temperature:Option<f64>}
fn item(data:&[u8],offset:usize)->Option<f64> {
    if data.get(offset).copied()?==0 {return None;}
    let kind=i32::from_ne_bytes(data.get(offset+8..offset+12)?.try_into().ok()?);
    if kind!=9 {return None;}
    let v=f64::from_ne_bytes(data.get(offset+16..offset+24)?.try_into().ok()?);
    v.is_finite().then_some(v)
}
impl Telemetry {
    fn from_bytes(data:&[u8])->Self {
        Self {at:item(data,8),busy:item(data,128),card:item(data,384),chip:item(data,32),temperature:item(data,104)}
    }
    fn rate(&self,old:&Self,before:Option<f64>,after:Option<f64>)->Option<f32> {
        let elapsed=self.at?-old.at?;let delta=after?-before?;
        if elapsed<=0.0 || elapsed>120.0 || delta<0.0 {return None;}
        let rate=(delta/elapsed) as f32;
        rate.is_finite().then_some(rate)
    }
}
impl Intel {
    fn new()->Option<Self> {
        unsafe {
            let library=SystemDll::load(w!("ControlLib.dll"))?;
            let init:CtlInit=std::mem::transmute(library.get(s!("ctlInit"))?);
            let close:CtlClose=std::mem::transmute(library.get(s!("ctlClose"))?);
            let enumerate:CtlEnum=std::mem::transmute(library.get(s!("ctlEnumerateDevices"))?);
            let properties:CtlProperties=std::mem::transmute(library.get(s!("ctlGetDeviceProperties"))?);
            let telemetry:CtlTelemetry=std::mem::transmute(library.get(s!("ctlPowerTelemetryGet"))?);
            let mut args=CtlInitArgs {size:std::mem::size_of::<CtlInitArgs>() as u32,app_version:1<<16|1,flags:1,..Default::default()};
            let mut api=std::ptr::null_mut();
            if init(&mut args,&mut api)!=0 || api.is_null() {if !api.is_null() {close(api);}return None;}
            Some(Self {_library:library,api,close,enumerate,properties,telemetry,devices:HashMap::new(),
                last:HashMap::new(),backoff:Default::default()})
        }
    }
    fn list(&mut self) {
        self.devices.clear(); self.last.clear();let mut count=0;
        unsafe {
            if (self.enumerate)(self.api,&mut count,std::ptr::null_mut())!=0 || !(1..=64).contains(&count) {return;}
            let mut devices=vec![std::ptr::null_mut();count as usize]; let capacity=count;
            if (self.enumerate)(self.api,&mut count,devices.as_mut_ptr())!=0 || count>capacity {return;}
            for device in devices.into_iter().take(count as usize) {
                if device.is_null() {continue;}
                let mut data=[0u64;40];let mut luid=[0u32;2];
                let bytes=std::slice::from_raw_parts_mut(data.as_mut_ptr().cast::<u8>(),320);
                bytes[..4].copy_from_slice(&320u32.to_ne_bytes());bytes[4]=2;
                std::ptr::write_unaligned(bytes.as_mut_ptr().add(8).cast::<*mut u32>(),luid.as_mut_ptr());
                bytes[16..20].copy_from_slice(&8u32.to_ne_bytes());
                if (self.properties)(device,data.as_mut_ptr().cast())==0
                    && u32::from_ne_bytes(bytes[20..24].try_into().unwrap())==1 && luid!=[0,0] {
                    self.devices.entry((luid[1] as i32,luid[0])).or_insert(device);
                }
            }
        }
    }
    fn read(&mut self,luid:(i32,u32),now:f64,usage:bool,temp:bool,power:bool)->DriverReading {
        if !self.devices.contains_key(&luid) && self.backoff.due(now) {
            self.list(); self.backoff.listed(now,self.devices.contains_key(&luid));
        }
        let Some(&device)=self.devices.get(&luid) else {return Default::default();};
        let mut data=[0u64;128];
        let current=unsafe {
            let bytes=std::slice::from_raw_parts_mut(data.as_mut_ptr().cast::<u8>(),1024);
            bytes[..4].copy_from_slice(&1024u32.to_ne_bytes());bytes[4]=1;
            if (self.telemetry)(device,data.as_mut_ptr().cast())!=0 {self.devices.clear();self.last.clear();return Default::default();}
            Telemetry::from_bytes(bytes)
        };
        let old=self.last.insert(luid,current);
        let mut r=DriverReading {temperature:temp.then_some(current.temperature).flatten().map(|v|v as f32),..Default::default()};
        if let Some(old)=old {
            if usage {r.percent=current.rate(&old,old.busy,current.busy).map(|v|(v*100.0).clamp(0.0,100.0));}
            if power {r.watts=current.rate(&old,old.card,current.card).or_else(||current.rate(&old,old.chip,current.chip));}
        }
        r
    }
}
impl Drop for Intel {fn drop(&mut self) {unsafe {(self.close)(self.api);}}}

#[cfg(test)] mod tests {
    use super::*;
    #[test] fn pci_power_identity_keeps_device_and_function_not_just_bus() {
        assert_eq!(pci_bus_id((3,17,2)).unwrap(),"0000:03:11.2\0");
        assert!(pci_bus_id((256,0,0)).is_none());assert!(pci_bus_id((3,32,0)).is_none());
    }
    #[test] fn adl_layout_deduplicates_outputs_accepts_both_vendor_encodings() {
        let mut data=vec![0i32;ADL_INFO_SIZE/4*3];
        for (i,e) in data.chunks_exact_mut(ADL_INFO_SIZE/4).enumerate() {
            e[1]=i as i32;e[66]=5;e[67]=1;e[68]=0;e[69]=if i==0 {1002} else {0x1002};
        }
        let map=adl_adapters(&data);assert_eq!(map.len(),1);assert_eq!(map[&(5,1,0)],0);
        data[66]=-1;assert_eq!(adl_adapters(&data)[&(5,1,0)],1);
    }
    #[test] fn adl_supported_zero_is_a_reading_not_a_missing_sensor() {
        let mut data=[0i32;513];data[1+19*2]=1;
        assert_eq!(adl_sensor(&data,19),Some(0.0));assert_eq!(adl_sensor(&data,73),None);
        assert_eq!(adl_sensor(&data,256),None);
    }
    #[test] fn intel_abi_and_counter_items_match_control_library() {
        assert_eq!(std::mem::size_of::<CtlInitArgs>(),36);
        assert_eq!(std::mem::offset_of!(CtlInitArgs,app_version),8);
        let mut data=[0u8;1024];data[104]=1;
        data[112..116].copy_from_slice(&9i32.to_ne_bytes());data[120..128].copy_from_slice(&52.0f64.to_ne_bytes());
        assert_eq!(Telemetry::from_bytes(&data).temperature,Some(52.0));
        data[104]=0;assert_eq!(item(&data,104),None);assert_eq!(item(&[],104),None);
    }
    #[test] fn energy_rates_reject_resets_but_keep_idle_zero() {
        let old=Telemetry {at:Some(10.0),busy:Some(2.0),card:Some(100.0),..Default::default()};
        let new=Telemetry {at:Some(12.0),busy:Some(2.0),card:Some(120.0),..Default::default()};
        assert_eq!(new.rate(&old,old.busy,new.busy),Some(0.0));
        assert_eq!(new.rate(&old,old.card,new.card),Some(10.0));
        assert_eq!(new.rate(&old,Some(200.0),Some(120.0)),None);
        assert_eq!(old.rate(&new,new.card,old.card),None);
    }
    #[test] fn missing_driver_lists_use_bounded_backoff() {
        let mut b=Backoff::default();assert!(b.due(0.0));
        b.listed(0.0,false);assert!(!b.due(5.0));assert!(b.due(10.0));
        for i in 0..20 {b.listed(i as f64,false);}assert_eq!(b.pause,600.0);
        b.listed(20.0,true);assert_eq!(b.pause,5.0);
    }
}
