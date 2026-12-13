//! Exercise the same destination-page demand used by the native host, with
//! real process deltas and animated open/close rather than just total CPU.
use std::time::{Duration,Instant};
use glint_core::{GlintConfig,IslandState,MonitorDemand as D,MonitorRequest,MonitorSnapshot,PageKind,ThemeKind};
use glint_core::monitor_linger::MonitorLinger;
use glint_platform::HardwareMonitor;
use glint_ui::{UiViewState,compute_layout};
use glint_ui::views::monitor::{page_layout,page_request,warm_request};

fn await_cpu(m:&mut HardwareMonitor,after:Option<f64>)->MonitorSnapshot{
    let deadline=Instant::now()+Duration::from_secs(3);
    while Instant::now()<deadline{
        m.poll();let s=m.snapshot();
        if s.process_cpu_at.is_some_and(|at|after.is_none_or(|old|at>old))&&s.top_cpu_procs.iter().any(|p|p.cpu_available){return s.clone();}
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("Right-hand process CPU did not arrive: state={:?}, measured_at={:?}, row_count={}",m.snapshot().process_state,m.snapshot().process_cpu_at,m.snapshot().top_cpu_procs.len());
}
fn assert_known_rows_kept(before:&MonitorSnapshot,after:&MonitorSnapshot){
    assert!(!after.top_cpu_procs.is_empty(),"Closing/reopening cleared the right-hand list");
    assert!(after.top_cpu_procs.iter().any(|p|p.cpu_available),"All measured CPU shares returned to dashes");
    for p in &after.top_cpu_procs{
        if before.top_cpu_procs.iter().any(|old|old.cpu_available&&old.pid==p.pid&&old.created_at==p.created_at&&old.members==p.members){
            assert!(p.cpu_available,"An unchanged, measured process returned to a dash");
        }
    }
}

#[test]
fn actual_process_cpu_survives_every_animation_frame_and_an_expired_linger(){
    for mode in 0..=2{
        let mut cfg=GlintConfig::default();cfg.resource_mode=mode;cfg.monitor_show_processes=true;
        // No permissions or FPS tracing. The first page has the same 780x310
        // right-hand list as the user's configuration, with cheap base sources.
        cfg.monitor_options.gpu=false;cfg.monitor_options.power=false;cfg.monitor_options.storage=false;
        cfg.monitor_options.temperatures=false;cfg.monitor_options.frames=false;
        cfg.monitor_options.interval_seconds=if mode==0{2}else{1};
        cfg.set_page_size(PageKind::Monitor,780.0,310.0);
        let mut state=IslandState::new(ThemeKind::Dark,false,false);
        state.set_page_sizes(&[(PageKind::Monitor,780.0,310.0)]);
        state.switch_page(PageKind::Monitor,false);
        let ui=UiViewState::default();let mut linger=MonitorLinger::default();let mut m=HardwareMonitor::new();
        let started=Instant::now();m.request(warm_request(&cfg));let initial=await_cpu(&mut m,None);
        assert!(initial.cpu_state.ready(),"Fast right-hand CPU publication regressed the total CPU reading");
        println!("mode={mode} startup right-hand CPU measured={} ms rows={}",started.elapsed().as_millis(),initial.top_cpu_procs.len());
        state.set_expanded(true);
        assert!(page_layout(compute_layout(&state,0).body,&cfg,&ui).processes.is_none());
        for frame in 0..100{
            let page=page_request(&state,&cfg,&ui);
            let request=linger.request(frame*16,Some(page),page,mode);
            assert!(request.demand.has(D::PROCESSES));
            m.request(request);m.poll();assert_known_rows_kept(&initial,m.snapshot());state.tick_panel(0.016);
        }
        let before=await_cpu(&mut m,initial.process_cpu_at);
        state.set_expanded(false);
        let page=page_request(&state,&cfg,&ui);m.request(linger.request(2_000,None,page,mode));
        for _ in 0..100{state.tick_panel(0.016);}
        state.set_expanded(true);
        // The first narrow frame used to remove PROCESSES, clear rows and reset
        // its baseline, even while the previous page was still lingering.
        m.request(linger.request(2_100,Some(page_request(&state,&cfg,&ui)),page,mode));
        m.poll();assert_known_rows_kept(&before,m.snapshot());
        let quick=await_cpu(&mut m,before.process_cpu_at);
        state.set_expanded(false);m.request(linger.request(3_000,None,page,mode));
        let expires=3_000+match mode{0=>3_000,1=>10_000,_=>60_000};
        let paused=linger.request(expires,None,page,mode);assert!(paused.demand.empty());m.request(paused);
        std::thread::sleep(Duration::from_millis(400));m.poll();let cached=m.snapshot().clone();
        assert_known_rows_kept(&quick,&cached);
        state.set_expanded(true);let started=Instant::now();
        m.request(linger.request(expires+1,Some(page_request(&state,&cfg,&ui)),page,mode));
        // No wait for the returning page's first paint: real cached CPU stays.
        m.poll();assert!(m.snapshot().process_cpu_at.is_some());assert_known_rows_kept(&cached,m.snapshot());
        let fresh=await_cpu(&mut m,cached.process_cpu_at);assert_known_rows_kept(&cached,&fresh);
        println!("mode={mode} reopened cached CPU immediate; fresh delta={} ms",started.elapsed().as_millis());
        m.request(MonitorRequest::default());
    }
}
