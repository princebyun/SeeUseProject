# TASKS.md — UsagePulse Atomic Relay Checklist

Legend:
- `[ ]` Pending
- `[~]` In Progress (currently active micro-task — inspect `HANDOFF.md` & `git diff`)
- `[x]` Completed, Verified & Committed

> **Relay Rule**: Never batch commits! Each micro-task (`T0.1` .. `T5.4`) MUST follow:
> `[~]` in `TASKS.md` + `HANDOFF.md` -> Implement -> Compile/Test Pass -> `[x]` in `TASKS.md` + `HANDOFF.md` -> `git commit`.

---

## Phase 0: Architecture, Shared Specs & Relay Handoff Setup
- [x] **T0.1**: Initialize Git repo, `.gitignore`, monorepo directories (`shared/`, `apps/windows/`, `apps/android/`), root relay docs (`AGENTS.md`, `GEMINI.md`, `CLAUDE.md`), shared specs (`shared/UI_DATA_SPEC.md`, `shared/PROVIDER_SPECS.md`, `shared/pricing.json`), `TASKS.md`, and `HANDOFF.md`.

---

## Phase 1: Windows Workspace & Shared Core Engine (`apps/windows`)
- [x] **T1.1**: Scaffold `apps/windows` frontend workspace (Vite + React 19 + TypeScript + Tailwind CSS + Vitest + `@tauri-apps/api`) and verify `pnpm typecheck` & `pnpm build`.
- [x] **T1.2**: Implement TypeScript shared core (`apps/windows/src/core/`): `ProviderAccount` & `QuotaWindow` domain types, precision local Reset Date/Time + Countdown formatter (`오늘`/`내일`/`MM/DD(요일)` + compact toggle), Pace Marker calculator, 70%/85% threshold evaluator, and `used%` ↔ `remaining%` helper + Vitest unit test suite covering all `UI_DATA_SPEC.md` vectors.
- [x] **T1.3**: Scaffold Tauri v2 Rust backend (`apps/windows/src-tauri/`): `Cargo.toml`, `tauri.conf.json`, icons, capabilities, Rust domain models (`models.rs`), and `%APPDATA%` JSON state persistence (`storage.rs`) + verify `cargo check` & `cargo test`.
- [x] **T1.4**: Implement Windows Credential Manager secure vault (`src-tauri/src/vault.rs`) for isolated per-`ProviderAccount` secret encryption (`Personal`, `Work` aliases across Claude & Gemini) + account CRUD Tauri IPC commands + Rust unit tests.

---

## Phase 2: Windows Provider Auth, Quota Polling & Local Token/ROI Engine
- [x] **T2.1**: Implement Windows account discovery & manual auth (`src-tauri/src/auth.rs`): auto-import `~/.claude/.credentials.json` & `~/.gemini/oauth_creds.json`, embedded WebView `claude.ai` session capture, and system browser loopback OAuth 2.0 PKCE for multi-account Gemini login + Rust tests.
- [x] **T2.2**: Implement Rust quota HTTP pollers & rate-limit scheduler (`src-tauri/src/providers/claude.rs`, `gemini.rs`, `scheduler.rs`): `claude.ai/api/organizations/{org_id}/usage` primary + OAuth fallback, `cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota` (Proto3 omitted zero-fraction safe), min poll interval, `429 Retry-After`, and jittered exponential backoff + Rust unit tests.
- [x] **T2.3**: Implement incremental local token parser (`src-tauri/src/tokens/parser.rs`): `%APPDATA%` `byte_offset` cache for Claude Code (`~/.claude/projects/**/*.jsonl`, streaming message deduplication) and metadata/message cache for Gemini CLI (`~/.gemini/tmp/**/chats/*.json` + OTel `.jsonl`), tracking per-model `input`, `output`, `cache_write`, `cache_read`, `thinking` tokens + today & 7-day (`WTFSSMT`) daily buckets + Rust unit tests.
- [x] **T2.4**: Implement API cost & ROI engine (`src-tauri/src/tokens/pricing.rs`): load `shared/pricing.json` + user custom overrides & KRW exchange rate, compute Day/Week/Month `$ USD` & `₩ KRW` (`thinking` billed at output rate), and calculate subscription ROI multiplier + Tauri IPC wiring + Rust unit tests.

---

## Phase 3: Windows Desktop UI, Always-on-Top Floating Widget & System Tray
- [x] **T3.1**: Build Usage.day-style shared core React components (`QuotaBarWithPace`, `ResetTimeDisplay`, `AccountQuotaCard`, `DisplayModeToggle`) with 70%/85% threshold colors, Pace Marker tick & verdict badge, and compact/full reset toggle + component tests.
- [x] **T3.2**: Build Windows Token Analytics, API Cost/ROI Panel (`TokenChart7d` `WTFSSMT`, model breakdown table, `$ USD` / `₩ KRW` cards, ROI badge, custom pricing/exchange-rate editor modal) and Multi-Account Onboarding/Management modal.
- [x] **T3.3**: Implement frameless translucent Always-on-Top Floating Widget (`alwaysOnTop: true`, `decorations: false`, `skipTaskbar: true`): Compact Bar ↔ Expanded Card switcher, opacity slider, and mouse Click-Through Lock (`set_ignore_cursor_events`, `Ctrl+Shift+U` global shortcut) + multi-window routing.
- [x] **T3.4**: Implement dynamic System Tray (`src-tauri/src/tray.rs`): real-time peak `%` rendered RGBA tray icon, tray menu (Refresh Now, Toggle Click-Through Lock, Show/Hide Floating Widget, Open Dashboard, Quit), and tray click dashboard popover + full Windows frontend & Rust build/test verification.

---

## Phase 4: Android Native Core, Security Vault, Auth & Quota Engine (`apps/android`)
- [x] **T4.1**: Scaffold `apps/android` Gradle project (Kotlin, Jetpack Compose Material 3, Jetpack Glance, AppAuth `net.openid:appauth`, Security-Crypto, OkHttp/Serialization, WorkManager, JUnit) with Gradle Wrapper and verify `.\gradlew.bat compileDebugKotlin testDebugUnitTest`.
- [x] **T4.2**: Implement Android shared core (`core/QuotaModels.kt`, `ResetTimeFormatter.kt`, `PaceCalculator.kt`, `ThresholdEvaluator.kt`) with 100% parity to `shared/UI_DATA_SPEC.md` + JUnit unit tests matching all canonical KST/UTC vectors.
- [x] **T4.3**: Implement Android Keystore encrypted multi-account vault (`data/SecureAccountStore.kt` using `EncryptedSharedPreferences`) supporting isolated `ProviderAccount` entries (`Personal`, `Work`, etc.) for Claude & Gemini.
- [x] **T4.4**: Implement Android direct multi-account login flows: secure in-app `WebView` `sessionKey` capture for Claude (`auth/ClaudeLoginScreen.kt`) and **AppAuth (`net.openid:appauth`) Chrome Custom Tabs OAuth 2.0 PKCE** for Gemini (`auth/GeminiAppAuthManager.kt`).
- [x] **T4.5**: Implement Kotlin Claude & Gemini quota clients + repository (`data/ClaudeQuotaClient.kt`, `GeminiQuotaClient.kt`, `QuotaRepository.kt`) with `claude.ai/api/organizations/{org_id}/usage`, `retrieveUserQuota` Proto3 handling, rate-limit minimum interval, and jittered exponential backoff + JUnit tests.

---

## Phase 5: Android Compose Dashboard, Status Bar Header, Glance Widgets & Alerts
- [x] **T5.1**: Build Jetpack Compose mobile dashboard & account settings (`ui/dashboard/`): multi-account `5h`/`7d`/Opus/Sonnet/Extra/Gemini tier gauges, Pace Marker bars, exact reset date/time + compact toggle, global `사용한 %` ↔ `남은 %` toggle, and zero empty PC-token clutter.
- [x] **T5.2**: Implement Android 14+ `QuotaForegroundService` & `StatusBarIconRenderer` (`service/`): silent ongoing notification + `IconCompat.createWithBitmap` rendering live `%` numbers in the status bar header (**Single Peak `%` Mode** & **Claude + Gemini Dual Icons Mode**), plus expanded notification (`5h`/`7d` %, reset date/time, manual Refresh button).
- [x] **T5.3**: Implement Jetpack Glance home screen widgets (`widget/CompactQuotaWidget.kt` `2x1` and `widget/DetailedQuotaWidget.kt` `4x2`) with multi-account gauges, `MM/DD(요일) HH:mm` ↔ countdown toggle, and refresh action.
- [x] **T5.4**: Implement 70% / 85% threshold push alerts & exact Quota Reset Completed notifications (`notification/QuotaAlertManager.kt` + `WorkManager` / `AlarmManager` scheduling) + full end-to-end verification across `apps/windows` and `apps/android`.

---

## Phase 6: Field Bug Fixes — Network Diagnostics & Google OAuth
- [x] **T6.1**: Surface full network error cause chains on Windows (`reqwest` 0.12 `Display` hides causes such as `operation timed out`) for Gemini OAuth login, token refresh & Claude/Gemini quota polling, plus a Korean hint when a connection times out or cannot be established (endpoint firewall / offline) + Rust unit tests.
- [x] **T6.2**: Fix Windows Google OAuth `400 client_secret is missing`: pair the default Gemini CLI public installed-app client ID with its public client secret (overridable via custom input / `USAGEPULSE_GOOGLE_CLIENT_SECRET`) for loopback PKCE code exchange and token refresh (incl. CLI-imported accounts), surface Google `error_description` on OAuth failures + Rust unit tests.
- [x] **T6.3**: Fix Android Gemini OAuth (`Custom scheme URI not allowed` + missing `client_secret`): replace the AppAuth custom-scheme redirect with Chrome Custom Tabs + in-app loopback receiver (`http://127.0.0.1:<port>/oauth2callback`, PKCE S256), send `client_secret` on code exchange & refresh, update specs + JUnit tests.

---

## Phase 7: Distribution-Ready Gemini Sources (Android Claude-only · Windows Antigravity + Gemini CLI)
> Plan, investigation results & user decisions (2026-12-07): [`docs/PHASE7_PLAN.md`](docs/PHASE7_PLAN.md).
- [x] **T7.1**: Update specs & architecture docs for Phase 7: `shared/PROVIDER_SPECS.md` Gemini section (Antigravity local `GetUserStatus` source + read-only Gemini CLI file; drop the Google OAuth login & client-credential rules), `shared/UI_DATA_SPEC.md` (Gemini is Windows-only, `antigravity_local` auth method, `oauth_pkce` legacy-read only, source-not-running & unknown-cycle display rules), `AGENTS.md` (Android Claude-only, `docs/` in structure).
- [x] **T7.2**: Android Claude-only: remove Gemini login/quota code (`GeminiAppAuthManager`, `GoogleOAuthLoopback`, `GoogleTokenClient`, `GeminiQuotaClient`, `GeminiPkceCredential`), Gemini UI / widget / status-bar paths and the Claude+Gemini Dual mode, and `androidx.browser` if unused; keep legacy data readable (Dual → Single, keep `GEMINI` / `OAUTH_PKCE` enums), purge stored Gemini accounts once + JUnit tests.
- [x] **T7.3**: Windows Antigravity local quota provider (`src-tauri/src/providers/antigravity.rs`): live hub discovery from `%USERPROFILE%\.gemini\antigravity\daemon\hub_*.json` (alive `agy.exe` pid only), loopback-only `GetUserStatus` client (CSRF token never stored or logged; no other RPC methods), Gemini-pool parsing (hide non-Gemini pools, Proto3-omitted `remainingFraction`), quota-cycle observation + Rust tests with a redacted fixture.
- [x] **T7.4**: Windows integration: `antigravity_local` account (detect + connect in Account Manager, no vault credential), scheduler polling with a stale "Antigravity not running" state (not auth-expired), dashboard / floating widget / tray display + Rust & TS tests.
- [x] **T7.5**: Windows: remove the browser Google OAuth login and the embedded Gemini CLI client ID/secret (token refresh, env overrides, IPC command, UI button), make Gemini CLI import read-only (re-read `oauth_creds.json` every poll, no vault copy, no refresh, legacy vault copy removed) + tests; no real Google OAuth client values left under `apps/` or `shared/`.
- [x] **T7.6**: README update, version 0.2.0 (Windows + Android `versionCode` 2), full monorepo verification, rebuild `releases/` v0.2.0.

---

## Phase 8: Pace Marker Display Toggle (`showPaceMarker`)
> Handoff brief for Claude Opus 5.5 (user approved Option 1 on 2026-12-08): [`docs/PHASE8_HANDOFF.md`](docs/PHASE8_HANDOFF.md).
- [x] **T8.1**: Document `showPaceMarker` (default `true`) in `shared/UI_DATA_SPEC.md` and implement the Windows Pace Marker On/Off toggle across Rust `AppSettings` (`#[serde(default = "default_true")]`), TypeScript bridge/state, Dashboard UI toggle, `AccountQuotaCard`, `FloatingWidgetView`, and `QuotaBarWithPace` (hides vertical tick, verdict badge, and `시간 경과 %` when `false`) + Rust & Vitest tests.
- [x] **T8.2**: Implement Android `showPaceMarker: Boolean = true` in `AndroidAppSettings`, add Switch in `MobileSettingsDialog`, wire through `MobileAccountCard` to `QuotaGaugeRow` (hides Canvas tick, verdict badge, and `경과 %` when `false`) + JUnit legacy-default & persistence tests.
- [x] **T8.3**: Bump version to `0.2.1` (`versionCode = 3`), run full monorepo tests, and build/package **Release-only** `releases/` artifacts (Windows Setup, Windows Portable, Android Release APK — no Debug APK per 2026-12-08 rule).

---

## Phase 9: Local Token Analytics Fix & Antigravity Weekly Quota (Windows) + v0.2.2
> Handoff brief (investigation evidence, root causes, probe script, gates; user approved on 2026-12-08): [`docs/PHASE9_HANDOFF.md`](docs/PHASE9_HANDOFF.md).
- [x] **T9.1**: Fix the empty Windows local token panel: serialize concurrent `get_local_token_analytics` scans (dashboard + widget windows) with a process-wide lock + short result cache, unique temp file per `write_json_atomic` call, self-heal a corrupt `token_index.json` (move aside to `.corrupt` and rebuild), prune Antigravity-owned `~/.gemini/antigravity*` / `bin` dirs from the Gemini scan (`PROVIDER_SPECS.md` §4.2), show a scan error instead of the empty-state text + Rust concurrency/corruption/scope tests & Vitest.
- [x] **T9.2**: (User-approved 2026-12-08) Run ONE read-only `RetrieveUserQuotaSummary` probe against the live Antigravity agent (body `{}`, no `forceRefresh`, never `ClaimBankedQuotaReset`), record the redacted groups/buckets (`window`, `remainingFraction`, `resetTime`) in `shared/PROVIDER_SPECS.md` + a synthetic fixture, and apply the gate (weekly Gemini bucket present / absent / error → report to user).
- [x] **T9.3**: Windows Antigravity quota windows: explicit two-method RPC allowlist (`GetUserStatus` + `RetrieveUserQuotaSummary`), map Gemini summary buckets to `rolling_5h` / `weekly_7d` windows with `GetUserStatus` fallback, reset-delta cycle inference so 5 h pools get a Pace Marker, spec/AGENTS updates + Rust tests (if `T9.2` finds no weekly bucket: only the 5 h cycle inference, no new RPC).
- [x] **T9.4**: Bump to `0.2.2` (Android `versionCode = 4`), README, full monorepo verification, Release-only `releases/` packaging (Windows Setup, Windows Portable, Android Release APK), then delete `v0.2.1` files per the Release Cleanup Rule and report them.

---

## Phase 10: Floating Widget Resizing, Position Lock & Fast Auto-Polling (Windows) + v0.2.3
- [x] **T10.1**: Windows floating widget mouse resizing (8-direction frameless resize handles + persisted custom compact/expanded sizes) and rename `위젯 투과` button to `위치 잠금` (`위치 잠금` / `위치 잠금중`), locking click-through, drag, and resizing (`set_resizable(false)` + hidden handles) when active + Rust & Vitest tests.
- [x] **T10.2**: Unified fast auto-polling on Windows: lower default interval to `30s` (auto-migrate legacy uncustomized `180s` -> `30s`), lower floor to `15s`, add Dashboard `15초 / 30초 / 60초 / 3분` selector (syncing local token scan interval, keeping `429` exponential backoff), update specs + Rust & Vitest tests.
- [x] **T10.3**: Bump to `0.2.3` (Android `versionCode = 5`), update `README.md`, full monorepo verification, Release-only `releases/` packaging (Windows Setup, Windows Portable, Android Release APK), then delete `v0.2.2` files per the Release Cleanup Rule and report them.

---

## Phase 11: Calendar-Month Token Analytics, Month Selector & Current-Month Widget (Windows) + v0.2.4
- [x] **T11.1**: Switch Windows local token analytics from rolling 30d/7d to calendar periods (Today, Calendar Week Mon–Sun, Calendar Month `YYYY-MM`), expand index retention to 400 days with v2 cache auto-backfill, add Dashboard month selector (defaults to current month, switchable to past months), and pin Floating Widget monthly cost/ROI to current calendar month (`currentMonth`) + Rust & Vitest tests.
- [x] **T11.2**: Bump to `0.2.4` (Android `versionCode = 6`), update `README.md`, full monorepo verification, Release-only `releases/` packaging (Windows Setup, Windows Portable, Android Release APK), then delete `v0.2.3` files per the Release Cleanup Rule and report them.

---

## Phase 12: Field Issue Fixes (F1–F2), Bug Fixes (B1–B11) & Cross-Stack Refactoring + v0.2.5
> Audit brief & user decisions D1–D9 (2026-12-09): [`docs/REFACTOR_AUDIT_HANDOFF.md`](docs/REFACTOR_AUDIT_HANDOFF.md).
- [x] **T12.1**: Windows Rust (F1): Update Antigravity process-liveness check (`is_agy_image_path`) to accept updater-renamed `agy.exe.old.<suffix>` inside `~/.gemini/bin`, preserve the most specific fetch error across HTTP/HTTPS fallback, update `shared/PROVIDER_SPECS.md` §2.1 + Rust unit tests.
- [x] **T12.2**: Windows + Shared Spec (F2, D7–D9): Switch Claude `cli_oauth` to read `~/.claude/.credentials.json` on every poll (no vault copy, never refresh, stale hint without backoff), enforce 30s remote Claude polling floor while keeping user interval for local sources, honor `Retry-After` on manual refresh during `rate_limited`, implement `리셋 지남` + cause-specific staleness UI in banner/widget and `shared/UI_DATA_SPEC.md` (with Android parity in `T12.8`) + Rust & Vitest tests.
- [x] **T12.3**: Windows TS (B1, B2, W1): Introduce shared `<Modal>` mounting form content only while open (`PricingSettingsModal`, `AccountManagerModal`), remove polling interval field from pricing modal (D5), fix account card edit seeding + Vitest modal tests.
- [x] **T12.4**: Windows Rust (B3, B4, X3, P4): Read plan presets from `shared/pricing.json` (`Claude Team` $30 + placeholder preset, D2/D3), replace placeholder plan on discovery without overwriting user edits, fix Antigravity `$19.99` price, unify account creation/alias/web-session registration helpers + Rust tests.
- [x] **T12.5**: Windows Rust (B5, B9, X4, P2): Introduce `PollOutcome { Fetched, Skipped }` so backoff stops 5s tray redraws/broadcasts, add `events.rs` (`EVT_*`, `broadcast_state`, `poll_and_broadcast`), refresh tray in `update_account_metadata`, clean up scheduler disposition/metadata helpers + Rust tests.
- [x] **T12.6**: Windows Rust (B6, X5, C5): Add `quota_display.rs` (`ThresholdLevel`, `threshold_level`, `display_percent` using spec rounding) shared by tray icon & tooltip with `UI_DATA_SPEC.md` §6 vectors + Rust tests.
- [x] **T12.7**: Windows TS/Rust (B7, B8): Remove duplicate null reset branch in `ResetTimeDisplay` (delegate to core `리셋 시각 미정`), unify `MANUAL_REFRESH_COOLDOWN` constant across UI tooltip and Rust scheduler comment + Vitest tests.
- [x] **T12.8**: Android (B10, B11, A10, D1, D9): Use `ResetTimeFormatter.parseIsoInstant` in `PaceCalculator` & `QuotaRepository` with `+00:00` parity vector, switch 4×2 widget `DATETIME` mode to `formatResetCompact` (D1), add Android parity for `리셋 지남` staleness formatting (D9) + JUnit tests.
- [x] **T12.9**: Android (A2, A3, A5): Centralize 70/85 threshold constants & Compose/Glance colors in core, refactor `StatusBarIconRenderer` to use `ThresholdEvaluator.resolveDisplay` (removing dead `providerBadge` branch) + JUnit tests.
- [x] **T12.10**: Windows (X2): Centralize settings defaults & limits (`settingsLimits.ts` + Rust consts), read KRW default from catalog, drop duplicate `version` from `tauri.conf.json` + Rust & Vitest tests.
- [x] **T12.11**: Windows Rust Providers (P1, P3, P5, P6, P7, P8, X6): Add `StatusPolicy` + `send_checked`/`read_text`, unified CLI credential module, `WindowKind::default_cycle_seconds` & `QuotaWindow`/`AccountQuotaSnapshot` factories (explicitly excluding `MonthlyExtra` from peak), `resolve_remaining_fraction`, hint constructors & `seconds_until` + Rust tests.
- [x] **T12.12**: Windows Rust Core (C1–C3, C6–C10): Add `TokenScanCache::get_or_scan`, `CommandError`, `AppStorage::find_account`/`modify_settings`/`mutate`/`read_json_or_quarantine`, token-line parsing helpers & `PeriodUsage`, `Pricer`/`RateCard`, and shared app/tray constants + Rust tests.
- [x] **T12.13**: Windows IPC Type Generation (X1, D4): Spike and adopt `tauri-specta` (or offline-compatible generator if crates unavailable offline; confirm `u64`/`Option<T>`/`vault` exclusion) to eliminate hand-mirrored Rust ↔ TS IPC drift + full typecheck/tests.
- [x] **T12.14**: Windows TS UI (W2–W10): Add `PROVIDER_META`/`ProviderDot`, `<PeriodCostCard>`, `invokeOr` & `EMPTY_*` constants, `useTauriEvent` (StrictMode leak fix) & hook action helpers, formatting helpers (`formatRoi`, `formatPlainUsd`, `monthKey`), compact widget `ResetTimeDisplay`, core internals (`HIDDEN_PACE`, `PACE_VERDICT`), and small UI components (`NoticeBanner`, `IconButton`) + Vitest tests.
- [x] **T12.15**: Android Refactor (A1, A4, A6–A9, A11, A12): Introduce `UsagePulseApp` + `QuotaSyncCoordinator`, shared `WidgetState`/`WidgetPalette`/`WidgetHeader`/`windowRows`, `NotificationChannels`/`PendingIntents`/`markAlertFiredIfNew`, `AndroidAppSettings.normalized()`, `SecureAccountStore` helpers, `ClaudeWeb`/`ClaudeCookieParser`, Compose helper components & shared strings + JUnit tests.
- [x] **T12.16**: Cross-Stack Test Fixtures (P9, C11, W11, A13): Extract shared test support modules across Rust (`test_support.rs`), Windows Vitest helpers, and Android (`TestFixtures.kt` + table-driven vectors + `libs.versions.toml` if offline-safe) + full test verification.
- [x] **T12.17**: Release `v0.2.5` (D6): Bump version to `0.2.5` (Android `versionCode = 7`), update `README.md`, run full monorepo verification, build/package Release-only `releases/` artifacts (Windows Setup, Windows Portable, Android Release APK), delete `v0.2.4` files per Release Cleanup Rule, and report them.

---

## Phase 13: Visible Refresh Status (Last Refreshed · Next Check · Effective Interval) + v0.2.6
> User request (2026-12-09): the polling interval selector gives no visible feedback, so users cannot tell whether the chosen interval is applied. User approved the recommended scope (cards + effective interval + refresh pulse on Windows dashboard, widget/tray tooltip, Android last-refreshed time).
- [x] **T13.1**: Windows Rust: expose per-account runtime poll status (`AccountPollStatus`: configured/effective interval, floor applied, `lastAttemptAt`, `nextPollAt`, `pollState` scheduled/backoff/paused) from `QuotaScheduler` via `get_poll_status` command + `usagepulse://poll-status-updated` event (emitted on every broadcast and settings save), regenerate IPC types + Rust tests.
- [x] **T13.2**: Windows Dashboard + Shared Spec: add `shared/UI_DATA_SPEC.md` §7 refresh status display rules, TS core formatters (`formatRefreshedAgo`, `formatNextCheck`), `useUsagePulseState` poll-status wiring, `AccountQuotaCard` status line (`갱신 12초 전 · 다음 확인 18초 후 · 30초 주기`, floor/backoff/paused variants, 1s ticking, pulse dot on each poll attempt), and Dashboard `갱신` selector floor hint (`Claude 최소 30초`) + Vitest tests.
- [x] **T13.3**: Windows Floating Widget & Tray: last-refreshed/next-check/interval tooltip on compact rows, live `● N초 전 갱신` badge in each expanded account card header, and tray tooltip `마지막 갱신 HH:MM` line + Rust & Vitest tests.
- [x] **T13.4**: Android: `마지막 갱신 HH:MM` on dashboard account cards and foreground notification (`setWhen` + `setShowWhen` + expanded body line) per `UI_DATA_SPEC.md` §7.1 + JUnit tests.
- [x] **T13.5**: Release `v0.2.6` (Android `versionCode = 8`): bump versions, update `README.md`, full monorepo verification, Release-only `releases/` packaging, delete `v0.2.5` files per Release Cleanup Rule, and report them.

## Phase 14: Polling Interval Cleanup & Claude Code 429 Protection + v0.2.7
> User request (2026-12-09): remove the `15초` polling option, and re-check why `429` rate limiting keeps recurring. Root cause: Claude Code (`cli_oauth`) polled `GET /api/oauth/usage` every 30s; that endpoint is aggressively rate-limited and answers `429` with `retry-after: 0` (or no header), and the backoff floored `retry-after: 0` to ~60s without escalating, so the app retried about once a minute and never left the limit.
- [x] **T14.1**: Windows: remove the `15초` option from the Dashboard `갱신` selector (`30초` / `60초` / `3분`), raise `MIN_POLLING_INTERVAL_SECONDS` 15 → 30 in Rust & TS (saved `15` settings normalize to `30` on load/save), update `AGENTS.md` §4, `shared/PROVIDER_SPECS.md` §3, `README.md` + Rust & Vitest tests.
- [x] **T14.2**: Windows Rust: Claude Code (`cli_oauth`) 429 protection — 5-min minimum interval for `/api/oauth/usage`, escalating backoff `max(Retry-After, base·2^attempt)` capped at 30 min (`base = max(60s, effective interval)`, so `retry-after: 0` never shortens it), 60s manual-refresh cooldown for `cli_oauth`, honest `User-Agent: UsagePulse/<version>` on the OAuth usage request (never impersonate Claude Code), expose `manualRefreshCooldownSeconds` in `AccountPollStatus`, update `shared/PROVIDER_SPECS.md` §3 & `AGENTS.md` §4 + Rust tests.
- [x] **T14.3**: Windows UI: selector floor hint from poll status (`Claude Code 최소 5분`), refresh-status tooltip wording, per-account manual-refresh cooldown tooltip, and a `cli_oauth` 429 banner tip recommending the `claude.ai` login connection (separate rate-limit bucket); update `shared/UI_DATA_SPEC.md` §7 + Vitest tests.
- [x] **T14.4**: Android parity: `computeBackoffSeconds` escalates `max(Retry-After, 60·2^attempt)` capped at 30 min (a short or zero `Retry-After` no longer pins retries to ~60s) + JUnit tests.
- [x] **T14.5**: Release `v0.2.7` (Android `versionCode = 9`): bump versions, update `README.md`, full monorepo verification, Release-only `releases/` packaging, delete `v0.2.6` files per Release Cleanup Rule, and report them.

## Phase 15: Fixed 429 Retry Interval & 1-Minute Claude Code Floor + v0.2.8
> User decision (2026-12-09): remove the growing interval from the `429` backoff, and lower the Claude Code (`cli_oauth`) minimum polling interval from 5 minutes to **1 minute** (user accepted that `429` may repeat each interval until the limit clears).
- [x] **T15.1**: Windows: `429` retry delay fixed at `max(Retry-After, 60s, source floor) + jitter(0..15s)` with no escalation (5xx/network keep `min(1800, 60·2^attempt)`), `MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS` 300 → 60 (Rust & TS), update UI texts/tests, `shared/PROVIDER_SPECS.md` §1/§3, `AGENTS.md` §4, `shared/UI_DATA_SPEC.md` §7.2, `README.md`.
- [x] **T15.2**: Android parity: `429` retry delay fixed at `max(Retry-After, 60s) + jitter` (errors keep exponential) + JUnit tests.
- [x] **T15.3**: Release `v0.2.8` (Android `versionCode = 10`): bump versions, full verification, Release-only `releases/` packaging, delete `v0.2.7` files per Release Cleanup Rule, and report them.

## Phase 16: Fixed Retry Interval for 5xx / Network Errors + v0.2.9
> User request (2026-12-09): `5xx` (and the other backoff errors: network / parse) must also retry at a fixed interval instead of an escalating one, like `429` since Phase 15.
- [x] **T16.1**: Windows: every backoff error retries after a fixed `max(Retry-After ?? 0, 60s, source floor) + jitter(0..15s)` (single `compute_backoff_delay_seconds`), remove the escalating error backoff and the now-unused runtime `consecutive_failures` counter, update Rust tests, `shared/PROVIDER_SPECS.md` §3, `AGENTS.md` §4.
- [x] **T16.2**: Android parity: single fixed `computeBackoffSeconds(retryAfter)` for `429` and errors, remove `consecutiveFailures` escalation + JUnit tests.
- [x] **T16.3**: Release `v0.2.9` (Android `versionCode = 11`): bump versions, full verification, Release-only `releases/` packaging, delete `v0.2.8` files per Release Cleanup Rule, and report them.

---

## Phase 17: Post-v0.2.9 Bugs, Spec Parity & Stability + v0.2.10
> Audit brief (2026-12-10): [`docs/IMPROVEMENT_AUDIT_HANDOFF.md`](docs/IMPROVEMENT_AUDIT_HANDOFF.md). User approved sequential execution from Phase 17 and RP-1 Option A (document 5xx as fixed 60s + jitter without `Retry-After`).
- [x] **T17.1**: Windows Rust (`RS-1`): add `AppStorage::update_account` and `save_snapshot_if_account_exists` so in-flight scheduler polls never resurrect deleted accounts or overwrite disable/rename edits, and drop runtime poll state on `delete_account` + Rust unit tests.
- [x] **T17.2**: Android (`AD-2`, `AD-1`): add `updateAccountIfPresent` and `saveSnapshotIfAccountExists` in `SecureAccountStore` / `QuotaRepository` (prevent ghost `AUTH_EXPIRED` resurrection), map `r.body?.string()` `IOException` to `QuotaFetchException.NetworkError` in `ClaudeQuotaClient`, add catch-all in `refreshAccount` and `CoroutineExceptionHandler` on FGS scope + JUnit tests.
- [x] **T17.3**: Android Widgets (`AU-1`): collect `SecureAccountStore` `StateFlow`s via `collectAsState` inside `provideContent` in `CompactQuotaWidget` and `DetailedQuotaWidget` so updates during a Glance session render live + JUnit tests.
- [x] **T17.4**: Windows Token Pricing (`RT-1`): fix `shared/pricing.json` Claude model rates (Opus 5.5 / Sonnet 5.5 cache read, Haiku 5.5, Fable 5.x, Sonnet 4.x/3.x, Opus 4/4.1, narrow Haiku 4.5 prefix `claude-haiku-4`, bump `updatedAt`), refine longest-prefix matching in `pricing.rs`, split `ephemeral_1h_input_tokens` when present + per-model table Rust tests.
- [x] **T17.5**: Windows Account Modal (`WC-2`): filter plan presets to `provider === "claude"` on the Claude form in `AccountManagerModal`, and pass the selected plan preset through `open_claude_webview_login` so WebView login preserves the user's choice + Rust & Vitest tests.
- [x] **T17.6**: Cross-Platform Spec §7.1 (`RS-2`, `AU-6`, `AD-13`): stop stamping `fetchedAt = now` on `stale_empty` snapshots when no fetch ever succeeded on both Windows and Android so `방금 갱신` / `마지막 갱신` never shows before a real success + Rust, Vitest & JUnit tests.
- [x] **T17.7**: Windows Storage Recovery (`RS-3`): load `snapshots.json` and `settings.json` with `read_json_or_quarantine` so corrupt files are quarantined and reset instead of panicking at startup + Rust unit tests.
- [x] **T17.8**: Android Reset Alarms (`XC-2`, `AD-11`): ensure `QuotaResetReceiver` triggers an immediate sync that bypasses the polling interval gate, include `accountId` on reset alarm intents, and cancel/skip alarms for deleted or disabled accounts + JUnit tests.
- [x] **T17.9**: Docs & Comments Cleanup (`XS-1`, `RP-1` Option A): remove pre-Phase-16 backoff prose (`PROVIDER_SPECS.md` §3, `AGENTS.md` §4, `scheduler.rs` stale 5-min comment) and document `5xx` as fixed `max(60s, source floor) + jitter(0..15s)` without `Retry-After`.
- [x] **T17.10**: CI Workflow (`XS-5`): add `.github/workflows/ci.yml` with Windows (`pnpm typecheck`, `pnpm test`, `cargo test`) and Ubuntu (`./gradlew testDebugUnitTest`) jobs.
- [x] **T17.11**: Release `v0.2.10` (Android `versionCode = 12`): bump versions, update `README.md`, full monorepo verification, Release-only `releases/` packaging, delete `v0.2.9` files per Release Cleanup Rule, and report them.

---

## Phase 18: Cross-Stack Refactoring & File Splits + v0.2.11
> Audit brief §3 & §6: [`docs/IMPROVEMENT_AUDIT_HANDOFF.md`](docs/IMPROVEMENT_AUDIT_HANDOFF.md).
- [x] **T18.1**: Cross-stack single source (`RS-13`, `WK-3`, `XS-6`): add Rust drift test verifying `TauriCommandMap` against `generate_handler!`, emit `IPC_LIMITS` (including Claude Code 60s manual cooldown) from `ipc_schema.rs` replacing duplicated constants in `settingsLimits.ts`, and add `scripts/bump-version.ps1` for the 4 version files + Rust & Vitest tests.
- [x] **T18.2**: Windows TS copy cleanup (`WK-4`, `XC-1`, `WC-1`, `XC-4`): deduplicate `toEpochMs` and `resetFormatter` parsing, resolve unused `computeDisplayNumberText`, extract core `resolveAccountStatus` shared across `AccountQuotaCard` and `FloatingWidgetView` + Vitest tests.
- [x] **T18.3**: Cross-platform §3.4 stale rule consolidation (`AD-3`, `XC-3`, `AU-7`): centralize `StaleContext.of` on Android and apply §3.4 stale past-reset handling across Android FGS notification, Glance widgets, and dashboard, plus Windows tray icon/tooltip and card threshold badge + Rust, Vitest & JUnit tests.
- [x] **T18.4**: Windows UI file split (`WC-8`): split `FloatingWidgetView.tsx` into focused sub-components + `QuotaPercentChip` + Vitest tests.
- [x] **T18.5**: Android UI file split (`AU-8`): split `UsagePulseDashboardScreen.kt` into focused composables and extract `AccountStatusFormatter` + JUnit tests.
- [x] **T18.6**: Windows Rust provider split (`RP-7`): split `providers/antigravity.rs` into `providers/antigravity/{mod,hub,parse,rpc}.rs` + Rust tests.
- [x] **T18.7**: Release `v0.2.11` (Android `versionCode = 13`): bump versions via `scripts/bump-version.ps1`, update `README.md`, full monorepo verification, Release-only `releases/` packaging, delete `v0.2.10` files per Release Cleanup Rule, and report them.

---

## Phase 19: Reference-App Feature Additions + v0.2.12
> Audit brief §4 & §6: [`docs/IMPROVEMENT_AUDIT_HANDOFF.md`](docs/IMPROVEMENT_AUDIT_HANDOFF.md).
- [x] **T19.1**: Alert noise reduction (Android + spec): schedule reset alarms only when a window reached `>= 70%` and suppress `5h` threshold/reset alerts while `7d` is at `100%` + JUnit tests.
- [x] **T19.2**: Windows desktop alerts (`UI_DATA_SPEC.md` §8 + Rust + TS): document §8 cross-platform alert rules, implement Windows 70%/85% and reset alerts (`alerts.rs`, dedup keys in persisted state, settings toggles, toast delivery) + UI settings + Rust & Vitest tests.
- [x] **T19.3**: Auth-expiry alert (Windows + Android): one-shot notification on transition to `auth_expired` (`web_session` only) with re-login action on Android and desktop alert on Windows + Rust & JUnit tests.
- [x] **T19.4**: Windows tray tooltip breakdown: per-account `5h`/`7d` breakdown lines within 127 UTF-16 code units in `quota_display.rs` + Rust tests.
- [x] **T19.5**: Exhaustion forecast (`UI_DATA_SPEC.md` §4.4 + Windows & Android parity): document §4.4 formula and canonical parity vectors (`이 속도면 HH:MM 소진 (리셋 Xh 전)` when `over_pace`, elapsed `>= 15%` and `>= 30 min`), implement in Windows TS core/cards/widget and Android Kotlin core/dashboard + Vitest & JUnit tests.
- [x] **T19.6**: Release `v0.2.12` (Android `versionCode = 14`): bump versions via `scripts/bump-version.ps1`, update `README.md`, full monorepo verification, Release-only `releases/` packaging, delete `v0.2.11` files per Release Cleanup Rule, and report them.

---

## Phase 20: Remaining Audit Defects + v0.2.13
> User request (2026-12-30): register the 6 audit defects re-verified as still present at `2d22424` and work them in order, starting with RT-3. Audit brief: [`docs/IMPROVEMENT_AUDIT_HANDOFF.md`](docs/IMPROVEMENT_AUDIT_HANDOFF.md). The release (`T20.7`) was approved by the user on 2026-12-30.
- [x] **T20.1**: Windows token analytics (`RT-3`): count a Claude message once when resumed/forked sessions re-write the same `message.id` into several JSONL files (cross-file max-merge at aggregation, earliest date wins, file-local `offset:` ids never merged) + `shared/PROVIDER_SPECS.md` §4.1 + Rust tests.
- [x] **T20.2**: Account deletion confirmation (`AD-9`, `WC-5`): ask before deleting an account on Windows (`AccountManagerModal`, with a busy guard) and Android (dashboard) + tests.
- [x] **T20.3**: Android (`AD-8`): restore the status bar foreground service after device boot and app update when it is enabled in settings + JUnit tests.
- [x] **T20.4**: Android (`XS-2`): guard `EncryptedSharedPreferences` creation so an unreadable vault no longer crashes the app on launch + JUnit tests.
- [x] **T20.5**: Windows scheduler (`RS-5`): per-account in-flight guard so a manual refresh and the automatic poll never request the same account concurrently + Rust tests.
- [x] **T20.6**: Android (`AD-4`): accept the HTTP-date form of `Retry-After`, matching Rust + JUnit tests.
- [x] **T20.7**: Release `v0.2.13` (Android `versionCode = 15`): bump versions via `scripts/bump-version.ps1`, update `README.md`, full monorepo verification, Release-only `releases/` packaging, delete `v0.2.12` files per Release Cleanup Rule, and report them.

---

## Phase 21: Data Protection & Hang Prevention (audit stage 1)
> User request (2026-12-30): work through the 2026-12-30 architecture audit in the recommended order (Phases 21–25). Audit IDs are in parentheses (`C` critical, `M` important, `N` recommended, `U`/`P`/`O` roadmap); each line is self-contained. No release task is registered: ask the user before releasing.
- [x] **T21.1** (C1): Windows: create the Claude login window from an `async` command (a synchronous command deadlocks WebView2 on Windows, per the Tauri docs) and allow only one login window at a time + Rust tests.
- [x] **T21.2** (C2): Windows: single-instance guard (`tauri-plugin-single-instance`); a second launch only shows the existing dashboard, so two processes never overwrite each other's `accounts.json` / `settings.json`.
- [x] **T21.3** (M1): Windows: save only the changed settings (`patch_app_settings`, merged in Rust) and disable setting controls until the saved state is loaded, so defaults never overwrite saved settings + Rust & Vitest tests.
- [x] **T21.4** (M2): Windows: an unreadable `accounts.json` no longer ends the app silently — retry transient reads, keep readable accounts, preserve the original file, and show a native error dialog if startup still fails + Rust tests.
- [x] **T21.5** (M3): Android: isolate every polling cycle, post-refresh hook and widget update from exceptions, and handle a refused `startForeground` + JUnit tests.
- [x] **T21.6** (M13): Windows: open the login window in incognito mode, delete its `%TEMP%/usagepulse-claude-*` profile when it closes, and sweep leftovers at startup + Rust tests.

## Phase 22: Correct Numbers & Alerts (audit stage 2)
- [x] **T22.1** (M4): Android: widgets and the status bar notification mark stale / expired / failed values instead of showing them as live, and re-evaluate every minute + JUnit tests.
- [x] **T22.2** (M5): Android: record an alert as sent only after it was really posted; show a notice with a shortcut to system settings when notifications are blocked + JUnit tests.
- [x] **T22.9** (found while working on T22.2, do before T22.3): Windows & Android + `UI_DATA_SPEC.md` §8: the Claude API returns `resets_at` with different sub-second digits on every call, so one cycle was treated as a new cycle on every poll (`alerts.json` held 140 `70%` and 140 `reset completed` keys for one 7d cycle). Normalize reset times to the minute and prune old Android alert keys + Rust & JUnit tests.
- [x] **T22.3** (M6): Windows & Android + `UI_DATA_SPEC.md` §8: re-arm threshold alerts of windows without a reset time (Extra usage) when usage falls below 70% + Rust & JUnit tests.
- [x] **T22.4** (M10): Windows: a transient failure of Antigravity `RetrieveUserQuotaSummary` keeps the last windows as stale; the `GetUserStatus` fallback is used only for unsupported / missing Gemini groups + Rust tests.
- [x] **T22.5** (M14): `shared/pricing.json`: add Claude Opus 5.6 / Sonnet 5.6 / Haiku 5.5 rates as published, and stop an unknown newer minor version from silently inheriting an older price + Rust tests.
- [x] **T22.6** (M15): Windows: `자동 감지` is the default plan choice, and a plan detected for a CLI account replaces an import default the user never edited + Rust & Vitest tests.
- [x] **T22.7** (M16): Windows: count tokens of current Gemini CLI `chats/*.jsonl` records, merged by message id with older `.json` sessions + `PROVIDER_SPECS.md` §4.2 + Rust tests.
- [x] **T22.8** (M17): Windows: merging copies of one message recorded before and after the 5m/1h cache split never double counts cache-write tokens + Rust tests.

## Phase 23: Account Management (audit stage 3)
- [x] **T23.1** (M7): Windows & Android: `다시 로그인` on an expired account updates it in place; connecting the same CLI source twice reuses the existing account + tests.
- [x] **T23.2** (M8): Android & Windows: re-login clears the cached organization id and rediscovers it + tests.
- [x] **T23.3** (M9): Android: a re-login notification is consumed once, is ignored for deleted accounts, and is cancelled on account deletion + JUnit tests.
- [x] **T23.4** (M12): Windows: allow sign-in popups (https only) inside the isolated login session + Rust tests.
- [x] **T23.5** (U1): account card actions: organization selection and per-account pause.
- [x] **T23.6** (U2): Windows: staged loading (quota first, tokens later), loading / error / empty states and a retry button + Vitest tests.

## Phase 24: Foundation (audit stage 4)
- [x] **T24.1** (O2): tests for failure paths: `useUsagePulseState` hook, `QuotaRepository` state machine, provider error mapping.
- [x] **T24.2** (O3): CI: clippy, dependency advisories, release build and version check.
- [x] **T24.3** (M18, P1): Windows: keep the token index in memory, write compact JSON at most every few minutes, migrate (never reset) older index versions with a backup, split `parser.rs` + Rust tests.
- [x] **T24.4** (P3): Windows: debounce slider saves and write state files only when their content changed + tests.

## Phase 25: Convenience Features (audit stage 5)
- [x] **T25.1** (U3): Windows: explain why a refresh was skipped or failed and when the next attempt runs.
- [x] **T25.2** (U4): Windows: optional start with Windows (tray only) and remembered widget position / visibility.
- [x] **T25.3** (U5): Android widgets: show the most critical window and the number of hidden accounts + spec.
- [x] **T25.4** (U6): Android: polling interval selection (1 / 3 / 5 minutes) + spec.
- [x] **T25.5** (U7): Windows: mark models billed at an estimated rate and show the price table date.
- [x] **T25.6** (P2): Windows: poll accounts with bounded concurrency and broadcast each result as it arrives.
- [x] **T25.7** (P4): Android: refresh when the screen turns on, skip polling without accounts.
- [x] **T25.8** (O1): Windows: local-only diagnostic log with secret redaction and a React error boundary (N8).
- [x] **T25.9** (O1): Android: local-only diagnostic log with the same redaction, readable from the settings.

## Phase 26: v0.2.14 Release
> The user approved this release on 2026-12-30.
- [x] **T26.1**: Release `v0.2.14` (Android `versionCode = 16`): bump versions via `scripts/bump-version.ps1`, full monorepo verification, Release-only `releases/` packaging, delete `v0.2.13` files per Release Cleanup Rule, and report them.

## Phase 27: Remaining Audit Items
> User request (2026-12-30): continue with the remaining items of the 2026-12-30 audit in the recommended order. No release task is registered: ask the user before releasing.
- [x] **T27.1** (M11): Windows: use the Windows proxy settings and certificate store for provider requests.
- [x] **T27.2** (N2, N3): Windows & Android: never send the session cookie to another host (no redirects), check the `sessionKey` format before saving, hide the typed key on Android + tests.
- [x] **T27.3** (N1): Windows: content security policy, and no app permissions for the remote login window.
- [x] **T27.4** (N6): Windows & Android + spec: a temporary block (`403` with an HTML challenge page) retries with backoff instead of counting as an expired login + tests.
- [x] **T27.5** (N7): Windows & Android + spec: clock changes neither stop polling nor extend a backoff, and an extreme `Retry-After` is limited + tests.
- [x] **T27.6** (N10, N13, N14): Windows: remove unused dependencies and OAuth credential formats, reload once after an account change, cache the Gemini plan lookup + tests.
- [x] **T27.7**: Android: login screen with progress, error and retry; keeps its state on rotation; only sign-in hosts are allowed and the web session is cleared on close + tests.
- [x] **T27.8** (O4, N4): Android: own release signing key (kept outside the repository) and code shrinking. Installed apps must be reinstalled once.
- [x] **T27.9** (P5, N4): Android: separate storage for accounts, snapshots, settings and alert keys; replace the discontinued `security-crypto` library with Android Keystore AES-GCM + tests.

## Phase 28: Connection Guidance & v0.2.15 Release
> User request (2026-12-30): say on the card that a security program may be waiting for permission, correct the documents that blamed the missing code signature, then release `v0.2.15`.
- [x] **T28.1**: Windows: below a `네트워크 연결 실패` banner, say that a security program may be asking whether UsagePulse is allowed to connect; same advice in the diagnostic log + spec + Vitest tests.
- [x] **T28.2**: Docs: correct the description of the `S1 VP` firewall (it asks once per new program and does not judge by signature) in `README.md`, `HANDOFF.md` and the phase briefs.
- [x] **T28.3**: Release `v0.2.15` (Android `versionCode = 17`): bump versions via `scripts/bump-version.ps1`, full monorepo verification, Release-only `releases/` packaging, delete `v0.2.14` files per Release Cleanup Rule, and report them.

## Phase 29: Leftovers of the 2026-12-30 Audit
> User request (2026-12-30): fix the three leftovers reported after Phase 27, in the recommended order. No release task is registered: ask the user before releasing.
- [x] **T29.1**: Windows: a Credential Manager that does not answer is a temporary failure with backoff, not an expired login (same rule as Android T27.9) + spec + tests.
- [x] **T29.2**: Android: reset alerts that became due while the device was off or the app was not running are shown at the next app start, and alarms of later resets are set again without waiting for a poll + spec + tests.
- [x] **T29.3**: Windows: the uninstaller also removes the saved Claude logins from the Credential Manager when the user chooses to delete the application data + README + tests.

## Phase 30: v0.2.16 Release
> The user approved this release on 2026-12-31.
- [x] **T30.1**: Release `v0.2.16` (Android `versionCode = 18`): bump versions via `scripts/bump-version.ps1`, full monorepo verification, Release-only `releases/` packaging, delete `v0.2.15` files per Release Cleanup Rule, and report them.
