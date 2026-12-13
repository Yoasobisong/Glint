//! Visual leases only. Retain disappearing orbs until their liquid exit finishes, never tasks/actions.
use glint_core::{AgentSession, EasedValue};

use crate::bubble_motion::{BIRTH_DURATION, EXIT_DURATION, SLOT_SHIFT_DURATION};

#[derive(Debug, Clone)]
pub(crate) struct DockOrb {
    pub session: AgentSession,
    pub slot: EasedValue,
    pub visibility: EasedValue,
    pub press: EasedValue,
    pub birth_elapsed: f32,
    pub birth_duration: f32,
    pub exit_elapsed: f32,
    pub exit_duration: f32,
    pub interactive: bool,
}
#[derive(Debug, Clone)]
pub struct AgentDockMotion {
    pub(crate) orbs: Vec<DockOrb>,
    pub(crate) synced: bool,
    pub(crate) pressed_key: Option<String>,
    pub(crate) stack_count: EasedValue,
}
impl Default for AgentDockMotion {
    fn default() -> Self { Self { orbs:Vec::new(),synced:false,pressed_key:None,
        stack_count:EasedValue::new(0.0,0.28) } }
}
impl AgentDockMotion {
    pub fn sync(&mut self, sessions: &[AgentSession], visible: bool, motion: bool) -> bool {
        self.sync_iter(sessions.iter(),visible,motion)
    }
    pub fn sync_iter<'a>(&mut self, sessions: impl Iterator<Item=&'a AgentSession>+Clone, visible:bool, motion:bool)->bool {
        self.synced = true;
        let mut changed = false;
        changed |= self.stack_count.set(if visible { sessions.clone().take(3).count() as f32 } else { 0.0 }, motion, 0.28);
        for orb in &mut self.orbs { orb.interactive = false; }
        for (slot, session) in sessions.take(if visible { 3 } else { 0 }).enumerate() {
            if let Some(orb) = self.orbs.iter_mut().find(|o| o.session.same_visual_identity(session)) {
                if orb.session != *session { orb.session.clone_from(session);changed=true; }
                orb.interactive = true;
                orb.exit_elapsed = 0.0;
                changed |= orb.visibility.set(1.0, motion, 0.28);
                let shift_dur = if (slot as f32) < orb.slot.value() {
                    0.44
                } else {
                    SLOT_SHIFT_DURATION
                };
                changed |= orb.slot.set(slot as f32, motion, shift_dur);
            } else {
                let mut visibility = EasedValue::new(0.0, 0.28);
                visibility.set(1.0, motion, 0.28);
                let dur = BIRTH_DURATION + slot as f32 * 0.08;
                self.orbs.push(DockOrb { session: session.clone(),
                    slot: EasedValue::new(slot as f32, SLOT_SHIFT_DURATION), visibility,
                    press: EasedValue::new(0.0, 0.12), interactive: true,
                    birth_elapsed: if motion { 0.0 } else { dur },
                    birth_duration: dur,
                    exit_elapsed: 0.0,
                    exit_duration: EXIT_DURATION });
                changed = true;
            }
        }
        for orb in &mut self.orbs {
            if !motion {
                orb.birth_elapsed = orb.birth_duration;
                if !orb.interactive { orb.exit_elapsed = orb.exit_duration; }
            }
            if !orb.interactive { changed |= orb.visibility.set(0.0, motion, EXIT_DURATION); }
            changed |= orb.press.set(if orb.interactive && self.pressed_key.as_deref()
                .is_some_and(|key|key==orb.session.visual_key()) { 1.0 } else { 0.0 }, motion, 0.12);
        }
        self.orbs.retain(|o| o.interactive || o.visibility.is_moving() || o.visibility.value() > 0.001 || (o.exit_elapsed < o.exit_duration && motion));
        // Rapid source churn must not grow a render-only cache without bound.
        while self.orbs.len() > 9 {
            if let Some(i) = self.orbs.iter().position(|o| !o.interactive) { self.orbs.remove(i); }
            else { break; }
        }
        changed
    }
    pub fn press(&mut self, key: Option<String>) { self.pressed_key = key; }
    pub fn step(&mut self, dt: f32, motion: bool) -> bool {
        let mut moving = self.stack_count.is_moving();
        if motion {self.stack_count.step(dt);}else{self.stack_count.snap(self.stack_count.target());}
        let step_dt = dt.clamp(0.0, 0.05);
        for orb in &mut self.orbs {
            let born = orb.birth_elapsed < orb.birth_duration;
            orb.birth_elapsed = if motion { (orb.birth_elapsed + step_dt).min(orb.birth_duration) } else { orb.birth_duration };
            moving |= born;
            if !orb.interactive {
                let exiting = orb.exit_elapsed < orb.exit_duration;
                orb.exit_elapsed = if motion { (orb.exit_elapsed + step_dt).min(orb.exit_duration) } else { orb.exit_duration };
                moving |= exiting;
            }
            for value in [&mut orb.visibility, &mut orb.slot, &mut orb.press] {
                let was = value.is_moving();
                if motion { value.step(dt); } else { value.snap(value.target()); }
                moving |= was;
            }
        }
        self.orbs.retain(|o| o.interactive || o.visibility.is_moving() || o.visibility.value() > 0.001 || (motion && o.exit_elapsed < o.exit_duration));
        moving
    }
    pub(crate) fn count(&self) -> usize {
        self.orbs.iter().map(|o| o.slot.value().ceil() as usize + 1).max().unwrap_or(0).min(3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glint_core::AgentPhase;
    fn task(key: &str) -> AgentSession { AgentSession { key: key.into(), phase: AgentPhase::Thinking,
        ..Default::default() } }
    fn settle(d: &mut AgentDockMotion) { for _ in 0..80 { d.step(0.016, true); } }
    #[test]
    fn enters_exits_and_retargets_without_replaying_on_each_sample() {
        let mut d = AgentDockMotion::default(); let s = task("one");
        d.sync(&[s.clone()], true, true); assert_eq!(d.orbs[0].visibility.value(), 0.0);
        d.step(0.05, true); let partial = d.orbs[0].visibility.value();
        assert!(partial > 0.0 && partial < 1.0);
        d.sync(&[s.clone()], true, true); assert_eq!(partial, d.orbs[0].visibility.value());
        settle(&mut d); assert_eq!(d.orbs[0].visibility.value(), 1.0);
        d.sync(&[], true, true); assert!(!d.orbs[0].interactive);
        d.step(0.05, true); assert!(d.orbs[0].visibility.value() > 0.0);
        d.sync(&[s], true, true); assert_eq!(d.orbs.len(), 1); settle(&mut d);
        d.sync(&[], true, true); settle(&mut d); assert!(d.orbs.is_empty());
    }
    #[test]
    fn phase_changes_do_not_respawn_and_press_rebounds() {
        let mut d = AgentDockMotion::default(); let mut s = task("one");
        d.sync(&[s.clone()], true, true); settle(&mut d);
        s.phase = AgentPhase::Done; d.sync(&[s.clone()], true, true);
        assert_eq!(d.orbs[0].visibility.value(), 1.0);
        d.press(Some(s.visual_key())); d.sync(&[s.clone()], true, true); settle(&mut d);
        assert_eq!(d.orbs[0].press.value(), 1.0);
        d.press(None); d.sync(&[s], true, true); settle(&mut d);
        assert_eq!(d.orbs[0].press.value(), 0.0);
    }
    #[test]
    fn reduced_motion_snaps_and_hidden_dock_has_no_clickable_ghosts() {
        let mut d = AgentDockMotion::default(); d.sync(&[task("one")], true, false);
        assert_eq!(d.orbs[0].visibility.value(), 1.0);
        d.sync(&[], false, false); assert!(d.orbs.is_empty());
    }
    #[test]
    fn birth_clock_survives_samples_phase_changes_and_reordering_then_snaps_without_motion() {
        let mut d=AgentDockMotion::default();let mut one=task("one");let two=task("two");
        d.sync(&[one.clone()],true,true);d.step(0.05,true);let clock=d.orbs[0].birth_elapsed;
        one.phase=AgentPhase::Done;d.sync(&[two.clone(),one.clone()],true,true);
        let old=d.orbs.iter().find(|o|o.session.key=="one").unwrap();assert_eq!(old.birth_elapsed,clock);
        d.sync(&[one,two],true,false);
        for orb in &d.orbs{assert_eq!(orb.birth_elapsed,orb.birth_duration);}
        assert!(!d.step(0.016,false));
    }
}
