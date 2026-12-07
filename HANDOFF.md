# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Last Active Agent**: Gemini 4 Carbon
- **Current Task**: `T4.5` (READY TO START)
- **Last Completed Task**: `T4.4` — Implemented `ClaudeLoginScreen.kt` (isolated cookie-scrubbing in-app `WebView` capturing `sessionKey` into Android Keystore + manual key paste fallback) and `GeminiAppAuthManager.kt` (`net.openid:appauth` Chrome Custom Tabs OAuth 2.0 PKCE with `prompt=select_account consent`) + JUnit tests passing.
- **Working Tree State**: Clean (committed in `T4.4`)

## Recently Completed History
- `T4.4` (Gemini 4 Carbon): Android Claude WebView login & Gemini AppAuth PKCE Custom Tabs verified.
- `T4.3` (Gemini 4 Carbon): Android Keystore encrypted multi-account vault (`ea8fc83`).
- `T4.2` (Gemini 4 Carbon): Android shared core + 100% parity JUnit test vectors (`c02707d`).
- `T4.1` (Gemini 4 Carbon): Android Native Kotlin + Compose + Glance + AppAuth Gradle workspace (`2249929`).

## Files Currently Being Edited
- None (`T4.4` complete; ready to mark `T4.5` `[~]`).

## Build & Verification Status
- `apps/windows`: `pnpm test` (`9 passed`), `pnpm build` PASS, `cargo test` (`11 passed`).
- `apps/android`: `.\gradlew.bat compileDebugKotlin testDebugUnitTest` PASS.

## Exact Next Step & First Command for Incoming Agent
1. Mark `T4.5` as `[~]` in `TASKS.md` and update `HANDOFF.md` (`IN_PROGRESS`).
2. Implement Kotlin Claude & Gemini quota clients + repository (`data/ClaudeQuotaClient.kt`, `GeminiQuotaClient.kt`, `QuotaRepository.kt`) with `claude.ai/api/organizations/{org_id}/usage`, `retrieveUserQuota` Proto3 handling, rate-limit minimum interval, and jittered exponential backoff + JUnit tests.
3. **First command to inspect state**:
   ```powershell
   git status; git log -n 5 --oneline
   ```
