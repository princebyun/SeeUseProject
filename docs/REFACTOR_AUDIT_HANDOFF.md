# Handoff Brief: Field Issues F1–F2 & Duplication/Abstraction Audit (post-`v0.2.4`)

> **For**: the next relay agent (Gemini 4 Carbon / Gemini 4 Neon / Claude Opus 5.5).
> **Written**: 2026-12-09 by Claude Opus 5.5 (audit run on 2026-12-08; field issues diagnosed on 2026-12-09 08:00–08:15 KST). **Status**: **DIAGNOSIS ONLY — no code changed, no tasks registered.** The user deferred implementation and asked for this record. Fix the field issues in §0A first.
> **Baseline**: all line numbers refer to commit `56a8d1a` (`v0.2.4`). Re-check them with `git diff 56a8d1a -- <file>` before editing; they drift once code changes.
> **Related**: [`HANDOFF.md`](../HANDOFF.md) · [`TASKS.md`](../TASKS.md) · [`shared/UI_DATA_SPEC.md`](../shared/UI_DATA_SPEC.md) · [`shared/PROVIDER_SPECS.md`](../shared/PROVIDER_SPECS.md) · [`shared/pricing.json`](../shared/pricing.json)

---

## 0. Start Here
1. Run the startup checklist (`AGENTS.md` §1.1): `AGENTS.md` → `shared/UI_DATA_SPEC.md` → `shared/PROVIDER_SPECS.md` → `TASKS.md` → `HANDOFF.md` → `git status; git log -n 5 --oneline`.
2. **Do not start refactoring on your own.** Ask the user whether to open Phase 12 and which items to include. All decisions D1–D9 in §8 were made by the user on 2026-12-09. Then register micro-tasks in `TASKS.md` (a proposed breakdown is in §9) and work them one at a time with one Korean-language commit + `git push origin main` each.
3. **Cross-Platform Parity Rule**: any change to reset formatting, Pace Marker, thresholds, or quota models must follow `shared/UI_DATA_SPEC.md` on **both** Windows and Android.
4. Path prefixes used below: `R/` = `apps/windows/src-tauri/src/`, `W/` = `apps/windows/src/`, `A/` = `apps/android/app/src/main/java/com/usagepulse/android/`, `AT/` = `apps/android/app/src/test/java/com/usagepulse/android/`.

### How the audit was done
- All ~14k lines of Rust / TypeScript / Kotlin source were read in full in four areas (Rust providers, Rust core, Windows TS frontend, Android).
- A token-normalized line-window clone detector cross-checked the results (94 exact-duplicate pairs at ≥5 significant lines, 224 identifier-normalized pairs at ≥8 lines, overlapping windows included).
- Every item in §2 was verified against the source by direct reading (B6 also with `rustc`). About 20 further line-number spot checks all matched. Items in §7 were reported but **not** verified.

### Out of scope (intentional duplication)
- TS core (`W/core/`) ↔ Kotlin core (`A/core/`) ↔ Rust `R/models.rs` implement the same rules **on purpose** (UI_DATA_SPEC parity, guarded by the §6 test vectors). Only a **second copy inside one platform** is reported as a problem.

---

## 0A. User-Reported Field Issues (2026-12-09) — Fix These First
Diagnosed on the user's workstation with the running portable `v0.2.4` build, using read-only checks only. No RPC was sent, and no token or `csrfToken` value was read or printed.

### F1. Antigravity keeps showing `Antigravity를 실행하면 갱신됩니다` while Antigravity is running — ROOT CAUSE VERIFIED
- **Symptom**:
  - The card and the floating widget keep the sky-blue stale notice.
  - The `Gemini 5h` reset is frozen at 12:57. That is the last success (07:57:32) + 5 h: an unused 5 h bucket reports `reset = now + 5h`, so a frozen value means no fresh data.
- **Evidence** (08:00–08:15 KST):
  - `%APPDATA%\com.usagepulse.desktop\snapshots.json`: the gemini snapshot has `fetchedAt` 07:57:32, `isStale=true` and the hint message; `lastSuccessAt` is 07:57:32. `accounts.json` and `snapshots.json` are rewritten every ~20 s, so every poll fails.
  - The newest hub file `~/.gemini/antigravity/daemon/hub_8091.json` (07:56:21) has pid 28164, `httpPort` 8091 and `httpsPort` 8098. The `agy` process 28164 is running and **listening on 127.0.0.1:8091 / 8098**.
  - 25 s of TCP sampling at 0.3 s intervals: UsagePulse opened **no** loopback connection. It fails before any RPC, in hub discovery.
  - Replicating `is_pid_running_agy` (`OpenProcess` → `GetExitCodeProcess` → `QueryFullProcessImageNameW`) for pid 28164 returns the image path `%USERPROFILE%\.gemini\bin\agy.exe.old.f382c105`.
  - `~/.gemini/bin/`: a new `agy.exe` was written at 07:57:31, and `agy.version.json` reads `version 1.5.26`, `installedAt` 07:57:34. The previous binary was renamed to `agy.exe.old.f382c105`.
- **Root cause**:
  - `is_pid_running_agy` accepts a process only if its image file name equals `agy.exe` (`R/providers/antigravity.rs:301-306`).
  - Antigravity's self-updater renames the **running** binary to `agy.exe.old.<hash>`. Until agy restarts, the live hub is rejected, `discover_live_hubs_in_dir` returns empty, and every poll ends with `SourceNotRunning` (`:862-867`).
- **Fix**:
  1. Extract a pure `is_agy_image_path(image: &Path, home_dir: &Path) -> bool`:
     - Accept the file name `agy.exe` or `agy.exe.old.<suffix>` (case-insensitive).
     - Also require the parent directory to be `~/.gemini/bin`. This keeps the PID-reuse protection: hub files are never deleted (170+ stale files since 11-02), and their PIDs get reused. For example, `hub_13529.json`'s pid 34592 is now an `Antigravity IDE.exe` process.
  2. Unit tests: accept `agy.exe`, `AGY.EXE` and `agy.exe.old.f382c105` in `~/.gemini/bin`. Reject other directories, `Antigravity IDE.exe` and `agy.exe.bak`.
  3. Keep the most specific error. In `fetch_antigravity_quota_from_home` (`:874-921`), the HTTPS fallback's error overwrites the HTTP error, because `last_err` wins and TLS failures count as connect errors, so they become the not-running hint.
  4. Update `shared/PROVIDER_SPECS.md` §2.1 Source A (process-liveness rule).
- **Workaround until fixed**: restart Antigravity. The new `agy.exe` process passes the check again.

### F2. Claude CLI stuck on `429 요청 제한 보호 중` since 12-08 14:00 — FACTS VERIFIED, 429 CAUSE PARTLY INFERRED
- **Symptom**:
  - The amber 429 banner never clears.
  - On 12-09 the card still shows `5h 50%` with the reset `12/08(화) 오후 6:29 (곧 리셋)`.
  - The floating widget shows the same old values with **no warning**.
- **Evidence** (12-09 08:07 KST):
  - `accounts.json` for Claude CLI:
    - `authStatus=rate_limited`
    - `lastSuccessAt` **12-08 14:00:37**
    - `backoffUntil` **12-09 08:58:18**, written at 08:07. That means the server sent `Retry-After` ≈ 51 min; the exponential cap is 30 min, so the value came from the header.
  - `settings.json`: `pollingIntervalSeconds=15` (customized). Since T10.2 the Windows floor is 15 s and the default 30 s; before that the default was 180 s.
  - **Token copy**:
    - The account was created on 12-08 at 11:02. At import, the app copied `accessToken` from `~/.claude/.credentials.json` into the vault (`R/auth.rs:164-173`), and it only ever uses that copy (`R/providers/claude.rs:283-291`).
    - Claude Code rotates the token: the file was rewritten on 12-09 at 07:56:21 with `expiresAt` 15:56:21 (an 8 h lifetime).
    - So the vault copy expired by about 12-08 19:00 at the latest.
- **Causes**:
  1. *(inferred)* Polling Claude's internal `/api/oauth/usage` every 15–30 s (120–240 requests/h) triggers server rate limiting, which answers with a long `Retry-After`. The server's limits are unknown. It is also possible that the endpoint answers 429 to an expired token.
  2. *(verified)* The token copy is stale. Even after the 429 window ends, the account cannot recover: the next non-429 answer will be 401, then `auth_expired`, and polling pauses.
  3. *(verified)* Manual refresh bypasses backoff entirely (`R/providers/scheduler.rs:77-90`; the cooldown is only 5 s). Every `전체 새로고침` or card refresh click during backoff sends another request.
  4. *(verified)* UX problems:
     - The banner (`W/components/AccountQuotaCard.tsx:125-132`) shows neither the last success time nor the next retry time.
     - The widget shows notices only when `authStatus === "active"` (`W/components/FloatingWidgetView.tsx:326-328`), which hides rate-limited and auth-expired staleness.
     - Windows whose `resetsAt` has already passed read `곧 리셋`.
  5. *(verified, = B5)* During backoff, every 5 s tick returns the cached snapshot, which redraws the tray and emits the full state.
- **Fix**:
  1. **Claude `cli_oauth`: read `~/.claude/.credentials.json` on every poll**, read-only, like the Gemini CLI path.
     - Stop storing the token in the vault. For existing accounts, delete the vault entry or use it only as a fallback when the file is missing.
     - **Never use the refresh token**: refreshing rotates Claude Code's refresh token and logs the CLI out.
     - If the file token has expired, show the stale notice `Claude Code를 실행하면 갱신됩니다`, keep status `active` and apply no backoff, mirroring the Gemini CLI row in PROVIDER_SPECS §3.
  2. **Remote polling floor (D7, decided 2026-12-09: 30 s)**: poll Claude quota no more often than every **30 s**, even when the global `갱신` setting is 15 s. Local sources (Antigravity, token scan) keep the user's interval. Update PROVIDER_SPECS §3, AGENTS §4 and the dashboard `갱신` tooltip. 30 s is still 120 requests/h, so fixes 3 and 5 (honor `Retry-After`, no 5 s re-emits) are required to keep a 429 from turning into a long stall.
  3. **Manual refresh honors an active server `Retry-After`** while `rate_limited`: disable the button or show "HH:MM 이후 재시도". Keep the bypass only for auth-related states.
  4. **Staleness UI**:
     - Banner text example: `429 요청 제한 — 마지막 성공 12/08 14:00 · 08:58 이후 재시도`.
     - The widget shows a compact stale/limited badge for **every** non-fresh account.
     - For stale snapshots, windows whose `resetsAt < now` show `리셋 지남` **plus the user action for the staleness cause** instead of `곧 리셋` (D9, decided 2026-12-09; this is a UI_DATA_SPEC change for both platforms):

       | Staleness cause | User action | Label |
       | :--- | :--- | :--- |
       | `rate_limited` (429) | none, automatic | `리셋 지남 · HH:MM 자동 재시도` (from `backoffUntil`) |
       | Claude Code file token expired (`cli_oauth`) | run Claude Code once; it rotates the token and the next poll picks it up | `리셋 지남 · Claude Code를 실행하면 갱신됩니다` |
       | Antigravity not running | start Antigravity | `리셋 지남 · Antigravity를 실행하면 갱신됩니다` |
       | Gemini CLI token missing or expired | run Gemini CLI | `리셋 지남 · Gemini CLI를 실행하면 갱신됩니다` |
       | `auth_expired` (web session) | log in again in `계정 관리` | `리셋 지남 · 다시 로그인 필요` |
       | network / server error | check the connection; retry is automatic | `리셋 지남 · 연결 확인 후 자동 재시도` |

       Render the bar dimmed (grey) and show the old percentage only as a small "마지막 값" hint, because after the reset the real usage is probably close to 0 %.
  5. Fix B5 (`PollOutcome`) in the same area, or right after.
- **Tests**:
  - Manual refresh respects `Retry-After`.
  - `cli_oauth` uses the current file token (temp home with a fixture; no real tokens).
  - An expired file token gives the stale hint without backoff.
  - The remote polling floor.
- **Workaround now**:
  1. Set `갱신` to `3분`, and do not click refresh while the banner shows.
  2. After `backoffUntil`, re-add the Claude CLI account in `계정 관리` to load the current token. That token is valid for 8 h, so the account breaks again until fix 1 ships.

---

## 1. Summary
| Area | Main finding | Est. lines removed |
| :--- | :--- | :--- |
| Cross-layer | Rust ↔ TS IPC types mirrored by hand (already drifted); settings limits, plan presets, event names and thresholds defined in several places | ~300 |
| Rust providers | HTTP status mapping copied 3×; QuotaWindow/snapshot/peak built by hand in every provider; scheduler failure policy inline | ~400 |
| Rust core | token-line parsing helpers, period/pricing aggregation, settings read-modify-write, storage locking, command boilerplate | ~360 |
| Windows TS | two modals share a shell and both freeze their form state; provider-style ternaries ×7; three copied period cards; tauriBridge wrappers | ~480 |
| Android | refresh follow-up scattered over 5 entry points; 70/85 rule and colours outside core; two widgets shape the same data | ~350 |
| **Total** | rough estimate, about 400 of it in tests | **~1,800** |

---

## 2. Bugs Caused by Duplication (verified)
| # | Symptom | Location | Cause | Fix direction |
| :--- | :--- | :--- | :--- | :--- |
| B1 | Saving the pricing modal forces polling to ≥ 60 s (a 30 s user becomes 60 s; flag `pollingIntervalCustomized` not set) and can overwrite saved per-model price overrides | `W/components/PricingSettingsModal.tsx:21-29`, `:56-66`; mounted forever at `W/components/DashboardView.tsx:261-267` | Polling is edited in two UIs (dashboard 15/30/60/180 s vs modal min 60 / fallback 180). The modal seeds `useState` from props once and only `return null`s when closed, so the form keeps first-mount values | Remove the polling field from the modal (dashboard selector is the single control); mount form content only while open (§6 item W1) |
| B2 | A card's edit button does not open that account's edit row | `W/components/AccountManagerModal.tsx:51-62` | Same seed-once pattern: `initialEditingAccount` is read only on first mount | Same as B1 |
| B3 | Antigravity accounts are created at `$20.0`, Gemini CLI accounts and `pricing.json` use `$19.99` → different ROI | `R/lib.rs:198-199` vs `R/auth.rs:247-248`, `shared/pricing.json:15` | Plan presets hard-coded in 5 Rust sites instead of read from `subscriptionPresets` | Read presets from the embedded catalog (§3 X3) |
| B4 | Claude web-login placeholder plan `"Claude Pro / Max"` ($20) is never replaced by the discovered plan | `R/auth.rs:324-325`, `R/lib.rs:354-355`, `R/providers/scheduler.rs:189-191` | Discovered plan is applied only when `plan_label` is `None`, but every creation path sets `Some(..)` | Decide placeholder handling (§8 D2) |
| B5 | While any account is in backoff, the tray is redrawn and the full state is emitted to both webviews every 5 s until backoff ends | `R/providers/scheduler.rs:82-86` (early return), `:108` (`last_attempt_at` set only after it), `:276-283` (`is_due`), `:354-361` (broadcast) | "Skipped" and "fetched" both return `Some(snapshot)` | `PollOutcome { Fetched(snap), Skipped }`; broadcast only on `Fetched` |
| B6 | At x.5 % the tray tooltip and icon disagree (64.5 % → tooltip `64%`, icon `65`; 70.5 % → `70%` vs `71`) | `R/tray.rs:97` (`round()`), `R/tray.rs:190` (`{:.0}`) | Rust `{:.0}` rounds ties to even (confirmed with `rustc`); spec §1.3 says `Math.round` | One `display_percent()` used by icon + tooltip (§4 C5) |
| B7 | Missing reset time reads `리셋 미정` on Windows, `리셋 시각 미정` in core and on Android (e.g. the Claude Extra window) | `W/components/ResetTimeDisplay.tsx:24-26` vs `W/core/resetFormatter.ts:149` | Component bypasses the core formatter | Delete the component's null branch, let core format it |
| B8 | Refresh button tooltip says `15초 쿨다운`; the Windows cooldown is 5 s. Code comment also says 15 s | `W/components/AccountQuotaCard.tsx:92`; `R/providers/scheduler.rs:92` (comment) vs `:21` (const = 5) | Constant copied into text | Single `MANUAL_REFRESH_COOLDOWN` constant |
| B9 | Enabling/disabling an account does not refresh the tray until the next poll | `R/lib.rs:397-402` (`update_account_metadata`) | "refresh tray → emit" is copied in 7 places and this path lacks it | `broadcast_state()` helper (§3 X4) |
| B10 | Android 4x2 widget uses `formatResetFull` in `DATETIME` mode; spec §3.3 and the class comment call for the compact format (the 2x1 widget uses compact) | `A/widget/DetailedQuotaWidget.kt:150-156` | The two widgets build their text separately | **Needs user decision** (§8 D1), then shared `windowRows()` |
| B11 | Pace Marker likely disappears on Android 13 and older (API ≤ 33) for Claude `+00:00` timestamps. **Confirm on an emulator before fixing.** | `A/core/PaceCalculator.kt:35-36` (`Instant.parse` only) | Bypasses `ResetTimeFormatter.parseIsoInstant` (`A/core/ResetTimeFormatter.kt:45-56`, has `OffsetDateTime` fallback). `Instant.parse` accepts offsets only from JDK 12 (Android 14 libcore). `minSdk = 26`, no desugaring; Android tests use only `Z` timestamps; Claude sends `...+00:00` (`shared/PROVIDER_SPECS.md` §1.1) | Use `parseIsoInstant`; add a `+00:00` vector to `AT/core/SharedCoreParityTest.kt` |

---

## 3. Cross-Layer Abstractions (highest payoff first)
- **X1. Rust ↔ TS IPC types mirrored by hand** (~190 TS lines + ~80 wrapper lines). Mapping: `R/models.rs` enums/structs → `W/types/models.ts`; `R/tokens/pricing.rs:9-118` → `W/types/models.ts:75-127` + `W/services/tauriBridge.ts:45-56`; `R/lib.rs:55-75` inputs → `W/services/tauriBridge.ts:58-74`; 20 commands registered at `R/lib.rs:532-553` are invoked by string name in `W/services/tauriBridge.ts:194-350`.
  - Already drifted: `customModelPricing` typed `Partial<ModelPricingEntry>` (`W/types/models.ts:145`) but Rust accepts `ModelPricingOverride` (`R/models.rs:149-156`); `PricingCatalogPayload` lacks `fallbackPricing` (hidden by an `as unknown as` cast); fields Rust always sends (`availableMonths`, `currentMonth`, date/month keys) are optional in TS, forcing dead fallbacks (`W/components/FloatingWidgetView.tsx:68-73`, `W/components/TokenAnalyticsPanel.tsx:54-66`). `month30d` / `byModel30d` now mean "selected calendar month".
  - Proposal: tauri-specta (types + typed commands + events) or ts-rs (types only). **Preserve**: `u64` fields export as `bigint` unless overridden; `Option<T>` becomes required `T | null` (fallback literals at `W/services/tauriBridge.ts:224-227` omit them); never export `vault::AccountCredentials`; keep JSON names `week7d`, `month30d`, `byModel30d`.
- **X2. Settings defaults and limits in many places.** Polling default 30 / floor 15: `R/models.rs:187-188`, `W/services/tauriBridge.ts:86`, `:113`, `W/hooks/useUsagePulseState.ts:167` (modal uses 60/180, see B1). KRW 1420: `R/models.rs:218`, `W/components/PricingSettingsModal.tsx:22`, `:58` (TS defaults and `pricing.rs` already read `shared/pricing.json`). Opacity 0.92 / min 0.25: `R/models.rs:221`, `R/storage.rs:57-61`, `W/services/tauriBridge.ts:91`, `W/components/FloatingWidgetView.tsx:65` (slider min is 0.35). Widget sizes: `apps/windows/src-tauri/tauri.conf.json:30-33`, `R/models.rs:191-193`, `R/storage.rs:38-43`, `W/services/tauriBridge.ts:93-96`, resize guard 200x60 in FloatingWidgetView vs 260x76 elsewhere. Version `0.2.4`: `apps/windows/package.json:4`, `tauri.conf.json:4`, `Cargo.toml:3`, `apps/android/app/build.gradle.kts:17`. Dev port 1420: `package.json:7`, `vite.config.ts:11-12`, `tauri.conf.json:8`.
  - Proposal: `W/core/settingsLimits.ts` + Rust consts; KRW default from `catalog.currencyDefaults`; drop `version` from `tauri.conf.json` so Tauri uses `Cargo.toml`. **Preserve**: TS `|| 0.92` treats 0 as unset while Rust clamps 0 → 0.25; TS floors KRW at 100 while Rust only replaces ≤ 0; `tauri.conf` `minHeight 76` also applies in expanded mode where Rust clamps ≥ 160. Tests: `W/components/__tests__/quotaComponents.test.tsx:429-494`, `R/storage.rs:310-320`, `:452-478` (15 s floor, 180 s migration).
- **X3. Plan presets bypass `shared/pricing.json`.** `R/auth.rs:124-131` (`infer_claude_plan`), `:247-248`, `:324-325`; `R/lib.rs:198-199`, `:354-355`; `W/components/AccountManagerModal.tsx:88-89` (`?? 20`). Presets are already loaded into `AppServices.pricing_catalog`. Proposal: `PricingCatalog::preset(id)`, `infer_claude_plan` returns a preset id. **Missing presets**: `Claude Team` ($30) and the `Claude Pro / Max` placeholder. Test: `R/auth.rs:395-396` (Max 5x = 100). WebView login ignores the plan dropdown (`W/components/AccountManagerModal.tsx:243-258`).
- **X4. Event names and broadcast.** 17 Rust emit sites (`R/lib.rs:233, 234, 248, 261, 291, 318, 367, 401, 428, 444, 477`; `R/widget.rs:54, 77`; `R/tray.rs:267`; `R/auth.rs:333`; `R/providers/scheduler.rs:348, 360`) + TS listeners `W/hooks/useUsagePulseState.ts:127, 139, 148`. "Refresh tray → emit `quotas-updated`" ×7 (`R/lib.rs:232-234, 289-291, 316-318, 426-428`, `R/tray.rs:265-267`, `R/providers/scheduler.rs:346-348, 358-360`). Proposal: `R/events.rs` with `EVT_*` consts, `broadcast_state(app, &PersistedState)`, `poll_and_broadcast(app, manual)` (removes the three `Arc`s at `R/lib.rs:517-529`). **Preserve**: scheduler broadcasts only when something updated; `connect_antigravity_account` emits `accounts-updated` before `quotas-updated`.
- **X5. Threshold rule re-implemented inside a platform.** Windows: `R/tray.rs:56-64`, `:93-111` (same match twice), `:136` (raw `70.0`), `:188-196`; bypasses `clamp_pct` (`R/providers/mod.rs:59-64`). The tray is drawn in Rust, so keep a Rust copy but in one module (`R/quota_display.rs`: `ThresholdLevel`, `threshold_level`, `display_percent`) with the spec §6 vectors ported. Android: see §6 A2/A3.
- **X6. Snapshot / window construction.** Rust: QuotaWindow literals `R/providers/claude.rs:71-83, 142-158`, `R/providers/gemini.rs:163-175`, `R/providers/antigravity.rs:574-586, 714-726`; peak fold `claude.rs:125-128`, `gemini.rs:178-181`, `antigravity.rs:729-732, 843-846`; snapshot literals `claude.rs:162-170`, `gemini.rs:183-191`, `antigravity.rs:735-743`, `scheduler.rs:312-320`; cycle seconds typed next to each kind. Kotlin: `A/data/ClaudeQuotaClient.kt:150-171` vs `:194-216`. Proposal: `WindowKind::default_cycle_seconds()`, `QuotaWindow::from_used_percent` / `from_remaining_fraction`, `AccountQuotaSnapshot::fresh(...)` (computes peak), Kotlin `QuotaWindow.fromUsed()`. **Preserve**: peak must **explicitly exclude `MonthlyExtra`** (UI_DATA_SPEC §1.4). Claude gets this today only because the fold runs before Extra is pushed (`claude.rs:125-160`; same order in Kotlin, line 192), and the current test cannot catch a regression. Claude computes remaining as `100 - used` (test expects exactly 35.5). `model_tag` differs per site.
- **X7. Rust ↔ Kotlin Claude client drift** (cannot share code; share JSON fixtures). Rust accepts HTTP-date `Retry-After` (`R/providers/mod.rs:29-42`), Kotlin only seconds (`A/data/ClaudeQuotaClient.kt:133-136`). Rust `infer_claude_plan` defaults to `Claude Pro`; Kotlin `inferPlanLabel` (`:116-125`) returns null and maps any "max" to 5x. On Android the discovered plan is never used either (placeholder at `A/ui/dashboard/UsagePulseViewModel.kt:94`, kept at `A/data/QuotaRepository.kt:112`).

---

## 4. Windows Rust
### 4.1 Providers (`R/providers/*`, `R/auth.rs`, `R/net_diag.rs`)
| # | Item | Locations | Proposal | Must preserve |
| :--- | :--- | :--- | :--- | :--- |
| P1 | HTTP status → error mapping copied | helper `claude.rs:190-208`; copies `gemini.rs:297-314`, `antigravity.rs:777-791`; send+check 3× in `claude.rs:225-236, 255-266, 284-295`; `.map_err(describe_reqwest_error)` ×12 | `StatusPolicy { unauthorized, honor_429, label }`, `send_checked()`, `read_text()` in `providers/mod.rs` (~50 lines) | 401/403 differ on purpose: Claude `AuthExpired`, Gemini `SourceNotRunning(GEMINI_CLI_REFRESH_HINT)`, Antigravity `LocalUnauthorized`. Antigravity has no 429 branch (becomes Network + exponential backoff). Antigravity `is_connect` → SourceNotRunning, csrf redacted. Claude org `.json()` failure is Parse, `.text()` failures are Network. Only Antigravity 401 is tested (`antigravity.rs:1412-1425`) |
| P2 | Scheduler failure/success policy inline | `scheduler.rs:216-222` = `:241-247`; `:207-215`; counter reset `:169-174`, `:231-236`; cached-snapshot reads `:82-86, 99-103, 301-305`; 4-tuple dispatch `:114-165`; metadata merge `:175-191`; loop body `:342-349` = `:354-361` | `ProviderFetchError::disposition()`, unified `FetchOutcome`, `apply_discovered()`, `PollOutcome` (fixes B5) (~45) | `attempt` is the pre-increment count; local-source arm resets the counter after incrementing; local-source messages are the raw hint, others `err.to_string()`. Tests only cover SourceNotRunning / OauthPkce (`:374-496`) |
| P3 | CLI credential files parsed by hand | `GeminiCliOauthFile` defined twice (`auth.rs:55-61`, `gemini.rs:21-25`); reads `auth.rs:71-86, 88-107, 141-157, 209-232`, `gemini.rs:196-221` | One module: `load(home)`, `has_any_token()`, `valid_access_token(now_ms)` (~45) | Acceptance rules differ: detect = access **or** refresh, silent; import = `CliFileNotFound` / `InvalidFormat`; poll = trimmed, unexpired access token, every failure → hint. Claude `access_token` is required |
| P4 | Account creation / alias / web-session registration | literals `auth.rs:181-195, 240-254, 317-331`, `lib.rs:191-205, 347-361`; alias fallback `auth.rs:175-179, 234-238, 281-285, 312-316`, `lib.rs:167-172, 332-336, 385-389`; registration `auth.rs:304-334` ≈ `lib.rs:338-368` | `ProviderAccount::new_active(id, ...)`, `normalize_alias(raw, fallback)`, `register_claude_web_session()` (~60) | Vault write before storage upsert with the same id (orphan vault entry on upsert failure today). WebView stores the cookie untrimmed (trimmed at use). `update_account_metadata` falls back to the old alias |
| P5 | Proto3 zero-value rule ×3 | `gemini.rs:126-133`, `antigravity.rs:528-534, 666-670` | `resolve_remaining_fraction(Option<f64>, Option<&str>)` (~15) | Gemini copy lacks the `is_finite` guard (safe to add). Tests `gemini.rs:357-394`, `antigravity.rs:1166-1204, 1260-1288` |
| P6 | `SourceNotRunning` hint built 10× | `gemini.rs:202, 204, 210, 214-216, 306-308`; `antigravity.rs:770, 865-867, 920`; `scheduler.rs:129-131, 139-141` | `ProviderFetchError::gemini_cli_not_ready()`, `antigravity_not_running()` | Strings asserted at `gemini.rs:531`, `antigravity.rs:1436`, `scheduler.rs:429-432` |
| P7 | Minor | Antigravity HTTP/HTTPS attempt blocks `antigravity.rs:875-891` vs `893-916`; pool tuples `:375-397`; loopback client builders `:321-327` vs `:331-338` rebuilt every poll; Parse mapping `:502-506, 613-629`, `claude.rs:56-57` = `gemini.rs:115-116`; trim-and-drop-empty ×9; redacting `Debug` impls `antigravity.rs:38-50`, `R/vault.rs:31-58` → `Secret<String>`; Gemini short-label tables overlap `gemini.rs:62-105` / `antigravity.rs:400-415` | — | HTTP before HTTPS; HTTPS client built lazily and a build error aborts; last error wins. `HubConnectionInfo` derives `Eq` |
| P8 | Reset delta → window kind, two copies | `gemini.rs:146-161`, `antigravity.rs:427-448` | Share only `seconds_until(reset, now)` | Rules differ: Gemini 5 h only if `0 < Δ ≤ 18000` and raw id contains lowercase `carbon` (case-sensitive), default `Daily24h`; Antigravity `0 ≤ Δ ≤ 18300`, default `Unknown`. Gemini kinds untested |
| P9 | Test infrastructure | `request_complete` `gemini.rs:396-407` = `antigravity.rs:1308-1319`; `serve_once` `gemini.rs:409-438` ≈ `serve_sequence` `antigravity.rs:1321-1352`; `net_diag.rs:160-173`; account fixtures `gemini.rs:339-355`, `scheduler.rs:382-396, 455-469`; creds writers `gemini.rs:442-452, 511-521`, `auth.rs:373-381` | `#[cfg(test)] test_support.rs` (~90) | `serve_once` appends `/rpc`, Antigravity needs the bare origin; keep net_diag's stalled/refused servers |

### 4.2 Core (`R/lib.rs`, `R/storage.rs`, `R/tray.rs`, `R/widget.rs`, `R/tokens/*`)
| # | Item | Locations | Proposal | Must preserve |
| :--- | :--- | :--- | :--- | :--- |
| C1 | Token cache-miss branch duplicated | `lib.rs:109-117` = `:120-128` | `TokenScanCache::get_or_scan` (~10) | Local-date + 5 s TTL key; scan under the cache mutex (T9.1 guard); poison recovery |
| C2 | Command boilerplate | `.map_err(\|e\| e.to_string())` ×19 in `lib.rs` + `widget.rs:52, 75`; account lookup `lib.rs:301-306, 377-382, 411-416`; `resolve_user_home_dir()` ×5; `lib.rs:238-250` ≈ `:252-263` | `CommandError` serialized as its Display string; `AppStorage::find_account` (~25) | UI shows these strings (`W/hooks/useUsagePulseState.ts:26-32`); `delete_account` tolerates a missing account |
| C3 | Settings read-modify-write | `widget.rs:43-56` = `:66-79`; `lib.rs:432-446`; `storage.rs:179-186, 188-205` | `AppStorage::modify_settings(f)` under one lock (~25) | Today read and write lock separately, so a hotkey toggle racing `save_app_settings` can lose an update. `save_widget_size` (`lib.rs:466-479`) must not re-apply window state; `save_app_settings` keeps its tray refresh. Tests `storage.rs:402-442` |
| C4 | Broadcast + events | see X4 | `R/events.rs` | see X4 |
| C5 | Tray threshold / display rules | see X5; tooltip `tray.rs:188-196` | `R/quota_display.rs` (fixes B6) (~20) | Tooltip remaining `(100-p).max(0.0)` does not clamp; raw `.clamp` maps `+inf` to 100 % red while `clamp_pct` gives 0. Test `tray.rs:294-311` |
| C6 | Token-line parsing | `get(k).and_then(as_u64).unwrap_or(0)` ×15 at `parser.rs:168-187, 247-268, 420-439`; bucket build `:189-200, 270-282, 441-453`; `RecordedTokenTurn` `:228-236, 304-312, 463-468`; `"%Y-%m-%d"` ×8; max-merge `:131-157` mirrors `TokenBucket::add_assign` (`models.rs:126-137`) | `u64_field(obj, &[&str])`, `TokenBucket::new` (computes total), `max_assign`, `date_key()` (~60) | Two fallback rules: **key presence** (`:166, 202-205, 248-255, 285-301`, existing non-numeric key → 0, no fallback) vs **value validity** (`:214-225`). Default models differ; Claude drops `<…>` models; `offset:` / `otel_offset:` dedup keys are persisted in `token_index.json`. Tests `parser.rs:756-1112` |
| C7 | Period aggregation | per-model accumulate ×4 `parser.rs:669-673, 677-680, 699-703, 708-711`; `BTreeMap<String,(ProviderType,TokenBucket)>` ×7; `month_30d_*` copies `monthly_buckets[current]` (`:84, 87, 726-744`); `RawDailyTokenSummary` (`:65-75`) ≈ `DailyTokenBar` (`pricing.rs:72-82`) | `type ModelTokenMap`, `PeriodUsage { tokens, by_model }` + `absorb()` (~40) | Month bucket only when `date_key.len() >= 7`; future turns dropped (`:660-662`); week = Monday calendar week but daily bars = rolling 7 days; retention prunes only jsonl cursors |
| C8 | Pricing / ROI | `sum_map_cost_usd` ×5 (`pricing.rs:286-311`); `PeriodCostSummary` ×4 (`:381-400`); ROI ×2 (`:362-372`); rates ×2 (`:162-169, 175-182`); 4 rate fields at `:42-45, 50-55, 129-132`, `models.rs:151-156`; field-wise override `:189-200` | `Pricer { catalog, overrides, krw_rate }`, `roi()`, `RateCard` with `#[serde(flatten)]` + `apply()` (~40) | Only overrides clamped ≥ 0; override lookup canonical id then raw id; equal-length prefix ties keep catalog order; KRW falls back to catalog when ≤ 0; `get_pricing_catalog` JSON must not change. Tests `pricing.rs:414-573` |
| C9 | Storage | `lock().expect` ×7 (`storage.rs:131-193`); `write_json_atomic` ×6; corrupt-file quarantine in `parser.rs:493-529` lacks storage's transient-rename retry (`storage.rs:234-239, 261-278`) | `mutate<R>()`, `read_json_or_quarantine()` (~30) | Memory updated before file write. Storage panics on poison, `lib.rs:100-102` / `parser.rs:536-538` recover. **Never auto-reset a corrupt `accounts.json`** (orphans vault credentials) |
| C10 | Magic strings | window labels `widget.rs:19, 82, 90`, `lib.rs:505`; tray menu ids defined `tray.rs:206-223`, matched `:249-271`; tray icon built twice `:183-185, 237-241`, default tooltip twice `:195, 245`; `"com.usagepulse.desktop"` `storage.rs:18`, `vault.rs:8`; CLI paths `parser.rs:545, 565`, `auth.rs:71, 88, 141, 209`, `gemini.rs:200`; Korean weekday names `parser.rs:92-102` (owned by `W/core/resetFormatter.ts:3`) | constants module | Startup tooltip ignores the saved peak |
| C11 | Test fixtures | 13-field `ProviderAccount` at `storage.rs:292-306`, `pricing.rs:531-545` (+ P9); parser tests: local ISO builder ×5, JSONL template ×5, Gemini chat JSON `:797-820` = `:1001-1024`, index read ×4 | shared `test_support` (~80) | — |

---

## 5. Windows TS Frontend (`W/`)
| # | Item | Locations | Proposal | Must preserve |
| :--- | :--- | :--- | :--- | :--- |
| W1 | Two modals copy one shell; both freeze form state (B1, B2) | `components/AccountManagerModal.tsx:45-64, 68-79, 97-122`; `components/PricingSettingsModal.tsx:21-31, 56-90, 236-250`; `components/DashboardView.tsx:250-267` | `components/ui/Modal.tsx` (`open`, `onClose`, `title`, `footer`, `as="div"\|"form"`; children mounted only while open; `role="dialog"`, Esc, close-button aria-label) + `useAsyncAction()` (~35) | Behaviour change: forms re-seed on every open (intended). Account modal shows errors in the green success banner; `runAction` calls `reloadAll` while Rust also emits → double reload. No modal tests |
| W2 | Provider styling ternary ×7 | `AccountQuotaCard.tsx:41-45`; `FloatingWidgetView.tsx:252-258, 310-316`; `TokenAnalyticsPanel.tsx:249-254, 289-296, 335-341`; `AccountManagerModal.tsx:172, 194, 254, 305-307`; `oauth_pkce` check `AccountQuotaCard.tsx:118`, `AccountManagerModal.tsx:311` | `PROVIDER_META: Record<ProviderType, ...>`, `<ProviderDot>`, `isDeprecatedAuth()` (~25) | Dot sizes/shades differ per site; Tailwind classes must be complete literals. Label is `Claude` in some places, `CLAUDE` in the account list; a third provider would render as Gemini |
| W3 | Three period cards copy-pasted | `TokenAnalyticsPanel.tsx:156-181, 183-210, 212-238` | `<PeriodCostCard title accentClass summary footer?>` (~50) | Emerald/sky/amber accents, Coins icon; month card shows ROI instead of token footer. Tests `quotaComponents.test.tsx:234-236, 579-583` |
| W4 | tauriBridge wrappers / empty objects | guarded wrappers `services/tauriBridge.ts:194-241, 283-360` (14); zero period summaries `:139-186` (4); empty state `:196, 285`, `hooks/useUsagePulseState.ts:51-60, 96-104`, tests `:372-377, 444-449, 617-622` | `invokeOr<T>(cmd, args, fallback)`, `EMPTY_*` consts, `emptyPeriod()` (~70) | Unguarded wrappers `:243-281` must keep rejecting in browser mode. Browser fallbacks `:310, 321, 331-335` rebuild settings from `DEFAULT_SETTINGS` (wipes others) |
| W5 | Hook repetition | subscriptions `useUsagePulseState.ts:122-161`; apply-state `:107-109, 129-132, 198-200, 211-213`; refresh try/finally `:191-204, 206-217`; error text `:26-32` vs `AccountManagerModal.tsx:75` | `useTauriEvent<T>()` with disposed flag, `applyPersistedState()`, `withRefreshing()`, `toErrorMessage()` (~30) | Listeners leak if cleanup runs before `listen()` resolves (StrictMode dev, `main.tsx:7`). Refresh paths skip settings, `reloadAll` skips `nowMs`. No hook tests |
| W6 | Settings toggles | `DashboardView.tsx:62-66, 218-225`; `FloatingWidgetView.tsx:108-125, 391-398`; `DisplayModeToggle.tsx:54-57`; `UsagePulseState` type redeclared (`DashboardView.tsx:29`, `FloatingWidgetView.tsx:43`, tests ×3) | hook actions `toggleCompactResetMode` etc.; export the type (~20) | All fire-and-forget with `void`. `updateSettings` merges into render-time `settings` (`hook:180-189`) → use a ref. Keep dedicated click-through/expand commands; Ctrl+Shift+U toggles in Rust |
| W7 | Inline formatting | ROI `toFixed(2)x` ×2; month label parsed in widget and panel with different fallbacks (`당월` vs raw key); subscription `$19.99/mo` vs `$20` (`TokenAnalyticsPanel.tsx:87, 127-128, 234`, `FloatingWidgetView.tsx:74-80, 361-365`, `AccountManagerModal.tsx:235, 317`) | `formatRoi`, `formatPlainUsd` in `core/formatTokens.ts`; `core/monthKey.ts` (~25) | Do **not** switch the extra-credit badge (`QuotaBarWithPace.tsx:39-44`) to `formatUsd`; Android uses the same `$%.2f / $%.2f` |
| W8 | Widget compact row bypasses `ResetTimeDisplay` | `FloatingWidgetView.tsx:229-240, 245-249, 276-287` | `ResetTimeDisplay variant="inline"`, `<QuotaPercentChip>` shared with `QuotaBarWithPace` (~15) | Tooltip at `:245-249` lacks the `authStatus === "active"` check used at `:326-328` |
| W9 | Core internals | hidden-pace result ×4 `core/pace.ts:51-98`; time parsing `core/resetFormatter.ts:145-158` ≈ `:192-205`; verdict colours `QuotaBarWithPace.tsx:61-67, 117-121`; `core/thresholds.ts:35-55` | `HIDDEN_PACE`, `PACE_VERDICT` table (~20) | Pure refactor, covered by `core/__tests__/core.test.ts:95-151` |
| W10 | Small UI pieces | notice banners (`AccountQuotaCard.tsx:113-142`, `FloatingWidgetView.tsx:326-332`, `TokenAnalyticsPanel.tsx:144-152, 366-373`, `AccountManagerModal.tsx:118-122`); icon buttons; spinning refresh icon ×3; pill selects (`DashboardView.tsx:103-141`, `TokenAnalyticsPanel.tsx:98-120`); 4 price inputs `PricingSettingsModal.tsx:153-229` | `<NoticeBanner tone>`, `<IconButton>`, field-list map (~40) | Cache-read input keeps step 0.01 |
| W11 | Test fixtures | pulse mocks `quotaComponents.test.tsx:361-385, 435-460, 608-630`; period literals ×7; mount/unmount ×8; select-change ×2 | `makePulse`, `makePeriod`, `mount`, `changeSelect` (~150) | — |

---

## 6. Android (`A/`)
| # | Item | Locations | Proposal | Must preserve |
| :--- | :--- | :--- | :--- | :--- |
| A1 | Refresh follow-up scattered | hook installed `MainActivity.kt:31`, `service/QuotaForegroundService.kt:48`, `notification/QuotaSyncWorker.kt:23` (hook `notification/QuotaAlertManager.kt:85-96`); refresh callers `QuotaForegroundService.kt:83-87, 104-113`, `QuotaSyncWorker.kt:22-31`, `ui/dashboard/UsagePulseViewModel.kt:62-84`, `widget/WidgetActions.kt:29-38`; settings follow-up in Dashboard `:134-169, 260-269`, `MainActivity.kt:33, 39-41`, `WidgetActions.kt:46-54`, ViewModel `:57-60` | `sync/QuotaSyncCoordinator` (`init` once from a new `UsagePulseApp : Application`, `refresh()`, `applySettings()`) | Hook fires only when `refreshAll` returns non-empty (`data/QuotaRepository.kt:48-50`); widgets must update exactly once every time. Reported: cold start from a widget tap skips alerts; dashboard reset-mode chip never updates widgets; ViewModel ignores the normalized settings; hook runs on Main. No tests |
| A2 | 70/85 rule outside core | `QuotaAlertManager.kt:49-50, 58-74, 214, 217`; `ui/dashboard/UsagePulseDashboardScreen.kt:324, 507`; helper `core/ThresholdEvaluator.kt:28-35` | `WARNING_PERCENT` / `CRITICAL_PERCENT`, `ThresholdLevel.alertPercent`, table-driven alert block (~12) | Dedup keys `<accountId>:<windowId>:<resetsAt\|static>:70\|85`, stored as `alert:<key>` (`data/SecureAccountStore.kt:197-202`) must stay **byte-identical**; 85 % alert must also mark the 70 % key. Tests `AT/notification/QuotaAlertEvaluatorTest.kt` |
| A3 | Threshold colours ×3, core copy unused | `core/QuotaModels.kt:68-72` (`argbHex` never read), `ui/UsagePulseTheme.kt:21-25`, `widget/WidgetActions.kt:22-26`, 20 %-alpha copies `ui/dashboard/QuotaGaugeRow.kt:93-94` | `ThresholdLevel.toComposeColor()`, `thresholdColorProvider()` (~8) | Values match spec §5 |
| A4 | Two widgets shape the same data | loading state `widget/CompactQuotaWidget.kt:39-43`, `widget/DetailedQuotaWidget.kt:45-49`, `QuotaAlertManager.kt:102-105`; header Compact `:54-79` / Detailed `:60-99`; per-window text Compact `:109-118`, Detailed `:146-164`, `QuotaForegroundService.kt:217-224`; Glance colour literals ×17 | `WidgetState.load()`, `WidgetPalette`, `WidgetHeader`, pure `windowRows(snapshot, settings, nowMs, max)` (~70) | Intentional differences: alpha F2 vs F5, radius 16 vs 20 dp, title 12 vs 14 sp, refresh label, Compact `--%` placeholder. B10 decision first. Notification text keeps `formatResetFull` |
| A5 | Status-bar icon re-implements `resolveDisplay` | `service/StatusBarIconRenderer.kt:21-28, 76-81`; dead `providerBadge` branch `:39, 52-58` (only caller passes null, `QuotaForegroundService.kt:143`) | use `ThresholdEvaluator.resolveDisplay()` (~20) | Keep `--` and no bar for null / non-finite (clampPercent turns NaN into 0). Test `AT/service/StatusBarIconRendererTest.kt` |
| A6 | Notification setup | open-app PendingIntent `QuotaForegroundService.kt:155-162`, `QuotaAlertManager.kt:187-194`; channel creation `QuotaForegroundService.kt:243-255`, `QuotaAlertManager.kt:210-220` (alert channel re-created at `:107`, `:186`); fired-check `QuotaAlertManager.kt:117-121`, `notification/QuotaResetReceiver.kt:16-18` | `NotificationChannels.ensureAll()`, `PendingIntents.openApp()`, `SecureAccountStore.markAlertFiredIfNew()` (~20) | **Keep channel IDs** (renaming loses user channel settings); low/silent vs high importance; request codes 0 vs notificationId |
| A7 | Polling floor / settings normalization | `coerceAtLeast(60L)` `SecureAccountStore.kt:189, 228`, `QuotaRepository.kt:30`, `QuotaForegroundService.kt:109`; statusBarMode fix-up `SecureAccountStore.kt:188-191, 227-234` | `MIN_POLLING_INTERVAL_SECONDS`, `AndroidAppSettings.normalized()`, `pollingIntervalMs` (~10) | `60L` at `QuotaRepository.kt:172, 175` is the **backoff** minimum — do not merge. Tests `AT/data/SecureAccountStoreTest.kt:58-59, 68-136` |
| A8 | SecureAccountStore save/load | accounts `:107-108, 156-157, 167-168`; snapshots `:113-114, 172-173, 182-183`; settings `:192-193, 236`; loaders `:204-242` | `persistAccounts()`, `persistSnapshots()`, reified `readJson(key, default)` (~20) | Gemini migration runs in `init` after the flows exist; corrupt JSON falls back to defaults |
| A9 | Claude web constants / requests | URLs `data/ClaudeQuotaClient.kt:48, 75`, `auth/ClaudeLoginScreen.kt:180, 196`; cookie name `ClaudeQuotaClient.kt:42`, `ClaudeLoginScreen.kt:45`; request builders `ClaudeQuotaClient.kt:47-52, 74-79`; two `Json` instances `:36, 131`; cookie clearing `ClaudeLoginScreen.kt:152-153, 186-188`; backoff branches `QuotaRepository.kt:122-128` vs `:135-141` | `ClaudeWeb` object, move `ClaudeCookieParser` (`ClaudeLoginScreen.kt:33-51`) to `auth/`, `claudeGet()`, `QuotaWindow.fromUsed()` (~25) | Missing credential (`QuotaRepository.kt:91-95`) vs wrong type (`:98-99`) differ in message, backoff and counter. Tests `QuotaParsingAndBackoffTest`, `CookieParserTest` |
| A10 | ISO parsing helper bypassed | `core/PaceCalculator.kt:35-39` (B11), `data/QuotaRepository.kt:72-76` | `ResetTimeFormatter.parseIsoInstant` everywhere | Repository site parses app-written `Z` timestamps (consistency only) |
| A11 | Dashboard / ViewModel layouts | switch rows `UsagePulseDashboardScreen.kt:472-482, 484-498, 502-512, 514-526`; display-mode chips `:134-155`; pills `:344-352, 358-365`, `QuotaGaugeRow.kt:102-109`; verdict colours `QuotaGaugeRow.kt:92-101, 159-163`; refresh wrappers `UsagePulseViewModel.kt:62-72, 74-84`; theme colours as literals `0xFF1E293B` (`QuotaGaugeRow.kt:54, 95`, Dashboard `:324, 399`), `0xFF94A3B8` (`QuotaGaugeRow.kt:100`), `0xFFFCD34D` (`QuotaGaugeRow.kt:98`, Dashboard `:392`) | `SettingSwitchRow`, `DisplayModeChip`, `Pill`, verdict table, `launchRefresh{}`, theme colours (~50) | Only the Pace Marker row uses `weight(1f)` (`:492`); pill radius 4/6/999 dp; shared `_isRefreshing` cleared early on overlapping refreshes |
| A12 | Repeated strings | alias `"Personal"` `ClaudeLoginScreen.kt:60, 134, 190`, Dashboard `:74`, ViewModel `:91`; `alias (Provider)` `QuotaAlertManager.kt:63, 71`, `QuotaResetReceiver.kt:27`, ViewModel `:103`; `Provider · alias` `QuotaForegroundService.kt:214`, `DetailedQuotaWidget.kt:127`; reset-mode toggle `WidgetActions.kt:48-52`, Dashboard `:162-166`; labels disagree `카운트다운` (Dashboard `:172-176`) vs `남은시간` (`DetailedQuotaWidget.kt:77-81`); `"UsagePulse"` hard-coded although `@string/app_name` exists | `DEFAULT_ACCOUNT_ALIAS`, label extensions, `CompactResetMode.toggled()` / `labelKo`, string resources (~15) | Reset alarms carry alias/provider in intent extras (`QuotaAlertManager.kt:154-155`) |
| A13 | Tests / build | store setup `AT/data/SecureAccountStoreTest.kt:18-20, 69-70, 102-103, 140-141`; legacy JSON `:73-83` vs `:107-117`; account fixtures + `AT/notification/QuotaAlertEvaluatorTest.kt:19-25, 35-44`; 7 near-identical `formatResetCompact` calls `AT/core/SharedCoreParityTest.kt:25-163`; versions `apps/android/build.gradle.kts:3-5`, `app/build.gradle.kts:57-82` | `AT/TestFixtures.kt`, table-driven vectors, `libs.versions.toml` (~75) | Keep literal storage keys and the exact §6 vectors |

---

## 7. Other Behaviour Issues Reported by the Audit (NOT verified — confirm first)
- Antigravity ignores `Retry-After` and has no 429 branch (P1).
- `describe_reqwest_error` adds the internet/firewall hint to **loopback** Antigravity timeouts (misleading, `README.md:106`).
- `shared/PROVIDER_SPECS.md:246` says "network offline → 120 s" but the code uses exponential backoff (doc drift).
- `R/providers/gemini.rs:274-276` stores the project id untrimmed.
- `AntigravityFetchOutcome.ls_version` (`antigravity.rs:65, 746`) is only read by an ignored test.
- Gemini window-kind inference: `carbon` check is case-sensitive; Gemini window kinds are untested (P8).
- TS listener leak under StrictMode (dev only) and double `reloadAll` (W5, W1).
- Android: cold start from a widget tap skips threshold alerts and reset alarms; `_isRefreshing` cleared early (A1, A11).

---

## 8. Open Decisions for the User
| # | Question | Recommendation |
| :--- | :--- | :--- |
| D1 | B10: should the Android 4x2 widget show the compact datetime (spec §3.3) or keep the full label? | **DECIDED (user, 2026-12-09): follow the spec — compact datetime (`formatResetCompact`) on the 4x2 widget** |
| D2 | B4: how to replace the `Claude Pro / Max` placeholder? | **DECIDED: add an "auto-detected/pending" marker (or placeholder preset id); a discovered plan replaces it, user edits are never overwritten** |
| D3 | X3: add `Claude Team` ($30) and a placeholder entry to `subscriptionPresets`? | **DECIDED: yes — `Claude Team` = $30/month confirmed by the user; add the placeholder entry too** |
| D4 | X1: adopt tauri-specta (or ts-rs)? | **DECIDED: yes, as its own task (T12.13) after the smaller fixes; spike first (bigint / null handling)** |
| D5 | B1: remove the polling field from the pricing modal? | **DECIDED: yes — remove it; the dashboard `갱신` selector is the only polling control** |
| D6 | Version bump + Release-only packaging after the phase? | **DECIDED: yes — usual final release task (T12.17: version bump, Release-only artifacts, Release Cleanup)** |
| D7 | F2: minimum polling interval for remote Claude quota endpoints, independent of the global `갱신` value? | **DECIDED (user, 2026-12-09): 30 s minimum.** Local sources keep the user's interval |
| D8 | F2: stop storing the Claude CLI token in the vault and read `.credentials.json` on every poll (never refresh)? | **DECIDED: yes** |
| D9 | F2: show stale windows whose reset time has passed as `리셋 지남` + cause-specific user action (UI_DATA_SPEC change, both platforms)? | **DECIDED: yes**, with the action table in §0A F2 fix 4 |

---

## 9. Proposed Phase 12 Breakdown (NOT registered in `TASKS.md` yet)
Order:
1. Field issues F1/F2.
2. The other bug fixes (small, high value).
3. Single sources of truth.
4. Larger refactors.

One commit per task. Verify Windows tasks with `pnpm typecheck; pnpm test; cargo test --offline --manifest-path src-tauri/Cargo.toml`, and Android tasks with `.\gradlew.bat --offline testDebugUnitTest compileDebugKotlin`.

| Task | Scope | Covers |
| :--- | :--- | :--- |
| T12.1 | Windows Rust: Antigravity liveness check accepts the updater-renamed `agy.exe.old.*` in `~/.gemini/bin`; keep the most specific fetch error; PROVIDER_SPECS §2.1 | F1 |
| T12.2 | Windows: Claude `cli_oauth` reads `.credentials.json` per poll (no vault copy, never refresh, D8); remote polling floor (D7); manual refresh honors `Retry-After`; banner/widget staleness UI (D9) | F2 |
| T12.3 | Windows TS: `<Modal>` mounting content only while open; remove polling from pricing modal; add modal tests | B1, B2, W1 |
| T12.4 | Windows Rust: presets from `pricing.json` (+ D2/D3); fix Antigravity price | B3, B4, X3, P4 |
| T12.5 | Windows Rust: `PollOutcome`, `R/events.rs` + `broadcast_state`, tray refresh in `update_account_metadata` (merge into T12.2 if convenient) | B5, B9, X4, P2 |
| T12.6 | Windows Rust: `R/quota_display.rs` (threshold, display percent, rounding) + spec §6 vectors | B6, X5, C5 |
| T12.7 | Windows TS: reset null text via core, cooldown constant, scheduler comment | B7, B8 |
| T12.8 | Android: `PaceCalculator` uses `parseIsoInstant` + `+00:00` parity vector; D1 widget format | B10, B11, A10 |
| T12.9 | Android: thresholds/colours via core, `StatusBarIconRenderer` uses `resolveDisplay` | A2, A3, A5 |
| T12.10 | Windows: settings limits single source (TS + Rust), KRW from catalog, version single source | X2 |
| T12.11 | Windows Rust providers: `send_checked`, snapshot/window factories, CLI credential module, Proto3 helper, hint constructors | P1, P3, P5, P6, X6 |
| T12.12 | Windows Rust core: token parsing helpers, `PeriodUsage`, `Pricer`/`RateCard`, `modify_settings`, storage `mutate`, `CommandError`, `get_or_scan` | C1-C3, C6-C10 |
| T12.13 | Windows: tauri-specta (D4) | X1 |
| T12.14 | Windows TS UI: `PROVIDER_META`, `PeriodCostCard`, `invokeOr`, hook helpers, toggles, formatters, small components | W2-W10 |
| T12.15 | Android: `QuotaSyncCoordinator`, notification helpers, widget row model, settings `normalized()`, store helpers, `ClaudeWeb`, dashboard components, strings | A1, A4, A6-A9, A11, A12 |
| T12.16 | Test fixtures on all three stacks | P9, C11, W11, A13 |
| T12.17 | Version bump + Release-only packaging + Release Cleanup | D6 |
