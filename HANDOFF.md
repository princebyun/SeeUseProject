# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Active Agent**: Claude Opus 5.5
- **Current Task**: **T13.5 (READY)** — Release `v0.2.6` (Android `versionCode = 8`)
- **Last Completed**: **T13.4** — Android `core/RefreshStatusFormatter.kt` (`formatLastRefreshed` = §7.1 parity with Windows, `latestFetchedAtMs` over enabled accounts); `MobileAccountCard` bottom-right `마지막 갱신 HH:MM`; `QuotaForegroundService` notification `setWhen(latest fetchedAt)` + `setShowWhen(true)` and a `마지막 갱신` line in the expanded body. Verified `.\gradlew.bat --offline testDebugUnitTest compileDebugKotlin` (18 tests, 0 failures; new `RefreshStatusFormatterTest` 2/2).
- **Earlier (T13.3)**: Floating widget: compact row hover tooltip (`마지막 갱신` / `다음 확인` / `N초 주기`), `RefreshAgoBadge` (live `● 12초 전 갱신` + ping) in expanded account headers, shared `buildRefreshTooltip`; tray tooltip second line `마지막 갱신 HH:MM` (`quota_display::format_short_local_time`, `format_tray_tooltip_with_refresh`, `tray::latest_fetched_at`). Verified `cargo test --offline` 55 passed / 2 ignored, `pnpm typecheck`, `pnpm test` 36/36.
- **Earlier (T13.2)**: `shared/UI_DATA_SPEC.md` §7 (refresh status display rules), TS core `core/refreshStatus.ts` (`formatLastRefreshed`, `formatRefreshedAgo`, `formatNextCheck`, `formatIntervalLabel`, `formatEffectiveInterval`, `indexPollStatuses`), `fetchPollStatus` bridge, `useUsagePulseState.pollStatuses` (initial `get_poll_status` + `POLL_STATUS_UPDATED` event), new `RefreshStatusLine` (1s `useSecondTicker`, `usePulseOnChange` ping dot) at the bottom of `AccountQuotaCard`, Dashboard `갱신` selector hint `Claude 최소 30초`. Verified `pnpm typecheck`, `pnpm test` 34/34.
- **Earlier (T13.1)**: Windows Rust runtime poll status: `models.rs` `PollState` (`scheduled`/`backoff`/`paused`) + `AccountPollStatus` (configured/effective interval, `intervalFloorApplied`, `lastAttemptAt`, `nextPollAt`); `scheduler.rs` `compute_poll_status` + `QuotaScheduler::poll_statuses`; `events.rs` `EVT_POLL_STATUS_UPDATED` (`usagepulse://poll-status-updated`) emitted from `broadcast_state`, `save_app_settings`, `update_account_metadata`; `get_poll_status` command; IPC types regenerated (`AccountPollStatus`, `PollState`, `TAURI_EVENTS.POLL_STATUS_UPDATED`, `get_poll_status`). Verified `cargo test --offline` 53 passed / 2 ignored, `pnpm typecheck`, `pnpm test` 24/24.
- **Previous Release**: **T12.17** — Released `v0.2.5` (Android `versionCode = 7`): bumped `apps/windows/package.json`, `apps/windows/src-tauri/Cargo.toml`, and `apps/android/app/build.gradle.kts`, updated `README.md`, verified full monorepo (`pnpm typecheck`, `pnpm test` 24/24, `cargo test --offline` 50 passed / 2 ignored, `pnpm tauri build --bundles nsis`, `.\gradlew.bat --offline testDebugUnitTest assembleRelease`), packaged the 3 Release-only `v0.2.5` artifacts into `releases/`, and deleted all 3 old `v0.2.4` files (`UsagePulse_Android_Release_v0.2.4.apk`, `UsagePulse_Windows_Portable_v0.2.4.exe`, `UsagePulse_Windows_Setup_v0.2.4_x64.exe`) per the Release Cleanup Rule.
- **Working Tree State**: clean after `T13.4` commit & push.
- **Releases**: `releases/` holds **only** the 3 `v0.2.5` Release-only artifacts built on 2026-12-09 (not tracked in git); all older-version files (`v0.2.4` and earlier) were deleted per the Release Cleanup Rule (`AGENTS.md` §5).
- **Remote (user instruction, 2026-12-07)**: `origin` = `https://github.com/princebyun/SeeUseProject.git` (branch `main`). After each atomic commit (written in Korean), run `git push origin main`.
- **Next Command**: `Select-String -Path apps/windows/package.json, apps/windows/src-tauri/Cargo.toml, apps/android/app/build.gradle.kts -Pattern '0\.2\.5|versionCode'` — start `T13.5` (bump to `0.2.6` / `versionCode = 8`, README, full verification, Release-only packaging, delete `v0.2.5` files).

## Phase 13 Work (2026-12-09, Claude Opus 5.5) — Visible Refresh Status
- **Goal (user request)**: the Dashboard `갱신` selector gave no visible feedback; show last refreshed time, next check countdown, and the effective interval (incl. the 30s remote Claude floor) on Windows, plus last refreshed time on Android.
- **`T13.1`**: Rust runtime poll status (`AccountPollStatus`, `PollState`, `compute_poll_status`, `QuotaScheduler::poll_statuses`, `get_poll_status`, `usagepulse://poll-status-updated`). Runtime-only — never written to `state.json`. `nextPollAt` is the due time; the 5s background ticker may start the poll up to 5s later.
- **`T13.2`**: Spec §7 + Windows dashboard card status line (`● 12초 전 갱신 · 다음 확인 18초 후 · 30초 주기(최소)`) with ping on each poll attempt, and the `Claude 최소 30초` selector hint. "갱신" uses `fetchedAt` (last success), so stale local sources honestly show old ages while the countdown/pulse proves polling continues.
- **`T13.3`**: Widget compact-row tooltip + expanded-card live badge, tray tooltip `마지막 갱신 HH:MM` (absolute, since the tray tooltip only updates on broadcast).
- **`T13.4`**: Android parity for §7.1 only (no countdown/interval line — Android polls via the foreground service loop and has no runtime poll status IPC).

## Recent Completed Work (2026-12-09, Gemini 4 Neon)

### Phase 12 (`v0.2.5`, Android `versionCode = 7`) — Field Issues (F1–F2), Bug Fixes (B1–B11) & Cross-Stack Refactoring
- Reference brief & user decisions D1–D9: [`docs/REFACTOR_AUDIT_HANDOFF.md`](docs/REFACTOR_AUDIT_HANDOFF.md).
- **`T12.1` (`7860cd9`)**: Antigravity liveness (`is_agy_image_path`) accepts updater-renamed `agy.exe.old.<suffix>` in `~/.gemini/bin`; error specificity prevents HTTPS fallback connect failure from overwriting HTTP 401/5xx/Parse errors.
- **`T12.2` (`73a38b5`)**: Claude `cli_oauth` switched to read-only `~/.claude/.credentials.json` on every poll (no vault copy, never refresh, stale hint without backoff); enforced 30s floor for remote Claude endpoints while keeping 15s floor for local sources; manual refresh honors active `429` `backoffUntil`; implemented `리셋 지남` + cause-specific staleness UI in cards/widgets and `shared/UI_DATA_SPEC.md` §3.4.
- **`T12.3` (`44d704d`)**: Shared `<Modal>` mounting form content only while open (fixes B1/B2 form freezing & account edit seeding), removed polling interval field from pricing modal (D5), added `useAsyncAction` + modal Vitest suite.
- **`T12.4` (`09c9333`)**: Single-source plan presets from `shared/pricing.json` (`Claude Team` $30 + `claude_pending` placeholder), placeholder auto-replacement on discovery without overwriting user edits (`planCustomized`), Antigravity price fixed to `$19.99`, unified account/web-session registration helpers.
- **`T12.5` (`31300eb`)**: `PollOutcome { Fetched, Skipped }` stops 5s tray redraw/broadcast spam during backoff (B5), added `events.rs` (`EVT_*`, `broadcast_state`, `poll_and_broadcast`), refreshed tray in `update_account_metadata` (B9), refactored scheduler disposition helpers.
- **`T12.6` (`4d4da53`)**: Added `quota_display.rs` (`ThresholdLevel`, `evaluate_threshold`, `resolve_display_percent`, `format_tray_tooltip`) with spec half-away-from-zero rounding (fixes B6) and §6 parity tests.
- **`T12.7` (`0d32cd4`)**: Removed duplicate null-reset text branch in `ResetTimeDisplay` (`리셋 시각 미정`, B7) and unified `MANUAL_REFRESH_COOLDOWN_SECONDS = 5` across UI tooltip and Rust scheduler (B8).
- **`T12.8` (`a697ccb`)**: Android `PaceCalculator` & `QuotaRepository` now use `ResetTimeFormatter.parseIsoInstant` (fixing `+00:00` on API ≤ 33, B11); 4×2 widget `DATETIME` switched to `formatResetCompact` (D1/B10); added Android `리셋 지남` staleness parity (D9).
- **`T12.9` (`e1fac87`)**: Centralized Android 70/85 thresholds & Compose/Glance colors in core; refactored `StatusBarIconRenderer` onto `ThresholdEvaluator.resolveDisplay` (removing dead `providerBadge` branch).
- **`T12.10` (`0282e56`)**: Centralized Windows settings defaults/limits (`settingsLimits.ts` + Rust consts), read default KRW rate from catalog, dropped duplicate `version` from `tauri.conf.json`.
- **`T12.11` (`8d4a491`)**: Refactored Rust providers (`StatusPolicy`/`send_checked`/`read_text`, unified `providers/cli_creds.rs`, `WindowKind::default_cycle_seconds`/`counts_toward_peak`, `QuotaWindow`/`AccountQuotaSnapshot` factories, `resolve_remaining_fraction`, `seconds_until`, hint constructors).
- **`T12.12` (`53890b8`)**: Refactored Rust core (`TokenScanCache::get_or_scan`, `CommandError`, `AppStorage::mutate`/`find_account`/`modify_settings`/`read_json_or_quarantine`, token parser `PeriodUsage`/`u64_field`, `RateCard`/`Pricer`, shared app/tray constants).
- **`T12.13` (`8653f85`)**: Added offline-compatible Rust → TS IPC type generator (`schemars 0.8`, `ipc_schema.rs` → `ipc.generated.ts`, `TAURI_EVENTS`, `TauriCommandMap`, excluding `vault::AccountCredentials`) enforced by `ipc_typescript_bindings_are_up_to_date` drift test.
- **`T12.14` (`7a91d07`)**: Refactored Windows TS UI (`PROVIDER_META`/`ProviderDot`/`isDeprecatedAuth`, `NoticeBanner`, `IconButton`, `PeriodCostCard`, `ResetTimeDisplay variant="inline"`, `tauriBridge` `invokeOr`/`EMPTY_*`, StrictMode-safe `useTauriEvent` + `settingsRef` + `UsagePulseState`, `monthKey`/`formatPlainUsd`/`formatRoi`/`toErrorMessage`).
- **`T12.15` (`0396642`)**: Refactored Android (`UsagePulseApp` + `QuotaSyncCoordinator`, `NotificationChannels`/`PendingIntents`/`markAlertFiredIfNew`, shared `WidgetState`/`WidgetPalette`/`WidgetHeader`/`buildWidgetWindowRows`, `AndroidAppSettings.normalized()`, `SecureAccountStore` helpers, `ClaudeWeb`/`ClaudeCookieParser`, `UsagePulseColors` & Compose helpers, ViewModel in-flight refresh counter).
- **`T12.16` (`b19b984`)**: Extracted shared test fixtures across all three stacks (`test_support.rs`, `testHelpers.ts`, `TestFixtures.kt`, table-driven §6 parity vectors, offline-verified `apps/android/gradle/libs.versions.toml`).
- **`T12.17`**: Bumped to `0.2.5` (`versionCode = 7`), updated `README.md`, verified all builds/tests, packaged 3 Release-only `v0.2.5` artifacts in `releases/`, and removed all 3 `v0.2.4` files (`UsagePulse_Android_Release_v0.2.4.apk`, `UsagePulse_Windows_Portable_v0.2.4.exe`, `UsagePulse_Windows_Setup_v0.2.4_x64.exe`).

### Phase 11 (`v0.2.4`, Android `versionCode = 6`) — Calendar-Month Token Analytics, Month Selector & Current-Month Widget
- **`T11.1` (`d7bfc8d`)**:
  - Switched Windows local token analytics from rolling 30d/7d to **calendar periods**: Today (`YYYY-MM-DD`), Calendar Week (`Mon..=Sun`), and Calendar Month (`YYYY-MM`, 1st..end of month).
  - Expanded `token_index.json` retention from `45` to `400` days and bumped `TokenScanIndex.index_version = 2` so legacy 45-day-pruned caches rebuild once automatically and backfill prior months (`2026-09`, `2026-10`, `2026-11`, etc.).
  - Added `month_key: Option<String>` to `get_local_token_analytics` (`lib.rs`) and `build_local_token_analytics` (`pricing.rs`), returning selected-month stats (`month30d`, `byModel30d`, `roiMultiplier`, `selectedMonthKey`, `availableMonths`) alongside **always-current-month** fields (`currentMonth`, `currentMonthKey`, `currentMonthRoiMultiplier`).
  - Added Dashboard `조회 월 선택` dropdown (`TokenAnalyticsPanel.tsx`, defaults to current month, switchable to past months) and pinned `FloatingWidgetView.tsx` expanded footer strictly to `currentMonth` / `currentMonthRoiMultiplier` (`12월 누적 API 환산`).
- **Pre-Phase 11 UX Notice (`bb0d3a4`)**:
  - Added explicit current-device-only notice to `TokenAnalyticsPanel.tsx`: `※ 다른 기기와 연동되지 않으며, 현재 장비에서 사용한 로컬 토큰만 집계·환산합니다.`
- **`T11.2` (`f827567`)**:
  - Bumped monorepo version to `0.2.4` (`versionCode = 6`), updated `README.md`, verified `pnpm typecheck`, `pnpm test` (16/16), `cargo test --offline` (37 passed / 2 ignored), `pnpm tauri build --bundles nsis`, and `.\gradlew.bat --offline testDebugUnitTest assembleRelease`. Packaged 3 Release-only `v0.2.4` artifacts and deleted all 3 `v0.2.3` files.

### Phase 10 (`v0.2.3`, Android `versionCode = 5`) — Floating Widget Resize, Position Lock & Fast Auto-Polling
- **`T10.1` (`14572c5`)**:
  - Enabled mouse resizing on the frameless translucent floating widget (`tauri.conf.json` `resizable: true`, `minWidth: 260`, `minHeight: 76`; `capabilities/default.json` `allow-start-resize-dragging` + `allow-set-resizable`; 8-direction edge/corner resize handles + subtle bottom-right grip in `FloatingWidgetView.tsx`).
  - Persisted custom compact & expanded `(width, height)` in `AppSettings` via debounced `save_widget_size` with min/max clamping so dimensions survive lock toggles, compact↔expanded switches, and restarts.
  - Renamed `위젯 투과` to **`위치 잠금`** (`위치 잠금` ↔ `위치 잠금중` on Dashboard, tray menu, and widget badge); when active (`widget_click_through = true`), locks click-through (`set_ignore_cursor_events(true)`), drag, and resizing (`set_resizable(false)` + hidden handles).
- **`T10.2` (`39a985e`)**:
  - Lowered Windows auto-polling default from `180s` to **`30s`** (with `pollingIntervalCustomized` flag so legacy uncustomized `180s` auto-migrates to `30s` once while explicit user picks including `3분` persist), lowered floor to `15s`, lowered scheduler background ticker & manual refresh cooldown to `5s`.
  - Added Dashboard `갱신` selector (`15초` / `30초` / `60초` / `3분`), synced local token auto-refresh interval to the selected polling interval, preserved `429` exponential backoff, updated `AGENTS.md` §4 & `shared/PROVIDER_SPECS.md` §3.
- **`T10.3` (`6ef2233`, cleanup `85fc984`)**: Bumped to `0.2.3` (`versionCode = 5`), updated `README.md`, packaged Release-only artifacts and removed `v0.2.2`.

### Phase 9 (`v0.2.2`, Android `versionCode = 4`) — Local Token Cache Fix & Antigravity Weekly Quota
- Reference brief: [`docs/PHASE9_HANDOFF.md`](docs/PHASE9_HANDOFF.md).
- **`T9.1` (`1633e80`)**: Fixed empty local token panel caused by concurrent dashboard+widget writes to a shared `token_index.json.tmp` — added unique temp paths `<name>.<pid>-<seq>.tmp` + transient rename retries (`storage.rs`), process-wide `TOKEN_SCAN_LOCK` + 5s `AggregatedTokenUsage` cache (`parser.rs`, `lib.rs`), corrupt `token_index.json` auto-quarantine (`.corrupt`) & rebuild, pruned `~/.gemini/antigravity*` and `~/.gemini/bin` from Gemini scan (`PROVIDER_SPECS.md` §4.2, cutting incremental scan to ~55ms), and displayed scan error instead of empty-state text in `TokenAnalyticsPanel.tsx`.
- **`T9.2` (`88e7508`)**: Ran ONE approved read-only `RetrieveUserQuotaSummary` probe against live `agy.exe` (`lsVersion: 2.38.0`, `Google AI Pro`), confirming `Gemini Models` exposes both `window="5h"` and `window="weekly"` (`bankedResets: []`). Recorded redacted schema in `shared/PROVIDER_SPECS.md` + synthetic fixture in `antigravity.rs`.
- **`T9.3` (`0e405a5`)**: Implemented strict two-method read-only RPC allowlist (`GetUserStatus` + `RetrieveUserQuotaSummary` via `validate_allowed_rpc_path`; explicitly blocks `ClaimBankedQuotaReset`), mapped Gemini summary buckets to `antigravity_gemini_5h` (`Gemini 5h 한도`/`5h`) & `antigravity_gemini_weekly` (`Gemini 주간 한도`/`7d`, Claude group hidden, `5h` sorted first), kept `GetUserStatus` fallback with reset-delta cycle inference (`<= 5h 5m` → `Rolling5h`, `> 24h` → `Weekly7d`), and updated specs + `AGENTS.md`.
- **`T9.4` (`b2e1109`, cleanup `9c88932`)**: Bumped to `0.2.2` (`versionCode = 4`), packaged Release-only artifacts and removed `v0.2.1`.

## Important Architectural & Environment Notes
- **Antigravity RPC Security Boundary**: `antigravity.rs` allows **ONLY** `GetUserStatus` and `RetrieveUserQuotaSummary` over loopback (`127.0.0.1`, preferring plain HTTP `httpPort`). **Never** call `ClaimBankedQuotaReset` or any other RPC; never persist or log `csrfToken`, `email`, `name`, or `profilePictureUrl`.
- **Dev Workstation Firewall (`S1 VP`)**: Blocks outbound internet TCP for unsigned executables (`usagepulse-windows.exe`, `cargo test` binaries) but **not loopback (`127.0.0.1`)**. Always use `--offline` with `cargo` and `.\gradlew.bat` (and `$env:CARGO_NET_OFFLINE = "true"` for `pnpm tauri build`), and use loopback fakes in unit tests.
- **PowerShell 5.1**: Do not use `&&` or `||`; use `; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }` after native commands (note: PowerShell cmdlets like `Remove-Item` do not set `$LASTEXITCODE`, so use `-ErrorAction Stop` for cmdlets).
- **Mandatory Rules (`AGENTS.md` §5)**:
  - **Release-Only Packaging**: Build and copy only the 3 production Release artifacts (never Debug APKs) into `releases/`.
  - **Release Cleanup Rule**: Keep only the current version in `releases/`; delete older-version files once the 3 new Release artifacts are verified present.
  - **Korean Commit Messages**: Write all commit messages in Korean (keep `<type>(<scope>):` prefix and identifiers as-is).

## Completed Phases Summary
- **Phase 0 (`T0.1`)**: Monorepo architecture, relay guides (`AGENTS.md`, `GEMINI.md`, `CLAUDE.md`), `shared/UI_DATA_SPEC.md`, `shared/PROVIDER_SPECS.md`, `shared/pricing.json`, `TASKS.md`, and `HANDOFF.md`.
- **Phase 1 (`T1.1` ~ `T1.4`)**: Windows React 19 + TypeScript + Tailwind workspace, shared core (`resetFormatter`, `pace`, `thresholds`), Tauri v2 Rust backend, `%APPDATA%` atomic JSON persistence, and Windows Credential Manager (`OsKeyringVault`) multi-account encryption.
- **Phase 2 (`T2.1` ~ `T2.4`)**: CLI credential auto-import (`~/.claude/.credentials.json` & `~/.gemini/oauth_creds.json`), isolated Claude WebView login, quota HTTP pollers with `429 Retry-After` jittered backoff, incremental `byte_offset` local token parser (`WTFSSMT` 7d bars), and `$ USD` / `₩ KRW` API cost + subscription ROI engine.
- **Phase 3 (`T3.1` ~ `T3.4`)**: Usage.day-style desktop dashboard, custom pricing/exchange-rate editor, Always-on-Top translucent floating widget (Compact Bar ↔ Expanded Card, opacity slider, `Ctrl+Shift+U` lock), and 32x32 RGBA dynamic `%` System Tray icon + menu.
- **Phase 4 (`T4.1` ~ `T4.5`)**: Android Native Kotlin 2.0 + Jetpack Compose + Jetpack Glance Gradle workspace, 100% parity shared core + JUnit vectors, Android Keystore `EncryptedSharedPreferences` vault, Claude WebView login, and quota repository.
- **Phase 5 (`T5.1` ~ `T5.4`)**: Jetpack Compose mobile dashboard, Android 14+ `QuotaForegroundService` status bar live `%` header, Jetpack Glance `2x1` Compact & `4x2` Detailed Home Widgets, and 70%/85% + Reset Completed push notifications.
- **Phase 6 (`T6.1` ~ `T6.3`)**: Field network diagnostics (full `reqwest` cause chains + firewall hint) and OAuth field fixes.
- **Phase 7 (`T7.1` ~ `T7.6`, `v0.2.0`)**: Distribution-ready Gemini sources — Android converted to Claude-only; Windows Antigravity local provider + read-only Gemini CLI polling; embedded Google OAuth client ID/secret & browser Google login removed.
- **Phase 8 (`T8.1` ~ `T8.3`, `v0.2.1`)**: Cross-platform Pace Marker display toggle (`showPaceMarker`, default `true`, [`docs/PHASE8_HANDOFF.md`](docs/PHASE8_HANDOFF.md)).
- **Phase 9 (`T9.1` ~ `T9.4`, `v0.2.2`)**: Local token scan concurrency lock / corrupt cache self-heal / Antigravity dir pruning + Antigravity `5h` & weekly Gemini quota windows (`GetUserStatus` + `RetrieveUserQuotaSummary`, [`docs/PHASE9_HANDOFF.md`](docs/PHASE9_HANDOFF.md)).
- **Phase 10 (`T10.1` ~ `T10.3`, `v0.2.3`)**: Floating widget 8-direction mouse resize + persisted dimensions, `위치 잠금` lock (click-through + drag + resize lock), and unified `30s` default auto-polling (`15초/30초/60초/3분` Dashboard selector synced with local token scan).
- **Phase 11 (`T11.1` ~ `T11.2`, `v0.2.4`)**: Current-device-only token notice, calendar-based token aggregation (Today / Calendar Week Mon–Sun / Calendar Month `YYYY-MM`, 400-day retention + v2 index auto-backfill), Dashboard month selector, and Floating Widget pinned to current calendar month.
- **Phase 12 (`T12.1` ~ `T12.17`, `v0.2.5`)**: Field issue fixes (Antigravity `agy.exe.old.*` updater liveness, read-only Claude CLI polling, 30s remote floor, 429 `Retry-After` manual-refresh protection, `리셋 지남` staleness UI), B1–B11 bug fixes, offline Rust→TS IPC type generation, cross-stack Rust/TS/Android refactor (`QuotaSyncCoordinator`, shared widget row model, `<Modal>`/`PROVIDER_META`/`PeriodCostCard`/StrictMode-safe `useTauriEvent`), shared test fixtures, and Android `libs.versions.toml`.

## Build & Verification Commands
- **Windows (`apps/windows`)**:
  ```powershell
  Set-Location apps/windows; $env:CARGO_NET_OFFLINE = "true"; pnpm typecheck; pnpm test; cargo test --offline --manifest-path src-tauri/Cargo.toml; pnpm tauri build --bundles nsis
  ```
- **Android (`apps/android`)**:
  ```powershell
  Set-Location apps/android; .\gradlew.bat --offline testDebugUnitTest assembleRelease
  ```
- **Packaged Distributables (`releases/`, Release-only per 2026-12-08 rule)**:
  - `releases/UsagePulse_Windows_Portable_v0.2.5.exe` (Standalone portable Windows `.exe`)
  - `releases/UsagePulse_Windows_Setup_v0.2.5_x64.exe` (Windows NSIS installer)
  - `releases/UsagePulse_Android_Release_v0.2.5.apk` (Signed installable Android Release `.apk`, `versionCode 7`)
