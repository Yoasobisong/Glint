//! 1:1 BrimDeck AI Usage platform engine:
//! - DPAPI-encrypted provider API keys (`secrets`)
//! - Native WinHTTP client honoring Windows proxy & HTTPS safety (`http`)
//! - OpenRouter & manual model price table (`pricing`)
//! - Live quota fetchers (DeepSeek, GLM China/Global, OpenRouter, New API, Sub2API, Kimi API/Platform,
//!   OpenCode Go, Command Code API, MiMo API/Token Plan, plus built-in local/cached providers)
//! - Local session token log scanner (Claude, Codex, Antigravity, Cursor, DSH, Kimi, Pi, WorkBuddy, optional WSL)

pub mod http;
pub mod pricing;
pub mod secrets;
mod sessions;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use glint_core::usage::{GLINT_USAGE_CACHE_FILE, GLINT_USAGE_CACHE_ORIGIN, parse_glint_usage_cache_at, parse_iso_epoch};
use glint_core::{
    GlintConfig, ModelUsageRow, PricingTable, ProviderSnapshot, ProviderUsage, TokenEntry,
    UsageAppEntry, UsageMetric, UsageMetricKind, UsageProviderId, UsageSnapshot,
    dashboard_columns,
};

use http::http_get;

#[derive(Debug, Clone)]
pub struct ProviderTestResult {
    pub snapshot: ProviderSnapshot,
    pub seconds: f32,
    pub logs: Vec<String>,
}

fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn local_midnight_epoch() -> i64 {
    // Windows GetLocalTime gives exact local calendar date without external chrono crates.
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe { GetLocalTime() };
    let now = now_epoch();
    let elapsed_today = st.wHour as i64 * 3600 + st.wMinute as i64 * 60 + st.wSecond as i64;
    now - elapsed_today
}

pub fn local_minute_of_day() -> u16 {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe { GetLocalTime() };
    st.wHour * 60 + st.wMinute
}

fn last_seen_path() -> PathBuf {
    GlintConfig::data_dir().join(GLINT_USAGE_CACHE_FILE)
}

fn cached_reading(mut snap: ProviderSnapshot, now: i64) -> Option<ProviderSnapshot> {
    let at = snap.quota_time_epoch.or(snap.last_seen_at_epoch)?;
    if at <= 0 || at > now + 300 || now - at > 86_400 { return None; }
    snap.quota_time_epoch = Some(at);
    snap.last_seen_at_epoch = Some(at);
    snap.live_quota = false;
    snap.is_stale = true;
    Some(snap)
}

fn decode_cached_snapshots(raw: &str, now: i64) -> Vec<ProviderSnapshot> {
    parse_glint_usage_cache_at(raw, now)
}

pub fn load_cached_snapshots() -> Vec<ProviderSnapshot> {
    fs::read_to_string(last_seen_path())
        .map(|raw| decode_cached_snapshots(&raw, now_epoch())).unwrap_or_default()
}

fn encode_cached_snapshots(snaps: &[ProviderSnapshot], now: i64) -> Option<String> {
    let cutoff = now - 35 * 86_400;
    let compact: Vec<ProviderSnapshot> = snaps.iter()
        .filter(|s| !s.metrics.is_empty() || !s.entries.is_empty())
        .filter_map(|s| {
            let mut c = s.clone();
            // A successful live reading gets this round's time. A retained reading never does.
            if c.live_quota && !c.is_stale { c.quota_time_epoch = Some(now); }
            let mut c = cached_reading(c, now)?;
            c.entries.retain(|e| e.timestamp_sec >= cutoff);
            Some(c)
        }).collect();
    // Legacy bare arrays may contain imported readings. Only this independent reader writes v2.
    serde_json::to_string(&serde_json::json!({
        "version": 2, "origin": GLINT_USAGE_CACHE_ORIGIN, "snapshots": compact,
    })).ok()
}

fn save_cached_snapshots(snaps: &[ProviderSnapshot]) {
    let path = last_seen_path();
    if let Some(parent) = path.parent() { let _ = fs::create_dir_all(parent); }
    if let Some(raw) = encode_cached_snapshots(snaps, now_epoch()) {
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, raw).is_ok() { let _ = fs::rename(&tmp, &path); }
    }
}

fn newest_cached_quota(app: &UsageAppEntry, cached: &[ProviderSnapshot], now: i64) -> Option<ProviderSnapshot> {
    let cfg_key = app.configuration_key();
    cached.iter().filter(|s| s.id == app.quota_source && !s.metrics.is_empty())
        .filter(|s| if app.quota_source.is_built_in() {
            s.configurations.contains(&"local".to_string()) == app.reads_local_quota()
        } else { s.configurations.contains(&cfg_key) })
        .cloned().filter_map(|s| cached_reading(s, now))
        .max_by_key(|s| s.quota_time_epoch)
}

/// Refreshes all enabled AI Usage providers (live API quotas + local session token logs + pricing).
pub fn refresh_usage_snapshot(cfg: &GlintConfig, pricing: &PricingTable) -> UsageSnapshot {
    let english = cfg.language == "en-US";
    let now = now_epoch();
    let midnight = local_midnight_epoch();
    let cutoff_30d = midnight - 29 * 86_400;

    let cached_prev = load_cached_snapshots();

    let mut by_key: HashMap<(UsageProviderId, String), ProviderSnapshot> = HashMap::new();
    let mut visited_usage: HashSet<UsageProviderId> = HashSet::new();

    // 1. Fetch/scan every configured app's quota source & usage source
    let apps = if cfg.usage_settings.apps.is_empty() {
        glint_core::UsageSettings::default_apps()
    } else {
        cfg.usage_settings.apps.clone()
    };

    for app in apps.iter().filter(|a| a.enabled).take(glint_core::MAXIMUM_SHOWN_APPS) {
        // Quota source
        let q_key = if app.reads_local_quota() {
            "local".to_string()
        } else if app.quota_source.is_built_in() {
            String::new()
        } else {
            app.configuration_key()
        };
        let map_key = (app.quota_source, q_key.clone());
        if !by_key.contains_key(&map_key) {
            let mut snap = fetch_quota_for_app(app, &cached_prev, english, now);
            if !q_key.is_empty() && !snap.configurations.contains(&q_key) {
                snap.configurations.push(q_key.clone());
            }
            by_key.insert(map_key, snap);
        }

        // Usage statistics source (always stored on main snapshot key `(usage_source, "")`)
        if visited_usage.insert(app.usage_source) {
            let u_key = (app.usage_source, String::new());
            let snap = by_key
                .entry(u_key)
                .or_insert_with(|| ProviderSnapshot::new(app.usage_source));
            scan_local_token_entries(
                app.usage_source,
                cfg.usage_settings.include_wsl,
                cutoff_30d,
                snap,
            );
        }
    }

    let providers_v2: Vec<ProviderSnapshot> = by_key.into_values().collect();
    save_cached_snapshots(&providers_v2);

    // This function runs in the usage worker. Settings still loads prices from disk only.
    let mut pricing = pricing.clone();
    let entries: Vec<_> = providers_v2.iter().flat_map(|s| s.entries.iter()).collect();
    pricing::refresh_pricing_for_entries(&mut pricing, &entries);

    // Build legacy `UsageSnapshot.providers` from the new `dashboard_columns` so any older consumer stays intact
    let columns = dashboard_columns(&cfg.usage_settings, &providers_v2);
    let today_start = midnight;
    let week_start = midnight - 6 * 86_400;
    let mut legacy_providers = Vec::with_capacity(columns.len());
    let mut total_today_tokens = 0u64;
    let mut total_week_tokens = 0u64;
    let mut total_month_tokens = 0u64;
    let mut total_week_cost_usd = 0.0f64;

    for col in &columns {
        let today_entries: Vec<&TokenEntry> = col
            .usage
            .entries
            .iter()
            .filter(|e| e.timestamp_sec >= today_start)
            .collect();
        let week_entries: Vec<&TokenEntry> = col
            .usage
            .entries
            .iter()
            .filter(|e| e.timestamp_sec >= week_start)
            .collect();
        let month_entries: Vec<&TokenEntry> = col.usage.entries.iter().collect();

        let today_tok: u64 = today_entries.iter().map(|e| e.total()).sum();
        let week_tok: u64 = week_entries.iter().map(|e| e.total()).sum();
        let month_tok: u64 = month_entries.iter().map(|e| e.total()).sum();
        let today_cost = pricing.summarize_refs(&today_entries).amount_usd;
        let week_cost = pricing.summarize_refs(&week_entries).amount_usd;
        let month_cost = pricing.summarize_refs(&month_entries).amount_usd;

        total_today_tokens += today_tok;
        total_week_tokens += week_tok;
        total_month_tokens += month_tok;
        total_week_cost_usd += week_cost;

        let mut by_model: HashMap<&str, (u64, f64)> = HashMap::new();
        for e in &month_entries {
            let c = pricing.summarize_refs(&[*e]).amount_usd;
            let row = by_model.entry(&e.model).or_insert((0, 0.0));
            row.0 += e.total();
            row.1 += c;
        }
        let mut top_models: Vec<ModelUsageRow> = by_model
            .into_iter()
            .map(|(m, (t, c))| ModelUsageRow {
                model: m.to_string(),
                tokens: t,
                cost_usd: c,
            })
            .collect();
        top_models.sort_by(|a, b| b.tokens.cmp(&a.tokens));
        top_models.truncate(6);

        let m0 = col.quota.metrics.first();
        let m1 = col.quota.metrics.get(1);
        legacy_providers.push(ProviderUsage {
            name: col.entry.name(english),
            plan_badge: col.quota.plan.clone(),
            color: col.entry.resolved_theme_color(),
            today_tokens: today_tok,
            week_tokens: week_tok,
            month_tokens: month_tok,
            today_cost_usd: today_cost,
            week_cost_usd: week_cost,
            month_cost_usd: month_cost,
            sessions_7d: week_entries.len().min(u32::MAX as usize) as u32,
            quota_fraction: m0.and_then(|m| m.used_percent()).map(|p| (p / 100.0) as f32),
            status_label: col.quota.status_label.clone(),
            primary_label: m0.map(|m| m.label.clone()).unwrap_or_default(),
            primary_value: m0.map(|m| m.value_text()).unwrap_or_default(),
            primary_sub: m0.map(|m| m.value_suffix(english)).unwrap_or_default(),
            primary_frac: m0.and_then(|m| m.used_percent()).map(|p| (p / 100.0) as f32),
            secondary_label: m1.map(|m| m.label.clone()).unwrap_or_default(),
            secondary_value: m1.map(|m| m.value_text()).unwrap_or_default(),
            secondary_sub: m1.map(|m| m.value_suffix(english)).unwrap_or_default(),
            secondary_frac: m1.and_then(|m| m.used_percent()).map(|p| (p / 100.0) as f32),
            top_models,
        });
    }

    UsageSnapshot {
        providers: legacy_providers,
        total_today_tokens,
        total_week_tokens,
        total_month_tokens,
        total_week_cost_usd,
        providers_v2,
        first_read_ended: true,
        syncing: false,
        sync_cycle_start: None,
        sync_interval_sec: 0,
        pricing: pricing.clone(),
    }
}

/// Runs an immediate connection test for Settings › 配额与统计 › "测试连接".
pub fn test_provider_connection(entry: &UsageAppEntry, english: bool) -> ProviderTestResult {
    let t0 = Instant::now();
    let now = now_epoch();
    let snap = fetch_quota_for_app(entry, &[], english, now);
    let secs = t0.elapsed().as_secs_f32();
    let mut logs = Vec::new();
    for m in &snap.metrics {
        logs.push(format!(
            "{}: {} {}",
            glint_core::format_quota_label(m, english),
            m.value_text(),
            m.value_suffix(english)
        ));
    }
    ProviderTestResult {
        snapshot: snap,
        seconds: secs,
        logs,
    }
}

fn fetch_quota_for_app(
    app: &UsageAppEntry,
    cached_prev: &[ProviderSnapshot],
    english: bool,
    now: i64,
) -> ProviderSnapshot {
    if !app.quota_source.is_built_in() {
        let live = fetch_manual_provider(app, english, now);
        if live.live_quota && !live.metrics.is_empty() {
            return live;
        }
        // Keep last successful cached metrics on failure, carrying the new failure status!
        if let Some(mut keep) = newest_cached_quota(app, cached_prev, now) {
            keep.status_label = live.status_label;
            keep.status = live.status;
            return keep;
        }
        return live;
    }

    // Read each app directly. Only a previous reading made by Glint itself can be retained.
    let mut snap = failed_snap(app.quota_source,
        if english { "Not connected" } else { "未读取到配额" },
        if english { "Sign in to the local app and refresh" } else { "请确认本机应用已登录或已运行" });
    match app.quota_source {
        UsageProviderId::Dsh => {
            snap = fetch_dsh_local_quota(english, now);
            if snap.live_quota { return snap; }
        }
        UsageProviderId::Claude => {
            snap = fetch_claude_quota(app.reads_local_quota(), english, now);
            if !snap.metrics.is_empty() { return snap; }
        }
        UsageProviderId::Cursor => {
            snap = fetch_cursor_quota(english, now);
            if snap.live_quota { return snap; }
        }
        UsageProviderId::Codex => {
            snap = fetch_codex_quota(english, now);
            if !snap.metrics.is_empty() { return snap; }
        }
        UsageProviderId::Antigravity => {
            snap = fetch_antigravity_daemon_quota(english, now);
            if snap.live_quota { return snap; }
        }
        _ => {
            snap.status_label = if english { "Reader not implemented" } else { "实时读取尚未移植" }.into();
            snap.status = if english { "This built-in reader has not been ported yet; only a marked last reading is available" }
                else { "该内置来源的实时读取尚未移植，只能显示明确标记的上次读数" }.into();
        }
    }

    // Retain only a timestamped recent reading, never masquerading as a live result.
    if let Some(mut keep) = newest_cached_quota(app, cached_prev, now) {
        keep.status_label = snap.status_label.clone();
        keep.status = snap.status.clone();
        return keep;
    }

    snap
}

const DSH_PLATFORM: &str = "https://platform.deepseek.com";

// Only the block mappings/scalars written by DSH, matching BrimDeck's DshUsage.Yaml.
// Flattened paths retain quoted keys containing ':' or '/'; unsupported subtrees are skipped.
fn dsh_yaml_scalars(text: &str) -> BTreeMap<Vec<String>, String> {
    fn closing_quote(s: &str) -> Option<usize> {
        let quote = s.as_bytes()[0];
        let bytes = s.as_bytes();
        let mut i = 1;
        while i < bytes.len() {
            if quote == b'"' && bytes[i] == b'\\' { i += 2; continue; }
            if bytes[i] == quote {
                if quote == b'\'' && bytes.get(i + 1) == Some(&b'\'') { i += 2; continue; }
                return Some(i);
            }
            i += 1;
        }
        None
    }
    fn scalar(s: &str) -> String {
        if s.starts_with('\'') {
            return s[1..closing_quote(s).unwrap_or(s.len())].replace("''", "'");
        }
        if s.starts_with('"') {
            let inner = &s[1..closing_quote(s).unwrap_or(s.len())];
            let mut chars = inner.chars();
            let mut out = String::new();
            while let Some(c) = chars.next() {
                if c != '\\' { out.push(c); continue; }
                out.push(match chars.next() {
                    Some('n') => '\n', Some('r') => '\r', Some('t') => '\t', Some('0') => '\0',
                    Some(c) => c, None => '\\',
                });
            }
            return out;
        }
        s.split(" #").next().unwrap_or("").trim().to_string()
    }
    let mut out: BTreeMap<Vec<String>, String> = BTreeMap::new();
    let mut stack: Vec<(usize, String)> = Vec::new();
    let mut skip_below = None;
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = raw.trim_end();
        let content = line.trim_start_matches(' ');
        if content.is_empty() || content.starts_with(['#', '%']) || content.starts_with("---") { continue; }
        let indent = line.len() - content.len();
        if skip_below.is_some_and(|i| indent > i) { continue; }
        skip_below = None;
        while stack.last().is_some_and(|(i, _)| *i >= indent) { stack.pop(); }
        let end = if content.starts_with(['\'', '"']) {
            closing_quote(content).and_then(|i| (content.as_bytes().get(i + 1) == Some(&b':')).then_some(i + 1))
        } else {
            content.find(": ").or_else(|| content.ends_with(':').then_some(content.len() - 1))
        };
        let Some(end) = end.filter(|i| *i > 0 && !content.starts_with('-')) else { skip_below = Some(indent); continue; };
        let key = scalar(content[..end].trim());
        let rest = content[end + 1..].trim();
        let mut path: Vec<String> = stack.iter().map(|(_, k)| k.clone()).collect();
        path.push(key.clone());
        // A later mapping or unsupported value replaces any previous subtree with that key.
        out.retain(|p, _| !p.starts_with(&path));
        if rest.is_empty() || rest.starts_with('#') { stack.push((indent, key)); }
        else if rest.starts_with(['|', '>', '[', '{', '&', '*', '!']) { skip_below = Some(indent); }
        else { out.insert(path, scalar(rest)); }
    }
    out
}

// Credentials deliberately have no Debug/Serialize implementation and never enter a snapshot.
struct DshAccount { token: String, api_key: String }

fn parse_dsh_account(text: &str) -> Result<DshAccount, ()> {
    let yaml = dsh_yaml_scalars(text);
    let get = |path: &[&str]| yaml.get(&path.iter().map(|s| s.to_string()).collect::<Vec<_>>()).map(String::as_str).unwrap_or("");
    if get(&["version"]) != "1" { return Err(()); }
    let grant = ["records", "deepseek-account-platform/default", "payload"];
    let token = if get(&["records", "deepseek-account-platform/default", "kind"]) == "grant"
        && get(&[grant[0], grant[1], grant[2], "issuer"]).trim_end_matches('/') == DSH_PLATFORM {
        get(&[grant[0], grant[1], grant[2], "token"]).trim().to_string()
    } else { String::new() };
    let api_key = get(&["refs", "DEEPSEEK_API_KEY"]).trim().to_string();
    if token.contains(['\r', '\n', '\0']) || api_key.contains(['\r', '\n', '\0']) { return Err(()); }
    Ok(DshAccount { token, api_key })
}

// DSH amounts have up to 16 decimal places. Sum exact fixed-point values before truncating
// each wallet to cents, avoiding e.g. 8.56 becoming 8.55 through binary float rounding.
fn dsh_fixed_amount(text: &str) -> Option<i128> {
    let text = text.trim();
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((m, e)) => (m, e.parse::<i32>().ok()?), None => (text, 0),
    };
    let negative = mantissa.starts_with('-');
    let mantissa = mantissa.strip_prefix(['-', '+']).unwrap_or(mantissa);
    let (whole, fraction) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    if whole.is_empty() && fraction.is_empty() { return None; }
    let digits = format!("{whole}{fraction}");
    if !digits.bytes().all(|c| c.is_ascii_digit()) { return None; }
    let mut value = digits.parse::<i128>().ok()?;
    let scale = 16i32.checked_add(exponent)?.checked_sub(i32::try_from(fraction.len()).ok()?)?;
    if scale >= 0 { value = value.checked_mul(10i128.checked_pow(scale as u32)?)?; }
    else { value /= 10i128.checked_pow(scale.checked_neg()? as u32)?; }
    if negative { value.checked_neg() } else { Some(value) }
}

fn parse_dsh_summary(root: &serde_json::Value) -> Option<Vec<UsageMetric>> {
    if root.get("code")?.as_i64()? != 0 || root.pointer("/data/biz_code")?.as_i64()? != 0 { return None; }
    let data = root.pointer("/data/biz_data")?;
    let mut wallets: BTreeMap<String, [i128; 3]> = BTreeMap::new();
    let mut present = HashSet::new();
    for (index, name, field) in [(0, "normal_wallets", "balance"), (1, "bonus_wallets", "balance"), (2, "total_costs", "amount")] {
        let rows = data.get(name).and_then(|v| v.as_array());
        if index < 2 && rows.is_none() { return None; }
        for row in rows.into_iter().flatten() {
            let currency = row.get("currency").and_then(|v| v.as_str()).unwrap_or("");
            if currency != "CNY" && currency != "USD" { continue; }
            let value = dsh_fixed_amount(row.get(field)?.as_str()?)?;
            let sum = wallets.entry(currency.into()).or_default();
            sum[index] = sum[index].checked_add(value)?;
            present.insert((currency.to_string(), index));
        }
    }
    let mut metrics = Vec::new();
    for currency in ["CNY", "USD"] {
        let has = |i| present.contains(&(currency.to_string(), i));
        if !has(0) && !has(1) { continue; }
        let amounts = wallets.get(currency)?;
        let cents = |i: usize| amounts[i] / 100_000_000_000_000i128;
        for (id, label, kind, amount) in [
            ("total", "账户余额", UsageMetricKind::Balance, cents(0).checked_add(cents(1))?),
            ("granted", "赠送余额", UsageMetricKind::Balance, cents(1)),
            ("cost", "累计消费", UsageMetricKind::Spend, cents(2).max(0)),
        ] {
            if id == "cost" && !has(2) { continue; }
            metrics.push(UsageMetric { id: format!("{id}:{currency}"), label: label.into(), kind,
                amount: Some(amount as f64 / 100.0), currency: currency.into(), ..Default::default() });
        }
    }
    (!metrics.is_empty()).then_some(metrics)
}

fn dsh_account_response(response: &http::HttpResponse, english: bool, now: i64) -> ProviderSnapshot {
    let root = response.json();
    if response.status == 401 || root.as_ref().and_then(|r| r.get("code")).and_then(|v| v.as_i64()) == Some(40003) {
        return failed_snap(UsageProviderId::Dsh, if english { "Sign-in expired" } else { "登录已失效" },
            if english { "Sign in again in DeepSeek Harness" } else { "DeepSeek Harness 的登录已失效，请在其中重新登录" });
    }
    if response.status == 429 {
        return failed_snap(UsageProviderId::Dsh, if english { "Too many requests" } else { "请求频繁" },
            if english { "Too many requests; retrying later" } else { "请求频繁，稍后自动重试" });
    }
    if response.status != 200 {
        return failed_snap(UsageProviderId::Dsh, &format!("HTTP {}", response.status), &format!("HTTP {}", response.status));
    }
    let Some(metrics) = root.as_ref().and_then(parse_dsh_summary) else {
        return failed_snap(UsageProviderId::Dsh, if english { "Invalid response" } else { "响应格式无法识别" },
            if english { "DeepSeek did not return valid account wallets" } else { "DeepSeek 未返回有效的账户余额数据" });
    };
    let mut snap = ok_snap(UsageProviderId::Dsh, metrics, String::new(), now, english);
    snap.status = if english { "DeepSeek Harness · DeepSeek account" } else { "DeepSeek Harness · DeepSeek 账户" }.into();
    snap
}

fn fetch_dsh_local_quota(english: bool, now: i64) -> ProviderSnapshot {
    let path = local_app_home("DSH_HOME", ".dsh").join(".credentials.yaml");
    let not_connected = || failed_snap(UsageProviderId::Dsh, if english { "Not connected" } else { "未连接" },
        if english { "Sign in to DeepSeek Harness, or save a DeepSeek API key there" }
        else { "请先在 DeepSeek Harness 中登录 DeepSeek 账户，或在其中保存 DeepSeek API 密钥" });
    let raw = match fs::metadata(&path).and_then(|m| {
        if m.len() > 1024 * 1024 { return Err(std::io::Error::from(std::io::ErrorKind::InvalidData)); }
        fs::read_to_string(&path)
    }) {
        Ok(raw) => raw,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return not_connected(),
        Err(_) => return failed_snap(UsageProviderId::Dsh, if english { "Read failed" } else { "读取失败" },
            if english { "Unable to read DeepSeek Harness credentials" } else { "无法读取 DeepSeek Harness 的登录凭据" }),
    };
    let Ok(account) = parse_dsh_account(&raw) else {
        return failed_snap(UsageProviderId::Dsh, if english { "Invalid credentials" } else { "凭据格式无法识别" },
            if english { "The DeepSeek Harness credential format is not recognized" } else { "DeepSeek Harness 凭据格式无法识别" });
    };
    if account.token.is_empty() {
        if account.api_key.is_empty() { return not_connected(); }
        let mut snap = fetch_deepseek_balance(&account.api_key, english, now);
        snap.id = UsageProviderId::Dsh;
        if snap.live_quota {
            snap.status = if english { "DeepSeek Harness · DeepSeek API key" } else { "DeepSeek Harness · DeepSeek API 密钥" }.into();
        }
        return snap;
    }
    // An expired account grant is not silently replaced by an API-key account.
    match http_get(&format!("{DSH_PLATFORM}/api/v0/users/get_user_summary"),
        &[("x-dsh-auth-token", &account.token), ("Accept", "application/json")], 10_000, false) {
        Ok(response) => dsh_account_response(&response, english, now),
        Err(error) => failed_snap(UsageProviderId::Dsh, if english { "Read failed" } else { "读取失败" }, &error),
    }
}

#[cfg(test)]
mod dsh_quota_tests {
    use super::*;
    use serde_json::json;

    const CREDENTIALS: &str = "version: 1\nrefs:\n  DEEPSEEK_API_KEY: 'fixture-api-key'\nrecords:\n  deepseek-account-platform/default:\n    kind: grant\n    payload:\n      version: 1\n      token: 'fixture-account-token'\n      issuer: https://platform.deepseek.com/\n";

    #[test]
    fn reads_current_dsh_account_grant_and_saved_api_key() {
        let account = parse_dsh_account(CREDENTIALS).ok().unwrap();
        assert_eq!(account.token, "fixture-account-token");
        assert_eq!(account.api_key, "fixture-api-key");
        let api_only = parse_dsh_account("version: '1'\nrefs:\n  DEEPSEEK_API_KEY: key # comment").ok().unwrap();
        assert!(api_only.token.is_empty());
        assert_eq!(api_only.api_key, "key");
    }

    #[test]
    fn rejects_foreign_grants_unknown_versions_and_header_injection() {
        for foreign in [CREDENTIALS.replace(DSH_PLATFORM, "https://untrusted.invalid"), CREDENTIALS.replace("kind: grant", "kind: unknown")] {
            let account = parse_dsh_account(&foreign).ok().unwrap();
            assert!(account.token.is_empty());
            assert_eq!(account.api_key, "fixture-api-key");
        }
        assert!(parse_dsh_account(&CREDENTIALS.replace("version: 1", "version: 2")).is_err());
        assert!(parse_dsh_account("version: 1\nrefs:\n  DEEPSEEK_API_KEY: \"key\\r\\ninjected\"").is_err());
    }

    #[test]
    fn yaml_handles_quoted_keys_unicode_comments_and_skipped_subtrees() {
        let yaml = dsh_yaml_scalars("\u{feff}---\n# comment\nversion: \"1\" # version\n'quoted:key/路径':\n  \"token\": 'it''s # literal'\nignored: |\n  version: 9\narray:\n  - key: wrong\n    version: 8\nflow: { version: 7 }\nrefs:\n  DEEPSEEK_API_KEY: \"a\\\"b\\tc\"\n");
        assert_eq!(yaml.get(&vec!["version".into()]).map(String::as_str), Some("1"));
        assert_eq!(yaml.get(&vec!["quoted:key/路径".into(), "token".into()]).map(String::as_str), Some("it's # literal"));
        assert_eq!(yaml.get(&vec!["refs".into(), "DEEPSEEK_API_KEY".into()]).map(String::as_str), Some("a\"b\tc"));
        assert_eq!(yaml.len(), 3);
        let replaced = dsh_yaml_scalars("refs:\n  DEEPSEEK_API_KEY: old\nrefs: {}\nversion: 1");
        assert_eq!(replaced.len(), 1);
    }

    fn summary() -> serde_json::Value {
        json!({"code":0,"data":{"biz_code":0,"biz_data":{
            "normal_wallets":[{"currency":"CNY","balance":"8.56"},{"currency":"USD","balance":"1.2345678901234567"}],
            "bonus_wallets":[{"currency":"CNY","balance":"0.0199999999999999"}],
            "total_costs":[{"currency":"CNY","amount":"23.4599999999999999"}]
        }}})
    }

    #[test]
    fn account_summary_matches_wallet_cents_currency_order_and_cost() {
        let metrics = parse_dsh_summary(&summary()).unwrap();
        assert_eq!(metrics.iter().map(|m| m.id.as_str()).collect::<Vec<_>>(), vec!["total:CNY", "granted:CNY", "cost:CNY", "total:USD", "granted:USD"]);
        assert_eq!(metrics.iter().map(|m| m.amount.unwrap()).collect::<Vec<_>>(), vec![8.57, 0.01, 23.45, 1.23, 0.0]);
        assert_eq!(metrics[2].kind, UsageMetricKind::Spend);
    }

    #[test]
    fn money_is_summed_before_wallet_truncation_without_float_roundoff() {
        let mut root = summary();
        root["data"]["biz_data"]["normal_wallets"] = json!([
            {"currency":"CNY","balance":"0.0099999999999999"},
            {"currency":"CNY","balance":"0.0000000000000001"}
        ]);
        root["data"]["biz_data"]["bonus_wallets"] = json!([{ "currency":"CNY", "balance":"0.0099" }]);
        assert_eq!(parse_dsh_summary(&root).unwrap()[0].amount, Some(0.01));
        assert_eq!(dsh_fixed_amount("8.56"), Some(85_600_000_000_000_000));
        assert_eq!(dsh_fixed_amount("-1.2e-2"), Some(-120_000_000_000_000));
        for bad in ["NaN", "inf", "1e999999999", "1.2.3", "", "1e-2147483648"] { assert!(dsh_fixed_amount(bad).is_none()); }
    }

    #[test]
    fn malformed_failed_and_empty_wallets_do_not_become_live_zeroes() {
        for root in [json!({"code":0}), json!({"code":1,"data":{"biz_code":0}}),
            json!({"code":0,"data":{"biz_code":1}}),
            json!({"code":0,"data":{"biz_code":0,"biz_data":{"normal_wallets":[],"bonus_wallets":[]}}})] {
            assert!(parse_dsh_summary(&root).is_none());
        }
        let mut root = summary();
        root["data"]["biz_data"]["normal_wallets"][0]["balance"] = json!("invalid");
        assert!(parse_dsh_summary(&root).is_none());
    }

    #[test]
    fn successful_response_is_live_and_failure_never_leaks_response_body() {
        let response = |status, root: serde_json::Value| http::HttpResponse { status, body: serde_json::to_vec(&root).unwrap(), retry_after: None };
        let snap = dsh_account_response(&response(200, summary()), false, 12345);
        assert!(snap.live_quota && !snap.is_stale);
        assert_eq!(snap.quota_time_epoch, Some(12345));
        assert_eq!(snap.last_seen_at_epoch, None);
        for (code, body, label) in [(401, json!({}), "登录已失效"),
            (200, json!({"code":40003,"message":"fixture-secret"}), "登录已失效"),
            (429, json!({"message":"fixture-secret"}), "请求频繁"),
            (200, json!({"message":"fixture-secret"}), "响应格式无法识别")] {
            let snap = dsh_account_response(&response(code, body), false, 12345);
            assert!(!snap.live_quota && snap.metrics.is_empty());
            assert_eq!(snap.status_label, label);
            assert!(!snap.status.contains("fixture-secret"));
        }
    }

    #[test]
    #[ignore = "Read-only live DSH account verification; no BrimDeck cache or login refresh"]
    fn local_dsh_quota_without_brimdeck_cache() {
        let snap = fetch_dsh_local_quota(false, now_epoch());
        println!("DeepSeek Harness: live={}; stale={}; metrics={}; status={}", snap.live_quota, snap.last_seen_at_epoch.is_some(), snap.metrics.len(), snap.status_label);
        assert!(snap.live_quota && !snap.metrics.is_empty(), "{}", snap.status);
        assert!(snap.last_seen_at_epoch.is_none());
    }
}

// Local endpoint credentials deliberately have no Debug/Serialize implementation.
struct AntigravityEndpoint {
    pid: u32,
    port: u16,
    token: String,
}

fn antigravity_process(pid: u32) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_NAME_FORMAT};
    use windows::core::PWSTR;
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else { return false; };
    let mut path = vec![0u16; 32768];
    let mut size = path.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_FORMAT(0), PWSTR(path.as_mut_ptr()), &mut size) }.is_ok();
    unsafe { let _ = CloseHandle(handle); }
    if !ok { return false; }
    let path = String::from_utf16_lossy(&path[..size as usize]).to_ascii_lowercase();
    path.contains("antigravity") && Path::new(&path).file_stem().is_some_and(|n| n.to_string_lossy().contains("language_server"))
}

fn tcp_listener_owners() -> Vec<(u16, u32)> {
    use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER};
    let mut bytes = 0u32;
    unsafe { GetExtendedTcpTable(None, &mut bytes, false, 2, TCP_TABLE_OWNER_PID_LISTENER, 0); }
    if bytes < 4 || bytes > 4 * 1024 * 1024 { return Vec::new(); }
    // u32 backing storage ensures sufficient alignment for the Windows table.
    for _ in 0..3 {
        let mut buf = vec![0u32; (bytes as usize).div_ceil(4)];
        let capacity = buf.len() * 4;
        let code = unsafe { GetExtendedTcpTable(Some(buf.as_mut_ptr().cast()), &mut bytes, false, 2, TCP_TABLE_OWNER_PID_LISTENER, 0) };
        if code == 122 { if bytes > 4 * 1024 * 1024 { break; } continue; }
        if code != 0 || bytes as usize > capacity { break; }
        let count = buf[0] as usize;
        let stride = std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
        if count > (bytes as usize - 4) / stride { break; }
        return (0..count).map(|i| {
            let row = unsafe { std::ptr::read_unaligned((buf.as_ptr().cast::<u8>().add(4 + i * stride)).cast::<MIB_TCPROW_OWNER_PID>()) };
            (u16::from_be(row.dwLocalPort as u16), row.dwOwningPid)
        }).collect();
    }
    Vec::new()
}

fn parse_antigravity_endpoint(root: &serde_json::Value, owners: &[(u16, u32)], process_ok: impl Fn(u32) -> bool) -> Option<AntigravityEndpoint> {
    let pid = u32::try_from(root.get("pid")?.as_u64()?).ok().filter(|p| *p > 0)?;
    let port = u16::try_from(root.get("httpPort")?.as_u64()?).ok().filter(|p| *p > 0)?;
    if !owners.contains(&(port, pid)) || !process_ok(pid) { return None; }
    let token = root.get("csrfToken")?.as_str()?.trim();
    if token.is_empty() || token.len() > 4096 || token.contains(['\r', '\n']) { return None; }
    Some(AntigravityEndpoint { pid, port, token: token.to_string() })
}

fn read_json_bounded(path: &Path, max: u64) -> Option<serde_json::Value> {
    use std::io::Read;
    let file = fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > max { return None; }
    let mut raw = Vec::new();
    file.take(max + 1).read_to_end(&mut raw).ok()?;
    if raw.len() as u64 > max { return None; }
    serde_json::from_slice(&raw).ok()
}

fn json_text<'a>(v: &'a serde_json::Value, key: &str) -> &'a str {
    v.get(key).and_then(|v| v.as_str()).unwrap_or("").trim()
}

fn json_epoch(v: &serde_json::Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))
        .map(|t| if t > 100_000_000_000 { t / 1000 } else { t })
        .or_else(|| v.as_str().and_then(parse_iso_epoch))
}

fn parse_antigravity_metrics(root: &serde_json::Value, english: bool) -> Vec<UsageMetric> {
    let mut result = Vec::new();
    if let Some(groups) = root.pointer("/response/groups").or_else(|| root.get("groups")).and_then(|v| v.as_array()) {
        for group in groups {
            let Some(buckets) = group.get("buckets").and_then(|v| v.as_array()) else { continue; };
            for bucket in buckets {
                if bucket.get("disabled").and_then(|v| v.as_bool()) == Some(true) { continue; }
                let Some(fraction) = bucket.get("remainingFraction").and_then(|v| v.as_f64()).filter(|f| f.is_finite()) else { continue; };
                let id = json_text(bucket, "bucketId");
                let lower = id.to_ascii_lowercase();
                let window = json_text(bucket, "window").to_ascii_lowercase();
                let window = if window.is_empty() {
                    if lower.ends_with("-5h") { "5h" } else if lower.ends_with("-weekly") { "weekly" } else { "" }
                } else { &window };
                let (period, minutes) = match window {
                    "5h" => (if english { "5 hours" } else { "5 小时" }.to_string(), Some(300)),
                    "daily" | "1d" => (if english { "Daily" } else { "每日" }.to_string(), Some(1440)),
                    "weekly" | "7d" => (if english { "Weekly" } else { "每周" }.to_string(), Some(10080)),
                    _ => (if json_text(bucket, "displayName").is_empty() { id } else { json_text(bucket, "displayName") }.replace('·', " "), None),
                };
                let group_name = if lower.contains("argon") { "Argon".into() }
                    else if lower.starts_with("gemini-") { "Gemini".into() }
                    else if lower.starts_with("3p-") { "Claude".into() }
                    else { json_text(group, "displayName").replace('·', " ").trim().to_string() };
                result.push(UsageMetric {
                    id: if id.is_empty() { format!("ag:{}:{}", group_name, period) } else { id.to_string() },
                    label: if group_name.is_empty() { period } else { format!("{group_name} · {period}") },
                    kind: UsageMetricKind::Percent, percent: Some((1.0 - fraction.clamp(0.0, 1.0)) * 100.0),
                    window_minutes: minutes, reset_at_epoch: bucket.get("resetTime").and_then(json_epoch),
                    ..Default::default()
                });
            }
        }
    }
    if !result.is_empty() { return result; }
    if let Some(models) = root.pointer("/userStatus/cascadeModelConfigData/clientModelConfigs").and_then(|v| v.as_array()) {
        for model in models {
            let Some(fraction) = model.pointer("/quotaInfo/remainingFraction").and_then(|v| v.as_f64()).filter(|f| f.is_finite()) else { continue; };
            let label = json_text(model, "label");
            result.push(UsageMetric {
                id: format!("model:{label}"), label: label.into(), kind: UsageMetricKind::Percent,
                percent: Some((1.0 - fraction.clamp(0.0, 1.0)) * 100.0),
                reset_at_epoch: model.pointer("/quotaInfo/resetTime").and_then(json_epoch), ..Default::default()
            });
        }
    }
    result
}

fn antigravity_plan(root: &serde_json::Value) -> String {
    root.pointer("/userStatus/userTier/name").and_then(|v| v.as_str()).filter(|s| !s.trim().is_empty())
        .or_else(|| root.pointer("/userStatus/planStatus/planInfo/planName").and_then(|v| v.as_str()))
        .unwrap_or("").trim().to_string()
}

fn fetch_antigravity_daemon_quota(english: bool, now: i64) -> ProviderSnapshot {
    let folder = std::env::var("USERPROFILE").map(|h| PathBuf::from(h).join(".gemini/antigravity/daemon")).unwrap_or_default();
    let owners = tcp_listener_owners();
    let mut endpoints = Vec::new();
    if let Ok(files) = fs::read_dir(folder) {
        for file in files.flatten().take(128) {
            let name = file.file_name().to_string_lossy().to_string();
            if !name.starts_with("hub_") || !name.ends_with(".json") { continue; }
            if let Some(root) = read_json_bounded(&file.path(), 64 * 1024) {
                if let Some(e) = parse_antigravity_endpoint(&root, &owners, antigravity_process) { endpoints.push(e); }
            }
        }
    }
    if endpoints.is_empty() {
        return failed_snap(UsageProviderId::Antigravity, if english { "Service not ready" } else { "服务未就绪" },
            if english { "No verified Antigravity local usage service was found; open Antigravity" } else { "未检测到可核验的 Antigravity 本地用量服务，请打开 Antigravity" });
    }
    for e in endpoints {
        // Recheck before sending the local CSRF credential (stale daemon files must never receive it).
        if !antigravity_process(e.pid) || !tcp_listener_owners().contains(&(e.port, e.pid)) { continue; }
        let call = |method: &str| -> Option<serde_json::Value> {
            let url = format!("http://127.0.0.1:{}/exa.language_server_pb.LanguageServerService/{method}", e.port);
            let res = http::http_request("POST", &url, &[("Content-Type", "application/json"),
                ("x-codeium-csrf-token", &e.token), ("Connect-Protocol-Version", "1")], Some(b"{}"), 3000, false, 1024 * 1024).ok()?;
            (res.status == 200).then(|| res.json()).flatten()
        };
        let status = call("GetUserStatus");
        let summary = call("RetrieveUserQuotaSummary");
        let mut metrics = summary.as_ref().map(|v| parse_antigravity_metrics(v, english)).unwrap_or_default();
        if metrics.is_empty() { metrics = status.as_ref().map(|v| parse_antigravity_metrics(v, english)).unwrap_or_default(); }
        if metrics.is_empty() { continue; }
        let plan = status.as_ref().map(antigravity_plan).unwrap_or_default();
        let mut snap = ok_snap(UsageProviderId::Antigravity, metrics, plan, now, english);
        snap.source = if english { "Antigravity local service" } else { "Antigravity 本地服务" }.into();
        return snap;
    }
    failed_snap(UsageProviderId::Antigravity, if english { "Service unavailable" } else { "服务暂不可用" },
        if english { "Antigravity was found but returned no readable quota" } else { "检测到 Antigravity，但本地服务未返回可读取的配额" })
}

fn fetch_manual_provider(app: &UsageAppEntry, english: bool, now: i64) -> ProviderSnapshot {
    let key = secrets::read_secret(app.instance_id).unwrap_or_default();
    if app.quota_source.needs_site() && app.site.trim().is_empty() && app.quota_source != UsageProviderId::Custom {
        return failed_snap(
            app.quota_source,
            if english { "Missing site" } else { "未填写站点" },
            if english { "Enter the site address in Settings" } else { "请在设置中填写站点地址" },
        );
    }
    if key.is_empty() && app.quota_source != UsageProviderId::Custom {
        return failed_snap(
            app.quota_source,
            if english { "Missing API key" } else { "未填写密钥" },
            if english { "Enter the API key in Settings" } else { "请在设置中填写 API 密钥" },
        );
    }
    if app.quota_source.needs_site() && !app.site.is_empty() && glint_core::needs_https(&app.site, app.allow_http) {
        return failed_snap(
            app.quota_source,
            if english { "HTTPS required" } else { "需要 HTTPS" },
            if english {
                "Use HTTPS; HTTP is only for this PC unless Allow HTTP is enabled"
            } else {
                "须使用 HTTPS；HTTP 仅限本机地址（或开启“允许 HTTP”）"
            },
        );
    }

    match app.quota_source {
        UsageProviderId::DeepSeek => fetch_deepseek_balance(&key, english, now),
        UsageProviderId::GlmChina => fetch_glm_quota("https://open.bigmodel.cn", app.quota_source, &key, english, now),
        UsageProviderId::GlmGlobal => fetch_glm_quota("https://api.z.ai", app.quota_source, &key, english, now),
        UsageProviderId::OpenRouter => fetch_openrouter_quota(&key, english, now),
        UsageProviderId::NewApi => fetch_newapi_quota(&app.site, &key, app.allow_http, english, now),
        UsageProviderId::Sub2Api => fetch_sub2api_quota(&app.site, &key, app.allow_http, english, now),
        UsageProviderId::KimiPlatform => fetch_kimi_platform_balance(&key, english, now),
        UsageProviderId::KimiApi => fetch_kimi_code_api(&key, english, now),
        UsageProviderId::MiMoApi => fetch_mimo_api(&key, english, now),
        UsageProviderId::MiMoTokenPlan => fetch_mimo_token_plan(&key, english, now),
        UsageProviderId::OpenCodeGo => failed_snap(
            app.quota_source,
            if english { "Not verified" } else { "暂未连接" },
            if english { "OpenCode Go API requires active workspace key" } else { "请确认 OpenCode Console API 密钥有效" },
        ),
        UsageProviderId::CommandCodeApi => failed_snap(
            app.quota_source,
            if english { "Not verified" } else { "暂未连接" },
            if english { "Command Code API requires valid Studio key" } else { "请确认 Command Code API 密钥有效" },
        ),
        UsageProviderId::Custom => failed_snap(
            app.quota_source,
            if english { "Custom script" } else { "自定义脚本" },
            if english {
                "Custom JS script sandbox is not yet bundled in Glint"
            } else {
                "Glint 尚未内置自定义 JS 脚本沙盒，请使用内置来源"
            },
        ),
        _ => failed_snap(
            app.quota_source,
            if english { "Unsupported" } else { "未支持" },
            if english { "This source is read automatically" } else { "该来源为自动读取类型" },
        ),
    }
}

fn failed_snap(id: UsageProviderId, label: &str, detail: &str) -> ProviderSnapshot {
    let mut s = ProviderSnapshot::new(id);
    s.status_label = label.to_string();
    s.status = detail.to_string();
    s.live_quota = false;
    s
}

fn ok_snap(id: UsageProviderId, metrics: Vec<UsageMetric>, plan: String, now: i64, english: bool) -> ProviderSnapshot {
    let mut s = ProviderSnapshot::new(id);
    s.metrics = metrics;
    s.plan = plan;
    s.live_quota = true;
    s.quota_time_epoch = Some(now);
    s.status_label = if english { "Connected" } else { "已连接" }.to_string();
    s.status = s.status_label.clone();
    s
}

fn fetch_deepseek_balance(key: &str, english: bool, now: i64) -> ProviderSnapshot {
    let auth = format!("Bearer {key}");
    let res = match http_get(
        "https://api.deepseek.com/user/balance",
        &[("Authorization", &auth), ("Accept", "application/json")],
        10_000,
        false,
    ) {
        Ok(r) => r,
        Err(e) => return failed_snap(UsageProviderId::DeepSeek, if english { "Request failed" } else { "读取失败" }, &e),
    };
    if res.status == 401 {
        return failed_snap(
            UsageProviderId::DeepSeek,
            if english { "Invalid key" } else { "密钥无效" },
            if english {
                "DeepSeek rejected this API key"
            } else {
                "DeepSeek 拒绝了这个 API 密钥，请检查密钥是否正确或已被删除。"
            },
        );
    }
    if res.status != 200 {
        return failed_snap(UsageProviderId::DeepSeek, &format!("HTTP {}", res.status), &format!("HTTP {}", res.status));
    }
    let Some(body) = res.json() else {
        return failed_snap(UsageProviderId::DeepSeek, "JSON 错误", "响应内容无法解析");
    };
    let Some(infos) = body.get("balance_infos").and_then(|v| v.as_array()) else {
        return failed_snap(UsageProviderId::DeepSeek, "数据缺失", "balance_infos 缺失");
    };
    let mut metrics = Vec::new();
    for info in infos {
        let cur = info.get("currency").and_then(|v| v.as_str()).unwrap_or("");
        if cur != "CNY" && cur != "USD" {
            continue;
        }
        let parse_f = |k: &str| {
            info.get(k)
                .and_then(|v| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64()))
        };
        if let Some(total) = parse_f("total_balance") {
            metrics.push(UsageMetric {
                id: format!("total:{cur}"),
                kind: UsageMetricKind::Balance,
                label: "账户余额".to_string(),
                amount: Some(total),
                currency: cur.to_string(),
                ..Default::default()
            });
        }
        if let Some(granted) = parse_f("granted_balance") {
            metrics.push(UsageMetric {
                id: format!("granted:{cur}"),
                kind: UsageMetricKind::Balance,
                label: "赠送余额".to_string(),
                amount: Some(granted),
                currency: cur.to_string(),
                ..Default::default()
            });
        }
    }
    if metrics.is_empty() {
        return failed_snap(UsageProviderId::DeepSeek, "无余额", "接口未返回人民币或美元余额");
    }
    let mut snap = ok_snap(UsageProviderId::DeepSeek, metrics, String::new(), now, english);
    if body.get("is_available").and_then(|v| v.as_bool()) == Some(false) {
        snap.status = if english {
            "Insufficient balance; DeepSeek API unavailable"
        } else {
            "余额不足，DeepSeek API 暂时无法调用。"
        }
        .to_string();
    }
    snap
}

fn fetch_glm_quota(host: &str, id: UsageProviderId, key: &str, english: bool, now: i64) -> ProviderSnapshot {
    let url = format!("{host}/api/monitor/usage/quota/limit");
    let res = match http_get(&url, &[("Authorization", key), ("Accept", "application/json")], 10_000, false) {
        Ok(r) => r,
        Err(e) => return failed_snap(id, if english { "Request failed" } else { "读取失败" }, &e),
    };
    if res.status != 200 {
        return failed_snap(id, &format!("HTTP {}", res.status), &format!("HTTP {}", res.status));
    }
    let Some(body) = res.json() else {
        return failed_snap(id, "JSON 错误", "响应内容无法解析");
    };
    if body.get("success").and_then(|v| v.as_bool()) == Some(false) {
        let msg = body.get("msg").and_then(|v| v.as_str()).unwrap_or("套餐查询失败");
        return failed_snap(id, "查询失败", msg);
    }
    let data = body.get("data").unwrap_or(&body);
    let Some(limits) = data.get("limits").and_then(|v| v.as_array()) else {
        return failed_snap(id, "数据缺失", "data.limits 缺失");
    };
    if limits.is_empty() {
        return failed_snap(id, "不支持", "接口没有返回套餐额度，团队套餐暂不支持。");
    }
    let plan = data
        .get("level")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| {
            let mut ch = s.chars();
            match ch.next() {
                Some(first) => first.to_uppercase().collect::<String>() + ch.as_str(),
                None => String::new(),
            }
        })
        .unwrap_or_default();
    let mut metrics = Vec::new();
    for (i, limit) in limits.iter().enumerate() {
        let kind_str = limit.get("type").and_then(|v| v.as_str()).unwrap_or("").to_ascii_uppercase();
        let reset = limit
            .get("nextResetTime")
            .and_then(|v| v.as_i64())
            .filter(|&v| v > 0)
            .map(|ms| if ms > 100_000_000_000 { ms / 1000 } else { ms });
        if kind_str == "TIME_LIMIT" {
            if let Some(usage) = limit.get("usage").and_then(|v| v.as_f64()).filter(|&u| u > 0.0) {
                let current = limit.get("currentValue").and_then(|v| v.as_f64()).unwrap_or(0.0);
                metrics.push(UsageMetric {
                    id: "tools".to_string(),
                    kind: UsageMetricKind::Count,
                    label: "工具调用".to_string(),
                    used: Some(current),
                    total: Some(usage),
                    unit: "次".to_string(),
                    reset_at_epoch: reset,
                    ..Default::default()
                });
            }
            continue;
        }
        if kind_str != "TOKENS_LIMIT" && kind_str != "CREDIT_LIMIT" {
            continue;
        }
        let unit = limit.get("unit").and_then(|v| v.as_i64()).unwrap_or(0);
        let number = limit.get("number").and_then(|v| v.as_i64()).unwrap_or(0);
        let (label, window) = if unit == 3 && number > 0 {
            (format!("{number} 小时"), Some((number * 60) as i32))
        } else if unit == 6 {
            ("每周".to_string(), Some(10080))
        } else {
            ("套餐额度".to_string(), None)
        };
        let reset_at = reset.filter(|&r| window.is_none_or(|w| r <= now + w as i64 * 60));
        let mid = format!("{kind_str}:{unit}:{number}:{i}");
        if kind_str == "CREDIT_LIMIT" {
            if let (Some(total), Some(used)) = (
                limit.get("usage").and_then(|v| v.as_f64()).filter(|&u| u > 0.0),
                limit.get("currentValue").and_then(|v| v.as_f64()),
            ) {
                metrics.push(UsageMetric {
                    id: mid,
                    kind: UsageMetricKind::Count,
                    label,
                    window_minutes: window,
                    used: Some(used),
                    total: Some(total),
                    unit: "积分".to_string(),
                    reset_at_epoch: reset_at,
                    ..Default::default()
                });
                continue;
            }
        }
        if let Some(pct) = limit.get("percentage").and_then(|v| v.as_f64()) {
            metrics.push(UsageMetric {
                id: mid,
                kind: UsageMetricKind::Percent,
                label,
                window_minutes: window,
                percent: Some(pct.clamp(0.0, 100.0)),
                reset_at_epoch: reset_at,
                ..Default::default()
            });
        }
    }
    if metrics.is_empty() {
        return failed_snap(id, "无数据", "没有可识别的套餐额度");
    }
    ok_snap(id, metrics, plan, now, english)
}

fn fetch_openrouter_quota(key: &str, english: bool, now: i64) -> ProviderSnapshot {
    let auth = format!("Bearer {key}");
    let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];
    let res = match http_get("https://openrouter.ai/api/v1/key", &headers, 10_000, false) {
        Ok(r) => r,
        Err(e) => return failed_snap(UsageProviderId::OpenRouter, if english { "Request failed" } else { "读取失败" }, &e),
    };
    if res.status == 401 {
        return failed_snap(UsageProviderId::OpenRouter, "密钥无效", "OpenRouter 拒绝了这个 API 密钥");
    }
    if res.status != 200 {
        return failed_snap(UsageProviderId::OpenRouter, &format!("HTTP {}", res.status), &format!("HTTP {}", res.status));
    }
    let Some(body) = res.json() else {
        return failed_snap(UsageProviderId::OpenRouter, "JSON 错误", "响应解析失败");
    };
    let Some(data) = body.get("data") else {
        return failed_snap(UsageProviderId::OpenRouter, "数据缺失", "密钥用量字段缺失");
    };
    let mut metrics = Vec::new();
    if let Ok(cred_res) = http_get("https://openrouter.ai/api/v1/credits", &headers, 8_000, false) {
        if cred_res.status == 200 {
            if let Some(cj) = cred_res.json().and_then(|v| v.get("data").cloned()) {
                if let (Some(tc), Some(tu)) = (
                    cj.get("total_credits").and_then(|v| v.as_f64()),
                    cj.get("total_usage").and_then(|v| v.as_f64()),
                ) {
                    metrics.push(UsageMetric {
                        id: "account".into(),
                        kind: UsageMetricKind::Balance,
                        label: "账户余额".into(),
                        amount: Some(tc - tu),
                        currency: "USD".into(),
                        ..Default::default()
                    });
                }
            }
        }
    }
    if let (Some(limit), Some(rem)) = (
        data.get("limit").and_then(|v| v.as_f64()),
        data.get("limit_remaining").and_then(|v| v.as_f64()),
    ) {
        metrics.push(UsageMetric {
            id: "key".into(),
            kind: UsageMetricKind::Balance,
            label: "密钥余额".into(),
            amount: Some(rem),
            total: Some(limit),
            currency: "USD".into(),
            expires_at_epoch: data.get("expires_at").and_then(|v| v.as_str()).and_then(parse_iso_epoch),
            ..Default::default()
        });
    }
    if let Some(daily) = data.get("usage_daily").and_then(|v| v.as_f64()) {
        metrics.push(UsageMetric {
            id: "today".into(),
            kind: UsageMetricKind::Spend,
            label: "今日扣费".into(),
            amount: Some(daily.max(0.0)),
            currency: "USD".into(),
            ..Default::default()
        });
    }
    if let Some(monthly) = data.get("usage_monthly").and_then(|v| v.as_f64()) {
        metrics.push(UsageMetric {
            id: "month".into(),
            kind: UsageMetricKind::Spend,
            label: "本月扣费".into(),
            amount: Some(monthly.max(0.0)),
            currency: "USD".into(),
            ..Default::default()
        });
    }
    if metrics.is_empty() {
        return failed_snap(UsageProviderId::OpenRouter, "数据缺失", "未返回可用额度字段");
    }
    ok_snap(UsageProviderId::OpenRouter, metrics, String::new(), now, english)
}

fn fetch_newapi_quota(site: &str, key: &str, allow_http: bool, english: bool, now: i64) -> ProviderSnapshot {
    let auth = format!("Bearer {key}");
    let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];
    let mut res = http_get(&format!("{site}/api/usage/token/"), &headers, 10_000, allow_http);
    if res.as_ref().is_ok_and(|r| r.status == 404 || r.status == 301) || res.is_err() {
        res = http_get(&format!("{site}/api/usage/token"), &headers, 10_000, allow_http);
    }
    let res = match res {
        Ok(r) => r,
        Err(e) => return failed_snap(UsageProviderId::NewApi, "读取失败", &e),
    };
    if res.status == 401 {
        return failed_snap(UsageProviderId::NewApi, "密钥无效", "密钥无效或已被禁用");
    }
    let Some(body) = res.json() else {
        return failed_snap(UsageProviderId::NewApi, "无法识别", "站点返回内容无法识别");
    };
    let ok = body.get("code").and_then(|v| v.as_bool()) == Some(true)
        || body.get("success").and_then(|v| v.as_bool()) == Some(true);
    let Some(data) = body.get("data").filter(|_| ok) else {
        let msg = body.get("message").and_then(|v| v.as_str()).unwrap_or("站点返回的内容无法识别");
        return failed_snap(UsageProviderId::NewApi, "读取失败", msg);
    };
    let per_unit = 500_000.0;
    let unlimited = data.get("unlimited_quota").and_then(|v| v.as_bool()).unwrap_or(false);
    let total_used = data.get("total_used").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let total_avail = data.get("total_available").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let total_granted = data.get("total_granted").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let expires_at = data.get("expires_at").and_then(|v| v.as_i64()).filter(|&e| e > 0);
    let mut metrics = Vec::new();
    if !unlimited {
        metrics.push(UsageMetric {
            id: "key".into(),
            kind: UsageMetricKind::Balance,
            label: "密钥余额".into(),
            amount: Some(total_avail / per_unit),
            total: Some(total_granted / per_unit),
            currency: "USD".into(),
            expires_at_epoch: expires_at,
            ..Default::default()
        });
    } else {
        metrics.push(UsageMetric {
            id: "total".into(),
            kind: UsageMetricKind::Spend,
            label: "密钥累计".into(),
            amount: Some(total_used / per_unit),
            unlimited: true,
            currency: "USD".into(),
            expires_at_epoch: expires_at,
            ..Default::default()
        });
    }
    ok_snap(UsageProviderId::NewApi, metrics, String::new(), now, english)
}

fn fetch_sub2api_quota(site: &str, key: &str, allow_http: bool, english: bool, now: i64) -> ProviderSnapshot {
    let auth = format!("Bearer {key}");
    let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];
    let res = match http_get(&format!("{site}/v1/usage"), &headers, 10_000, allow_http) {
        Ok(r) => r,
        Err(e) => return failed_snap(UsageProviderId::Sub2Api, "读取失败", &e),
    };
    if res.status == 401 {
        return failed_snap(UsageProviderId::Sub2Api, "密钥无效", "密钥无效或已被禁用");
    }
    let Some(data) = res.json() else {
        return failed_snap(UsageProviderId::Sub2Api, "无法识别", "站点返回内容无法识别");
    };
    if data.get("isValid").and_then(|v| v.as_bool()) != Some(true) {
        return failed_snap(UsageProviderId::Sub2Api, "密钥无效", "密钥无效或已被禁用");
    }
    let mut metrics = Vec::new();
    if let Some(sub) = data.get("subscription") {
        for (k, label, mins) in [("daily", "每日", 1440), ("weekly", "每周", 10080), ("monthly", "每月", 43200)] {
            if let Some(obj) = sub.get(k) {
                if let (Some(u), Some(l)) = (
                    obj.get("used").and_then(|v| v.as_f64()),
                    obj.get("limit").and_then(|v| v.as_f64()).filter(|&l| l > 0.0),
                ) {
                    metrics.push(UsageMetric {
                        id: k.into(),
                        kind: UsageMetricKind::Percent,
                        label: label.into(),
                        window_minutes: Some(mins),
                        percent: Some((u / l * 100.0).clamp(0.0, 100.0)),
                        reset_at_epoch: obj.get("reset_at").and_then(|v| v.as_str()).and_then(parse_iso_epoch),
                        ..Default::default()
                    });
                }
            }
        }
    }
    if let Some(rem) = data.get("remaining").and_then(|v| v.as_f64()) {
        metrics.push(UsageMetric {
            id: "account".into(),
            kind: UsageMetricKind::Balance,
            label: "账户余额".into(),
            amount: Some(rem),
            currency: data.get("unit").and_then(|v| v.as_str()).unwrap_or("USD").to_string(),
            ..Default::default()
        });
    }
    if metrics.is_empty() {
        return failed_snap(UsageProviderId::Sub2Api, "无数据", "未返回可识别的配额");
    }
    ok_snap(UsageProviderId::Sub2Api, metrics, String::new(), now, english)
}

fn fetch_kimi_platform_balance(key: &str, english: bool, now: i64) -> ProviderSnapshot {
    let auth = format!("Bearer {key}");
    let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];
    let (res, currency) = match http_get("https://api.moonshot.cn/v1/users/me/balance", &headers, 10_000, false) {
        Ok(r) if r.status == 200 => (r, "CNY"),
        _ => match http_get("https://api.moonshot.ai/v1/users/me/balance", &headers, 10_000, false) {
            Ok(r) => (r, "USD"),
            Err(e) => return failed_snap(UsageProviderId::KimiPlatform, "读取失败", &e),
        },
    };
    if res.status == 401 {
        return failed_snap(UsageProviderId::KimiPlatform, "密钥无效", "Kimi 开放平台拒绝了这个密钥");
    }
    let Some(body) = res.json() else {
        return failed_snap(UsageProviderId::KimiPlatform, "JSON 错误", "响应无法解析");
    };
    let Some(data) = body.get("data") else {
        return failed_snap(UsageProviderId::KimiPlatform, "数据缺失", "余额字段缺失");
    };
    let avail = data.get("available_balance").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let cash = data.get("cash_balance").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let voucher = data.get("voucher_balance").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let metrics = vec![
        UsageMetric {
            id: "account".into(),
            kind: UsageMetricKind::Balance,
            label: "账户余额".into(),
            amount: Some(avail),
            currency: currency.into(),
            ..Default::default()
        },
        UsageMetric {
            id: "cash".into(),
            kind: UsageMetricKind::Balance,
            label: "现金余额".into(),
            amount: Some(cash),
            currency: currency.into(),
            ..Default::default()
        },
        UsageMetric {
            id: "voucher".into(),
            kind: UsageMetricKind::Balance,
            label: "代金券余额".into(),
            amount: Some(voucher),
            currency: currency.into(),
            ..Default::default()
        },
    ];
    ok_snap(UsageProviderId::KimiPlatform, metrics, String::new(), now, english)
}

fn fetch_kimi_code_api(key: &str, english: bool, now: i64) -> ProviderSnapshot {
    let auth = format!("Bearer {key}");
    let headers = [("Authorization", auth.as_str()), ("Accept", "application/json")];
    let res = match http_get("https://api.kimi.com/coding/v1/usages", &headers, 10_000, false) {
        Ok(r) if r.status == 200 => r,
        _ => match http_get("https://api.kimi.ai/coding/v1/usages", &headers, 10_000, false) {
            Ok(r) => r,
            Err(e) => return failed_snap(UsageProviderId::KimiApi, "读取失败", &e),
        },
    };
    if res.status == 401 {
        return failed_snap(UsageProviderId::KimiApi, "密钥无效", "Kimi Code API 拒绝了这个密钥");
    }
    let Some(body) = res.json() else {
        return failed_snap(UsageProviderId::KimiApi, "JSON 错误", "响应无法解析");
    };
    let mut metrics = Vec::new();
    if let Some(limits) = body.get("limits").and_then(|v| v.as_array()) {
        for (i, lim) in limits.iter().enumerate() {
            let win_sec = lim.get("window").and_then(|w| w.get("duration")).and_then(|v| v.as_i64()).unwrap_or(0);
            let detail = lim.get("detail").unwrap_or(lim);
            let limit_val = detail.get("limit").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let used_val = detail.get("used").and_then(|v| v.as_f64()).unwrap_or(0.0);
            if limit_val > 0.0 {
                let (label, mins) = if win_sec <= 6 * 3600 {
                    ("5 小时".to_string(), Some(300))
                } else if win_sec <= 8 * 86_400 {
                    ("每周".to_string(), Some(10080))
                } else {
                    ("每月".to_string(), Some(43200))
                };
                metrics.push(UsageMetric {
                    id: format!("kimi:{i}"),
                    kind: UsageMetricKind::Percent,
                    label,
                    window_minutes: mins,
                    percent: Some((used_val / limit_val * 100.0).clamp(0.0, 100.0)),
                    reset_at_epoch: detail.get("resetTime").and_then(|v| v.as_str()).and_then(parse_iso_epoch),
                    ..Default::default()
                });
            }
        }
    }
    if metrics.is_empty() {
        return failed_snap(UsageProviderId::KimiApi, "未订阅", "未返回 Kimi Code 套餐额度");
    }
    ok_snap(UsageProviderId::KimiApi, metrics, String::new(), now, english)
}

fn fetch_mimo_api(key: &str, english: bool, now: i64) -> ProviderSnapshot {
    let auth = format!("Bearer {key}");
    let res = match http_get(
        "https://platform.xiaomimimo.com/api/v1/user/balance",
        &[("Authorization", &auth), ("Accept", "application/json")],
        10_000,
        false,
    ) {
        Ok(r) => r,
        Err(e) => return failed_snap(UsageProviderId::MiMoApi, "读取失败", &e),
    };
    if res.status != 200 {
        return failed_snap(UsageProviderId::MiMoApi, &format!("HTTP {}", res.status), &format!("HTTP {}", res.status));
    }
    let Some(body) = res.json() else {
        return failed_snap(UsageProviderId::MiMoApi, "JSON 错误", "响应无法解析");
    };
    let data = body.get("data").unwrap_or(&body);
    let Some(bal) = data.get("balance").or_else(|| data.get("total_balance")).and_then(|v| v.as_f64()) else {
        return failed_snap(UsageProviderId::MiMoApi, "数据缺失", "余额字段缺失");
    };
    ok_snap(
        UsageProviderId::MiMoApi,
        vec![UsageMetric {
            id: "account".into(),
            kind: UsageMetricKind::Balance,
            label: "账户余额".into(),
            amount: Some(bal),
            currency: "CNY".into(),
            ..Default::default()
        }],
        String::new(),
        now,
        english,
    )
}

fn fetch_mimo_token_plan(key: &str, english: bool, now: i64) -> ProviderSnapshot {
    let auth = format!("Bearer {key}");
    for host in [
        "https://token-plan-cn.xiaomimimo.com",
        "https://token-plan-sgp.xiaomimimo.com",
        "https://token-plan-ams.xiaomimimo.com",
    ] {
        let Ok(res) = http_get(
            &format!("{host}/api/v1/quota"),
            &[("Authorization", &auth), ("Accept", "application/json")],
            8_000,
            false,
        ) else {
            continue;
        };
        if res.status != 200 {
            continue;
        }
        if let Some(body) = res.json() {
            let data = body.get("data").unwrap_or(&body);
            if let Some(pct) = data.get("usedPercent").or_else(|| data.get("percent")).and_then(|v| v.as_f64()) {
                let plan = data.get("plan").and_then(|v| v.as_str()).unwrap_or("").to_string();
                return ok_snap(
                    UsageProviderId::MiMoTokenPlan,
                    vec![UsageMetric {
                        id: "credits".into(),
                        kind: UsageMetricKind::Percent,
                        label: "Credits 额度".into(),
                        percent: Some(pct.clamp(0.0, 100.0)),
                        ..Default::default()
                    }],
                    plan,
                    now,
                    english,
                );
            }
        }
    }
    failed_snap(
        UsageProviderId::MiMoTokenPlan,
        if english { "Invalid key" } else { "读取失败" },
        if english { "Could not read Token Plan quota from Xiaomi MiMo clusters" } else { "未能从小米 MiMo 集群读取 Token Plan 额度" },
    )
}

// ---------------------------------------------------------------------------
// Local Token Usage Log Scanner (Claude, Codex, Antigravity, Cursor, DSH, Pi, WorkBuddy, WSL)
// ---------------------------------------------------------------------------

fn scan_local_token_entries(
    id: UsageProviderId,
    include_wsl: bool,
    cutoff_epoch: i64,
    snap: &mut ProviderSnapshot,
) {
    let Ok(home_str) = std::env::var("USERPROFILE") else {
        return;
    };
    let home = Path::new(&home_str);
    let mut entries: Vec<TokenEntry> = Vec::new();
    let mut found_dir = false;
    let mut complete = true;

    match id {
        UsageProviderId::Claude => {
            let dir = local_app_home("CLAUDE_CONFIG_DIR", ".claude").join("projects");
            if dir.is_dir() {
                found_dir = true;
                complete &= scan_jsonl_tree(&dir, "claude", cutoff_epoch, 3, &mut entries);
            }
            if include_wsl {
                let (found, ok) = scan_wsl_roots(".claude/projects", "claude-wsl", cutoff_epoch, 3, &mut entries); found_dir |= found; complete &= ok;
            }
        }
        UsageProviderId::Codex => {
            let codex_home = local_app_home("CODEX_HOME", ".codex");
            let dir = codex_home.join("sessions");
            if dir.is_dir() {
                found_dir = true;
                complete &= scan_jsonl_tree(&dir, "codex", cutoff_epoch, 4, &mut entries);
            }
            let archived = codex_home.join("archived_sessions");
            if archived.is_dir() { found_dir = true; complete &= scan_jsonl_tree(&archived, "codex-archive", cutoff_epoch, 4, &mut entries); }
            if include_wsl {
                let (found, ok) = scan_wsl_roots(".codex/sessions", "codex-wsl", cutoff_epoch, 4, &mut entries); found_dir |= found; complete &= ok;
            }
        }
        UsageProviderId::Cursor => {
            match scan_cursor_account_entries(cutoff_epoch) {
                Ok((local, complete)) => {
                    entries = local; found_dir = true; snap.usage_complete = complete;
                    if !complete { snap.usage_note = "Cursor 账户明细正在分批读取，当前统计可能不完整".into(); }
                }
                Err(_) => { snap.usage_complete = false; snap.usage_note = "Cursor 账户用量明细暂时无法读取".into(); }
            }
        }
        UsageProviderId::Antigravity => {
            let (found, complete, local) = scan_antigravity_databases(home, cutoff_epoch);
            found_dir = found; entries = local; snap.usage_complete = complete;
            if !complete { snap.usage_note = "部分 Antigravity 本机会话暂时无法读取".into(); }
        }
        UsageProviderId::Pi => {
            let dir = std::env::var("PI_CODING_AGENT_SESSION_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|_| home.join(".pi").join("agent").join("sessions"));
            if dir.is_dir() {
                found_dir = true;
                complete &= scan_jsonl_tree(&dir, "pi", cutoff_epoch, 3, &mut entries);
            }
        }
        UsageProviderId::WorkBuddy => {
            let dir = home.join(".workbuddy").join("projects");
            if dir.is_dir() {
                found_dir = true;
                complete &= scan_jsonl_tree(&dir, "wb", cutoff_epoch, 3, &mut entries);
            }
        }
        UsageProviderId::WorkBuddyAi => {
            let dir = home.join(".workbuddy-ai").join("projects");
            if dir.is_dir() {
                found_dir = true;
                complete &= scan_jsonl_tree(&dir, "wbai", cutoff_epoch, 3, &mut entries);
            }
        }
        UsageProviderId::Dsh => {
            let dir = local_app_home("DSH_HOME", ".dsh").join("sessions");
            if dir.is_dir() {
                found_dir = true;
                complete &= scan_jsonl_tree(&dir, "dsh", cutoff_epoch, 3, &mut entries);
            }
        }
        UsageProviderId::CommandCode => {
            let dir = home.join(".commandcode").join("projects");
            if dir.is_dir() {
                found_dir = true;
                complete &= scan_jsonl_tree(&dir, "cc", cutoff_epoch, 3, &mut entries);
            }
        }
        _ => {}
    }

    // Statistics come from this app's own logs/account. Never substitute another app's cache.
    snap.details.remove("usage_last_seen");

    // Deduplicate by key
    let mut dedup: BTreeMap<String, TokenEntry> = BTreeMap::new();
    for e in entries {
        if e.timestamp_sec >= cutoff_epoch && e.total() > 0 {
            if dedup.get(&e.key).is_none_or(|old| old.total() < e.total()) { dedup.insert(e.key.clone(), e); }
        }
    }
    snap.entries = dedup.into_values().collect();
    snap.usage_available = found_dir || !snap.entries.is_empty();
    snap.usage_complete &= complete;
    if !snap.usage_complete && snap.usage_note.is_empty() { snap.usage_note = "部分本机会话尚未读完，当前统计不完整，将在下次刷新重试".into(); }
}

fn scan_wsl_roots(subpath: &str, prefix: &str, cutoff_epoch: i64, depth: u8, out: &mut Vec<TokenEntry>) -> (bool, bool) {
    let wsl_root = Path::new(r"\\wsl.localhost");
    let Ok(distros) = fs::read_dir(wsl_root) else {
        return (false, true);
    };
    let mut found = false;
    let mut complete = true;
    for distro in distros.flatten() {
        let name = distro.file_name().to_string_lossy().to_ascii_lowercase();
        if name.starts_with("docker-desktop") || name.starts_with("rancher-desktop") {
            continue;
        }
        let base = distro.path();
        let root_candidate = base.join("root").join(subpath);
        if root_candidate.is_dir() {
            found = true;
            complete &= scan_jsonl_tree(&root_candidate, prefix, cutoff_epoch, depth, out);
        }
        if let Ok(homes) = fs::read_dir(base.join("home")) {
            for user in homes.flatten() {
                let candidate = user.path().join(subpath);
                if candidate.is_dir() {
                    found = true;
                    complete &= scan_jsonl_tree(&candidate, prefix, cutoff_epoch, depth, out);
                }
            }
        }
    }
    (found, complete)
}

fn scan_jsonl_tree(dir: &Path, prefix: &str, cutoff: i64, _depth: u8, out: &mut Vec<TokenEntry>) -> bool {
    let provider = if prefix.starts_with("codex") { UsageProviderId::Codex }
        else if prefix.starts_with("claude") { UsageProviderId::Claude }
        else if prefix == "dsh" { UsageProviderId::Dsh }
        else { UsageProviderId::CommandCode };
    let canonical = if prefix.starts_with("codex") { "codex" } else if prefix.starts_with("claude") { "claude" } else { prefix };
    let scan = sessions::scan(dir, canonical, provider, cutoff);
    out.extend(scan.entries);
    scan.found && scan.complete
}

#[cfg(test)]
mod cache_time_tests {
    use super::*;
    fn sample(at: Option<i64>) -> ProviderSnapshot {
        let mut s = ProviderSnapshot::new(UsageProviderId::Antigravity);
        s.quota_time_epoch = at;
        s.metrics.push(UsageMetric { percent: Some(93.3), ..Default::default() });
        s
    }
    #[test]
    fn retained_cache_round_trip_does_not_rejuvenate_reading() {
        let now = 1_790_000_000;
        let old = sample(Some(now - 3600));
        let saved = encode_cached_snapshots(&[old], now).unwrap();
        let loaded = decode_cached_snapshots(&saved, now + 60);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].quota_time_epoch, Some(now - 3600));
        assert_eq!(loaded[0].last_seen_at_epoch, Some(now - 3600));
        assert!(!loaded[0].live_quota);
        assert!(loaded[0].is_stale);
    }
    #[test]
    fn undated_and_expired_cache_is_unusable_and_live_save_is_timestamped() {
        let now = 1_790_000_000;
        assert!(cached_reading(sample(None), now).is_none());
        assert!(cached_reading(sample(Some(now - 86401)), now).is_none());
        let mut live = sample(None); live.live_quota = true;
        let loaded = decode_cached_snapshots(&encode_cached_snapshots(&[live], now).unwrap(), now);
        assert_eq!(loaded[0].quota_time_epoch, Some(now));
    }
    #[test]
    fn newest_cache_wins_without_losing_its_time() {
        let now = 1_790_000_000;
        let app = UsageAppEntry::new(3, UsageProviderId::Antigravity);
        let picked = newest_cached_quota(&app, &[sample(Some(now - 60)), sample(Some(now - 3600))], now).unwrap();
        assert_eq!(picked.last_seen_at_epoch, Some(now - 60));
        assert!(!picked.live_quota);
    }
    #[test]
    fn legacy_arrays_with_usable_looking_values_are_not_reimported() {
        let now = 1_790_000_000;
        let raw = serde_json::to_string(&vec![sample(Some(now - 60))]).unwrap();
        assert!(decode_cached_snapshots(&raw, now).is_empty());
        let saved = encode_cached_snapshots(&[sample(Some(now - 60))], now).unwrap();
        assert_eq!(decode_cached_snapshots(&saved, now)[0].metrics[0].percent, Some(93.3));
    }
    #[test]
    fn unavailable_reader_does_not_borrow_another_dashboard_or_fake_a_live_reading() {
        let app = UsageAppEntry::new(8, UsageProviderId::GrokBot);
        let snap = fetch_quota_for_app(&app, &[], false, 1_790_000_000);
        assert_eq!(snap.status_label, "实时读取尚未移植");
        assert!(!snap.live_quota && snap.metrics.is_empty() && snap.entries.is_empty());
    }
    #[test]
    fn runtime_usage_and_pricing_have_no_dashboard_file_imports() {
        for source in [include_str!("mod.rs"), include_str!("pricing.rs"),
            include_str!("../../../glint-core/src/usage.rs")] {
            for forbidden in [concat!("join(\"Brim", "Deck\")"), concat!("load_", "brimdeck_"),
                concat!("merge_", "brimdeck_")] {
                assert!(!source.contains(forbidden), "Unexpected external dashboard import: {forbidden}");
            }
        }
    }
    #[test]
    #[ignore = "Live native DSH/Antigravity refresh; writes only Glint's new v2 reading/price caches"]
    fn native_refresh_populates_only_own_cache_and_real_prices() {
        let mut cfg = GlintConfig::default();
        cfg.usage_settings.apps = vec![UsageAppEntry::new(1, UsageProviderId::Antigravity),
            UsageAppEntry::new(2, UsageProviderId::Dsh)];
        let snapshot = refresh_usage_snapshot(&cfg, &pricing::load_pricing_table());
        for id in [UsageProviderId::Antigravity, UsageProviderId::Dsh] {
            let provider = snapshot.providers_v2.iter().find(|s| s.id == id).unwrap();
            assert!(provider.live_quota && provider.last_seen_at_epoch.is_none(), "{}", provider.status);
            println!("Native source: {}; live={}; quota_metrics={}; local_records={}",
                id.key(), provider.live_quota, provider.metrics.len(), provider.entries.len());
        }
        let raw = fs::read_to_string(last_seen_path()).unwrap();
        let cache = decode_cached_snapshots(&raw, now_epoch());
        assert!(!cache.is_empty());
        assert!(cache.iter().all(|s| !s.live_quota && s.last_seen_at_epoch.is_some()));
        let price_raw = fs::read_to_string(GlintConfig::data_dir().join("model-prices-v2.json")).unwrap();
        let price_cache: serde_json::Value = serde_json::from_str(&price_raw).unwrap();
        assert_eq!(price_cache["origin"], "glint-openrouter-v2");
        assert!(snapshot.pricing.updated_at_epoch.is_some());
        println!("Native pricing: models={}; timestamped=true", snapshot.pricing.model_count());
    }
}

#[cfg(test)]
mod antigravity_quota_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn summary_is_authoritative_and_disabled_or_missing_meters_are_not_zero() {
        let root = json!({"response":{"groups":[{"displayName":"Gemini Models","buckets":[
            {"bucketId":"gemini-5h","remainingFraction":1,"window":"5h","resetTime":"2026-11-25T14:04:23Z"},
            {"bucketId":"gemini-weekly","remainingFraction":0.3,"window":"weekly"},
            {"bucketId":"disabled","remainingFraction":0,"disabled":true},
            {"bucketId":"missing"}, {"bucketId":"bad","remainingFraction":"1"}
        ]}]},"userStatus":{"cascadeModelConfigData":{"clientModelConfigs":[{"label":"old","quotaInfo":{"remainingFraction":0.067}}]}}});
        let metrics = parse_antigravity_metrics(&root, false);
        assert_eq!(metrics.len(), 2);
        assert_eq!(metrics[0].percent, Some(0.0));
        assert_eq!(metrics[1].percent, Some(70.0));
        assert_eq!(metrics[0].window_minutes, Some(300));
        assert_eq!(metrics[0].reset_at_epoch, parse_iso_epoch("2026-11-25T14:04:23Z"));
    }
    #[test]
    fn alternate_root_unknown_group_and_model_fallback() {
        let root = json!({"groups":[{"displayName":"New · Models","buckets":[
            {"bucketId":"new-quota","remainingFraction":2,"window":"daily"},
            {"bucketId":"gemini-argon-weekly","remainingFraction":-1},
            {"bucketId":"3p-5h","remainingFraction":0.5}]}]});
        let metrics = parse_antigravity_metrics(&root, true);
        assert_eq!(metrics[0].label, "New   Models · Daily");
        assert_eq!(metrics[0].percent, Some(0.0));
        assert_eq!(metrics[1].label, "Argon · Weekly");
        assert_eq!(metrics[1].percent, Some(100.0));
        assert_eq!(metrics[2].label, "Claude · 5 hours");
        let fallback = json!({"userStatus":{"userTier":{"name":"Google AI Pro"},"cascadeModelConfigData":{"clientModelConfigs":[{"label":"Gemini","quotaInfo":{"remainingFraction":0.8}}]}}});
        assert!((parse_antigravity_metrics(&fallback,false)[0].percent.unwrap() - 20.0).abs() < 1e-6);
        assert_eq!(antigravity_plan(&fallback), "Google AI Pro");
        assert_eq!(antigravity_plan(&json!({"userStatus":{"planStatus":{"planInfo":{"planName":"Pro"}}}})), "Pro");
    }
    #[test]
    fn stale_pid_wrong_listener_and_other_app_never_get_credentials() {
        let root = json!({"pid":42,"httpPort":1234,"csrfToken":"fixture"});
        assert!(parse_antigravity_endpoint(&root, &[(1234,43)], |_|true).is_none());
        assert!(parse_antigravity_endpoint(&root, &[(1234,42)], |_|false).is_none());
        assert!(parse_antigravity_endpoint(&root, &[(1234,42)], |_|true).is_some());
        assert!(parse_antigravity_endpoint(&json!({"pid":42,"httpPort":65536,"csrfToken":"fixture"}), &[], |_|true).is_none());
    }
    #[test]
    #[ignore = "Read-only verification against the running local Antigravity service; no BrimDeck cache"]
    fn live_local_service_without_brimdeck_cache() {
        let s = fetch_antigravity_daemon_quota(false, now_epoch());
        println!("Antigravity: live={} plan={} status={}", s.live_quota,s.plan,s.status_label);
        for m in &s.metrics { println!("{}: {:.1}% used; reset={:?}",m.label,m.percent.unwrap_or(0.0),m.reset_at_epoch); }
        assert!(s.live_quota, "{}",s.status);
        assert!(s.last_seen_at_epoch.is_none());
        assert!(!s.metrics.is_empty());
    }
}

// Credentials are read from the applications' own state, never serialized or logged.
struct LocalCredential {
    token: String,
    plan: String,
    organization: String,
    source: &'static str,
}
impl Drop for LocalCredential {
    fn drop(&mut self) { unsafe { for b in self.token.as_mut_vec() { std::ptr::write_volatile(b, 0); } } }
}

struct SecretBytes(Vec<u8>);
impl Drop for SecretBytes {
    fn drop(&mut self) { for b in &mut self.0 { unsafe { std::ptr::write_volatile(b, 0); } } }
}

fn decode_base64(raw: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut acc = 0u32;
    let mut bits = 0u32;
    for b in raw.bytes() {
        if b == b'=' { break; }
        let n = match b {
            b'A'..=b'Z' => b - b'A', b'a'..=b'z' => b - b'a' + 26, b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62, b'/' | b'_' => 63, _ => return None,
        };
        acc = (acc << 6) | n as u32; bits += 6;
        if bits >= 8 { bits -= 8; out.push((acc >> bits) as u8); }
    }
    Some(out)
}

fn chromium_key(profile: &Path) -> Option<SecretBytes> {
    use windows::Win32::Security::Cryptography::{CryptUnprotectData, CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN};
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    let state = read_json_bounded(&profile.join("Local State"), 4 * 1024 * 1024)?;
    let data = decode_base64(state.pointer("/os_crypt/encrypted_key")?.as_str()?)?;
    let wrapped = data.strip_prefix(b"DPAPI")?;
    let input = CRYPT_INTEGER_BLOB { cbData: wrapped.len() as u32, pbData: wrapped.as_ptr() as *mut u8 };
    let mut output = CRYPT_INTEGER_BLOB::default();
    unsafe { CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output) }.ok()?;
    if output.pbData.is_null() { return None; }
    let key = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    unsafe {
        for i in 0..output.cbData as usize { std::ptr::write_volatile(output.pbData.add(i), 0); }
        LocalFree(HLOCAL(output.pbData.cast()));
    }
    Some(SecretBytes(key))
}

fn chromium_decrypt(key: &[u8], encoded: &str) -> Option<SecretBytes> {
    use windows::Win32::Security::Cryptography::*;
    use windows::core::PCWSTR;
    let data = decode_base64(encoded)?;
    if !data.starts_with(b"v10") || data.len() < 31 || key.len() != 32 { return None; }
    unsafe {
        let mut algorithm = BCRYPT_ALG_HANDLE::default();
        if BCryptOpenAlgorithmProvider(&mut algorithm, BCRYPT_AES_ALGORITHM, PCWSTR::null(), BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0)).is_err() { return None; }
        struct Alg(BCRYPT_ALG_HANDLE);
        impl Drop for Alg { fn drop(&mut self) { unsafe { let _ = BCryptCloseAlgorithmProvider(self.0, 0); } } }
        let _algorithm = Alg(algorithm);
        let mode: Vec<u8> = "ChainingModeGCM\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
        if BCryptSetProperty(BCRYPT_HANDLE(algorithm.0), BCRYPT_CHAINING_MODE, &mode, 0).is_err() { return None; }
        let mut hkey = BCRYPT_KEY_HANDLE::default();
        if BCryptGenerateSymmetricKey(algorithm, &mut hkey, None, key, 0).is_err() { return None; }
        struct Key(BCRYPT_KEY_HANDLE);
        impl Drop for Key { fn drop(&mut self) { unsafe { let _ = BCryptDestroyKey(self.0); } } }
        let _key = Key(hkey);
        let len = data.len() - 31;
        let auth = BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
            cbSize: std::mem::size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32, dwInfoVersion: 1,
            pbNonce: data.as_ptr().add(3) as *mut u8, cbNonce: 12,
            pbTag: data.as_ptr().add(data.len() - 16) as *mut u8, cbTag: 16,
            ..Default::default()
        };
        let mut out = SecretBytes(vec![0u8; len]);
        let mut used = 0u32;
        if BCryptDecrypt(hkey, Some(&data[15..15 + len]), Some((&auth as *const BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO).cast()), None,
            Some(&mut out.0), &mut used, BCRYPT_FLAGS(0)).is_err() { return None; }
        out.0.truncate(used as usize);
        Some(out)
    }
}

fn local_app_home(variable: &str, default: &str) -> PathBuf {
    std::env::var(variable).ok().filter(|v| !v.trim().is_empty()).map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(default))
}

fn claude_profiles() -> Vec<PathBuf> {
    let roaming = PathBuf::from(std::env::var("APPDATA").unwrap_or_default());
    let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default());
    let mut profiles = vec![roaming.join("Claude")];
    if let Ok(packages) = fs::read_dir(local.join("Packages")) {
        for p in packages.flatten() {
            let name = p.file_name().to_string_lossy().to_string();
            if name.starts_with("Claude_") || name.starts_with("AnthropicPBC.Claude_") { profiles.push(p.path().join("LocalCache/Roaming/Claude")); }
        }
    }
    if let Ok(folders) = fs::read_dir(local.join("Claude-Data")) { profiles.extend(folders.flatten().map(|f| f.path()).filter(|p| p.join("config.json").is_file())); }
    profiles.retain(|p| p.is_dir());
    profiles.sort_by_key(|p| std::cmp::Reverse(fs::metadata(p.join("config.json")).and_then(|m| m.modified()).ok()));
    profiles.dedup();
    profiles
}

fn claude_tier(tier: &str, subscription: &str) -> String {
    let tier = tier.to_ascii_lowercase();
    match subscription.to_ascii_lowercase().as_str() {
        "team" => return if tier.ends_with("claude_max_5x") { "Team Premium" } else { "Team" }.into(),
        "enterprise" => return "Enterprise".into(), _ => {},
    }
    if tier.ends_with("claude_max_20x") || tier.ends_with("claude_ultra") { return "Ultra".into(); }
    if let Some((_, multiplier)) = tier.rsplit_once("claude_max_") {
        return if multiplier == "5x" { "Max".into() } else { format!("Max {multiplier}") };
    }
    subscription.trim().to_string()
}

fn parse_claude_desktop_credentials(cache: &serde_json::Value, account: &str, now: i64) -> Vec<LocalCredential> {
    let Some(items) = cache.as_object() else { return Vec::new(); };
    let mut found = Vec::new();
    for (name, value) in items {
        if name.starts_with("acct:") && (account.is_empty() || !name.starts_with(&format!("acct:{account}|"))) { continue; }
        let Some((owner, scopes)) = name.split_once(":https://api.anthropic.com:") else { continue; };
        let scopes: Vec<_> = scopes.split_whitespace().collect();
        if !scopes.contains(&"user:profile") { continue; }
        if !value.get("expiresAt").and_then(|v| v.as_i64()).is_some_and(|e| e > now * 1000) { continue; }
        let token = json_text(value, "token");
        if token.is_empty() || token.contains(['\r','\n']) { continue; }
        let org = owner.split('|').next_back().unwrap_or(owner).split(':').nth(1).unwrap_or("");
        found.push((scopes.len(), LocalCredential { token: token.into(), plan: claude_tier(json_text(value, "rateLimitTier"),json_text(value,"subscriptionType")),
            organization: org.into(), source: "Claude desktop app" }));
    }
    found.sort_by_key(|(count,_)| *count);
    let mut seen = HashSet::new();
    found.into_iter().map(|(_,c)| c).filter(|c| seen.insert(glint_core::fnv1a_64(c.token.as_bytes()))).collect()
}

fn parse_claude_metrics(root: &serde_json::Value) -> Vec<UsageMetric> {
    let mut result: Vec<UsageMetric> = Vec::new();
    let mut add = |id: &str, label: String, percent: Option<f64>, reset: Option<i64>, minutes: Option<i32>| {
        let Some(percent) = percent.filter(|p| p.is_finite() && *p >= 0.0) else { return; };
        if result.iter().any(|m| m.label == label) { return; }
        result.push(UsageMetric { id: id.into(), label, kind: UsageMetricKind::Percent, percent: Some(percent),
            reset_at_epoch: reset, window_minutes: minutes, ..Default::default() });
    };
    for (key, label, minutes) in [("five_hour","5 小时额度",300),("seven_day","每周额度",10080)] {
        let v = &root[key];
        add(key,label.into(),v["utilization"].as_f64(),v.get("resets_at").and_then(json_epoch),Some(minutes));
    }
    if let Some(limits) = root.get("limits").and_then(|v| v.as_array()) {
        for (i,v) in limits.iter().enumerate() {
            let kind = json_text(v,"kind");
            let name = v.pointer("/scope/model/display_name").and_then(|v|v.as_str()).filter(|s|!s.trim().is_empty())
                .or_else(||v.pointer("/scope/surface/display_name").and_then(|v|v.as_str())).unwrap_or("");
            let weekly = kind == "weekly_scoped" || json_text(v,"group") == "weekly";
            let (label, minutes) = match kind {
                "session" => ("5 小时额度".into(),Some(300)), "weekly_all" => ("每周额度".into(),Some(10080)),
                _ if !name.trim().is_empty() => (format!("{}{}",name,if weekly {" 每周"} else {""}),weekly.then_some(10080)), _ => continue,
            };
            add(&format!("scope:{i}"),label,v["percent"].as_f64(),v.get("resets_at").and_then(json_epoch),minutes);
        }
    }
    for (key,name) in [("seven_day_opus","Opus 每周"),("seven_day_sonnet","Sonnet 每周")] {
        let v = &root[key]; add(key,name.into(),v["utilization"].as_f64(),v.get("resets_at").and_then(json_epoch),Some(10080));
    }
    result
}

fn claude_profile_plan(root: &serde_json::Value) -> String {
    let org = &root["organization"];
    let typ = json_text(org,"organization_type");
    if typ == "claude_enterprise" { return "Enterprise".into(); }
    if typ == "claude_team" {
        return match json_text(org,"seat_tier") {
            "team_standard"=>"Team Standard", "team_tier_1"=>"Team Premium",
            _ if json_text(org,"rate_limit_tier").ends_with("claude_max_5x")=>"Team Premium", _=>"Team"
        }.into();
    }
    let display = json_text(org,"plan_display_name");
    if !display.is_empty() { return display.into(); }
    claude_tier(json_text(org,"rate_limit_tier"),typ.strip_prefix("claude_").unwrap_or(""))
}

fn request_json(method: &str, url: &str, headers: &[(&str,&str)], body: Option<&[u8]>) -> Result<serde_json::Value,String> {
    let res = http::http_request(method,url,headers,body,6000,false,4 * 1024 * 1024)?;
    if res.status != 200 { return Err(format!("HTTP {}",res.status)); }
    res.json().ok_or_else(|| "Invalid response format".into())
}

// Only a token fingerprint and retry deadline are kept in memory; no credential goes to disk.
static CLAUDE_RETRY: std::sync::Mutex<BTreeMap<u64,(i64,u32)>> = std::sync::Mutex::new(BTreeMap::new());
fn claude_retry_at(token: &str, now: i64) -> Option<i64> {
    let retry = CLAUDE_RETRY.lock().ok()?;
    retry.get(&glint_core::fnv1a_64(token.as_bytes())).map(|(at,_)|*at).filter(|at|*at > now)
}

fn parse_claude_history(root: &serde_json::Value, now: i64) -> Option<(i64,Vec<UsageMetric>)> {
    root.get("samples")?.as_array()?.iter().filter_map(|v| {
        let t = v.get("t").and_then(json_epoch)?;
        if t > now + 300 || now - t > 86400 { return None; }
        let fh = v.pointer("/u/fh")?.as_f64()?; let sd = v.pointer("/u/sd")?.as_f64()?;
        Some((t,vec![
            UsageMetric { id:"five_hour".into(),label:"5 小时额度".into(),percent:Some(fh.clamp(0.0,100.0)),window_minutes:Some(300),..Default::default() },
            UsageMetric { id:"seven_day".into(),label:"每周额度".into(),percent:Some(sd.clamp(0.0,100.0)),window_minutes:Some(10080),..Default::default() }
        ]))
    }).max_by_key(|(t,_)|*t)
}

fn fetch_claude_quota(local_only: bool, english: bool, now: i64) -> ProviderSnapshot {
    let profiles = claude_profiles();
    if local_only {
        let latest = profiles.iter().filter_map(|p| read_json_bounded(&p.join("plan-usage-history.json"),4*1024*1024))
            .filter_map(|v| parse_claude_history(&v,now)).max_by_key(|(t,_)|*t);
        if let Some((at,metrics)) = latest {
            let mut s = ok_snap(UsageProviderId::Claude,metrics,String::new(),at,english);
            s.configurations.push("local".into()); s.live_quota = false; s.is_stale = true; s.last_seen_at_epoch = Some(at);
            s.status_label = if english {"Local record"} else {"本地记录"}.into();
            s.status = if english {"Claude desktop local usage record (not a live quota)"} else {"Claude 桌面版本地用量记录，非实时配额"}.into();
            return s;
        }
        return failed_snap(UsageProviderId::Claude,if english {"No local record"} else {"无本地记录"},if english {"No recent Claude desktop usage history"} else {"Claude 桌面版没有近期本地额度记录"});
    }
    let home = local_app_home("CLAUDE_CONFIG_DIR",".claude");
    let mut credentials = Vec::new();
    let mut read_failed = false;
    let credential_path = home.join(".credentials.json");
    if credential_path.exists() {
        if let Some(root) = read_json_bounded(&credential_path,1024*1024) {
            if let Some(oauth) = root.get("claudeAiOauth") {
                let token = json_text(oauth,"accessToken");
                if !token.is_empty() && !token.contains(['\r','\n']) {
                    let profile = home.join(".claude.json");
                    let profile = if !profile.exists() && home == PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(".claude") {
                        PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join(".claude.json")
                    } else {profile};
                    let org = read_json_bounded(&profile,1024*1024).and_then(|v|v.pointer("/oauthAccount/organizationUuid").and_then(|x|x.as_str()).map(String::from)).unwrap_or_default();
                    credentials.push(LocalCredential { token:token.into(),plan:claude_tier(json_text(oauth,"rateLimitTier"),json_text(oauth,"subscriptionType")),organization:org,source:"Claude Code" });
                }
            }
        } else { read_failed = true; }
    }
    let mut desktop = Vec::new();
    for profile in &profiles {
        let Some(config) = read_json_bounded(&profile.join("config.json"),4*1024*1024) else { continue; };
        let encoded = config.get("oauth:tokenCacheV2").or_else(||config.get("oauth:tokenCache")).and_then(|v|v.as_str()).unwrap_or("");
        if encoded.is_empty() { continue; }
        let Some(key) = chromium_key(profile) else { read_failed = true; continue; };
        let Some(plain) = chromium_decrypt(&key.0,encoded) else { read_failed = true; continue; };
        let Ok(cache) = serde_json::from_slice(&plain.0) else { read_failed = true; continue; };
        desktop = parse_claude_desktop_credentials(&cache,json_text(&config,"lastKnownAccountUuid"),now);
        if !desktop.is_empty() { break; }
    }
    let code_org = credentials.first().map(|c|c.organization.clone()).unwrap_or_default();
    desktop.sort_by_key(|c| !code_org.is_empty() && c.organization != code_org);
    credentials.extend(desktop);
    if credentials.is_empty() {
        return failed_snap(UsageProviderId::Claude,if read_failed { if english {"Read failed"} else {"读取失败"} } else {if english {"Waiting for sign-in"} else {"等待登录"}},
            if read_failed {if english {"The local Claude sign-in could not be read"} else {"无法读取本机 Claude 登录信息"}} else {if english {"Sign in to Claude Code or Claude desktop app"} else {"请先登录 Claude Code 或 Claude 桌面版"}});
    }
    let mut completed = HashSet::new();
    let mut tried = HashSet::new();
    let mut readings = Vec::new();
    let mut failure = String::new();
    for c in &credentials {
        if completed.contains(&c.organization) || !tried.insert(glint_core::fnv1a_64(c.token.as_bytes())) { continue; }
        if let Some(at) = claude_retry_at(&c.token,now) {
            failure = format!("{} {}",if english {"Rate limited; retry in"} else {"请求频繁，稍后重试："},glint_core::format_short_reset(at,now,english)); continue;
        }
        let bearer = format!("Bearer {}",c.token);
        let headers = [("Authorization",bearer.as_str()),("anthropic-beta","oauth-2025-04-20"),("Accept","application/json")];
        let result = request_claude_usage(&c.token,&headers);
        match result {
            Ok(root) => {
                let metrics = parse_claude_metrics(&root);
                if metrics.is_empty() { failure = "Invalid response format".into(); continue; }
                if let Ok(mut retry) = CLAUDE_RETRY.lock() { retry.remove(&glint_core::fnv1a_64(c.token.as_bytes())); }
                let info = request_json("GET","https://api.anthropic.com/api/oauth/profile",&headers,None).ok();
                let plan = info.as_ref().map(claude_profile_plan).filter(|p|!p.is_empty()).unwrap_or_else(||c.plan.clone());
                let org = info.as_ref().map(|v|json_text(&v["organization"],"uuid").to_string()).filter(|o|!o.is_empty()).unwrap_or_else(||c.organization.clone());
                completed.insert(c.organization.clone()); completed.insert(org);
                readings.push((plan,metrics,c.source));
            }
            Err(e) => {
                failure = e;
                // Other tokens only warrant a retry after a rejected/insufficient sign-in.
                if failure != "HTTP 401" && failure != "HTTP 403" { break; }
            }
        }
    }
    if readings.is_empty() {
        return failed_snap(UsageProviderId::Claude,if failure == "HTTP 401" || failure == "HTTP 403" {if english {"Sign-in expired"} else {"登录已失效"}} else {if english {"Retrying later"} else {"稍后重试"}},&failure);
    }
    let multi = readings.len() > 1;
    readings.sort_by_key(|(p,_,_)| p.starts_with("Team") || p == "Enterprise");
    let plans: Vec<_> = readings.iter().map(|(p,_,_)|p.clone()).collect();
    let mut metrics = Vec::new();
    for (i,(plan,list,_)) in readings.iter().enumerate() {
        for m in list {
            let mut m = m.clone();
            if multi { m.id = format!("org:{i}:{}",m.id); m.label = format!("{} · {}",if plan.is_empty(){format!("Claude {}",i+1)} else {plan.clone()},m.label); }
            metrics.push(m);
        }
    }
    let mut s = ok_snap(UsageProviderId::Claude,metrics,plans.join(" + "),now,english);
    s.source = format!("{} · {}",readings[0].2,if english {"account quota"} else {"账户配额"});
    if !failure.is_empty() { s.status = format!("{}; {}",s.status,failure); }
    s
}

#[cfg(test)]
mod claude_quota_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn scoped_meters_and_legacy_fields_never_invent_missing_zero() {
        let root = json!({"five_hour":{"utilization":12,"resets_at":"2026-11-25T18:00:00Z"},"seven_day":null,
            "limits":[{"kind":"session","percent":12},{"kind":"weekly_scoped","group":"weekly","percent":45,"scope":{"model":{"display_name":"Fable"}}}],"seven_day_opus":{"utilization":null}});
        let metrics = parse_claude_metrics(&root);
        assert_eq!(metrics.len(),2);
        assert_eq!(metrics[0].percent,Some(12.0));
        assert_eq!(metrics[1].label,"Fable 每周");
        assert_eq!(metrics[1].window_minutes,Some(10080));
    }
    #[test]
    fn desktop_tokens_are_scoped_unexpired_and_deduplicated() {
        let cache = json!({
            "acct:me|client:org:https://api.anthropic.com:user:profile":{"token":"fixture","expiresAt":2000000},
            "acct:other|client:org:https://api.anthropic.com:user:profile":{"token":"other","expiresAt":2000000},
            "client:expired:https://api.anthropic.com:user:profile":{"token":"expired","expiresAt":1},
            "client:bad:https://other.invalid:user:profile":{"token":"bad","expiresAt":2000000}});
        let found = parse_claude_desktop_credentials(&cache,"me",1000);
        assert_eq!(found.len(),1); assert_eq!(found[0].organization,"org");
    }
    #[test]
    fn plans_and_history_follow_local_app_schema() {
        assert_eq!(claude_tier("default_claude_max_20x","max"),"Ultra");
        assert_eq!(claude_tier("default_claude_max_5x","max"),"Max");
        assert_eq!(claude_profile_plan(&json!({"organization":{"organization_type":"claude_team","seat_tier":"team_tier_1"}})),"Team Premium");
        let root = json!({"samples":[{"t":990,"u":{"fh":13,"sd":24}},{"t":995,"u":{"fh":14,"sd":25}}]});
        assert_eq!(parse_claude_history(&root,1000).unwrap().0,995);
    }
    #[test]
    fn chromium_gcm_authentication_and_no_proxy_hosts() {
        assert!(chromium_decrypt(&[0;32],"bad").is_none());
        // NIST AES-256-GCM vector: authenticates both the ciphertext and its 16-byte tag.
        let vector="djEwAAAAAAAAAAAAAAAAzqdAPU1ga24HTsXTuvOdGNDRyKeZmWvwJluYtdSKuRk=";
        assert_eq!(chromium_decrypt(&[0;32],vector).unwrap().0,vec![0;16]);
        assert!(chromium_decrypt(&[1;32],vector).is_none());
        assert_eq!(decode_base64("Zml4dHVyZQ==").unwrap(),b"fixture");
    }
    #[test]
    #[ignore = "Read-only live Claude verification; no BrimDeck cache or login refresh"]
    fn live_claude_without_brimdeck_cache() {
        let s = fetch_claude_quota(false,false,now_epoch());
        println!("Claude: live={} plan={} status={}",s.live_quota,s.plan,s.status_label);
        for m in &s.metrics { println!("{}: {:?}%",m.label,m.percent); }
        assert!(s.live_quota,"{}",s.status);
    }
}

fn parse_codex_metrics(root: &serde_json::Value, now: i64, online: bool) -> Vec<UsageMetric> {
    let limits = if online { &root["rate_limit"] } else { root };
    let fields = if online { ["primary_window","secondary_window"] } else { ["primary","secondary"] };
    fields.into_iter().filter_map(|field| {
        let v = &limits[field];
        let used = v["used_percent"].as_f64().filter(|p|p.is_finite())?;
        let minutes = if online { v["limit_window_seconds"].as_i64().map(|s|s/60) } else { v["window_minutes"].as_i64() }
            .and_then(|n|i32::try_from(n).ok()).filter(|n|*n>0);
        let reset = v.get(if online {"reset_at"} else {"resets_at"}).and_then(json_epoch)
            .or_else(|| v["reset_after_seconds"].as_i64().filter(|s|*s>=0 && *s<31_536_000).map(|s|now+s));
        let label = match minutes {Some(300)=>"5 小时额度".into(),Some(10080)=>"每周额度".into(),Some(n)=>format!("{n} 分钟额度"),_=>if field.starts_with("primary"){"主要额度"}else{"次要额度"}.into()};
        Some(UsageMetric {id:field.into(),label,percent:Some(used.clamp(0.0,100.0)),window_minutes:minutes,reset_at_epoch:reset,..Default::default()})
    }).collect()
}

fn codex_session_quota(home: &Path, now: i64) -> Option<ProviderSnapshot> {
    fn files(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if depth == 0 || out.len() >= 2000 { return; }
        if let Ok(rd) = fs::read_dir(dir) {
            for e in rd.flatten().take(2000) {
                if e.path().is_dir() { files(&e.path(),depth-1,out); }
                else if e.path().extension().is_some_and(|x|x=="jsonl") { out.push(e.path()); }
            }
        }
    }
    let mut paths = Vec::new();
    files(&home.join("sessions"),5,&mut paths); files(&home.join("archived_sessions"),3,&mut paths);
    paths.sort_by_key(|p|std::cmp::Reverse(fs::metadata(p).and_then(|m|m.modified()).ok()));
    let mut latest: Option<ProviderSnapshot> = None;
    for path in paths.into_iter().take(60) {
        let Some(modified) = fs::metadata(&path).ok().and_then(|m|m.modified().ok()).and_then(|t|t.duration_since(UNIX_EPOCH).ok()).map(|d|d.as_secs() as i64) else {continue;};
        if now - modified > 86400 { continue; }
        let Ok(f) = fs::File::open(path) else {continue;};
        for line in BufReader::new(f).lines().take(16000).flatten() {
            if line.len()>2*1024*1024 || !line.contains("rate_limits") { continue; }
            let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else {continue;};
            let Some(limits) = v.pointer("/payload/rate_limits").or_else(||v.get("rate_limits")) else {continue;};
            let Some(at) = v.get("timestamp").and_then(json_epoch) else {continue;};
            if now-at>86400 || at>now+300 || latest.as_ref().and_then(|s|s.quota_time_epoch).is_some_and(|t|t>=at) {continue;}
            let metrics = parse_codex_metrics(limits,at,false);
            if metrics.is_empty() {continue;}
            let mut s = ok_snap(UsageProviderId::Codex,metrics,json_text(limits,"plan_type").into(),at,false);
            s.live_quota=false; s.is_stale=true; s.last_seen_at_epoch=Some(at); s.source="Codex local session record".into();
            latest=Some(s);
        }
    }
    latest
}

fn fetch_codex_quota(english: bool, now: i64) -> ProviderSnapshot {
    let home = local_app_home("CODEX_HOME",".codex");
    let auth_path = home.join("auth.json");
    let mut failure = if english {"Sign in to Codex first"} else {"请先登录 Codex"}.to_string();
    let mut label = if english {"Waiting for sign-in"} else {"等待登录"};
    if let Some(root) = read_json_bounded(&auth_path,1024*1024) {
        let tokens = &root["tokens"];
        let token = json_text(tokens,"access_token");
        if !token.is_empty() && !token.contains(['\r','\n']) {
            let credential = LocalCredential {token:token.into(),plan:String::new(),organization:String::new(),source:"Codex"};
            let bearer = format!("Bearer {}",credential.token);
            let mut headers = vec![("Authorization",bearer.as_str()),("Accept","application/json")];
            let account = json_text(tokens,"account_id");
            if !account.is_empty() && !account.contains(['\r','\n']) {headers.push(("ChatGPT-Account-Id",account));}
            match request_json("GET","https://chatgpt.com/backend-api/wham/usage",&headers,None) {
                Ok(v) => {
                    let metrics = parse_codex_metrics(&v,now,true);
                    if !metrics.is_empty() {
                        let mut s = ok_snap(UsageProviderId::Codex,metrics,json_text(&v,"plan_type").into(),now,english);
                        s.source=if english {"Codex account"} else {"Codex 账户"}.into(); return s;
                    }
                    failure=if english {"Account returned no readable quota"} else {"账户未返回可读取的配额"}.into();
                }
                Err(e)=>{failure=e;}
            }
            label=if failure=="HTTP 401" || failure=="HTTP 403" {if english {"Sign-in expired"} else {"登录已失效"}} else {if english {"Read failed"} else {"读取失败"}};
        }
    } else if auth_path.exists() {
        failure=if english {"The local Codex sign-in could not be read"} else {"无法读取本机 Codex 登录信息"}.into();
        label=if english {"Read failed"} else {"读取失败"};
    }
    if let Some(mut retained) = codex_session_quota(&home,now) {
        retained.status_label=label.into(); retained.status=format!("{}; {}",failure,if english {"showing last local session quota"} else {"显示本机会话中上次记录的配额"});
        return retained;
    }
    failed_snap(UsageProviderId::Codex,label,&failure)
}

#[cfg(test)]
mod codex_quota_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn online_windows_read_exact_percent_duration_and_reset() {
        let root=json!({"rate_limit":{"primary_window":{"used_percent":32,"limit_window_seconds":18000,"reset_at":1795610000},"secondary_window":{"used_percent":14,"limit_window_seconds":604800,"reset_after_seconds":3600}}});
        let metrics=parse_codex_metrics(&root,1795600000,true);
        assert_eq!(metrics.len(),2);assert_eq!(metrics[0].percent,Some(32.0));
        assert_eq!(metrics[0].window_minutes,Some(300));assert_eq!(metrics[1].window_minutes,Some(10080));
        assert_eq!(metrics[1].reset_at_epoch,Some(1795603600));
    }
    #[test]
    fn local_quota_missing_meters_do_not_become_zero() {
        let root=json!({"primary":{"used_percent":180,"window_minutes":300,"resets_at":"2026-11-25T20:00:00Z"},"secondary":{"used_percent":null}});
        let metrics=parse_codex_metrics(&root,1000,false);
        assert_eq!(metrics.len(),1);assert_eq!(metrics[0].percent,Some(100.0));
        assert_eq!(metrics[0].reset_at_epoch,parse_iso_epoch("2026-11-25T20:00:00Z"));
    }
    #[test]
    #[ignore = "Read-only live Codex verification; no BrimDeck cache or login refresh"]
    fn live_codex_without_brimdeck_cache() {
        let s=fetch_codex_quota(false,now_epoch());
        println!("Codex: live={} plan={} status={}",s.live_quota,s.plan,s.status_label);
        for m in &s.metrics {println!("{}: {:?}%",m.label,m.percent);}
        assert!(s.live_quota,"{}",s.status);
    }
}

// Windows' built-in SQLite, opened read-only (including an application's existing WAL).
#[link(name="winsqlite3")]
unsafe extern "C" {
    fn sqlite3_open_v2(path:*const std::ffi::c_char, db:*mut *mut std::ffi::c_void, flags:i32, vfs:*const std::ffi::c_char)->i32;
    fn sqlite3_prepare_v2(db:*mut std::ffi::c_void,sql:*const std::ffi::c_char,length:i32,statement:*mut *mut std::ffi::c_void,tail:*mut *const std::ffi::c_char)->i32;
    fn sqlite3_step(statement:*mut std::ffi::c_void)->i32;
    fn sqlite3_column_text(statement:*mut std::ffi::c_void,column:i32)->*const u8;
    fn sqlite3_column_bytes(statement:*mut std::ffi::c_void,column:i32)->i32;
    fn sqlite3_column_count(statement:*mut std::ffi::c_void)->i32;
    fn sqlite3_finalize(statement:*mut std::ffi::c_void)->i32;
    fn sqlite3_close(db:*mut std::ffi::c_void)->i32;
    fn sqlite3_busy_timeout(db:*mut std::ffi::c_void,ms:i32)->i32;
}
fn query_readonly_database(path:&Path,sql:&str,max_rows:usize)->Result<Vec<Vec<String>>,String> {
    if !path.is_file() {return Err("Local database not found".into());}
    let path=std::ffi::CString::new(path.to_string_lossy().as_bytes()).map_err(|_|"Invalid database path")?;
    let sql=std::ffi::CString::new(sql).map_err(|_|"Invalid query")?;
    unsafe {
        let mut db=std::ptr::null_mut();
        let opened=sqlite3_open_v2(path.as_ptr(),&mut db,1,std::ptr::null()); // SQLITE_OPEN_READONLY
        struct Db(*mut std::ffi::c_void);
        impl Drop for Db {fn drop(&mut self){if !self.0.is_null(){unsafe{sqlite3_close(self.0);}}}}
        let _db=Db(db);
        if opened!=0 {return Err("Local database could not be read".into());}
        sqlite3_busy_timeout(db,1000);
        let mut stmt=std::ptr::null_mut();
        let prepared=sqlite3_prepare_v2(db,sql.as_ptr(),-1,&mut stmt,std::ptr::null_mut());
        struct Statement(*mut std::ffi::c_void);
        impl Drop for Statement {fn drop(&mut self){if !self.0.is_null(){unsafe{sqlite3_finalize(self.0);}}}}
        let _stmt=Statement(stmt);
        if prepared!=0 {return Err("Local database schema is unavailable".into());}
        let columns=sqlite3_column_count(stmt).max(0) as usize;
        let mut rows=Vec::new();let mut bytes=0usize;
        loop {
            let step=sqlite3_step(stmt);
            if step==101 {return Ok(rows);}
            if step!=100 {return Err("Local database read failed".into());}
            if rows.len()>=max_rows {return Err("Local database row limit reached".into());}
            let mut row=Vec::new();
            for i in 0..columns {
                let text=sqlite3_column_text(stmt,i as i32);let len=sqlite3_column_bytes(stmt,i as i32).max(0) as usize;
                bytes=bytes.saturating_add(len);
                if bytes>32*1024*1024 {return Err("Local database size limit reached".into());}
                row.push(if text.is_null(){String::new()}else{String::from_utf8_lossy(std::slice::from_raw_parts(text,len)).into_owned()});
            }
            rows.push(row);
        }
    }
}

fn cursor_credential()->Result<Option<LocalCredential>,String> {
    let profile=PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("Cursor");
    let db=profile.join("User/globalStorage/state.vscdb");
    if !db.exists(){return Ok(None);}
    let rows=query_readonly_database(&db,"SELECT value FROM ItemTable WHERE key='cursorAuth/accessToken' LIMIT 1",1)?;
    let Some(raw)=rows.first().and_then(|r|r.first()) else {return Ok(None);};
    let token=if let Some(encoded)=raw.strip_prefix("cursor-safe-storage:v1:") {
        let key=chromium_key(&profile).ok_or("Cursor sign-in encryption key is unavailable")?;
        let plain=chromium_decrypt(&key.0,encoded).ok_or("Cursor sign-in could not be decrypted")?;
        std::str::from_utf8(&plain.0).map_err(|_|"Invalid Cursor sign-in")?.trim().to_string()
    }else{raw.trim().to_string()};
    if token.is_empty(){return Ok(None);}
    if token.contains(['\r','\n']){return Err("Invalid Cursor sign-in".into());}
    Ok(Some(LocalCredential{token,plan:String::new(),organization:String::new(),source:"Cursor"}))
}

fn parse_cursor_metrics(root:&serde_json::Value,unified:bool)->Vec<UsageMetric> {
    let plan=root.get("planUsage").filter(|v|v.is_object()).unwrap_or(&root["individualUsage"]["plan"]);
    let reset=root.get("billingCycleEnd").and_then(json_epoch);
    let mut result=Vec::new();
    let mut add=|id:&str,label:&str,p:Option<f64>,minutes:Option<i32>| {
        if let Some(p)=p.filter(|p|p.is_finite()) {
            result.push(UsageMetric{id:id.into(),label:label.into(),percent:Some(p.clamp(0.0,100.0)),window_minutes:minutes,reset_at_epoch:reset,..Default::default()});
        }
    };
    if unified {
        let minutes=root.get("billingCycleStart").and_then(json_epoch).zip(reset).filter(|(b,e)|e>b)
            .and_then(|(b,e)|i32::try_from((e-b)/60).ok());
        add("total",if minutes==Some(10080){"每周额度"}else{"账期额度"},plan["totalPercentUsed"].as_f64(),minutes);
        return result;
    }
    for (key,label) in [("autoPercentUsed","Cursor 模型"),("apiPercentUsed","其他模型")] {add(key,label,plan[key].as_f64(),None);}
    if result.is_empty() {
        if let Some(p)=plan["totalPercentUsed"].as_f64().filter(|p|p.is_finite()) {
            result.push(UsageMetric{id:"total".into(),label:"账期额度".into(),percent:Some(p.clamp(0.0,100.0)),reset_at_epoch:reset,..Default::default()});
        }
    }
    result
}
fn cursor_subject(token:&str)->Option<String> {
    let decoded=decode_base64(token.split('.').nth(1)?)?;
    let root:serde_json::Value=serde_json::from_slice(&decoded).ok()?;
    root["sub"].as_str().filter(|s|!s.is_empty()).map(String::from)
}
fn url_encode(raw:&str)->String {
    let mut s=String::new();
    for b in raw.bytes(){if b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_'|b'.'|b'~'){s.push(b as char);}else{s.push_str(&format!("%{b:02X}"));}}
    s
}
fn cursor_cookie(token:&str)->Option<String>{Some(format!("WorkosCursorSessionToken={}",url_encode(&format!("{}::{token}",cursor_subject(token)?))))}

fn fetch_cursor_quota(english:bool,now:i64)->ProviderSnapshot {
    let credential=match cursor_credential() {
        Ok(Some(c))=>c,
        Ok(None)=>return failed_snap(UsageProviderId::Cursor,if english{"Waiting for sign-in"}else{"等待登录"},if english{"Open Cursor and sign in"}else{"请打开 Cursor 并确认已登录"}),
        Err(e)=>return failed_snap(UsageProviderId::Cursor,if english{"Read failed"}else{"读取失败"},&e),
    };
    let bearer=format!("Bearer {}",credential.token);
    let headers=[("Authorization",bearer.as_str()),("Content-Type","application/json"),("Connect-Protocol-Version","1")];
    let sand=request_json("POST","https://api2.cursor.sh/aiserver.v1.DashboardService/GetSandUsageStatus",&headers,Some(b"{}")).ok();
    let unified=sand.as_ref().and_then(|v|v["isUnified"].as_bool()).unwrap_or(false);
    let mut plan=if unified{sand.as_ref().map(|v|json_text(v,"cursorPlanName").to_string()).unwrap_or_default()}else{String::new()};
    let mut failure=String::new();
    let mut metrics=match request_json("POST","https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage",&headers,Some(b"{}")) {
        Ok(root)=>{if !unified{plan=json_text(&root,"membershipType").into();}parse_cursor_metrics(&root,unified)}
        Err(e)=>{failure=e;Vec::new()}
    };
    let sand_metric=sand.as_ref().and_then(|v|v["usagePercent"].as_f64().filter(|p|p.is_finite()).map(|p|UsageMetric{
        id:"sand".into(),label:if unified{"每周额度"}else{"Grok Bot"}.into(),percent:Some(p.clamp(0.0,100.0)),
        window_minutes:unified.then_some(10080),reset_at_epoch:v.get("nextResetTimestampUtc").and_then(json_epoch),..Default::default()
    }));
    if unified && metrics.is_empty(){metrics.extend(sand_metric.clone());}
    if metrics.is_empty() || plan.is_empty() {
        if let Some(cookie)=cursor_cookie(&credential.token) {
            match request_json("GET","https://cursor.com/api/usage-summary",&[("Cookie",cookie.as_str()),("Accept","application/json")],None) {
                Ok(root)=>{if metrics.is_empty()&&!unified{metrics=parse_cursor_metrics(&root,false);}let p=json_text(&root,"membershipType");if !p.is_empty(){plan=p.into();}}
                Err(e)=>{failure=e;}
            }
        }
    }
    if metrics.is_empty(){return failed_snap(UsageProviderId::Cursor,if failure=="HTTP 401"||failure=="HTTP 403"{if english{"Sign-in expired"}else{"登录已失效"}}else{if english{"Read failed"}else{"读取失败"}},
        if failure.is_empty(){if english{"Account returned no readable quota"}else{"账户未返回可读取的配额"}}else{&failure});}
    if !unified{metrics.extend(sand_metric);}
    let mut s=ok_snap(UsageProviderId::Cursor,metrics,plan,now,english);
    s.source=if english{"Cursor account"}else{"Cursor 账户"}.into();
    s
}

#[cfg(test)]
mod cursor_quota_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn older_and_unified_accounts_use_distinct_meters() {
        let root=json!({"planUsage":{"autoPercentUsed":21,"apiPercentUsed":44,"totalPercentUsed":32},"billingCycleStart":1795000000,"billingCycleEnd":1795604800});
        let old=parse_cursor_metrics(&root,false);assert_eq!(old.len(),2);assert_eq!(old[0].label,"Cursor 模型");
        let unified=parse_cursor_metrics(&root,true);assert_eq!(unified.len(),1);assert_eq!(unified[0].percent,Some(32.0));
        assert_eq!(unified[0].window_minutes,Some(10080));assert_eq!(unified[0].label,"每周额度");
    }
    #[test]
    fn dashboard_fallback_and_null_quota() {
        assert_eq!(parse_cursor_metrics(&json!({"individualUsage":{"plan":{"totalPercentUsed":73}}}),false)[0].percent,Some(73.0));
        assert!(parse_cursor_metrics(&json!({"planUsage":{"autoPercentUsed":null}}),false).is_empty());
    }
    #[test]
    fn cookie_uses_encoded_subject_and_never_other_providers() {
        let token="fixture.eyJzdWIiOiJ1c2VyXzEifQ.fixture";
        assert_eq!(cursor_subject(token).as_deref(),Some("user_1"));
        assert!(cursor_cookie(token).unwrap().starts_with("WorkosCursorSessionToken=user_1%3A%3A"));
        assert!(cursor_subject("not-a-jwt").is_none());
    }
    #[test]
    #[ignore="Read-only live Cursor verification; no BrimDeck cache or login refresh"]
    fn live_cursor_without_brimdeck_cache() {
        let s=fetch_cursor_quota(false,now_epoch());println!("Cursor: live={} plan={} status={}",s.live_quota,s.plan,s.status_label);
        for m in &s.metrics{println!("{}: {:?}%",m.label,m.percent);}
        assert!(s.live_quota,"{}",s.status);
    }
}

fn retry_after_seconds(raw: &str, now: i64) -> Option<i64> {
    if let Ok(seconds) = raw.trim().parse::<i64>() {return (seconds > 0 && seconds <= 7*86400).then_some(seconds);}
    // IMF-fixdate, e.g. Wed, 25 Nov 2026 19:00:00 GMT.
    let parts:Vec<_>=raw.split_whitespace().collect();
    if parts.len()!=6 || parts[5]!="GMT" {return None;}
    let month=["Jan","Feb","Mar","Apr","May","Jun","Jul","Aug","Sep","Oct","Nov","Dec"].iter().position(|m|*m==parts[2])?+1;
    let date=format!("{}-{:02}-{:02}T{}Z",parts[3],month,parts[1].parse::<u32>().ok()?,parts[4]);
    let seconds=parse_iso_epoch(&date)?-now;
    (seconds>0 && seconds<=7*86400).then_some(seconds)
}
fn request_claude_usage(token:&str,headers:&[(&str,&str)])->Result<serde_json::Value,String> {
    let res=http::http_request("GET","https://api.anthropic.com/api/oauth/usage",headers,None,6000,false,4*1024*1024)?;
    if res.status==429 {
        let received=now_epoch();
        if let Ok(mut retry)=CLAUDE_RETRY.lock() {
            if retry.len()>64{retry.clear();}
            let state=retry.entry(glint_core::fnv1a_64(token.as_bytes())).or_insert((0,0));
            state.1=(state.1+1).min(5);
            let delay=res.retry_after.as_deref().and_then(|v|retry_after_seconds(v,received))
                .unwrap_or_else(||(120i64 << (state.1-1)).min(1800));
            state.0=received+delay;
        }
    }
    if res.status!=200{return Err(format!("HTTP {}",res.status));}
    res.json().ok_or_else(||"Invalid response format".into())
}
#[cfg(test)]
mod retry_time_tests {
    use super::*;
    #[test]
    fn accepts_server_retry_deadlines_but_rejects_unbounded_delays() {
        let now=parse_iso_epoch("2026-11-25T18:00:00Z").unwrap();
        assert_eq!(retry_after_seconds("120",now),Some(120));
        assert_eq!(retry_after_seconds("Wed, 25 Nov 2026 19:00:00 GMT",now),Some(3600));
        assert_eq!(retry_after_seconds("99999999",now),None);
        assert_eq!(retry_after_seconds("Wed, 25 Nov 2026 17:00:00 GMT",now),None);
    }
}

fn protobuf_fields(data:&[u8])->Vec<(u32,Option<u64>,&[u8])> {
    fn varint(data:&[u8],at:&mut usize)->Option<u64> {
        let mut n=0u64;
        for shift in (0..64).step_by(7) {
            let b=*data.get(*at)?;*at+=1;
            if shift==63 && b>1{return None;}
            n|=((b&127)as u64)<<shift;
            if b&128==0{return Some(n);}
        }
        None
    }
    let mut fields=Vec::new();let mut at=0usize;
    while at<data.len() {
        let Some(key)=varint(data,&mut at)else{break;};
        let field=(key>>3)as u32;if field==0{break;}
        match key&7 {
            0=>{let Some(n)=varint(data,&mut at)else{break;};fields.push((field,Some(n),&[][..]));}
            2=>{let Some(n)=varint(data,&mut at).and_then(|n|usize::try_from(n).ok())else{break;};
                let Some(end)=at.checked_add(n).filter(|e|*e<=data.len())else{break;};fields.push((field,None,&data[at..end]));at=end;}
            1|5=>{let n=if key&7==1{8}else{4};let Some(end)=at.checked_add(n).filter(|e|*e<=data.len())else{break;};at=end;}
            _=>break,
        }
    }
    fields
}
fn protobuf_message(data:&[u8],field:u32)->&[u8] {protobuf_fields(data).into_iter().find(|(n,v,_)|*n==field&&v.is_none()).map(|(_,_,d)|d).unwrap_or(&[])}
fn protobuf_number(data:&[u8],field:u32)->Option<u64> {protobuf_fields(data).into_iter().find(|(n,v,_)|*n==field&&v.is_some()).and_then(|(_,v,_)|v)}
fn hex_bytes(raw:&str)->Option<Vec<u8>> {
    if raw.len()%2!=0 || !raw.is_ascii(){return None;}
    (0..raw.len()).step_by(2).map(|i|u8::from_str_radix(&raw[i..i+2],16).ok()).collect()
}
fn antigravity_model_name(response:&str,display:&str)->(String,Option<String>) {
    let display=display.trim();
    if display.is_empty(){return(response.into(),None);}
    let mut price=(!response.is_empty()&&response!=display).then(||response.to_string());
    if display.ends_with(')') {
        if let Some((outer,inner))=display[..display.len()-1].split_once('(') {
            let outer=outer.trim();let inner=inner.trim();
            let slug=|s:&str|s.to_ascii_lowercase().split_whitespace().collect::<Vec<_>>().join("-");
            if outer.to_ascii_lowercase().starts_with("gemini "){price=Some(slug(outer));}
            else if inner.to_ascii_lowercase().starts_with("gemini "){price=Some(slug(inner));}
            else if !outer.chars().any(|c|c.is_ascii_digit()) && !inner.is_empty() && inner.chars().all(|c|c.is_ascii_alphabetic()){price=Some(inner.to_ascii_lowercase());}
        }
    }
    (display.into(),price)
}
fn parse_antigravity_token_rows(steps:&[Vec<String>],generations:&[Vec<String>],cutoff:i64)->Vec<TokenEntry> {
    let mut names=HashMap::new();let mut enums=HashMap::new();
    for row in generations {
        let Some(bytes)=row.first().and_then(|s|hex_bytes(s))else{continue;};
        let chat=protobuf_message(&bytes,1);let usage=protobuf_message(chat,4);
        let id=String::from_utf8_lossy(protobuf_message(usage,7)).to_string();
        let response=String::from_utf8_lossy(protobuf_message(chat,19));let display=String::from_utf8_lossy(protobuf_message(chat,21));
        let name=antigravity_model_name(&response,&display);
        if name.0.is_empty(){continue;}
        if !id.is_empty(){names.insert(id,name.clone());}
        if let Some(n)=protobuf_number(usage,1){enums.entry(n).or_insert(name);}
    }
    let mut entries=Vec::new();
    for row in steps {
        let Some(bytes)=row.first().and_then(|s|hex_bytes(s))else{continue;};
        let usage=protobuf_message(&bytes,9);
        let Some(timestamp)=protobuf_number(protobuf_message(&bytes,1),1).and_then(|n|i64::try_from(n).ok()).filter(|t|*t>=cutoff && *t<=now_epoch())else{continue;};
        let id=String::from_utf8_lossy(protobuf_message(usage,7)).to_string();if id.is_empty(){continue;}
        let name=names.get(&id).or_else(||protobuf_number(usage,1).and_then(|n|enums.get(&n)));
        let count=|n|protobuf_number(usage,n).unwrap_or(0).min(i64::MAX as u64);
        let e=TokenEntry{key:format!("ag:{id}"),timestamp_sec:timestamp,model:name.map(|n|n.0.clone()).unwrap_or_default(),price_model:name.and_then(|n|n.1.clone()),
            input:count(2),cache_read:count(5),cache_write:count(4),cache_write_hour:0,output:count(3),reported_cost_usd:None};
        if e.total()>0{entries.push(e);}
    }
    entries
}
#[derive(Clone)]
struct AntigravityTokenCache { modified:Option<SystemTime>,length:u64,cutoff:i64,entries:Vec<TokenEntry>,complete:bool }
static ANTIGRAVITY_TOKENS:std::sync::Mutex<BTreeMap<PathBuf,AntigravityTokenCache>>=std::sync::Mutex::new(BTreeMap::new());
fn scan_antigravity_databases(home:&Path,cutoff:i64)->(bool,bool,Vec<TokenEntry>) {
    let folders=[home.join(".gemini/antigravity/conversations"),home.join(".gemini/antigravity-cli/conversations")];
    let found=folders.iter().any(|p|p.is_dir());let mut complete=true;let mut entries=Vec::new();let mut visited=HashSet::new();
    for folder in &folders {
        let Ok(files)=fs::read_dir(folder)else{continue;};
        for file in files.flatten().filter(|f|f.path().extension().is_some_and(|e|e=="db")).take(500) {
            let path=file.path();let Ok(meta)=file.metadata()else{complete=false;continue;};
            let wal=fs::metadata(format!("{}-wal",path.to_string_lossy())).ok();
            let modified=meta.modified().ok().max(wal.as_ref().and_then(|m|m.modified().ok()));
            if modified.and_then(|t|t.duration_since(UNIX_EPOCH).ok()).is_some_and(|d|(d.as_secs() as i64)<cutoff){continue;}
            let length=meta.len()+wal.as_ref().map(|m|m.len()).unwrap_or(0);visited.insert(path.clone());
            let cached=ANTIGRAVITY_TOKENS.lock().ok().and_then(|c|c.get(&path).filter(|c|c.modified==modified&&c.length==length&&c.cutoff<=cutoff).cloned());
            let cached=if let Some(c)=cached{c}else{
                let steps=query_readonly_database(&path,"SELECT hex(metadata) FROM steps WHERE metadata IS NOT NULL",50000);
                let generations=query_readonly_database(&path,"SELECT hex(data) FROM gen_metadata WHERE data IS NOT NULL",50000);
                let c=AntigravityTokenCache{modified,length,cutoff,entries:parse_antigravity_token_rows(steps.as_deref().unwrap_or(&[]),generations.as_deref().unwrap_or(&[]),cutoff),complete:steps.is_ok()&&generations.is_ok()};
                if let Ok(mut cache)=ANTIGRAVITY_TOKENS.lock(){cache.insert(path.clone(),c.clone());}c
            };
            complete&=cached.complete;entries.extend(cached.entries.into_iter().filter(|e|e.timestamp_sec>=cutoff));
        }
    }
    if let Ok(mut cache)=ANTIGRAVITY_TOKENS.lock(){cache.retain(|p,_|visited.contains(p));}
    (found,complete,entries)
}
#[cfg(test)]
mod antigravity_token_tests {
    use super::*;
    #[test]
    fn model_names_preserve_display_and_price_orchestrated_variants() {
        assert_eq!(antigravity_model_name("gemini-pro-orchestrator","Gemini 4 Hydrogen (Orchestrator)"),("Gemini 4 Hydrogen (Orchestrator)".into(),Some("gemini-4-hydrogen".into())));
        assert_eq!(antigravity_model_name("worker","Orchestrator (Carbon)").1.as_deref(),Some("carbon"));
    }
    #[test]
    fn protobuf_handles_nested_values_and_rejects_malformed_payloads() {
        let bytes=[10,2,8,42,72,7];
        assert_eq!(protobuf_number(protobuf_message(&bytes,1),1),Some(42));
        assert_eq!(protobuf_number(&bytes,9),Some(7));
        assert!(protobuf_fields(&[10,255,255]).is_empty());
        assert_eq!(hex_bytes("0807").unwrap(),vec![8,7]);assert!(hex_bytes("💥").is_none());
    }
    #[test]
    #[ignore="Reads local Antigravity conversation databases read-only, without BrimDeck cache"]
    fn local_antigravity_usage_without_brimdeck_cache() {
        let home=PathBuf::from(std::env::var("USERPROFILE").unwrap());
        let (found,complete,entries)=scan_antigravity_databases(&home,local_midnight_epoch()-29*86400);
        let total:u64=entries.iter().map(|e|e.total()).sum();
        println!("Antigravity local records: detected={found}; complete={complete}; entries={}; tokens={total}",entries.len());
        assert!(found&&complete);assert!(!entries.is_empty());
    }
}

fn cursor_count(v:&serde_json::Value)->u64 {v.as_u64().or_else(||v.as_str().and_then(|s|s.parse().ok())).unwrap_or(0).min(i64::MAX as u64)}
fn parse_cursor_event(v:&serde_json::Value)->Option<TokenEntry> {
    let usage=v.get("tokenUsage").filter(|u|u.is_object())?;
    let timestamp=v.get("timestamp").and_then(json_epoch)?;
    let model=json_text(v,"model");
    let id=json_text(v,"usageEventId");let id=if id.is_empty(){json_text(v,"id")}else{id};
    let id=if id.is_empty(){format!("{}:{:x}",timestamp,glint_core::fnv1a_64(v.to_string().as_bytes()))}else{id.to_string()};
    Some(TokenEntry{key:format!("cursor:{id}"),timestamp_sec:timestamp,model:model.into(),price_model:None,
        input:cursor_count(&usage["inputTokens"]),cache_read:cursor_count(&usage["cacheReadTokens"]),cache_write:cursor_count(&usage["cacheWriteTokens"]),cache_write_hour:0,
        output:cursor_count(&usage["outputTokens"]),reported_cost_usd:usage["totalCents"].as_f64().filter(|c|*c>=0.0&&c.is_finite()).map(|c|c/100.0)})
}
fn parse_cursor_billing_item(v:&serde_json::Value)->Option<TokenEntry> {
    if json_text(v,"chargeCategory")!="usage" {return None;}
    let time=v.get("eventTime").and_then(json_epoch)?;let mut model=json_text(&v["displayExtras"],"model").to_string();
    let product=json_text(v,"product");if model.is_empty(){model=product.replace('-'," ");}
    let usage=&v["usage"];let mut counts=[0u64;4];
    if let Some(meters)=usage.as_object(){for (name,meter) in meters {
        if !name.ends_with("-tokens"){continue;}
        let idx=if name.starts_with("cached-"){1}else if name.starts_with("cache-write"){2}else if name.starts_with("completion")||name.starts_with("reasoning"){3}else{0};
        counts[idx]=counts[idx].saturating_add(cursor_count(meter));
    }}
    let id=json_text(v,"billingItemId");let id=if id.is_empty(){format!("{}:{:x}",time,glint_core::fnv1a_64(v.to_string().as_bytes()))}else{id.into()};
    let cost=if json_text(v,"usageType")=="included"{None}else{v.pointer("/pricing/contracted").and_then(|c|c.as_f64()).filter(|c|*c>=0.0&&c.is_finite())};
    Some(TokenEntry{key:format!("cursor:{id}"),timestamp_sec:time,model:if model.is_empty(){"Cursor".into()}else{model},price_model:None,
        input:counts[0],cache_read:counts[1],cache_write:counts[2],cache_write_hour:0,output:counts[3],reported_cost_usd:cost})
}
fn iso_utc(epoch:i64)->String {
    // Gregorian UTC conversion; no locale-dependent formatting goes into API parameters.
    let z=epoch.div_euclid(86400)+719468;let era=z.div_euclid(146097);let doe=z-era*146097;
    let yoe=(doe-doe/1460+doe/36524-doe/146096)/365;let y=yoe+era*400;
    let doy=doe-(365*yoe+yoe/4-yoe/100);let mp=(5*doy+2)/153;
    let d=doy-(153*mp+2)/5+1;let m=mp+if mp<10{3}else{-9};let y=y+if m<=2{1}else{0};
    let sec=epoch.rem_euclid(86400);format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.000Z",sec/3600,sec/60%60,sec%60)
}
#[derive(Default)]
struct CursorDays { owner:u64, unified:bool, days:BTreeMap<i64,(i64,Vec<TokenEntry>)> }
static CURSOR_DAYS:std::sync::Mutex<CursorDays>=std::sync::Mutex::new(CursorDays{owner:0,unified:false,days:BTreeMap::new()});
fn read_cursor_usage_day(token:&str,unified:bool,day:i64,deadline:Instant)->Result<Vec<TokenEntry>,String> {
    let bearer=format!("Bearer {token}");let cookie=cursor_cookie(token);
    let mut entries=BTreeMap::new();let mut next=String::new();let mut rows_read=0usize;
    for page in 1..=100 {
        if Instant::now()>=deadline{return Err("Usage read budget reached".into());}
        let root=if unified {
            let cookie=cookie.as_deref().ok_or("Cursor account id is unavailable")?;
            let mut url=format!("https://cursor.com/api/dashboard/v2/query-billing-items?scope=user&startTime={}&endTime={}&pageSize=500",url_encode(&iso_utc(day)),url_encode(&iso_utc(day+86400)));
            if !next.is_empty(){url.push_str(&format!("&cursor={}",url_encode(&next)));}
            request_json("GET",&url,&[("Cookie",cookie),("Accept","application/json")],None)?
        }else{
            let body=serde_json::json!({"startDate":(day*1000).to_string(),"endDate":((day+86400)*1000-1).to_string(),"page":page,"pageSize":1000}).to_string();
            request_json("POST","https://api2.cursor.sh/aiserver.v1.DashboardService/GetFilteredUsageEvents",
                &[("Authorization",&bearer),("Content-Type","application/json"),("Connect-Protocol-Version","1")],Some(body.as_bytes()))?
        };
        let items=root.get(if unified{"data"}else{"usageEventsDisplay"}).and_then(|v|v.as_array());
        if unified&&items.is_none(){return Err("Invalid billing response format".into());}
        let rows=items.map(|v|v.len()).unwrap_or(0);rows_read+=rows;
        if let Some(items)=items {for v in items {
            let entry=if unified{parse_cursor_billing_item(v)}else{parse_cursor_event(v)};
            if let Some(e)=entry.filter(|e|e.timestamp_sec>=day&&e.timestamp_sec<day+86400&&e.total()>0){entries.entry(e.key.clone()).or_insert(e);}
        }}
        if unified {
            if root.pointer("/pagination/hasMore").and_then(|v|v.as_bool())!=Some(true){return Ok(entries.into_values().collect());}
            let new=root.pointer("/pagination/nextCursor").and_then(|v|v.as_str()).unwrap_or("");
            if new.is_empty()||new==next{return Err("Invalid billing pagination".into());}next=new.into();
        }else{
            let total=root.get("totalUsageEventsCount").map(cursor_count);
            if rows==0||total.is_some_and(|t|rows_read as u64>=t)||(total.is_none()&&rows<1000){return Ok(entries.into_values().collect());}
        }
    }
    Err("Usage page limit reached".into())
}
fn scan_cursor_account_entries(cutoff:i64)->Result<(Vec<TokenEntry>,bool),String> {
    let credential=cursor_credential()?.ok_or("Cursor is not signed in")?;
    let owner=glint_core::fnv1a_64(cursor_subject(&credential.token).as_deref().unwrap_or(&credential.token).as_bytes());
    let bearer=format!("Bearer {}",credential.token);
    let sand=request_json("POST","https://api2.cursor.sh/aiserver.v1.DashboardService/GetSandUsageStatus",
        &[("Authorization",&bearer),("Content-Type","application/json")],Some(b"{}")).ok();
    let unified=sand.as_ref().and_then(|v|v["isUnified"].as_bool()).unwrap_or(false);
    let mut cache=CURSOR_DAYS.lock().map_err(|_|"Usage cache unavailable")?;
    if cache.owner!=owner||cache.unified!=unified{*cache=CursorDays{owner,unified,days:BTreeMap::new()};}
    let midnight=local_midnight_epoch();cache.days.retain(|d,_|*d>=cutoff&&*d<=midnight);
    let deadline=Instant::now()+std::time::Duration::from_secs(20);
    let mut day=midnight;
    while day>=cutoff {
        let settled=cache.days.get(&day).is_some_and(|(at,_)|*at>=day+86400+3600);
        if !settled {
            match read_cursor_usage_day(&credential.token,unified,day,deadline) {
                Ok(entries)=>{cache.days.insert(day,(now_epoch(),entries));}
                Err(_)=>break,
            }
        }
        day-=86400;
    }
    if cache.days.is_empty(){return Err("Account usage records are unavailable".into());}
    let complete=(cutoff..=midnight).step_by(86400).all(|d|cache.days.contains_key(&d));
    Ok((cache.days.values().flat_map(|(_,entries)|entries.iter().cloned()).collect(),complete))
}
#[cfg(test)]
mod cursor_usage_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn account_events_keep_all_token_kinds_and_reported_cost() {
        let e=parse_cursor_event(&json!({"usageEventId":"fixture","timestamp":"1795600000000","model":"model","tokenUsage":{"inputTokens":100,"cacheReadTokens":200,"cacheWriteTokens":30,"outputTokens":40,"totalCents":25}})).unwrap();
        assert_eq!(e.total(),370);assert_eq!(e.timestamp_sec,1795600000);assert_eq!(e.reported_cost_usd,Some(0.25));
    }
    #[test]
    fn billing_items_exclude_non_token_meters_and_do_not_invent_included_cost() {
        let e=parse_cursor_billing_item(&json!({"billingItemId":"fixture","eventTime":1795600000,"chargeCategory":"usage","usageType":"included","displayExtras":{"model":"model"},"usage":{"prompt-text-tokens":100,"cached-prompt-text-tokens":300,"cache-write-text-tokens":20,"completion-text-tokens":10,"reasoning-text-tokens":40,"requests":1000}})).unwrap();
        assert_eq!(e.total(),470);assert_eq!(e.output,50);assert_eq!(e.reported_cost_usd,None);
        assert_eq!(iso_utc(1795600000),"2026-11-25T09:46:40.000Z");
    }
}
