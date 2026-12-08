# Phase 8 Handoff Brief: User Toggle for Pace Marker Display (`showPaceMarker`)

> **For**: Claude Opus 5.5 (relay takeover from Gemini 4 Neon).
> **Written**: 2026-12-08 by Gemini 4 Neon. **Status**: **APPROVED & READY** — user selected Option 1 (add On/Off setting toggle for Pace Marker on Windows & Android) and explicitly asked to hand implementation off to Claude Opus 5.5.
> **Related**: [`TASKS.md`](../TASKS.md) Phase 8 · [`HANDOFF.md`](../HANDOFF.md) · [`shared/UI_DATA_SPEC.md`](../shared/UI_DATA_SPEC.md) §4.

---

## 0. Start Here
1. Run startup checklist (`CLAUDE.md`): `AGENTS.md` → `shared/UI_DATA_SPEC.md` → `shared/PROVIDER_SPECS.md` → `TASKS.md` → `HANDOFF.md` → `git status; git log -n 5 --oneline`.
2. Proceed directly with `T8.1` → `T8.2` → `T8.3` in order (user already approved Option 1 on `2026-12-08`; no separate approval gate needed unless clarifying whether to bump to `0.2.1` or rebuild `0.2.0` in `T8.3`).
3. Follow atomic commit + immediate `git push origin main` after every micro-task (`CLAUDE.md`).
4. **Mandatory Release Packaging Rule (2026-12-08)**: When building `releases/` in `T8.3`, build and package **production Release artifacts ONLY**:
   - `UsagePulse_Windows_Setup_v<ver>_x64.exe`
   - `UsagePulse_Windows_Portable_v<ver>.exe`
   - `UsagePulse_Android_Release_v<ver>.apk` (`.\gradlew.bat --offline testDebugUnitTest assembleRelease`)
   - **NEVER** build or package Android Debug APKs (`assembleDebug` / `UsagePulse_Android_Debug_*.apk`). Keep both Windows Setup and Windows Portable (confirmed by user on `2026-12-08`).

---

## 1. Context & User Request (2026-12-08)
- After installing Windows v0.2.0, the user noticed the white vertical **Pace Marker** tick on the Claude 5h/7d progress bars (and the accompanying `안정적 여유` / `시간 경과 %` indicators) and asked what it was and whether it could be toggled off in settings.
- The user chose **Option 1**: add a user setting **`showPaceMarker`** (default `true`) on both **Windows** and **Android** so users can toggle Pace Marker visibility On/Off cleanly.

---

## 2. Shared Contract (`shared/UI_DATA_SPEC.md`)
Add `showPaceMarker` (boolean, default `true`) to the cross-platform display settings:
- When `showPaceMarker == true` (default): render the Pace Marker tick, pace verdict badge (`안정적 여유` / `적정 속도` / `소진 빠름`), and elapsed time label (`시간 경과 X%` / `경과 X%`) whenever `calculatePace(...)` returns `showPaceMarker = true` (i.e. known cycle & valid `resetsAt`).
- When `showPaceMarker == false`: hide **all three** pace visual elements:
  1. The vertical Pace Marker tick on the progress track
  2. The pace verdict badge (`안정적 여유` / `적정 속도` / `소진 빠름`)
  3. The elapsed cycle percentage text (`시간 경과 X%` on Windows, `경과 X%` on Android)
- Existing saved settings JSON files that do not yet contain `showPaceMarker` MUST deserialize with `showPaceMarker = true` (zero settings wipe!).

---

## 3. Task Briefs

### T8.1: Spec + Windows `showPaceMarker` setting & UI toggle
- **Spec**: Document `showPaceMarker` (default `true`) in `shared/UI_DATA_SPEC.md` §4.
- **Rust (`apps/windows/src-tauri/src/models.rs`)**:
  - Add helper `fn default_true() -> bool { true }` and field on `AppSettings`:
    ```rust
    #[serde(default = "default_true")]
    pub show_pace_marker: bool,
    ```
  - Set `show_pace_marker: true` in `AppSettings::default()`.
  - Add a unit test in `storage.rs` (or `models.rs`) proving legacy `state.json` without `showPaceMarker` deserializes cleanly with `show_pace_marker == true`.
- **TypeScript (`apps/windows/src/`)**:
  - `types/models.ts`: add `showPaceMarker: boolean` to `AppSettings`.
  - `services/tauriBridge.ts` & `hooks/useUsagePulseState.ts`: set `showPaceMarker: true` in `DEFAULT_SETTINGS` / initial state (and normalize `persisted.settings.showPaceMarker ?? true` defensively).
  - `components/DashboardView.tsx` (and/or `DisplayModeToggle.tsx`): add a clean toggle chip/button (e.g., `기준선 표시` / `기준선 숨김` or a settings toggle in the top header bar next to `사용한 % / 남은 %` & `위젯 투과`) that persists via `updateSettings({ showPaceMarker: !settings.showPaceMarker })`.
  - `components/AccountQuotaCard.tsx`, `components/FloatingWidgetView.tsx`, `components/QuotaBarWithPace.tsx`:
    - Pass `showPaceMarker?: boolean` (default `true`) down to `QuotaBarWithPace`.
    - Compute `const showPace = showPaceMarker && pace.showPaceMarker;` and gate the vertical tick (`data-testid="pace-marker-..."`), verdict badge, and `시간 경과 X%` label on `showPace`.
- **Tests**:
  - Add Vitest test in `apps/windows/src/components/__tests__/quotaComponents.test.tsx` verifying that when `showPaceMarker={false}` on a 5h/7d Claude window, `[data-testid^="pace-marker-"]` is `null`, and neither `안정적 여유`/`소진 빠름` nor `시간 경과` appears.
  - Verify: `Set-Location apps/windows; pnpm typecheck; pnpm test` and `Set-Location apps/windows/src-tauri; cargo check --offline; cargo test --offline`.

### T8.2: Android `showPaceMarker` setting & UI toggle
- **Kotlin models (`apps/android/app/src/main/java/com/usagepulse/android/core/QuotaModels.kt`)**:
  - Add `val showPaceMarker: Boolean = true` to `AndroidAppSettings`.
  - Because `SecureAccountStore` uses `Json { ignoreUnknownKeys = true; encodeDefaults = true }` and Kotlin data class default values are automatically applied when a key is absent in JSON, legacy `settings_v1` without `showPaceMarker` will safely default to `true`.
- **Compose UI (`apps/android/app/src/main/java/com/usagepulse/android/ui/dashboard/`)**:
  - `UsagePulseDashboardScreen.kt`:
    - In `MobileSettingsDialog`: add a `Switch` row `"소비 속도 기준선(Pace Marker) 표시"` bound to `settings.showPaceMarker`.
    - Pass `showPaceMarker = settings.showPaceMarker` to `MobileAccountCard` → `QuotaGaugeRow`.
  - `QuotaGaugeRow.kt`:
    - Add `showPaceMarker: Boolean = true` parameter.
    - Compute `val renderPace = showPaceMarker && pace.showPaceMarker` and gate the verdict badge, Canvas tick line, and `경과 X%` label on `renderPace`.
- **Tests**:
  - Add JUnit test in `SecureAccountStoreTest.kt` verifying legacy `settings_v1` JSON without `showPaceMarker` loads as `true`, and `updateSettings(copy(showPaceMarker = false))` persists and reloads as `false`.
  - Verify: `Set-Location apps/android; .\gradlew.bat --offline testDebugUnitTest compileDebugKotlin`.

### T8.3: Version bump (`0.2.1`, Android `versionCode = 3`), full verify & Release-only packaging
- Bump version to `0.2.1` (`versionCode = 3` in Android `app/build.gradle.kts`) across:
  - `apps/windows/package.json`
  - `apps/windows/src-tauri/Cargo.toml` (+ `Cargo.lock`)
  - `apps/windows/src-tauri/tauri.conf.json`
  - `apps/android/app/build.gradle.kts`
- Update `HANDOFF.md` Packaged Distributables list.
- Run full verification + **Release-only** builds:
  ```powershell
  Set-Location apps/windows; pnpm typecheck; pnpm test; cargo test --offline --manifest-path src-tauri/Cargo.toml; pnpm tauri build --bundles nsis
  Set-Location apps/android; .\gradlew.bat --offline testDebugUnitTest assembleRelease
  ```
- Copy **only the 3 Release artifacts** into `releases/`:
  - `releases/UsagePulse_Windows_Setup_v0.2.1_x64.exe`
  - `releases/UsagePulse_Windows_Portable_v0.2.1.exe`
  - `releases/UsagePulse_Android_Release_v0.2.1.apk`
  - *(Do NOT build or copy `app-debug.apk`!)*

---

## 4. Environment & Repo Notes
- `main` is synced with `origin/main` (`https://github.com/princebyun/SeeUseProject.git`).
- Remember workstation firewall `S1 VP`: use `--offline` with `cargo` and `.\gradlew.bat`, and loopback fakes in tests.
- PowerShell 5.1: use `; if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }` instead of `&&`.
