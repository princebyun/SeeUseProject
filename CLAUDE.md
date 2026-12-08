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
   - If `git status` says the branch is ahead of `origin/main`, a previous session committed without pushing: run `git push origin main` first.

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
  5. Push right after the commit: `git push origin main` (`origin` = `https://github.com/princebyun/SeeUseProject.git`, user instruction of 2026-12-07). Report whether the push succeeded.
     - If the push fails, stop and report the error. Never force-push or rewrite pushed history without the user's explicit approval.
     - If GitHub push protection blocks the push, ask the user. Never obfuscate or split a secret to get past secret scanning.
- **Cross-Platform Parity Rule**: Any change to quota models, reset date/time formatting, Pace Marker calculation, or 70%/85% thresholds MUST strictly follow `shared/UI_DATA_SPEC.md` so Windows (`apps/windows`) and Android (`apps/android`) behave 100% identically.
- **Security Rule**: Never log, print, or commit real tokens/cookies from `~/.claude` or `~/.gemini`.
- **Release Packaging Rule (User Instruction, 2026-12-08)**: When building distributables for `releases/`, build and package **production Release artifacts only** (Windows NSIS Setup `.exe`, Windows Portable `.exe`, Android Release `.apk` via `.\gradlew.bat assembleRelease`). **Never** build or package debug/test distributables (such as Android Debug APKs / `assembleDebug`) into `releases/`.
- **Release Cleanup Rule (User Instruction, 2026-12-08)**: `releases/` holds **only the current version**. After copying the new version's Release artifacts into `releases/` and confirming all of them are present, delete every older-version file there (`UsagePulse_*_v<old-ver>*`) without asking again, and report which files were removed. Never delete the current version's files, and touch nothing outside `releases/`.
- **Commit Message Language Rule (User Instruction, 2026-12-08)**: Write every commit message **in Korean** (summary line and body). Keep the conventional prefix `<type>(<scope>):` and identifiers (task IDs, file/function names, versions) as-is, e.g. `feat(windows): T9.1 완료 - 로컬 토큰 스캔 동시 실행 방지 및 손상 캐시 자동 복구`. Required trailers such as `Co-Authored-By:` stay unchanged.
