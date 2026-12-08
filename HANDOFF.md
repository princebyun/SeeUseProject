# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Active Agent**: Claude Opus 5.5
- **Current Task**: none (READY) — Phase 8 (`T8.1` ~ `T8.3`) complete; no further micro-task is defined in `TASKS.md`. Await the next user request.
- **Phase 8 Briefing**: read `docs/PHASE8_HANDOFF.md` (self-contained task briefs, exact file pointers, backward-compat rules, Release-only packaging rule, and verification commands).
- **Files Being Edited**: none
- **Last Completed Task**: `T8.3` (Claude Opus 5.5, 2026-12-08) — version `0.2.1` (`apps/windows/package.json`, `src-tauri/Cargo.toml` + `Cargo.lock`, `tauri.conf.json`; Android `versionCode 3` / `versionName 0.2.1`), README Pace Marker line notes the new show/hide toggle. Verification: `pnpm typecheck` OK, `pnpm test` 12/12, `cargo test --offline` 26 passed / 1 ignored, `pnpm tauri build --bundles nsis` OK, `.\gradlew.bat --offline testDebugUnitTest assembleRelease` BUILD SUCCESSFUL (APK metadata `versionCode 3`). Copied **Release-only** v0.2.1 artifacts into `releases/` (no Debug APK built or copied); older v0.1.0 / v0.2.0 files then deleted on user instruction (Release Cleanup Rule, 2026-12-08).
- **Previous**: `T8.2` (`7b218cb`) — Android `AndroidAppSettings.showPaceMarker: Boolean = true` (legacy `settings_v1` without the key loads as `true` via Kotlin default + `ignoreUnknownKeys`); `MobileSettingsDialog` Switch `소비 속도 기준선(Pace Marker) 표시`; `MobileAccountCard(showPaceMarker)` → `QuotaGaugeRow(showPaceMarker = true)` with `renderPace = showPaceMarker && pace.showPaceMarker` gating verdict badge, Canvas tick and `경과 X%` (Glance widgets / notifications render no pace visuals, so no change there). Test: `SecureAccountStoreTest.legacySettingsWithoutShowPaceMarkerLoadAsTrueAndFalsePersists`. Verification: `.\gradlew.bat --offline testDebugUnitTest compileDebugKotlin` BUILD SUCCESSFUL, 15/15 tests.
- **Earlier (Phase 8)**: `T8.1` (`d71ff46`) — `shared/UI_DATA_SPEC.md` §4.3 documents `showPaceMarker` (default `true`, display-only, `renderPace = settings.showPaceMarker && pace.showPaceMarker`, hides tick + verdict badge + elapsed %, legacy settings load as `true`). Windows: Rust `AppSettings.show_pace_marker` (`#[serde(default = "default_true")]`); TS `AppSettings.showPaceMarker`, exported `DEFAULT_SETTINGS` + `normalizeSettings()` in `tauriBridge.ts` (hook now reuses them for initial state and every settings update); `QuotaBarWithPace` / `AccountQuotaCard` take `showPaceMarker` (default `true`); `FloatingWidgetView` & `DashboardView` pass `settings.showPaceMarker`; header chip `속도 기준선: 표시/숨김` in `DisplayModeToggle` (`role="switch"`). Tests: new Rust `storage::tests::legacy_settings_without_show_pace_marker_default_to_true_and_persist_false`, new Vitest `hides Pace Marker tick, verdict badge, and elapsed % when showPaceMarker is false`. Verification: `pnpm typecheck` OK, `pnpm test` 12/12, `cargo test --offline` 26 passed / 1 ignored.
- **Next Command**: `git status; git log -n 5 --oneline` — confirm clean tree synced with `origin/main`, then ask the user for the next task.
- **Earlier (Phase 7)**: Phase 7 complete (`T7.1` ~ `T7.6`, `8cddb35`) + Release-Only Packaging Rule (`3285017`) + `releases/` v0.2.0 rebuilt with 3 Release-only files (Windows Setup, Windows Portable, Android Release APK — Debug APKs removed per user instruction `2026-12-08`; user confirmed keeping both Windows Setup & Portable).
- **T7.3 Antigravity Live Observations (2026-12-08, `lsVersion` 2.38.0)**:
  - **`httpPort` (plain HTTP)**: **Confirmed HTTP 200** for `GetUserStatus`; `antigravity.rs` prefers `http://127.0.0.1:<httpPort>` without TLS bypass and uses `httpsPort` only as fallback.
  - **`groupedModels`**: Maps model families (`gemini-4-neon`, `gemini-4-carbon`, `gemini-4-hydrogen`, `claude-opus-5-5`, `claude-sonnet-5-5`) to UI thinking levels (`Low`/`Medium`/`High`/`Extra High`), NOT quota pools. Pool grouping therefore groups `clientModelConfigs` by identical `(resetTime, remainingFraction)` and emits only pools containing a `Gemini` model.
  - **Quota cycle**: At `2026-12-07T23:28:09Z`, active Gemini pool (`9.3%` used) had `resetTime = 2026-12-08T03:52:33Z` (`4h 24m` remaining) and unused Claude pool (`0%` used) had `resetTime = 2026-12-08T04:25:32Z` (`4h 57m` remaining), consistent with a ~5h rolling window starting on first use; because the schema does not declare a cycle length field, `antigravity.rs` keeps `WindowKind::Unknown` / `cycleDurationSeconds: None` (Pace marker omitted) conservatively.
- **Earlier**: `3285017` Release-only rule; `8cddb35` `T7.6` (v0.2.0); `9bd1ad1` `T7.5`; `12bcdd9` `T7.4`; `d87c54c` `T7.3`; `8314940` `T7.2`; `f859c9a` `T7.1`.
- **Working Tree State**: clean after `T8.3` commit & push.
- **Releases**: `releases/` v0.2.1 Release-only binaries built on 2026-12-08 (not tracked in git); only v0.2.1 files remain — per the Release Cleanup Rule (`AGENTS.md` §5, `CLAUDE.md`, `GEMINI.md`) older-version files are deleted after each new release is packaged.
- **Remote (user instruction, 2026-12-07)**: version control lives at `origin` = `https://github.com/princebyun/SeeUseProject.git` (branch `main`). After each atomic commit, run `git push origin main`.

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
- **Phase 7 (`T7.1` ~ `T7.6`)**: Distribution-ready Gemini sources (v0.2.0) — Android converted to Claude-only with legacy Dual → Single migration & one-time Gemini purge; Windows Antigravity local `GetUserStatus` provider (`httpPort` plain HTTP preferred, Gemini pools only, no stored secrets) + integration; Windows browser Google OAuth login & embedded client ID/secret removed; Gemini CLI switched to read-only per-poll file reads; README & v0.2.0 (`versionCode 2`) release builds packaged.

## Build & Verification Commands
- **Windows (`apps/windows`)**:
  ```powershell
  Set-Location apps/windows; pnpm typecheck; pnpm test; pnpm tauri build --bundles nsis
  ```
- **Android (`apps/android`)**:
  ```powershell
  Set-Location apps/android; .\gradlew.bat testDebugUnitTest assembleRelease
  ```
- **Packaged Distributables (`releases/`, Release-only per 2026-12-08 rule)**:
  - `releases/UsagePulse_Windows_Portable_v0.2.1.exe` (Standalone portable Windows `.exe`)
  - `releases/UsagePulse_Windows_Setup_v0.2.1_x64.exe` (Windows NSIS installer)
  - `releases/UsagePulse_Android_Release_v0.2.1.apk` (Signed installable Android Release `.apk`, `versionCode 3`)
