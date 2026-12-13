//! Disk cache & OpenRouter catalog refresher for `PricingTable` (1:1 BrimDeck `Pricing.cs`).

use std::fs;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use glint_core::{GlintConfig, ModelPrice, PricingTable, TokenEntry, TokenPrices, normalize_model_id};
use serde::{Deserialize, Serialize};

use super::http::http_get;

pub const OPENROUTER_MODELS_URL: &str = "https://openrouter.ai/api/v1/models";
const PRICE_CACHE_ORIGIN: &str = "glint-openrouter-v2";
const PRICE_REFRESH_SECONDS: i64 = 86_400;

#[derive(Serialize, Deserialize)]
struct CachedCatalog {
    origin: String,
    updated_at_epoch: i64,
    models: Vec<ModelPrice>,
    #[serde(default)]
    asked_at: BTreeMap<String, i64>,
}

fn cache_file() -> PathBuf {
    GlintConfig::data_dir().join("model-prices-v2.json")
}

fn manual_file() -> PathBuf {
    GlintConfig::data_dir().join("manual-model-prices.json")
}

fn now_epoch() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn load_pricing_table() -> PricingTable {
    let mut table = PricingTable::with_builtin_defaults();

    // Disk-only: this is also called while opening Settings, so never request the network here.
    // Legacy caches lack provenance and may contain imported prices; refresh those independently.
    if let Ok(raw) = fs::read_to_string(cache_file()) {
        if let Some(cached) = decode_owned_catalog(&raw) {
            if !cached.models.is_empty() {
                table.remote.clear();
                for m in cached.models {
                    table.remote.insert(normalize_model_id(&m.model), m);
                }
                table.updated_at_epoch = Some(cached.updated_at_epoch);
            }
        }
    }

    // Maker endpoint prices independently retrieved and saved by Glint.
    load_official_prices(&mut table);

    // 2. Load Glint's manual price overrides
    if let Ok(raw) = fs::read_to_string(manual_file()) {
        if let Ok(models) = serde_json::from_str::<Vec<ModelPrice>>(&raw) {
            for mut m in models {
                if m.prices.is_valid() {
                    m.manual = true;
                    table.manual.insert(normalize_model_id(&m.model), m);
                }
            }
        }
    }
    table
}

fn load_official_prices(table:&mut PricingTable) {
    let updated=table.updated_at_epoch;
    if let Some(cached) = read_owned_catalog(&official_file()) {
        for model in cached.models { table.remote.insert(normalize_model_id(&model.model), model); }
    }
    // The timestamp describes the remote catalog, not a separate official override file.
    table.updated_at_epoch=updated;
}

fn official_file() -> PathBuf { GlintConfig::data_dir().join("official-prices-v2.json") }

fn decode_owned_catalog(raw: &str) -> Option<CachedCatalog> {
    let mut cached: CachedCatalog = serde_json::from_str(raw).ok()?;
    if cached.origin != PRICE_CACHE_ORIGIN || cached.updated_at_epoch <= 0
        || cached.updated_at_epoch > now_epoch() + 300 { return None; }
    cached.models.retain(|m| !m.model.trim().is_empty() && m.prices.is_valid());
    for model in &mut cached.models { model.manual = false; }
    Some(cached)
}

fn read_owned_catalog(path: &Path) -> Option<CachedCatalog> {
    decode_owned_catalog(&fs::read_to_string(path).ok()?)
}

fn save_owned_catalog(path: &Path, cached: &CachedCatalog) -> Result<(), String> {
    let raw = serde_json::to_string(cached).map_err(|e| e.to_string())?;
    save_json_atomic(path, raw.as_bytes())
}

fn save_json_atomic(path: &Path, raw: &[u8]) -> Result<(), String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if let Some(parent) = path.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
    // Settings refresh and automatic usage refresh may save concurrently.
    // Never truncate another writer's staging file or remove the previous catalog first.
    let tmp = path.with_extension(format!("json.tmp-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut file = fs::OpenOptions::new().write(true).create_new(true).open(&tmp).map_err(|e| e.to_string())?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(raw)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() { let _ = fs::remove_file(&tmp); }
    result.map_err(|e| e.to_string())
}

pub fn save_manual_prices(table: &PricingTable) -> Result<(), String> {
    let path = manual_file();
    let list: Vec<&ModelPrice> = table.manual.values().collect();
    let raw = serde_json::to_string_pretty(&list).map_err(|e| e.to_string())?;
    save_json_atomic(&path, raw.as_bytes())
}

pub fn refresh_openrouter_prices(table: &mut PricingTable) -> Result<usize, String> {
    let res = http_get(
        OPENROUTER_MODELS_URL,
        &[("Accept", "application/json")],
        15_000,
        false,
    )?;
    if res.status != 200 {
        let msg = format!("OpenRouter 返回 HTTP {}", res.status);
        table.last_error = Some(msg.clone());
        return Err(msg);
    }
    let json = res
        .json()
        .ok_or_else(|| "OpenRouter 返回内容不是有效 JSON".to_string())?;
    let models = PricingTable::parse_openrouter_catalog(&json);
    if models.is_empty() {
        let msg = "OpenRouter 未返回可用模型价格".to_string();
        table.last_error = Some(msg.clone());
        return Err(msg);
    }
    let count = models.len();
    table.remote.clear();
    for m in &models {
        table.remote.insert(normalize_model_id(&m.model), m.clone());
    }
    let updated = now_epoch();
    table.updated_at_epoch = Some(updated);
    table.last_error = None;
    // Refreshing OpenRouter must not erase maker-specific Antigravity prices.
    load_official_prices(table);

    let path = cache_file();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let payload = CachedCatalog {
        origin: PRICE_CACHE_ORIGIN.into(),
        updated_at_epoch: updated,
        models,
        asked_at: BTreeMap::new(),
    };
    if save_owned_catalog(&path, &payload).is_err() { table.last_error = Some("价格已更新，缓存保存失败".into()); }
    Ok(count)
}

fn official_base(model: &str) -> String {
    let key = normalize_model_id(model);
    key.strip_suffix("-highspeed").unwrap_or(&key).to_string()
}

fn endpoint_url(model: &str) -> Option<String> {
    // The catalog ID is a path, not an arbitrary URL or a query supplied by a local record.
    if model.len() > 200 || model.split('/').count() != 2
        || model.split('/').any(|s| s.is_empty() || s == "." || s == "..")
        || !model.bytes().all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c)) { return None; }
    Some(format!("{OPENROUTER_MODELS_URL}/{model}/endpoints"))
}

// BrimDeck Pricing.ParseOfficial: use the maker's endpoint, not a cheaper third-party host.
fn parse_official_model_prices(root: &serde_json::Value, model: &str) -> Vec<ModelPrice> {
    let Some((maker, _)) = model.trim_start_matches('~').split_once('/') else { return Vec::new(); };
    let maker = maker.to_ascii_lowercase();
    let slugs: Vec<&str> = match maker.as_str() {
        "google" => vec!["google-ai-studio", "google-vertex"], "x-ai" => vec!["xai"],
        "qwen" => vec!["alibaba"], "mistralai" => vec!["mistral"],
        "amazon" => vec!["amazon-bedrock"], "bytedance-seed" => vec!["seed"], _ => vec![&maker],
    };
    let quantization = |word: &str| {
        if word == "unknown" { return true; }
        let word = word.strip_prefix("mx").unwrap_or(word);
        ["fp", "int", "bf"].iter().any(|prefix| word.strip_prefix(prefix)
            .is_some_and(|digits| !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit())))
    };
    let mut models = BTreeMap::new();
    for endpoint in root.pointer("/data/endpoints").and_then(|v| v.as_array()).into_iter().flatten() {
        let tag = endpoint.get("tag").and_then(|v| v.as_str()).unwrap_or("").trim().to_ascii_lowercase();
        let (slug, words) = tag.split_once('/').unwrap_or((&tag, ""));
        if !slugs.contains(&slug) { continue; }
        let words: Vec<_> = words.split('/').filter(|w| !w.is_empty()).collect();
        let id = if words.contains(&"highspeed") { format!("{model}-highspeed") }
            else if words.iter().all(|w| quantization(w)) { model.to_string() } else { continue; };
        if models.contains_key(&id) { continue; }
        let Some(pricing) = endpoint.get("pricing") else { continue; };
        let number = |key| pricing.get(key).and_then(|v| v.as_f64().or_else(|| v.as_str()?.parse().ok()))
            .filter(|v| v.is_finite() && *v >= 0.0 && *v <= 1_000.0);
        let (Some(input), Some(output)) = (number("prompt"), number("completion")) else { continue; };
        let prices = TokenPrices { input, output, cache_read: number("input_cache_read"),
            cache_write: number("input_cache_write"), cache_write_hour: number("input_cache_write_1h") };
        models.insert(id.clone(), ModelPrice { model: id, prices, manual: false });
    }
    models.into_values().collect()
}

fn wanted_official_models(table: &PricingTable, entries: &[&TokenEntry]) -> Vec<String> {
    let mut wanted = BTreeSet::new();
    for entry in entries {
        if entry.reported_cost_usd.is_some_and(|c| c.is_finite() && c >= 0.0) { continue; }
        for lookup in [entry.price_model.as_deref().unwrap_or(&entry.model), &entry.model] {
            let mut base = lookup.trim();
            loop {
                if let Some(price) = table.match_model(base) {
                    if !price.manual && endpoint_url(&price.model).is_some() { wanted.insert(official_base(&price.model)); }
                    break;
                }
                let Some((head, tail)) = base.rsplit_once('-') else { break; };
                if !["low", "medium", "high", "xhigh", "thinking", "control"].contains(&tail.to_ascii_lowercase().as_str()) { break; }
                base = head;
            }
        }
    }
    // Like the original, these Kimi Code models always ask their maker's endpoint.
    let mut out = vec!["moonshotai/kimi-k3".into(), "moonshotai/kimi-k3.1-pro".into()];
    out.extend(wanted.into_iter().filter(|id| !out[..2].contains(id)).collect::<Vec<_>>());
    out
}

#[derive(Default)]
struct PriceAttempts { catalog: Option<i64>, official: BTreeMap<String, i64> }
static PRICE_ATTEMPTS: std::sync::Mutex<PriceAttempts> = std::sync::Mutex::new(PriceAttempts { catalog: None, official: BTreeMap::new() });

fn price_read_due(at: Option<i64>, now: i64) -> bool {
    at.is_none_or(|at| at > now || now - at >= PRICE_REFRESH_SECONDS)
}

/// Call only in the existing usage worker, not from a paint/Settings constructor.
pub(super) fn refresh_pricing_for_entries(table: &mut PricingTable, entries: &[&TokenEntry]) {
    let now = now_epoch();
    let refresh = PRICE_ATTEMPTS.lock().ok().is_some_and(|mut state| {
        if !price_read_due(table.updated_at_epoch, now) || !price_read_due(state.catalog, now) { return false; }
        state.catalog = Some(now); true
    });
    if refresh {
        if let Err(error) = refresh_openrouter_prices(table) { table.last_error = Some(error); }
    }
    let mut saved = read_owned_catalog(&official_file()).unwrap_or(CachedCatalog {
        origin: PRICE_CACHE_ORIGIN.into(), updated_at_epoch: now, models: Vec::new(), asked_at: BTreeMap::new(),
    });
    let wanted = wanted_official_models(table, entries);
    let due: Vec<_> = PRICE_ATTEMPTS.lock().ok().map(|mut state| {
        let due: Vec<_> = wanted.into_iter().filter(|id| price_read_due(saved.asked_at.get(id).copied(), now)
            && price_read_due(state.official.get(id).copied(), now)).take(16).collect();
        for id in &due { state.official.insert(id.clone(), now); }
        due
    }).unwrap_or_default();
    let mut changed = false;
    // At most 16 model endpoints, four requests at a time, as in Pricing.RefreshOfficialAsync.
    for batch in due.chunks(4) {
        let results = std::thread::scope(|scope| {
            let jobs: Vec<_> = batch.iter().map(|id| scope.spawn(move || {
                let Some(url) = endpoint_url(id) else { return (id, Vec::new()); };
                let models = http_get(&url, &[("Accept", "application/json")], 10_000, false).ok()
                    .filter(|r| r.status == 200).and_then(|r| r.json())
                    .map(|root| parse_official_model_prices(&root, id)).unwrap_or_default();
                (id, models)
            })).collect();
            jobs.into_iter().filter_map(|job| job.join().ok()).collect::<Vec<_>>()
        });
        for (id, models) in results {
            if models.is_empty() { continue; } // Failed/empty endpoint keeps Glint's earlier prices.
            saved.models.retain(|m| official_base(&m.model) != *id);
            for model in models {
                table.remote.insert(normalize_model_id(&model.model), model.clone());
                saved.models.push(model);
            }
            saved.asked_at.insert(id.clone(), now); changed = true;
        }
    }
    if changed { saved.updated_at_epoch = now; let _ = save_owned_catalog(&official_file(), &saved); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn endpoint(tag: &str, input: f64) -> serde_json::Value {
        json!({"tag":tag,"pricing":{"prompt":input.to_string(),"completion":"0.000025",
            "input_cache_read":"0.0000005","input_cache_write":"0.00000625","input_cache_write_1h":"0.00001"}})
    }

    #[test]
    fn makers_quantization_highspeed_and_first_usable_endpoint_match_reference() {
        let root = json!({"data":{"endpoints":[endpoint("thirdparty/fp8", 0.0000001),
            endpoint("anthropic/flex",0.0000002), endpoint("anthropic/us",0.0000003),
            endpoint("anthropic/fp8",0.000005), endpoint("anthropic/bf16",0.000009),
            endpoint("anthropic/highspeed",0.00001)]}});
        let prices = parse_official_model_prices(&root, "anthropic/fixture");
        assert_eq!(prices.len(), 2);
        assert_eq!(prices[0].prices.input, 0.000005);
        assert_eq!(prices[1].model, "anthropic/fixture-highspeed");
        assert_eq!(prices[0].prices.cache_write_hour, Some(0.00001));
        let google = json!({"data":{"endpoints":[endpoint("google/fp8",0.1),
            endpoint("google-ai-studio/mxfp4",0.000002),endpoint("google-vertex/priority",0.000001)]}});
        assert_eq!(parse_official_model_prices(&google, "google/fixture")[0].prices.input, 0.000002);
        assert!(parse_official_model_prices(&json!({}), "bare").is_empty());
    }

    #[test]
    fn malformed_prices_and_endpoint_paths_are_not_used() {
        let root = json!({"data":{"endpoints":[endpoint("anthropic/fp8",-1.0),
            {"tag":"anthropic/bf16","pricing":{"prompt":"NaN","completion":"0.1"}}]}});
        assert!(parse_official_model_prices(&root, "anthropic/fixture").is_empty());
        for id in ["../fixture", "vendor/..", "vendor/a?query=1", "vendor/a#fragment", "a/b/c", "bare", "https://example.com"] {
            assert!(endpoint_url(id).is_none());
        }
        assert_eq!(endpoint_url("anthropic/claude-opus-5.5").as_deref(),
            Some("https://openrouter.ai/api/v1/models/anthropic/claude-opus-5.5/endpoints"));
    }

    #[test]
    fn own_catalog_round_trip_preserves_prices_and_manual_overrides_win() {
        let root = std::env::temp_dir().join(format!("glint-owned-price-{}",std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("official-prices.json");
        let models = parse_official_model_prices(&json!({"data":{"endpoints":[endpoint("anthropic",0.000005)]}}), "anthropic/fixture");
        let cached = CachedCatalog { origin:PRICE_CACHE_ORIGIN.into(), updated_at_epoch:now_epoch(),
            models, asked_at:BTreeMap::from([("anthropic/fixture".into(),now_epoch())]) };
        save_owned_catalog(&path, &cached).unwrap();
        let loaded = read_owned_catalog(&path).unwrap();
        let mut table = PricingTable::default();
        for model in loaded.models { table.remote.insert(normalize_model_id(&model.model), model); }
        table.set_manual("anthropic/fixture", TokenPrices::per_million(7.0,35.0,None,None,None)).unwrap();
        assert_eq!(table.match_model("fixture").unwrap().prices.input, 0.000007);
        assert!(loaded.asked_at.contains_key("anthropic/fixture"));
        fs::remove_file(&path).unwrap(); fs::remove_dir(&root).unwrap();
    }

    #[test]
    fn legacy_and_foreign_price_caches_are_ignored_without_touching_manual_file() {
        for raw in [r#"{"updatedAt":"2026-11-25T01:00:00Z","models":[]}"#.to_string(),
            json!({"updated_at_epoch":now_epoch(),"models":[]}).to_string(),
            json!({"origin":"foreign","updated_at_epoch":now_epoch(),"models":[]}).to_string()] {
            assert!(decode_owned_catalog(&raw).is_none());
        }
    }

    #[test]
    fn concurrent_catalog_saves_keep_one_complete_catalog_and_no_temp_files() {
        let root = std::env::temp_dir().join(format!("glint-price-parallel-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("prices.json");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let threads: Vec<_> = (0..8).map(|n| {
            let path = path.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let cached = CachedCatalog { origin: PRICE_CACHE_ORIGIN.into(), updated_at_epoch: now_epoch(),
                    models: vec![], asked_at: BTreeMap::from([(format!("fixture-{n}"), n)]) };
                barrier.wait();
                save_owned_catalog(&path, &cached)
            })
        }).collect();
        for thread in threads { thread.join().unwrap().unwrap(); }
        assert_eq!(read_owned_catalog(&path).unwrap().asked_at.len(), 1);
        assert_eq!(fs::read_dir(&root).unwrap().count(), 1);
        fs::remove_file(path).unwrap(); fs::remove_dir(root).unwrap();
    }

    #[test]
    fn wanted_ids_strip_only_reasoning_qualifiers_and_do_not_fetch_reported_costs() {
        let mut table = PricingTable::default();
        let prices = TokenPrices::per_million(5.0,25.0,None,None,None);
        table.remote.insert("anthropic/claude-opus-5-5".into(), ModelPrice { model:"anthropic/claude-opus-5-5".into(),prices,manual:false });
        let entry = TokenEntry { key:"fixture".into(), timestamp_sec:0, model:"unmatched display name".into(),
            price_model:Some("claude-opus-5-5-high".into()), input:1, output:0, cache_read:0,
            cache_write:0, cache_write_hour:0, reported_cost_usd:None };
        assert!(wanted_official_models(&table, &[&entry]).contains(&"anthropic/claude-opus-5-5".into()));
        let mut other = entry.clone(); other.price_model = Some("claude-opus-5-5-mini-high".into());
        assert_eq!(wanted_official_models(&table, &[&other]).len(), 2);
        other.price_model = entry.price_model.clone(); other.reported_cost_usd = Some(0.1);
        assert_eq!(wanted_official_models(&table, &[&other]).len(), 2);
        table.set_manual("anthropic/claude-opus-5-5", prices).unwrap();
        assert_eq!(wanted_official_models(&table, &[&entry]).len(), 2);
    }

    #[test]
    fn price_requests_are_due_once_a_day_or_after_clock_rollback() {
        assert!(price_read_due(None,100_000));
        assert!(!price_read_due(Some(99_999),100_000));
        assert!(price_read_due(Some(13_600),100_000));
        assert!(price_read_due(Some(100_001),100_000));
    }

    #[test]
    #[ignore = "Read-only native OpenRouter catalog/maker endpoint verification; no dashboard caches"]
    fn native_catalog_and_maker_endpoint_without_dashboard_cache() {
        let response = http_get(OPENROUTER_MODELS_URL, &[("Accept","application/json")],15_000,false).unwrap();
        assert_eq!(response.status,200);
        let models = PricingTable::parse_openrouter_catalog(&response.json().unwrap());
        assert!(!models.is_empty());
        let model = models.iter().find(|m| m.model.starts_with("anthropic/claude-opus-")).unwrap();
        let response = http_get(&endpoint_url(&model.model).unwrap(), &[("Accept","application/json")],15_000,false).unwrap();
        assert_eq!(response.status,200);
        let official = parse_official_model_prices(&response.json().unwrap(), &model.model);
        println!("Native model pricing: catalog_models={}; maker_models={}",models.len(),official.len());
        assert!(!official.is_empty());
    }
}
