use crate::models::{AppSettings, ModelPricingOverride, ProviderAccount, ProviderType, TokenBucket};
use crate::tokens::parser::{AggregatedTokenUsage, ModelTokenMap, MonthlyTokenUsage};
use chrono::Utc;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

const EMBEDDED_PRICING_JSON: &str = include_str!("../../../../../shared/pricing.json");
static EMBEDDED_CATALOG: OnceLock<PricingCatalog> = OnceLock::new();

pub const PRESET_CLAUDE_PENDING: &str = "claude_pending";
pub const PRESET_CLAUDE_PRO: &str = "claude_pro";
pub const PRESET_CLAUDE_TEAM: &str = "claude_team";
pub const PRESET_CLAUDE_MAX_5X: &str = "claude_max_5x";
pub const PRESET_CLAUDE_MAX_20X: &str = "claude_max_20x";
pub const PRESET_GEMINI_AI_PRO: &str = "gemini_ai_pro";

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PricingCatalog {
    pub schema_version: u32,
    pub updated_at: String,
    pub currency_defaults: CurrencyDefaults,
    pub subscription_presets: Vec<SubscriptionPreset>,
    pub models: Vec<ModelPricingEntry>,
    pub fallback_pricing: FallbackPricingMap,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CurrencyDefaults {
    pub usd_to_krw: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubscriptionPreset {
    pub id: String,
    pub provider: ProviderType,
    pub label: String,
    pub monthly_usd: f64,
    #[serde(default)]
    pub is_placeholder: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RateCard {
    pub input_per_million_usd: f64,
    pub output_per_million_usd: f64,
    pub cache_write_per_million_usd: f64,
    pub cache_read_per_million_usd: f64,
}

impl RateCard {
    pub fn apply_override(&mut self, ov: &ModelPricingOverride) {
        if let Some(v) = ov.input_per_million_usd {
            self.input_per_million_usd = v.max(0.0);
        }
        if let Some(v) = ov.output_per_million_usd {
            self.output_per_million_usd = v.max(0.0);
        }
        if let Some(v) = ov.cache_write_per_million_usd {
            self.cache_write_per_million_usd = v.max(0.0);
        }
        if let Some(v) = ov.cache_read_per_million_usd {
            self.cache_read_per_million_usd = v.max(0.0);
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModelPricingEntry {
    pub id: String,
    pub provider: ProviderType,
    pub display_name: String,
    pub match_prefixes: Vec<String>,
    #[serde(flatten)]
    pub rates: RateCard,
}

pub type FallbackRates = RateCard;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FallbackPricingMap {
    pub claude: FallbackRates,
    pub gemini: FallbackRates,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PeriodCostSummary {
    pub tokens: TokenBucket,
    pub cost_usd: f64,
    pub cost_krw: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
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

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ModelTokenCostSummary {
    pub model_id: String,
    pub display_name: String,
    pub provider: ProviderType,
    pub tokens: TokenBucket,
    pub cost_usd: f64,
    pub cost_krw: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LocalTokenAnalytics {
    pub scanned_at: String,
    pub today_date_key: String,
    pub week_start_date_key: String,
    pub current_month_key: String,
    pub selected_month_key: String,
    pub available_months: Vec<String>,
    pub today: PeriodCostSummary,
    pub week7d: PeriodCostSummary,
    /// Selected calendar month summary (`selected_month_key`, defaults to current month).
    pub month30d: PeriodCostSummary,
    /// Current calendar month summary (`current_month_key`), always fixed for the floating widget.
    pub current_month: PeriodCostSummary,
    pub daily_bars7d: Vec<DailyTokenBar>,
    /// Per-model breakdown for `selected_month_key`.
    pub by_model30d: Vec<ModelTokenCostSummary>,
    pub monthly_subscription_total_usd: f64,
    /// ROI multiplier for `selected_month_key`.
    pub roi_multiplier: Option<f64>,
    /// ROI multiplier fixed to `current_month_key` for the floating widget.
    pub current_month_roi_multiplier: Option<f64>,
}

pub fn load_embedded_pricing_catalog() -> PricingCatalog {
    serde_json::from_str(EMBEDDED_PRICING_JSON)
        .expect("shared/pricing.json must conform to PricingCatalog schema")
}

pub fn embedded_pricing_catalog() -> &'static PricingCatalog {
    EMBEDDED_CATALOG.get_or_init(load_embedded_pricing_catalog)
}

impl PricingCatalog {
    pub fn preset(&self, id: &str) -> Option<&SubscriptionPreset> {
        self.subscription_presets.iter().find(|p| p.id == id)
    }

    pub fn preset_label_and_usd(&self, id: &str) -> (String, f64) {
        if let Some(p) = self.preset(id) {
            return (p.label.clone(), p.monthly_usd);
        }
        // Fallback only if an unknown preset id is requested.
        ("Claude Pro".to_string(), 20.0)
    }

    pub fn find_preset_by_label(&self, label: &str) -> Option<&SubscriptionPreset> {
        let trimmed = label.trim();
        self.subscription_presets
            .iter()
            .find(|p| !p.is_placeholder && p.label.eq_ignore_ascii_case(trimmed))
    }

    /// Returns true when the current plan label is absent, blank, or matches a catalog placeholder
    /// (such as `"Claude Pro / Max"` for newly added Claude WebView sessions).
    pub fn is_placeholder_plan(&self, label: Option<&str>) -> bool {
        let Some(raw) = label else {
            return true;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return true;
        }
        self.subscription_presets
            .iter()
            .any(|p| p.is_placeholder && p.label.eq_ignore_ascii_case(trimmed))
    }
}

#[derive(Debug, Clone)]
pub struct EffectiveModelRates {
    pub canonical_id: String,
    pub display_name: String,
    pub rates: RateCard,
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

    let mut resolved = if let Some((entry, _)) = best_match {
        EffectiveModelRates {
            canonical_id: entry.id.clone(),
            display_name: entry.display_name.clone(),
            rates: entry.rates,
        }
    } else {
        let fb = match provider {
            ProviderType::Claude => catalog.fallback_pricing.claude,
            ProviderType::Gemini => catalog.fallback_pricing.gemini,
        };
        EffectiveModelRates {
            canonical_id: raw_model_id.to_string(),
            display_name: raw_model_id.to_string(),
            rates: fb,
        }
    };

    if let Some(ov) = overrides
        .get(&resolved.canonical_id)
        .or_else(|| overrides.get(raw_model_id))
    {
        resolved.rates.apply_override(ov);
    }

    resolved
}

/// Computes USD equivalent cost for a `TokenBucket`.
/// `thinking_tokens` are strictly billed at `output_per_million_usd` per PROVIDER_SPECS.md Section 4.3.
pub fn compute_bucket_cost_usd(bucket: &TokenBucket, effective: &EffectiveModelRates) -> f64 {
    let unit = 1_000_000.0;
    let r = &effective.rates;
    let in_cost = (bucket.input_tokens as f64 / unit) * r.input_per_million_usd;
    let out_and_think_tokens = bucket.output_tokens.saturating_add(bucket.thinking_tokens);
    let out_cost = (out_and_think_tokens as f64 / unit) * r.output_per_million_usd;
    let cw_cost = (bucket.cache_write_tokens as f64 / unit) * r.cache_write_per_million_usd;
    let cr_cost = (bucket.cache_read_tokens as f64 / unit) * r.cache_read_per_million_usd;
    in_cost + out_cost + cw_cost + cr_cost
}

struct Pricer<'a> {
    catalog: &'a PricingCatalog,
    overrides: &'a HashMap<String, ModelPricingOverride>,
    krw_rate: f64,
}

impl<'a> Pricer<'a> {
    fn resolve(&self, model_id: &str, provider: ProviderType) -> EffectiveModelRates {
        resolve_effective_rates(self.catalog, self.overrides, model_id, provider)
    }

    fn sum_usd(&self, by_model: &ModelTokenMap) -> f64 {
        by_model
            .iter()
            .map(|(model_id, (provider, bucket))| {
                let rates = self.resolve(model_id, *provider);
                compute_bucket_cost_usd(bucket, &rates)
            })
            .sum()
    }

    fn summarize_period(&self, tokens: TokenBucket, by_model: &ModelTokenMap) -> PeriodCostSummary {
        let cost_usd = self.sum_usd(by_model);
        PeriodCostSummary {
            tokens,
            cost_usd,
            cost_krw: cost_usd * self.krw_rate,
        }
    }

    fn roi(cost_usd: f64, monthly_subscription_total_usd: f64) -> Option<f64> {
        if monthly_subscription_total_usd > 0.0 {
            Some(cost_usd / monthly_subscription_total_usd)
        } else {
            None
        }
    }
}

fn is_valid_month_key(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && bytes[0..4].iter().all(|b| b.is_ascii_digit())
        && bytes[5..7].iter().all(|b| b.is_ascii_digit())
}

pub fn build_local_token_analytics(
    usage: AggregatedTokenUsage,
    accounts: &[ProviderAccount],
    settings: &AppSettings,
    catalog: &PricingCatalog,
    requested_month_key: Option<&str>,
) -> LocalTokenAnalytics {
    let krw_rate = if settings.usd_to_krw_rate > 0.0 {
        settings.usd_to_krw_rate
    } else {
        catalog.currency_defaults.usd_to_krw
    };
    let pricer = Pricer {
        catalog,
        overrides: &settings.custom_model_pricing,
        krw_rate,
    };

    let current_month_key = usage.current_month_key.clone();
    let selected_month_key = requested_month_key
        .map(str::trim)
        .filter(|m| is_valid_month_key(m))
        .map(str::to_string)
        .unwrap_or_else(|| current_month_key.clone());

    let mut available_months: Vec<String> = usage.monthly_buckets.keys().cloned().collect();
    if !available_months.contains(&current_month_key) {
        available_months.push(current_month_key.clone());
    }
    available_months.sort();
    available_months.reverse(); // newest month first (e.g. 2026-12, 2026-11, 2026-10)

    let current_month_usage: MonthlyTokenUsage = usage
        .monthly_buckets
        .get(&current_month_key)
        .cloned()
        .unwrap_or_else(|| MonthlyTokenUsage {
            tokens: usage.month_30d_tokens.clone(),
            by_model: usage.month_30d_by_model.clone(),
        });

    let selected_month_usage: MonthlyTokenUsage = if selected_month_key == current_month_key {
        current_month_usage.clone()
    } else {
        usage
            .monthly_buckets
            .get(&selected_month_key)
            .cloned()
            .unwrap_or_default()
    };

    let today = pricer.summarize_period(usage.today_tokens, &usage.today_by_model);
    let week7d = pricer.summarize_period(usage.week_7d_tokens, &usage.week_7d_by_model);
    let month30d = pricer.summarize_period(
        selected_month_usage.tokens,
        &selected_month_usage.by_model,
    );
    let current_month = pricer.summarize_period(
        current_month_usage.tokens,
        &current_month_usage.by_model,
    );

    let daily_bars7d: Vec<DailyTokenBar> = usage
        .daily_7d
        .into_iter()
        .map(|day| DailyTokenBar {
            date_key: day.date_key,
            weekday_initial: day.weekday_initial,
            weekday_ko: day.weekday_ko,
            claude_tokens: day.claude_tokens,
            gemini_tokens: day.gemini_tokens,
            total_tokens: day.total_tokens,
            cost_usd: pricer.sum_usd(&day.by_model),
        })
        .collect();

    // Group selected-month breakdown by canonical model ID so versioned snapshots roll up cleanly
    let mut grouped_models: HashMap<String, ModelTokenCostSummary> = HashMap::new();
    for (raw_model_id, (provider, bucket)) in selected_month_usage.by_model {
        let rates = pricer.resolve(&raw_model_id, provider);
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
        entry.cost_krw = entry.cost_usd * pricer.krw_rate;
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

    let roi_multiplier = Pricer::roi(month30d.cost_usd, monthly_subscription_total_usd);
    let current_month_roi_multiplier =
        Pricer::roi(current_month.cost_usd, monthly_subscription_total_usd);

    LocalTokenAnalytics {
        scanned_at: Utc::now().to_rfc3339(),
        today_date_key: usage.today_date_key,
        week_start_date_key: usage.week_start_date_key,
        current_month_key,
        selected_month_key,
        available_months,
        today,
        week7d,
        month30d,
        current_month,
        daily_bars7d,
        by_model30d,
        monthly_subscription_total_usd,
        roi_multiplier,
        current_month_roi_multiplier,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AuthMethod, AuthStatus};
    use std::collections::BTreeMap;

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
        assert_eq!(carbon_rates.rates.input_per_million_usd, 4.0);
        assert_eq!(carbon_rates.rates.output_per_million_usd, 20.0);
        assert_eq!(carbon_rates.rates.cache_read_per_million_usd, 0.20);

        // Verify `#[serde(flatten)]` preserves exact flat JSON keys for `get_pricing_catalog`
        let serialized = serde_json::to_value(&catalog).unwrap();
        assert!(serialized["models"][0].get("inputPerMillionUsd").is_some());
        assert!(serialized["models"][0].get("rates").is_none());

        // Verify Opus 5.5 ($4/$20) wins over Opus 5 ($5/$25)
        let opus55 = resolve_effective_rates(
            &catalog,
            &overrides,
            "claude-opus-5-5-20261001",
            ProviderType::Claude,
        );
        assert_eq!(opus55.canonical_id, "claude-opus-5-5");
        assert_eq!(opus55.rates.input_per_million_usd, 4.0);
        assert_eq!(opus55.rates.output_per_million_usd, 20.0);

        let opus5 = resolve_effective_rates(
            &catalog,
            &overrides,
            "claude-opus-5-20260601",
            ProviderType::Claude,
        );
        assert_eq!(opus5.canonical_id, "claude-opus-5");
        assert_eq!(opus5.rates.input_per_million_usd, 5.0);
        assert_eq!(opus5.rates.output_per_million_usd, 25.0);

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
        assert_eq!(custom_rates.rates.input_per_million_usd, 3.0);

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

        let mut monthly_buckets = BTreeMap::new();
        monthly_buckets.insert(
            "2026-12".to_string(),
            MonthlyTokenUsage {
                tokens: b10.clone(),
                by_model: m30.clone(),
            },
        );
        let mut oct_models = BTreeMap::new();
        oct_models.insert(
            "gemini-4-carbon".to_string(),
            (ProviderType::Gemini, bucket.clone()),
        );
        monthly_buckets.insert(
            "2026-10".to_string(),
            MonthlyTokenUsage {
                tokens: bucket.clone(),
                by_model: oct_models,
            },
        );

        let usage = AggregatedTokenUsage {
            today_date_key: "2026-12-07".to_string(),
            week_start_date_key: "2026-12-07".to_string(),
            current_month_key: "2026-12".to_string(),
            today_tokens: bucket.clone(),
            week_7d_tokens: b10.clone(),
            month_30d_tokens: b10,
            today_by_model: BTreeMap::new(),
            week_7d_by_model: BTreeMap::new(),
            month_30d_by_model: m30,
            daily_7d: Vec::new(),
            monthly_buckets,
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
            plan_customized: false,
            enabled: true,
            auth_status: AuthStatus::Active,
            created_at: "2026-12-07T00:00:00Z".to_string(),
            last_success_at: None,
            backoff_until: None,
        }];

        let mut settings = AppSettings::default();
        settings.usd_to_krw_rate = 1400.0;
        let analytics =
            build_local_token_analytics(usage.clone(), &accounts, &settings, &catalog, None);
        assert_eq!(analytics.current_month_key, "2026-12");
        assert_eq!(analytics.selected_month_key, "2026-12");
        assert_eq!(analytics.available_months, vec!["2026-12", "2026-10"]);
        assert!((analytics.month30d.cost_usd - 260.0).abs() < 1e-4);
        assert!((analytics.month30d.cost_krw - 364_000.0).abs() < 1e-2);
        assert!((analytics.roi_multiplier.unwrap() - 2.6).abs() < 1e-4);
        assert!((analytics.current_month.cost_usd - 260.0).abs() < 1e-4);

        // Switching Dashboard to 2026-10 returns October's totals while current_month stays fixed to 2026-12
        let oct_analytics = build_local_token_analytics(
            usage,
            &accounts,
            &settings,
            &catalog,
            Some("2026-10"),
        );
        assert_eq!(oct_analytics.selected_month_key, "2026-10");
        assert_eq!(oct_analytics.current_month_key, "2026-12");
        assert!((oct_analytics.month30d.cost_usd - 26.0).abs() < 1e-4);
        assert!((oct_analytics.roi_multiplier.unwrap() - 0.26).abs() < 1e-4);
        assert!((oct_analytics.current_month.cost_usd - 260.0).abs() < 1e-4);
        assert!((oct_analytics.current_month_roi_multiplier.unwrap() - 2.6).abs() < 1e-4);
    }

    #[test]
    fn embedded_catalog_exposes_all_builtin_presets_and_placeholder_detection() {
        let catalog = embedded_pricing_catalog();
        assert_eq!(
            catalog.preset_label_and_usd(PRESET_CLAUDE_TEAM),
            ("Claude Team".to_string(), 30.0)
        );
        assert_eq!(
            catalog.preset_label_and_usd(PRESET_GEMINI_AI_PRO),
            ("Google AI Pro".to_string(), 19.99)
        );
        assert_eq!(
            catalog.preset_label_and_usd(PRESET_CLAUDE_MAX_5X),
            ("Claude Max (5x)".to_string(), 100.0)
        );
        assert!(catalog.is_placeholder_plan(None));
        assert!(catalog.is_placeholder_plan(Some("Claude Pro / Max")));
        assert!(!catalog.is_placeholder_plan(Some("Claude Pro")));
        assert!(!catalog.is_placeholder_plan(Some("Claude Team")));
    }
}
