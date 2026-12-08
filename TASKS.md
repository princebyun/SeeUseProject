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
