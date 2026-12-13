//! BrimDeck's reading linger, with an injected millisecond clock for regression tests.
//! A brief page switch keeps the requested history warm; it never enables new readings.
use crate::{MonitorDemand as D, MonitorRequest};

#[derive(Debug, Default)]
pub struct MonitorLinger {
    retained: Option<MonitorRequest>,
    left_at: Option<u64>,
}

impl MonitorLinger {
    pub fn clear(&mut self) {
        self.retained = None;
        self.left_at = None;
    }

    /// `active` is Some only for a visible, expanded monitor page. `allowed` follows
    /// the current settings, so switching a reading off cannot keep its worker alive.
    /// Hidden/disabled panels call clear rather than starting an idle linger.
    pub fn request(
        &mut self,
        now: u64,
        active: Option<MonitorRequest>,
        allowed: MonitorRequest,
        mode: u8,
    ) -> MonitorRequest {
        if let Some(request) = active {
            self.left_at = None;
            self.retained = (!request.demand.empty()).then_some(request);
            return request;
        }
        let Some(mut request) = self.retained else {
            return MonitorRequest::default();
        };
        let left = *self.left_at.get_or_insert(now);
        let duration = match mode {
            0 => 3_000,
            1 => 10_000,
            _ => 60_000,
        };
        if now.saturating_sub(left) >= duration {
            self.clear();
            return MonitorRequest::default();
        }
        request.demand.0 &= allowed.demand.0;
        if mode == 0 {
            // Saver keeps only cheap base readings; no GPU, sensors, processes or ETW.
            request.demand.0 &= D::CPU | D::MEMORY | D::NETWORK;
        }
        if request.demand.empty() {
            self.clear();
            return MonitorRequest::default();
        }
        request.interval_ms = if mode == 0 {
            allowed.interval_ms.max(2_000)
        } else {
            allowed.interval_ms
        };
        request.gpu_source = allowed.gpu_source;
        request.traffic_period = allowed.traffic_period;
        request.traffic_periods = if request.demand.has(D::NETWORK) && request.traffic_periods != 0
        {
            allowed.traffic_periods
        } else {
            0
        };
        // Only the pointer over a visible process list may freeze its ranking.
        request.hold_processes = false;
        self.retained = Some(request);
        request
    }
}

impl MonitorRequest {
    /// Union independent visible panels and retained page readings without slowing
    /// the fastest active panel or letting an empty request select the GPU source.
    pub fn merge(&mut self, other: Self) {
        if other.demand.empty() {
            return;
        }
        if self.demand.empty() {
            *self = other;
            return;
        }
        self.demand.0 |= other.demand.0;
        self.traffic_periods |= other.traffic_periods;
        self.interval_ms = self.interval_ms.min(other.interval_ms);
        if other.gpu_source == crate::GpuUsageSource::Driver {
            self.gpu_source = other.gpu_source;
        }
        self.hold_processes |= other.hold_processes;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GlintConfig, GpuUsageSource, TrafficPeriod};

    fn page() -> MonitorRequest {
        MonitorRequest {
            demand: D(D::CPU
                | D::GPU
                | D::MEMORY
                | D::NETWORK
                | D::PROCESSES
                | D::TEMPERATURES
                | D::POWER
                | D::FRAMES),
            hold_processes: true,
            traffic_periods: 1,
            ..Default::default()
        }
    }
    #[test]
    fn resource_modes_keep_the_reference_linger_not_an_unbounded_background_job() {
        for (mode, duration) in [(0, 3_000), (1, 10_000), (2, 60_000)] {
            let mut linger = MonitorLinger::default();
            assert_eq!(linger.request(0, Some(page()), page(), mode), page());
            assert!(!linger.request(100, None, page(), mode).demand.empty());
            assert!(
                !linger
                    .request(100 + duration - 1, None, page(), mode)
                    .demand
                    .empty()
            );
            assert!(
                linger
                    .request(100 + duration, None, page(), mode)
                    .demand
                    .empty()
            );
        }
    }
    #[test]
    fn repeated_idle_ticks_do_not_restart_the_countdown() {
        let mut linger = MonitorLinger::default();
        linger.request(0, Some(page()), page(), 1);
        for now in (1_000..11_000).step_by(1_000) {
            assert!(!linger.request(now, None, page(), 1).demand.empty());
        }
        assert!(linger.request(11_000, None, page(), 1).demand.empty());
    }
    #[test]
    fn saver_releases_page_extras_and_never_retains_pointer_freezing() {
        let mut linger = MonitorLinger::default();
        linger.request(0, Some(page()), page(), 0);
        let r = linger.request(1, None, page(), 0);
        assert_eq!(r.demand, D(D::CPU | D::MEMORY | D::NETWORK));
        assert_eq!(r.interval_ms, 2_000);
        assert!(!r.hold_processes);
        assert_eq!(r.traffic_periods, 1);
    }
    #[test]
    fn disabled_readings_do_not_revive_if_settings_change_again() {
        let mut linger = MonitorLinger::default();
        linger.request(0, Some(page()), page(), 2);
        let allowed = MonitorRequest {
            demand: D(D::MEMORY),
            ..page()
        };
        assert_eq!(linger.request(1, None, allowed, 2).demand, allowed.demand);
        assert_eq!(linger.request(2, None, page(), 2).demand, allowed.demand);
        linger.clear();
        assert!(linger.request(3, None, page(), 2).demand.empty());
        linger.request(4, Some(MonitorRequest::default()), page(), 2);
        assert!(linger.request(5, None, page(), 2).demand.empty());
    }
    #[test]
    fn current_source_interval_and_period_replace_stale_settings() {
        let mut linger = MonitorLinger::default();
        linger.request(0, Some(page()), page(), 2);
        let allowed = MonitorRequest {
            interval_ms: 2_000,
            gpu_source: GpuUsageSource::Windows,
            traffic_period: TrafficPeriod::Week,
            traffic_periods: 2,
            ..page()
        };
        let r = linger.request(1, None, allowed, 2);
        assert_eq!(r.gpu_source, allowed.gpu_source);
        assert_eq!(r.interval_ms, allowed.interval_ms);
        assert_eq!(r.traffic_period, allowed.traffic_period);
        assert_eq!(r.traffic_periods, 2);
    }
    #[test]
    fn mode_changes_use_the_original_leave_time_and_returning_rearms_the_page() {
        let mut linger = MonitorLinger::default();
        linger.request(0, Some(page()), page(), 2);
        linger.request(100, None, page(), 2);
        assert!(linger.request(10_100, None, page(), 1).demand.empty());
        linger.request(20_000, Some(page()), page(), 2);
        assert!(!linger.request(20_100, None, page(), 2).demand.empty());
        assert!(!linger.request(79_999, None, page(), 2).demand.empty());
    }
    #[test]
    fn compact_requests_merge_without_dropping_the_retained_page_history() {
        let cfg = GlintConfig::default();
        let page = cfg.monitor_request(true, true, false);
        let mut linger = MonitorLinger::default();
        linger.request(0, Some(page), page, 2);
        let mut compact = cfg.monitor_request(false, false, true);
        compact.merge(linger.request(1, None, page, 2));
        assert_eq!(compact.demand.0 & page.demand.0, page.demand.0);
        assert!(!compact.hold_processes);
    }
    #[test]
    fn multi_panel_union_keeps_the_fastest_interval_and_only_visible_pointer_holds() {
        let mut r = MonitorRequest::default();
        r.merge(MonitorRequest {
            demand: D(D::MEMORY),
            interval_ms: 2_000,
            gpu_source: GpuUsageSource::Windows,
            ..Default::default()
        });
        r.merge(page());
        assert_eq!(r.interval_ms, 1_000);
        assert_eq!(r.gpu_source, GpuUsageSource::Driver);
        assert!(r.hold_processes);
        let before = r;
        r.merge(MonitorRequest::default());
        assert_eq!(r, before);
    }
}
