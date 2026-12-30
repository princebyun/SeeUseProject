//! Index of the counted token turns and of how far each log file was read.
//!
//! Claude Code deletes its own logs after a while (30 days by default), so for older months the
//! index is the only record left. It is therefore migrated between versions and never discarded.

use crate::models::{ProviderType, TokenBucket};
use crate::storage::{read_json_or_quarantine, write_json_compact_atomic, StorageError};
use chrono::{Duration as ChronoDuration, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub(crate) const TOKEN_INDEX_FILENAME: &str = "token_index.json";
pub(super) const TOKEN_INDEX_CORRUPT_FILENAME: &str = "token_index.json.corrupt";
/// Raise it when files have to be read again; [`TokenScanIndex::load`] then migrates older indexes.
const CURRENT_INDEX_VERSION: u32 = 2;
const RETENTION_DAYS: i64 = 400;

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

impl TokenScanIndex {
    fn fresh() -> Self {
        Self {
            index_version: CURRENT_INDEX_VERSION,
            ..Self::default()
        }
    }

    /// Reads the saved index. The flag tells whether it differs from the file and should be saved.
    pub fn load(cache_dir: &Path) -> Result<(Self, bool), StorageError> {
        let path = cache_dir.join(TOKEN_INDEX_FILENAME);
        let (mut index, recovered) =
            read_json_or_quarantine(&path, TOKEN_INDEX_CORRUPT_FILENAME, Self::fresh)?;
        if index.index_version == CURRENT_INDEX_VERSION {
            return Ok((index, recovered));
        }
        // Written by an older version, or by a newer one before a downgrade.
        let backup = cache_dir.join(backup_filename(index.index_version));
        if !backup.exists() {
            fs::copy(&path, &backup)?;
        }
        index.migrate();
        Ok((index, true))
    }

    /// Log files that still exist are read again from the start; turns of deleted ones are kept.
    fn migrate(&mut self) {
        for (path, cursor) in &mut self.jsonl_files {
            if Path::new(path).exists() {
                *cursor = JsonlFileCursor::default();
            }
        }
        for (path, cursor) in &mut self.session_json_files {
            if Path::new(path).exists() {
                *cursor = JsonSessionCursor::default();
            }
        }
        self.index_version = CURRENT_INDEX_VERSION;
    }

    pub fn save(&self, cache_dir: &Path) -> Result<(), StorageError> {
        write_json_compact_atomic(&cache_dir.join(TOKEN_INDEX_FILENAME), self)
    }

    /// Drops turns older than `RETENTION_DAYS`. Returns whether there were any.
    pub fn prune(&mut self, today_local: NaiveDate) -> bool {
        let cutoff = format_date_key(today_local - ChronoDuration::days(RETENTION_DAYS));
        let mut pruned = false;
        for cursor in self.jsonl_files.values_mut() {
            let before = cursor.turns.len();
            cursor.turns.retain(|_, turn| turn.date_key >= cutoff);
            pruned |= cursor.turns.len() != before;
        }
        pruned
    }
}

pub(super) fn backup_filename(version: u32) -> String {
    format!("token_index.v{version}.bak.json")
}

pub(super) fn format_date_key(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}
