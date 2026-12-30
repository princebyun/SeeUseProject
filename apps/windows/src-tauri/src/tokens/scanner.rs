//! Reads new records of the local Claude Code and Gemini CLI logs into the token index.

use crate::models::ProviderType;
use crate::storage::StorageError;
use crate::tokens::index::{
    JsonSessionCursor, JsonlFileCursor, RecordedTokenTurn, TokenScanIndex,
};
use crate::tokens::log_lines::{
    parse_claude_jsonl_line, parse_gemini_chat_message, parse_gemini_jsonl_line,
};
use crate::tokens::usage::{aggregate_usage, AggregatedTokenUsage};
use chrono::{Local, NaiveDate};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};
use walkdir::{DirEntry, WalkDir};

/// Callers within this time share one scan.
const SCAN_TTL: Duration = Duration::from_secs(5);
/// The index file has several MB and changes with every scan while a CLI is in use. A crash loses
/// nothing: the next start reads the logs again from the last saved position.
const SAVE_INTERVAL: Duration = Duration::from_secs(5 * 60);

struct LatestScan {
    scanned_at: Instant,
    today_local: NaiveDate,
    usage: AggregatedTokenUsage,
}

#[derive(Default)]
struct ScannerState {
    index: Option<TokenScanIndex>,
    unsaved: bool,
    saved_at: Option<Instant>,
    latest: Option<LatestScan>,
}

/// Keeps the token index in memory between scans.
#[derive(Default)]
pub struct LocalTokenScanner {
    state: Mutex<ScannerState>,
}

impl LocalTokenScanner {
    /// Token usage of the local logs in `home_dir`; the index is stored in `cache_dir`.
    pub fn usage(
        &self,
        home_dir: &Path,
        cache_dir: &Path,
        today_local: NaiveDate,
    ) -> Result<AggregatedTokenUsage, StorageError> {
        self.usage_at(home_dir, cache_dir, today_local, Instant::now())
    }

    pub(super) fn usage_at(
        &self,
        home_dir: &Path,
        cache_dir: &Path,
        today_local: NaiveDate,
        now: Instant,
    ) -> Result<AggregatedTokenUsage, StorageError> {
        let mut guard = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let state = &mut *guard;
        if let Some(latest) = &state.latest {
            if latest.today_local == today_local && now - latest.scanned_at < SCAN_TTL {
                return Ok(latest.usage.clone());
            }
        }

        let index = match &mut state.index {
            Some(index) => index,
            empty => {
                let (loaded, needs_save) = TokenScanIndex::load(cache_dir)?;
                state.unsaved = needs_save;
                empty.insert(loaded)
            }
        };
        state.unsaved |= scan_logs(home_dir, index);
        state.unsaved |= index.prune(today_local);

        let is_save_due = state.saved_at.is_none_or(|at| now - at >= SAVE_INTERVAL);
        if state.unsaved && is_save_due {
            match index.save(cache_dir) {
                Ok(()) => {
                    state.unsaved = false;
                    state.saved_at = Some(now);
                }
                // The counted values are complete in memory; the next scan tries again.
                Err(err) => {
                    crate::diagnostics::log(format_args!("token index write failed: {err}"))
                }
            }
        }

        let usage = aggregate_usage(index, today_local);
        state.latest = Some(LatestScan {
            scanned_at: now,
            today_local,
            usage: usage.clone(),
        });
        Ok(usage)
    }
}

/// Returns whether `index` changed.
fn scan_logs(home_dir: &Path, index: &mut TokenScanIndex) -> bool {
    let mut changed = false;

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
                    changed = true;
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
                            changed = true;
                        }
                    }
                }
                Some("jsonl") => {
                    let key = path.to_string_lossy().into_owned();
                    let cursor = index.jsonl_files.entry(key).or_default();
                    if scan_jsonl_file_incremental(path, ProviderType::Gemini, cursor) {
                        changed = true;
                    }
                }
                _ => {}
            }
        }
    }

    changed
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
