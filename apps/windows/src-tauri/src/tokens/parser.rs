use crate::models::{ProviderType, TokenBucket};
use crate::storage::{read_json_or_default, write_json_atomic, StorageError};
use chrono::{DateTime, Datelike, Duration as ChronoDuration, Local, NaiveDate, TimeZone, Weekday};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

const TOKEN_INDEX_FILENAME: &str = "token_index.json";
const RETENTION_DAYS: i64 = 45;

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
    pub jsonl_files: HashMap<String, JsonlFileCursor>,
    #[serde(default)]
    pub session_json_files: HashMap<String, JsonSessionCursor>,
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
    pub today_tokens: TokenBucket,
    pub week_7d_tokens: TokenBucket,
    pub month_30d_tokens: TokenBucket,
    pub today_by_model: BTreeMap<String, (ProviderType, TokenBucket)>,
    pub week_7d_by_model: BTreeMap<String, (ProviderType, TokenBucket)>,
    pub month_30d_by_model: BTreeMap<String, (ProviderType, TokenBucket)>,
    pub daily_7d: Vec<RawDailyTokenSummary>,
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

pub fn scan_and_aggregate_local_tokens(
    home_dir: &Path,
    cache_dir: &Path,
    today_local: NaiveDate,
) -> Result<AggregatedTokenUsage, StorageError> {
    let index_path = cache_dir.join(TOKEN_INDEX_FILENAME);
    let mut index: TokenScanIndex = read_json_or_default(&index_path)?;
    let mut index_dirty = false;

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
    let gemini_root = home_dir.join(".gemini");
    if gemini_root.exists() {
        for entry in WalkDir::new(&gemini_root)
            .follow_links(false)
            .into_iter()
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

    // Aggregate across Today, Rolling 7d (`WTFSSMT`), and Rolling 30d
    let today_key = today_local.format("%Y-%m-%d").to_string();
    let start_7d_key = (today_local - ChronoDuration::days(6))
        .format("%Y-%m-%d")
        .to_string();
    let start_30d_key = (today_local - ChronoDuration::days(29))
        .format("%Y-%m-%d")
        .to_string();

    let mut today_tokens = TokenBucket::default();
    let mut week_7d_tokens = TokenBucket::default();
    let mut month_30d_tokens = TokenBucket::default();

    let mut today_by_model: BTreeMap<String, (ProviderType, TokenBucket)> = BTreeMap::new();
    let mut week_7d_by_model: BTreeMap<String, (ProviderType, TokenBucket)> = BTreeMap::new();
    let mut month_30d_by_model: BTreeMap<String, (ProviderType, TokenBucket)> = BTreeMap::new();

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
        if turn.date_key >= start_30d_key {
            month_30d_tokens.add_assign(&turn.tokens);
            let entry = month_30d_by_model
                .entry(turn.model_id.clone())
                .or_insert_with(|| (turn.provider, TokenBucket::default()));
            entry.1.add_assign(&turn.tokens);
        }
        if turn.date_key >= start_7d_key {
            week_7d_tokens.add_assign(&turn.tokens);
            let entry = week_7d_by_model
                .entry(turn.model_id.clone())
                .or_insert_with(|| (turn.provider, TokenBucket::default()));
            entry.1.add_assign(&turn.tokens);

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

    let daily_7d: Vec<RawDailyTokenSummary> = daily_map.into_values().collect();
    let _ = PathBuf::from(&today_key); // silence unused warning if any
    let _ = Local.from_utc_datetime(&today_local.and_hms_opt(0, 0, 0).unwrap());

    Ok(AggregatedTokenUsage {
        today_date_key: today_key,
        today_tokens,
        week_7d_tokens,
        month_30d_tokens,
        today_by_model,
        week_7d_by_model,
        month_30d_by_model,
        daily_7d,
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
}
