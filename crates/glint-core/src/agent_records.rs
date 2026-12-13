//! BrimDeck Agents.cs lifecycle port. See THIRD_PARTY_NOTICES (Apache-2.0/MIT).
//! Explicit events only: prompts, hidden reasoning, and tool output never become status evidence.
use crate::{
    AgentPhase as P, AgentProvider as Provider, AgentSession,
    agent_tasks::{AgentStep, resume_command},
};
use serde_json::Value as V;
use std::collections::{HashMap, HashSet, VecDeque};
pub fn clean(s: &str, max: usize) -> String {
    s.chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .take(max)
        .collect::<String>()
        .trim()
        .into()
}
fn text<'a>(v: &'a V, k: &str) -> &'a str {
    v.get(k).and_then(V::as_str).unwrap_or("")
}
fn id(v: &V, k: &str) -> Option<String> {
    v.get(k)
        .and_then(|v| {
            v.as_str()
                .map(str::to_string)
                .or_else(|| v.as_u64().map(|n| n.to_string()))
        })
        .filter(|s| {
            !s.is_empty()
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
        })
}
fn stamp(v: &V) -> Option<u64> {
    v.as_str()
        .and_then(crate::usage::parse_iso_epoch)
        .and_then(|s| s.try_into().ok())
        .or_else(|| {
            v.as_u64()
                .map(|n| if n > 100_000_000_000 { n / 1000 } else { n })
        })
}
pub struct AgentReducer {
    pub session: AgentSession,
    pub hidden: bool,
    inherited: bool,
    uncertain: bool,
    provisional: bool,
    tools: HashMap<String, u64>,
    questions: HashSet<String>,
    approvals: HashSet<String>,
    retired: VecDeque<String>,
    output: Option<(u64, u64)>,
    progress_calls: HashMap<String, f32>,
}
impl AgentReducer {
    pub fn new(p: Provider, identity: String) -> Self {
        Self {
            session: AgentSession {
                id: identity.clone(),
                key: format!("{}:{identity}", p.name()),
                provider: p,
                ..Default::default()
            },
            hidden: false,
            inherited: false,
            uncertain: false,
            provisional: false,
            tools: HashMap::new(),
            questions: HashSet::new(),
            approvals: HashSet::new(),
            retired: VecDeque::new(),
            output: None,
            progress_calls: HashMap::new(),
        }
    }
    pub fn discontinuity(&mut self) {
        self.uncertain = true;
        self.tools.clear();
        self.questions.clear();
        self.approvals.clear();
        self.output = None;
        self.session.output_tokens_per_sec = None;
        self.progress_calls.clear();
        self.session.reported_progress = None;
    }
    pub fn attach(&mut self, now: u64) {
        if self.session.phase.is_active()
            && now.saturating_sub(self.session.updated_epoch_sec) > 900
        {
            self.discontinuity();
        }
    }
    pub fn snapshot(&self, now: u64, attaching: bool) -> Option<AgentSession> {
        if self.hidden || self.inherited || self.session.updated_epoch_sec == 0 {
            return None;
        }
        let mut s = self.session.clone();
        if s.title.is_empty() {
            s.title = if s.directory.is_empty() {
                s.provider.name().into()
            } else {
                s.project()
            };
        }
        if self.uncertain
            || s.turn_id.is_none()
            || attaching && s.phase.is_active() && now.saturating_sub(s.updated_epoch_sec) > 900
        {
            s.phase = P::Idle;
        }
        s.provisional_end = self.provisional;
        s.age_sec = now.saturating_sub(s.ended_epoch_sec.unwrap_or(s.updated_epoch_sec));
        s.duration_sec = s
            .started_epoch_sec
            .map_or(0, |t| s.ended_epoch_sec.unwrap_or(now).saturating_sub(t));
        s.resume_command = resume_command(s.provider, &s.id).unwrap_or_default();
        s.oldest_tool_epoch_sec = self.tools.values().min().copied();
        if s.status_detail.is_empty() {
            s.status_detail = s.phase.label().into();
        }
        Some(s)
    }
    pub fn consume_prefix(&mut self, line: &[u8], now: u64) {
        // Metadata precedes the oversized instructions property in native Codex session headers.
        if let Some(end) = line.windows(19).position(|s| s == b"\"base_instructions\"") {
            if let Some(comma) = line[..end].iter().rposition(|b| *b == b',') {
                let mut head = line[..comma].to_vec();
                head.extend(b"}}");
                self.consume(&head, now);
            }
        }
    }
    pub fn consume(&mut self, line: &[u8], now: u64) {
        let line = line.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(line);
        let Ok(v) = serde_json::from_slice::<V>(line) else {
            return;
        };
        let p = self.session.provider;
        let kind = text(&v, "type");
        if p == Provider::Claude && kind == "custom-title" {
            self.metadata(
                id(&v, "sessionId"),
                text(&v, "cwd"),
                text(&v, "customTitle"),
                None,
                now,
            );
            return;
        }
        let at = if p == Provider::Dsh {
            v.get(if kind == "session" {
                "createdAt"
            } else {
                "time"
            })
            .and_then(|t| t.as_u64().map(|n| n / 1000).or_else(|| stamp(t)))
        } else {
            v.get("timestamp").or(v.get("created_at")).and_then(stamp)
        };
        let Some(at) = at.filter(|t| *t <= now + 300) else {
            return;
        };
        match p {
            Provider::Codex => self.codex(&v, at),
            Provider::Claude => self.claude(&v, at),
            Provider::Dsh => self.dsh(&v, at),
            Provider::Antigravity => self.antigravity(&v, at),
        }
    }
    fn metadata(
        &mut self,
        identity: Option<String>,
        cwd: &str,
        title: &str,
        parent: Option<String>,
        at: u64,
    ) {
        if let Some(i) = identity {
            if i != self.session.id {
                self.inherited = true;
                return;
            }
            self.inherited = false;
        }
        if !cwd.is_empty() {
            self.session.directory = clean(cwd, 4096);
        }
        if !title.is_empty() {
            self.session.title = clean(title, 120);
        }
        if parent.is_some() {
            self.session.parent_id = parent;
        }
        if self.session.turn_id.is_none() {
            self.session.updated_epoch_sec = self.session.updated_epoch_sec.max(at);
        }
    }
    fn model(&mut self, model: &str, effort: &str) {
        if !model.is_empty() {
            self.session.model = clean(model, 64);
        }
        if !effort.is_empty() {
            self.session.effort = clean(effort, 24);
        }
    }
    fn start(&mut self, turn: Option<String>, at: u64) {
        let Some(turn) = turn else {
            return;
        };
        if self.inherited
            || self.hidden
            || self.retired.contains(&turn)
            || self.session.turn_id.as_ref() == Some(&turn)
            || self.session.started_epoch_sec.is_some()
                && at < self.session.updated_epoch_sec
                && !(self.session.provider == Provider::Claude
                    && self.provisional
                    && self.session.started_epoch_sec.is_some_and(|s| at > s))
        {
            return;
        }
        if let Some(old) = self.session.turn_id.take() {
            self.retired.push_back(old);
            while self.retired.len() > 64 {
                self.retired.pop_front();
            }
        }
        if self.session.provider != Provider::Dsh {
            self.session.model.clear();
            self.session.effort.clear();
        }
        self.session.turn_id = Some(turn);
        self.session.started_epoch_sec = Some(at);
        self.session.ended_epoch_sec = None;
        self.session.phase = P::Thinking;
        self.session.reported_progress = None;
        self.session.progress_epoch_sec = None;
        self.session.steps.clear();
        self.tools.clear();
        self.questions.clear();
        self.approvals.clear();
        self.progress_calls.clear();
        self.output = None;
        self.session.output_tokens_per_sec = None;
        self.uncertain = false;
        self.provisional = false;
        self.step(at, "正在开始");
    }
    fn accepts(&self, turn: Option<&str>, at: u64) -> bool {
        !self.inherited
            && !self.hidden
            && self.session.turn_id.is_some()
            && at >= self.session.updated_epoch_sec
            && turn.is_none_or(|t| self.session.turn_id.as_deref() == Some(t))
            && (!self.session.phase.is_ending() || self.provisional)
    }
    fn step(&mut self, at: u64, label: &str) {
        self.session.updated_epoch_sec = at;
        self.session.status_detail = clean(label, 120);
        if self.session.steps.last().is_none_or(|s| s.label != label) {
            self.session.steps.push(AgentStep {
                at,
                label: clean(label, 120),
            });
            if self.session.steps.len() > 8 {
                self.session.steps.remove(0);
            }
        }
    }
    fn work(&mut self, at: u64, turn: Option<&str>, phase: P, label: &str) {
        if !self.accepts(turn, at) {
            return;
        }
        self.session.ended_epoch_sec = None;
        self.provisional = false;
        self.uncertain = false;
        self.session.phase = if !self.approvals.is_empty() {
            P::Approval
        } else if !self.questions.is_empty() {
            P::WaitingInput
        } else if !self.tools.is_empty() {
            P::Tool
        } else {
            phase
        };
        self.step(at, label);
    }
    fn end(&mut self, at: u64, turn: Option<&str>, phase: P, provisional: bool) {
        if !self.accepts(turn, at)
            || matches!(self.session.provider, Provider::Codex | Provider::Dsh)
                && turn != self.session.turn_id.as_deref()
        {
            return;
        }
        self.uncertain = false;
        self.session.phase = phase;
        self.session.ended_epoch_sec = Some(at);
        self.provisional = provisional;
        self.tools.clear();
        self.questions.clear();
        self.approvals.clear();
        self.output = None;
        self.session.output_tokens_per_sec = None;
        self.step(at, phase.label());
    }
    fn tool_start(&mut self, at: u64, turn: Option<&str>, call: Option<String>, name: &str) {
        if !self.accepts(turn, at) {
            return;
        }
        let call = call.unwrap_or_else(|| format!("tool-{at}"));
        if self.tools.contains_key(&call)
            || self.questions.contains(&call)
            || self.approvals.contains(&call)
        {
            return;
        }
        if self.tools.len() + self.questions.len() + self.approvals.len() >= 64 {
            self.discontinuity();
        }
        let lower = name.to_ascii_lowercase();
        if lower.ends_with("request_user_input")
            || lower.ends_with("request_user_input_async")
            || lower.ends_with("askuserquestion")
            || lower.ends_with("ask_user_question")
        {
            self.questions.insert(call);
        } else if lower.contains("approval") || lower.ends_with("exitplanmode") {
            self.approvals.insert(call);
        } else {
            self.tools.insert(call, at);
        }
        self.session.output_tokens_per_sec = None;
        self.output = None;
        self.work(at, turn, P::Tool, tool_label(name));
    }
    fn tool_end(
        &mut self,
        at: u64,
        turn: Option<&str>,
        call: Option<String>,
        failed: bool,
        accepted: bool,
    ) {
        if !self.accepts(turn, at) {
            return;
        }
        let Some(call) = call else {
            return;
        };
        if !self.tools.contains_key(&call)
            && !self.questions.contains(&call)
            && !self.approvals.contains(&call)
        {
            return;
        }
        self.tools.remove(&call);
        self.approvals.remove(&call);
        if !accepted {
            self.questions.remove(&call);
        }
        self.work(
            at,
            turn,
            P::Thinking,
            if failed {
                "这一步未成功，任务仍继续"
            } else {
                "思考中"
            },
        );
    }
    fn output_counter(&mut self, total: u64, at: u64) {
        if !self.session.phase.is_active()
            || self.session.phase.needs_attention()
            || !self.tools.is_empty()
        {
            self.output = None;
            return;
        }
        if let Some((before, time)) = self.output {
            if total == before {
                return;
            }
            if at > time && at - time <= 120 && total >= before {
                self.session.output_tokens_per_sec =
                    Some((total - before) as f64 / (at - time) as f64);
                self.session.output_rate_epoch_sec = Some(at);
            }
        }
        self.output = Some((total, at));
    }
    fn codex(&mut self, v: &V, at: u64) {
        let b = &v["payload"];
        let kind = text(b, "type");
        let turn = id(b, "turn_id");
        let tref = turn.as_deref();
        if text(v, "type") == "session_meta" {
            let sub = b
                .pointer("/source/subagent")
                .or(b.pointer("/source/subAgent"))
                .unwrap_or(&V::Null);
            self.metadata(
                id(b, "id"),
                text(b, "cwd"),
                text(b, "title"),
                id(b, "parent_thread_id").or_else(|| id(&sub["spawn"], "parent_thread_id")),
                at,
            );
            self.hidden |= sub.as_str() == Some("review")
                || sub.get("review").is_some()
                || matches!(
                    text(sub, "other"),
                    "guardian" | "auto_review" | "autoreview"
                )
                || matches!(
                    text(b, "thread_source"),
                    "guardian_review" | "auto_review" | "autoreview"
                );
            return;
        }
        if id(b, "thread_id").is_some_and(|i| i != self.session.id) {
            return;
        }
        if text(v, "type") == "turn_context" {
            self.start(turn.clone(), at);
            if self.session.turn_id.as_ref() == turn.as_ref()
                && at >= self.session.updated_epoch_sec
            {
                self.model(text(b, "model"), text(b, "effort"));
            }
            return;
        }
        if text(v, "type") == "event_msg" {
            match kind {
                "task_started" => self.start(turn.clone(), at),
                "task_complete" => self.end(
                    at,
                    tref,
                    if b["hasTerminalError"] == true || b.get("error").is_some_and(|e| !e.is_null())
                    {
                        P::Failed
                    } else {
                        P::Done
                    },
                    false,
                ),
                "turn_aborted" => self.end(at, tref, P::Interrupted, false),
                "user_message" => {
                    if self.accepts(tref, at) {
                        self.questions.clear();
                        self.approvals.clear();
                        self.work(at, tref, P::Thinking, "思考中");
                    }
                }
                "agent_message" => self.work(at, tref, P::Replying, "输出回复"),
                "token_count" => {
                    if !self.accepts(tref, at) || self.provisional {
                        return;
                    }
                    if let Some(total) = b
                        .pointer("/info/total_token_usage/output_tokens")
                        .and_then(V::as_u64)
                    {
                        self.output_counter(total, at);
                    }
                }
                _ => {}
            }
            return;
        }
        if text(v, "type") != "response_item" {
            return;
        }
        let call = id(b, "call_id").or_else(|| id(b, "id"));
        match kind {
            "function_call" | "custom_tool_call" => {
                let name = text(b, "name");
                if name.ends_with("request_user_input_async") {
                    let args = decode_args(&b["arguments"]);
                    if !args["questions"]
                        .as_array()
                        .is_some_and(|q| !q.is_empty() && q.len() <= 64)
                    {
                        return;
                    }
                }
                if name.contains("pacer") && name.ends_with("report_progress") {
                    let args = decode_args(&b["arguments"]);
                    if let Some(n) = args["percent"].as_u64().filter(|n| *n <= 100) {
                        if self.accepts(tref, at) && !self.provisional {
                            if let Some(call) = call {
                                if self.progress_calls.len() >= 64 {
                                    self.progress_calls.clear();
                                }
                                self.progress_calls.insert(call, n as f32 / 100.0);
                            }
                        }
                    }
                    return;
                }
                self.tool_start(at, tref, call, name);
            }
            "function_call_output" | "custom_tool_call_output" => {
                let result = decode_args(&b["output"]);
                let accepted = result["accepted"] == true;
                if !self.accepts(tref, at) {
                    return;
                }
                if let Some(call) = &call {
                    if let Some(f) = self.progress_calls.remove(call) {
                        if result["isError"] != true
                            && (accepted || result["marker"] == "pacer-progress:accepted")
                        {
                            self.session.reported_progress = Some(f);
                            self.session.progress_epoch_sec = Some(at);
                        }
                        return;
                    }
                }
                self.tool_end(at, tref, call, result["isError"] == true, accepted);
            }
            "message" if b["role"] == "assistant" => self.work(at, tref, P::Replying, "输出回复"),
            "message" if b["role"] == "user" => {
                if self.accepts(tref, at) {
                    self.questions.clear();
                    self.work(at, tref, P::Thinking, "思考中");
                }
            }
            _ => {}
        }
    }
    fn claude(&mut self, v: &V, at: u64) {
        let kind = text(v, "type");
        if !matches!(
            kind,
            "user" | "assistant" | "system" | "result" | "custom-title"
        ) {
            return;
        }
        self.metadata(
            id(v, "sessionId").or_else(|| id(v, "session_id")),
            text(v, "cwd"),
            text(v, "customTitle"),
            None,
            at,
        );
        let message = &v["message"];
        let turn = id(v, "promptId");
        if kind == "assistant"
            && message["model"] == "<synthetic>"
            && v["isApiErrorMessage"] != true
        {
            return;
        }
        let blocks: Vec<_> = message["content"]
            .as_array()
            .map(|b| b.iter().take(128).collect())
            .unwrap_or_default();
        let results: Vec<_> = blocks
            .iter()
            .copied()
            .filter(|b| b["type"] == "tool_result")
            .collect();
        if kind == "user"
            && results.is_empty()
            && v["isMeta"] != true
            && v["isSynthetic"] != true
            && v["isCompactSummary"] != true
            && v["isVisibleInTranscriptOnly"] != true
            && v.get("promptSource").is_none()
            && v.get("turnOrigin").is_none()
            && v.get("origin")
                .is_none_or(|o| o["kind"] == "human" && o["producer"] != "session-task")
        {
            self.start(turn.clone().or_else(|| id(v, "uuid")), at);
        }
        let tref = turn.as_deref();
        if self.accepts(tref, at) {
            self.model(text(message, "model"), "");
        }
        for b in &results {
            self.tool_end(at, tref, id(b, "tool_use_id"), b["is_error"] == true, false);
        }
        if kind == "assistant" {
            for b in &blocks {
                match text(b, "type") {
                    "tool_use" => self.tool_start(at, tref, id(b, "id"), text(b, "name")),
                    "text" => self.work(at, tref, P::Replying, "输出回复"),
                    _ => {}
                }
            }
            if v["isApiErrorMessage"] == true {
                self.end(at, tref, P::Failed, false);
            } else if message["stop_reason"] == "end_turn"
                && !blocks.iter().any(|b| b["type"] == "tool_use")
            {
                self.end(at, tref, P::Done, true);
            }
        }
        if kind == "system"
            && (v["subtype"] == "turn_duration"
                || v["subtype"] == "stop_hook_summary"
                    && v["preventedContinuation"] == false
                    && v["hookErrors"].as_array().is_some_and(Vec::is_empty)
                    && v["hookAdditionalContext"]
                        .as_array()
                        .is_some_and(Vec::is_empty))
        {
            self.end(at, tref, P::Done, true);
        }
        if kind == "result" {
            match text(v, "subtype") {
                "success" => self.end(at, tref, P::Done, false),
                "cancelled" | "interrupted" => self.end(at, tref, P::Interrupted, false),
                s if s.starts_with("error") => self.end(at, tref, P::Failed, false),
                _ => {}
            }
        }
    }
    fn dsh(&mut self, v: &V, at: u64) {
        if v.pointer("/surfaceOp/op") == Some(&V::String("replace".into())) {
            return;
        }
        let d = &v["data"];
        let turn = id(d, "turn");
        let tref = turn.as_deref();
        match text(v, "type") {
            "session" => {
                if v["version"] != 0 {
                    self.metadata(
                        id(v, "id"),
                        text(v, "cwd"),
                        "",
                        id(v, "parentSession").or_else(|| id(&v["parentSession"], "id")),
                        at,
                    );
                }
            }
            "session/title" => self.metadata(None, "", text(d, "title"), None, at),
            "model/selection" => {
                if at >= self.session.updated_epoch_sec
                    && tref.is_none_or(|t| self.session.turn_id.as_deref() == Some(t))
                {
                    self.model(text(d, "model"), text(d, "reasoningEffort"));
                }
            }
            "user/message" => {
                if d["source"]["kind"] == "user" && self.accepts(tref, at) {
                    self.questions.clear();
                    self.approvals.clear();
                    self.work(at, tref, P::Thinking, "思考中");
                }
            }
            "turn/start" => self.start(turn.clone(), at),
            "step/start" => self.work(at, tref, P::Thinking, "思考中"),
            "turn/end" => match text(&d["reason"], "kind") {
                "completed" => self.end(at, tref, P::Done, false),
                "error" => self.end(at, tref, P::Failed, false),
                "aborted" | "interrupted" => self.end(at, tref, P::Interrupted, false),
                _ => {}
            },
            "approval/asked" => {
                if self.accepts(tref, at) {
                    if self.approvals.len() >= 64 {
                        self.discontinuity();
                    }
                    self.approvals
                        .insert(id(d, "id").unwrap_or("approval".into()));
                    self.work(at, tref, P::Approval, "需要你在原会话确认");
                }
            }
            "approval/decided" => {
                if matches!(text(d, "outcome"), "allowed-once" | "rejected")
                    && self.accepts(tref, at)
                {
                    if let Some(id) = id(d, "id") {
                        self.approvals.remove(&id);
                    }
                    self.work(at, tref, P::Thinking, "思考中");
                }
            }
            "tool/call" => self.tool_start(at, tref, id(d, "callId"), text(d, "name")),
            "tool/result" => self.tool_end(
                at,
                tref,
                id(&d["message"], "toolCallId"),
                d["message"]["isError"] == true,
                false,
            ),
            "assistant/message" => {
                if !self.accepts(tref, at) {
                    return;
                }
                self.model(text(&d["message"]["source"], "model"), "");
                self.work(at, tref, P::Replying, "输出回复");
                if let (Some(tokens), Some(seconds)) = (
                    d["usage"]["outputTokens"].as_u64(),
                    stream_seconds(&d["stream"]),
                ) {
                    if seconds > 0.0
                        && self.tools.is_empty()
                        && !self.session.phase.needs_attention()
                    {
                        self.session.output_tokens_per_sec = Some(tokens as f64 / seconds);
                        self.session.output_rate_epoch_sec = Some(at);
                    }
                }
            }
            _ => {}
        }
    }
    fn antigravity(&mut self, v: &V, at: u64) {
        let status = text(v, "status");
        match text(v, "type") {
            "USER_INPUT" if v["source"] == "USER_EXPLICIT" => self.start(
                Some(format!(
                    "ag-{}",
                    id(v, "step_index").unwrap_or(at.to_string())
                )),
                at,
            ),
            "PLANNER_RESPONSE" => {
                if let Some(calls) = v["tool_calls"].as_array().filter(|c| !c.is_empty()) {
                    for call in calls.iter().take(16) {
                        let args = decode_args(
                            call.get("arguments")
                                .or(call.get("args"))
                                .unwrap_or(&V::Null),
                        );
                        if let Some(dir) = args.get("Cwd").or(args.get("cwd")).and_then(V::as_str) {
                            self.metadata(None, dir, "", None, at);
                        }
                        if text(call, "name") == "task_boundary" {
                            self.metadata(None, "", text(&args, "TaskName"), None, at);
                            self.work(at, None, P::Thinking, "处理当前步骤");
                        } else {
                            self.tool_start(at, None, Some("ag-step".into()), text(call, "name"));
                        }
                    }
                } else if status == "ERROR" {
                    self.end(at, None, P::Failed, false);
                } else if status == "DONE"
                    && !v["truncated_fields"]
                        .as_array()
                        .is_some_and(|a| a.iter().any(|v| v == "tool_calls"))
                {
                    if self.tools.is_empty() {
                        self.end(at, None, P::Done, true);
                    } else {
                        self.work(at, None, P::Replying, "输出回复");
                    }
                } else {
                    self.work(at, None, P::Thinking, "思考中");
                }
            }
            "GENERIC" => {
                let content = text(v, "content");
                if status == "RUNNING"
                    || content
                        .to_ascii_lowercase()
                        .contains("background task with task id:")
                {
                    self.tool_end(at, None, Some("ag-step".into()), false, false);
                    let item = ag_background_id(content).unwrap_or_else(|| {
                        format!("step-{}", id(v, "step_index").unwrap_or(at.to_string()))
                    });
                    self.tool_start(at, None, Some(format!("ag-bg:{item}")), "run_command");
                } else {
                    self.tool_end(at, None, Some("ag-step".into()), status == "ERROR", false);
                }
            }
            "ERROR_MESSAGE" => self.end(at, None, P::Failed, false),
            "SYSTEM_MESSAGE" => {
                let content = text(v, "content").to_ascii_lowercase();
                if let Some(item) = ag_background_id(&content) {
                    if ["finished", "canceled", "cancelled", "exited"]
                        .iter()
                        .any(|s| content.contains(s))
                    {
                        self.tool_end(at, None, Some(format!("ag-bg:{item}")), false, false);
                    }
                }
                self.work(at, None, P::Thinking, "思考中");
            }
            _ => {}
        }
    }
}
fn stream_seconds(v: &V) -> Option<f64> {
    let a = v.as_array()?;
    if a.len() > 256 {
        return None;
    }
    let mut first = f64::INFINITY;
    let mut last = f64::NEG_INFINITY;
    for b in a {
        if text(b, "type") == "chunk" {
            let t = b["time"].as_f64()?;
            first = first.min(t);
            last = last.max(t);
        } else if matches!(
            text(b, "type"),
            "reasoning-chunks" | "text-chunks" | "tool-call-chunks"
        ) {
            let t = b["time0"].as_f64()?;
            let dt = b["dt"].as_array()?;
            if dt.len() > 32768 {
                return None;
            }
            let mut span = 0.0;
            for d in dt {
                let n = d.as_f64()?;
                if !n.is_finite() || n < 0.0 {
                    return None;
                }
                span += n;
            }
            first = first.min(t);
            last = last.max(t + span);
        }
    }
    (first.is_finite() && last.is_finite() && first >= 0.0 && last >= first)
        .then_some((last - first) / 1000.0)
}
fn ag_background_id(content: &str) -> Option<String> {
    content
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .find(|s| {
            s.strip_prefix("task-")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(str::to_string)
}
fn decode_args(v: &V) -> V {
    if let Some(s) = v.as_str().filter(|s| s.len() <= 65536) {
        serde_json::from_str(s).unwrap_or(V::Null)
    } else if v.is_object() {
        v.clone()
    } else {
        V::Null
    }
}
fn tool_label(name: &str) -> &'static str {
    let n = name.to_ascii_lowercase();
    if n.contains("request_user_input") || n == "askuserquestion" {
        "需要你回答问题"
    } else if n.contains("test") {
        "运行测试"
    } else if n.contains("build") {
        "编译项目"
    } else if n.contains("read") || n.contains("view") {
        "查看文件"
    } else if n.contains("search") || n.contains("grep") || n.contains("find") {
        "查找相关内容"
    } else if n.contains("edit") || n.contains("write") || n.contains("patch") {
        "修改文件"
    } else if n.contains("command") || n.contains("exec") || n == "bash" {
        "运行命令"
    } else if n.contains("plan") {
        "处理当前步骤"
    } else {
        "执行工具"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn consume(r: &mut AgentReducer, v: V) {
        r.consume(v.to_string().as_bytes(), 1000);
    }
    fn start(r: &mut AgentReducer) {
        consume(
            r,
            json!({"timestamp":100,"type":"event_msg","payload":{"type":"task_started","turn_id":"turn1"}}),
        );
    }
    #[test]
    fn silent_tools_never_become_done_and_bad_turn_end_is_ignored() {
        let mut r = AgentReducer::new(Provider::Codex, "fixture".into());
        start(&mut r);
        consume(
            &mut r,
            json!({"timestamp":101,"type":"response_item","payload":{"type":"function_call","call_id":"call1","name":"exec_command"}}),
        );
        assert_eq!(r.snapshot(9999, false).unwrap().phase, P::Tool);
        consume(
            &mut r,
            json!({"timestamp":102,"type":"event_msg","payload":{"type":"task_complete","turn_id":"old"}}),
        );
        assert_eq!(r.session.phase, P::Tool);
        consume(
            &mut r,
            json!({"timestamp":103,"type":"event_msg","payload":{"type":"task_complete","turn_id":"turn1"}}),
        );
        assert_eq!(r.session.phase, P::Done);
    }
    #[test]
    fn output_text_is_not_approval_or_failure() {
        let mut r = AgentReducer::new(Provider::Codex, "fixture".into());
        start(&mut r);
        consume(
            &mut r,
            json!({"timestamp":101,"type":"response_item","payload":{"type":"function_call_output","call_id":"unknown","output":"approval ERROR task_complete"}}),
        );
        assert_eq!(r.session.phase, P::Thinking);
    }
    #[test]
    fn asynchronous_question_acceptance_is_not_an_answer() {
        let mut r = AgentReducer::new(Provider::Codex, "fixture".into());
        start(&mut r);
        consume(
            &mut r,
            json!({"timestamp":101,"type":"response_item","payload":{"type":"function_call","call_id":"q","name":"request_user_input_async","arguments":{"questions":[{"question":"fixture"}]}}}),
        );
        consume(
            &mut r,
            json!({"timestamp":102,"type":"response_item","payload":{"type":"function_call_output","call_id":"q","output":"{\"accepted\":true}"}}),
        );
        assert_eq!(r.session.phase, P::WaitingInput);
        consume(
            &mut r,
            json!({"timestamp":103,"type":"event_msg","payload":{"type":"user_message"}}),
        );
        assert_eq!(r.session.phase, P::Thinking);
    }
    #[test]
    fn repeated_context_cannot_reopen_a_completed_turn() {
        let mut r = AgentReducer::new(Provider::Codex, "fixture".into());
        start(&mut r);
        consume(
            &mut r,
            json!({"timestamp":101,"type":"event_msg","payload":{"type":"task_complete","turn_id":"turn1"}}),
        );
        consume(
            &mut r,
            json!({"timestamp":102,"type":"turn_context","payload":{"turn_id":"turn1","model":"gpt-test","effort":"high"}}),
        );
        assert_eq!(r.session.phase, P::Done);
        assert_eq!(r.session.model, "gpt-test");
    }
    #[test]
    fn claude_dsh_endings_and_no_prompt_retention() {
        let mut r = AgentReducer::new(Provider::Claude, "fixture".into());
        consume(
            &mut r,
            json!({"timestamp":100,"type":"user","sessionId":"fixture","uuid":"turn1","message":{"content":"private prompt"}}),
        );
        consume(
            &mut r,
            json!({"timestamp":101,"type":"assistant","message":{"content":[{"type":"text","text":"private reply"}],"stop_reason":"end_turn","model":"claude-test"}}),
        );
        assert_eq!(r.session.phase, P::Done);
        assert!(!r.session.status_detail.contains("private"));
        let mut d = AgentReducer::new(Provider::Dsh, "fixture".into());
        consume(
            &mut d,
            json!({"time":100000,"type":"turn/start","data":{"turn":1}}),
        );
        consume(
            &mut d,
            json!({"time":101000,"type":"turn/end","data":{"turn":1,"reason":{"kind":"interrupted"}}}),
        );
        assert_eq!(d.session.phase, P::Interrupted);
        assert!(d.snapshot(1000, false).unwrap().resume_command.is_empty());
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;
    use serde_json::json;
    fn send(r: &mut AgentReducer, v: V) {
        r.consume(v.to_string().as_bytes(), 1000);
    }
    fn start(p: Provider) -> AgentReducer {
        let mut r = AgentReducer::new(p, "fixture".into());
        if p == Provider::Codex {
            send(
                &mut r,
                json!({"timestamp":100,"type":"event_msg","payload":{"type":"task_started","turn_id":"t"}}),
            );
        }
        r
    }
    #[test]
    fn stale_attach_stays_uncertain_until_new_evidence() {
        let mut r = start(Provider::Codex);
        r.attach(2000);
        assert_eq!(r.snapshot(2000, false).unwrap().phase, P::Idle);
        assert_eq!(r.snapshot(2001, false).unwrap().phase, P::Idle);
        send(
            &mut r,
            json!({"timestamp":102,"type":"response_item","payload":{"type":"function_call","call_id":"c","name":"exec_command"}}),
        );
        assert_eq!(r.snapshot(2002, false).unwrap().phase, P::Tool);
    }
    #[test]
    fn unknown_receipts_and_empty_questions_do_not_renew_activity() {
        let mut r = start(Provider::Codex);
        send(
            &mut r,
            json!({"timestamp":101,"type":"response_item","payload":{"type":"function_call_output","call_id":"missing","output":{"isError":true}}}),
        );
        assert_eq!(r.session.updated_epoch_sec, 100);
        send(
            &mut r,
            json!({"timestamp":102,"type":"response_item","payload":{"type":"function_call","call_id":"empty","name":"request_user_input_async","arguments":{"questions":[]}}}),
        );
        assert_eq!(r.session.phase, P::Thinking);
    }
    #[test]
    fn approval_survives_unrelated_tools_and_unknown_dsh_outcomes() {
        let mut r = start(Provider::Codex);
        send(
            &mut r,
            json!({"timestamp":101,"type":"response_item","payload":{"type":"function_call","call_id":"a","name":"ExitPlanMode"}}),
        );
        send(
            &mut r,
            json!({"timestamp":102,"type":"response_item","payload":{"type":"function_call","call_id":"b","name":"read_file"}}),
        );
        assert_eq!(r.session.phase, P::Approval);
        send(
            &mut r,
            json!({"timestamp":103,"type":"response_item","payload":{"type":"function_call_output","call_id":"b","output":"done"}}),
        );
        assert_eq!(r.session.phase, P::Approval);
        let mut d = start(Provider::Dsh);
        for (t, kind, data) in [
            (100000, "turn/start", json!({"turn":1})),
            (101000, "approval/asked", json!({"turn":1,"id":"a"})),
            (
                102000,
                "approval/decided",
                json!({"turn":1,"id":"a","outcome":"pending"}),
            ),
        ] {
            send(&mut d, json!({"time":t,"type":kind,"data":data}));
        }
        assert_eq!(d.session.phase, P::Approval);
    }
    #[test]
    fn synthetic_claude_messages_are_not_completion() {
        let mut r = start(Provider::Claude);
        send(
            &mut r,
            json!({"timestamp":100,"type":"user","sessionId":"fixture","uuid":"t","message":{"content":"fixture"}}),
        );
        send(
            &mut r,
            json!({"timestamp":101,"type":"assistant","message":{"model":"<synthetic>","stop_reason":"end_turn","content":[{"type":"text","text":"ERROR"}]}}),
        );
        assert_eq!(r.session.phase, P::Thinking);
    }
    #[test]
    fn ag_background_task_finishes_by_matching_identity_not_other_task() {
        let mut r = start(Provider::Antigravity);
        for v in [
            json!({"created_at":100,"type":"USER_INPUT","source":"USER_EXPLICIT","step_index":1}),
            json!({"created_at":101,"type":"PLANNER_RESPONSE","tool_calls":[{"name":"run_command"}]}),
            json!({"created_at":102,"type":"GENERIC","status":"RUNNING","content":"background task with task id: task-12"}),
            json!({"created_at":103,"type":"SYSTEM_MESSAGE","content":"task-13 finished"}),
        ] {
            send(&mut r, v);
        }
        assert_eq!(r.session.phase, P::Tool);
        send(
            &mut r,
            json!({"created_at":104,"type":"SYSTEM_MESSAGE","content":"task-12 finished"}),
        );
        assert_eq!(r.session.phase, P::Thinking);
        send(
            &mut r,
            json!({"created_at":105,"type":"PLANNER_RESPONSE","status":"DONE","tool_calls":[]}),
        );
        assert_eq!(r.session.phase, P::Done);
    }
    #[test]
    fn tool_maps_and_history_are_bounded() {
        let mut r = start(Provider::Codex);
        for i in 0..130 {
            send(
                &mut r,
                json!({"timestamp":101+i,"type":"response_item","payload":{"type":"function_call","call_id":format!("c-{i}"),"name":"read_file"}}),
            );
        }
        assert!(r.tools.len() <= 64);
        assert!(r.session.steps.len() <= 8);
    }
    #[test]
    fn accounting_and_failed_progress_receipts_cannot_reopen_endings() {
        let mut r = start(Provider::Codex);
        send(
            &mut r,
            json!({"timestamp":101,"type":"event_msg","payload":{"type":"task_complete","turn_id":"t"}}),
        );
        send(
            &mut r,
            json!({"timestamp":102,"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"output_tokens":100}}}}),
        );
        assert_eq!(r.session.phase, P::Done);
        assert_eq!(r.session.updated_epoch_sec, 101);
        assert!(r.session.output_tokens_per_sec.is_none());
    }
    #[test]
    fn streamed_rate_uses_real_chunk_timestamps_and_rejects_negative_deltas() {
        assert_eq!(
            stream_seconds(&json!([{"type":"text-chunks","time0":1000,"dt":[500,500]}])),
            Some(1.0)
        );
        assert!(stream_seconds(&json!([{"type":"text-chunks","time0":1000,"dt":[-1]}])).is_none());
    }
}
