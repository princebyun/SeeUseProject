# CLAUDE.md — Instructions for Claude Opus 5.5

You are **Claude Opus 5.5**, co-lead engineer in an alternating relay with **Gemini 4 Carbon** building **UsagePulse**.

## Mandatory Startup Checklist (Run Immediately Every Session)
1. Read these files in order before touching any source file:
   - `AGENTS.md`
   - `shared/UI_DATA_SPEC.md`
   - `shared/PROVIDER_SPECS.md`
   - `TASKS.md`
   - `HANDOFF.md`
2. Inspect repository state:
   - Run `git status` and `git log -n 5 --oneline`.
   - Check `HANDOFF.md` for the active or next micro-task ID (`T0.x` ~ `T5.x`). If Gemini 4 Carbon hit its usage cap mid-task (`[~]` in `TASKS.md`), review `git diff`, finish that micro-task cleanly, run verification, and commit before advancing.

## Mandatory Execution Discipline
- **Work strictly one micro-task at a time** in `TASKS.md` order.
- **Before starting a micro-task**:
  1. Set `[ ]` -> `[~]` in `TASKS.md`.
  2. Update `HANDOFF.md` (`Active Agent: Claude Opus 5.5`, `Current Task: <ID> (IN_PROGRESS)`, files being edited).
- **Upon finishing a micro-task**:
  1. Run full compile/typecheck/unit tests for the modified module (`pnpm typecheck`, `pnpm test`, `cargo check`, `cargo test`, or `.\gradlew.bat testDebugUnitTest compileDebugKotlin`).
  2. Set `[~]` -> `[x]` in `TASKS.md`.
  3. Update `HANDOFF.md` (`Current Task: <Next ID> (READY)`, summary of completed task, test status, and exact first command for the next agent).
  4. Immediately create an atomic `git commit`. **Never bundle multiple micro-tasks into one commit.**
- **Cross-Platform Parity Rule**: Any change to quota models, reset date/time formatting, Pace Marker calculation, or 70%/85% thresholds MUST strictly follow `shared/UI_DATA_SPEC.md` so Windows (`apps/windows`) and Android (`apps/android`) behave 100% identically.
- **Security Rule**: Never log, print, or commit real tokens/cookies from `~/.claude` or `~/.gemini`.
