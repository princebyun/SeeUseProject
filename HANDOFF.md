# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Last Active Agent**: Gemini 4 Carbon
- **Current Task**: `ALL COMPLETE` (Phase 0 ~ Phase 5, `T0.1` ~ `T5.4` 100% Completed, Verified & Committed)
- **Last Completed Task**: `T5.4` — Implemented 70% / 85% cycle-deduplicated threshold push notifications (`QuotaAlertManager.kt`), idle-safe `AlarmManager` exact Quota Reset Completed notifications (`QuotaResetReceiver.kt`), periodic/one-shot `WorkManager` sync (`QuotaSyncWorker.kt`), and verified full monorepo builds & unit test suites across Windows and Android.
- **Working Tree State**: Clean (`git status` empty)

## Completed Phases Summary
- **Phase 0 (`T0.1`)**: Monorepo architecture, relay guides (`AGENTS.md`, `GEMINI.md`, `CLAUDE.md`), `shared/UI_DATA_SPEC.md`, `shared/PROVIDER_SPECS.md`, `shared/pricing.json`, `TASKS.md`, and `HANDOFF.md`.
- **Phase 1 (`T1.1` ~ `T1.4`)**: Windows React 19 + TypeScript + Tailwind workspace, shared core (`resetFormatter`, `pace`, `thresholds`), Tauri v2 Rust backend, `%APPDATA%` atomic JSON persistence, and Windows Credential Manager (`OsKeyringVault`) multi-account encryption.
- **Phase 2 (`T2.1` ~ `T2.4`)**: CLI credential auto-import (`~/.claude/.credentials.json` & `~/.gemini/oauth_creds.json`), isolated Claude WebView login, Gemini loopback OAuth 2.0 PKCE, Claude/Gemini quota HTTP pollers with `429 Retry-After` jittered backoff, incremental `byte_offset` local token parser (`WTFSSMT` 7d bars), and `$ USD` / `₩ KRW` API cost + subscription ROI engine.
- **Phase 3 (`T3.1` ~ `T3.4`)**: Usage.day-style desktop dashboard, custom pricing/exchange-rate editor, Always-on-Top translucent floating widget (Compact Bar ↔ Expanded Card, opacity slider, `Ctrl+Shift+U` click-through lock), and 32x32 RGBA dynamic `%` System Tray icon + menu.
- **Phase 4 (`T4.1` ~ `T4.5`)**: Android Native Kotlin 2.0 + Jetpack Compose + Jetpack Glance + AppAuth Gradle workspace, 100% parity shared core + JUnit vectors, Android Keystore `EncryptedSharedPreferences` vault, Claude secure WebView login, Gemini AppAuth Chrome Custom Tabs PKCE, and Claude/Gemini quota repository.
- **Phase 5 (`T5.1` ~ `T5.4`)**: Jetpack Compose mobile dashboard (zero empty PC-token clutter), Android 14+ `QuotaForegroundService` status bar live `%` header (Single Peak `%` & Claude+Gemini Dual Side-by-Side modes), Jetpack Glance `2x1` Compact & `4x2` Detailed Home Widgets, and 70%/85% + Reset Completed push notifications.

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
