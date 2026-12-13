//! Synthetic CPU/allocation comparison; does not read or change the user's session.
use std::{alloc::{GlobalAlloc,Layout,System},sync::atomic::{AtomicUsize,Ordering::Relaxed},time::Instant,hint::black_box};
use glint_core::{AgentSession,AgentSnapshot,AgentPhase,PanelThemeDocument,ThemeKind,agent_tasks::{AgentDockLedger,AgentStep}};
struct Counting;
static CALLS:AtomicUsize=AtomicUsize::new(0);
static BYTES:AtomicUsize=AtomicUsize::new(0);
static LIVE:AtomicUsize=AtomicUsize::new(0);
static PEAK:AtomicUsize=AtomicUsize::new(0);
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self,l:Layout)->*mut u8 {let p=unsafe{System.alloc(l)};if !p.is_null(){CALLS.fetch_add(1,Relaxed);BYTES.fetch_add(l.size(),Relaxed);let live=LIVE.fetch_add(l.size(),Relaxed)+l.size();PEAK.fetch_max(live,Relaxed);}p}
    unsafe fn dealloc(&self,p:*mut u8,l:Layout){LIVE.fetch_sub(l.size(),Relaxed);unsafe{System.dealloc(p,l)}}
    unsafe fn realloc(&self,p:*mut u8,l:Layout,n:usize)->*mut u8 {let q=unsafe{System.realloc(p,l,n)};if !q.is_null(){CALLS.fetch_add(1,Relaxed);BYTES.fetch_add(n,Relaxed);LIVE.fetch_sub(l.size(),Relaxed);let live=LIVE.fetch_add(n,Relaxed)+n;PEAK.fetch_max(live,Relaxed);}q}
}
#[global_allocator]static ALLOC:Counting=Counting;
fn measure(label:&str,f:impl FnOnce()) {
    let base=LIVE.load(Relaxed);CALLS.store(0,Relaxed);BYTES.store(0,Relaxed);PEAK.store(base,Relaxed);
    let t=Instant::now();f();let ms=t.elapsed().as_secs_f64()*1000.0;
    let calls=CALLS.load(Relaxed);let bytes=BYTES.load(Relaxed);let peak=PEAK.load(Relaxed).saturating_sub(base);
    println!("{label}: {ms:.3} ms, {calls} allocations, {bytes} allocated bytes, {peak} peak additional Rust-heap bytes");
}
fn main(){
    let doc=PanelThemeDocument::builtin(ThemeKind::Dark).resolved();
    measure("theme effects / prior cloning",||{for _ in 0..10000 {for key in ["rimWidth","shadowOpacity","shadowBlur","shadowDepth","scanlines","pixel"] {black_box(doc.resolved().effect(key));}}});
    measure("theme effects / borrowed",||{for _ in 0..10000 {for key in ["rimWidth","shadowOpacity","shadowBlur","shadowDepth","scanlines","pixel"] {black_box(doc.effect(key));}}});
    let snap=AgentSnapshot{sessions:(0..32).map(|i|AgentSession{key:format!("task-{i}"),id:format!("task-{i}"),phase:AgentPhase::Tool,title:"Synthetic task with a long title".into(),directory:"D:/synthetic/project".into(),steps:(0..16).map(|i|AgentStep{at:i,label:"Synthetic tool record".into()}).collect(),..Default::default()}).collect(),..Default::default()};
    measure("dock 1000 ticks / prior snapshot + projection",||{let mut d=AgentDockLedger::default();for i in 0..1000{let mut s=snap.clone();s.observed_epoch_sec=i/10;black_box(d.observe(&s,i*100,true));}});
    let mut cached=snap.clone();
    measure("dock 1000 ticks / cached projection",||{let mut d=AgentDockLedger::default();for i in 0..1000{if i%10==0{cached.observed_epoch_sec=i/10;d.refresh(&cached,i*100,&Default::default());}black_box(d.tick(i*100,true));}});
}
