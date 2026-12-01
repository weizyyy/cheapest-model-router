//! Direct synchronization with OpenRouter's public model and endpoint APIs.
//!
//! Provider quotes, scheduled UTC pricing overrides, quantization tags, privacy classifications,
//! stream-cancellation flags, throughput percentiles, and observed prompt-cache hit rates are
//! queried directly from OpenRouter without scraping third-party index sites:
//! - `GET {openrouter_base_url}/models` — global model directory (`id`, `name`, token limits).
//! - `GET {openrouter_base_url}/models/{id}/endpoints` — live provider quotes & UTC `overrides`.
//! - `GET {origin}/api/frontend/v1/public/stats/effective-pricing` — observed `cacheHitRate`s.
//! - `GET {origin}/{id}` (`RSC: 1`) — per-endpoint `data_policy`, `can_abort`, and throughput
//!   percentiles when omitted from the v1 endpoints payload (best-effort, non-blocking fallback).

use std::collections::HashMap;

use anyhow::{anyhow, Context, Result};
use cmr_core::model::{
    EndpointEntry, ModelEntry, PrivacyPolicy, ScheduleRule, ThroughputStats, TokenRates,
};
use futures_util::stream::{self, StreamExt};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tracing::debug;

const USER_AGENT: &str = "cheapest-model-router/0.1";
const MAX_CONCURRENT_ENDPOINT_FETCHES: usize = 6;

/// Lightweight summary row from `GET {openrouter_base_url}/models`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelIndexEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub created: Option<i64>,
    #[serde(default)]
    pub context_length: Option<u64>,
    #[serde(default)]
    pub max_completion_tokens: Option<u64>,
}

/// Cached directory of all models advertised by OpenRouter `GET /api/v1/models`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelIndexSnapshot {
    pub refreshed_at: String,
    pub models: Vec<ModelIndexEntry>,
}

/// Fetch the full model directory from OpenRouter `GET {openrouter_base_url}/models`.
pub async fn fetch_openrouter_model_index(
    client: &Client,
    openrouter_api_base: &str,
) -> Result<Vec<ModelIndexEntry>> {
    let base = openrouter_api_base.trim_end_matches('/');
    let url = format!("{base}/models");
    let resp = client
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .send()
        .await
        .with_context(|| format!("Failed to reach OpenRouter models directory at {url}"))?
        .error_for_status()
        .with_context(|| format!("HTTP error from OpenRouter models directory at {url}"))?;

    let payload: Value = resp.json().await?;
    let rows = payload
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("OpenRouter /models response missing 'data' array"))?;

    let mut entries = Vec::with_capacity(rows.len());
    for row in rows {
        let Some(id) = row.get("id").and_then(Value::as_str) else {
            continue;
        };
        if !id.contains('/') {
            continue;
        }
        let name = row
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or(id)
            .trim()
            .to_string();
        let created = row.get("created").and_then(Value::as_i64);
        let context_length = row.get("context_length").and_then(Value::as_u64);
        let max_completion_tokens = row
            .get("top_provider")
            .and_then(|tp| tp.get("max_completion_tokens"))
            .and_then(Value::as_u64);

        entries.push(ModelIndexEntry {
            id: id.to_string(),
            name,
            created,
            context_length,
            max_completion_tokens,
        });
    }
    entries.sort_by(|a, b| a.id.cmp(&b.id));
    entries.dedup_by(|a, b| a.id == b.id);
    Ok(entries)
}

/// Fetch up to `limit` top weekly model slugs from OpenRouter's public rankings endpoint
/// as a cold-start seed when no local harness usage or cached catalog exists yet.
pub async fn fetch_popular_seed_slugs(
    client: &Client,
    openrouter_api_base: &str,
    known_index: &[ModelIndexEntry],
    limit: usize,
) -> Vec<String> {
    let Some(origin) = extract_origin(openrouter_api_base) else {
        return Vec::new();
    };
    let url = format!("{origin}/api/frontend/v1/public/stats/rankings/models?view=week");
    let Ok(resp) = client
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .send()
        .await
    else {
        return Vec::new();
    };
    let Ok(resp) = resp.error_for_status() else {
        return Vec::new();
    };
    let Ok(val) = resp.json::<Value>().await else {
        return Vec::new();
    };
    let Some(records) = val.get("data").and_then(Value::as_array) else {
        return Vec::new();
    };

    let known_map: HashMap<&str, &str> = known_index
        .iter()
        .map(|m| (m.id.as_str(), m.id.as_str()))
        .collect();

    let mut totals: HashMap<String, f64> = HashMap::new();
    for row in records {
        let Some(permaslug) = row.get("variant_permaslug").and_then(Value::as_str) else {
            continue;
        };
        if permaslug.eq_ignore_ascii_case("others") || permaslug.ends_with(":batch") {
            continue;
        }
        let prompt = row
            .get("total_prompt_tokens")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let completion = row
            .get("total_completion_tokens")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);
        let tokens = prompt + completion;
        if tokens.is_finite() && tokens > 0.0 {
            *totals.entry(permaslug.to_string()).or_insert(0.0) += tokens;
        }
    }

    let mut ranked: Vec<(String, f64)> = totals.into_iter().collect();
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

    let mut out = Vec::new();
    for (permaslug, _) in ranked {
        if out.len() >= limit {
            break;
        }
        let matched = resolve_permaslug_to_model_id(&permaslug, &known_map, known_index);
        if let Some(id) = matched {
            if !out.contains(&id) {
                out.push(id);
            }
        }
    }
    out
}

fn resolve_permaslug_to_model_id(
    permaslug: &str,
    known_map: &HashMap<&str, &str>,
    known_index: &[ModelIndexEntry],
) -> Option<String> {
    if let Some(exact) = known_map.get(permaslug) {
        return Some((*exact).to_string());
    }
    let (base, variant_opt) = match permaslug.split_once(':') {
        Some((b, v)) => (b, Some(v)),
        None => (permaslug, None),
    };
    // Strip trailing `-YYYYMMDD` date suffix often present on OpenRouter permaslugs.
    let trimmed_base = strip_trailing_date_suffix(base);
    let candidate = match variant_opt {
        Some(v) if v != "standard" => format!("{trimmed_base}:{v}"),
        _ => trimmed_base.to_string(),
    };
    if let Some(exact) = known_map.get(candidate.as_str()) {
        return Some((*exact).to_string());
    }
    known_index
        .iter()
        .find(|m| base.starts_with(m.id.as_str()) && variant_opt.is_none())
        .map(|m| m.id.clone())
}

fn strip_trailing_date_suffix(s: &str) -> &str {
    if s.len() > 9 {
        let (prefix, tail) = s.split_at(s.len() - 9);
        if tail.starts_with('-') && tail[1..].bytes().all(|b| b.is_ascii_digit()) {
            return prefix;
        }
    }
    s
}

/// Fetch multiple models' endpoint quotes and metadata from OpenRouter with bounded concurrency.
pub async fn fetch_openrouter_models_batch(
    client: &Client,
    openrouter_api_base: &str,
    model_ids: &[String],
) -> Vec<ModelEntry> {
    stream::iter(model_ids.iter().cloned())
        .map(|id| async move {
            match fetch_openrouter_model_on_demand(client, openrouter_api_base, &id).await {
                Ok(Some(entry)) => Some(entry),
                Ok(None) => None,
                Err(err) => {
                    debug!(model = %id, "Skipping model endpoint sync error: {err}");
                    None
                }
            }
        })
        .buffer_unordered(MAX_CONCURRENT_ENDPOINT_FETCHES)
        .filter_map(|x| async move { x })
        .collect()
        .await
}

/// Fetch live endpoint pricing, UTC schedules, privacy policies, stream cancellation flags,
/// throughput percentiles, and observed prompt-cache hit rates for a single model directly
/// from OpenRouter.
pub async fn fetch_openrouter_model_on_demand(
    client: &Client,
    openrouter_api_base: &str,
    model_id: &str,
) -> Result<Option<ModelEntry>> {
    let base = openrouter_api_base.trim_end_matches('/');
    let url = format!("{base}/models/{model_id}/endpoints");
    let resp = client
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .send()
        .await
        .with_context(|| format!("Failed to query OpenRouter endpoints for {model_id}"))?;

    if resp.status().as_u16() == 404 {
        return Ok(None);
    }
    let resp = resp.error_for_status()?;
    let payload: Value = resp.json().await?;
    let Some(data) = payload.get("data") else {
        return Ok(None);
    };
    let Some(raw_endpoints) = data.get("endpoints").and_then(Value::as_array) else {
        return Ok(None);
    };

    let name = data
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(model_id)
        .to_string();

    if raw_endpoints.is_empty() {
        return Ok(Some(ModelEntry {
            id: model_id.to_string(),
            name,
            rank: None,
            volume: None,
            endpoints: Vec::new(),
        }));
    }

    let origin = extract_origin(openrouter_api_base).unwrap_or("https://openrouter.ai");
    let (_, variant) = split_model_variant(model_id);
    // Notice `data.id` or `raw_endpoints[0].model_id` sometimes carries the exact dated permaslug
    // needed by `/api/frontend/v1/public/stats/effective-pricing`.
    let inferred_permaslug = infer_permaslug(model_id, data, raw_endpoints);

    let (page_details_res, cache_rates_res) = tokio::join!(
        fetch_model_page_endpoint_details(client, origin, model_id, variant),
        fetch_effective_cache_rates(client, origin, &inferred_permaslug, variant),
    );
    let page_details = page_details_res.unwrap_or_default();
    let cache_rates = cache_rates_res.unwrap_or_default();

    let mut endpoints = Vec::with_capacity(raw_endpoints.len());
    for row in raw_endpoints {
        let Some(provider) = row.get("provider_name").and_then(Value::as_str) else {
            continue;
        };
        let Some(tag) = row.get("tag").and_then(Value::as_str) else {
            continue;
        };
        let Some(pricing) = row.get("pricing").and_then(Value::as_object) else {
            continue;
        };
        // Skip endpoints that charge a flat or non-standard per-request fee.
        if parse_rate_opt(pricing.get("request")).unwrap_or(0.0) != 0.0 {
            continue;
        }
        let Ok(rates) = parse_token_rates(pricing) else {
            continue;
        };

        let detail = page_details.get(tag);
        let ep_id = row
            .get("id")
            .and_then(Value::as_str)
            .map(ToString::to_string)
            .or_else(|| detail.and_then(|d| d.id.clone()));

        let cache_hit_rate = ep_id.as_deref().and_then(|id| cache_rates.get(id).copied());

        let api_tp = row
            .get("throughput_last_30m")
            .and_then(Value::as_object)
            .map(|t| ThroughputStats {
                p50: parse_nonneg_f64(t.get("p50")),
                p75: parse_nonneg_f64(t.get("p75")),
                p90: parse_nonneg_f64(t.get("p90")),
                p95: parse_nonneg_f64(t.get("p95")),
                p99: parse_nonneg_f64(t.get("p99")),
            });
        let throughput = merge_throughput(api_tp, detail.and_then(|d| d.throughput.clone()));

        let stream_cancellation = row
            .get("can_abort")
            .and_then(Value::as_bool)
            .or_else(|| detail.and_then(|d| d.stream_cancellation));

        let privacy = detail
            .map(|d| d.privacy)
            .unwrap_or(PrivacyPolicy::Unreported);

        let schedule = pricing
            .get("overrides")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|ovr| {
                        let ovr_obj = ovr.as_object()?;
                        let mut merged = pricing.clone();
                        for (k, v) in ovr_obj {
                            merged.insert(k.clone(), v.clone());
                        }
                        if parse_rate_opt(merged.get("request")).unwrap_or(0.0) != 0.0 {
                            return None;
                        }
                        let r = parse_token_rates(&merged).ok()?;
                        let utc_days = ovr_obj.get("utc_days").and_then(Value::as_array).map(|d| {
                            d.iter()
                                .filter_map(Value::as_str)
                                .map(ToString::to_string)
                                .collect()
                        });
                        let utc_start = ovr_obj
                            .get("utc_start")
                            .and_then(Value::as_u64)
                            .map(|v| v as u16);
                        let utc_end = ovr_obj
                            .get("utc_end")
                            .and_then(Value::as_u64)
                            .map(|v| v as u16);
                        Some(ScheduleRule {
                            rates: r,
                            utc_days,
                            utc_start,
                            utc_end,
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty());

        endpoints.push(EndpointEntry {
            provider: provider.to_string(),
            tag: tag.to_string(),
            tier: row
                .get("service_tier")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string),
            rates,
            write: parse_rate_per_1m_opt(pricing.get("input_cache_write")),
            status: row.get("status").and_then(Value::as_i64).map(|s| s as i32),
            quantization: row
                .get("quantization")
                .and_then(Value::as_str)
                .map(ToString::to_string),
            privacy,
            endpoint_id: ep_id,
            cache_hit_rate,
            stream_cancellation,
            throughput,
            schedule,
        });
    }

    Ok(Some(ModelEntry {
        id: model_id.to_string(),
        name,
        rank: None,
        volume: None,
        endpoints,
    }))
}

#[derive(Debug, Clone)]
struct PageEndpointDetail {
    id: Option<String>,
    privacy: PrivacyPolicy,
    stream_cancellation: Option<bool>,
    throughput: Option<ThroughputStats>,
}

fn split_model_variant(model_id: &str) -> (&str, &str) {
    match model_id.split_once(':') {
        Some((b, v)) => (b, v),
        None => (model_id, "standard"),
    }
}

fn infer_permaslug(model_id: &str, data: &Value, raw_endpoints: &[Value]) -> String {
    // In `/api/v1/models/{id}/endpoints`, each endpoint's `name` is `"Provider | author/permaslug"`
    // where `author/permaslug` includes the exact dated slug used by `effective-pricing`.
    for row in raw_endpoints {
        if let Some(ep_name) = row.get("name").and_then(Value::as_str) {
            if let Some((_, rhs)) = ep_name.split_once('|') {
                let candidate = rhs.trim();
                let (base, _) = split_model_variant(candidate);
                if base.contains('/') {
                    return base.to_string();
                }
            }
        }
    }
    if let Some(id_str) = data.get("id").and_then(Value::as_str) {
        let (base, _) = split_model_variant(id_str);
        return base.to_string();
    }
    let (base, _) = split_model_variant(model_id);
    base.to_string()
}

fn merge_throughput(
    primary: Option<ThroughputStats>,
    secondary: Option<ThroughputStats>,
) -> Option<ThroughputStats> {
    let merged = match (primary, secondary) {
        (Some(a), Some(b)) => ThroughputStats {
            p50: b.p50.or(a.p50),
            p75: b.p75.or(a.p75),
            p90: b.p90.or(a.p90),
            p95: b.p95.or(a.p95),
            p99: b.p99.or(a.p99),
        },
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => return None,
    };
    if merged.p50.is_none()
        && merged.p75.is_none()
        && merged.p90.is_none()
        && merged.p95.is_none()
        && merged.p99.is_none()
    {
        None
    } else {
        Some(merged)
    }
}

/// Best-effort fetch of per-endpoint `data_policy`, `can_abort`, and `endpointStats` throughput
/// from OpenRouter's public model component payload (`GET {origin}/{model_id}` with `RSC: 1`).
async fn fetch_model_page_endpoint_details(
    client: &Client,
    origin: &str,
    model_id: &str,
    variant: &str,
) -> Result<HashMap<String, PageEndpointDetail>> {
    let url = format!("{origin}/{model_id}");
    let resp = client
        .get(&url)
        .header("User-Agent", USER_AGENT)
        .header("RSC", "1")
        .header("Accept", "text/x-component")
        .send()
        .await?
        .error_for_status()?;
    let is_html = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.contains("text/html"));
    let body = resp.text().await?;
    let wire = if is_html {
        extract_nextjs_flight_chunks(&body)
    } else {
        body
    };
    Ok(parse_rsc_endpoint_details(&wire, variant))
}

fn extract_nextjs_flight_chunks(html: &str) -> String {
    const MARKER: &str = "self.__next_f.push(";
    let mut out = String::new();
    let mut rest = html;
    while let Some(idx) = rest.find(MARKER) {
        rest = &rest[idx + MARKER.len()..];
        if let Some(arr_val) = read_balanced_json_array(rest) {
            if let Some(s) = arr_val
                .as_array()
                .and_then(|a| a.get(1))
                .and_then(Value::as_str)
            {
                out.push_str(s);
            }
        }
    }
    out
}

fn parse_rsc_endpoint_details(wire: &str, variant: &str) -> HashMap<String, PageEndpointDetail> {
    let mut map = HashMap::new();
    let Some(vg_pos) = wire.find("\"variantGroups\"") else {
        return map;
    };
    let after_key = &wire[vg_pos + "\"variantGroups\"".len()..];
    let Some(bracket_offset) = after_key.find('[') else {
        return map;
    };
    let Some(groups_val) = read_balanced_json_array(&after_key[bracket_offset..]) else {
        return map;
    };
    let Some(groups) = groups_val.as_array() else {
        return map;
    };

    let speeds = extract_rsc_endpoint_throughputs(wire, variant);

    let Some(matching_group) = groups
        .iter()
        .find(|g| g.get("variant").and_then(Value::as_str) == Some(variant))
    else {
        return map;
    };

    let Some(eps) = matching_group.get("endpoints").and_then(Value::as_array) else {
        return map;
    };

    for entry in eps {
        let Some(slug) = entry.get("provider_slug").and_then(Value::as_str) else {
            continue;
        };
        let id = entry
            .get("id")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        let tp = id.as_deref().and_then(|eid| speeds.get(eid).cloned());
        let privacy = classify_privacy_policy(entry.get("data_policy"));
        let stream_cancellation = entry.get("can_abort").and_then(Value::as_bool);
        map.insert(
            slug.to_string(),
            PageEndpointDetail {
                id,
                privacy,
                stream_cancellation,
                throughput: tp,
            },
        );
    }
    map
}

fn extract_rsc_endpoint_throughputs(wire: &str, variant: &str) -> HashMap<String, ThroughputStats> {
    const QK_MARKER: &str = "\"queryKey\":[\"model-page\",\"endpointStats\",";
    let mut search_from = 0usize;
    while let Some(rel) = wire[search_from..].find(QK_MARKER) {
        let qk_pos = search_from + rel;
        let obj_start = qk_pos + QK_MARKER.len();
        search_from = obj_start;
        let Some(obj_end_rel) = wire[obj_start..].find('}') else {
            break;
        };
        let Ok(key_obj) = serde_json::from_str::<Value>(&wire[obj_start..=obj_start + obj_end_rel])
        else {
            continue;
        };
        if key_obj.get("variant").and_then(Value::as_str) != Some(variant)
            || key_obj.get("perfWorkload").and_then(Value::as_str) != Some("text_generation")
        {
            continue;
        }
        let Some(dehyd_pos) = wire[..qk_pos].rfind("{\"dehydratedAt\":") else {
            continue;
        };
        let prefix = &wire[dehyd_pos..qk_pos];
        let Some(data_marker) = prefix.find("\"state\":{\"data\":[") else {
            continue;
        };
        let arr_slice = &wire[dehyd_pos + data_marker + "\"state\":{\"data\":".len()..];
        let Some(rows_val) = read_balanced_json_array(arr_slice) else {
            continue;
        };
        let Some(rows) = rows_val.as_array() else {
            continue;
        };
        let mut out = HashMap::new();
        for row in rows {
            let Some(id) = row.get("id").and_then(Value::as_str) else {
                continue;
            };
            let Some(stats) = row.get("stats").and_then(Value::as_object) else {
                continue;
            };
            if stats.get("endpoint_id").and_then(Value::as_str) != Some(id) {
                continue;
            }
            out.insert(
                id.to_string(),
                ThroughputStats {
                    p50: parse_nonneg_f64(stats.get("p50_throughput")),
                    p75: parse_nonneg_f64(stats.get("p75_throughput")),
                    p90: parse_nonneg_f64(stats.get("p90_throughput")),
                    p95: parse_nonneg_f64(stats.get("p95_throughput")),
                    p99: parse_nonneg_f64(stats.get("p99_throughput")),
                },
            );
        }
        return out;
    }
    HashMap::new()
}

fn classify_privacy_policy(policy: Option<&Value>) -> PrivacyPolicy {
    let Some(obj) = policy.and_then(Value::as_object) else {
        return PrivacyPolicy::Unreported;
    };
    if obj.get("training").and_then(Value::as_bool) == Some(true) {
        return PrivacyPolicy::Train;
    }
    if obj.get("training").and_then(Value::as_bool) != Some(false) {
        return PrivacyPolicy::Unreported;
    }
    let Some(retains) = obj.get("retainsPrompts").and_then(Value::as_bool) else {
        return PrivacyPolicy::Unreported;
    };
    if retains {
        PrivacyPolicy::Logs
    } else if obj.get("safetyRetention").and_then(Value::as_bool) == Some(true) {
        PrivacyPolicy::Safety
    } else {
        PrivacyPolicy::Private
    }
}

fn read_balanced_json_array(slice: &str) -> Option<Value> {
    let bytes = slice.as_bytes();
    if bytes.first().copied() != Some(b'[') {
        return None;
    }
    let mut depth = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    for (i, &b) in bytes.iter().enumerate() {
        if in_string {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
        } else if b == b'"' {
            in_string = true;
        } else if b == b'[' {
            depth += 1;
        } else if b == b']' {
            depth -= 1;
            if depth == 0 {
                return serde_json::from_str(&slice[..=i]).ok();
            }
        }
    }
    None
}

async fn fetch_effective_cache_rates(
    client: &Client,
    origin: &str,
    permaslug: &str,
    variant: &str,
) -> Result<HashMap<String, f64>> {
    let url = format!("{origin}/api/frontend/v1/public/stats/effective-pricing");
    let resp = client
        .get(&url)
        .query(&[("permaslug", permaslug), ("variant", variant)])
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .send()
        .await?
        .error_for_status()?;
    let val: Value = resp.json().await?;
    let mut map = HashMap::new();
    if let Some(arr) = val
        .get("data")
        .and_then(|d| d.get("providerSummaries"))
        .and_then(Value::as_array)
    {
        for item in arr {
            if let (Some(id), Some(rate)) = (
                item.get("endpointId").and_then(Value::as_str),
                item.get("cacheHitRate").and_then(Value::as_f64),
            ) {
                if (0.0..=1.0).contains(&rate) {
                    map.insert(id.to_string(), rate);
                }
            }
        }
    }
    Ok(map)
}

fn extract_origin(url: &str) -> Option<&str> {
    let scheme_end = url.find("://")? + 3;
    let rest = &url[scheme_end..];
    match rest.find('/') {
        Some(slash) => Some(&url[..scheme_end + slash]),
        None => Some(url),
    }
}

fn parse_nonneg_f64(val: Option<&Value>) -> Option<f64> {
    let n = parse_rate_opt(val)?;
    if n.is_finite() && n >= 0.0 {
        Some((n * 1e9).round() / 1e9)
    } else {
        None
    }
}

fn parse_token_rates(pricing: &serde_json::Map<String, Value>) -> Result<TokenRates> {
    let prompt = parse_rate_per_1m_opt(pricing.get("prompt"))
        .ok_or_else(|| anyhow!("invalid prompt rate"))?;
    let completion = parse_rate_per_1m_opt(pricing.get("completion"))
        .ok_or_else(|| anyhow!("invalid completion rate"))?;
    let cache_read = parse_rate_per_1m_opt(pricing.get("input_cache_read"));
    Ok(TokenRates(prompt, cache_read, completion))
}

fn parse_rate_opt(val: Option<&Value>) -> Option<f64> {
    let v = val?;
    if let Some(n) = v.as_f64() {
        Some(n)
    } else if let Some(s) = v.as_str() {
        s.trim().parse::<f64>().ok()
    } else {
        None
    }
}

fn parse_rate_per_1m_opt(val: Option<&Value>) -> Option<f64> {
    let raw = parse_rate_opt(val)?;
    if !raw.is_finite() || raw < 0.0 {
        return None;
    }
    let scaled = raw * 1_000_000.0;
    Some((scaled * 1e9).round() / 1e9)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_rsc_variant_groups_and_privacy_policies() {
        let wire = r#"0:{"dehydratedAt":1700000000,"state":{"data":[{"id":"ep-1","stats":{"endpoint_id":"ep-1","p50_throughput":82.5,"p90_throughput":120.0}}]},"queryKey":["model-page","endpointStats",{"permaslug":"deepseek/deepseek-v4","variant":"standard","perfWorkload":"text_generation"}]}
1:{"variantGroups":[{"variant":"standard","endpoints":[{"id":"ep-1","provider_slug":"sail-research/fp4/us","can_abort":true,"data_policy":{"training":false,"retainsPrompts":false,"safetyRetention":false}},{"id":"ep-2","provider_slug":"other/fp8","can_abort":false,"data_policy":{"training":true,"retainsPrompts":true}}]}]}"#;
        let parsed = parse_rsc_endpoint_details(wire, "standard");
        assert_eq!(parsed.len(), 2);
        let d1 = &parsed["sail-research/fp4/us"];
        assert_eq!(d1.id.as_deref(), Some("ep-1"));
        assert_eq!(d1.privacy, PrivacyPolicy::Private);
        assert_eq!(d1.stream_cancellation, Some(true));
        assert_eq!(d1.throughput.as_ref().and_then(|t| t.p50), Some(82.5));

        let d2 = &parsed["other/fp8"];
        assert_eq!(d2.privacy, PrivacyPolicy::Train);
        assert_eq!(d2.stream_cancellation, Some(false));
    }

    #[test]
    fn infers_dated_permaslug_from_endpoint_name() {
        let eps = vec![json!({
            "name": "Sail Research | deepseek/deepseek-v4.1-flash-20261017"
        })];
        let slug = infer_permaslug("deepseek/deepseek-v4.1-flash-1017", &json!({}), &eps);
        assert_eq!(slug, "deepseek/deepseek-v4.1-flash-20261017");
    }
}
