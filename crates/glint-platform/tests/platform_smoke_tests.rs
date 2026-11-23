use glint_platform::{HardwareMonitor, LocalSendDiscovery, SystemControls, local_clock_hhmm};

#[test]
fn hardware_monitor_collects_real_memory_disks_and_processes() {
    let mut mon = HardwareMonitor::new();
    let snap = mon.sample(true);
    assert!(snap.mem_total_gb > 1.0, "expected real system RAM > 1 GB");
    assert!(snap.mem_used_gb > 0.1 && snap.mem_used_gb <= snap.mem_total_gb + 0.5);
    assert!(!snap.disks.is_empty(), "expected at least one fixed disk volume");
    assert!(!snap.cpu_cores.is_empty(), "expected logical CPU cores");
    assert!(
        !snap.top_mem_procs.is_empty(),
        "expected live Windows processes in dual-column list"
    );
}

#[test]
fn clock_and_controls_snapshot_are_valid() {
    let clock = local_clock_hhmm();
    assert_eq!(clock.len(), 5);
    assert_eq!(clock.as_bytes()[2], b':');

    let mut ctrl = SystemControls::default();
    let snap = ctrl.snapshot(64, false, false, true, "Speakers");
    assert_eq!(snap.volume_percent, 64);
    assert!(!snap.volume_muted);
    assert_eq!(snap.audio_output, "Speakers");
}

#[test]
fn localsend_discovery_toggles_cleanly_with_zero_idle_sockets() {
    let mut ls = LocalSendDiscovery::default();
    assert!(!ls.is_active());
    ls.set_active(true);
    assert!(ls.is_active());
    ls.poll();
    ls.set_active(false);
    assert!(!ls.is_active());
    assert!(ls.peers().is_empty());
}
