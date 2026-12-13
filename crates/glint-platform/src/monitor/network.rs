use std::collections::HashMap;
use std::sync::{Arc,Mutex};
use std::sync::atomic::{AtomicBool,Ordering};
use glint_core::{MonitorSnapshot,ReadingState,TrafficPeriod};
use windows::Win32::NetworkManagement::IpHelper::{GetIfTable2,FreeMibTable,MIB_IF_TABLE2};
use windows::Networking::Connectivity::{NetworkInformation,NetworkUsageStates,TriStates,DataUsageGranularity};
use windows::Foundation::DateTime;
use windows::Win32::Foundation::{FILETIME,SYSTEMTIME};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Time::{TzSpecificLocalTimeToSystemTime,SystemTimeToFileTime};
use windows::Win32::System::WinRT::{RoInitialize,RO_INIT_MULTITHREADED,RoUninitialize};

#[derive(Default)]
pub struct NetworkReader {previous:HashMap<u64,(u64,u64)>,at:Option<f64>,traffic:Arc<Mutex<[Option<(f64,f64,f64)>;4]>>,busy:Arc<AtomicBool>,asked:Option<f64>,requested:u8}
impl NetworkReader {
    pub fn prime(&mut self){self.previous.clear();self.at=None;}
    pub fn sample(&mut self,s:&mut MonitorSnapshot,period:TrafficPeriod,requested:u8){
        let now=s.sampled_at;
        self.sample_rates(s,read_counters);
        s.traffic_period=period;
        if let Ok(slot)=self.traffic.lock(){
            s.net_totals_by_period=slot.map(|v|v.filter(|(_,_,at)|now-at<=90.0).map(|(d,u,_)|(d,u)));
            s.net_totals=s.net_totals_by_period[period as usize];
        }
        let requested=requested&0b1111;
        if self.requested!=requested {self.asked=None;self.requested=requested;}
        // Compact network speed does not need the Windows usage database.
        if requested!=0&&self.asked.is_none_or(|t|now-t>=30.0)&&!self.busy.swap(true,Ordering::SeqCst){
            self.asked=Some(now);let result=self.traffic.clone();let busy=self.busy.clone();
            let spawn=std::thread::Builder::new().name("Glint Windows traffic record".into()).spawn(move||{
                let initialized=unsafe{RoInitialize(RO_INIT_MULTITHREADED)}.is_ok();
                for p in TrafficPeriod::ALL{if requested&(1<<p as u8)==0{continue;}
                    let sums=traffic_totals(p);let at=super::sample_seconds();
                    if let Ok(mut s)=result.lock(){s[p as usize]=sums.map(|(d,u)|(d,u,at));}
                }
                if initialized{unsafe{RoUninitialize();}}busy.store(false,Ordering::SeqCst);
            });if spawn.is_err(){self.busy.store(false,Ordering::SeqCst);}}
    }
    fn sample_rates(&mut self,s:&mut MonitorSnapshot,read:impl FnOnce()->Option<HashMap<u64,(u64,u64)>>){
        let now=s.sampled_at;let before=self.at;
        if !super::rate_read_due(&mut self.at,now){return;}
        let current=read();
        match current {
            Some(current) if !current.is_empty()=>{if let Some(before)=before {
                let (down,up)=network_delta(&self.previous,&current,now-before);s.net_down_kbps=(down/1000.0) as f32;s.net_up_kbps=(up/1000.0) as f32;s.net_state=ReadingState::Ready;
            }else{s.net_state=ReadingState::Waiting;}self.previous=current;}
            Some(_)=>{self.prime();s.net_state=ReadingState::Unavailable("未找到物理网络适配器".into());}
            None=>{self.prime();s.net_state=ReadingState::Unavailable("Windows 网络计数器暂不可读".into());}
        }
        s.net_down_track.push(now,s.net_state.ready().then_some(s.net_down_kbps*1000.0));s.net_up_track.push(now,s.net_state.ready().then_some(s.net_up_kbps*1000.0));
        s.net_down_history=s.net_down_track.points.iter().filter_map(|p|p.value).collect();s.net_up_history=s.net_up_track.points.iter().filter_map(|p|p.value).collect();
    }
}
fn read_counters()->Option<HashMap<u64,(u64,u64)>>{unsafe{let mut table: *mut MIB_IF_TABLE2=std::ptr::null_mut();if GetIfTable2(&mut table).0!=0||table.is_null(){return None;}
    let mut out=HashMap::new();let count=(*table).NumEntries as usize;if count<=65536{for row in std::slice::from_raw_parts((*table).Table.as_ptr(),count){
        let flags=row.InterfaceAndOperStatusFlags._bitfield;
        if flags&1!=0&&flags&2==0&&row.Type!=24{out.insert(row.InterfaceLuid.Value,(row.InOctets,row.OutOctets));}
    }}FreeMibTable(table as *const _);Some(out)}}
pub fn network_delta(before:&HashMap<u64,(u64,u64)>,after:&HashMap<u64,(u64,u64)>,seconds:f64)->(f64,f64){
    if !seconds.is_finite()||seconds<=0.0{return (0.0,0.0);}let mut d=0u64;let mut u=0u64;
    for (key,(down,up)) in after{if let Some((bd,bu))=before.get(key){d=d.saturating_add(down.saturating_sub(*bd));u=u.saturating_add(up.saturating_sub(*bu));}}
    (d as f64/seconds,u as f64/seconds)
}
fn traffic_totals(period:TrafficPeriod)->Option<(f64,f64)>{
    let unix=super::now_seconds();let ticks=(unix*10_000_000.0) as i64+116_444_736_000_000_000;let end=DateTime{UniversalTime:ticks};
    let start=if period==TrafficPeriod::Today {unsafe{let mut local=GetLocalTime();local.wHour=0;local.wMinute=0;local.wSecond=0;local.wMilliseconds=0;
        let mut utc=SYSTEMTIME::default();let mut ft=FILETIME::default();TzSpecificLocalTimeToSystemTime(None,&local,&mut utc).ok()?;SystemTimeToFileTime(&utc,&mut ft).ok()?;
        ((ft.dwHighDateTime as u64)<<32|ft.dwLowDateTime as u64) as i64}}
        else{ticks-match period{TrafficPeriod::Day=>86400,TrafficPeriod::Week=>7*86400,TrafficPeriod::Month=>30*86400,_=>0}*10_000_000};
    let states=NetworkUsageStates{Roaming:TriStates::DoNotCare,Shared:TriStates::DoNotCare};let profiles=NetworkInformation::GetConnectionProfiles().ok()?;let mut down=0.0;let mut up=0.0;
    for profile in profiles {let physical=profile.IsWlanConnectionProfile().unwrap_or(false)||profile.IsWwanConnectionProfile().unwrap_or(false)||profile.NetworkAdapter().ok().and_then(|a|a.IanaInterfaceType().ok())==Some(6);
        if !physical {continue;}let usage=profile.GetNetworkUsageAsync(DateTime{UniversalTime:start},end,DataUsageGranularity::Total,states).ok()?.get().ok()?;
        for u in usage{down+=u.BytesReceived().ok()? as f64;up+=u.BytesSent().ok()? as f64;}}
    Some((down,up))
}
#[cfg(test)]mod tests{use super::*;
    #[test]fn rapid_page_requests_preserve_real_rates_history_and_the_original_baseline(){
        let mut reader=NetworkReader::default();let mut s=MonitorSnapshot{sampled_at:10.0,..Default::default()};
        reader.sample_rates(&mut s,||Some(HashMap::from([(1,(1_000,2_000))])));
        assert!(!s.net_state.ready());
        s.sampled_at=10.3;reader.sample_rates(&mut s,||Some(HashMap::from([(1,(1_300,2_150))])));
        assert!(s.net_state.ready());assert!((s.net_down_kbps-1.0).abs()<0.001);
        let count=s.net_down_track.points.len();let rate=s.net_down_kbps;
        for i in 1..20{s.sampled_at=10.3+i as f64*0.01;reader.sample_rates(&mut s,||panic!("A too-short interval queried the adapter"));
            assert!(s.net_state.ready());assert_eq!(s.net_down_kbps,rate);assert_eq!(s.net_down_track.points.len(),count);assert_eq!(reader.at,Some(10.3));}
        s.sampled_at=10.6;reader.sample_rates(&mut s,||Some(HashMap::from([(1,(1_600,2_300))])));
        assert!(s.net_state.ready());assert!((s.net_down_kbps-1.0).abs()<0.001);assert!((s.net_up_kbps-0.5).abs()<0.001);
        assert_eq!(s.net_down_track.points.len(),count+1);assert!(s.net_down_track.points.last().unwrap().value.is_some());
    }
    #[test]fn genuine_adapter_failure_is_not_hidden_as_a_cached_ready_value(){
        let mut reader=NetworkReader::default();let mut s=MonitorSnapshot{sampled_at:10.0,..Default::default()};
        reader.sample_rates(&mut s,||Some(HashMap::from([(1,(100,200))])));
        s.sampled_at=10.3;reader.sample_rates(&mut s,||Some(HashMap::from([(1,(100,200))])));
        assert!(s.net_state.ready());assert_eq!(s.net_down_kbps,0.0);
        s.sampled_at=10.6;reader.sample_rates(&mut s,||None);
        assert!(matches!(s.net_state,ReadingState::Unavailable(_)));assert!(s.net_down_track.points.last().unwrap().value.is_none());
        s.sampled_at=10.9;reader.sample_rates(&mut s,||Some(HashMap::from([(1,(400,500))])));
        assert_eq!(s.net_state,ReadingState::Waiting);
    }
    #[test]fn sixty_four_bit_counters_never_wrap_at_four_gigabytes(){let b=HashMap::from([(1,(4_294_967_000,7_000_000_000))]);let a=HashMap::from([(1,(4_295_967_000,7_000_100_000))]);assert_eq!(network_delta(&b,&a,1.0),(1_000_000.0,100_000.0));}
    #[test]fn new_removed_and_reset_adapters_do_not_create_spikes(){let b=HashMap::from([(1,(100,200)),(2,(300,400))]);let a=HashMap::from([(1,(10,20)),(3,(10_000_000,1_000_000))]);assert_eq!(network_delta(&b,&a,1.0),(0.0,0.0));}}
