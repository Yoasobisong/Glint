use std::collections::{HashMap, HashSet};
use glint_core::{MonitorSnapshot, ProcEntry, ReadingState};
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE, FILETIME, ERROR_INVALID_PARAMETER};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess, IsProcessCritical};
use super::{NtQuery, QueryBuffer, query_bytes};

#[derive(Debug,Clone)]
pub(super) struct ProcessRow {pub pid:u32,pub parent:u32,pub created:u64,pub time:u64,pub memory:u64,pub image:String}
pub(super) fn table(nt:Option<NtQuery>)->Option<Vec<ProcessRow>>{
    let bytes=query_bytes(nt,5,1024*1024,64*1024*1024)?;
    Some(decode(&bytes))
}
fn decode(b:&QueryBuffer)->Vec<ProcessRow>{
    let mut out=Vec::new();let mut at=0usize;let base=b.as_ptr() as usize;let end=base+b.len();
    while at+96<=b.len()&&out.len()<65536{
        let r=&b[at..];let u32at=|i|u32::from_le_bytes(r[i..i+4].try_into().unwrap());
        let u64at=|i|u64::from_le_bytes(r[i..i+8].try_into().unwrap());
        let next=u32at(0) as usize;if next!=0&&(next<96||next>b.len()-at){break;}
        let pid=u64at(80);let pointer=u64at(64) as usize;let length=u16::from_le_bytes(r[56..58].try_into().unwrap()) as usize;
        if pid>0&&pid<=u32::MAX as u64{
            let image=if length>0&&length<=4096&&length%2==0&&pointer%2==0&&pointer>=base&&pointer.checked_add(length).is_some_and(|v|v<=end){
                // All pointers and lengths are checked against the original NT allocation.
                String::from_utf16_lossy(unsafe{std::slice::from_raw_parts(pointer as *const u16,length/2)})
            }else if pid==4{"System".into()}else{String::new()};
            if !image.is_empty(){out.push(ProcessRow{pid:pid as u32,parent:u64at(88) as u32,created:u64at(32),
                time:u64at(40).saturating_add(u64at(48)),memory:(u64at(8) as i64).max(0) as u64,image});}
        }
        if next==0{break;}at+=next;
    }
    out
}
#[derive(Default)]
pub struct ProcessReader{
    previous:HashMap<u32,(u64,u64)>,at:Option<f64>,last:Option<f64>,
    priming:bool,
    // Paths belong to an actual process identity, not its shared executable name.
    paths:HashMap<(u32,u64),String>,icons:HashMap<String,Option<std::sync::Arc<Vec<u8>>>>,
}
impl ProcessReader{
    pub fn rest(&mut self){self.previous.clear();self.at=None;self.last=None;self.priming=false;}
    pub fn needs_prime(&self)->bool{self.priming}
    /// Publish the cheap process table before shell icon lookups or other providers.
    pub fn read(&mut self,nt:Option<NtQuery>,count:usize,s:&mut MonitorSnapshot,hold:bool)->bool{
        self.read_from(count,s,hold,||table(nt))
    }
    fn read_from(&mut self,count:usize,s:&mut MonitorSnapshot,hold:bool,load:impl FnOnce()->Option<Vec<ProcessRow>>)->bool{
        let now=s.sampled_at;
        // The normal 1.5 s cadence must not swallow the 300 ms second reading.
        let minimum=if self.priming{0.2}else{1.5};
        if self.last.is_some_and(|t|now-t<minimum)&&self.at.is_some(){return false;}
        self.last=Some(now);
        let Some(rows)=load()else{s.process_state=ReadingState::Unavailable("Windows 进程列表暂不可读".into());return true;};
        let then=self.at.replace(now);let seconds=then.map(|t|now-t).filter(|t|*t>=0.2);
        self.priming=seconds.is_none();
        if seconds.is_some(){s.process_cpu_at=Some(now);}
        let mut grouped:HashMap<String,ProcEntry>=HashMap::new();let mut current=HashMap::new();
        for r in rows{
            current.insert(r.pid,(r.created,r.time));let key=r.image.to_lowercase();
            let percent=self.previous.get(&r.pid).filter(|(c,_)|*c==r.created).zip(seconds)
                .map(|((_,before),dt)|cpu_percent(*before,r.time,dt,count));
            let p=grouped.entry(key).or_insert_with(||ProcEntry{pid:r.pid,created_at:r.created,
                name:r.image.trim_end_matches(".exe").trim_end_matches(".EXE").into(),memory_available:true,..Default::default()});
            if r.pid<p.pid{p.pid=r.pid;p.created_at=r.created;}
            p.members.push((r.pid,r.created));p.mem_mb+=r.memory as f32/1_048_576.0;
            if let Some(percent)=percent{p.cpu_percent+=percent;p.cpu_available=true;}
        }
        self.previous=current;
        let live:HashSet<_>=grouped.values().map(|p|(p.pid,p.created_at)).collect();
        if self.paths.len()>256{self.paths.retain(|k,_|live.contains(k));}
        if self.icons.len()>256{let paths:HashSet<_>=self.paths.values().cloned().collect();self.icons.retain(|p,_|paths.contains(p));}
        let rows:Vec<_>=grouped.into_values().map(|mut p|{
            p.members.sort_unstable();p.cpu_percent=p.cpu_percent.clamp(0.0,100.0);
            // Reopening starts a fresh delta window, not a blank display. Only
            // the exact same live members may carry their last measured share.
            if seconds.is_none(){if let Some(before)=s.top_cpu_procs.iter().chain(&s.top_mem_procs)
                .find(|before|before.cpu_available&&before.pid==p.pid&&before.created_at==p.created_at&&before.members==p.members){
                    p.cpu_percent=before.cpu_percent;p.cpu_available=true;
                }}
            if let Some(path)=self.paths.get(&(p.pid,p.created_at)){
                p.exe_path=path.clone();p.icon_bgra=self.icons.get(path).cloned().flatten();
            }
            p
        }).collect();
        let mut cpu=rows;
        let mut mem=cpu.clone();
        cpu.sort_by(|a,b|b.cpu_percent.total_cmp(&a.cpu_percent).then(a.pid.cmp(&b.pid)));
        mem.sort_by(|a,b|b.mem_mb.total_cmp(&a.mem_mb).then(a.pid.cmp(&b.pid)));
        if hold{keep_ranking(&mut cpu,&s.top_cpu_procs);keep_ranking(&mut mem,&s.top_mem_procs);}
        cpu.truncate(42);mem.truncate(42);
        s.top_cpu_procs=cpu;s.top_mem_procs=mem;s.process_state=ReadingState::Ready;
        true
    }
    /// Enrich a list that has already been published; names/CPU need not wait
    /// for the shell's first executable icon extraction (hundreds of ms).
    pub fn resolve(&mut self,s:&mut MonitorSnapshot){
        let mut resolved:HashMap<(u32,u64),(String,Option<std::sync::Arc<Vec<u8>>>)>=HashMap::new();
        for p in s.top_cpu_procs.iter_mut().chain(&mut s.top_mem_procs){
            let identity=(p.pid,p.created_at);
            if let Some((path,icon))=resolved.get(&identity){p.exe_path=path.clone();p.icon_bgra=icon.clone();continue;}
            if p.exe_path.is_empty(){p.exe_path=image_path_with_identity(p.pid,Some(p.created_at)).unwrap_or_default();if !p.exe_path.is_empty(){self.paths.insert((p.pid,p.created_at),p.exe_path.clone());}}
            if !p.exe_path.is_empty()&&!p.exe_path.starts_with("\\\\"){
                p.icon_bgra=self.icons.entry(p.exe_path.clone()).or_insert_with(||super::icons::extract_exe_icon_16x16(&p.exe_path)).clone();
            }
            resolved.insert(identity,(p.exe_path.clone(),p.icon_bgra.clone()));
        }
    }
}
fn keep_ranking(rows:&mut [ProcEntry],before:&[ProcEntry]){
    let rank:HashMap<_,_>=before.iter().enumerate().map(|(i,p)|((p.pid,p.created_at),i)).collect();
    rows.sort_by_key(|p|rank.get(&(p.pid,p.created_at)).copied().unwrap_or(usize::MAX));
}
pub(super) fn image_path(pid:u32)->Option<String>{image_path_with_identity(pid,None)}
fn image_path_with_identity(pid:u32,created:Option<u64>)->Option<String>{unsafe{
    let h=OwnedHandle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid).ok()?);
    if let Some(selected)=created {
        let mut creation=FILETIME::default();let mut exit=FILETIME::default();let mut kernel=FILETIME::default();let mut user=FILETIME::default();
        GetProcessTimes(h.0,&mut creation,&mut exit,&mut kernel,&mut user).ok()?;
        if !identity_matches(selected,filetime(creation)){return None;}
    }
    let mut b=vec![0u16;32768];let mut count=b.len() as u32;
    QueryFullProcessImageNameW(h.0,PROCESS_NAME_FORMAT(0),PWSTR(b.as_mut_ptr()),&mut count).ok()?;
    Some(String::from_utf16_lossy(&b[..count as usize]))
}}
fn cpu_percent(before:u64,now:u64,seconds:f64,processors:usize)->f32{
    (now.saturating_sub(before) as f64 / (seconds*10_000_000.0*processors.max(1) as f64)*100.0).clamp(0.0,100.0) as f32
}
struct OwnedHandle(HANDLE);
impl Drop for OwnedHandle{fn drop(&mut self){unsafe{let _=CloseHandle(self.0);}}}
fn filetime(t:FILETIME)->u64{(t.dwHighDateTime as u64)<<32|t.dwLowDateTime as u64}
pub(super) fn identity_matches(selected:u64,current:u64)->bool{selected>0&&selected==current}
fn critical_image(image:&str)->bool{
    ["csrss","wininit","winlogon","services","lsass","smss","system","registry"]
        .contains(&image.to_ascii_lowercase().trim_end_matches(".exe"))
}
pub fn terminate_selected(entry:&ProcEntry)->Result<usize,String>{
    let image=std::path::Path::new(&entry.exe_path).file_name().and_then(|n|n.to_str()).unwrap_or(&entry.name).to_ascii_lowercase();
    if critical_image(&image){
        return Err("这是 Windows 的关键进程，不能在监控面板中结束".into());
    }
    let members=if entry.members.is_empty(){vec![(entry.pid,entry.created_at)]}else{entry.members.clone()};
    let mut handles=Vec::new();
    for (pid,created) in members{
        if pid<=4||pid==std::process::id(){return Err("不能结束系统进程或 Glint 自身".into());}
        unsafe{
            let raw=match OpenProcess(PROCESS_TERMINATE|PROCESS_QUERY_LIMITED_INFORMATION,false,pid){
                Ok(h)=>h,Err(e) if e.code()==windows::core::HRESULT::from_win32(ERROR_INVALID_PARAMETER.0)=>continue,
                Err(e)=>return Err(format!("无法访问进程 {pid}：{e}")),
            };
            let h=OwnedHandle(raw);let mut critical=windows::Win32::Foundation::BOOL::default();
            if IsProcessCritical(h.0,&mut critical).is_ok()&&critical.as_bool(){return Err("这是 Windows 的关键进程，不能在监控面板中结束".into());}
            let mut creation=FILETIME::default();let mut exit=FILETIME::default();let mut kernel=FILETIME::default();let mut user=FILETIME::default();
            GetProcessTimes(h.0,&mut creation,&mut exit,&mut kernel,&mut user).map_err(|e|format!("无法核对进程身份：{e}"))?;
            if !identity_matches(created,filetime(creation)){return Err("所选进程已变化，请重新选择后再确认".into());}
            handles.push(h);
        }
    }
    if handles.is_empty(){return Err("所选进程已经退出".into());}
    let mut ended=0;
    for h in handles{unsafe{TerminateProcess(h.0,1).map_err(|e|format!("已结束 {ended} 个进程，其余未结束：{e}"))?;}ended+=1;}
    Ok(ended)
}
#[cfg(test)]mod tests{
    use super::*;
    fn fixture(pid:u32,created:u64,time:u64)->ProcessRow{ProcessRow{pid,parent:0,created,time,memory:8*1024*1024,image:"Fixture.exe".into()}}
    #[test]fn process_cpu_second_sample_uses_the_short_priming_window_then_normal_cadence(){
        let mut reader=ProcessReader::default();let mut s=MonitorSnapshot{sampled_at:10.0,..Default::default()};
        assert!(reader.read_from(8,&mut s,false,||Some(vec![fixture(10,100,0)])));
        assert!(reader.needs_prime());assert!(!s.top_cpu_procs[0].cpu_available);
        s.sampled_at=10.1;
        assert!(!reader.read_from(8,&mut s,false,||panic!("Too-short rate read queried Windows")));
        s.sampled_at=10.3;
        assert!(reader.read_from(8,&mut s,false,||Some(vec![fixture(10,100,3_000_000)])));
        assert!(!reader.needs_prime());assert!(s.top_cpu_procs[0].cpu_available);
        assert!((s.top_cpu_procs[0].cpu_percent-12.5).abs()<0.001);
        s.sampled_at=11.0;
        assert!(!reader.read_from(8,&mut s,false,||panic!("Priming permanently raised the process cadence")));
        s.sampled_at=11.9;
        assert!(reader.read_from(8,&mut s,false,||Some(vec![fixture(10,100,19_000_000)])));
        assert!((s.top_cpu_procs[0].cpu_percent-12.5).abs()<0.001);
    }
    #[test]fn resumed_process_cpu_keeps_only_the_exact_live_identity_until_a_fresh_delta(){
        let mut reader=ProcessReader::default();let mut s=MonitorSnapshot{sampled_at:10.0,..Default::default()};
        reader.read_from(8,&mut s,false,||Some(vec![fixture(10,100,0)]));s.sampled_at=10.3;
        reader.read_from(8,&mut s,false,||Some(vec![fixture(10,100,3_000_000)]));
        reader.rest();s.sampled_at=80.0;
        reader.read_from(8,&mut s,false,||Some(vec![fixture(10,100,400_000_000)]));
        assert!(s.top_cpu_procs[0].cpu_available);assert!((s.top_cpu_procs[0].cpu_percent-12.5).abs()<0.001);
        s.sampled_at=80.3;reader.read_from(8,&mut s,false,||Some(vec![fixture(10,100,406_000_000)]));
        assert!((s.top_cpu_procs[0].cpu_percent-25.0).abs()<0.001,"CPU share averaged over the collapsed pause");
        reader.rest();s.sampled_at=150.0;
        reader.read_from(8,&mut s,false,||Some(vec![fixture(10,200,0)]));
        assert!(!s.top_cpu_procs[0].cpu_available,"Reused PID inherited another process's CPU");
        reader.rest();s.sampled_at=160.0;
        reader.read_from(8,&mut s,false,||Some(vec![fixture(10,100,500_000_000),fixture(11,110,0)]));
        assert!(!s.top_cpu_procs[0].cpu_available,"Changed group membership inherited an old group's CPU");
    }
    #[test]fn critical_names_and_glint_itself_are_rejected_without_termination(){
        assert!(critical_image("LSASS.EXE"));assert!(critical_image("lsass"));assert!(!critical_image("Editor.exe"));
        let p=ProcEntry{pid:std::process::id(),created_at:1,name:"fixture".into(),..Default::default()};
        assert!(terminate_selected(&p).unwrap_err().contains("Glint"));
    }
    #[test]fn process_cpu_uses_elapsed_time_and_all_logical_processors(){assert_eq!(cpu_percent(0,10_000_000,1.0,8),12.5);assert_eq!(cpu_percent(20,10,1.0,8),0.0);}
    #[test]fn reused_or_unknown_pid_identity_never_matches(){assert!(!identity_matches(0,0));assert!(!identity_matches(12,13));assert!(identity_matches(12,12));}
    #[test]fn executable_paths_are_not_cached_under_another_same_named_or_reused_process(){
        let mut reader=ProcessReader::default();reader.paths.insert((100,10),"D:\\First\\Editor.exe".into());
        reader.paths.insert((200,20),"D:\\Second\\Editor.exe".into());
        assert_eq!(reader.paths.get(&(100,10)).unwrap(),"D:\\First\\Editor.exe");
        assert_eq!(reader.paths.get(&(200,20)).unwrap(),"D:\\Second\\Editor.exe");
        assert!(reader.paths.get(&(100,11)).is_none());
        assert!(image_path(std::process::id()).is_some());
        assert!(image_path_with_identity(std::process::id(),Some(u64::MAX)).is_none());
    }
    #[test]fn hover_ranking_retains_identity_not_reused_pid(){let p=|pid,created_at|ProcEntry{pid,created_at,..Default::default()};
        let before=vec![p(1,10),p(2,20)];let mut after=vec![p(3,30),p(2,20),p(1,11)];keep_ranking(&mut after,&before);assert_eq!(after[0].pid,2);}
}
