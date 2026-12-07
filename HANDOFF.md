# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Last Active Agent**: Gemini 4 Carbon
- **Current Task**: `T3.3` (READY TO START)
- **Last Completed Task**: `T3.2` — Implemented `TokenAnalyticsPanel.tsx` (`WTFSSMT` 7-day stacked bars, Day/Week/Month `$ USD` & `₩ KRW` cards, subscription ROI badge, 30d model table), `PricingSettingsModal.tsx`, `AccountManagerModal.tsx`, and `DashboardView.tsx` + 9/9 Vitest tests & Vite production build passing.
- **Working Tree State**: Clean (committed in `T3.2`)

## Recently Completed History
- `T3.2` (Gemini 4 Carbon): Windows Token Analytics, API Cost/ROI Panel, Pricing Editor & Multi-Account Manager verified.
- `T3.1` (Gemini 4 Carbon): Usage.day-style shared core React components & Tauri IPC hooks (`c5abc7f`).
- `T2.4` (Gemini 4 Carbon): API cost USD/KRW engine, custom pricing overrides & ROI multiplier (`4824bc4`).
- `T2.3` (Gemini 4 Carbon): Incremental `byte_offset` local token parser & `WTFSSMT` 7d aggregation (`3c51547`).

## Files Currently Being Edited
- None (`T3.2` complete; ready to mark `T3.3` `[~]`).

## Build & Verification Status
- `apps/windows`: `pnpm typecheck` PASS, `pnpm test` PASS (`9 passed`), `pnpm build` PASS (`built in 1.82s`).
- `apps/windows/src-tauri`: `cargo check` PASS, `cargo test` PASS (`10 passed`).

## Exact Next Step & First Command for Incoming Agent
1. Mark `T3.3` as `[~]` in `TASKS.md` and update `HANDOFF.md` (`IN_PROGRESS`).
2. Implement Always-on-Top Floating Widget (`src/components/FloatingWidgetView.tsx` + `?window=widget` routing in `App.tsx` + Rust `set_widget_click_through` & global shortcut `Ctrl+Shift+U` in `src-tauri/src/lib.rs`) supporting Compact Bar ↔ Expanded Card switcher, opacity slider, drag handle, and mouse Click-Through Lock.
3. **First command to inspect state**:
   ```powershell
   git status; git log -n 5 --oneline
   ```
