use std::collections::HashMap;
use windows::core::PCWSTR;
use windows::Win32::System::Performance::{PdhOpenQueryW,PdhAddEnglishCounterW,PdhRemoveCounter,PdhCloseQuery,
    PdhCollectQueryData,PdhGetFormattedCounterArrayW,PDH_FMT_DOUBLE,PDH_FMT_COUNTERVALUE_ITEM_W};
const EXTENDED_FORMAT: windows::Win32::System::Performance::PDH_FMT=windows::Win32::System::Performance::PDH_FMT(PDH_FMT_DOUBLE.0|0x8000);
const MORE_DATA: u32 = 0x800007d2;
const MAX_ARRAY_BYTES: usize = 16 * 1024 * 1024;

// BrimDeck PdhQuery.Read leaves 4 KiB spare and retries three times. A GPU
// process can appear between sizing and reading; that must not blank every GPU.
fn fill_array(
    buffer: &mut Vec<u64>,
    mut read: impl FnMut(&mut u32, &mut u32, Option<*mut PDH_FMT_COUNTERVALUE_ITEM_W>) -> u32,
) -> Option<usize> {
    for _ in 0..3 {
        let mut bytes = (buffer.len() * 8) as u32;
        let mut count = 0;
        let ptr = (!buffer.is_empty()).then(|| buffer.as_mut_ptr().cast());
        let status = read(&mut bytes, &mut count, ptr);
        if status == MORE_DATA {
            let requested = bytes as usize;
            if requested == 0 || requested > MAX_ARRAY_BYTES { return None; }
            let capacity = requested.saturating_add(4096).min(MAX_ARRAY_BYTES);
            buffer.resize(capacity.div_ceil(8), 0);
            continue;
        }
        if status != 0 || count as usize > buffer.len() * 8 / std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() {
            return None;
        }
        return Some(count as usize);
    }
    None
}

pub const CPU:&str="\\Processor Information(*)\\% Processor Time";
pub const HV:&str="\\Hyper-V Hypervisor Logical Processor(*)\\% Total Run Time";
pub const PERF:&str="\\Processor Information(*)\\% Processor Performance";
pub const FREQ:&str="\\Processor Information(*)\\Processor Frequency";
pub const GPU:&str="\\GPU Engine(*)\\Utilization Percentage";
pub const VRAM:&str="\\GPU Adapter Memory(*)\\Dedicated Usage";
pub const SHARED:&str="\\GPU Adapter Memory(*)\\Shared Usage";
pub const ENERGY:&str="\\Energy Meter(*)\\Power";
pub const POWER:&str="\\Power Meter(*)\\Power";

#[derive(Default)]
pub struct Counters {query:isize, counters:HashMap<&'static str,isize>,missing:Vec<&'static str>,primed:bool,buffer:Vec<u64>}
impl Counters {
    pub fn set(&mut self,paths:&[&'static str])->bool {
        if paths.is_empty(){self.close();return false;}
        unsafe{if self.query==0&&PdhOpenQueryW(PCWSTR::null(),0,&mut self.query)!=0{self.query=0;return false;}}
        let remove:Vec<_>=self.counters.keys().filter(|k|!paths.contains(k)).copied().collect();
        for key in remove{if let Some(handle)=self.counters.remove(key){unsafe{let _=PdhRemoveCounter(handle);}}}
        let mut added=false;
        for &path in paths{if self.counters.contains_key(path)||self.missing.contains(&path){continue;}
            let wide:Vec<_>=path.encode_utf16().chain(Some(0)).collect();let mut handle=0;
            if unsafe{PdhAddEnglishCounterW(self.query,PCWSTR(wide.as_ptr()),0,&mut handle)}==0{self.counters.insert(path,handle);added=true;}else{self.missing.push(path);}}
        if added{self.primed=false;}added
    }
    pub fn collect(&mut self)->bool {
        if self.query==0{return false;}let ok=unsafe{PdhCollectQueryData(self.query)}==0;
        let valid=ok&&self.primed;if ok{self.primed=true;}valid
    }
    pub fn read(&mut self,path:&str,collected:bool)->Vec<(String,f64)>{
        if !collected{return Vec::new();}let Some(&counter)=self.counters.get(path)else{return Vec::new();};
        unsafe{let Some(count)=fill_array(&mut self.buffer,|bytes,count,ptr|
                PdhGetFormattedCounterArrayW(counter,EXTENDED_FORMAT,bytes,count,ptr))else{return Vec::new();};
            let ptr=self.buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let size=self.buffer.len()*8;
            if count==0{return Vec::new();}
            let start=ptr as usize;let end=start+size;let mut out=Vec::new();
            for item in std::slice::from_raw_parts(ptr,count){if !matches!(item.FmtValue.CStatus,0|1){continue;}
                let value=item.FmtValue.Anonymous.doubleValue;if !value.is_finite()||value<0.0{continue;}
                let name_ptr=item.szName.0 as usize;if name_ptr<start||name_ptr>=end||name_ptr%2!=0{continue;}
                let name=std::slice::from_raw_parts(item.szName.0,((end-name_ptr)/2).min(1024));let len=name.iter().position(|c|*c==0).unwrap_or(name.len());
                out.push((String::from_utf16_lossy(&name[..len]),value));}
            out
        }
    }
    pub fn close(&mut self){if self.query!=0{unsafe{let _=PdhCloseQuery(self.query);}}self.query=0;self.counters.clear();self.missing.clear();self.primed=false;self.buffer.clear();}
}
impl Drop for Counters{fn drop(&mut self){self.close();}}
pub fn processor_key(name:&str)->Option<(u16,u8)>{let (g,n)=name.split_once(',')?;Some((g.parse().ok()?,n.parse().ok()?))}
pub fn gpu_instance(name:&str)->Option<(i32,u32,String)>{
    let rest=name.get(name.find("luid_0x")?+7..)?;let (hi,rest)=rest.split_once("_0x")?;let lo=rest.get(..8)?;
    let engine=name.split_once("engtype_").map(|(_,s)|s.to_owned()).unwrap_or_default();
    Some((u32::from_str_radix(hi,16).ok()? as i32,u32::from_str_radix(lo,16).ok()?,engine))
}
#[cfg(test)]mod tests{use super::*;
    #[test]fn counter_array_survives_instances_appearing_after_sizing(){
        let mut buffer=Vec::new();let mut calls=0;
        let count=fill_array(&mut buffer,|bytes,count,ptr|{calls+=1;match calls{
            1=>{assert!(ptr.is_none());*bytes=64;*count=0;MORE_DATA},
            2=>{assert!(ptr.is_some());assert!(*bytes>=64+4096);*bytes=9000;MORE_DATA},
            _=>{assert!(*bytes>=9000+4096);*count=3;0}}});
        assert_eq!(count,Some(3));assert_eq!(calls,3);
        let capacity=buffer.len();let _=fill_array(&mut buffer,|_,count,ptr|{assert!(ptr.is_some());*count=0;0});
        assert_eq!(buffer.len(),capacity);
    }
    #[test]fn counter_array_stops_at_three_attempts_and_rejects_invalid_lengths(){
        let mut buffer=Vec::new();let mut calls=0;
        assert_eq!(fill_array(&mut buffer,|bytes,_,_|{calls+=1;*bytes=128;MORE_DATA}),None);
        assert_eq!(calls,3);
        assert_eq!(fill_array(&mut buffer,|bytes,_,_|{*bytes=MAX_ARRAY_BYTES as u32+1;MORE_DATA}),None);
        assert_eq!(fill_array(&mut buffer,|_,count,_|{*count=u32::MAX;0}),None);
        assert_eq!(fill_array(&mut buffer,|_,_,_|1),None);
    }
    #[test]fn parses_real_groups_and_skips_totals(){assert_eq!(processor_key("1,63"),Some((1,63)));assert!(processor_key("0,_Total").is_none());}
    #[test]fn gpu_luids_are_signed_and_memory_instances_need_no_engine(){assert_eq!(gpu_instance("pid_12_luid_0xFFFFFFFF_0x00012345_phys_0_eng_0_engtype_Compute").unwrap(),(-1,0x12345,"Compute".into()));
        assert!(gpu_instance("luid_0x00000000_0x00012345_phys_0").is_some());assert!(gpu_instance("luid_0xBAD").is_none());}}
