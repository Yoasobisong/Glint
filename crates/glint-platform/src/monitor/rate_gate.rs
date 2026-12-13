/// Skip too-short rate collections without moving their baseline or blanking
/// the last valid reading. Each provider owns its own clock, as in BrimDeck.
pub(super) fn rate_read_due(at: &mut Option<f64>, now: f64) -> bool {
    if !now.is_finite() || at.is_some_and(|last| now - last < 0.2) {
        return false;
    }
    *at = Some(now);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_rate_reads_keep_each_providers_clock_and_do_not_starve_the_baseline() {
        let mut cpu = None;
        let mut gpu = None;
        assert!(rate_read_due(&mut cpu, 10.0));
        assert!(rate_read_due(&mut gpu, 10.05));
        for i in 1..20 {
            assert!(!rate_read_due(&mut cpu, 10.0 + i as f64 * 0.01));
            assert_eq!(cpu, Some(10.0));
        }
        assert!(rate_read_due(&mut cpu, 10.3));
        assert_eq!(gpu, Some(10.05));
        assert!(!rate_read_due(&mut cpu, f64::NAN));
        assert!(!rate_read_due(&mut cpu, 9.0));
        assert_eq!(cpu, Some(10.3));
    }
}
