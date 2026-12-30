//! Sums the indexed turns per day, week, month and model.

use crate::models::{ProviderType, TokenBucket};
use crate::tokens::index::{format_date_key, RecordedTokenTurn, TokenScanIndex};
use crate::tokens::log_lines::is_file_local_id;
use chrono::{Datelike, Duration as ChronoDuration, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

pub type ModelTokenMap = BTreeMap<String, (ProviderType, TokenBucket)>;

#[derive(Debug, Clone, Default)]
pub struct PeriodUsage {
    pub tokens: TokenBucket,
    pub by_model: ModelTokenMap,
}

impl PeriodUsage {
    pub fn absorb(&mut self, provider: ProviderType, model_id: &str, tokens: &TokenBucket) {
        self.tokens.add_assign(tokens);
        accumulate_by_model(&mut self.by_model, provider, model_id, tokens);
    }
}

pub type MonthlyTokenUsage = PeriodUsage;

fn accumulate_by_model(
    by_model: &mut ModelTokenMap,
    provider: ProviderType,
    model_id: &str,
    tokens: &TokenBucket,
) {
    let entry = by_model
        .entry(model_id.to_string())
        .or_insert_with(|| (provider, TokenBucket::default()));
    entry.1.add_assign(tokens);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawDailyTokenSummary {
    pub date_key: String,
    pub weekday_initial: String,
    pub weekday_ko: String,
    pub claude_tokens: u64,
    pub gemini_tokens: u64,
    pub total_tokens: u64,
    pub by_model: ModelTokenMap,
}

#[derive(Debug, Clone)]
pub struct AggregatedTokenUsage {
    pub today_date_key: String,
    pub week_start_date_key: String,
    pub current_month_key: String,
    pub today_tokens: TokenBucket,
    pub week_7d_tokens: TokenBucket,
    pub month_30d_tokens: TokenBucket,
    pub today_by_model: ModelTokenMap,
    pub week_7d_by_model: ModelTokenMap,
    pub month_30d_by_model: ModelTokenMap,
    pub daily_7d: Vec<RawDailyTokenSummary>,
    pub monthly_buckets: BTreeMap<String, MonthlyTokenUsage>,
}

pub fn weekday_labels(weekday: Weekday) -> (&'static str, &'static str) {
    match weekday {
        Weekday::Mon => ("M", "월"),
        Weekday::Tue => ("T", "화"),
        Weekday::Wed => ("W", "수"),
        Weekday::Thu => ("T", "목"),
        Weekday::Fri => ("F", "금"),
        Weekday::Sat => ("S", "토"),
        Weekday::Sun => ("S", "일"),
    }
}

/// Merges the same message found in another file (resumed/forked Claude sessions copy earlier
/// messages; Gemini CLI copies a resumed `.json` session into a `.jsonl` file). The earliest copy
/// decides the date and model, whatever the file order.
fn merge_cross_file_copy(existing: &mut RecordedTokenTurn, incoming: &RecordedTokenTurn) {
    if (&incoming.date_key, &incoming.model_id) < (&existing.date_key, &existing.model_id) {
        existing.date_key = incoming.date_key.clone();
        existing.model_id = incoming.model_id.clone();
    }
    existing.tokens.max_assign(&incoming.tokens);
}

pub(super) fn aggregate_usage(
    index: &TokenScanIndex,
    today_local: NaiveDate,
) -> AggregatedTokenUsage {
    // Aggregate across Calendar Today, Calendar Week (Mon..=Sun), Calendar Months (`YYYY-MM`),
    // and Rolling 7d (`WTFSSMT`) daily bars.
    let today_key = format_date_key(today_local);
    let days_from_monday = today_local.weekday().num_days_from_monday() as i64;
    let week_start_date_key = format_date_key(today_local - ChronoDuration::days(days_from_monday));
    let current_month_key = today_local.format("%Y-%m").to_string();
    let start_7d_key = format_date_key(today_local - ChronoDuration::days(6));

    let mut today_usage = PeriodUsage::default();
    let mut week_usage = PeriodUsage::default();
    let mut monthly_buckets: BTreeMap<String, MonthlyTokenUsage> = BTreeMap::new();
    monthly_buckets.entry(current_month_key.clone()).or_default();

    let mut daily_map: BTreeMap<String, RawDailyTokenSummary> = BTreeMap::new();
    for offset in (0..7).rev() {
        let d = today_local - ChronoDuration::days(offset);
        let key = format_date_key(d);
        let (w_init, w_ko) = weekday_labels(d.weekday());
        daily_map.insert(
            key.clone(),
            RawDailyTokenSummary {
                date_key: key,
                weekday_initial: w_init.to_string(),
                weekday_ko: w_ko.to_string(),
                claude_tokens: 0,
                gemini_tokens: 0,
                total_tokens: 0,
                by_model: BTreeMap::new(),
            },
        );
    }

    let mut absorb_turn = |turn: &RecordedTokenTurn| {
        if turn.date_key > today_key {
            return;
        }
        if turn.date_key.len() >= 7 {
            let month_key = &turn.date_key[..7];
            monthly_buckets
                .entry(month_key.to_string())
                .or_default()
                .absorb(turn.provider, &turn.model_id, &turn.tokens);
        }
        if turn.date_key >= week_start_date_key {
            week_usage.absorb(turn.provider, &turn.model_id, &turn.tokens);
        }
        if turn.date_key >= start_7d_key {
            if let Some(day_bar) = daily_map.get_mut(&turn.date_key) {
                match turn.provider {
                    ProviderType::Claude => {
                        day_bar.claude_tokens = day_bar
                            .claude_tokens
                            .saturating_add(turn.tokens.total_tokens);
                    }
                    ProviderType::Gemini => {
                        day_bar.gemini_tokens = day_bar
                            .gemini_tokens
                            .saturating_add(turn.tokens.total_tokens);
                    }
                }
                day_bar.total_tokens = day_bar
                    .total_tokens
                    .saturating_add(turn.tokens.total_tokens);
                accumulate_by_model(
                    &mut day_bar.by_model,
                    turn.provider,
                    &turn.model_id,
                    &turn.tokens,
                );
            }
        }
        if turn.date_key == today_key {
            today_usage.absorb(turn.provider, &turn.model_id, &turn.tokens);
        }
    };

    // The same message can sit in several files, so messages with an id are merged before counting.
    let jsonl_turns = index
        .jsonl_files
        .values()
        .flat_map(|cursor| &cursor.turns)
        .map(|(id, turn)| (id.as_str(), turn));
    let session_turns = index.session_json_files.values().flat_map(|cursor| {
        let ids = cursor.message_ids.iter().map(String::as_str);
        cursor
            .turns
            .iter()
            .zip(ids.chain(std::iter::repeat("")))
            .map(|(turn, id)| (id, turn))
    });
    let mut messages: HashMap<(ProviderType, &str), Cow<RecordedTokenTurn>> = HashMap::new();
    for (id, turn) in jsonl_turns.chain(session_turns) {
        if is_file_local_id(id) {
            absorb_turn(turn);
            continue;
        }
        messages
            .entry((turn.provider, id))
            .and_modify(|existing| merge_cross_file_copy(existing.to_mut(), turn))
            .or_insert(Cow::Borrowed(turn));
    }
    for turn in messages.values() {
        absorb_turn(turn);
    }

    let current_month_usage = monthly_buckets
        .get(&current_month_key)
        .cloned()
        .unwrap_or_default();

    let daily_7d: Vec<RawDailyTokenSummary> = daily_map.into_values().collect();

    AggregatedTokenUsage {
        today_date_key: today_key,
        week_start_date_key,
        current_month_key,
        today_tokens: today_usage.tokens,
        week_7d_tokens: week_usage.tokens,
        month_30d_tokens: current_month_usage.tokens,
        today_by_model: today_usage.by_model,
        week_7d_by_model: week_usage.by_model,
        month_30d_by_model: current_month_usage.by_model,
        daily_7d,
        monthly_buckets,
    }
}
