//! End-to-end tests: log files in, summed usage and index file out.

use crate::models::{ProviderType, TokenBucket};
use crate::storage::{write_json_atomic, StorageError};
use crate::test_support::{
    claude_assistant_jsonl_line, gemini_chat_json, local_iso, read_token_index,
};
use crate::tokens::index::{
    backup_filename, JsonlFileCursor, RecordedTokenTurn, TokenScanIndex,
    TOKEN_INDEX_CORRUPT_FILENAME, TOKEN_INDEX_FILENAME,
};
use crate::tokens::log_lines::parse_claude_jsonl_line;
use crate::tokens::scanner::LocalTokenScanner;
use crate::tokens::usage::AggregatedTokenUsage;
use chrono::{Local, NaiveDate};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tempfile::tempdir;

/// One scan by a newly started app.
fn scan_and_aggregate_local_tokens(
    home_dir: &Path,
    cache_dir: &Path,
    today_local: NaiveDate,
) -> Result<AggregatedTokenUsage, StorageError> {
    LocalTokenScanner::default().usage(home_dir, cache_dir, today_local)
}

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
    let scanner = Arc::new(LocalTokenScanner::default());
    let mut handles = Vec::new();
    for _ in 0..8 {
        let scanner = Arc::clone(&scanner);
        let h = Arc::clone(&home_arc);
        let c = Arc::clone(&cache_arc);
        handles.push(std::thread::spawn(move || {
            scanner.usage(&h, &c, today).unwrap()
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
fn migration_keeps_turns_of_deleted_logs_and_backs_up_the_old_index() {
    let home = tempdir().unwrap();
    let cache = tempdir().unwrap();
    let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
    let project = home.path().join(".claude").join("projects").join("p");
    fs::create_dir_all(&project).unwrap();
    let existing = project.join("existing.jsonl");
    let line = |id: &str, input: u64| {
        let iso = local_iso(2026, 12, 8, 9, 0);
        claude_assistant_jsonl_line(&iso, id, "claude-opus-5-5", input, 0, 0, 0) + "\n"
    };
    fs::write(&existing, line("m1", 100) + &line("m2", 10)).unwrap();

    // An index of another version: it knows a log that Claude Code deleted since then, and an
    // incomplete reading of the one that still exists.
    let turn = |date_key: &str, input: u64| RecordedTokenTurn {
        date_key: date_key.to_string(),
        provider: ProviderType::Claude,
        model_id: "claude-opus-5-5".to_string(),
        tokens: TokenBucket::new(input, 0, 0, 0, 0),
    };
    let cursor = |id: &str, turn: RecordedTokenTurn| JsonlFileCursor {
        byte_offset: fs::metadata(&existing).unwrap().len(),
        turns: [(id.to_string(), turn)].into(),
        ..Default::default()
    };
    for version in [1, 99] {
        let old = TokenScanIndex {
            index_version: version,
            jsonl_files: [
                (
                    project.join("deleted.jsonl").to_string_lossy().into_owned(),
                    cursor("old", turn("2026-10-02", 7000)),
                ),
                (
                    existing.to_string_lossy().into_owned(),
                    cursor("m1", turn("2026-12-08", 100)),
                ),
            ]
            .into(),
            ..Default::default()
        };
        let index_path = cache.path().join(TOKEN_INDEX_FILENAME);
        write_json_atomic(&index_path, &old).unwrap();
        let old_file = fs::read(&index_path).unwrap();

        // The second scan reads the migrated index and must not migrate again.
        for _ in 0..2 {
            let usage =
                scan_and_aggregate_local_tokens(home.path(), cache.path(), today).unwrap();
            assert_eq!(usage.monthly_buckets["2026-10"].tokens.total_tokens, 7000);
            assert_eq!(usage.today_tokens.total_tokens, 110);
        }
        assert_eq!(
            fs::read(cache.path().join(backup_filename(version))).unwrap(),
            old_file
        );
    }
}

#[test]
fn index_stays_in_memory_and_is_saved_compactly_every_few_minutes() {
    let home = tempdir().unwrap();
    let cache = tempdir().unwrap();
    let today = NaiveDate::from_ymd_opt(2026, 12, 8).unwrap();
    let project = home.path().join(".claude").join("projects").join("p");
    fs::create_dir_all(&project).unwrap();
    let append = |id: &str| {
        let iso = local_iso(2026, 12, 8, 9, 0);
        let mut log = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(project.join("s.jsonl"))
            .unwrap();
        writeln!(
            log,
            "{}",
            claude_assistant_jsonl_line(&iso, id, "claude-opus-5-5", 100, 0, 0, 0)
        )
        .unwrap();
    };
    let saved = || fs::read_to_string(cache.path().join(TOKEN_INDEX_FILENAME)).unwrap();

    let scanner = LocalTokenScanner::default();
    let start = Instant::now();
    let total_after = |seconds: u64| {
        let now = start + Duration::from_secs(seconds);
        let usage = scanner.usage_at(home.path(), cache.path(), today, now);
        usage.unwrap().today_tokens.total_tokens
    };

    append("m1");
    assert_eq!(total_after(0), 100);
    let first_save = saved();
    assert!(!first_save.contains('\n'), "compact JSON");

    append("m2");
    assert_eq!(total_after(2), 100, "shares the scan of 2 seconds ago");
    assert_eq!(total_after(30), 200);
    assert_eq!(saved(), first_save);

    // The app was closed before the next save: a new start reads the rest of the log again.
    let restarted = scan_and_aggregate_local_tokens(home.path(), cache.path(), today).unwrap();
    assert_eq!(restarted.today_tokens.total_tokens, 200);
    fs::write(cache.path().join(TOKEN_INDEX_FILENAME), &first_save).unwrap();

    assert_eq!(total_after(400), 200);
    assert_ne!(saved(), first_save);
}

#[test]
#[ignore = "reads the real logs and a copy of the real token_index.json; run manually only"]
fn live_index_survives_migration_with_the_same_totals() {
    let home = PathBuf::from(std::env::var_os("USERPROFILE").expect("USERPROFILE"));
    let appdata = PathBuf::from(std::env::var_os("APPDATA").expect("APPDATA"));
    let real_index = appdata.join("com.usagepulse.desktop").join(TOKEN_INDEX_FILENAME);
    let cache = tempdir().unwrap();
    let copy = cache.path().join(TOKEN_INDEX_FILENAME);
    fs::copy(&real_index, &copy).expect("copy of the real index");
    let today = Local::now().date_naive();

    let monthly_totals = |usage: &AggregatedTokenUsage| -> Vec<(String, u64)> {
        let months = usage.monthly_buckets.iter();
        months.map(|(month, u)| (month.clone(), u.tokens.total_tokens)).collect()
    };
    let started = Instant::now();
    let scanner = LocalTokenScanner::default();
    let current = scanner.usage(&home, cache.path(), today).unwrap();
    let first_ms = started.elapsed().as_millis();
    let started = Instant::now();
    scanner
        .usage_at(&home, cache.path(), today, Instant::now() + Duration::from_secs(10))
        .unwrap();
    let next_ms = started.elapsed().as_millis();

    let mut index = read_token_index(cache.path());
    index.index_version = 1;
    write_json_atomic(&copy, &index).unwrap();
    let migrated = scan_and_aggregate_local_tokens(&home, cache.path(), today).unwrap();
    println!("first={first_ms}ms next={next_ms}ms");
    for (now, before) in monthly_totals(&migrated).iter().zip(monthly_totals(&current)) {
        println!("{} before={} after={}", now.0, before.1, now.1);
        // The logs keep growing while the test runs.
        assert!(now.0 == before.0 && now.1 >= before.1);
    }
}
