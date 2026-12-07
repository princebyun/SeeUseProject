# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Last Active Agent**: Gemini 4 Carbon
- **Current Task**: `T2.4` (READY TO START)
- **Last Completed Task**: `T2.3` — Implemented incremental local token parser (`src-tauri/src/tokens/parser.rs`) with `%APPDATA%` `token_index.json` `byte_offset` cursor for Claude Code `.jsonl` (partial-line safe + streaming `message.id` deduplication) and `O(1)` metadata-cached Gemini CLI `chats/*.json` + OTel `.jsonl`, separating `input`, `output`, `cache_write`, `cache_read`, and `thinking` tokens + rolling 7-day `WTFSSMT` bar aggregation + 9/9 Rust tests passing.
- **Working Tree State**: Clean (committed in `T2.3`)

## Recently Completed History
- `T2.3` (Gemini 4 Carbon): Incremental `byte_offset` local token parser & `WTFSSMT` 7d aggregation verified.
- `T2.2` (Gemini 4 Carbon): Claude & Gemini quota HTTP clients + backoff scheduler (`94d74e5`).
- `T2.1` (Gemini 4 Carbon): Windows CLI auto-discovery, Claude WebView session capture, and Gemini loopback PKCE (`400414f`).
- `T1.4` (Gemini 4 Carbon): Windows Credential Manager secure vault & multi-account CRUD (`23a7a9f`).
- `T1.3` (Gemini 4 Carbon): Tauri v2 Rust backend, domain models, and `%APPDATA%` storage (`26d400e`).

## Files Currently Being Edited
- None (`T2.3` complete; ready to mark `T2.4` `[~]`).

## Build & Verification Status
- `apps/windows`: `pnpm typecheck` PASS, `pnpm test` PASS (`7 passed`).
- `apps/windows/src-tauri`: `cargo check` PASS, `cargo test` PASS (`9 passed`).

## Exact Next Step & First Command for Incoming Agent
1. Mark `T2.4` as `[~]` in `TASKS.md` and update `HANDOFF.md` (`IN_PROGRESS`).
2. Implement `src-tauri/src/tokens/pricing.rs`: embed `shared/pricing.json`, apply user custom overrides & KRW exchange rate, compute Day/Week/Month `$ USD` & `₩ KRW` (`thinking` billed at output rate), calculate subscription ROI multiplier, and expose `get_local_token_analytics` & `get_pricing_catalog` Tauri commands + Rust unit tests.
3. **First command to inspect state**:
   ```powershell
   git status; git log -n 5 --oneline
   ```
