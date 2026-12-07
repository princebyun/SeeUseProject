# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Last Active Agent**: Gemini 4 Carbon
- **Current Task**: `T2.2` (READY TO START)
- **Last Completed Task**: `T2.1` — Implemented `apps/windows/src-tauri/src/auth.rs` (`~/.claude/.credentials.json` & `~/.gemini/oauth_creds.json` auto-detection/import, isolated `claude.ai` WebView session login, and system browser loopback OAuth 2.0 PKCE for multi-account Gemini login) + 5/5 Rust tests passing.
- **Working Tree State**: Clean (committed in `T2.1`)

## Recently Completed History
- `T2.1` (Gemini 4 Carbon): Windows CLI credential auto-discovery, Claude WebView cookie capture, and Gemini loopback PKCE OAuth verified.
- `T1.4` (Gemini 4 Carbon): Windows Credential Manager secure vault & multi-account CRUD (`23a7a9f`).
- `T1.3` (Gemini 4 Carbon): Tauri v2 Rust backend, domain models, and `%APPDATA%` storage (`26d400e`).
- `T1.2` (Gemini 4 Carbon): Windows TypeScript shared core + Vitest unit tests (`c2f8ce6`).
- `T1.1` (Gemini 4 Carbon): Windows Vite + React 19 + TypeScript + Tailwind workspace (`e95b65f`).
- `T0.1` (Gemini 4 Carbon): Phase 0 shared specs, pricing catalog, and relay infrastructure (`1681210`).

## Files Currently Being Edited
- None (`T2.1` complete; ready to mark `T2.2` `[~]`).

## Build & Verification Status
- `apps/windows`: `pnpm typecheck` PASS, `pnpm test` PASS (`7 passed`).
- `apps/windows/src-tauri`: `cargo check` PASS, `cargo test` PASS (`5 passed`).

## Exact Next Step & First Command for Incoming Agent
1. Mark `T2.2` as `[~]` in `TASKS.md` and update `HANDOFF.md` (`IN_PROGRESS`).
2. Implement `src-tauri/src/providers/` (`mod.rs`, `claude.rs`, `gemini.rs`, `scheduler.rs`): `claude.ai/api/organizations/{org_id}/usage` primary + Anthropic OAuth fallback, `cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota` (Proto3 omitted zero-fraction safe), OAuth token refresh, min poll interval, `429 Retry-After`, and jittered exponential backoff + Rust unit tests.
3. **First command to inspect state**:
   ```powershell
   git status; git log -n 5 --oneline
   ```
