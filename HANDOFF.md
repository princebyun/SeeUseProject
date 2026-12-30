# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Active Agent**: Claude Opus 5.6
- **Current Task**: **T21.3** (READY)
- **Last Completed**: **T20.7** — Released `v0.2.13` (Android `versionCode = 15`) on 2026-12-30. Verified `pnpm typecheck`, `pnpm test` (46/46), `cargo test --offline` (80 passed / 2 ignored), `pnpm tauri build --bundles nsis` (`ProductVersion 0.2.13`), `.\gradlew.bat --offline testDebugUnitTest assembleRelease` (36/36; APK signed with the same certificate as `v0.2.12`). Packaged 3 Release-only artifacts and deleted the 3 `v0.2.12` files.
- **Previous Release**: **T19.6** — `v0.2.12` (Android `versionCode = 14`).
- **Phase 16 (user request, 2026-12-09)**: `5xx` / network / parse errors also retry at a fixed `max(Retry-After ?? 0, 60s, source floor) + jitter(0..15s)` (no escalation), like `429` since Phase 15. `T16.1` (`1364517`) Windows (single `compute_backoff_delay_seconds`, runtime `consecutive_failures` removed), `T16.2` (`7e340e3`) Android parity (single `computeBackoffSeconds`), `T16.3` `v0.2.9` release. No backoff path grows with consecutive failures anymore.
- **Phase 15 (user decision, 2026-12-09)**: `T15.1` (`e581918`) Windows `429` retry fixed at `max(Retry-After, 60s) + jitter` with no escalation (5xx/network keep exponential), Claude Code (`cli_oauth`) floor 300s → 60s; `T15.2` (`b84ac27`) Android parity; `T15.3` release. The user accepted that `429` may repeat every minute until the server lifts the limit; the `claude.ai` login connection remains the recommendation for frequent updates.
- **Working Tree State**: clean after the T21.2 commit.
- **Releases**: `releases/` holds only the 3 `v0.2.13` Release-only artifacts built on 2026-12-30 (not tracked in git); the 3 `v0.2.12` files (`UsagePulse_Android_Release_v0.2.12.apk`, `UsagePulse_Windows_Portable_v0.2.12.exe`, `UsagePulse_Windows_Setup_v0.2.12_x64.exe`) were deleted per the Release Cleanup Rule.
- **Remote (user instruction, 2026-12-07)**: `origin` = `https://github.com/princebyun/SeeUseProject.git` (branch `main`). After each atomic commit (written in Korean), run `git push origin main`.
- **Next Command**: `git status -sb; git log -n 5 --oneline; .\scripts\bump-version.ps1 -Check` when starting the next user request.

## Phases 21–25 Work (2026-12-30 audit, Claude Opus 5.6)
- **User request**: work through the 2026-12-30 architecture audit in the recommended order. Task list: `TASKS.md` Phases 21–25. No release is registered; ask the user before releasing.
- **Log**:
  - **T21.2** — Windows: `tauri-plugin-single-instance` is the first plugin (a second launch shows the existing dashboard and exits) and `AppStorage` is now loaded by `app_services_plugin()` right after it, so a second process never touches the data files. `Cargo.lock` only gained packages (no existing version changed). Tests: `cargo test --offline --lib` 82 passed / 2 ignored, clippy no errors.
  - **T21.1** — Windows: `open_claude_webview_login` is now an `async` command (WebView2 deadlocks when a window is built in a synchronous command) and a second login request focuses the open login window instead of creating another. Tests: `cargo test --offline --lib` 82 passed / 2 ignored.

## Galaxy Tab S11 AVF (ARM64 Linux Terminal) + Antigravity CLI APK Build Assessment (2026-12-15, Gemini 4 Neon) — Diagnosis Only
- **User question**: Whether the current repo is configured to build the Android APK on a Galaxy Tab S11 inside the AVF Linux Terminal (`aarch64` Debian VM) using Antigravity CLI (`agy`).
- **Conclusion**: **Not yet configured for AVF (`linux/arm64`)** — current config targets Windows x64 and GitHub Actions Ubuntu x86_64. However, `apps/android` is pure Kotlin + Compose (no NDK/C++), so it can build on AVF after minor repo & VM setup.
- **Already Compatible**:
  - `apps/android/app/build.gradle.kts`: pure Kotlin + Jetpack Compose + Jetpack Glance (no native NDK code); `assembleRelease` signs with the local `debug` key (`signingConfigs.getByName("debug")`) so the built APK can be sideloaded directly without an external keystore.
  - `apps/android/gradlew`: clean LF line endings (`CRLF = 0`); `apps/android/local.properties` is `.gitignore`d (no hardcoded Windows SDK path; uses `ANDROID_HOME`).
  - Antigravity CLI (`agy`): supports `linux/arm64` via official install script (`curl -fsSL https://antigravity.google/cli/install.sh | bash`).
- **Gaps / Blockers on AVF (`aarch64` Debian)**:
  1. **ARM64 `aapt2` incompatibility (primary blocker)**: AGP `8.7.3` (`apps/android/gradle/libs.versions.toml`) and Google Android SDK Build-Tools (`36.0.0`) ship Linux `aapt2` as `x86_64` ELF only, failing with `Exec format error` on `aarch64`. No `android.aapt2FromMavenOverride` or `qemu-user-static` + `binfmt_misc` setup script/guide is configured yet.
  2. **`apps/android/gradlew` lacks executable bit in Git**: tracked as `100644` (not `100755`), causing `Permission denied` on Linux right after clone unless `chmod +x gradlew` is run (currently worked around in `.github/workflows/ci.yml`).
  3. **Fixed Gradle JVM heap**: `apps/android/gradle.properties` hardcodes `org.gradle.jvmargs=-Xmx3072m`, which risks OOM on AVF VMs with `<= 4GB` RAM unless overridden (e.g., `-Xmx2048m` in `~/.gradle/gradle.properties`).
  4. **Windows-centric scripts & relay rules**: `scripts/bump-version.ps1` is PowerShell-only, and `AGENTS.md`/`GEMINI.md` assume PowerShell 5.1 + simultaneous Windows (`pnpm tauri build`) and Android release packaging. On AVF, workflows should target `apps/android` only (`./gradlew testDebugUnitTest assembleRelease`) and copy `app-release.apk` to shared Android storage for sideloading.
- **Proposed Next Steps (not implemented yet — awaiting user go-ahead)**:
  1. Commit executable bit (`100755`) on `apps/android/gradlew`.
  2. Add AVF Debian bootstrap script (`scripts/setup-avf-android.sh`) and guide (`docs/AVF_ANDROID_BUILD.md`) covering JDK 17, Android SDK (`platforms;android-36`, `build-tools;36.0.0`), ARM64 `aapt2` workaround (`qemu-user-static` + `binfmt_misc` or `android.aapt2FromMavenOverride`), and `agy` setup.
  3. Keep per-machine overrides (`org.gradle.jvmargs`, `android.aapt2FromMavenOverride`) in `~/.gradle/gradle.properties` so tracked Gradle files stay clean across Windows, CI, and AVF.

## Post-`v0.2.9` Audit (2026-12-10, Claude Opus 5.5) — Diagnosis Only
- **User request**: find refactoring/enhancement points, duplication/abstraction targets, and features worth adopting from reference apps. Full brief: [`docs/IMPROVEMENT_AUDIT_HANDOFF.md`](docs/IMPROVEMENT_AUDIT_HANDOFF.md) (line numbers at `8e523c5`).
- **Method**: 26-agent code audit with adversarial verification (109 findings kept, 4 refuted) + 5-agent research over ~38 reference apps (29 ideas, feasibility-checked). Top items re-verified by hand; `shared/pricing.json` checked against the official Claude pricing page on 2026-12-10.
- **P1 bugs**: `RS-1` Windows scheduler writes back a stale account clone (deleted/disabled/renamed accounts come back); `AD-2` same on Android (ghost `AUTH_EXPIRED` card); `AD-1` Android `body.string()` `IOException` escapes and crashes the FGS/ViewModel; `AU-1` Glance widgets read state before `provideContent`; `WC-2` Windows plan select ignored by WebView login; `RT-1` wrong `pricing.json` rates (Opus 5.5 / Sonnet 5.5 cache read 2× too high, Haiku 5.5 priced as Haiku 4.5 ≈10× too high, Fable 5.x missing → fallback 4–5× too low, Sonnet 4.x/3.x 33% too low).
- **Spec drift**: `stale_empty` snapshots stamp `fetchedAt = now` on both platforms (§7.1); §3.4 stale past-reset rule missing in the Android FGS notification and Windows tray/badge; docs still describe pre-Phase-16 backoff (`PROVIDER_SPECS` §3, `AGENTS.md:135`, `scheduler.rs:94-95`).
- **Open user decision**: `RP-1` — 5xx `Retry-After` is discarded (`ServerError(u16)` carries none) while the spec says `max(Retry-After, 60s, floor)`; fix the code or the docs.
- **Proposed phases** (not registered): Phase 17 bugs & stability, Phase 18 refactoring (cross-stack single source, copy cleanup, file splits), Phase 19 features (alert noise reduction, Windows toasts, auth-expiry alert, tray tooltip breakdown, exhaustion forecast).

## Phase 14 Work (2026-12-09, Claude Opus 5.5) — Polling Cleanup & Claude Code 429 Protection
- **User request**: remove the `15초` option; `429` keeps recurring on the Claude Code connection.
- **Root cause (field state + community reports, unofficial)**: the user's Claude account is `cli_oauth`, which polls `GET https://api.anthropic.com/api/oauth/usage`. That endpoint is aggressively rate-limited (limits can last hours, and Claude Code itself also calls it), and its `429` carries `retry-after: 0` or no header. `compute_backoff_delay_seconds` returned `max(retryAfter, 60) + jitter` without escalating whenever the header was present, so the app retried about once a minute and never left the limit.
- **Decision**: send an honest `User-Agent: UsagePulse/<version>`; **never** spoof Claude Code's User-Agent to get around the limit (some community tools do). Users who want frequent updates should connect via `claude.ai` (Claude 내장 WebView 로그인), which uses a different endpoint.
- **`T14.1` (`a93f967`)**: removed the `15초` option (`30초`/`60초`/`3분`); `MIN_POLLING_INTERVAL_SECONDS` 15 → 30 (Rust & TS), saved `15` normalizes to `30`.
- **`T14.2` (`1cc00e1`)**: `MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS = 300` (replaces the 30s remote-Claude floor); `compute_backoff_delay_seconds(attempt, retryAfter, base)` = `max(retryAfter, min(1800, max(60, base)·2^attempt)) + jitter(0..15)` with `backoff_base_seconds` 300 for `cli_oauth` else 60 (`retry-after: 0` → 300→600→1200→1800s); `CLAUDE_CLI_MANUAL_REFRESH_COOLDOWN_SECS = 60`; `QuotaScheduler::account_after_failure`; `AccountPollStatus.manualRefreshCooldownSeconds`; honest UA on both `/api/oauth/usage` requests; PROVIDER_SPECS §1/§3 + AGENTS §4.
- **`T14.3` (`960afb5`)**: `describeIntervalFloors` hint (`Claude Code 최소 5분`), `formatIntervalFloorReason` tooltip, `formatManualRefreshHint` (`1분 쿨다운`), `CLAUDE_CODE_RATE_LIMIT_TIP` under the `429` banner of `cli_oauth` cards; UI_DATA_SPEC §7.2 items 3/5 updated, 6/7 added.
- **`T14.4` (`2979183`)**: Android `computeBackoffSeconds` = `max(retryAfter ?: 0, min(1800, 60·2^attempt)) + jitter(0..15)` (Android is `claude.ai` web-session only, base 60s).
- **`T14.5`**: `v0.2.7` release (`versionCode = 9`).
- **Known limits**: (Superseded by Phase 15/16: the 5-min floor, the escalating backoff and the runtime `consecutiveFailures` counter no longer exist; every backoff is a fixed `max(Retry-After, 60s) + jitter`.) The startup poll runs once the persisted `backoffUntil` has passed. The rate-limit behavior of `/api/oauth/usage` comes from unofficial field reports; Anthropic does not document it.

## Phase 13 Work (2026-12-09, Claude Opus 5.5) — Visible Refresh Status
- **Goal (user request)**: the Dashboard `갱신` selector gave no visible feedback; show last refreshed time, next check countdown, and the effective interval (incl. the 30s remote Claude floor) on Windows, plus last refreshed time on Android.
- **`T13.1`**: Rust runtime poll status (`AccountPollStatus`, `PollState`, `compute_poll_status`, `QuotaScheduler::poll_statuses`, `get_poll_status`, `usagepulse://poll-status-updated`). Runtime-only — never written to `state.json`. `nextPollAt` is the due time; the 5s background ticker may start the poll up to 5s later.
- **`T13.2`**: Spec §7 + Windows dashboard card status line (`● 12초 전 갱신 · 다음 확인 18초 후 · 30초 주기(최소)`) with ping on each poll attempt, and the `Claude 최소 30초` selector hint. "갱신" uses `fetchedAt` (last success), so stale local sources honestly show old ages while the countdown/pulse proves polling continues.
- **`T13.3`**: Widget compact-row tooltip + expanded-card live badge, tray tooltip `마지막 갱신 HH:MM` (absolute, since the tray tooltip only updates on broadcast).
- **`T13.4`**: Android parity for §7.1 only (no countdown/interval line — Android polls via the foreground service loop and has no runtime poll status IPC).
- **`T13.5`**: `v0.2.6` release (`versionCode = 8`).
- **Commits**: `7360a84` (T13.1), `ba2dc69` (T13.2), `4672c55` (T13.3), `9c11e4a` (T13.4), T13.5 release commit.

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
- **Phase 13 (`T13.1` ~ `T13.5`, `v0.2.6`)**: Visible refresh status — Windows per-account runtime poll status IPC (`get_poll_status` / `poll-status-updated`), dashboard card line `N초 전 갱신 · 다음 확인 N초 후 · N초 주기(최소)` with poll ping, `Claude 최소 30초` selector hint, widget badge/tooltip, tray `마지막 갱신 HH:MM`, Android card + notification `마지막 갱신` (`UI_DATA_SPEC.md` §7).
- **Phase 14 (`T14.1` ~ `T14.5`, `v0.2.7`)**: Removed the `15초` polling option (floor `30s`), stopped the Claude Code (`cli_oauth`) `429` loop (5-min `/api/oauth/usage` floor, backoff escalating `300→600→1200→1800s` even on `retry-after: 0`, 60s manual cooldown, honest `UsagePulse/<version>` User-Agent), UI hints (`Claude Code 최소 5분`, `1분 쿨다운`, `claude.ai` login tip), and Android backoff parity.
- **Phase 15 (`T15.1` ~ `T15.3`, `v0.2.8`)**: Per user decision, `429` retries at a fixed `max(Retry-After, 60s)` without escalation (Windows & Android) and the Claude Code (`cli_oauth`) minimum interval is lowered to `1 minute` (`Claude Code 최소 1분` hint when `30초` is selected).
- **Phase 16 (`T16.1` ~ `T16.3`, `v0.2.9`)**: Per user request, `5xx` / network / parse errors also retry at a fixed `max(Retry-After, 60s)` without escalation (Windows & Android); the runtime consecutive-failure counters were removed.
- **Phase 17 (`T17.1` ~ `T17.11`, `v0.2.10`)**: Post-`v0.2.9` bugs & stability — prevented concurrent scheduler account resurrection/clobbering (`RS-1`, `AD-2`), caught Android `body.string()` `IOException` & added FGS `CoroutineExceptionHandler` (`AD-1`), switched Glance widgets to `collectAsState` inside `provideContent` (`AU-1`), fixed Claude rates in `shared/pricing.json` + boundary prefix matching + 1h cache writes (`RT-1`), filtered Claude plan presets & forwarded WebView plan preset (`WC-2`), stopped stamping `fetchedAt = now` on never-succeeded `stale_empty` snapshots (`RS-2`, `AU-6`, `AD-13`), quarantined corrupt `snapshots.json`/`settings.json` (`RS-3`), fixed Android post-reset sync interval-gate bypass & deleted/disabled account alarm guard (`XC-2`, `AD-11`), cleaned pre-Phase-16 docs + RP-1 Option A (`XS-1`), and added GitHub Actions CI (`XS-5`).
- **Phase 18 (`T18.1` ~ `T18.7`, `v0.2.11`)**: Cross-stack refactoring & file splits — Rust `generate_handler!` drift test + `IPC_LIMITS` codegen + `scripts/bump-version.ps1` (`RS-13`, `WK-3`, `XS-6`), deduplicated timestamp parsers & `resolveAccountStatus` & `computeDisplayNumberText` (`WK-4`, `XC-1`, `WC-1`, `XC-4`), unified §3.4 stale-past-reset `StaleContext.of` / `effective_peak_used_for_account` across FGS, widgets, tray & cards (`AD-3`, `XC-3`, `AU-7`), split `FloatingWidgetView.tsx` (`WC-8`), `UsagePulseDashboardScreen.kt` (`AU-8`), and `providers/antigravity/{mod,hub,parse,rpc}.rs` with cached loopback clients (`RP-7`, `RP-6`, `RP-10`).
- **Phase 19 (`T19.1` ~ `T19.6`, `v0.2.12`)**: Reference-app feature additions — cross-platform alert rules (`UI_DATA_SPEC.md` §8: `>= 70%` reset-alarm gate, `5h` suppression when account-wide `7d == 100%`), Windows native WinRT desktop toasts (`alerts.rs`, bounded `alerts.json`, `AlertSettingsModal.tsx`), one-shot `web_session` auth-expiry alerts (Windows toast + Android `"다시 로그인"` notification action updating the account in-place), Windows per-account `5h`/`7d` tray tooltip breakdown capped at 127 UTF-16 code units, and §4.4 exhaustion forecast (`이 속도면 HH:MM 소진 (리셋 Xh 전)`) with canonical KST parity across Windows & Android.
- **Phase 20 (`T20.1` ~ `T20.7`, `v0.2.13`)**: Remaining audit defects — cross-file Claude message dedup (`RT-3`), account deletion confirmation on both platforms (`AD-9`, `WC-5`), Android status bar service restore after boot/app update (`AD-8`), Android vault open guard + data extraction rules (`XS-2`), Windows per-account in-flight poll guard (`RS-5`), and Android HTTP-date `Retry-After` (`AD-4`).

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
  - `releases/UsagePulse_Windows_Portable_v0.2.13.exe` (Standalone portable Windows `.exe`)
  - `releases/UsagePulse_Windows_Setup_v0.2.13_x64.exe` (Windows NSIS installer)
  - `releases/UsagePulse_Android_Release_v0.2.13.apk` (Signed installable Android Release `.apk`, `versionCode 15`)
