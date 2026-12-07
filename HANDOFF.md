# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Active Agent**: Gemini 4 Neon
- **Current Task**: `T7.6` (READY) — Phase 7 approved by user on `2026-12-08` with defaults `D1`–`D4`.
- **Phase 7 Briefing**: before any Phase 7 work, read `docs/PHASE7_HANDOFF.md` (English, self-contained: rules, workstation gotchas, verified Antigravity API facts, per-task code pointers, verification commands). Rationale and design: `docs/PHASE7_PLAN.md` (Korean).
- **Files Being Edited**: none
- **Last Completed Task**: `T7.5` — Removed Windows browser Google OAuth PKCE login (`run_gemini_loopback_pkce_login`, `start_gemini_pkce_login` IPC/UI button), all embedded Gemini CLI client ID/secret constants, env overrides, and OAuth token refresh logic (`refresh_google_access_token`); converted Gemini CLI (`cli_oauth`) to strictly read-only per-poll reads of `~/.gemini/oauth_creds.json` (no vault copy, purges legacy vault copy on first poll, shows stale `"Gemini CLI를 실행하면 갱신됩니다"` on expired/missing/401 while keeping `Active`); kept `AccountCredentials::GeminiOauth` decodable and marked legacy Windows `oauth_pkce` accounts `AuthExpired` with unsupported notice (D4). Verified `pnpm typecheck` & `pnpm test` (11/11), `cargo check --offline` & `cargo test --offline` (25 passed, 0 failed, 1 ignored), and `git grep -n -E "GOCSPX-|apps\.googleusercontent\.com|USAGEPULSE_GOOGLE_|start_gemini_pkce_login" -- apps shared` (0 matches).
- **T7.3 Antigravity Live Observations (2026-12-08, `lsVersion` 2.38.0)**:
  - **`httpPort` (plain HTTP)**: **Confirmed HTTP 200** for `GetUserStatus`; `antigravity.rs` now prefers `http://127.0.0.1:<httpPort>` without TLS bypass and uses `httpsPort` only as fallback.
  - **`groupedModels`**: Maps model families (`gemini-4-neon`, `gemini-4-carbon`, `gemini-4-hydrogen`, `claude-opus-5-5`, `claude-sonnet-5-5`) to UI thinking levels (`Low`/`Medium`/`High`/`Extra High`), NOT quota pools. Pool grouping therefore groups `clientModelConfigs` by identical `(resetTime, remainingFraction)` and emits only pools containing a `Gemini` model.
  - **Quota cycle**: At `2026-12-07T23:28:09Z`, active Gemini pool (`9.3%` used) had `resetTime = 2026-12-08T03:52:33Z` (`4h 24m` remaining) and unused Claude pool (`0%` used) had `resetTime = 2026-12-08T04:25:32Z` (`4h 57m` remaining), consistent with a ~5h rolling window starting on first use; because the schema does not declare a cycle length field, `antigravity.rs` keeps `WindowKind::Unknown` / `cycleDurationSeconds: None` (Pace marker omitted) conservatively.
- **Earlier**: `T7.4` (`12bcdd9`) Windows Antigravity integration; `T7.3` (`d87c54c`) Antigravity provider; `T7.2` (`8314940`) Android Claude-only; `T7.1` (`f859c9a`) Phase 7 specs/architecture docs.
- **Working Tree State**: clean after `T7.5` commit & push.
- **Releases**: `releases/` v0.1.0 binaries were rebuilt on 2026-12-07 with the Phase 6 fixes (not tracked in git).
- **Remote (user instruction, 2026-12-07)**: version control lives at `origin` = `https://github.com/princebyun/SeeUseProject.git` (branch `main`). After each atomic commit, run `git push origin main`.
- **Next Command**: `Set-Location apps/windows; pnpm tauri build --bundles nsis` (after `T7.6` pre-flight `[ ]` → `[~]` in `TASKS.md`, `README.md` update, and version bump to `0.2.0`).

## Phase 6 Field Report (2026-12-07) — Verified Root Causes
User report: Windows v0.1.0 Google account connect failed with `network/OAuth error: error sending request for url (https://oauth2.googleapis.com/token)`.
1. **Endpoint firewall (environment, not app code)**: the host firewall `S1 VP` (AhnLab engine) silently drops outbound internet TCP from unsigned executables. A probe built with the app's exact HTTP stack (`reqwest` 0.12.28 + `rustls-tls`) timed out on raw TCP connect to Google and claude.ai (ports 443 and 80), while `powershell.exe`, `node.exe` and `curl.exe` connected in ~70 ms. No proxy, no TLS interception, DNS OK. Fix = IT allow-list for the UsagePulse executable.
2. **Hidden cause → `T6.1`**: `reqwest` 0.12 `Display` omits error sources, so the UI showed only `error sending request ...` instead of `operation timed out`.
3. **Missing `client_secret` → `T6.2`**: Google answers the app's exact token request with `400 invalid_request: client_secret is missing.` for both `authorization_code` and `refresh_token` grants.
4. **Android redirect rejected → `T6.3`**: Google rejects `com.usagepulse.android:/oauth2redirect` for the Desktop-type Gemini CLI client (`invalid_request: Custom scheme URI not allowed.`).

## Environment Notes (Dev Workstation)
- `S1 VP` blocks outbound internet TCP for unsigned binaries (`usagepulse-windows.exe`, `cargo test` executables) but **not loopback (`127.0.0.1`)**. Use loopback fake servers in tests; verify live Google/Claude endpoints with `curl.exe` (never send real tokens).

## Completed Phases Summary
- **Phase 0 (`T0.1`)**: Monorepo architecture, relay guides (`AGENTS.md`, `GEMINI.md`, `CLAUDE.md`), `shared/UI_DATA_SPEC.md`, `shared/PROVIDER_SPECS.md`, `shared/pricing.json`, `TASKS.md`, and `HANDOFF.md`.
- **Phase 1 (`T1.1` ~ `T1.4`)**: Windows React 19 + TypeScript + Tailwind workspace, shared core (`resetFormatter`, `pace`, `thresholds`), Tauri v2 Rust backend, `%APPDATA%` atomic JSON persistence, and Windows Credential Manager (`OsKeyringVault`) multi-account encryption.
- **Phase 2 (`T2.1` ~ `T2.4`)**: CLI credential auto-import (`~/.claude/.credentials.json` & `~/.gemini/oauth_creds.json`), isolated Claude WebView login, Gemini loopback OAuth 2.0 PKCE, Claude/Gemini quota HTTP pollers with `429 Retry-After` jittered backoff, incremental `byte_offset` local token parser (`WTFSSMT` 7d bars), and `$ USD` / `₩ KRW` API cost + subscription ROI engine.
- **Phase 3 (`T3.1` ~ `T3.4`)**: Usage.day-style desktop dashboard, custom pricing/exchange-rate editor, Always-on-Top translucent floating widget (Compact Bar ↔ Expanded Card, opacity slider, `Ctrl+Shift+U` click-through lock), and 32x32 RGBA dynamic `%` System Tray icon + menu.
- **Phase 4 (`T4.1` ~ `T4.5`)**: Android Native Kotlin 2.0 + Jetpack Compose + Jetpack Glance + AppAuth Gradle workspace, 100% parity shared core + JUnit vectors, Android Keystore `EncryptedSharedPreferences` vault, Claude secure WebView login, Gemini AppAuth Chrome Custom Tabs PKCE, and Claude/Gemini quota repository.
- **Phase 5 (`T5.1` ~ `T5.4`)**: Jetpack Compose mobile dashboard (zero empty PC-token clutter), Android 14+ `QuotaForegroundService` status bar live `%` header (Single Peak `%` & Claude+Gemini Dual Side-by-Side modes), Jetpack Glance `2x1` Compact & `4x2` Detailed Home Widgets, and 70%/85% + Reset Completed push notifications.
- **Phase 6 (`T6.1` ~ `T6.3`)**: Field fixes — Windows full network error cause chains + connection-failure hint, Google `client_secret` on token exchange/refresh (Windows + Android), and Android Gemini login moved from AppAuth custom-scheme redirect to Chrome Custom Tabs + in-app loopback redirect.

## Build & Verification Commands
- **Windows (`apps/windows`)**:
  ```powershell
  Set-Location apps/windows; pnpm typecheck; pnpm test; pnpm tauri build --bundles nsis
  ```
- **Android (`apps/android`)**:
  ```powershell
  Set-Location apps/android; .\gradlew.bat assembleRelease assembleDebug testDebugUnitTest
  ```
- **Packaged Distributables (`releases/`)**:
  - `releases/UsagePulse_Windows_Portable_v0.1.0.exe` (Standalone portable Windows `.exe`)
  - `releases/UsagePulse_Windows_Setup_v0.1.0_x64.exe` (Windows NSIS installer)
  - `releases/UsagePulse_Android_Release_v0.1.0.apk` (Signed installable Android Release `.apk`)
  - `releases/UsagePulse_Android_Debug_v0.1.0.apk` (Android Debug `.apk`)
