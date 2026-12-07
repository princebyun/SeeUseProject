# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Last Active Agent**: Gemini 4 Carbon
- **Current Task**: `T1.3` (READY TO START)
- **Last Completed Task**: `T1.2` — Implemented TypeScript shared core (`src/types/models.ts`, `src/core/resetFormatter.ts`, `src/core/pace.ts`, `src/core/thresholds.ts`) and 7/7 Vitest unit tests covering all `UI_DATA_SPEC.md` vectors.
- **Working Tree State**: Clean (committed in `T1.2`)

## Recently Completed History
- `T1.2` (Gemini 4 Carbon): Windows shared core models, precision Korean reset date/time formatter, Pace Marker math, and 70%/85% threshold evaluator + Vitest suite.
- `T1.1` (Gemini 4 Carbon): Windows Vite + React 19 + TypeScript + Tailwind workspace scaffolded (`e95b65f`).
- `T0.1` (Gemini 4 Carbon): Phase 0 shared specs, pricing catalog, and relay infrastructure (`1681210`).

## Files Currently Being Edited
- None (`T1.2` complete; ready to mark `T1.3` `[~]`).

## Build & Verification Status
- `apps/windows`: `pnpm typecheck` PASS, `pnpm test` PASS (`7 passed` in `core.test.ts`).

## Exact Next Step & First Command for Incoming Agent
1. Mark `T1.3` as `[~]` in `TASKS.md` and update `HANDOFF.md` (`IN_PROGRESS`).
2. Scaffold Tauri v2 Rust backend (`apps/windows/src-tauri/`): `Cargo.toml`, `tauri.conf.json`, icons, capabilities, Rust domain models (`models.rs`), and `%APPDATA%` JSON state persistence (`storage.rs`) + verify `cargo check` & `cargo test`.
3. **First command to inspect state**:
   ```powershell
   git status; git log -n 3 --oneline
   ```
