# HANDOFF.md — UsagePulse Live Relay Baton

## Current Relay Status
- **Last Active Agent**: Gemini 4 Carbon
- **Current Task**: `T3.4` (READY TO START)
- **Last Completed Task**: `T3.3` — Implemented `FloatingWidgetView.tsx` (`?window=widget` routing, Compact Bar ↔ Expanded Card switcher, opacity slider, drag handle, compact reset toggle, today/month cost & ROI summary) and Rust `widget.rs` (`set_ignore_cursor_events` click-through lock + global shortcut `Ctrl+Shift+U`) + verified `pnpm test` (9/9) & `cargo test` (10/10).
- **Working Tree State**: Clean (committed in `T3.3`)

## Recently Completed History
- `T3.3` (Gemini 4 Carbon): Always-on-Top frameless translucent floating widget & `Ctrl+Shift+U` click-through lock verified.
- `T3.2` (Gemini 4 Carbon): Windows Token Analytics, API Cost/ROI Panel & Modals (`71aa9de`).
- `T3.1` (Gemini 4 Carbon): Usage.day-style shared core React components & Tauri IPC hooks (`c5abc7f`).
- `T2.4` (Gemini 4 Carbon): API cost USD/KRW engine, custom pricing overrides & ROI multiplier (`4824bc4`).

## Files Currently Being Edited
- None (`T3.3` complete; ready to mark `T3.4` `[~]`).

## Build & Verification Status
- `apps/windows`: `pnpm typecheck` PASS, `pnpm test` PASS (`9 passed`), `pnpm build` PASS.
- `apps/windows/src-tauri`: `cargo check` PASS, `cargo test` PASS (`10 passed`).

## Exact Next Step & First Command for Incoming Agent
1. Mark `T3.4` as `[~]` in `TASKS.md` and update `HANDOFF.md` (`IN_PROGRESS`).
2. Implement dynamic System Tray (`src-tauri/src/tray.rs`): real-time peak `%` rendered RGBA bitmap icon (colored by 70%/85% threshold), tray menu (Refresh Now, Toggle Click-Through Lock, Show/Hide Floating Widget, Open Dashboard, Quit), and tray left-click dashboard popover/toggle + close-to-tray behavior + Rust unit tests.
3. **First command to inspect state**:
   ```powershell
   git status; git log -n 5 --oneline
   ```
