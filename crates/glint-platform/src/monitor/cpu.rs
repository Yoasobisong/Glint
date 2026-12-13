use std::collections::{HashMap,BTreeMap};
use glint_core::{CpuCoreSample,CoreTier,MonitorSnapshot,ReadingState};
use windows::Win32::System::SystemInformation::{GetLogicalProcessorInformationEx,RelationProcessorCore};
use super::counters::{Counters,CPU,HV,PERF,FREQ,processor_key};
use super::{NtQuery,query_bytes};

#[derive(Default)]
pub struct CpuReader {topology:Vec<CpuCoreSample>,previous:Vec<(i64,i64,i64)>,highest:HashMap<usize,f32>,missing_since:Option<f64>,pub count:usize,pub hypervisor:bool}
impl CpuReader {
    pub fn new()->Self {let topology=topology();let hypervisor=std::arch::x86_64::__cpuid(1).ecx&(1<<31)!=0;
        let count=topology.len().max(std::thread::available_parallelism().map(|n|n.get()).unwrap_or(1));Self{topology,count,hypervisor,..Default::default()}}
    pub fn prime(&mut self,nt:Option<NtQuery>){self.previous=kernel_times(nt);self.missing_since=None;}
    pub fn read(&mut self,nt:Option<NtQuery>,pdh:&mut Counters,collected:bool,s:&mut MonitorSnapshot){
        let mut busy:BTreeMap<_,_>=pdh.read(CPU,collected).into_iter().filter_map(|(n,v)|Some((processor_key(&n)?,v as f32))).collect();
        let base=pdh.read(FREQ,collected);let perf=pdh.read(PERF,collected);
        let nominal:HashMap<_,_>=base.iter().filter_map(|(n,v)|Some((processor_key(n)?,*v as f32))).collect();
        let performance:HashMap<_,_>=perf.iter().filter_map(|(n,v)|Some((processor_key(n)?,*v as f32))).collect();
        if self.hypervisor {let mut keys:Vec<_>=self.topology.iter().map(|c|(c.processor_group,c.logical_number)).collect();keys.sort();
            let hyper: BTreeMap<_,_>=pdh.read(HV,collected).into_iter().filter_map(|(n,v)|{
                let i=n.strip_prefix("Hv LP ")?.parse::<usize>().ok()?;Some((*keys.get(i)?,v as f32))}).collect();
            if !hyper.is_empty(){busy=hyper;}}
        let mut kernel=Vec::new();
        if busy.is_empty(){if let Some(bytes)=query_bytes(nt,8,128*48,2*1024*1024){for b in bytes.chunks_exact(48){kernel.push((i64::from_le_bytes(b[0..8].try_into().unwrap()),i64::from_le_bytes(b[8..16].try_into().unwrap()),i64::from_le_bytes(b[16..24].try_into().unwrap())));}}
            if kernel.len()==self.previous.len(){for (i,(now,before)) in kernel.iter().zip(&self.previous).enumerate(){let total=(now.1-before.1)+(now.2-before.2);let idle=now.0-before.0;
                if total>0&&idle>=0{busy.insert((0,i as u8),((total-idle).max(0) as f64/total as f64*100.0).clamp(0.0,100.0) as f32);}}}
            self.previous=kernel;
        }else{self.previous.clear();}
        if self.topology.is_empty(){self.topology=busy.keys().enumerate().map(|(i,(g,n))|CpuCoreSample{id:i,processor_group:*g,logical_number:*n,number:i+1,..Default::default()}).collect();}
        let mut cores=self.topology.clone();for core in &mut cores{let key=(core.processor_group,core.logical_number);core.usage_percent=busy.get(&key).copied().map(|v|v.clamp(0.0,100.0));
            if let (Some(base),Some(perf))=(nominal.get(&key),performance.get(&key)){let mhz=base*perf/100.0;if mhz.is_finite()&&mhz>0.0{let max=self.highest.entry(core.group).or_insert(*base);*max=max.max(mhz);core.frequency_mhz=Some(mhz);core.max_frequency_mhz=Some(*max);}}}
        cores.sort_by_key(|c|(c.group,c.id));
        self.publish_cores(cores,s);
        if let Some(mhz)=base.iter().find(|(n,_)|n=="_Total").and_then(|(_,b)|perf.iter().find(|(n,_)|n=="_Total").map(|(_,p)|(b*p/100.0) as f32)).filter(|v|v.is_finite()&&*v>0.0){s.cpu_frequency_mhz=Some(mhz);}
    }
    fn publish_cores(&mut self,cores:Vec<CpuCoreSample>,s:&mut MonitorSnapshot){
        let values:Vec<_>=cores.iter().filter_map(|c|c.usage_percent).collect();
        if !values.is_empty(){
            self.missing_since=None;s.cpu_state=ReadingState::Ready;s.cpu_percent=values.iter().sum::<f32>()/values.len() as f32;
            s.cpu_cores=values;s.cpu_topology=cores;
            s.cpu_track.push(s.sampled_at,Some(s.cpu_percent));s.cpu_history=s.cpu_track.points.iter().filter_map(|p|p.value.map(|v|v/100.0)).collect();
        }else{
            let since=*self.missing_since.get_or_insert(s.sampled_at);
            if s.sampled_at-since>=5.0{
                s.cpu_state=ReadingState::Unavailable("CPU 读数暂时中断".into());s.cpu_cores.clear();s.cpu_topology=cores;
                s.cpu_track.push(s.sampled_at,None);s.cpu_frequency_mhz=None;
            }else if !s.cpu_state.ready(){s.cpu_state=ReadingState::Waiting;s.cpu_topology=cores;}
        }
    }
}
fn kernel_times(nt:Option<NtQuery>)->Vec<(i64,i64,i64)> {
    query_bytes(nt,8,128*48,2*1024*1024).map(|bytes|bytes.chunks_exact(48).map(|b|(
        i64::from_le_bytes(b[0..8].try_into().unwrap()),i64::from_le_bytes(b[8..16].try_into().unwrap()),
        i64::from_le_bytes(b[16..24].try_into().unwrap()))).collect()).unwrap_or_default()
}
fn topology()->Vec<CpuCoreSample>{
    let mut size=0;unsafe{let _=GetLogicalProcessorInformationEx(RelationProcessorCore,None,&mut size);}
    if size==0||size>2*1024*1024{return Vec::new();}let mut data=vec![0u64;(size as usize).div_ceil(8)];
    if unsafe{GetLogicalProcessorInformationEx(RelationProcessorCore,Some(data.as_mut_ptr() as *mut _),&mut size)}.is_err(){return Vec::new();}
    let bytes=unsafe{std::slice::from_raw_parts(data.as_ptr() as *const u8,size as usize)};decode_topology(bytes)
}
pub fn decode_topology(bytes:&[u8])->Vec<CpuCoreSample>{
    let mut physical=Vec::new();let mut at=0;
    while at+32<=bytes.len(){let b=&bytes[at..];let relationship=u32::from_le_bytes(b[..4].try_into().unwrap());let size=u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
        if size<32||size>b.len(){break;}if relationship==0{let class=b[9];let count=u16::from_le_bytes(b[30..32].try_into().unwrap()) as usize;let mut keys=Vec::new();
            if 32+count*16<=size {for i in 0..count{let g=&b[32+i*16..48+i*16];let mask=u64::from_le_bytes(g[..8].try_into().unwrap());let group=u16::from_le_bytes(g[8..10].try_into().unwrap());
                for bit in 0..64{if mask&(1<<bit)!=0{keys.push((group,bit as u8));}}}}
            if !keys.is_empty(){physical.push((class,keys));}}
        at+=size;
    }
    let mut classes:Vec<_>=physical.iter().map(|(c,_)|*c).collect();classes.sort_by(|a,b|b.cmp(a));classes.dedup();let mut numbers=HashMap::new();let mut result=Vec::new();
    for (class,keys) in physical {let group=classes.iter().position(|c|*c==class).unwrap_or(0);let number=numbers.entry(group).or_insert(0);*number+=1;let threads=keys.len();
        let tier=if classes.len()==1{CoreTier::Unknown}else if group==0{CoreTier::Performance}else if group+1==classes.len(){CoreTier::Efficiency}else{CoreTier::Unknown};
        for (i,(pg,n)) in keys.into_iter().enumerate(){result.push(CpuCoreSample{processor_group:pg,logical_number:n,group,tier,number:*number,thread:(threads>1).then_some(i+1),..Default::default()});}}
    result.sort_by_key(|c|(c.processor_group,c.logical_number));for (i,c) in result.iter_mut().enumerate(){c.id=i;if c.tier==CoreTier::Unknown&&classes.len()==1{c.number=i+1;c.thread=None;}}
    result
}
pub fn cpu_name()->String{let mut bytes=Vec::new();if std::arch::x86_64::__cpuid(0x80000000).eax>=0x80000004{for leaf in 0x80000002..=0x80000004{let c=std::arch::x86_64::__cpuid(leaf);for value in [c.eax,c.ebx,c.ecx,c.edx]{bytes.extend(value.to_le_bytes());}}}
    String::from_utf8_lossy(&bytes).trim_matches(char::from(0)).trim().to_owned()}
#[cfg(test)]mod tests{use super::*;
    #[test]fn brief_priming_keeps_reading_but_sustained_failure_expires_it(){
        let mut reader=CpuReader::default();let mut s=MonitorSnapshot::default();s.sampled_at=10.0;
        reader.publish_cores(vec![CpuCoreSample{usage_percent:Some(25.0),..Default::default()}],&mut s);assert!(s.cpu_state.ready());
        s.sampled_at=11.0;reader.publish_cores(vec![],&mut s);assert!(s.cpu_state.ready());
        s.sampled_at=15.0;reader.publish_cores(vec![],&mut s);assert!(s.cpu_state.ready());
        s.sampled_at=16.0;reader.publish_cores(vec![],&mut s);assert!(!s.cpu_state.ready());assert!(s.cpu_state.reason().contains("中断"));
        s.sampled_at=17.0;reader.publish_cores(vec![CpuCoreSample{usage_percent:Some(0.0),..Default::default()}],&mut s);assert!(s.cpu_state.ready());assert_eq!(s.cpu_percent,0.0);
    }
    fn core(class:u8,mask:u64)->Vec<u8>{let mut v=vec![0;48];v[4..8].copy_from_slice(&48u32.to_le_bytes());v[9]=class;v[30..32].copy_from_slice(&1u16.to_le_bytes());v[32..40].copy_from_slice(&mask.to_le_bytes());v}
    #[test]fn cores_are_grouped_from_efficiency_classes_not_guessed_by_index(){let mut v=core(0,4);v.extend(core(1,3));let t=decode_topology(&v);assert_eq!(t.len(),3);assert_eq!(t[0].tier,CoreTier::Performance);assert_eq!(t[2].tier,CoreTier::Efficiency);assert_eq!(t[0].thread,Some(1));}
    #[test]fn uniform_processors_and_truncated_records_are_never_invented(){let mut v=core(0,3);v.extend(core(0,12));assert!(decode_topology(&v).iter().all(|c|c.tier==CoreTier::Unknown));assert!(decode_topology(&v[..31]).is_empty());}}
