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
- [ ] **T1.4**: Implement Windows Credential Manager secure vault (`src-tauri/src/vault.rs`) for isolated per-`ProviderAccount` secret encryption (`Personal`, `Work` aliases across Claude & Gemini) + account CRUD Tauri IPC commands + Rust unit tests.

---

## Phase 2: Windows Provider Auth, Quota Polling & Local Token/ROI Engine
- [ ] **T2.1**: Implement Windows account discovery & manual auth (`src-tauri/src/auth.rs`): auto-import `~/.claude/.credentials.json` & `~/.gemini/oauth_creds.json`, embedded WebView `claude.ai` session capture, and system browser loopback OAuth 2.0 PKCE for multi-account Gemini login + Rust tests.
- [ ] **T2.2**: Implement Rust quota HTTP pollers & rate-limit scheduler (`src-tauri/src/providers/claude.rs`, `gemini.rs`, `scheduler.rs`): `claude.ai/api/organizations/{org_id}/usage` primary + OAuth fallback, `cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota` (Proto3 omitted zero-fraction safe), min poll interval, `429 Retry-After`, and jittered exponential backoff + Rust unit tests.
- [ ] **T2.3**: Implement incremental local token parser (`src-tauri/src/tokens/parser.rs`): `%APPDATA%` `byte_offset` cache for Claude Code (`~/.claude/projects/**/*.jsonl`, streaming message deduplication) and metadata/message cache for Gemini CLI (`~/.gemini/tmp/**/chats/*.json` + OTel `.jsonl`), tracking per-model `input`, `output`, `cache_write`, `cache_read`, `thinking` tokens + today & 7-day (`WTFSSMT`) daily buckets + Rust unit tests.
- [ ] **T2.4**: Implement API cost & ROI engine (`src-tauri/src/tokens/pricing.rs`): load `shared/pricing.json` + user custom overrides & KRW exchange rate, compute Day/Week/Month `$ USD` & `₩ KRW` (`thinking` billed at output rate), and calculate subscription ROI multiplier + Tauri IPC wiring + Rust unit tests.

---

## Phase 3: Windows Desktop UI, Always-on-Top Floating Widget & System Tray
- [ ] **T3.1**: Build Usage.day-style shared core React components (`QuotaBarWithPace`, `ResetTimeDisplay`, `AccountQuotaCard`, `DisplayModeToggle`) with 70%/85% threshold colors, Pace Marker tick & verdict badge, and compact/full reset toggle + component tests.
- [ ] **T3.2**: Build Windows Token Analytics, API Cost/ROI Panel (`TokenChart7d` `WTFSSMT`, model breakdown table, `$ USD` / `₩ KRW` cards, ROI badge, custom pricing/exchange-rate editor modal) and Multi-Account Onboarding/Management modal.
- [ ] **T3.3**: Implement frameless translucent Always-on-Top Floating Widget (`alwaysOnTop: true`, `decorations: false`, `skipTaskbar: true`): Compact Bar ↔ Expanded Card switcher, opacity slider, and mouse Click-Through Lock (`set_ignore_cursor_events`, `Ctrl+Shift+U` global shortcut) + multi-window routing.
- [ ] **T3.4**: Implement dynamic System Tray (`src-tauri/src/tray.rs`): real-time peak `%` rendered RGBA tray icon, tray menu (Refresh Now, Toggle Click-Through Lock, Show/Hide Floating Widget, Open Dashboard, Quit), and tray click dashboard popover + full Windows frontend & Rust build/test verification.

---

## Phase 4: Android Native Core, Security Vault, Auth & Quota Engine (`apps/android`)
- [ ] **T4.1**: Scaffold `apps/android` Gradle project (Kotlin, Jetpack Compose Material 3, Jetpack Glance, AppAuth `net.openid:appauth`, Security-Crypto, OkHttp/Serialization, WorkManager, JUnit) with Gradle Wrapper and verify `.\gradlew.bat compileDebugKotlin testDebugUnitTest`.
- [ ] **T4.2**: Implement Android shared core (`core/QuotaModels.kt`, `ResetTimeFormatter.kt`, `PaceCalculator.kt`, `ThresholdEvaluator.kt`) with 100% parity to `shared/UI_DATA_SPEC.md` + JUnit unit tests matching all canonical KST/UTC vectors.
- [ ] **T4.3**: Implement Android Keystore encrypted multi-account vault (`data/SecureAccountStore.kt` using `EncryptedSharedPreferences`) supporting isolated `ProviderAccount` entries (`Personal`, `Work`, etc.) for Claude & Gemini.
- [ ] **T4.4**: Implement Android direct multi-account login flows: secure in-app `WebView` `sessionKey` capture for Claude (`auth/ClaudeLoginScreen.kt`) and **AppAuth (`net.openid:appauth`) Chrome Custom Tabs OAuth 2.0 PKCE** for Gemini (`auth/GeminiAppAuthManager.kt`).
- [ ] **T4.5**: Implement Kotlin Claude & Gemini quota clients + repository (`data/ClaudeQuotaClient.kt`, `GeminiQuotaClient.kt`, `QuotaRepository.kt`) with `claude.ai/api/organizations/{org_id}/usage`, `retrieveUserQuota` Proto3 handling, rate-limit minimum interval, and jittered exponential backoff + JUnit tests.

---

## Phase 5: Android Compose Dashboard, Status Bar Header, Glance Widgets & Alerts
- [ ] **T5.1**: Build Jetpack Compose mobile dashboard & account settings (`ui/dashboard/`): multi-account `5h`/`7d`/Opus/Sonnet/Extra/Gemini tier gauges, Pace Marker bars, exact reset date/time + compact toggle, global `사용한 %` ↔ `남은 %` toggle, and zero empty PC-token clutter.
- [ ] **T5.2**: Implement Android 14+ `QuotaForegroundService` & `StatusBarIconRenderer` (`service/`): silent ongoing notification + `IconCompat.createWithBitmap` rendering live `%` numbers in the status bar header (**Single Peak `%` Mode** & **Claude + Gemini Dual Icons Mode**), plus expanded notification (`5h`/`7d` %, reset date/time, manual Refresh button).
- [ ] **T5.3**: Implement Jetpack Glance home screen widgets (`widget/CompactQuotaWidget.kt` `2x1` and `widget/DetailedQuotaWidget.kt` `4x2`) with multi-account gauges, `MM/DD(요일) HH:mm` ↔ countdown toggle, and refresh action.
- [ ] **T5.4**: Implement 70% / 85% threshold push alerts & exact Quota Reset Completed notifications (`notification/QuotaAlertManager.kt` + `WorkManager` / `AlarmManager` scheduling) + full end-to-end verification across `apps/windows` and `apps/android`.
