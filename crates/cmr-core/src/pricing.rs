//! Pricing, eligibility filtering, scheduled UTC period decomposition, and
//! budget-cap evaluation — a faithful Rust port of
//! [`weizyyy/model-price-index`](https://github.com/weizyyy/model-price-index).

use std::collections::BTreeSet;

use chrono::{DateTime, Datelike, Duration, TimeZone, Timelike, Utc};
use regex::Regex;
use std::sync::OnceLock;

use crate::config::{BudgetConfig, MpiFilterConfig};
use crate::model::{
    EffectiveWorkload, EndpointEntry, EndpointQuote, EvaluatedOffer, ModelEntry, PricingPeriod,
    QuantizationFilter, TimeWindow, TokenRates,
};

/// Floating-point tie and tolerance epsilon matching `PriceIndex` (`1e-12`).
pub const EPSILON: f64 = 1e-12;

const WEEKDAYS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

const MINUTES_PER_DAY: u16 = 1440;

/// Return all endpoints of `model` that are not delisted (`status != -5`).
pub fn listed_endpoints(model: &ModelEntry) -> Vec<&EndpointEntry> {
    model
        .endpoints
        .iter()
        .filter(|ep| ep.status != Some(-5))
        .collect()
}

/// Parse quantization bit width (`"4"` or `"8"`) using the exact regex from `pricing.js`:
/// `/^(?:[a-z]*fp|int)?([48])(?:[- ]?bit)?$/i`.
pub fn quantization_bits(label: Option<&str>) -> Option<&'static str> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        Regex::new(r"(?i)^(?:[a-z]*fp|int)?([48])(?:[- ]?bit)?$").expect("valid static regex")
    });
    let trimmed = label?.trim();
    let caps = re.captures(trimmed)?;
    match caps.get(1)?.as_str() {
        "4" => Some("4"),
        "8" => Some("8"),
        _ => None,
    }
}

/// Filter `model.endpoints` according to the user's `model-price-index` filter criteria.
pub fn eligible_endpoints(model: &ModelEntry, filters: &MpiFilterConfig) -> Vec<EndpointEntry> {
    listed_endpoints(model)
        .into_iter()
        .filter(|ep| {
            if !filters.include_non_standard_tiers
                && ep.tier.as_deref().is_some_and(|t| !t.trim().is_empty())
            {
                return false;
            }
            if !filters.data_policies.is_empty() && !filters.data_policies.contains(&ep.privacy) {
                return false;
            }
            if let Some(tp_filter) = filters.throughput {
                let speed = ep
                    .throughput
                    .as_ref()
                    .and_then(|t| t.get(tp_filter.percentile));
                if !speed.is_some_and(|s| s.is_finite() && s > tp_filter.minimum_tps) {
                    return false;
                }
            }
            if filters.require_stream_cancellation && ep.stream_cancellation != Some(true) {
                return false;
            }
            match filters.quantization {
                QuantizationFilter::Any => true,
                QuantizationFilter::Not4 => {
                    quantization_bits(ep.quantization.as_deref()) != Some("4")
                }
                QuantizationFilter::Other => {
                    quantization_bits(ep.quantization.as_deref()).is_none()
                }
                QuantizationFilter::Bits8 => {
                    quantization_bits(ep.quantization.as_deref()) == Some("8")
                }
                QuantizationFilter::Bits4 => {
                    quantization_bits(ep.quantization.as_deref()) == Some("4")
                }
            }
        })
        .cloned()
        .collect()
}

/// Whether `model` is a fixed `$0` free variant, matching `PriceIndex.fixedType`.
pub fn is_free_model(model: &ModelEntry) -> bool {
    let endpoints = listed_endpoints(model);
    if endpoints.is_empty() {
        return false;
    }
    if model.id.ends_with(":free") {
        return true;
    }
    endpoints.iter().all(|ep| {
        ep.rates.is_zero()
            && ep
                .schedule
                .as_ref()
                .is_none_or(|rules| rules.iter().all(|r| r.rates.is_zero()))
    })
}

/// UTC weekday index (`0 = Sunday` .. `6 = Saturday`).
#[inline]
pub fn utc_weekday_index(time: DateTime<Utc>) -> u8 {
    time.weekday().num_days_from_sunday() as u8
}

/// Convert `HHMM` (e.g. `1430`) to minutes from `00:00` (`870`).
#[inline]
pub fn minutes_of_hhmm(hhmm: u16) -> u16 {
    (hhmm / 100) * 60 + (hhmm % 100)
}

/// Evaluate active `[input, cache_read, output]` rates for `endpoint` at `time` (UTC),
/// matching `PriceIndex.currentRates`.
pub fn current_rates(endpoint: &EndpointEntry, time: DateTime<Utc>) -> TokenRates {
    let Some(schedule) = endpoint.schedule.as_ref() else {
        return endpoint.rates;
    };
    let weekday = WEEKDAYS[utc_weekday_index(time) as usize];
    let hhmm = (time.hour() * 100 + time.minute()) as u16;

    for rule in schedule {
        if let Some(days) = &rule.utc_days {
            if !days.iter().any(|d| d.eq_ignore_ascii_case(weekday)) {
                continue;
            }
        }
        let Some(start) = rule.utc_start else {
            return rule.rates;
        };
        let end = rule.utc_end.unwrap_or(0);
        let matches = if end > start {
            hhmm >= start && hhmm < end
        } else {
            hhmm >= start || hhmm < end
        };
        if matches {
            return rule.rates;
        }
    }
    endpoint.rates
}

/// Decompose a model's eligible endpoints into distinct weekly UTC pricing periods,
/// matching `PriceIndex.periodsFor`.
pub fn periods_for(endpoints: &[EndpointEntry]) -> Vec<PricingPeriod> {
    let scheduled: Vec<&EndpointEntry> = endpoints
        .iter()
        .filter(|ep| ep.schedule.as_ref().is_some_and(|s| !s.is_empty()))
        .collect();
    if scheduled.is_empty() {
        return Vec::new();
    }

    let prices_at = |weekday: u8, minute: u16| -> (String, DateTime<Utc>) {
        // January 4, 1970 was Sunday (UTC). Matches `pricing.js` line 69.
        let base = Utc
            .with_ymd_and_hms(1970, 1, 4 + u32::from(weekday), 0, 0, 0)
            .single()
            .expect("valid reference date");
        let sample = base + Duration::minutes(i64::from(minute));
        let key = scheduled
            .iter()
            .map(|ep| {
                let r = current_rates(ep, sample);
                format!("{:?}/{:?}/{:?}", r.0, r.1, r.2)
            })
            .collect::<Vec<_>>()
            .join("|");
        (key, sample)
    };

    let mut groups: Vec<(String, DateTime<Utc>, Vec<TimeWindow>)> = Vec::new();

    // Monday..Saturday, Sunday — identical iteration order to `pricing.js` (`[1, 2, 3, 4, 5, 6, 0]`).
    for weekday in [1u8, 2, 3, 4, 5, 6, 0] {
        let mut boundaries = BTreeSet::from([0u16, MINUTES_PER_DAY]);
        let day_name = WEEKDAYS[weekday as usize];
        for ep in &scheduled {
            if let Some(rules) = &ep.schedule {
                for rule in rules {
                    let Some(start) = rule.utc_start else {
                        continue;
                    };
                    if let Some(days) = &rule.utc_days {
                        if !days.iter().any(|d| d.eq_ignore_ascii_case(day_name)) {
                            continue;
                        }
                    }
                    boundaries.insert(minutes_of_hhmm(start).min(MINUTES_PER_DAY));
                    if let Some(end) = rule.utc_end {
                        boundaries.insert(minutes_of_hhmm(end).min(MINUTES_PER_DAY));
                    }
                }
            }
        }

        let breaks: Vec<u16> = boundaries.into_iter().collect();
        let mut day_slots: Vec<(String, DateTime<Utc>, u16, u16)> = Vec::new();
        for pair in breaks.windows(2) {
            let (start, end) = (pair[0], pair[1]);
            if start >= end {
                continue;
            }
            let (key, sample) = prices_at(weekday, start);
            if let Some(last) = day_slots.last_mut() {
                if last.0 == key {
                    last.3 = end;
                    continue;
                }
            }
            day_slots.push((key, sample, start, end));
        }

        for (key, sample, start_minute, end_minute) in day_slots {
            if let Some(existing) = groups.iter_mut().find(|g| g.0 == key) {
                existing.2.push(TimeWindow {
                    weekday,
                    start_minute,
                    end_minute,
                });
            } else {
                groups.push((
                    key,
                    sample,
                    vec![TimeWindow {
                        weekday,
                        start_minute,
                        end_minute,
                    }],
                ));
            }
        }
    }

    groups
        .into_iter()
        .enumerate()
        .map(
            |(idx, (rate_signature, sample_time, windows))| PricingPeriod {
                id: format!("period-{idx}"),
                rate_signature,
                sample_time,
                windows,
            },
        )
        .collect()
}

/// Check whether `period` contains `time` (UTC), matching `PriceIndex.includesTime`.
pub fn period_includes_time(period: &PricingPeriod, time: DateTime<Utc>) -> bool {
    let weekday = utc_weekday_index(time);
    let minute = (time.hour() * 60 + time.minute()) as u16;
    period.windows.iter().any(|slot| {
        slot.weekday == weekday && minute >= slot.start_minute && minute < slot.end_minute
    })
}

/// Build active [`EndpointQuote`]s at `time` (UTC), matching `PriceIndex.quotesFor`.
pub fn quotes_for(endpoints: &[EndpointEntry], time: DateTime<Utc>) -> Vec<EndpointQuote> {
    endpoints
        .iter()
        .map(|entry| {
            let rates = current_rates(entry, time);
            let input = rates.input();
            let cached = rates.effective_cached();
            let output = rates.output();
            EndpointQuote {
                endpoint: entry.clone(),
                input,
                cached,
                has_cache_price: rates.cache_read().is_some(),
                output,
                delta: cached - input,
            }
        })
        .collect()
}

/// Raw `model-price-index` cost function:
/// `input * (1 - c) + cached * c + output * r`.
#[inline]
pub fn mpi_cost(quote: &EndpointQuote, r: f64, c: f64) -> f64 {
    quote.input * (1.0 - c) + quote.cached * c + quote.output * r
}

/// Estimated cost matching `PriceIndex.estimatedCost(quote, r, cacheShare)`.
#[inline]
pub fn estimated_mpi_cost(quote: &EndpointQuote, r: f64, cache_share: Option<f64>) -> Option<f64> {
    let c = cache_share.or(quote.endpoint.cache_hit_rate)?;
    if c.is_finite() && r.is_finite() && r >= 0.0 {
        Some(mpi_cost(quote, r, c.clamp(0.0, 1.0)))
    } else {
        None
    }
}

/// Check whether an endpoint's OpenRouter-observed cache hit rate falls short of `target_c`
/// by more than `tolerance` (decimal fraction, e.g. `0.05` for `5 pp`), matching
/// `PriceIndex.cacheShortfall`.
#[inline]
pub fn has_cache_shortfall(quote: &EndpointQuote, target_c: Option<f64>, tolerance: f64) -> bool {
    let (Some(c), Some(observed)) = (target_c, quote.endpoint.cache_hit_rate) else {
        return false;
    };
    c.is_finite() && observed.is_finite() && (c - observed) > tolerance + EPSILON
}

/// Resolve the active budget cap (in USD per 1M tokens) for `model_id` at `time` (UTC).
pub fn active_budget_cap_usd(
    model_id: &str,
    periods: &[PricingPeriod],
    budgets: &BudgetConfig,
    time: DateTime<Utc>,
) -> Option<f64> {
    if let Some(model_cfg) = budgets.models.get(model_id) {
        let weekday = WEEKDAYS[utc_weekday_index(time) as usize];
        let hhmm = (time.hour() * 100 + time.minute()) as u16;
        for rule in &model_cfg.custom_utc_rules {
            if let Some(days) = &rule.utc_days {
                if !days.iter().any(|d| d.eq_ignore_ascii_case(weekday)) {
                    continue;
                }
            }
            let matches = if rule.utc_end > rule.utc_start {
                hhmm >= rule.utc_start && hhmm < rule.utc_end
            } else {
                hhmm >= rule.utc_start || hhmm < rule.utc_end
            };
            if matches {
                return Some(rule.max_usd_per_1m);
            }
        }

        if let Some(active_period) = periods.iter().find(|p| period_includes_time(p, time)) {
            if let Some(&cap) = model_cfg.period_caps_usd_per_1m.get(&active_period.id) {
                return Some(cap);
            }
        } else if periods.is_empty() {
            if let Some(&cap) = model_cfg.period_caps_usd_per_1m.get("all-week") {
                return Some(cap);
            }
        }

        if let Some(default_cap) = model_cfg.default_max_usd_per_1m {
            return Some(default_cap);
        }
    }
    budgets.global_max_usd_per_1m
}

/// Evaluate, filter, and price-rank all eligible endpoints for `model` at `time` (UTC).
///
/// Returns offers sorted from lowest cost to highest cost, annotated with 1-based price rank,
/// cache shortfall warnings, and budget-cap eligibility.
pub fn evaluate_model_offers(
    model: &ModelEntry,
    filters: &MpiFilterConfig,
    workload: &EffectiveWorkload,
    budgets: &BudgetConfig,
    time: DateTime<Utc>,
) -> Vec<EvaluatedOffer> {
    let eligible = eligible_endpoints(model, filters);
    if eligible.is_empty() {
        return Vec::new();
    }
    let periods = periods_for(&eligible);
    let cap = active_budget_cap_usd(&model.id, &periods, budgets, time);
    let tolerance = (filters.cache_warning_tolerance_pp / 100.0).clamp(0.0, 1.0);
    let manual_mode = !filters.use_providers_data;
    let cache_share = if manual_mode { workload.c } else { None };

    let quotes = quotes_for(&eligible, time);
    let mut raw_offers: Vec<EvaluatedOffer> = quotes
        .into_iter()
        .filter_map(|quote| {
            if !manual_mode && !quote.endpoint.cache_hit_rate.is_some_and(f64::is_finite) {
                return None;
            }
            let shortfall = has_cache_shortfall(&quote, cache_share, tolerance);
            if manual_mode && filters.exclude_below_cache_threshold && shortfall {
                return None;
            }
            let mpi_est = estimated_mpi_cost(&quote, workload.r, cache_share)?;
            let per_total = mpi_est / (1.0 + workload.r.max(0.0));
            let basis_cost = match budgets.cost_basis {
                crate::model::BudgetCostBasis::PerMillionTotalTokens => per_total,
                crate::model::BudgetCostBasis::MpiCalculatorCost => mpi_est,
            };
            let within_budget = cap.is_none_or(|max_usd| basis_cost <= max_usd + EPSILON);

            Some(EvaluatedOffer {
                quote,
                mpi_cost_per_1m_input: mpi_est,
                cost_per_1m_total_tokens: per_total,
                cache_shortfall: shortfall,
                within_budget,
                price_rank: 0,
            })
        })
        .collect();

    raw_offers.sort_by(|a, b| {
        let ca = a.cost_for_basis(budgets.cost_basis);
        let cb = b.cost_for_basis(budgets.cost_basis);
        if (ca - cb).abs() > EPSILON {
            return ca.partial_cmp(&cb).unwrap_or(std::cmp::Ordering::Equal);
        }
        // Deterministic tie-breaker: higher observed cache hit rate, then higher P50 throughput, then tag.
        let cache_a = a.quote.endpoint.cache_hit_rate.unwrap_or(-1.0);
        let cache_b = b.quote.endpoint.cache_hit_rate.unwrap_or(-1.0);
        cache_b
            .partial_cmp(&cache_a)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                let tp_a = a
                    .quote
                    .endpoint
                    .throughput
                    .as_ref()
                    .and_then(|t| t.p50)
                    .unwrap_or(-1.0);
                let tp_b = b
                    .quote
                    .endpoint
                    .throughput
                    .as_ref()
                    .and_then(|t| t.p50)
                    .unwrap_or(-1.0);
                tp_b.partial_cmp(&tp_a).unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| a.quote.endpoint.tag.cmp(&b.quote.endpoint.tag))
    });

    // Assign 1-based rank levels matching `PriceIndex.endpointRanks` (tied within EPSILON share rank).
    let mut current_rank = 0usize;
    let mut prev_cost: Option<f64> = None;
    for offer in &mut raw_offers {
        let c = offer.cost_for_basis(budgets.cost_basis);
        if prev_cost.is_none_or(|p| (c - p).abs() > EPSILON) {
            current_rank += 1;
            prev_cost = Some(c);
        }
        offer.price_rank = current_rank;
    }

    raw_offers
}

/// Information about the next scheduled pricing window where at least one eligible provider
/// satisfies that window's budget cap.
#[derive(Debug, Clone)]
pub struct NextBudgetWindow {
    pub starts_at: DateTime<Utc>,
    pub wait_seconds: u64,
    pub cheapest_tag: String,
    pub cheapest_cost_usd: f64,
}

/// Scan upcoming schedule & budget transitions over the next 7 days (`10_080` minutes)
/// to find the earliest moment when at least one eligible endpoint for `model` fits within budget.
pub fn find_next_within_budget_window(
    model: &ModelEntry,
    filters: &MpiFilterConfig,
    workload: &EffectiveWorkload,
    budgets: &BudgetConfig,
    now: DateTime<Utc>,
) -> Option<NextBudgetWindow> {
    let eligible = eligible_endpoints(model, filters);
    if eligible.is_empty() {
        return None;
    }

    // Collect all candidate minute-of-day transition boundaries from endpoint schedules & custom rules.
    let mut transition_minutes = BTreeSet::from([0u16]);
    for ep in &eligible {
        if let Some(rules) = &ep.schedule {
            for r in rules {
                if let Some(s) = r.utc_start {
                    transition_minutes.insert(minutes_of_hhmm(s) % MINUTES_PER_DAY);
                }
                if let Some(e) = r.utc_end {
                    transition_minutes.insert(minutes_of_hhmm(e) % MINUTES_PER_DAY);
                }
            }
        }
    }
    if let Some(mcfg) = budgets.models.get(&model.id) {
        for r in &mcfg.custom_utc_rules {
            transition_minutes.insert(minutes_of_hhmm(r.utc_start) % MINUTES_PER_DAY);
            transition_minutes.insert(minutes_of_hhmm(r.utc_end) % MINUTES_PER_DAY);
        }
    }

    let start_day = now.date_naive();
    for day_offset in 0..=7i64 {
        let day = start_day + Duration::days(day_offset);
        for &minute_of_day in &transition_minutes {
            let h = u32::from(minute_of_day / 60);
            let m = u32::from(minute_of_day % 60);
            let Some(naive_dt) = day.and_hms_opt(h, m, 0) else {
                continue;
            };
            let candidate = Utc.from_utc_datetime(&naive_dt);
            if candidate <= now {
                continue;
            }
            if (candidate - now) > Duration::days(7) {
                break;
            }
            let offers = evaluate_model_offers(model, filters, workload, budgets, candidate);
            if let Some(best) = offers.into_iter().find(|o| o.within_budget) {
                let delta_ms = (candidate - now).num_milliseconds().max(1);
                let wait_secs = ((delta_ms + 999) / 1000).max(1) as u64;
                return Some(NextBudgetWindow {
                    starts_at: candidate,
                    wait_seconds: wait_secs,
                    cheapest_tag: best.quote.endpoint.tag.clone(),
                    cheapest_cost_usd: best.cost_for_basis(budgets.cost_basis),
                });
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        PrivacyPolicy, ScheduleRule, ThroughputPercentile, ThroughputStats, WorkloadSource,
    };

    fn sample_model() -> ModelEntry {
        ModelEntry {
            id: "deepseek/deepseek-v4.1-flash-1017".to_string(),
            name: "DeepSeek V4.1 Flash".to_string(),
            rank: Some(1),
            volume: Some("107T".to_string()),
            endpoints: vec![
                EndpointEntry {
                    provider: "Sail Research".to_string(),
                    tag: "sail-research/fp4/us".to_string(),
                    tier: None,
                    rates: TokenRates(0.02, Some(0.001), 0.20),
                    write: None,
                    status: Some(0),
                    quantization: Some("fp4".to_string()),
                    privacy: PrivacyPolicy::Private,
                    endpoint_id: Some("8f31c510-c6ab-4ce3-9c0d-162d2d78fe02".to_string()),
                    cache_hit_rate: Some(0.93),
                    stream_cancellation: Some(true),
                    throughput: Some(ThroughputStats {
                        p50: Some(88.0),
                        ..Default::default()
                    }),
                    schedule: None,
                },
                EndpointEntry {
                    provider: "Venice".to_string(),
                    tag: "venice/fp8".to_string(),
                    tier: None,
                    rates: TokenRates(0.30, Some(0.0075), 1.20),
                    write: None,
                    status: Some(0),
                    quantization: Some("fp8".to_string()),
                    privacy: PrivacyPolicy::Private,
                    endpoint_id: None,
                    cache_hit_rate: Some(0.92),
                    stream_cancellation: Some(true),
                    throughput: Some(ThroughputStats {
                        p50: Some(168.0),
                        ..Default::default()
                    }),
                    schedule: None,
                },
                EndpointEntry {
                    provider: "Pareto Inference".to_string(),
                    tag: "pareto-inference/fp8".to_string(),
                    tier: None,
                    rates: TokenRates(0.075, Some(0.0015), 0.30),
                    write: None,
                    status: Some(0),
                    quantization: Some("fp8".to_string()),
                    privacy: PrivacyPolicy::Logs,
                    endpoint_id: None,
                    cache_hit_rate: Some(0.98),
                    stream_cancellation: Some(false),
                    throughput: Some(ThroughputStats {
                        p50: Some(83.0),
                        ..Default::default()
                    }),
                    schedule: Some(vec![
                        ScheduleRule {
                            rates: TokenRates(0.15, Some(0.003), 0.60),
                            utc_days: Some(vec!["monday".to_string(), "tuesday".to_string()]),
                            utc_start: Some(100),
                            utc_end: Some(400),
                        },
                        ScheduleRule {
                            rates: TokenRates(0.075, Some(0.0015), 0.30),
                            utc_days: None,
                            utc_start: None,
                            utc_end: None,
                        },
                    ]),
                },
            ],
        }
    }

    #[test]
    fn quantization_matching_mirrors_mpi_js() {
        assert_eq!(quantization_bits(Some("fp4")), Some("4"));
        assert_eq!(quantization_bits(Some("mxfp4")), Some("4"));
        assert_eq!(quantization_bits(Some("int8")), Some("8"));
        assert_eq!(quantization_bits(Some("8-bit")), Some("8"));
        assert_eq!(quantization_bits(Some("bf16")), None);
        assert_eq!(quantization_bits(Some("unknown")), None);
    }

    #[test]
    fn scheduled_periods_and_ranking_work() {
        let model = sample_model();
        let mut filters = MpiFilterConfig {
            quantization: QuantizationFilter::Not4, // excludes sail-research/fp4/us
            ..Default::default()
        };
        let eligible = eligible_endpoints(&model, &filters);
        assert_eq!(eligible.len(), 2);

        let periods = periods_for(&eligible);
        assert_eq!(periods.len(), 2);

        let workload = EffectiveWorkload {
            r: 0.03,
            c: Some(0.95),
            target_cache_ratio: 0.95,
            source: WorkloadSource::DefaultFallback,
        };
        let budgets = BudgetConfig::default();

        // Monday 02:00 UTC -> Pareto is in peak schedule (0.15 / 0.003 / 0.60)
        let peak_time = Utc.with_ymd_and_hms(2026, 11, 30, 2, 0, 0).unwrap();
        let offers = evaluate_model_offers(&model, &filters, &workload, &budgets, peak_time);
        assert_eq!(offers[0].quote.endpoint.tag, "pareto-inference/fp8");
        let expected_mpi = 0.15 * 0.05 + 0.003 * 0.95 + 0.60 * 0.03;
        assert!((offers[0].mpi_cost_per_1m_input - expected_mpi).abs() < 1e-9);

        // Throughput filter > 100 tps at P50 leaves only venice/fp8
        filters.throughput = Some(crate::model::ThroughputFilter {
            percentile: ThroughputPercentile::P50,
            minimum_tps: 100.0,
        });
        let fast_offers = evaluate_model_offers(&model, &filters, &workload, &budgets, peak_time);
        assert_eq!(fast_offers.len(), 1);
        assert_eq!(fast_offers[0].quote.endpoint.tag, "venice/fp8");
    }
}
