# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Last Active Agent**: Gemini 4 Carbon
- **Current Task**: `T3.1` (READY TO START — Phase 2 100% Complete!)
- **Last Completed Task**: `T2.4` — Implemented `src-tauri/src/tokens/pricing.rs` (embedded `shared/pricing.json`, longest-prefix model resolver so Opus 5.5 / Sonnet 5.5 resolve distinctly from Opus 5 / Sonnet 5, user custom rate overrides, KRW exchange rate, `thinking` billed at output rate, Day/Week/Month `$ USD` & `₩ KRW` summaries, and subscription ROI multiplier) + wired `get_local_token_analytics` & `get_pricing_catalog` IPC commands + 10/10 Rust tests passing.
- **Working Tree State**: Clean (committed in `T2.4`)

## Recently Completed History
- `T2.4` (Gemini 4 Carbon): API cost USD/KRW engine, custom pricing overrides & ROI multiplier verified.
- `T2.3` (Gemini 4 Carbon): Incremental `byte_offset` local token parser & `WTFSSMT` 7d aggregation (`3c51547`).
- `T2.2` (Gemini 4 Carbon): Claude & Gemini quota HTTP clients + backoff scheduler (`94d74e5`).
- `T2.1` (Gemini 4 Carbon): Windows CLI auto-discovery, Claude WebView session capture, and Gemini loopback PKCE (`400414f`).
- `T1.4` (Gemini 4 Carbon): Windows Credential Manager secure vault & multi-account CRUD (`23a7a9f`).

## Files Currently Being Edited
- None (`T2.4` complete; ready to mark `T3.1` `[~]`).

## Build & Verification Status
- `apps/windows`: `pnpm typecheck` PASS, `pnpm test` PASS (`7 passed`).
- `apps/windows/src-tauri`: `cargo check` PASS, `cargo test` PASS (`10 passed`).

## Exact Next Step & First Command for Incoming Agent
1. Mark `T3.1` as `[~]` in `TASKS.md` and update `HANDOFF.md` (`IN_PROGRESS`).
2. Build Usage.day-style shared core React components (`QuotaBarWithPace`, `ResetTimeDisplay`, `AccountQuotaCard`, `DisplayModeToggle`) and Tauri IPC bridge (`src/services/tauriBridge.ts`, `src/hooks/useUsagePulseState.ts`) + Vitest component tests.
3. **First command to inspect state**:
   ```powershell
   git status; git log -n 5 --oneline
   ```
