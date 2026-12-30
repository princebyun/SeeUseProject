//! Parses single records of the Claude Code and Gemini CLI logs into token turns.

use crate::models::{ProviderType, TokenBucket};
use crate::tokens::index::{format_date_key, RecordedTokenTurn};
use chrono::{DateTime, Local, NaiveDate};
use serde_json::Value;

/// Prefix of the fallback id for Claude lines without any id; unique only within one file.
const CLAUDE_OFFSET_ID_PREFIX: &str = "offset:";
/// Same for Gemini records without any id.
const GEMINI_OFFSET_ID_PREFIX: &str = "otel_offset:";

/// `true` when `id` names a message only within its own file, so it is never merged across files.
pub(super) fn is_file_local_id(id: &str) -> bool {
    id.is_empty()
        || id.starts_with(CLAUDE_OFFSET_ID_PREFIX)
        || id.starts_with(GEMINI_OFFSET_ID_PREFIX)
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

pub(super) fn parse_claude_jsonl_line(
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
pub(super) fn parse_gemini_chat_message(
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
pub(super) fn parse_gemini_jsonl_line(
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
