//! Fixed internal volumes only. Capacity is refreshed off-thread every ten
//! seconds, SSD temperature every thirty. Read-only IOCTLs never request writes.
use std::collections::{HashMap,HashSet};
use std::sync::{Arc,Mutex};
use std::sync::atomic::{AtomicBool,Ordering};
use glint_core::{DiskVolume,MonitorSnapshot,ReadingState,plausible_temperature};
use windows::core::{PCWSTR,HRESULT};
use windows::Win32::Foundation::{CloseHandle,HANDLE,WAIT_OBJECT_0,ERROR_IO_PENDING};
use windows::Win32::Storage::FileSystem::{CreateFileW,GetLogicalDrives,GetDriveTypeW,GetDiskFreeSpaceExW,
    GetVolumeInformationW,GetVolumeNameForVolumeMountPointW,QueryDosDeviceW,OPEN_EXISTING,
    FILE_SHARE_READ,FILE_SHARE_WRITE,FILE_FLAG_OVERLAPPED};
use windows::Win32::System::IO::{DeviceIoControl,OVERLAPPED,CancelIoEx,GetOverlappedResult};
use windows::Win32::System::Threading::{CreateEventW,WaitForSingleObject};

#[derive(Default)]struct Published{volumes:Vec<DiskVolume>,at:f64,temperature_at:Option<f64>,done:bool}
#[derive(Default)]pub struct StorageReader{
    published:Arc<Mutex<Published>>,busy:Arc<AtomicBool>,asked:Option<f64>,temperature_requested:bool,
}
impl StorageReader{
    pub fn rest(&mut self){self.asked=None;}
    pub fn sample(&mut self,s:&mut MonitorSnapshot,temperature:bool){
        let now=s.sampled_at;
        if let Ok(p)=self.published.try_lock(){
            s.disks=p.volumes.clone();
            if !temperature||p.temperature_at.is_none_or(|t|now-t>60.0){for d in &mut s.disks{d.temperature=None;}}
            s.disk_state=if !p.done||now-p.at>30.0{ReadingState::Waiting}else if s.disks.is_empty(){ReadingState::Unavailable("未找到可读取的内部分区".into())}else{ReadingState::Ready};
        }
        let want_temp=temperature&&!self.temperature_requested;
        if (self.asked.is_none_or(|t|now-t>=10.0)||want_temp)&&!self.busy.swap(true,Ordering::SeqCst){
            self.asked=Some(now);self.temperature_requested=temperature;
            let slot=self.published.clone();let busy=self.busy.clone();
            let spawned=std::thread::Builder::new().name("Glint storage readings".into()).spawn(move||{
                let old=slot.lock().ok().map(|p|(p.volumes.clone(),p.temperature_at));
                let heat_due=temperature&&old.as_ref().and_then(|(_,t)|*t).is_none_or(|t|now-t>=30.0);
                let mut volumes=volumes(heat_due);
                if temperature&&!heat_due{if let Some((before,_))=&old{for d in &mut volumes{
                    if let Some(old)=before.iter().find(|o|o.physical_id==d.physical_id&&o.mount==d.mount) {
                        d.temperature=old.temperature;
                        d.temperature_warning=old.temperature_warning;
                        d.temperature_critical=old.temperature_critical;
                    }
                }}}
                if let Ok(mut p)=slot.lock(){*p=Published{volumes,at:now,temperature_at:if heat_due{Some(now)}else{old.and_then(|(_,t)|t)},done:true};}
                busy.store(false,Ordering::SeqCst);
            });if spawned.is_err(){self.busy.store(false,Ordering::SeqCst);}
        }
    }
}
struct Device(HANDLE);
impl Drop for Device{fn drop(&mut self){unsafe{let _=CloseHandle(self.0);}}}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
/// Enumerate letters only; never query capacity or wake disks on the settings thread.
pub(super) fn choices()->Vec<String>{unsafe{
    let mask=GetLogicalDrives();(0..26u8).filter(|bit|mask&(1u32<<bit)!=0).filter_map(|bit|{
        let letter=format!("{}:",(b'A'+bit) as char);let root=wide(&format!("{letter}\\"));
        (GetDriveTypeW(PCWSTR(root.as_ptr()))==3).then_some(letter)
    }).collect()
}}
fn open(path:&str)->Option<Device>{let p=wide(path);unsafe{
    Some(Device(CreateFileW(PCWSTR(p.as_ptr()),0,FILE_SHARE_READ|FILE_SHARE_WRITE,None,OPEN_EXISTING,FILE_FLAG_OVERLAPPED,None).ok()?))
}}
fn ioctl(device:&Device,code:u32,input:&[u8],size:usize)->Option<Vec<u8>>{unsafe{
    let event=Device(CreateEventW(None,true,false,None).ok()?);
    let mut ov=OVERLAPPED{hEvent:event.0,..Default::default()};
    let mut output=vec![0u64;size.div_ceil(8)];let mut returned=0u32;
    let result=DeviceIoControl(device.0,code,if input.is_empty(){None}else{Some(input.as_ptr().cast())},input.len() as u32,
        Some(output.as_mut_ptr().cast()),size as u32,Some(&mut returned),Some(&mut ov));
    if let Err(e)=result{
        if e.code()!=HRESULT::from_win32(ERROR_IO_PENDING.0){return None;}
        if WaitForSingleObject(event.0,1200)!=WAIT_OBJECT_0{
            let _=CancelIoEx(device.0,Some(&ov));
            // Keep overlapped and buffer alive until cancellation actually completes.
            let _=GetOverlappedResult(device.0,&ov,&mut returned,true);return None;
        }
        GetOverlappedResult(device.0,&ov,&mut returned,false).ok()?;
    }
    if returned as usize>size{return None;}
    Some(std::slice::from_raw_parts(output.as_ptr().cast(),returned as usize).to_vec())
}}
fn property(device:&Device,id:u32)->Option<Vec<u8>>{
    let mut input=[0u8;12];input[..4].copy_from_slice(&id.to_le_bytes());ioctl(device,0x2d1400,&input,1024)
}
#[derive(Clone)]struct Description{model:String,bus:u32,removable:bool,temperature:Option<f32>,warning:Option<f32>,critical:Option<f32>}
fn description(device:&Device,temperature:bool)->Option<Description>{
    let b=property(device,0)?;if b.len()<32{return None;}
    let bus=u32::from_le_bytes(b[28..32].try_into().unwrap());let removable=b[10]!=0;
    let product=u32::from_le_bytes(b[16..20].try_into().unwrap()) as usize;
    let model=b.get(product..).filter(|_|product>=32).map(|s|String::from_utf8_lossy(&s[..s.iter().position(|v|*v==0).unwrap_or(s.len())]).trim().into()).unwrap_or_default();
    let solid=property(device,7).is_some_and(|p|p.len()>=9&&p[8]==0);
    let mut d=Description{model,bus,removable,temperature:None,warning:None,critical:None};
    if temperature&&internal(bus,removable)&&solid&&bus!=8{
        if let Some(b)=property(device,52) {
            d.temperature=temperature_property(&b);
            if d.temperature.is_some() {(d.warning,d.critical)=temperature_thresholds(&b);}
        }
        if d.temperature.is_none()&&bus==17{
            let mut request=vec![0u8;1024];for (at,v) in [(0,50u32),(8,3),(12,2),(16,2),(24,40),(28,512)]{request[at..at+4].copy_from_slice(&v.to_le_bytes());}
            d.temperature=ioctl(device,0x2d1400,&request,1024).and_then(|b|health_log(&b));
        }
    }
    Some(d)
}
pub fn internal(bus:u32,removable:bool)->bool{!removable&&!matches!(bus,7|12|13|14)}
pub fn temperature_property(b:&[u8])->Option<f32>{
    if b.len()<40||u16::from_le_bytes(b[12..14].try_into().unwrap())<1{return None;}
    let value=i16::from_le_bytes(b[26..28].try_into().unwrap()) as f32;
    (value>0.0&&plausible_temperature(value)).then_some(value)
}
fn temperature_thresholds(b:&[u8])->(Option<f32>,Option<f32>){
    if b.len()<40{return (None,None);}
    let threshold=|at|{let t=i16::from_le_bytes(b[at..at+2].try_into().unwrap()) as f32;plausible_temperature(t).then_some(t)};
    let (warning,critical)=(threshold(10),threshold(8));
    if warning.zip(critical).is_some_and(|(w,c)|c<w){(None,None)}else{(warning,critical)}
}
pub fn health_log(b:&[u8])->Option<f32>{
    if b.len()<48||u32::from_le_bytes(b[..4].try_into().unwrap())!=48||u32::from_le_bytes(b[4..8].try_into().unwrap())!=48{return None;}
    let offset=u32::from_le_bytes(b[24..28].try_into().unwrap()) as usize;
    let count=u32::from_le_bytes(b[28..32].try_into().unwrap()) as usize;
    if offset<40||count<512||8usize.checked_add(offset)?.checked_add(512)?>b.len(){return None;}
    let k=u16::from_le_bytes(b[8+offset+1..8+offset+3].try_into().unwrap());
    let v=k as f32-273.0;(k!=0&&plausible_temperature(v)).then_some(v)
}
fn volumes(temperature:bool)->Vec<DiskVolume>{unsafe{
    let mut out=Vec::new();let mut seen=HashSet::new();let mut drives:HashMap<u32,Option<Description>>=HashMap::new();
    let mask=GetLogicalDrives();
    for bit in 0..26u32{
        if mask&(1<<bit)==0{continue;}let letter=format!("{}:",(b'A'+bit as u8) as char);let root=wide(&format!("{letter}\\"));let lw=wide(&letter);
        if GetDriveTypeW(PCWSTR(root.as_ptr()))!=3{continue;}
        let mut target=[0u16;1024];
        if QueryDosDeviceW(PCWSTR(lw.as_ptr()),Some(&mut target))>0&&String::from_utf16_lossy(&target[..4]).starts_with("\\??\\"){continue;}
        let mut guid=[0u16;1024];
        if GetVolumeNameForVolumeMountPointW(PCWSTR(root.as_ptr()),&mut guid).is_ok(){
            let len=guid.iter().position(|v|*v==0).unwrap_or(guid.len());if !seen.insert(String::from_utf16_lossy(&guid[..len]).to_lowercase()){continue;}
        }
        let Some(volume)=open(&format!("\\\\.\\{letter}"))else{continue;};
        let Some(extents)=ioctl(&volume,0x560000,&[],8+24*32)else{continue;};
        if extents.len()<32{continue;}
        let count=u32::from_le_bytes(extents[..4].try_into().unwrap()) as usize;
        if count==0||count>32||8+count*24>extents.len(){continue;}
        let first=u32::from_le_bytes(extents[8..12].try_into().unwrap());
        let number=(first<64&&(0..count).all(|i|u32::from_le_bytes(extents[8+i*24..12+i*24].try_into().unwrap())==first)).then_some(first);
        let mut heat=None;let mut warning=None;let mut critical=None;let mut model=String::new();
        if let Some(n)=number{
            let d=drives.entry(n).or_insert_with(||open(&format!("\\\\.\\PhysicalDrive{n}")).and_then(|d|description(&d,temperature)));
            let Some(d)=d else{continue;};if !internal(d.bus,d.removable){continue;}heat=d.temperature;warning=d.warning;critical=d.critical;model=d.model.clone();
        }
        let mut total=0u64;let mut free=0u64;
        if GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()),None,Some(&mut total),Some(&mut free)).is_err()||total<1<<30{continue;}
        let mut label=[0u16;256];let _=GetVolumeInformationW(PCWSTR(root.as_ptr()),Some(&mut label),None,None,None,None);
        let len=label.iter().position(|v|*v==0).unwrap_or(label.len());let label=String::from_utf16_lossy(&label[..len]);
        out.push(DiskVolume{mount:letter,total_gb:total as f32/1_073_741_824.0,used_gb:total.saturating_sub(free) as f32/1_073_741_824.0,
            name:if label.is_empty(){model}else{label},physical_id:number,temperature:heat,temperature_warning:warning,temperature_critical:critical});
    }
    out
}}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn disk_temperature_keeps_valid_device_thresholds_and_rejects_reversed_or_missing_ones(){
        let mut b=vec![0u8;40];b[12..14].copy_from_slice(&1u16.to_le_bytes());b[26..28].copy_from_slice(&62i16.to_le_bytes());
        b[8..10].copy_from_slice(&85i16.to_le_bytes());b[10..12].copy_from_slice(&80i16.to_le_bytes());
        assert_eq!(temperature_property(&b),Some(62.0));assert_eq!(temperature_thresholds(&b),(Some(80.0),Some(85.0)));
        b[8..10].copy_from_slice(&65i16.to_le_bytes());assert_eq!(temperature_thresholds(&b),(None,None));
        assert_eq!(temperature_thresholds(&b[..10]),(None,None));
    }
    #[test]fn external_removable_and_virtual_drives_are_not_internal(){for b in [7,12,13,14]{assert!(!internal(b,false));}assert!(!internal(17,true));assert!(internal(8,false));assert!(internal(17,false));}
    #[test]fn nvme_log_checks_lengths_offsets_and_kelvin(){let mut b=vec![0u8;560];b[..4].copy_from_slice(&48u32.to_le_bytes());b[4..8].copy_from_slice(&48u32.to_le_bytes());
        b[24..28].copy_from_slice(&40u32.to_le_bytes());b[28..32].copy_from_slice(&512u32.to_le_bytes());b[49..51].copy_from_slice(&320u16.to_le_bytes());assert_eq!(health_log(&b),Some(47.0));assert!(health_log(&b[..100]).is_none());}
}
