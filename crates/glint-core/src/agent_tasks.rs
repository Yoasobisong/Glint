//! BrimDeck AgentTaskPresentation/AgentLayout port (Apache-2.0), based on Codex Pacer (MIT).
//! Pure projection: animations never establish task progress or accept approvals.
use crate::{AgentPhase as P, AgentProvider, AgentSession, AgentSnapshot, Color4, GlintConfig};
use std::collections::{HashMap, HashSet, VecDeque};

impl AgentProvider {
    pub const ALL: [Self; 4] = [Self::Codex, Self::Claude, Self::Dsh, Self::Antigravity];
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }
}
impl GlintConfig {
    pub fn watches_agent(&self, p: AgentProvider) -> bool {
        match p {
            AgentProvider::Codex => self.agent_watch_codex,
            AgentProvider::Claude => self.agent_watch_claude,
            AgentProvider::Dsh => self.agent_watch_dsh,
            AgentProvider::Antigravity => self.agent_watch_antigravity,
        }
    }
    pub fn agent_color(&self, p: AgentProvider) -> Color4 {
        self.agent_colors[p.index()]
            .map(|h| Color4::from_hex(h, 1.0))
            .unwrap_or(p.accent())
    }
    pub fn agent_status_color(&self, s: &AgentSession) -> Color4 {
        if matches!(s.phase, P::Approval | P::WaitingInput | P::Failed | P::Done) {
            s.phase.accent_override(s.provider)
        } else {
            self.agent_color(s.provider)
        }
    }
}
#[derive(Debug, Clone, PartialEq)]
pub struct AgentStep {
    pub at: u64,
    pub label: String,
}
impl AgentSession {
    pub fn same_visual_identity(&self,other:&Self)->bool {
        self.key==other.key && match (&self.turn_id,&other.turn_id) {
            (Some(a),Some(b))=>a==b,
            (None,None)=>self.started_epoch_sec==other.started_epoch_sec,
            (Some(a),None)=>*a==other.started_epoch_sec.map(|t|t.to_string()).unwrap_or_else(||"unknown".into()),
            (None,Some(b))=>*b==self.started_epoch_sec.map(|t|t.to_string()).unwrap_or_else(||"unknown".into()),
        }
    }
    pub fn visual_key(&self) -> String {
        format!(
            "{}:{}",
            self.key,
            self.turn_id
                .as_deref()
                .map(str::to_string)
                .unwrap_or_else(|| self
                    .started_epoch_sec
                    .map(|t| t.to_string())
                    .unwrap_or("unknown".into()))
        )
    }
    pub fn ending_key(&self) -> String {
        format!(
            "{}:{:?}:{}",
            self.visual_key(),
            self.phase,
            self.ended_epoch_sec.unwrap_or(self.updated_epoch_sec)
        )
    }
    pub fn project(&self) -> String {
        self.directory
            .trim_end_matches(['\\', '/'])
            .rsplit(['\\', '/'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("本地会话")
            .into()
    }
    pub fn duration_at(&self, now: u64) -> Option<u64> {
        if self.phase == P::Idle {
            None
        } else {
            self.started_epoch_sec
                .map(|s| self.ended_epoch_sec.unwrap_or(now).saturating_sub(s))
                .or((self.duration_sec > 0).then_some(self.duration_sec))
        }
    }
    pub fn fresh_rate(&self, now: u64) -> Option<f64> {
        if !self.phase.is_active()
            || self.phase.needs_attention()
            || self.oldest_tool_epoch_sec.is_some()
        {
            return None;
        }
        self.output_rate_epoch_sec
            .filter(|t| now >= *t && now - *t < 15)?;
        self.output_tokens_per_sec
            .filter(|r| r.is_finite() && *r > 0.0)
    }
}
#[derive(Debug, Clone, Default)]
pub struct AgentInbox {
    read: HashSet<String>,
    order: VecDeque<String>,
}
impl AgentInbox {
    pub fn unread(&self, s: &AgentSession) -> bool {
        s.phase.is_ending() && !self.read.contains(&s.ending_key())
    }
    pub fn mark(&mut self, s: &AgentSession) -> bool {
        if !s.phase.is_ending() {
            return false;
        }
        let key = s.ending_key();
        if !self.read.insert(key.clone()) {
            return false;
        }
        self.order.push_back(key);
        while self.order.len() > 128 {
            if let Some(k) = self.order.pop_front() {
                self.read.remove(&k);
            }
        }
        true
    }
    pub fn mark_row(&mut self, row: &AgentTask) -> bool {
        if !row.session.phase.is_ending() {
            return false;
        }
        let mut changed = false;
        for s in &row.members {
            changed |= self.mark(s);
        }
        changed
    }
}
#[derive(Debug, Clone)]
pub struct AgentTask {
    pub session: AgentSession,
    pub navigation: usize,
    pub members: Vec<AgentSession>,
    pub subagents: usize,
    pub dimmed: bool,
}
pub fn project(snap: &AgentSnapshot, hidden: &HashSet<AgentProvider>) -> Vec<AgentTask> {
    let available: Vec<_> = snap
        .sessions
        .iter()
        .enumerate()
        .filter(|(_, s)| !hidden.contains(&s.provider))
        .take(32)
        .collect();
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for &(idx, s) in &available {
        let mut root = idx;
        let mut visited = HashSet::from([s.key.clone()]);
        while let Some(parent) = &snap.sessions[root].parent_id {
            let Some(&(next, item)) = available
                .iter()
                .find(|(_, p)| p.provider == s.provider && p.id == *parent)
            else {
                break;
            };
            if !visited.insert(item.key.clone()) {
                root = idx;
                break;
            }
            root = next;
        }
        groups.entry(root).or_default().push(idx);
    }
    let mut rows = vec![];
    for (root, indices) in groups {
        let mut session = snap.sessions[root].clone();
        let members: Vec<_> = indices.iter().map(|i| snap.sessions[*i].clone()).collect();
        let active: Vec<_> = members.iter().filter(|s| s.phase.is_active()).collect();
        let request = active
            .iter()
            .copied()
            .filter(|s| s.phase.needs_attention())
            .min_by_key(|s| {
                (
                    s.phase != P::Approval,
                    std::cmp::Reverse(s.updated_epoch_sec),
                )
            });
        let working = active
            .iter()
            .copied()
            .filter(|s| !s.phase.needs_attention())
            .max_by_key(|s| s.updated_epoch_sec);
        if let Some(s) =
            request.or_else(|| (!session.phase.is_active()).then_some(working).flatten())
        {
            session.phase = s.phase;
            session.ended_epoch_sec = None;
            session.updated_epoch_sec = s.updated_epoch_sec;
            session.steps = s.steps.clone();
            session.status_detail = s.status_detail.clone();
            session.oldest_tool_epoch_sec = s.oldest_tool_epoch_sec;
            session.reported_progress = s.reported_progress;
            session.progress_epoch_sec = s.progress_epoch_sec;
            if request.is_none() {
                session.model = s.model.clone();
                session.effort = s.effort.clone();
            }
        }
        let now = snap.observed_epoch_sec;
        let rates: Vec<_> = members.iter().filter_map(|s| s.fresh_rate(now)).collect();
        session.output_tokens_per_sec = (!rates.is_empty()).then(|| rates.iter().sum());
        session.output_rate_epoch_sec = (!rates.is_empty()).then_some(now);
        let dimmed = session.phase.is_ending()
            && members
                .iter()
                .filter(|s| s.phase.is_ending())
                .all(|s| !snap.inbox.unread(s));
        let subagents = active
            .iter()
            .filter(|s| s.key != snap.sessions[root].key)
            .count();
        rows.push(AgentTask {
            session,
            navigation: root,
            members,
            subagents,
            dimmed,
        });
    }
    rows.sort_by_key(|r| {
        (
            priority(r.session.phase),
            std::cmp::Reverse(
                r.session
                    .ended_epoch_sec
                    .or(r.session.started_epoch_sec)
                    .unwrap_or(r.session.updated_epoch_sec),
            ),
            r.session.visual_key(),
        )
    });
    rows
}
fn priority(p: P) -> u8 {
    if p.needs_attention() {
        0
    } else if p.is_active() {
        1
    } else {
        match p {
            P::Failed | P::Interrupted => 2,
            P::Done => 3,
            _ => 4,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct AgentTaskLayout {
    pub columns: usize,
    pub active_slots: usize,
    pub recent_page_size: usize,
}
impl AgentTaskLayout {
    pub fn resolve(width: f32, height: f32, active: usize, recent: usize) -> Self {
        let columns = if width.is_finite() && width >= 480.0 {
            2
        } else {
            1
        };
        let h = if height.is_finite() {
            height.max(60.0)
        } else {
            246.0
        };
        let reserve = if recent > 0 { 53.0 } else { 0.0 };
        let rows = ((h - reserve + 8.0) / 68.0)
            .floor()
            .clamp(1.0, if recent > 0 { 2.0 } else { 4.0 }) as usize;
        let slots = if active == 0 {
            0
        } else {
            (rows * columns).max(if active > 1 { 2 } else { 1 })
        };
        let drawn = if active == 1 {
            1
        } else {
            active.min(slots).div_ceil(columns)
        };
        let cards = drawn as f32 * 68.0 - if drawn > 0 { 8.0 } else { 0.0 };
        let recent_rows = ((h - cards - 24.0) / 29.0).floor().clamp(1.0, 8.0) as usize;
        Self {
            columns,
            active_slots: slots,
            recent_page_size: recent_rows * columns,
        }
    }
}
#[derive(Default)]
pub struct AgentDockLedger {
    seen: HashMap<String, (P, Option<u64>, u64, bool, u64)>,
    attached: Option<u64>,
    order: u64,
    projected: Vec<(u8, u64, AgentSession, u64)>,
}
impl AgentDockLedger {
    pub fn observe(
        &mut self,
        snap: &AgentSnapshot,
        now: u64,
        auto_hide: bool,
    ) -> Vec<AgentSession> {
        self.refresh(snap, now, &HashSet::new());
        self.tick(now, auto_hide)
    }
    /// Rebuild only when task data, read state, filters or the one-second clock change.
    pub fn refresh(&mut self, snap: &AgentSnapshot, now: u64, hidden: &HashSet<AgentProvider>) {
        let attaching = self.attached.is_none();
        if !snap.reading && self.attached.is_none() {
            self.attached = Some(now / 1000);
        }
        let rows = project(snap, hidden);
        self.projected.clear();
        for row in &rows {
            let s = &row.session;
            let key = s.visual_key();
            let item = self.seen.entry(key).or_insert_with(|| {
                self.order += 1;
                (P::Idle, None, 0, false, self.order)
            });
            if item.0 != s.phase || item.1 != s.ended_epoch_sec {
                let eligible = s.phase.is_active()
                    || !attaching
                        && s.phase.is_ending()
                        && (item.3
                            || s.ended_epoch_sec
                                .is_some_and(|t| t >= self.attached.unwrap_or(now / 1000)));
                *item = (
                    s.phase,
                    s.ended_epoch_sec,
                    if eligible && s.phase.is_ending() {
                        now + 3500
                    } else {
                        0
                    },
                    eligible,
                    item.4,
                );
            }
            if s.phase.is_active()
                || s.phase.is_ending() && item.3 && !row.dimmed
            {
                self.projected.push((priority(s.phase), item.4, s.clone(), item.2));
            }
        }
        if self.seen.len() > 192 {
            let keys: HashSet<_> = rows.iter().map(|r| r.session.visual_key()).collect();
            self.seen.retain(|k, _| keys.contains(k));
        }
        self.projected.sort_by_key(|(p, o, _, _)| (*p, *o));
    }
    /// Expiring an ending orb does not need to regroup or clone the task snapshot.
    pub fn tick(&self, now: u64, auto_hide: bool) -> Vec<AgentSession> {
        let mut visible:Vec<_>=self.projected.iter()
            .filter(|(_,_,s,deadline)|s.phase.is_active()||!auto_hide||now<*deadline)
            .take(3).collect();
        // Newest session takes slot 0 beside the island so consecutive arrivals squeeze
        // directly out of the dock edge and push older orbs smoothly outward (1 -> 2 -> 3).
        visible.sort_by_key(|(_, o, _, _)| std::cmp::Reverse(*o));
        visible.into_iter().map(|(_, _, s, _)| s.clone()).collect()
    }
}
// Strict ids keep copied commands and application deep links independent of log filenames.
pub fn valid_uuid(id: &str) -> bool {
    id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| {
            if [8, 13, 18, 23].contains(&i) {
                b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}
pub fn resume_command(p: AgentProvider, id: &str) -> Option<String> {
    valid_uuid(id).then(|| {
        format!(
            "{}{}",
            match p {
                AgentProvider::Codex => "codex resume ",
                AgentProvider::Claude => "claude --resume ",
                AgentProvider::Dsh => "dsh --session-id ",
                AgentProvider::Antigravity => "agy --resume ",
            },
            id.to_ascii_lowercase()
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn session(id: &str, p: P) -> AgentSession {
        AgentSession {
            key: id.into(),
            id: id.into(),
            title: id.into(),
            phase: p,
            turn_id: Some("turn1".into()),
            started_epoch_sec: Some(100),
            ended_epoch_sec: p.is_ending().then_some(110),
            updated_epoch_sec: 110,
            ..Default::default()
        }
    }
    #[test]
    fn inbox_is_per_ending_and_never_approves_a_waiting_task() {
        let mut i = AgentInbox::default();
        let mut s = session("root", P::Done);
        assert!(i.unread(&s));
        i.mark(&s);
        assert!(!i.unread(&s));
        s.turn_id = Some("turn2".into());
        assert!(i.unread(&s));
        s.phase = P::Approval;
        assert!(!i.mark(&s));
    }
    #[test]
    fn known_children_group_and_orphans_cycles_stay_visible() {
        let root = session("root", P::Done);
        let mut child = session("child", P::Approval);
        child.parent_id = Some("root".into());
        let snap = AgentSnapshot {
            sessions: vec![root, child.clone()],
            ..Default::default()
        };
        let r = project(&snap, &HashSet::new());
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].session.phase, P::Approval);
        assert_eq!(r[0].navigation, 0);
        assert_eq!(r[0].subagents, 1);
        child.parent_id = Some("missing".into());
        assert_eq!(
            project(
                &AgentSnapshot {
                    sessions: vec![child],
                    ..Default::default()
                },
                &HashSet::new()
            )
            .len(),
            1
        );
    }
    #[test]
    fn historical_endings_do_not_replay_and_new_endings_expire() {
        let mut ledger = AgentDockLedger::default();
        let mut snap = AgentSnapshot {
            sessions: vec![session("old", P::Done)],
            ..Default::default()
        };
        assert!(ledger.observe(&snap, 1000, true).is_empty());
        snap.sessions = vec![session("live", P::Tool)];
        assert_eq!(ledger.observe(&snap, 2000, true).len(), 1);
        snap.sessions[0].phase = P::Done;
        snap.sessions[0].ended_epoch_sec = Some(3);
        assert_eq!(ledger.observe(&snap, 3000, true).len(), 1);
        assert_eq!(ledger.observe(&snap, 6499, true).len(), 1);
        assert!(ledger.observe(&snap, 6500, true).is_empty());
        assert_eq!(ledger.observe(&snap, 6501, false).len(), 1);
    }
    #[test]
    fn cached_dock_expiry_filter_and_read_changes_do_not_need_clock_reprojection() {
        let mut ledger=AgentDockLedger::default();
        let mut snap=AgentSnapshot{sessions:vec![session("live",P::Tool)],..Default::default()};
        ledger.refresh(&snap,1000,&HashSet::new());assert_eq!(ledger.tick(1000,true).len(),1);
        snap.sessions[0].phase=P::Done;snap.sessions[0].ended_epoch_sec=Some(2);
        ledger.refresh(&snap,2000,&HashSet::new());
        assert_eq!(ledger.tick(5499,true).len(),1);assert!(ledger.tick(5500,true).is_empty());
        assert_eq!(ledger.tick(5500,false).len(),1);
        snap.inbox.mark(&snap.sessions[0]);ledger.refresh(&snap,5501,&HashSet::new());
        assert!(ledger.tick(5501,false).is_empty());
        snap.sessions[0].phase=P::Tool;
        ledger.refresh(&snap,6000,&HashSet::from([AgentProvider::Codex]));
        assert!(ledger.tick(6000,false).is_empty());
        ledger.refresh(&snap,6001,&HashSet::new());assert_eq!(ledger.tick(6001,true).len(),1);
    }
    #[test]
    fn layout_single_card_spans_and_recent_capacity_adapts() {
        let narrow = AgentTaskLayout::resolve(440.0, 200.0, 7, 12);
        assert_eq!(narrow.columns, 1);
        assert!(narrow.active_slots >= 2);
        let wide = AgentTaskLayout::resolve(720.0, 246.0, 1, 8);
        assert_eq!(wide.columns, 2);
        assert_eq!(wide.recent_page_size, 10);
        assert!(resume_command(AgentProvider::Codex, "rollout-bad-filename").is_none());
    }
}
