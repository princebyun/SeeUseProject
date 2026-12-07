# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Last Active Agent**: Gemini 4 Carbon
- **Current Task**: `T1.2` (READY TO START)
- **Last Completed Task**: `T1.1` — Scaffolded `apps/windows` (Vite 6 + React 19 + TypeScript 5 + Tailwind CSS 4 + Vitest + `@tauri-apps/api`), verified `pnpm typecheck` and `pnpm build` cleanly.
- **Working Tree State**: Clean (committed in `T1.1`)

## Recently Completed History
- `T1.1` (Gemini 4 Carbon): Windows React + TypeScript + Tailwind workspace scaffolded and production bundle verified.
- `T0.1` (Gemini 4 Carbon): Git repo, root relay guides, `shared/UI_DATA_SPEC.md`, `shared/PROVIDER_SPECS.md`, `shared/pricing.json`, `TASKS.md`, and `HANDOFF.md` initialized.

## Files Currently Being Edited
- None (`T1.1` complete; ready to mark `T1.2` `[~]`).

## Build & Verification Status
- `apps/windows`: `pnpm typecheck` PASS, `pnpm build` PASS (`dist/` built in 922ms).

## Exact Next Step & First Command for Incoming Agent
1. Mark `T1.2` as `[~]` in `TASKS.md` and update `HANDOFF.md` (`IN_PROGRESS`).
2. Implement `apps/windows/src/core/` (models, precision Korean reset formatter, Pace Marker calculator, 70%/85% threshold evaluator, `used%` ↔ `remaining%` helper) + Vitest suite.
3. **First command to inspect state**:
   ```powershell
   git status; git log -n 3 --oneline
   ```
