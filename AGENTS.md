# AGENTS.md — UsagePulse Master Architecture & Relay Engineering Guide

Welcome, Lead Engineer (**Gemini 4 Carbon** or **Claude Opus 5.5**).
**UsagePulse** (inspired by [usage.day](https://usage.day/)) is a serverless, privacy-first, multi-account AI usage & quota monitor built as a monorepo across **Windows (Tauri v2 + Rust + React)** and **Android (Native Kotlin + Jetpack Compose + Jetpack Glance)**.

Because this project is built via an infinite relay handoff between **Gemini 4 Carbon** and **Claude Opus 5.5** (where either agent's session can terminate abruptly upon reaching its quota cap), **every rule in this document is mandatory**.

---

## 1. Mandatory Relay Startup & Atomic Checkpoint Protocol

### 1.1 Session Startup Sequence (Every Turn / Relay Takeover)
Before writing or modifying any code in a new session, read in exact order:
1. `AGENTS.md` (this file)
2. `shared/UI_DATA_SPEC.md` & `shared/PROVIDER_SPECS.md`
3. `TASKS.md`
4. `HANDOFF.md`
5. Run `git status` and `git log -n 5 --oneline` to verify working tree state against `HANDOFF.md`.
   - If a previous agent was interrupted mid-task (`[~]` in `TASKS.md` with uncommitted changes), inspect `git diff`, finish or clean up that exact micro-task, verify build/tests pass, and commit before moving on.

### 1.2 Atomic Micro-Task Loop (`[~]` -> Code -> Verify -> `[x]` -> Commit)
Never batch multiple micro-tasks into a single commit. For **every single micro-task** (`T1.1`, `T1.2`, ...):
1. **Pre-Flight**: Mark the task `[~]` in `TASKS.md` and update `HANDOFF.md` (`Status: IN_PROGRESS`, active agent name, target files).
2. **Implement**: Write clean, modular, production-grade code adhering strictly to `shared/UI_DATA_SPEC.md` and `shared/PROVIDER_SPECS.md`.
3. **Verify**: Execute typecheck, compiler check, and unit tests for the touched workspace (`pnpm test` / `pnpm typecheck`, `cargo test` / `cargo check`, or `./gradlew testDebugUnitTest compileDebugKotlin`). Fix all errors and warnings before proceeding.
4. **Checkpoint**:
   - Mark the task `[x]` in `TASKS.md`.
   - Update `HANDOFF.md` with completed summary, modified files, verification output, and the **exact first shell command** for the next micro-task.
   - Commit immediately: `git add -A; git commit -m "feat(<scope>): <TaskID> 완료 - <한글 요약>"` (commit messages in Korean, see §5).

---

## 2. Core Architectural Principles

1. **100% Serverless & Offline-Capable Local Architecture**:
   - **Zero** custom backend servers, **zero** external cloud databases, and **zero** cross-device sync services.
   - All polling happens directly from the user's device to official provider endpoints using the user's own authenticated credentials.
2. **Strict Multi-Account Isolation (`ProviderAccount`)**:
   - A user's Claude account(s) and Gemini account(s) are completely independent entities.
   - Multiple accounts per provider are supported with user-defined aliases (e.g., `Personal`, `Work`, `Client A`).
   - Credentials/cookies/OAuth tokens are encrypted per `accountId` inside the OS native secure enclave:
     - **Windows**: Windows Credential Manager (`CredWriteW` / `CredReadW` via Rust `keyring` crate or `windows-sys`) — only non-sensitive account metadata lives in `%APPDATA%/com.usagepulse.desktop/accounts.json`.
     - **Android**: AES-256-GCM with a key inside the Android Keystore (`data/CredentialVault.kt`, T27.9), one entry per `accountId`. A Keystore (or, on Windows, a Credential Manager, T29.1) that does not answer is a temporary failure, never an expired login.
   - **Never** log raw session cookies, `sessionKey`, `accessToken`, or `refreshToken` to stdout, files, or crash logs.
   - Record failures only through the local diagnostic log (Windows `diagnostics.rs` -> `%APPDATA%/com.usagepulse.desktop/diagnostics.log`; Android `core/DiagnosticLog.kt` -> private app storage). It hides tokens, ids, e-mail addresses and the home folder, keeps at most two 256 KB files and is never sent anywhere (T25.8, T25.9). Both use the same redaction rules.
3. **Shared Core Parity + Ecosystem-Specific Extensions**:
   - **100% Identical Shared Core (Windows & Android)**:
     - Real-time quota utilization (`%`):
       - **Claude (Windows & Android)**: `5h` rolling session, `7d` weekly all-models, model-specific weekly (`Opus`, `Sonnet` when returned), and `Extra usage` when enabled.
       - **Gemini (Windows-only)**: Real-time per-pool / `5h` + weekly quota utilization & reset times from the local Antigravity agent (`GetUserStatus` + `RetrieveUserQuotaSummary`, Gemini groups/pools only) or read-only Gemini CLI (`retrieveUserQuota`).
     - Precision local Reset Date + Reset Time + Countdown formatting (`오늘 오후 4:30 (1h 42m 후)`, `내일 12/08(화) 오전 2:15 (4h 10m 후)`, `12/11(금) 오전 10:00 (3d 22h 후)`, plus compact `12/11(금) 10:00` ↔ `3d 22h` toggle).
     - Global `사용한 %` (Used %) ↔ `남은 %` (Remaining %) display toggle.
     - **Pace Marker** tick overlaid on every cyclic progress bar with a known cycle (`5h`, `24h`, `7d`) showing elapsed cycle time vs. quota consumed (omitted when `cycleDurationSeconds` is unknown/`null`).
     - Unified color thresholds (always evaluated on **used %**): `< 70%` Stable (Emerald/Blue), `70% – 84.9%` Caution (Amber/Orange), `>= 85%` Critical (Rose/Red).
   - **Windows-Exclusive Extensions (`apps/windows`)**:
     - Local Gemini sources: live Antigravity agent loopback polling (`GetUserStatus` + `RetrieveUserQuotaSummary`, no Google login or stored credential; never `ClaimBankedQuotaReset`) and read-only Gemini CLI (`~/.gemini/oauth_creds.json`) polling.
     - Incremental byte-offset local log parser (`%APPDATA%` cache, zero external DB) for Claude Code (`~/.claude/projects/**/*.jsonl`) & Gemini CLI (`~/.gemini/tmp/**/chats/*.json`, OpenTelemetry `.jsonl`), tracking `input`, `output`, `cache_write`, `cache_read`, and `thinking` tokens per model.
     - Today's total token counter + Usage.day-style 7-day (`WTFSSMT` / rolling 7-day weekday initials) bar chart.
     - API Equivalent Cost (`$ USD` & `₩ KRW` for Day / Week / Month) driven by `shared/pricing.json` (`thinking` billed at output rate, user-editable unit prices & KRW exchange rate) + Subscription **ROI Multiplier** (e.g., `3.4x of $20/mo Pro`).
     - Frameless translucent **Always-on-Top Floating Widget** (`alwaysOnTop: true`, `decorations: false`, `skipTaskbar: true`) with Compact Bar ↔ Expanded Card toggle, opacity slider, **Mouse Click-Through Lock** (`set_ignore_cursor_events` + `Ctrl+Shift+U` global hotkey + Tray menu toggle), and dynamic `%` System Tray icon + dashboard popover.
   - **Android-Exclusive Extensions (`apps/android` — Claude-Only)**:
     - Clean Claude-only mobile UI (**no Gemini UI and no empty/disabled PC local token screens**).
     - Direct multi-account auth: Secure in-app `WebView` cookie capture for Claude (`sessionKey`).
     - **Persistent Status Bar Header (`ForegroundService`, Android 14+ `specialUse` / `dataSync` compatible)**: Silent ongoing notification rendering live `%` bitmap icons (`IconCompat.createWithBitmap`) directly in the status bar header (**Single Peak `%` Mode**; legacy Dual settings map cleanly to Single Peak), plus rich expanded notification (`5h`/`7d` %, reset date/time, manual Refresh button).
     - **Jetpack Glance Home Widgets**: `2x1` Compact Widget & `4x2` Detailed Multi-Account Widget with `MM/DD(요일) HH:mm` ↔ countdown toggle and manual refresh.
     - **Smart Push Alerts**: `70%` caution, `85%` critical threshold notifications (deduplicated per reset cycle), and **Quota Reset Completed** push notifications.

---

## 3. Monorepo Directory Structure

```text
seeUseProject/
├── AGENTS.md                     # Master architecture & relay rules
├── GEMINI.md                     # Gemini Carbon entry instructions
├── CLAUDE.md                     # Claude Opus 5.5 entry instructions
├── TASKS.md                      # Atomic micro-task checklist (Phase 0 ~ Phase 9)
├── HANDOFF.md                    # Live relay baton state
├── docs/                         # Phase plans & relay handoff briefs
│   ├── PHASE7_PLAN.md            # Phase 7 work plan & decisions (Korean)
│   ├── PHASE7_HANDOFF.md         # Phase 7 relay handoff brief (English)
│   ├── PHASE8_HANDOFF.md         # Phase 8 relay handoff brief (showPaceMarker toggle)
│   └── PHASE9_HANDOFF.md         # Phase 9 relay handoff brief (token cache fix, Antigravity weekly quota)
├── shared/
│   ├── UI_DATA_SPEC.md           # Canonical data schema, reset formatting, Pace & threshold math
│   ├── PROVIDER_SPECS.md         # Claude & Gemini API schemas, auth flows, backoff & local log formats
│   └── pricing.json              # Canonical 1M-token USD pricing catalog & default subscription tiers
├── apps/
│   ├── windows/                  # Tauri v2 + Rust + React 19 + TypeScript + Tailwind CSS + Vitest
│   │   ├── package.json
│   │   ├── src/
│   │   │   ├── core/             # Shared spec implementation (formatters, pace, thresholds, ROI)
│   │   │   ├── components/       # Dashboard, FloatingWidget, QuotaBarWithPace, TokenChart7d
│   │   │   ├── hooks/            # Tauri IPC state & live countdown hooks
│   │   │   └── types/            # TypeScript interfaces matching UI_DATA_SPEC.md
│   │   └── src-tauri/
│   │       ├── Cargo.toml
│   │       ├── tauri.conf.json
│   │       ├── windows/          # Installer hook: the uninstaller removes the saved logins (T29.3)
│   │       └── src/
│   │           ├── models.rs     # Rust domain models
│   │           ├── storage.rs    # %APPDATA% atomic JSON persistence
│   │           ├── diagnostics.rs # Local-only diagnostic log with secret redaction
│   │           ├── vault.rs      # Windows Credential Manager encryption per ProviderAccount
│   │           ├── auth.rs       # Auto-detect CLI creds + Claude WebView login
│   │           ├── providers/    # claude.rs, gemini.rs, antigravity.rs + backoff scheduler
│   │           ├── tokens/       # scanner.rs (byte_offset incremental), log_lines.rs, index.rs, usage.rs & pricing.rs (USD/KRW/ROI)
│   │           └── tray.rs       # Dynamic % icon renderer, popover, click-through hotkey
│   └── android/                  # Native Kotlin + Jetpack Compose + Jetpack Glance (Claude-only)
│       ├── settings.gradle.kts
│       ├── build.gradle.kts
│       └── app/
│           ├── build.gradle.kts
│           └── src/
│               ├── main/java/com/usagepulse/android/
│               │   ├── core/         # QuotaModels, ResetTimeFormatter, PaceCalculator, Thresholds
│               │   ├── data/         # SecureAccountStore, ClaudeQuotaClient, QuotaRepository
│               │   ├── auth/         # ClaudeLoginWebView (Claude sessionKey capture)
│               │   ├── service/      # QuotaForegroundService, StatusBarBitmapIconFactory
│               │   ├── widget/       # CompactQuotaWidget (2x1), DetailedQuotaWidget (4x2)
│               │   ├── notification/ # QuotaAlertEvaluator, ResetAlarmReceiver / WorkManager
│               │   └── ui/           # Jetpack Compose Material 3 Dashboard & Settings
│               └── test/java/com/usagepulse/android/
│                   └── ...           # JUnit tests verifying 100% parity with Windows core
```

---

## 4. Provider API Polling & Rate-Limit Safety Rules

1. **Claude Polling Priority**:
   - **Primary**: `GET https://claude.ai/api/organizations/{org_id}/usage` authenticated with `Cookie: sessionKey=<key>` (avoids aggressive `429` limits seen on OAuth endpoints). Discover `org_id` once via `GET https://claude.ai/api/organizations` and cache `org_id` on `ProviderAccount`.
   - **Secondary Fallback**: `GET https://api.anthropic.com/api/oauth/usage` with `Authorization: Bearer <accessToken>`, `anthropic-beta: oauth-2025-04-20` and an honest `User-Agent: UsagePulse/<version>` ONLY when an account is imported from `~/.claude/.credentials.json` without a web `sessionKey`. **Never** send Claude Code's own User-Agent to get around this endpoint's rate limit.
2. **Minimum Polling Intervals & Debounce**:
   - **Windows**: Background auto-poll default **30 seconds** (user-selectable `30s` / `60s` / `180s` in dashboard; the `15s` option was removed in T14.1 and saved values below `30s` normalize to `30s`; floor `30s` for every source & token analytics, manual refresh cooldown `5s`; local token analytics auto-refresh syncs to the selected interval). **Claude Code (`cli_oauth`) polls `/api/oauth/usage` at most every `1 minute` with a `60s` manual refresh cooldown** (T14.2 set 5 minutes; lowered to 1 minute by user decision in T15.1), because that endpoint answers faster polling with `429` loops that can last hours.
   - **Android**: Background auto-poll default **180 seconds (3 minutes)** (user-selectable `1` / `3` / `5` minutes in the settings, floor `60s`, manual refresh cooldown `15s`).
3. **429 / 5xx Fixed Backoff with Jitter**:
   - On HTTP `429 Too Many Requests`: fixed `delay = max(retryAfter ?? 0, 60s, source floor) + random(0..15s)` that does **not** grow with consecutive `429`s (user decision, T15.1); a short or zero `Retry-After` (Anthropic sends `retry-after: 0`) falls back to `60s`, a longer `Retry-After` (seconds or HTTP-date) is honored up to 24 hours (T27.5). `5xx` / network / parse errors wait a fixed `delay = max(60s, source floor) + random(0..15s)` without `Retry-After` and with no escalation (user decisions, T16.1 & T17.9). **Manual refresh also honors active `429` `backoffUntil`** so clicks never reset or extend the server's rate-limit window.
   - On HTTP `401` / `403`:
     - For Claude `web_session` accounts, mark account status `auth_expired` and stop background polling for that account until user re-authenticates (preventing ban loops).
     - For Windows read-only local/CLI sources (`antigravity_local`, Claude `cli_oauth`, or Gemini `cli_oauth`), **never** run OAuth refresh or mark `auth_expired`: retain the last snapshot (`isStale = true`) with a localized hint (`Antigravity를 실행하면 갱신됩니다` / `Claude Code를 실행하면 갱신됩니다` / `Gemini CLI를 실행하면 갱신됩니다`) and keep the normal polling interval (on Antigravity `401`, re-read the hub file on the next poll).
   - Always retain and render `lastKnownSnapshot` with a `stale / backoff until HH:mm` indicator so widgets never go blank.

---

## 5. Host Workstation Environment Notes (Windows PowerShell)

- **Shell**: Windows PowerShell 5.1 (`;` statement separator — do **not** use bash `&&` or `||` in PowerShell commands; check `$LASTEXITCODE`).
- **Installed Toolchains Verified**:
  - `git` 2.45+, `node` v24+, `pnpm` 10+, `cargo` / `rustc` 1.91+ (MSVC), `java` 17 LTS, Android SDK (`C:\Users\plani\AppData\Local\Android\Sdk`, `platforms/android-36`, `build-tools/36.0.0`).
- **File Paths in Docs/Commits**: Keep code cross-platform clean (`std::path::PathBuf` in Rust), and handle `%USERPROFILE%\.claude` / `%USERPROFILE%\.gemini` seamlessly on Windows.
- **Release Packaging Rule (User Instruction, 2026-12-08)**: When building distributables (`releases/`), build and package **production Release artifacts only** (`UsagePulse_Windows_Setup_v<ver>_x64.exe`, `UsagePulse_Windows_Portable_v<ver>.exe`, `UsagePulse_Android_Release_v<ver>.apk`). **Never** build or package test/debug distributables (such as Android Debug APKs via `assembleDebug` or `UsagePulse_Android_Debug_v*.apk`) into `releases/`. (Running unit tests like `testDebugUnitTest` for verification is still required.)
- **Release Cleanup Rule (User Instruction, 2026-12-08)**: `releases/` holds **only the current version** (exactly the 3 Release artifacts above for the version in `apps/windows/package.json` / Android `versionName`). After copying a new version's artifacts into `releases/` and confirming all 3 are present, delete every older-version file in `releases/` (`UsagePulse_*_v<old-ver>*`) without asking again, and report the removed files in `HANDOFF.md` and to the user. Never delete the current version's files or anything outside `releases/`.
- **Commit Message Language Rule (User Instruction, 2026-12-08)**: Write every commit message **in Korean** (summary line and body). Keep the conventional prefix `<type>(<scope>):` and identifiers (task IDs, file/function names, versions) as-is, e.g. `feat(windows): T9.1 완료 - 로컬 토큰 스캔 동시 실행 방지 및 손상 캐시 자동 복구`. Required trailers such as `Co-Authored-By:` stay unchanged.
