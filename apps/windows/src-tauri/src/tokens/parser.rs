use crate::models::{ProviderType, TokenBucket};
use crate::storage::{read_json_or_quarantine, write_json_atomic, StorageError};
use chrono::{DateTime, Datelike, Duration as ChronoDuration, Local, NaiveDate, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;
use std::time::UNIX_EPOCH;
use walkdir::{DirEntry, WalkDir};

pub(crate) const TOKEN_INDEX_FILENAME: &str = "token_index.json";
const TOKEN_INDEX_CORRUPT_FILENAME: &str = "token_index.json.corrupt";
const CURRENT_INDEX_VERSION: u32 = 2;
const RETENTION_DAYS: i64 = 400;
/// Prefix of the fallback id for Claude lines without any id; unique only within one file.
const CLAUDE_OFFSET_ID_PREFIX: &str = "offset:";
/// Same for Gemini records without any id.
const GEMINI_OFFSET_ID_PREFIX: &str = "otel_offset:";

static TOKEN_SCAN_LOCK: Mutex<()> = Mutex::new(());

pub type ModelTokenMap = BTreeMap<String, (ProviderType, TokenBucket)>;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordedTokenTurn {
    pub date_key: String, // YYYY-MM-DD in local timezone
    pub provider: ProviderType,
    pub model_id: String,
    pub tokens: TokenBucket,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonlFileCursor {
    pub byte_offset: u64,
    pub last_size: u64,
    #[serde(default)]
    pub turns: HashMap<String, RecordedTokenTurn>,
    /// `true` once a Gemini file was read by a version that knows chat records (T22.7). Earlier
    /// versions skipped over them, so files that yielded nothing are read once more.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub reads_gemini_chat: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonSessionCursor {
    pub last_size: u64,
    pub modified_ms: u128,
    #[serde(default)]
    pub turns: Vec<RecordedTokenTurn>,
    /// Message id of each entry of `turns` (empty when the message has none). Missing in indexes
    /// written before T22.7, in which case the file is read once more.
    #[serde(default)]
    pub message_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TokenScanIndex {
    #[serde(default)]
    pub index_version: u32,
    #[serde(default)]
    pub jsonl_files: HashMap<String, JsonlFileCursor>,
    #[serde(default)]
    pub session_json_files: HashMap<String, JsonSessionCursor>,
}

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

fn format_date_key(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

/// Key-presence fallback lookup matching existing parser semantics: returns the first key
/// present in `obj` parsed via `as_u64().unwrap_or(0)`.
fn u64_field(obj: &Value, keys: &[&str]) -> u64 {
    for key in keys {
        if let Some(v) = obj.get(*key) {
            return v.as_u64().unwrap_or(0);
        }
    }
    0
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

fn parse_timestamp_to_local_date(ts_opt: Option<&str>, fallback_date: NaiveDate) -> NaiveDate {
    if let Some(ts) = ts_opt {
        if let Ok(dt) = DateTime::parse_from_rfc3339(ts) {
            return dt.with_timezone(&Local).date_naive();
        }
        if let Ok(epoch_ms) = ts.parse::<i64>() {
            if let Some(dt_utc) = chrono::DateTime::from_timestamp_millis(epoch_ms) {
                return dt_utc.with_timezone(&Local).date_naive();
            }
        }
    }
    fallback_date
}

fn file_modified_ms_and_local_date(meta: &fs::Metadata) -> (u128, NaiveDate) {
    if let Ok(modified) = meta.modified() {
        if let Ok(dur) = modified.duration_since(UNIX_EPOCH) {
            let ms = dur.as_millis();
            if let Some(dt_utc) = chrono::DateTime::from_timestamp_millis(ms as i64) {
                return (ms, dt_utc.with_timezone(&Local).date_naive());
            }
            return (ms, Local::now().date_naive());
        }
    }
    (0, Local::now().date_naive())
}

fn merge_turn_max(existing: &mut RecordedTokenTurn, incoming: RecordedTokenTurn) {
    existing.date_key = incoming.date_key;
    if !incoming.model_id.is_empty() && incoming.model_id != "unknown" {
        existing.model_id = incoming.model_id;
    }
    existing.tokens.max_assign(&incoming.tokens);
}

/// Merges the same message found in another file (resumed/forked Claude sessions copy earlier
/// messages; Gemini CLI copies a resumed `.json` session into a `.jsonl` file). The earliest copy decides the date and model, whatever the file order.
fn merge_cross_file_copy(existing: &mut RecordedTokenTurn, incoming: &RecordedTokenTurn) {
    if (&incoming.date_key, &incoming.model_id) < (&existing.date_key, &existing.model_id) {
        existing.date_key = incoming.date_key.clone();
        existing.model_id = incoming.model_id.clone();
    }
    existing.tokens.max_assign(&incoming.tokens);
}

fn parse_claude_jsonl_line(
    line: &str,
    line_byte_start: u64,
    fallback_date: NaiveDate,
) -> Option<(String, RecordedTokenTurn)> {
    let val: Value = serde_json::from_str(line).ok()?;
    let message = val.get("message").unwrap_or(&val);
    let usage = message.get("usage").or_else(|| val.get("usage"))?;

    let total_cache_creation = u64_field(usage, &["cache_creation_input_tokens"]);
    let (cache_write_5m, cache_write_1h) = match usage.get("cache_creation") {
        Some(cc) if cc.is_object() => {
            let eph_1h = u64_field(cc, &["ephemeral_1h_input_tokens"]);
            if eph_1h > 0 {
                let eph_5m = cc
                    .get("ephemeral_5m_input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or_else(|| total_cache_creation.saturating_sub(eph_1h));
                (eph_5m, eph_1h)
            } else {
                (total_cache_creation, 0)
            }
        }
        _ => (total_cache_creation, 0),
    };

    let bucket = TokenBucket::new_with_1h_cache(
        u64_field(usage, &["input_tokens"]),
        u64_field(usage, &["output_tokens"]),
        cache_write_5m,
        cache_write_1h,
        u64_field(usage, &["cache_read_input_tokens"]),
        u64_field(usage, &["thinking_tokens"]),
    );
    if bucket.total_tokens == 0 {
        return None;
    }

    let model_id = message
        .get("model")
        .or_else(|| val.get("model"))
        .and_then(Value::as_str)
        .unwrap_or("claude-sonnet-5")
        .to_string();

    // Skip synthetic `<synthetic>` zero/internal placeholder records if encountered
    if model_id.starts_with('<') {
        return None;
    }

    let dedup_id = message
        .get("id")
        .and_then(Value::as_str)
        .or_else(|| val.get("requestId").and_then(Value::as_str))
        .or_else(|| val.get("uuid").and_then(Value::as_str))
        .map(str::to_string)
        .unwrap_or_else(|| format!("{CLAUDE_OFFSET_ID_PREFIX}{line_byte_start}"));

    let ts = val
        .get("timestamp")
        .and_then(Value::as_str)
        .or_else(|| message.get("timestamp").and_then(Value::as_str));
    let local_date = parse_timestamp_to_local_date(ts, fallback_date);

    Some((
        dedup_id,
        RecordedTokenTurn {
            date_key: format_date_key(local_date),
            provider: ProviderType::Claude,
            model_id,
            tokens: bucket,
        },
    ))
}

/// Reads one Gemini CLI chat message (`type == "gemini"` with `tokens`) and its id.
fn parse_gemini_chat_message(
    msg: &Value,
    fallback_date: NaiveDate,
) -> Option<(Option<String>, RecordedTokenTurn)> {
    let tokens = msg.get("tokens").filter(|t| t.is_object())?;
    let cached = u64_field(tokens, &["cached"]);
    let bucket = TokenBucket::new(
        u64_field(tokens, &["input"]).saturating_sub(cached),
        u64_field(tokens, &["output"]).saturating_add(u64_field(tokens, &["tool"])),
        0,
        cached,
        u64_field(tokens, &["thoughts"]),
    );
    if bucket.total_tokens == 0 {
        return None;
    }

    let ts = msg.get("timestamp").and_then(Value::as_str);
    Some((
        msg.get("id").and_then(Value::as_str).map(str::to_string),
        RecordedTokenTurn {
            date_key: format_date_key(parse_timestamp_to_local_date(ts, fallback_date)),
            provider: ProviderType::Gemini,
            model_id: msg
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("gemini-3.1-pro")
                .to_string(),
            tokens: bucket,
        },
    ))
}

/// Reads one line of a Gemini `.jsonl` file: a chat session record (`chats/**/*.jsonl`, one message
/// per line or a full-history checkpoint) or an OpenTelemetry log record.
fn parse_gemini_jsonl_line(
    line: &str,
    line_byte_start: u64,
    fallback_date: NaiveDate,
) -> Vec<(String, RecordedTokenTurn)> {
    let Ok(val) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    let checkpoint = val
        .get("messages")
        .or_else(|| val.pointer("/$set/messages"))
        .and_then(Value::as_array);
    let messages = match checkpoint {
        Some(list) => list.as_slice(),
        None if val.get("tokens").is_some() => std::slice::from_ref(&val),
        None => {
            return parse_gemini_otel_record(&val, line_byte_start, fallback_date)
                .into_iter()
                .collect()
        }
    };
    messages
        .iter()
        .enumerate()
        .filter_map(|(index, msg)| {
            let (id, turn) = parse_gemini_chat_message(msg, fallback_date)?;
            let id =
                id.unwrap_or_else(|| format!("{GEMINI_OFFSET_ID_PREFIX}{line_byte_start}:{index}"));
            Some((id, turn))
        })
        .collect()
}

fn parse_gemini_otel_record(
    val: &Value,
    line_byte_start: u64,
    fallback_date: NaiveDate,
) -> Option<(String, RecordedTokenTurn)> {
    let attrs = val.get("attributes").unwrap_or(val);

    let raw_input = u64_field(attrs, &["input_token_count", "gen_ai.usage.input_tokens"]);
    let output_tokens = u64_field(attrs, &["output_token_count", "gen_ai.usage.output_tokens"]);
    let cache_read_tokens = u64_field(attrs, &["cached_content_token_count"]);
    let thinking_tokens = u64_field(attrs, &["thoughts_token_count"]);
    let tool_tokens = u64_field(attrs, &["tool_token_count"]);

    let bucket = TokenBucket::new(
        raw_input.saturating_sub(cache_read_tokens),
        output_tokens.saturating_add(tool_tokens),
        0,
        cache_read_tokens,
        thinking_tokens,
    );
    if bucket.total_tokens == 0 {
        return None;
    }

    let model_id = attrs
        .get("model")
        .or_else(|| attrs.get("gen_ai.request.model"))
        .and_then(Value::as_str)
        .unwrap_or("gemini-3.1-pro")
        .to_string();

    let dedup_id = attrs
        .get("message_id")
        .or_else(|| val.get("id"))
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| format!("{GEMINI_OFFSET_ID_PREFIX}{line_byte_start}"));

    let ts = val
        .get("timestamp")
        .or_else(|| attrs.get("timestamp"))
        .and_then(Value::as_str);
    let local_date = parse_timestamp_to_local_date(ts, fallback_date);

    Some((
        dedup_id,
        RecordedTokenTurn {
            date_key: format_date_key(local_date),
            provider: ProviderType::Gemini,
            model_id,
            tokens: bucket,
        },
    ))
}

fn scan_jsonl_file_incremental(
    path: &Path,
    provider: ProviderType,
    cursor: &mut JsonlFileCursor,
) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let current_size = meta.len();
    let (_, fallback_date) = file_modified_ms_and_local_date(&meta);

    let mut dirty = false;
    if current_size < cursor.byte_offset {
        // File was truncated or rewritten -> reset cursor cleanly
        cursor.byte_offset = 0;
        cursor.turns.clear();
        dirty = true;
    }
    if provider == ProviderType::Gemini && !cursor.reads_gemini_chat {
        cursor.reads_gemini_chat = true;
        if cursor.turns.is_empty() {
            cursor.byte_offset = 0;
        }
        dirty = true;
    }

    if current_size == cursor.byte_offset {
        cursor.last_size = current_size;
        return dirty;
    }

    let Ok(mut file) = File::open(path) else {
        return dirty;
    };
    if file.seek(SeekFrom::Start(cursor.byte_offset)).is_err() {
        return dirty;
    }

    let mut new_bytes = Vec::with_capacity((current_size - cursor.byte_offset) as usize);
    if file.read_to_end(&mut new_bytes).is_err() {
        return dirty;
    }

    // Only consume up to the last complete `\n` so half-flushed lines are retried next scan
    let Some(last_nl_pos) = new_bytes.iter().rposition(|&b| b == b'\n') else {
        return dirty;
    };
    let complete_slice = &new_bytes[..=last_nl_pos];

    let mut rel_offset: u64 = 0;
    for raw_line in complete_slice.split(|&b| b == b'\n') {
        if raw_line.is_empty() {
            continue;
        }
        let abs_line_start = cursor.byte_offset + rel_offset;
        rel_offset += (raw_line.len() as u64) + 1;

        if let Ok(line_str) = std::str::from_utf8(raw_line) {
            let trimmed = line_str.trim();
            if trimmed.is_empty() {
                continue;
            }
            let parsed_turns = match provider {
                ProviderType::Claude => {
                    parse_claude_jsonl_line(trimmed, abs_line_start, fallback_date)
                        .into_iter()
                        .collect()
                }
                ProviderType::Gemini => {
                    parse_gemini_jsonl_line(trimmed, abs_line_start, fallback_date)
                }
            };
            for (dedup_id, turn) in parsed_turns {
                cursor
                    .turns
                    .entry(dedup_id)
                    .and_modify(|existing| merge_turn_max(existing, turn.clone()))
                    .or_insert(turn);
            }
        }
    }

    cursor.byte_offset += complete_slice.len() as u64;
    cursor.last_size = current_size;
    true
}

fn scan_gemini_session_json(path: &Path, cursor: &mut JsonSessionCursor) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    let size = meta.len();
    let (mtime_ms, fallback_date) = file_modified_ms_and_local_date(&meta);

    let has_message_ids = cursor.message_ids.len() == cursor.turns.len();
    if size == cursor.last_size && mtime_ms == cursor.modified_ms && size > 0 && has_message_ids {
        return false; // Unchanged session file -> O(1) skip
    }

    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(doc) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };

    let messages = doc.get("messages").and_then(Value::as_array);
    let (message_ids, turns) = messages
        .into_iter()
        .flatten()
        .filter_map(|msg| parse_gemini_chat_message(msg, fallback_date))
        .map(|(id, turn)| (id.unwrap_or_default(), turn))
        .unzip();

    cursor.last_size = size;
    cursor.modified_ms = mtime_ms;
    cursor.turns = turns;
    cursor.message_ids = message_ids;
    true
}

fn should_prune_gemini_entry(entry: &DirEntry) -> bool {
    if entry.depth() != 1 || !entry.file_type().is_dir() {
        return false;
    }
    let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
    name.starts_with("antigravity") || name == "bin"
}

fn fresh_token_index() -> TokenScanIndex {
    TokenScanIndex {
        index_version: CURRENT_INDEX_VERSION,
        ..TokenScanIndex::default()
    }
}

fn load_token_index_or_recover(index_path: &Path) -> Result<(TokenScanIndex, bool), StorageError> {
    let (index, recovered) =
        read_json_or_quarantine(index_path, TOKEN_INDEX_CORRUPT_FILENAME, fresh_token_index)?;
    if !recovered && index.index_version < CURRENT_INDEX_VERSION {
        // Rebuild once so older 45-day-pruned caches backfill historical calendar months.
        return Ok((fresh_token_index(), true));
    }
    Ok((index, recovered))
}

pub fn scan_and_aggregate_local_tokens(
    home_dir: &Path,
    cache_dir: &Path,
    today_local: NaiveDate,
) -> Result<AggregatedTokenUsage, StorageError> {
    let _scan_guard = TOKEN_SCAN_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    let index_path = cache_dir.join(TOKEN_INDEX_FILENAME);
    let (mut index, recovered_from_corrupt) = load_token_index_or_recover(&index_path)?;
    let mut index_dirty = recovered_from_corrupt;

    // 1. Scan Claude Code JSONL logs (`~/.claude/projects/**/*.jsonl`)
    let claude_projects_dir = home_dir.join(".claude").join("projects");
    if claude_projects_dir.exists() {
        for entry in WalkDir::new(&claude_projects_dir)
            .follow_links(false)
            .into_iter()
            .filter_map(Result::ok)
        {
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                let key = path.to_string_lossy().into_owned();
                let cursor = index.jsonl_files.entry(key).or_default();
                if scan_jsonl_file_incremental(path, ProviderType::Claude, cursor) {
                    index_dirty = true;
                }
            }
        }
    }

    // 2. Scan Gemini CLI session chats (`~/.gemini/tmp/**/chats/*.json`, `chats/**/*.jsonl`) & OTel
    //    `.jsonl`.
    //    Prune Antigravity-owned directories (`~/.gemini/antigravity*`) and `~/.gemini/bin`.
    let gemini_root = home_dir.join(".gemini");
    if gemini_root.exists() {
        for entry in WalkDir::new(&gemini_root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| !should_prune_gemini_entry(e))
            .filter_map(Result::ok)
        {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            match path.extension().and_then(|e| e.to_str()) {
                Some("json") => {
                    let parent_name = path
                        .parent()
                        .and_then(|p| p.file_name())
                        .and_then(|n| n.to_str())
                        .unwrap_or_default();
                    if parent_name == "chats" {
                        let key = path.to_string_lossy().into_owned();
                        let cursor = index.session_json_files.entry(key).or_default();
                        if scan_gemini_session_json(path, cursor) {
                            index_dirty = true;
                        }
                    }
                }
                Some("jsonl") => {
                    let key = path.to_string_lossy().into_owned();
                    let cursor = index.jsonl_files.entry(key).or_default();
                    if scan_jsonl_file_incremental(path, ProviderType::Gemini, cursor) {
                        index_dirty = true;
                    }
                }
                _ => {}
            }
        }
    }

    // Prune turns older than RETENTION_DAYS so index stays small
    let retention_cutoff = format_date_key(today_local - ChronoDuration::days(RETENTION_DAYS));
    for cursor in index.jsonl_files.values_mut() {
        let before = cursor.turns.len();
        cursor.turns.retain(|_, t| t.date_key >= retention_cutoff);
        if cursor.turns.len() != before {
            index_dirty = true;
        }
    }

    if index_dirty {
        write_json_atomic(&index_path, &index)?;
    }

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
        let is_file_local = id.is_empty()
            || id.starts_with(CLAUDE_OFFSET_ID_PREFIX)
            || id.starts_with(GEMINI_OFFSET_ID_PREFIX);
        if is_file_local {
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

    Ok(AggregatedTokenUsage {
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
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{
        claude_assistant_jsonl_line, gemini_chat_json, local_iso, read_token_index,
    };
    use std::io::Write;
    use std::path::PathBuf;
    use tempfile::tempdir;

    #[test]
    fn incrementally_parses_claude_jsonl_byte_offset_and_gemini_chats_with_wtfssmt_bars() {
        let home = tempdir().unwrap();
        let cache = tempdir().unwrap();

        let claude_proj = home.path().join(".claude").join("projects").join("proj-a");
        let gemini_chats = home
            .path()
            .join(".gemini")
            .join("tmp")
            .join("hash1")
            .join("chats");
        fs::create_dir_all(&claude_proj).unwrap();
        fs::create_dir_all(&gemini_chats).unwrap();

        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap(); // Tuesday -> 7d initials = W T F S S M T!
        let today_iso = local_iso(2026, 12, 8, 10, 30);

        let jsonl_path = claude_proj.join("session1.jsonl");
        {
            let mut f = File::create(&jsonl_path).unwrap();
            // Streaming chunk 1 + final chunk 2 for same message id `msg_01` (must deduplicate to max!)
            writeln!(
                f,
                "{}",
                claude_assistant_jsonl_line(
                    &today_iso,
                    "msg_01",
                    "claude-opus-5-5-20261001",
                    1000,
                    50,
                    2000,
                    5000
                )
            )
            .unwrap();
            writeln!(
                f,
                "{}",
                claude_assistant_jsonl_line(
                    &today_iso,
                    "msg_01",
                    "claude-opus-5-5-20261001",
                    1000,
                    400,
                    2000,
                    5000
                )
            )
            .unwrap();
            // Partial incomplete line without `\n` -> must NOT advance byte_offset past it yet!
            write!(f, r#"{{"type":"assistant","timestamp":"{today_iso}","message":{{"id":"msg_02""#).unwrap();
        }

        // Gemini session JSON with `cached` inside `input` and `thoughts`
        fs::write(
            gemini_chats.join("session-1.json"),
            gemini_chat_json("g_01", &today_iso, "gemini-4-carbon", 10000, 500, 8000, 300, 100, 10900),
        )
        .unwrap();

        let first = scan_and_aggregate_local_tokens(home.path(), cache.path(), today).unwrap();
        // Verify 7-day rolling initials ending on Tuesday = W T F S S M T
        let initials: String = first
            .daily_7d
            .iter()
            .map(|b| b.weekday_initial.as_str())
            .collect();
        assert_eq!(initials, "WTFSSMT");

        // Claude msg_01 total = 1000 + 400 + 2000 + 5000 = 8400
        // Gemini g_01 total = (10000 - 8000) + (500 + 100) + 0 + 8000 + 300 = 10900
        assert_eq!(first.today_tokens.total_tokens, 8400 + 10900);
        assert_eq!(first.today_tokens.thinking_tokens, 300);

        // Now finish writing `msg_02` with `\n` and run incremental scan -> byte_offset resumes!
        {
            let mut f = fs::OpenOptions::new().append(true).open(&jsonl_path).unwrap();
            writeln!(
                f,
                r#","model":"claude-sonnet-5-5","usage":{{"input_tokens":500,"output_tokens":100,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}}}}"#
            )
            .unwrap();
        }

        let second = scan_and_aggregate_local_tokens(home.path(), cache.path(), today).unwrap();
        assert_eq!(second.today_tokens.total_tokens, 8400 + 10900 + 600);
    }

    #[test]
    fn concurrent_scans_leave_valid_index_and_match_single_thread_totals() {
        use std::sync::Arc;

        let home = tempdir().unwrap();
        let cache_single = tempdir().unwrap();
        let cache_concurrent = tempdir().unwrap();

        let claude_proj = home.path().join(".claude").join("projects").join("proj-race");
        fs::create_dir_all(&claude_proj).unwrap();

        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let today_iso = local_iso(2026, 12, 8, 11, 0);

        for idx in 0..4 {
            let mut f = File::create(claude_proj.join(format!("sess_{idx}.jsonl"))).unwrap();
            for turn in 0..10 {
                writeln!(
                    f,
                    "{}",
                    claude_assistant_jsonl_line(
                        &today_iso,
                        &format!("msg_{idx}_{turn}"),
                        "claude-opus-5-5",
                        100,
                        50,
                        20,
                        30
                    )
                )
                .unwrap();
            }
        }

        let reference =
            scan_and_aggregate_local_tokens(home.path(), cache_single.path(), today).unwrap();

        let home_arc = Arc::new(home.path().to_path_buf());
        let cache_arc = Arc::new(cache_concurrent.path().to_path_buf());
        let mut handles = Vec::new();
        for _ in 0..8 {
            let h = Arc::clone(&home_arc);
            let c = Arc::clone(&cache_arc);
            handles.push(std::thread::spawn(move || {
                scan_and_aggregate_local_tokens(&h, &c, today).unwrap()
            }));
        }

        for handle in handles {
            let res = handle.join().unwrap();
            assert_eq!(
                res.today_tokens.total_tokens,
                reference.today_tokens.total_tokens
            );
            assert_eq!(
                res.month_30d_tokens.total_tokens,
                reference.month_30d_tokens.total_tokens
            );
        }

        // Index file on disk must parse cleanly after concurrent scans
        let parsed = read_token_index(cache_concurrent.path());
        assert_eq!(parsed.jsonl_files.len(), 4);
    }

    #[test]
    fn corrupt_token_index_is_quarantined_and_rebuilt() {
        let home = tempdir().unwrap();
        let cache = tempdir().unwrap();

        let claude_proj = home.path().join(".claude").join("projects").join("proj-heal");
        fs::create_dir_all(&claude_proj).unwrap();

        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let today_iso = local_iso(2026, 12, 8, 9, 15);

        fs::write(
            claude_proj.join("session.jsonl"),
            format!(
                "{}\n",
                claude_assistant_jsonl_line(&today_iso, "msg_heal", "claude-opus-5-5", 500, 250, 0, 1000)
            ),
        )
        .unwrap();

        // Synthetic spliced/corrupt token_index.json reproducing the page-aligned splice failure
        let corrupt_payload = r#"{ "jsonlFiles": { "a": { "provider": "claude",, "outputTokens": 123 } }"#;
        fs::write(cache.path().join(TOKEN_INDEX_FILENAME), corrupt_payload).unwrap();

        let res = scan_and_aggregate_local_tokens(home.path(), cache.path(), today).unwrap();
        assert_eq!(res.today_tokens.total_tokens, 1750);

        let corrupt_backup = cache.path().join(TOKEN_INDEX_CORRUPT_FILENAME);
        assert!(corrupt_backup.exists(), "corrupt backup must be created");
        assert_eq!(
            fs::read_to_string(&corrupt_backup).unwrap(),
            corrupt_payload
        );

        let rebuilt = read_token_index(cache.path());
        assert_eq!(rebuilt.jsonl_files.len(), 1);
    }

    #[test]
    fn gemini_scan_prunes_antigravity_and_bin_dirs_while_scanning_cli_chats() {
        let home = tempdir().unwrap();
        let cache = tempdir().unwrap();

        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let today_iso = local_iso(2026, 12, 8, 12, 0);

        // Antigravity-owned & bin directories containing valid-looking OTel JSONL that MUST be skipped
        let ignored_dirs = [
            home.path()
                .join(".gemini")
                .join("antigravity")
                .join("brain")
                .join("conv-1")
                .join(".system_generated")
                .join("logs"),
            home.path().join(".gemini").join("antigravity-ide").join("logs"),
            home.path()
                .join(".gemini")
                .join("antigravity-browser-profile")
                .join("cache"),
            home.path().join(".gemini").join("bin"),
        ];
        for dir in &ignored_dirs {
            fs::create_dir_all(dir).unwrap();
            fs::write(
                dir.join("transcript.jsonl"),
                format!(
                    "{{\"timestamp\":\"{today_iso}\",\"attributes\":{{\"input_token_count\":9999,\"output_token_count\":999,\"model\":\"gemini-4-carbon\"}}}}\n"
                ),
            )
            .unwrap();
        }

        // Legitimate Gemini CLI session chat JSON that MUST be scanned
        let gemini_chats = home
            .path()
            .join(".gemini")
            .join("tmp")
            .join("hash-cli")
            .join("chats");
        fs::create_dir_all(&gemini_chats).unwrap();
        fs::write(
            gemini_chats.join("chat-1.json"),
            gemini_chat_json("g_cli_1", &today_iso, "gemini-4-carbon", 2000, 300, 500, 100, 0, 2400),
        )
        .unwrap();

        let res = scan_and_aggregate_local_tokens(home.path(), cache.path(), today).unwrap();
        // Only the legitimate Gemini CLI chat (1500 non-cached + 300 output + 500 cached + 100 thoughts = 2400)
        assert_eq!(res.today_tokens.total_tokens, 2400);

        let index = read_token_index(cache.path());
        assert!(
            index.jsonl_files.is_empty(),
            "antigravity* and bin jsonl files must not be indexed: {:?}",
            index.jsonl_files.keys().collect::<Vec<_>>()
        );
        assert_eq!(index.session_json_files.len(), 1);
    }

    #[test]
    fn aggregates_calendar_week_and_multiple_calendar_months_and_backfills_legacy_v1_index() {
        let home = tempdir().unwrap();
        let cache = tempdir().unwrap();

        let claude_proj = home.path().join(".claude").join("projects").join("proj-cal");
        fs::create_dir_all(&claude_proj).unwrap();

        // Today = Tuesday 2026-12-08 (Calendar week starts Monday 2026-12-07; current month = 2026-12)
        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();

        let jsonl_path = claude_proj.join("history.jsonl");
        {
            let mut f = File::create(&jsonl_path).unwrap();
            for (id, iso, tokens) in [
                ("m_sep", local_iso(2026, 9, 15, 12, 0), 1000u64),
                ("m_oct", local_iso(2026, 10, 20, 12, 0), 2000u64),
                ("m_nov", local_iso(2026, 11, 30, 12, 0), 3000u64), // prev month
                ("m_dec_sun", local_iso(2026, 12, 6, 12, 0), 4000u64), // prev week (Sunday) but Dec
                ("m_dec_mon", local_iso(2026, 12, 7, 12, 0), 5000u64), // current week (Monday) & Dec
                ("m_dec_tue", local_iso(2026, 12, 8, 12, 0), 6000u64), // today (Tuesday) & Dec
            ] {
                writeln!(
                    f,
                    "{}",
                    claude_assistant_jsonl_line(&iso, id, "claude-opus-5-5", tokens, 0, 0, 0)
                )
                .unwrap();
            }
        }

        // Seed a legacy v1 index (indexVersion absent, byteOffset already at EOF with old months pruned)
        let file_len = fs::metadata(&jsonl_path).unwrap().len();
        let legacy_index = serde_json::json!({
            "jsonlFiles": {
                jsonl_path.to_string_lossy().to_string(): {
                    "byteOffset": file_len,
                    "lastSize": file_len,
                    "turns": {}
                }
            },
            "sessionJsonFiles": {}
        });
        fs::write(
            cache.path().join(TOKEN_INDEX_FILENAME),
            serde_json::to_string(&legacy_index).unwrap(),
        )
        .unwrap();

        let res = scan_and_aggregate_local_tokens(home.path(), cache.path(), today).unwrap();
        assert_eq!(res.today_date_key, "2026-12-08");
        assert_eq!(res.week_start_date_key, "2026-12-07");
        assert_eq!(res.current_month_key, "2026-12");

        // Today = 6000 only
        assert_eq!(res.today_tokens.total_tokens, 6000);
        // Calendar week (Mon 12-07 + Tue 12-08) = 5000 + 6000 = 11000 (excludes Sun 12-06!)
        assert_eq!(res.week_7d_tokens.total_tokens, 11000);
        // Current calendar month (Dec = 12-06 + 12-07 + 12-08) = 4000 + 5000 + 6000 = 15000 (excludes Nov 11-30!)
        assert_eq!(res.month_30d_tokens.total_tokens, 15000);

        // Historical months backfilled from v1 cache upgrade
        assert_eq!(res.monthly_buckets["2026-09"].tokens.total_tokens, 1000);
        assert_eq!(res.monthly_buckets["2026-10"].tokens.total_tokens, 2000);
        assert_eq!(res.monthly_buckets["2026-11"].tokens.total_tokens, 3000);
        assert_eq!(res.monthly_buckets["2026-12"].tokens.total_tokens, 15000);
    }

    #[test]
    fn counts_claude_message_copied_into_resumed_session_files_once() {
        let home = tempdir().unwrap();
        let cache = tempdir().unwrap();

        let claude_proj = home.path().join(".claude").join("projects").join("proj-fork");
        fs::create_dir_all(&claude_proj).unwrap();

        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap(); // Tuesday
        let monday_iso = local_iso(2026, 12, 7, 12, 0);
        let today_iso = local_iso(2026, 12, 8, 12, 0);
        let line = |iso: &str, id: &str, input: u64, output: u64| {
            format!(
                "{}\n",
                claude_assistant_jsonl_line(iso, id, "claude-opus-5-5", input, output, 0, 0)
            )
        };

        let original = claude_proj.join("original.jsonl");
        fs::write(
            &original,
            line(&monday_iso, "msg_shared", 1000, 50) + &line(&today_iso, "msg_same_day", 300, 0),
        )
        .unwrap();
        // The fork repeats both messages (one with a later timestamp and larger final usage),
        // then adds its own turn.
        fs::write(
            claude_proj.join("fork.jsonl"),
            line(&today_iso, "msg_shared", 1000, 400)
                + &line(&today_iso, "msg_same_day", 300, 0)
                + &line(&today_iso, "msg_fork_only", 20, 0),
        )
        .unwrap();

        // The second pass reads the same per-file cursors back from `token_index.json`.
        for _ in 0..2 {
            let res = scan_and_aggregate_local_tokens(home.path(), cache.path(), today).unwrap();
            assert_eq!(res.today_tokens.total_tokens, 300 + 20);
            assert_eq!(res.week_7d_tokens.total_tokens, 1400 + 300 + 20);
            assert_eq!(res.month_30d_tokens.total_tokens, 1400 + 300 + 20);
            let monday_bar = res.daily_7d.iter().find(|d| d.date_key == "2026-12-07").unwrap();
            assert_eq!(monday_bar.total_tokens, 1400);
        }
        // Per-file cursors stay intact, so a truncated file can still be re-read on its own.
        let index = read_token_index(cache.path());
        assert_eq!(index.jsonl_files[&*original.to_string_lossy()].turns.len(), 2);
    }

    #[test]
    fn counts_gemini_chat_jsonl_once_with_the_json_session_it_was_resumed_from() {
        let home = tempdir().unwrap();
        let cache = tempdir().unwrap();
        let chats = home.path().join(".gemini").join("tmp").join("proj").join("chats");
        let subagent_dir = chats.join("parent-session");
        fs::create_dir_all(&subagent_dir).unwrap();
        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let iso = local_iso(2026, 12, 8, 10, 30);
        let message = |id: &str, output: u64| {
            format!(
                r#"{{"id":"{id}","type":"gemini","timestamp":"{iso}","model":"gemini-4-carbon","tokens":{{"input":1000,"output":{output},"cached":400,"thoughts":20,"tool":5,"total":0}}}}"#
            )
        };

        // Old session (m1), then resumed into `.jsonl`: m1 copied, m2 added and re-appended once its
        // tokens are known.
        fs::write(
            chats.join("session-a.json"),
            gemini_chat_json("m1", &iso, "gemini-4-carbon", 1000, 100, 400, 20, 5, 1125),
        )
        .unwrap();
        let jsonl = chats.join("session-a.jsonl");
        fs::write(
            &jsonl,
            [
                r#"{"sessionId":"s","projectHash":"h","startTime":"x","lastUpdated":"x"}"#.to_string(),
                message("m1", 100),
                format!(r#"{{"id":"u1","type":"user","timestamp":"{iso}","content":"hi"}}"#),
                format!(r#"{{"id":"m2","type":"gemini","timestamp":"{iso}","content":"","tokens":null}}"#),
                message("m2", 200),
                r#"{"$set":{"lastUpdated":"x"}}"#.to_string(),
                r#"{"$rewindTo":"m2"}"#.to_string(),
                String::new(),
            ]
            .join("\n"),
        )
        .unwrap();
        // Subagent session, written as a full-history checkpoint.
        fs::write(
            subagent_dir.join("sub.jsonl"),
            format!("{{\"$set\":{{\"messages\":[{}]}}}}\n", message("m3", 300)),
        )
        .unwrap();

        let scan = || {
            scan_and_aggregate_local_tokens(home.path(), cache.path(), today)
                .unwrap()
                .today_tokens
        };
        let first = scan();
        assert_eq!(first.input_tokens, 3 * 600);
        assert_eq!(first.cache_read_tokens, 3 * 400);
        assert_eq!(first.output_tokens, 100 + 200 + 300 + 3 * 5);
        assert_eq!(first.thinking_tokens, 3 * 20);

        // An index written before T22.7: chat lines skipped, `.json` messages stored without ids.
        let mut index = read_token_index(cache.path());
        for cursor in index.jsonl_files.values_mut() {
            cursor.turns.clear();
            cursor.reads_gemini_chat = false;
        }
        for cursor in index.session_json_files.values_mut() {
            cursor.message_ids.clear();
        }
        write_json_atomic(&cache.path().join(TOKEN_INDEX_FILENAME), &index).unwrap();
        assert_eq!(scan(), first);
        assert_eq!(scan(), first);
    }

    #[test]
    fn keeps_claude_turns_without_ids_separate_across_files() {
        let home = tempdir().unwrap();
        let cache = tempdir().unwrap();

        let claude_proj = home.path().join(".claude").join("projects").join("proj-noid");
        fs::create_dir_all(&claude_proj).unwrap();

        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let today_iso = local_iso(2026, 12, 8, 12, 0);
        // Both lines start at byte 0, so both files produce the same `offset:0` fallback id.
        for (name, input) in [("a.jsonl", 100), ("b.jsonl", 250)] {
            fs::write(
                claude_proj.join(name),
                format!(
                    "{{\"timestamp\":\"{today_iso}\",\"message\":{{\"model\":\"claude-opus-5-5\",\"usage\":{{\"input_tokens\":{input}}}}}}}\n"
                ),
            )
            .unwrap();
        }

        let res = scan_and_aggregate_local_tokens(home.path(), cache.path(), today).unwrap();
        assert_eq!(res.today_tokens.total_tokens, 350);
    }

    #[test]
    fn splits_claude_ephemeral_1h_cache_creation_tokens_without_double_counting() {
        let fallback = NaiveDate::from_ymd_opt(2026, 12, 10).unwrap();
        let line_with_1h = r#"{"type":"assistant","timestamp":"2026-12-10T02:00:00Z","message":{"id":"m1","model":"claude-opus-5-5-20261001","usage":{"input_tokens":100,"output_tokens":50,"cache_creation_input_tokens":1000,"cache_creation":{"ephemeral_5m_input_tokens":400,"ephemeral_1h_input_tokens":600},"cache_read_input_tokens":200}}}"#;
        let (_, turn) = parse_claude_jsonl_line(line_with_1h, 0, fallback).expect("parsed");
        assert_eq!(turn.tokens.input_tokens, 100);
        assert_eq!(turn.tokens.output_tokens, 50);
        assert_eq!(turn.tokens.cache_write_tokens, 400);
        assert_eq!(turn.tokens.cache_write_1h_tokens, 600);
        assert_eq!(turn.tokens.cache_read_tokens, 200);
        assert_eq!(turn.tokens.total_tokens, 1350);

        // When `ephemeral_5m_input_tokens` is omitted, derive 5m = total - 1h.
        let line_derived = r#"{"type":"assistant","timestamp":"2026-12-10T02:00:00Z","message":{"id":"m2","model":"claude-opus-5-5","usage":{"input_tokens":10,"output_tokens":20,"cache_creation_input_tokens":500,"cache_creation":{"ephemeral_1h_input_tokens":300}}}}"#;
        let (_, turn2) = parse_claude_jsonl_line(line_derived, 0, fallback).expect("parsed");
        assert_eq!(turn2.tokens.cache_write_tokens, 200);
        assert_eq!(turn2.tokens.cache_write_1h_tokens, 300);
        assert_eq!(turn2.tokens.total_tokens, 530);
    }

    #[test]
    fn merging_split_and_unsplit_cache_writes_counts_them_once() {
        let merged = |a: (u64, u64), b: (u64, u64)| {
            let mut bucket = TokenBucket::new_with_1h_cache(10, 20, a.0, a.1, 30, 0);
            bucket.max_assign(&TokenBucket::new_with_1h_cache(10, 25, b.0, b.1, 30, 0));
            assert_eq!(bucket.output_tokens, 25);
            assert_eq!(
                bucket.total_tokens,
                65 + bucket.cache_write_tokens + bucket.cache_write_1h_tokens
            );
            (bucket.cache_write_tokens, bucket.cache_write_1h_tokens)
        };
        // Same message with and without the 5m/1h split, in either order.
        assert_eq!(merged((1000, 0), (0, 1000)), (0, 1000));
        assert_eq!(merged((0, 1000), (1000, 0)), (0, 1000));
        assert_eq!(merged((1000, 0), (300, 700)), (300, 700));
        // A streaming update with a larger total wins as a whole.
        assert_eq!(merged((300, 700), (500, 900)), (500, 900));
        assert_eq!(merged((0, 0), (400, 0)), (400, 0));
    }

    #[test]
    #[ignore = "reads real local %USERPROFILE% and a copy of %APPDATA% token_index.json; run manually only"]
    fn live_local_corrupt_index_recovery_smoke() {
        let home = PathBuf::from(std::env::var_os("USERPROFILE").expect("USERPROFILE"));
        let appdata = PathBuf::from(std::env::var_os("APPDATA").expect("APPDATA"));
        let real_index = appdata
            .join("com.usagepulse.desktop")
            .join(TOKEN_INDEX_FILENAME);
        assert!(real_index.exists(), "real token_index.json must exist");

        let scratch_cache = tempdir().unwrap();
        let copy_index = scratch_cache.path().join(TOKEN_INDEX_FILENAME);
        fs::copy(&real_index, &copy_index).expect("copy corrupt index");

        let today = Local::now().date_naive();
        let t0 = std::time::Instant::now();
        let first = scan_and_aggregate_local_tokens(&home, scratch_cache.path(), today)
            .expect("first scan recovers corrupt index");
        let first_ms = t0.elapsed().as_millis();

        let t1 = std::time::Instant::now();
        let second = scan_and_aggregate_local_tokens(&home, scratch_cache.path(), today)
            .expect("second incremental scan succeeds");
        let second_ms = t1.elapsed().as_millis();

        assert!(
            scratch_cache.path().join(TOKEN_INDEX_CORRUPT_FILENAME).exists(),
            "token_index.json.corrupt must be created"
        );
        let rebuilt_raw = fs::read_to_string(&copy_index).expect("rebuilt index readable");
        let rebuilt: TokenScanIndex = serde_json::from_str(&rebuilt_raw).expect("valid JSON");
        assert!(
            rebuilt
                .jsonl_files
                .keys()
                .all(|k| !k.to_ascii_lowercase().contains("\\.gemini\\antigravity")),
            "antigravity dirs must be excluded from index"
        );
        assert!(first.today_tokens.total_tokens > 0);
        assert!(first.week_7d_tokens.total_tokens > 0);
        assert!(first.month_30d_tokens.total_tokens > 0);
        assert_eq!(first.month_30d_tokens.total_tokens, second.month_30d_tokens.total_tokens);

        println!(
            "live recovery OK: first={first_ms}ms, second={second_ms}ms, today={}, 7d={}, 30d={}, indexed_jsonl={}, indexed_sessions={}",
            first.today_tokens.total_tokens,
            first.week_7d_tokens.total_tokens,
            first.month_30d_tokens.total_tokens,
            rebuilt.jsonl_files.len(),
            rebuilt.session_json_files.len()
        );
    }
}
