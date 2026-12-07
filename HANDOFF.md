# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Last Active Agent**: Gemini 4 Carbon
- **Current Task**: `T4.1` (READY TO START — Windows App Phases 0~3 100% Complete!)
- **Last Completed Task**: `T3.4` — Implemented `src-tauri/src/tray.rs` (32x32 RGBA pixel-rendered peak `%` badge with 70%/85% threshold gauge, context menu with Refresh / Click-Through Lock / Widget Toggle / Dashboard / Quit, left-click dashboard open, and close-to-tray window event) + verified full Windows stack (`pnpm test` 9/9, `pnpm build` PASS, `cargo test` 11/11).
- **Working Tree State**: Clean (committed in `T3.4`)

## Recently Completed History
- `T3.4` (Gemini 4 Carbon): Dynamic `%` Windows System Tray icon, menu, and close-to-tray verified.
- `T3.3` (Gemini 4 Carbon): Always-on-Top frameless translucent floating widget & `Ctrl+Shift+U` click-through lock (`33e9254`).
- `T3.2` (Gemini 4 Carbon): Windows Token Analytics, API Cost/ROI Panel & Modals (`71aa9de`).
- `T3.1` (Gemini 4 Carbon): Usage.day-style shared core React components & Tauri IPC hooks (`c5abc7f`).
- `T2.4` (Gemini 4 Carbon): API cost USD/KRW engine, custom pricing overrides & ROI multiplier (`4824bc4`).

## Files Currently Being Edited
- None (`T3.4` complete; ready to mark `T4.1` `[~]`).

## Build & Verification Status
- `apps/windows`: `pnpm typecheck` PASS, `pnpm test` PASS (`9 passed`), `pnpm build` PASS.
- `apps/windows/src-tauri`: `cargo check` PASS, `cargo test` PASS (`11 passed`).

## Exact Next Step & First Command for Incoming Agent
1. Mark `T4.1` as `[~]` in `TASKS.md` and update `HANDOFF.md` (`IN_PROGRESS`).
2. Scaffold `apps/android` Gradle project (Kotlin, Jetpack Compose Material 3, Jetpack Glance, AppAuth `net.openid:appauth`, Security-Crypto, OkHttp/Serialization, WorkManager, JUnit) with Gradle Wrapper and verify `.\gradlew.bat compileDebugKotlin testDebugUnitTest`.
3. **First command to inspect state**:
   ```powershell
   git status; git log -n 5 --oneline
   ```
