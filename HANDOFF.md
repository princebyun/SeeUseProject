# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Active Agent**: Claude Opus 5.5
- **Current Task**: `T7.1` (READY) — Phase 7 planned in `docs/PHASE7_PLAN.md` (user decisions 2026-12-07: Android Claude-only; Windows Gemini via Antigravity local `GetUserStatus` + read-only Gemini CLI file; no Antigravity Claude quota; remove the embedded Google OAuth client). **Start only after the user approves the plan.**
- **Files Being Edited**: none
- **Last Completed Task**: `T6.3` — Android Gemini login no longer uses AppAuth (dependency + `appAuthRedirectScheme` placeholder removed). `auth/GoogleOAuthLoopback.kt`: `GoogleOAuthConfig` (default client ID + public secret, `resolveClientSecret` = Windows rule), `PkceChallenge` (S256), `buildGoogleAuthorizationUrl` (same params as Windows), `LoopbackRedirectReceiver` (`ServerSocket` on `127.0.0.1:<ephemeral>`, `/oauth2callback`, 404 for other paths, Korean status page, 180 s timeout, cancellable). `auth/GoogleTokenClient.kt`: code exchange + refresh with `client_secret`, `GoogleOAuthException` (`HTTP 400: invalid_grant (…)`). `GeminiAppAuthManager`: `startLogin` → URL opened by `MainActivity` in Chrome Custom Tabs → `completeLogin` verifies `state`, exchanges, stores (`GeminiPkceCredential.clientSecret` = explicit secret only). `GeminiQuotaClient` refresh sends the resolved secret (token endpoint 5xx → `ServerError`, 429 → `RateLimited`, else `AuthExpired` with Google's description). Specs: `PROVIDER_SPECS.md` §2.1 items 3 + 5 (loopback-only redirects), `UI_DATA_SPEC.md`, `AGENTS.md`.
- **Verification (`T6.3`)**: `.\gradlew.bat --offline testDebugUnitTest compileDebugKotlin` BUILD SUCCESSFUL, 34/34 tests (22 new: `GoogleOAuthLoopbackTest` 8, `GeminiAppAuthManagerTest` 6 incl. end-to-end loopback login with fake Google endpoints, `GoogleTokenClientTest` 4, `GeminiTokenRefreshTest` 4 incl. pre-`T6.3` stored credentials); `assembleDebug` OK. Live `curl.exe` check of the authorization endpoint with the default client: `http://127.0.0.1:<port>/oauth2callback` accepted (302 → Google sign-in), old `com.usagepulse.android:/oauth2redirect` rejected (`invalid_request: Custom scheme URI not allowed.`).
- **Earlier**: `T6.2` (`e59dbf6`) Windows `client_secret` on Google token exchange/refresh; `T6.1` (`e23485e`) full `reqwest` error cause chains + connection-failure hint.
- **Working Tree State**: clean after the Phase 7 planning docs commit (`docs/PHASE7_PLAN.md`, `TASKS.md` Phase 7).
- **Releases**: `releases/` v0.1.0 binaries were rebuilt on 2026-12-07 with the Phase 6 fixes (not tracked in git).
- **Remote (user instruction, 2026-12-07)**: version control lives at `origin` = `https://github.com/princebyun/SeeUseProject.git` (branch `main`). After each atomic commit, run `git push origin main`.
- **Next Command**: `git pull; git status; git log -n 5 --oneline` — read `docs/PHASE7_PLAN.md`, then start the `T7.1` pre-flight (`[ ]` → `[~]` in `TASKS.md`).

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
