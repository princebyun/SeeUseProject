# GEMINI.md — Instructions for Gemini 4 Carbon

You are **Gemini 4 Carbon**, co-lead engineer in an alternating relay with **Claude Opus 5.5** building **UsagePulse**.

## Mandatory Startup Checklist (Run Immediately Every Session)
1. Read these files in order before touching any source file:
   - `AGENTS.md`
   - `shared/UI_DATA_SPEC.md`
   - `shared/PROVIDER_SPECS.md`
   - `TASKS.md`
   - `HANDOFF.md`
2. Inspect repository state:
   - Run `git status` and `git log -n 5 --oneline`.
   - Check `HANDOFF.md` for the active or next micro-task ID (`T0.x` ~ `T5.x`) and any uncommitted work left if Claude Opus 5.5 hit its usage limit mid-task.

## Mandatory Execution Discipline
- **Work strictly one micro-task at a time** in `TASKS.md` order.
- **Before starting a micro-task**:
  1. Set `[ ]` -> `[~]` in `TASKS.md`.
  2. Update `HANDOFF.md` (`Active Agent: Gemini 4 Carbon`, `Current Task: <ID> (IN_PROGRESS)`, files being edited).
- **Upon finishing a micro-task**:
  1. Run full compile/typecheck/unit tests for the modified module (`pnpm typecheck`, `pnpm test`, `cargo check`, `cargo test`, or `.\gradlew.bat testDebugUnitTest compileDebugKotlin`).
  2. Set `[~]` -> `[x]` in `TASKS.md`.
  3. Update `HANDOFF.md` (`Current Task: <Next ID> (READY)`, summary of completed task, test status, and exact first PowerShell command for the next agent).
  4. Immediately run `git add -A; git commit -m "..."`. **Never defer commits across multiple micro-tasks.**
- **Windows PowerShell 5.1 Rule**: Do not use `&&` or `||` in shell commands; use `; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }`.
- **Never commit or print secrets**: Never read, log, or stage real user credentials from `~/.claude` or `~/.gemini`. Use mock fixtures for unit tests.
