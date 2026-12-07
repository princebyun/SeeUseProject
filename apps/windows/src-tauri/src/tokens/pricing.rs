use crate::models::{AppSettings, ModelPricingOverride, ProviderAccount, ProviderType, TokenBucket};
use crate::tokens::parser::AggregatedTokenUsage;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

const EMBEDDED_PRICING_JSON: &str = include_str!("../../../../../shared/pricing.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PricingCatalog {
    pub schema_version: u32,
    pub updated_at: String,
    pub currency_defaults: CurrencyDefaults,
    pub subscription_presets: Vec<SubscriptionPreset>,
    pub models: Vec<ModelPricingEntry>,
    pub fallback_pricing: FallbackPricingMap,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyDefaults {
    pub usd_to_krw: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionPreset {
    pub id: String,
    pub provider: ProviderType,
    pub label: String,
    pub monthly_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPricingEntry {
    pub id: String,
    pub provider: ProviderType,
    pub display_name: String,
    pub match_prefixes: Vec<String>,
    pub input_per_million_usd: f64,
    pub output_per_million_usd: f64,
    pub cache_write_per_million_usd: f64,
    pub cache_read_per_million_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FallbackRates {
    pub input_per_million_usd: f64,
    pub output_per_million_usd: f64,
    pub cache_write_per_million_usd: f64,
    pub cache_read_per_million_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FallbackPricingMap {
    pub claude: FallbackRates,
    pub gemini: FallbackRates,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeriodCostSummary {
    pub tokens: TokenBucket,
    pub cost_usd: f64,
    pub cost_krw: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyTokenBar {
    pub date_key: String,
    pub weekday_initial: String,
    pub weekday_ko: String,
    pub claude_tokens: u64,
    pub gemini_tokens: u64,
    pub total_tokens: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelTokenCostSummary {
    pub model_id: String,
    pub display_name: String,
    pub provider: ProviderType,
    pub tokens: TokenBucket,
    pub cost_usd: f64,
    pub cost_krw: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTokenAnalytics {
    pub scanned_at: String,
    pub today: PeriodCostSummary,
    pub week7d: PeriodCostSummary,
    pub month30d: PeriodCostSummary,
    pub daily_bars7d: Vec<DailyTokenBar>,
    pub by_model30d: Vec<ModelTokenCostSummary>,
    pub monthly_subscription_total_usd: f64,
    pub roi_multiplier: Option<f64>,
}

pub fn load_embedded_pricing_catalog() -> PricingCatalog {
    serde_json::from_str(EMBEDDED_PRICING_JSON)
        .expect("shared/pricing.json must conform to PricingCatalog schema")
}

#[derive(Debug, Clone)]
pub struct EffectiveModelRates {
    pub canonical_id: String,
    pub display_name: String,
    pub input_per_m: f64,
    pub output_per_m: f64,
    pub cache_write_per_m: f64,
    pub cache_read_per_m: f64,
}

pub fn resolve_effective_rates(
    catalog: &PricingCatalog,
    overrides: &HashMap<String, ModelPricingOverride>,
    raw_model_id: &str,
    provider: ProviderType,
) -> EffectiveModelRates {
    let lower = raw_model_id.to_ascii_lowercase();

    // Find the entry with the longest matching prefix so `claude-opus-5-5` beats `claude-opus-5`.
    let mut best_match: Option<(&ModelPricingEntry, usize)> = None;
    for entry in &catalog.models {
        if entry.id.eq_ignore_ascii_case(raw_model_id) {
            best_match = Some((entry, usize::MAX));
            break;
        }
        for prefix in &entry.match_prefixes {
            let p_lower = prefix.to_ascii_lowercase();
            if lower.starts_with(&p_lower) || lower.contains(&p_lower) {
                let score = p_lower.len();
                if best_match.map(|(_, s)| score > s).unwrap_or(true) {
                    best_match = Some((entry, score));
                }
            }
        }
    }

    let mut rates = if let Some((entry, _)) = best_match {
        EffectiveModelRates {
            canonical_id: entry.id.clone(),
            display_name: entry.display_name.clone(),
            input_per_m: entry.input_per_million_usd,
            output_per_m: entry.output_per_million_usd,
            cache_write_per_m: entry.cache_write_per_million_usd,
            cache_read_per_m: entry.cache_read_per_million_usd,
        }
    } else {
        let fb = match provider {
            ProviderType::Claude => &catalog.fallback_pricing.claude,
            ProviderType::Gemini => &catalog.fallback_pricing.gemini,
        };
        EffectiveModelRates {
            canonical_id: raw_model_id.to_string(),
            display_name: raw_model_id.to_string(),
            input_per_m: fb.input_per_million_usd,
            output_per_m: fb.output_per_million_usd,
            cache_write_per_m: fb.cache_write_per_million_usd,
            cache_read_per_m: fb.cache_read_per_million_usd,
        }
    };

    if let Some(ov) = overrides
        .get(&rates.canonical_id)
        .or_else(|| overrides.get(raw_model_id))
    {
        if let Some(v) = ov.input_per_million_usd {
            rates.input_per_m = v.max(0.0);
        }
        if let Some(v) = ov.output_per_million_usd {
            rates.output_per_m = v.max(0.0);
        }
        if let Some(v) = ov.cache_write_per_million_usd {
            rates.cache_write_per_m = v.max(0.0);
        }
        if let Some(v) = ov.cache_read_per_million_usd {
            rates.cache_read_per_m = v.max(0.0);
        }
    }

    rates
}

/// Computes USD equivalent cost for a `TokenBucket`.
/// `thinking_tokens` are strictly billed at `output_per_m` per PROVIDER_SPECS.md Section 4.3.
pub fn compute_bucket_cost_usd(bucket: &TokenBucket, rates: &EffectiveModelRates) -> f64 {
    let unit = 1_000_000.0;
    let in_cost = (bucket.input_tokens as f64 / unit) * rates.input_per_m;
    let out_and_think_tokens = bucket.output_tokens.saturating_add(bucket.thinking_tokens);
    let out_cost = (out_and_think_tokens as f64 / unit) * rates.output_per_m;
    let cw_cost = (bucket.cache_write_tokens as f64 / unit) * rates.cache_write_per_m;
    let cr_cost = (bucket.cache_read_tokens as f64 / unit) * rates.cache_read_per_m;
    in_cost + out_cost + cw_cost + cr_cost
}

fn sum_map_cost_usd(
    by_model: &BTreeMap<String, (ProviderType, TokenBucket)>,
    catalog: &PricingCatalog,
    overrides: &HashMap<String, ModelPricingOverride>,
) -> f64 {
    by_model
        .iter()
        .map(|(model_id, (provider, bucket))| {
            let rates = resolve_effective_rates(catalog, overrides, model_id, *provider);
            compute_bucket_cost_usd(bucket, &rates)
        })
        .sum()
}

pub fn build_local_token_analytics(
    usage: AggregatedTokenUsage,
    accounts: &[ProviderAccount],
    settings: &AppSettings,
    catalog: &PricingCatalog,
) -> LocalTokenAnalytics {
    let krw_rate = if settings.usd_to_krw_rate > 0.0 {
        settings.usd_to_krw_rate
    } else {
        catalog.currency_defaults.usd_to_krw
    };

    let today_usd = sum_map_cost_usd(
        &usage.today_by_model,
        catalog,
        &settings.custom_model_pricing,
    );
    let week_usd = sum_map_cost_usd(
        &usage.week_7d_by_model,
        catalog,
        &settings.custom_model_pricing,
    );
    let month_usd = sum_map_cost_usd(
        &usage.month_30d_by_model,
        catalog,
        &settings.custom_model_pricing,
    );

    let daily_bars7d: Vec<DailyTokenBar> = usage
        .daily_7d
        .into_iter()
        .map(|day| {
            let day_usd = sum_map_cost_usd(&day.by_model, catalog, &settings.custom_model_pricing);
            DailyTokenBar {
                date_key: day.date_key,
                weekday_initial: day.weekday_initial,
                weekday_ko: day.weekday_ko,
                claude_tokens: day.claude_tokens,
                gemini_tokens: day.gemini_tokens,
                total_tokens: day.total_tokens,
                cost_usd: day_usd,
            }
        })
        .collect();

    // Group 30d breakdown by canonical model ID so versioned snapshots (e.g. `claude-opus-5-5-20261001`) roll up cleanly
    let mut grouped_models: HashMap<String, ModelTokenCostSummary> = HashMap::new();
    for (raw_model_id, (provider, bucket)) in usage.month_30d_by_model {
        let rates = resolve_effective_rates(
            catalog,
            &settings.custom_model_pricing,
            &raw_model_id,
            provider,
        );
        let usd = compute_bucket_cost_usd(&bucket, &rates);
        let entry = grouped_models
            .entry(rates.canonical_id.clone())
            .or_insert_with(|| ModelTokenCostSummary {
                model_id: rates.canonical_id.clone(),
                display_name: rates.display_name.clone(),
                provider,
                tokens: TokenBucket::default(),
                cost_usd: 0.0,
                cost_krw: 0.0,
            });
        entry.tokens.add_assign(&bucket);
        entry.cost_usd += usd;
        entry.cost_krw = entry.cost_usd * krw_rate;
    }

    let mut by_model30d: Vec<ModelTokenCostSummary> = grouped_models.into_values().collect();
    by_model30d.sort_by(|a, b| {
        b.cost_usd
            .partial_cmp(&a.cost_usd)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let monthly_subscription_total_usd: f64 = accounts
        .iter()
        .filter(|a| a.enabled)
        .map(|a| a.monthly_subscription_usd.max(0.0))
        .sum();

    let roi_multiplier = if monthly_subscription_total_usd > 0.0 {
        Some(month_usd / monthly_subscription_total_usd)
    } else {
        None
    };

    LocalTokenAnalytics {
        scanned_at: Utc::now().to_rfc3339(),
        today: PeriodCostSummary {
            tokens: usage.today_tokens,
            cost_usd: today_usd,
            cost_krw: today_usd * krw_rate,
        },
        week7d: PeriodCostSummary {
            tokens: usage.week_7d_tokens,
            cost_usd: week_usd,
            cost_krw: week_usd * krw_rate,
        },
        month30d: PeriodCostSummary {
            tokens: usage.month_30d_tokens,
            cost_usd: month_usd,
            cost_krw: month_usd * krw_rate,
        },
        daily_bars7d,
        by_model30d,
        monthly_subscription_total_usd,
        roi_multiplier,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AuthMethod, AuthStatus};

    #[test]
    fn bills_thinking_at_output_rate_and_computes_usd_krw_and_roi() {
        let catalog = load_embedded_pricing_catalog();
        let mut overrides = HashMap::new();

        // Verify Gemini 4 Carbon ($4 in / $20 out / $0.20 cache read, thinking billed as $20 out)
        let carbon_rates = resolve_effective_rates(
            &catalog,
            &overrides,
            "gemini-4-carbon-preview",
            ProviderType::Gemini,
        );
        assert_eq!(carbon_rates.canonical_id, "gemini-4-carbon");
        assert_eq!(carbon_rates.input_per_m, 4.0);
        assert_eq!(carbon_rates.output_per_m, 20.0);
        assert_eq!(carbon_rates.cache_read_per_m, 0.20);

        // Verify Opus 5.5 ($4/$20) wins over Opus 5 ($5/$25)
        let opus55 = resolve_effective_rates(
            &catalog,
            &overrides,
            "claude-opus-5-5-20261001",
            ProviderType::Claude,
        );
        assert_eq!(opus55.canonical_id, "claude-opus-5-5");
        assert_eq!(opus55.input_per_m, 4.0);
        assert_eq!(opus55.output_per_m, 20.0);

        let opus5 = resolve_effective_rates(
            &catalog,
            &overrides,
            "claude-opus-5-20260601",
            ProviderType::Claude,
        );
        assert_eq!(opus5.canonical_id, "claude-opus-5");
        assert_eq!(opus5.input_per_m, 5.0);
        assert_eq!(opus5.output_per_m, 25.0);

        // 1M input ($4) + 0.5M output + 0.5M thinking (1M * $20 = $20) + 10M cache read (10 * $0.20 = $2) = $26.00
        let mut bucket = TokenBucket {
            input_tokens: 1_000_000,
            output_tokens: 500_000,
            cache_write_tokens: 0,
            cache_read_tokens: 10_000_000,
            thinking_tokens: 500_000,
            total_tokens: 0,
        };
        bucket.recompute_total();
        let usd = compute_bucket_cost_usd(&bucket, &carbon_rates);
        assert!((usd - 26.0).abs() < 1e-6);

        // Custom user override check
        overrides.insert(
            "gemini-4-carbon".to_string(),
            ModelPricingOverride {
                input_per_million_usd: Some(3.0),
                output_per_million_usd: None,
                cache_write_per_million_usd: None,
                cache_read_per_million_usd: None,
            },
        );
        let custom_rates = resolve_effective_rates(
            &catalog,
            &overrides,
            "gemini-4-carbon",
            ProviderType::Gemini,
        );
        assert_eq!(custom_rates.input_per_m, 3.0);

        // ROI test: $260 monthly cost vs $100 subscription = 2.6x ROI
        let mut m30 = BTreeMap::new();
        let mut b10 = bucket.clone();
        b10.input_tokens *= 10;
        b10.output_tokens *= 10;
        b10.cache_read_tokens *= 10;
        b10.thinking_tokens *= 10;
        b10.recompute_total();
        m30.insert(
            "gemini-4-carbon".to_string(),
            (ProviderType::Gemini, b10.clone()),
        );

        let usage = AggregatedTokenUsage {
            today_date_key: "2026-12-07".to_string(),
            today_tokens: bucket.clone(),
            week_7d_tokens: b10.clone(),
            month_30d_tokens: b10,
            today_by_model: BTreeMap::new(),
            week_7d_by_model: BTreeMap::new(),
            month_30d_by_model: m30,
            daily_7d: Vec::new(),
        };

        let accounts = vec![ProviderAccount {
            account_id: "a1".to_string(),
            provider: ProviderType::Claude,
            alias: "Personal".to_string(),
            email_or_identifier: None,
            organization_id: None,
            auth_method: AuthMethod::WebSession,
            plan_label: Some("Max 5x".to_string()),
            monthly_subscription_usd: 100.0,
            enabled: true,
            auth_status: AuthStatus::Active,
            created_at: "2026-12-07T00:00:00Z".to_string(),
            last_success_at: None,
            backoff_until: None,
        }];

        let mut settings = AppSettings::default();
        settings.usd_to_krw_rate = 1400.0;
        let analytics = build_local_token_analytics(usage, &accounts, &settings, &catalog);
        assert!((analytics.month30d.cost_usd - 260.0).abs() < 1e-4);
        assert!((analytics.month30d.cost_krw - 364_000.0).abs() < 1e-2);
        assert!((analytics.roi_multiplier.unwrap() - 2.6).abs() < 1e-4);
    }
}
