use crate::models::{ProviderType, TokenBucket};
use crate::storage::{write_json_atomic, StorageError};
use chrono::{DateTime, Datelike, Duration as ChronoDuration, Local, NaiveDate, TimeZone, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;
use walkdir::{DirEntry, WalkDir};

const TOKEN_INDEX_FILENAME: &str = "token_index.json";
const TOKEN_INDEX_CORRUPT_FILENAME: &str = "token_index.json.corrupt";
const CURRENT_INDEX_VERSION: u32 = 2;
const RETENTION_DAYS: i64 = 400;

static TOKEN_SCAN_LOCK: Mutex<()> = Mutex::new(());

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
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonSessionCursor {
    pub last_size: u64,
    pub modified_ms: u128,
    #[serde(default)]
    pub turns: Vec<RecordedTokenTurn>,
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
pub struct MonthlyTokenUsage {
    pub tokens: TokenBucket,
    pub by_model: BTreeMap<String, (ProviderType, TokenBucket)>,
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
    pub by_model: BTreeMap<String, (ProviderType, TokenBucket)>,
}

#[derive(Debug, Clone)]
pub struct AggregatedTokenUsage {
    pub today_date_key: String,
    pub week_start_date_key: String,
    pub current_month_key: String,
    pub today_tokens: TokenBucket,
    pub week_7d_tokens: TokenBucket,
    pub month_30d_tokens: TokenBucket,
    pub today_by_model: BTreeMap<String, (ProviderType, TokenBucket)>,
    pub week_7d_by_model: BTreeMap<String, (ProviderType, TokenBucket)>,
    pub month_30d_by_model: BTreeMap<String, (ProviderType, TokenBucket)>,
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
    existing.tokens.input_tokens = existing
        .tokens
        .input_tokens
        .max(incoming.tokens.input_tokens);
    existing.tokens.output_tokens = existing
        .tokens
        .output_tokens
        .max(incoming.tokens.output_tokens);
    existing.tokens.cache_write_tokens = existing
        .tokens
        .cache_write_tokens
        .max(incoming.tokens.cache_write_tokens);
    existing.tokens.cache_read_tokens = existing
        .tokens
        .cache_read_tokens
        .max(incoming.tokens.cache_read_tokens);
    existing.tokens.thinking_tokens = existing
        .tokens
        .thinking_tokens
        .max(incoming.tokens.thinking_tokens);
    existing.tokens.recompute_total();
}

fn parse_claude_jsonl_line(
    line: &str,
    line_byte_start: u64,
    fallback_date: NaiveDate,
) -> Option<(String, RecordedTokenTurn)> {
    let val: Value = serde_json::from_str(line).ok()?;
    let message = val.get("message").unwrap_or(&val);
    let usage = message.get("usage").or_else(|| val.get("usage"))?;

    let input_tokens = usage
        .get("input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output_tokens = usage
        .get("output_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_write_tokens = usage
        .get("cache_creation_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_read_tokens = usage
        .get("cache_read_input_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let thinking_tokens = usage
        .get("thinking_tokens")
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let mut bucket = TokenBucket {
        input_tokens,
        output_tokens,
        cache_write_tokens,
        cache_read_tokens,
        thinking_tokens,
        total_tokens: 0,
    };
    bucket.recompute_total();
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
        .unwrap_or_else(|| format!("offset:{line_byte_start}"));

    let ts = val
        .get("timestamp")
        .and_then(Value::as_str)
        .or_else(|| message.get("timestamp").and_then(Value::as_str));
    let local_date = parse_timestamp_to_local_date(ts, fallback_date);

    Some((
        dedup_id,
        RecordedTokenTurn {
            date_key: local_date.format("%Y-%m-%d").to_string(),
            provider: ProviderType::Claude,
            model_id,
            tokens: bucket,
        },
    ))
}

fn parse_gemini_otel_jsonl_line(
    line: &str,
    line_byte_start: u64,
    fallback_date: NaiveDate,
) -> Option<(String, RecordedTokenTurn)> {
    let val: Value = serde_json::from_str(line).ok()?;
    let attrs = val.get("attributes").unwrap_or(&val);

    let raw_input = attrs
        .get("input_token_count")
        .or_else(|| attrs.get("gen_ai.usage.input_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let output_tokens = attrs
        .get("output_token_count")
        .or_else(|| attrs.get("gen_ai.usage.output_tokens"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let cache_read_tokens = attrs
        .get("cached_content_token_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let thinking_tokens = attrs
        .get("thoughts_token_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let tool_tokens = attrs
        .get("tool_token_count")
        .and_then(Value::as_u64)
        .unwrap_or(0);

    let non_cached_input = raw_input.saturating_sub(cache_read_tokens);
    let mut bucket = TokenBucket {
        input_tokens: non_cached_input,
        output_tokens: output_tokens.saturating_add(tool_tokens),
        cache_write_tokens: 0,
        cache_read_tokens,
        thinking_tokens,
        total_tokens: 0,
    };
    bucket.recompute_total();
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
        .unwrap_or_else(|| format!("otel_offset:{line_byte_start}"));

    let ts = val
        .get("timestamp")
        .or_else(|| attrs.get("timestamp"))
        .and_then(Value::as_str);
    let local_date = parse_timestamp_to_local_date(ts, fallback_date);

    Some((
        dedup_id,
        RecordedTokenTurn {
            date_key: local_date.format("%Y-%m-%d").to_string(),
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
            let parsed_turn = match provider {
                ProviderType::Claude => parse_claude_jsonl_line(trimmed, abs_line_start, fallback_date),
                ProviderType::Gemini => {
                    parse_gemini_otel_jsonl_line(trimmed, abs_line_start, fallback_date)
                }
            };
            if let Some((dedup_id, turn)) = parsed_turn {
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

    if size == cursor.last_size && mtime_ms == cursor.modified_ms && size > 0 {
        return false; // Unchanged session file -> O(1) skip
    }

    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(doc) = serde_json::from_str::<Value>(&raw) else {
        return false;
    };

    let mut extracted = Vec::new();
    if let Some(messages) = doc.get("messages").and_then(Value::as_array) {
        for msg in messages {
            let msg_type = msg.get("type").and_then(Value::as_str).unwrap_or_default();
            if msg_type != "gemini" && msg.get("tokens").is_none() {
                continue;
            }
            let Some(tokens_obj) = msg.get("tokens") else {
                continue;
            };

            let raw_input = tokens_obj
                .get("input")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let output = tokens_obj
                .get("output")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let cached = tokens_obj
                .get("cached")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let thoughts = tokens_obj
                .get("thoughts")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let tool = tokens_obj
                .get("tool")
                .and_then(Value::as_u64)
                .unwrap_or(0);

            let non_cached_input = raw_input.saturating_sub(cached);
            let mut bucket = TokenBucket {
                input_tokens: non_cached_input,
                output_tokens: output.saturating_add(tool),
                cache_write_tokens: 0,
                cache_read_tokens: cached,
                thinking_tokens: thoughts,
                total_tokens: 0,
            };
            bucket.recompute_total();
            if bucket.total_tokens == 0 {
                continue;
            }

            let model_id = msg
                .get("model")
                .and_then(Value::as_str)
                .unwrap_or("gemini-3.1-pro")
                .to_string();
            let ts = msg.get("timestamp").and_then(Value::as_str);
            let local_date = parse_timestamp_to_local_date(ts, fallback_date);

            extracted.push(RecordedTokenTurn {
                date_key: local_date.format("%Y-%m-%d").to_string(),
                provider: ProviderType::Gemini,
                model_id,
                tokens: bucket,
            });
        }
    }

    cursor.last_size = size;
    cursor.modified_ms = mtime_ms;
    cursor.turns = extracted;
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
    if !index_path.exists() {
        return Ok((fresh_token_index(), false));
    }
    let raw = fs::read(index_path)?;
    if raw.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok((fresh_token_index(), false));
    }
    match serde_json::from_slice::<TokenScanIndex>(&raw) {
        Ok(index) => {
            if index.index_version < CURRENT_INDEX_VERSION {
                // Rebuild once so older 45-day-pruned caches backfill historical calendar months.
                return Ok((fresh_token_index(), true));
            }
            Ok((index, false))
        }
        Err(parse_err) => {
            let corrupt_path = index_path.with_file_name(TOKEN_INDEX_CORRUPT_FILENAME);
            if corrupt_path.exists() {
                let _ = fs::remove_file(&corrupt_path);
            }
            if let Err(rename_err) = fs::rename(index_path, &corrupt_path) {
                // Fallback if rename fails on a locked/cross-device path
                let _ = fs::copy(index_path, &corrupt_path);
                let _ = fs::remove_file(index_path);
                eprintln!(
                    "[UsagePulse] token_index.json parse failed ({parse_err}); rename fallback used ({rename_err}), rebuilding cache"
                );
            } else {
                eprintln!(
                    "[UsagePulse] token_index.json parse failed ({parse_err}); moved aside to {TOKEN_INDEX_CORRUPT_FILENAME} and rebuilding cache"
                );
            }
            Ok((fresh_token_index(), true))
        }
    }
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

    // 2. Scan Gemini CLI session chats (`~/.gemini/tmp/**/chats/*.json`) & OTel `.jsonl`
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
    let retention_cutoff = (today_local - ChronoDuration::days(RETENTION_DAYS))
        .format("%Y-%m-%d")
        .to_string();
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
    let today_key = today_local.format("%Y-%m-%d").to_string();
    let days_from_monday = today_local.weekday().num_days_from_monday() as i64;
    let week_start_date_key = (today_local - ChronoDuration::days(days_from_monday))
        .format("%Y-%m-%d")
        .to_string();
    let current_month_key = today_local.format("%Y-%m").to_string();
    let start_7d_key = (today_local - ChronoDuration::days(6))
        .format("%Y-%m-%d")
        .to_string();

    let mut today_tokens = TokenBucket::default();
    let mut week_7d_tokens = TokenBucket::default();

    let mut today_by_model: BTreeMap<String, (ProviderType, TokenBucket)> = BTreeMap::new();
    let mut week_7d_by_model: BTreeMap<String, (ProviderType, TokenBucket)> = BTreeMap::new();
    let mut monthly_buckets: BTreeMap<String, MonthlyTokenUsage> = BTreeMap::new();
    monthly_buckets.entry(current_month_key.clone()).or_default();

    let mut daily_map: BTreeMap<String, RawDailyTokenSummary> = BTreeMap::new();
    for offset in (0..7).rev() {
        let d = today_local - ChronoDuration::days(offset);
        let key = d.format("%Y-%m-%d").to_string();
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
            let month_entry = monthly_buckets
                .entry(month_key.to_string())
                .or_default();
            month_entry.tokens.add_assign(&turn.tokens);
            let m_model = month_entry
                .by_model
                .entry(turn.model_id.clone())
                .or_insert_with(|| (turn.provider, TokenBucket::default()));
            m_model.1.add_assign(&turn.tokens);
        }
        if turn.date_key >= week_start_date_key {
            week_7d_tokens.add_assign(&turn.tokens);
            let entry = week_7d_by_model
                .entry(turn.model_id.clone())
                .or_insert_with(|| (turn.provider, TokenBucket::default()));
            entry.1.add_assign(&turn.tokens);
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
                let dm = day_bar
                    .by_model
                    .entry(turn.model_id.clone())
                    .or_insert_with(|| (turn.provider, TokenBucket::default()));
                dm.1.add_assign(&turn.tokens);
            }
        }
        if turn.date_key == today_key {
            today_tokens.add_assign(&turn.tokens);
            let entry = today_by_model
                .entry(turn.model_id.clone())
                .or_insert_with(|| (turn.provider, TokenBucket::default()));
            entry.1.add_assign(&turn.tokens);
        }
    };

    for cursor in index.jsonl_files.values() {
        for turn in cursor.turns.values() {
            absorb_turn(turn);
        }
    }
    for cursor in index.session_json_files.values() {
        for turn in &cursor.turns {
            absorb_turn(turn);
        }
    }

    let current_month_usage = monthly_buckets
        .get(&current_month_key)
        .cloned()
        .unwrap_or_default();

    let daily_7d: Vec<RawDailyTokenSummary> = daily_map.into_values().collect();
    let _ = PathBuf::from(&today_key); // silence unused warning if any
    let _ = Local.from_utc_datetime(&today_local.and_hms_opt(0, 0, 0).unwrap());

    Ok(AggregatedTokenUsage {
        today_date_key: today_key,
        week_start_date_key,
        current_month_key,
        today_tokens,
        week_7d_tokens,
        month_30d_tokens: current_month_usage.tokens,
        today_by_model,
        week_7d_by_model,
        month_30d_by_model: current_month_usage.by_model,
        daily_7d,
        monthly_buckets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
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
        let today_iso = Local
            .with_ymd_and_hms(2026, 12, 8, 10, 30, 0)
            .single()
            .unwrap()
            .to_rfc3339();

        let jsonl_path = claude_proj.join("session1.jsonl");
        {
            let mut f = File::create(&jsonl_path).unwrap();
            // Streaming chunk 1 + final chunk 2 for same message id `msg_01` (must deduplicate to max!)
            writeln!(
                f,
                r#"{{"type":"assistant","timestamp":"{today_iso}","message":{{"id":"msg_01","model":"claude-opus-5-5-20261001","usage":{{"input_tokens":1000,"output_tokens":50,"cache_creation_input_tokens":2000,"cache_read_input_tokens":5000}}}}}}"#
            )
            .unwrap();
            writeln!(
                f,
                r#"{{"type":"assistant","timestamp":"{today_iso}","message":{{"id":"msg_01","model":"claude-opus-5-5-20261001","usage":{{"input_tokens":1000,"output_tokens":400,"cache_creation_input_tokens":2000,"cache_read_input_tokens":5000}}}}}}"#
            )
            .unwrap();
            // Partial incomplete line without `\n` -> must NOT advance byte_offset past it yet!
            write!(f, r#"{{"type":"assistant","timestamp":"{today_iso}","message":{{"id":"msg_02""#).unwrap();
        }

        // Gemini session JSON with `cached` inside `input` and `thoughts`
        fs::write(
            gemini_chats.join("session-1.json"),
            format!(
                r#"{{
                  "messages": [
                    {{
                      "id": "g_01",
                      "type": "gemini",
                      "timestamp": "{today_iso}",
                      "model": "gemini-4-carbon",
                      "tokens": {{
                        "input": 10000,
                        "output": 500,
                        "cached": 8000,
                        "thoughts": 300,
                        "tool": 100,
                        "total": 10900
                      }}
                    }}
                  ]
                }}"#
            ),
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
        let today_iso = Local
            .with_ymd_and_hms(2026, 12, 8, 11, 0, 0)
            .single()
            .unwrap()
            .to_rfc3339();

        for idx in 0..4 {
            let mut f = File::create(claude_proj.join(format!("sess_{idx}.jsonl"))).unwrap();
            for turn in 0..10 {
                writeln!(
                    f,
                    r#"{{"type":"assistant","timestamp":"{today_iso}","message":{{"id":"msg_{idx}_{turn}","model":"claude-opus-5-5","usage":{{"input_tokens":100,"output_tokens":50,"cache_creation_input_tokens":20,"cache_read_input_tokens":30}}}}}}"#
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
        let raw_index = fs::read_to_string(cache_concurrent.path().join(TOKEN_INDEX_FILENAME))
            .expect("index exists");
        let parsed: TokenScanIndex = serde_json::from_str(&raw_index).expect("valid index JSON");
        assert_eq!(parsed.jsonl_files.len(), 4);
    }

    #[test]
    fn corrupt_token_index_is_quarantined_and_rebuilt() {
        let home = tempdir().unwrap();
        let cache = tempdir().unwrap();

        let claude_proj = home.path().join(".claude").join("projects").join("proj-heal");
        fs::create_dir_all(&claude_proj).unwrap();

        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let today_iso = Local
            .with_ymd_and_hms(2026, 12, 8, 9, 15, 0)
            .single()
            .unwrap()
            .to_rfc3339();

        fs::write(
            claude_proj.join("session.jsonl"),
            format!(
                "{{\"type\":\"assistant\",\"timestamp\":\"{today_iso}\",\"message\":{{\"id\":\"msg_heal\",\"model\":\"claude-opus-5-5\",\"usage\":{{\"input_tokens\":500,\"output_tokens\":250,\"cache_creation_input_tokens\":0,\"cache_read_input_tokens\":1000}}}}}}\n"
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

        let rebuilt_raw = fs::read_to_string(cache.path().join(TOKEN_INDEX_FILENAME)).unwrap();
        let rebuilt: TokenScanIndex = serde_json::from_str(&rebuilt_raw).expect("rebuilt valid JSON");
        assert_eq!(rebuilt.jsonl_files.len(), 1);
    }

    #[test]
    fn gemini_scan_prunes_antigravity_and_bin_dirs_while_scanning_cli_chats() {
        let home = tempdir().unwrap();
        let cache = tempdir().unwrap();

        let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
        let today_iso = Local
            .with_ymd_and_hms(2026, 12, 8, 12, 0, 0)
            .single()
            .unwrap()
            .to_rfc3339();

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
            format!(
                r#"{{
                  "messages": [
                    {{
                      "id": "g_cli_1",
                      "type": "gemini",
                      "timestamp": "{today_iso}",
                      "model": "gemini-4-carbon",
                      "tokens": {{
                        "input": 2000,
                        "output": 300,
                        "cached": 500,
                        "thoughts": 100,
                        "tool": 0,
                        "total": 2400
                      }}
                    }}
                  ]
                }}"#
            ),
        )
        .unwrap();

        let res = scan_and_aggregate_local_tokens(home.path(), cache.path(), today).unwrap();
        // Only the legitimate Gemini CLI chat (1500 non-cached + 300 output + 500 cached + 100 thoughts = 2400)
        assert_eq!(res.today_tokens.total_tokens, 2400);

        let index_raw = fs::read_to_string(cache.path().join(TOKEN_INDEX_FILENAME)).unwrap();
        let index: TokenScanIndex = serde_json::from_str(&index_raw).unwrap();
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
        let mk_iso = |y: i32, m: u32, d: u32| {
            Local
                .with_ymd_and_hms(y, m, d, 12, 0, 0)
                .single()
                .unwrap()
                .to_rfc3339()
        };

        let jsonl_path = claude_proj.join("history.jsonl");
        {
            let mut f = File::create(&jsonl_path).unwrap();
            for (id, iso, tokens) in [
                ("m_sep", mk_iso(2026, 9, 15), 1000u64),
                ("m_oct", mk_iso(2026, 10, 20), 2000u64),
                ("m_nov", mk_iso(2026, 11, 30), 3000u64), // prev month
                ("m_dec_sun", mk_iso(2026, 12, 6), 4000u64), // prev week (Sunday) but Dec
                ("m_dec_mon", mk_iso(2026, 12, 7), 5000u64), // current week (Monday) & Dec
                ("m_dec_tue", mk_iso(2026, 12, 8), 6000u64), // today (Tuesday) & Dec
            ] {
                writeln!(
                    f,
                    r#"{{"type":"assistant","timestamp":"{iso}","message":{{"id":"{id}","model":"claude-opus-5-5","usage":{{"input_tokens":{tokens},"output_tokens":0,"cache_creation_input_tokens":0,"cache_read_input_tokens":0}}}}}}"#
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
