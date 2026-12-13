//! Present-event counting, not screen capture or refresh-rate substitution.
//! ETW selection/timing follows BrimDeck's PresentMon-derived frame reader.
use std::collections::HashMap;
use std::sync::{Arc,Mutex};
use std::sync::atomic::{AtomicBool,Ordering};
use std::time::Duration;
use glint_core::{MonitorSnapshot,ReadingState};
use windows::core::{GUID,PCWSTR,PWSTR,HRESULT,w};
use windows::Win32::Foundation::{CloseHandle,HANDLE,HLOCAL,LocalFree,BOOL,ERROR_ACCESS_DENIED};
use windows::Win32::Security::{CheckTokenMembership,PSID,GetTokenInformation,TOKEN_USER,TokenUser,TOKEN_QUERY,
    LookupAccountSidW,SID_NAME_USE,IsValidSid,EqualSid};
use windows::Win32::Security::Authorization::{ConvertStringSidToSidW,ConvertSidToStringSidW};
use windows::Win32::System::Threading::{OpenProcessToken,GetCurrentProcess,OpenProcess,PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::System::Diagnostics::Etw::*;
use windows::Win32::System::Performance::{QueryPerformanceCounter,QueryPerformanceFrequency};
use windows::Win32::NetworkManagement::NetManagement::{NetLocalGroupAddMembers,NetLocalGroupGetMembers,NetApiBufferFree,LOCALGROUP_MEMBERS_INFO_0};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow,GetWindowThreadProcessId,SW_HIDE};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow,GetMonitorInfoW,MONITORINFOEXW,MONITOR_DEFAULTTONEAREST,
    EnumDisplaySettingsW,ENUM_CURRENT_SETTINGS,DEVMODEW};

const DXGI:GUID=GUID::from_u128(0xca11c036_0102_4a2d_a6ad_f03cfed5d3c9);
const D3D9:GUID=GUID::from_u128(0x783aca0a_790e_4d7f_8451_aa850511c6b9);
const KERNEL:GUID=GUID::from_u128(0x802ec45a_1e99_4b83_9920_87c98277ba9d);
#[derive(Clone,Copy,Debug)]struct Event{time:i64,pid:u32,chain:u64}
const KERNEL_CHAIN:u64=u64::MAX;
const MAX_EVENTS:usize=200_000;
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
fn qpc()->(i64,i64){unsafe{let mut t=0;let mut f=0;let _=QueryPerformanceCounter(&mut t);let _=QueryPerformanceFrequency(&mut f);(t,f)}}
struct Properties(Vec<u64>);
impl Properties{
    fn new()->Self{
        let header=std::mem::size_of::<EVENT_TRACE_PROPERTIES>();let size=header+2048;
        let mut v=vec![0u64;size.div_ceil(8)];let p=unsafe{&mut*(v.as_mut_ptr() as *mut EVENT_TRACE_PROPERTIES)};
        p.Wnode.BufferSize=size as u32;p.Wnode.ClientContext=1;p.Wnode.Flags=WNODE_FLAG_TRACED_GUID;
        p.BufferSize=16;p.MinimumBuffers=2;p.MaximumBuffers=8;p.LogFileMode=EVENT_TRACE_REAL_TIME_MODE;p.FlushTimer=1;
        p.LoggerNameOffset=header as u32;p.LogFileNameOffset=(header+1024) as u32;Self(v)
    }
    fn ptr(&mut self)->*mut EVENT_TRACE_PROPERTIES{self.0.as_mut_ptr().cast()}
}
fn control(name:&[u16],code:EVENT_TRACE_CONTROL)->u32{
    let mut p=Properties::new();unsafe{ControlTraceW(CONTROLTRACE_HANDLE{Value:0},PCWSTR(name.as_ptr()),p.ptr(),code).0}
}
unsafe extern "system" fn on_event(record:*mut EVENT_RECORD){
    // The context owns a reference until ProcessTrace has finished, including
    // callbacks already queued when CloseTrace is called.
    if record.is_null(){return;}unsafe{
        let r=&*record;if r.UserContext.is_null(){return;}
        let provider=r.EventHeader.ProviderId;let id=r.EventHeader.EventDescriptor.Id;
        let kernel=provider==KERNEL&&id==171;
        if !kernel&&!(provider==DXGI&&id==42||provider==D3D9&&id==1){return;}
        let pid=r.EventHeader.ProcessId;if pid==0||pid==std::process::id(){return;}
        let chain=if kernel{KERNEL_CHAIN}else{
            let pointer=if r.EventHeader.Flags as u32&EVENT_HEADER_FLAG_64_BIT_HEADER!=0{8}else{4};
            if r.UserData.is_null()||(r.UserDataLength as usize)<pointer+4{return;}
            let data=std::slice::from_raw_parts(r.UserData as *const u8,r.UserDataLength as usize);
            let flags=u32::from_le_bytes(data[pointer..pointer+4].try_into().unwrap());
            if provider==DXGI&&flags&1!=0{return;}
            if pointer==8{u64::from_le_bytes(data[..8].try_into().unwrap())}else{u32::from_le_bytes(data[..4].try_into().unwrap()) as u64}
        };
        let lock=&*(r.UserContext as *const Mutex<Vec<Event>>);
        if let Ok(mut events)=lock.lock(){if events.len()<MAX_EVENTS{events.push(Event{time:r.EventHeader.TimeStamp,pid,chain});}}
    }
}
fn enable(handle:CONTROLTRACE_HANDLE,provider:GUID,keywords:u64,id:u16)->Result<(),u32>{
    let filter=[1u16,1u16,id]; // FilterIn + Reserved, Count, EventId.
    let mut descriptor=EVENT_FILTER_DESCRIPTOR{Ptr:filter.as_ptr() as u64,Size:6,Type:EVENT_FILTER_TYPE_EVENT_ID};
    let parameters=ENABLE_TRACE_PARAMETERS{Version:2,EnableFilterDesc:&mut descriptor,FilterDescCount:1,..Default::default()};
    let result=unsafe{EnableTraceEx2(handle,&provider,EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,4,keywords,keywords,0,Some(&parameters))}.0;
    if result==0{Ok(())}else{Err(result)}
}
struct Session{name:Vec<u16>,trace:PROCESSTRACE_HANDLE,stop:Arc<AtomicBool>,reader:Option<std::thread::JoinHandle<()>>,flusher:Option<std::thread::JoinHandle<()>>}
impl Session{
    fn start(events:Arc<Mutex<Vec<Event>>>)->Result<Self,u32>{
        let name=wide(&format!("Glint Frames {}",std::process::id()));
        stop_left_sessions();let mut p=Properties::new();let mut session=CONTROLTRACE_HANDLE::default();
        let error=unsafe{StartTraceW(&mut session,PCWSTR(name.as_ptr()),p.ptr())}.0;if error!=0{return Err(error);}
        let prepared=(||{
            enable(session,KERNEL,0x8000001,171)?;enable(session,DXGI,0x8000000000000002,42)?;enable(session,D3D9,0x8000000000000002,1)?;
            let context=Arc::into_raw(events) as usize;
            let mut logger=name.clone();let mut log=EVENT_TRACE_LOGFILEW{LoggerName:PWSTR(logger.as_mut_ptr()),Context:context as *mut _,..Default::default()};
            log.Anonymous1.ProcessTraceMode=PROCESS_TRACE_MODE_REAL_TIME|PROCESS_TRACE_MODE_EVENT_RECORD|PROCESS_TRACE_MODE_RAW_TIMESTAMP;
            log.Anonymous2.EventRecordCallback=Some(on_event);
            let trace=unsafe{OpenTraceW(&mut log)};
            if trace.Value==u64::MAX{let error=unsafe{windows::Win32::Foundation::GetLastError().0};unsafe{drop(Arc::from_raw(context as *const Mutex<Vec<Event>>));}return Err(error);}
            let reader=std::thread::Builder::new().name("Glint frame events".into()).spawn(move||{
                let _logger_guard=logger;unsafe{let _=ProcessTrace(&[trace],None,None);drop(Arc::from_raw(context as *const Mutex<Vec<Event>>));}
            });
            let reader=match reader{Ok(t)=>t,Err(_)=>{unsafe{let _=CloseTrace(trace);drop(Arc::from_raw(context as *const Mutex<Vec<Event>>));}return Err(8);}};
            let stop=Arc::new(AtomicBool::new(false));let stopped=stop.clone();let flushname=name.clone();
            let flusher=std::thread::Builder::new().name("Glint frame buffer flush".into()).spawn(move||{
                while !stopped.load(Ordering::Relaxed){std::thread::sleep(Duration::from_millis(100));if !stopped.load(Ordering::Relaxed){control(&flushname,EVENT_TRACE_CONTROL_FLUSH);}}
            }).ok();
            Ok(Self{name:name.clone(),trace,stop,reader:Some(reader),flusher})
        })();
        if prepared.is_err(){control(&name,EVENT_TRACE_CONTROL_STOP);}prepared
    }
}
impl Drop for Session{fn drop(&mut self){
    self.stop.store(true,Ordering::Relaxed);control(&self.name,EVENT_TRACE_CONTROL_STOP);unsafe{let _=CloseTrace(self.trace);}
    if let Some(t)=self.flusher.take(){let _=t.join();}
    if self.reader.as_ref().is_some_and(|t|t.is_finished()){if let Some(t)=self.reader.take(){let _=t.join();}}
}}
fn stop_left_sessions(){unsafe{
    let mut buffers:Vec<_>=(0..64).map(|_|Properties::new()).collect();let mut pointers:Vec<_>=buffers.iter_mut().map(|p|p.ptr()).collect();let mut count=0;
    if QueryAllTracesW(&mut pointers,&mut count).0!=0{return;}
    for buffer in buffers.iter_mut().take((count as usize).min(64)){
        let offset=(*buffer.ptr()).LoggerNameOffset as usize;let b=std::slice::from_raw_parts(buffer.0.as_ptr().cast::<u8>(),buffer.0.len()*8);
        if offset>=b.len()||offset%2!=0{continue;}
        let s=std::slice::from_raw_parts(b.as_ptr().add(offset).cast::<u16>(),(b.len()-offset)/2);let n=s.iter().position(|c|*c==0).unwrap_or(s.len());let name=String::from_utf16_lossy(&s[..n]);
        let Some(pid)=name.strip_prefix("Glint Frames ").and_then(|s|s.parse::<u32>().ok())else{continue;};
        if pid!=std::process::id(){match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,false,pid){Ok(h)=>{let _=CloseHandle(h);continue;},Err(e) if e.code()!=HRESULT::from_win32(87)=>continue,Err(_)=>{}}}
        control(&wide(&name),EVENT_TRACE_CONTROL_STOP);
    }
}}
#[derive(Default)]pub struct FrameReader{
    session:Option<Session>,events:Arc<Mutex<Vec<Event>>>,last_cutoff:Option<i64>,last_try:Option<f64>,refused:bool,
    shown:u32,last_drawing:u32,processes:HashMap<u32,(u32,String)>,processes_at:f64,front:u32,
}
impl FrameReader{
    pub fn stop(&mut self){self.session=None;self.last_cutoff=None;self.shown=0;self.last_drawing=0;
        if let Ok(mut e)=self.events.lock(){e.clear();}}
    pub fn sample(&mut self,s:&mut MonitorSnapshot){
        let now=s.sampled_at;
        if self.session.as_ref().is_some_and(|t|t.reader.as_ref().is_some_and(|t|t.is_finished())){self.stop();}
        if self.session.is_none(){
            if self.refused{s.frames.state=ReadingState::Unavailable("需要授权读取帧率，在设置中授权后重新登录 Windows".into());return;}
            if self.last_try.is_some_and(|t|now-t<5.0){s.frames.state=ReadingState::Unavailable("帧事件暂不可读，稍后重试".into());return;}
            self.last_try=Some(now);
            match Session::start(self.events.clone()){Ok(session)=>{self.session=Some(session);self.last_cutoff=None;s.frames.history.clear();},
                Err(e)=>{self.refused=e==ERROR_ACCESS_DENIED.0;s.frames.state=ReadingState::Unavailable(if self.refused{"需要授权读取帧率，在设置中授权后重新登录 Windows".into()}else{format!("Windows 帧事件不可读（{e}）")});return;}}
        }
        let (time,frequency)=qpc();if frequency<=0{s.frames.state=ReadingState::Unavailable("Windows 计时器不可用".into());return;}
        let cutoff=time-(frequency as f64*0.4) as i64;let before=self.last_cutoff.replace(cutoff);
        let mut counts=HashMap::new();
        if let Ok(mut e)=self.events.lock(){e.retain(|event|{if event.time>cutoff{return true;}if before.is_some_and(|t|event.time>t){*counts.entry((event.pid,event.chain)).or_insert(0u64)+=1;}false});}
        let Some(before)=before else{s.frames.state=ReadingState::Waiting;return;};
        let seconds=(cutoff-before) as f64/frequency as f64;if seconds<=0.0{s.frames.state=ReadingState::Waiting;return;}
        let busiest=busiest(&counts);
        let hwnd=unsafe{GetForegroundWindow()};let mut front=0;unsafe{GetWindowThreadProcessId(hwnd,Some(&mut front));}
        if self.processes.is_empty()||self.front!=front||now-self.processes_at>=10.0||busiest.keys().any(|p|!self.processes.contains_key(p)){
            if let Some(table)=super::processes::table(super::nt_query()){self.processes=table.into_iter().map(|r|(r.pid,(r.parent,r.image.to_lowercase()))).collect();}
            self.processes_at=now;self.front=front;
        }
        let front_count=family(front,&busiest,&self.processes);let (shown,count)=if front_count>0||self.last_drawing==0||self.last_drawing==front{(front,front_count)}
            else{let last=family(self.last_drawing,&busiest,&self.processes);if last>0{(self.last_drawing,last)}else{(front,front_count)}};
        if count>0{self.last_drawing=shown;}if shown!=self.shown{self.shown=shown;s.frames.history.clear();
            s.frames.icon_bgra=super::processes::image_path(shown).filter(|path|!path.starts_with("\\\\"))
                .and_then(|path|super::icons::extract_exe_icon_16x16(&path));}
        s.frames.pid=shown;s.frames.app=self.processes.get(&shown).map(|(_,n)|n.trim_end_matches(".exe").into()).unwrap_or_else(||"前台程序".into());
        s.frames.refresh_hz=refresh_rate(hwnd);s.frames.fps=(count as f64/seconds) as f32;s.frames.state=ReadingState::Ready;
        s.frames.history.push(now,Some(s.frames.fps));
    }
}
fn busiest(counts:&HashMap<(u32,u64),u64>)->HashMap<u32,u64>{let mut result=HashMap::new();for ((pid,_),count) in counts{let v=result.entry(*pid).or_insert(0);*v=(*v).max(*count);}result}
fn family(pid:u32,counts:&HashMap<u32,u64>,processes:&HashMap<u32,(u32,String)>)->u64{
    let own=counts.get(&pid).copied().unwrap_or(0);if own>0{return own;}let Some((_,name))=processes.get(&pid)else{return 0;};
    counts.iter().filter(|(p,_)|processes.get(p).is_some_and(|(_,n)|n==name||n=="msedgewebview2.exe"))
        .filter(|(p,_)|descends(**p,pid,processes)).map(|(_,n)|*n).max().unwrap_or(0)
}
fn descends(mut pid:u32,parent:u32,processes:&HashMap<u32,(u32,String)>)->bool{
    for _ in 0..64{let Some((next,_))=processes.get(&pid)else{return false;};if *next==parent{return true;}if *next==0||*next==pid{return false;}pid=*next;}false
}
fn refresh_rate(hwnd:windows::Win32::Foundation::HWND)->Option<f32>{unsafe{
    let monitor=MonitorFromWindow(hwnd,MONITOR_DEFAULTTONEAREST);let mut info=MONITORINFOEXW::default();info.monitorInfo.cbSize=std::mem::size_of_val(&info) as u32;
    if !GetMonitorInfoW(monitor,&mut info.monitorInfo).as_bool(){return None;}
    let mut mode=DEVMODEW{dmSize:std::mem::size_of::<DEVMODEW>() as u16,..Default::default()};
    if !EnumDisplaySettingsW(PCWSTR(info.szDevice.as_ptr()),ENUM_CURRENT_SETTINGS,&mut mode).as_bool(){return None;}
    (mode.dmDisplayFrequency>1).then_some(mode.dmDisplayFrequency as f32)
}}

struct Sid(PSID);
impl Sid{fn parse(s:&str)->Option<Self>{let wide=wide(s);unsafe{let mut sid=PSID::default();ConvertStringSidToSidW(PCWSTR(wide.as_ptr()),&mut sid).ok()?;Some(Self(sid))}}}
impl Drop for Sid{fn drop(&mut self){unsafe{let _=LocalFree(HLOCAL(self.0.0));}}}
fn user_sid()->Result<String,String>{unsafe{
    let mut token=HANDLE::default();OpenProcessToken(GetCurrentProcess(),TOKEN_QUERY,&mut token).map_err(|e|e.to_string())?;
    let result=(||{let mut size=0;let _=GetTokenInformation(token,TokenUser,None,0,&mut size);if size==0{return Err("无法读取当前用户".into());}
        let mut data=vec![0u64;(size as usize).div_ceil(8)];GetTokenInformation(token,TokenUser,Some(data.as_mut_ptr().cast()),size,&mut size).map_err(|e|e.to_string())?;
        let user=&*(data.as_ptr() as *const TOKEN_USER);let mut text=PWSTR::null();ConvertSidToStringSidW(user.User.Sid,&mut text).map_err(|e|e.to_string())?;
        let s=text.to_string().map_err(|e|e.to_string());let _=LocalFree(HLOCAL(text.0.cast()));s})();let _=CloseHandle(token);result
}}
fn group_name(group:PSID)->Option<Vec<u16>>{unsafe{
    let mut name=[0u16;256];let mut domain=[0u16;256];let mut nl=name.len() as u32;let mut dl=domain.len() as u32;let mut kind=SID_NAME_USE::default();
    LookupAccountSidW(PCWSTR::null(),group,PWSTR(name.as_mut_ptr()),&mut nl,PWSTR(domain.as_mut_ptr()),&mut dl,&mut kind).ok()?;
    Some(name[..nl as usize].iter().copied().chain(Some(0)).collect())
}}
pub fn access_label()->&'static str{
    let Some(group)=Sid::parse("S-1-5-32-559")else{return "未授权";};let Some(admin)=Sid::parse("S-1-5-32-544")else{return "未授权";};
    unsafe{let mut member=BOOL::default();let _=CheckTokenMembership(None,group.0,&mut member);if member.as_bool(){return "已授权";}
        let _=CheckTokenMembership(None,admin.0,&mut member);if member.as_bool(){return "已授权";}}
    let Some(user)=user_sid().ok().and_then(|s|Sid::parse(&s))else{return "未授权";};let Some(name)=group_name(group.0)else{return "未授权";};
    unsafe{let mut b=std::ptr::null_mut();let mut read=0;let mut total=0;
        if NetLocalGroupGetMembers(PCWSTR::null(),PCWSTR(name.as_ptr()),0,&mut b,u32::MAX,&mut read,&mut total,None)==0&&!b.is_null(){
            let found=(read<=65536)&&std::slice::from_raw_parts(b as *const LOCALGROUP_MEMBERS_INFO_0,read as usize).iter().any(|m|EqualSid(m.lgrmi0_sid,user.0).is_ok());
            let _=NetApiBufferFree(Some(b.cast()));if found{return "已授权，需重新登录";}
        }}
    "未授权"
}
pub fn request_access()->Result<(),String>{
    let sid=user_sid()?;let exe=std::env::current_exe().map_err(|e|e.to_string())?;let path=wide(&exe.to_string_lossy());let args=wide(&format!("--frame-access {sid}"));
    let code=unsafe{ShellExecuteW(None,w!("runas"),PCWSTR(path.as_ptr()),PCWSTR(args.as_ptr()),PCWSTR::null(),SW_HIDE)}.0 as isize;
    if code<=32{Err("未取得管理员确认".into())}else{Ok(())}
}
/// Only the explicitly invoked elevated helper changes group membership.
/// Development/tests never call this with a real user.
pub fn run_access_helper(text:&str)->i32{
    if !text.starts_with("S-1-5-21-")||text.split('-').count()!=8{return 2;}
    let Some(user)=Sid::parse(text)else{return 2;};if !unsafe{IsValidSid(user.0)}.as_bool(){return 2;}
    let Some(group)=Sid::parse("S-1-5-32-559")else{return 2;};let Some(name)=group_name(group.0)else{return 2;};
    let member=LOCALGROUP_MEMBERS_INFO_0{lgrmi0_sid:user.0};
    let error=unsafe{NetLocalGroupAddMembers(PCWSTR::null(),PCWSTR(name.as_ptr()),0,&member as *const _ as *const u8,1)};
    if matches!(error,0|1378){0}else{1}
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn runtime_and_kernel_are_maximum_never_summed(){let counts=HashMap::from([((3,1),60),((3,2),30),((3,KERNEL_CHAIN),65)]);assert_eq!(busiest(&counts)[&3],65);}
    #[test]fn browser_family_uses_only_same_executable_or_webview_descendants(){let p=HashMap::from([(1,(0,"chrome.exe".into())),(2,(1,"chrome.exe".into())),(3,(1,"game.exe".into())),(4,(99,"chrome.exe".into()))]);
        assert_eq!(family(1,&HashMap::from([(2,60),(3,500),(4,300)]),&p),60);}
    #[test]fn unrelated_or_invalid_sid_is_not_a_grant_request(){assert_eq!(run_access_helper("S-1-5-32-544"),2);assert_eq!(run_access_helper("bad"),2);}
}
