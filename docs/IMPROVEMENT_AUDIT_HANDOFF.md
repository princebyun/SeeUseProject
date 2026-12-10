# Handoff Brief: Post-`v0.2.9` Audit — Bugs, Duplication/Abstraction & Reference-App Features

> **For**: the next relay agent (Claude Opus 5.5 / Gemini 4 Carbon).
> **Written**: 2026-12-10 by Claude Opus 5.5. **Status**: **DIAGNOSIS ONLY — no code changed, no tasks registered in `TASKS.md`.** The user asked for this record and has not yet chosen which items to implement.
> **Baseline**: all line numbers refer to commit `8e523c5` (`v0.2.9`). Re-check them with `git diff 8e523c5 -- <file>` before editing; they drift once code changes.
> **Related**: [`HANDOFF.md`](../HANDOFF.md) · [`TASKS.md`](../TASKS.md) · [`docs/REFACTOR_AUDIT_HANDOFF.md`](REFACTOR_AUDIT_HANDOFF.md) (Phase 12 audit) · [`shared/UI_DATA_SPEC.md`](../shared/UI_DATA_SPEC.md) · [`shared/PROVIDER_SPECS.md`](../shared/PROVIDER_SPECS.md) · [`shared/pricing.json`](../shared/pricing.json)

---

## 0. Start Here
1. Run the startup checklist (`AGENTS.md` §1.1), then `git status; git log -n 5 --oneline`.
2. **Do not start implementing on your own.** Ask the user which items to include, then register micro-tasks in `TASKS.md` (proposed breakdown in §6) and work them one at a time with one Korean-language commit + `git push origin main` each.
3. **Cross-Platform Parity Rule**: any change to reset formatting, Pace Marker, thresholds, refresh status or quota models must follow `shared/UI_DATA_SPEC.md` on **both** Windows and Android.
4. **User decisions that must not be reverted** (Phases 7–16): fixed non-escalating backoff `max(Retry-After, 60s, floor) + jitter(0..15s)`; honest `User-Agent: UsagePulse/<version>` (never spoof Claude Code); Claude Code / Gemini CLI credentials are read-only (never copied, never refreshed); Antigravity two-method RPC allowlist (`GetUserStatus` + `RetrieveUserQuotaSummary`, never `ClaimBankedQuotaReset`); Android stays Claude-only; serverless (no backend, sync or telemetry); no embedded Google OAuth client; Claude Code poll floor 1 min, other sources 30 s; Release-only packaging.
5. Path prefixes: `R/` = `apps/windows/src-tauri/src/`, `W/` = `apps/windows/src/`, `A/` = `apps/android/app/src/main/java/com/usagepulse/android/`.
6. Size: **S** = one or two files, **M** = several files plus new tests, **L** = needs design first.

### How the audit was done
- **Code audit** (26 agents): per-area finders (Rust scheduler/storage, Rust providers, Rust tokens/runtime, Windows TS core+hooks, Windows components, Android data/service, Android UI/widgets, cross-stack spec), each finding checked by an adversarial verifier against the source, a second bug-reachability lens on every bug, and a completeness critic. 109 findings survived (overlaps included); 4 were refuted and dropped (RS-9 `backoff_base_seconds` is an intentional hook, AU-13 ViewModel ticker, AU-14 Keystore on Main is fine, AU-15 strings.xml/A12 mischaracterised).
- **Reference research** (5 agents): ~38 comparable products surveyed, 29 feature ideas, each checked by a feasibility skeptic against the decisions in §0.4.
- **Re-verified by hand on 2026-12-10**: RS-1, AD-1, AU-1, the alert threshold at `QuotaAlertManager.kt:123`, the missing Windows notification plugin, RP-1 (`R/providers/mod.rs:68-73`), and RT-1 against the official Claude pricing page (`platform.claude.com/docs/en/about-claude/pricing`, fetched 2026-12-10).
- IDs are the audit's area codes: `RS` Rust scheduler/storage, `RP` Rust providers, `RT` Rust tokens/runtime, `WK` Windows TS core/hooks, `WC` Windows components, `AD` Android data/service, `AU` Android UI/widgets, `XS`/`XC` cross-stack.

---

## 1. Bugs

### 1.1 P1 — fix first

| ID | Platform | Problem | Fix | Size |
|---|---|---|---|---|
| **RS-1** | Windows | The scheduler writes back the account clone taken when the poll **started** (`R/providers/scheduler.rs:385-406`, also 363-365, 488; `R/storage.rs:157-171` `upsert_account` re-inserts a missing id). A poll that finishes after the user deletes, disables or renames the account resurrects it or reverts the edit; deleted `cli_oauth`/`antigravity` accounts come back fully working. | Add `AppStorage::update_account(id, FnOnce(&mut ProviderAccount)) -> Option<ProviderAccount>` that only mutates an existing account; save the snapshot only if the account still exists; `delete_account` also drops the runtime poll entry. | M |
| **AD-2** (=AU-2) | Android | Same pattern in `A/data/QuotaRepository.kt:56, 100-131` / `A/data/SecureAccountStore.kt:168-179, 196-201`: a deleted account comes back as a ghost `AUTH_EXPIRED` card. | `updateAccountIfPresent`, `saveSnapshotIfAccountExists`. Fix together with RS-1. | S–M |
| **AD-1** | Android | `A/data/ClaudeQuotaClient.kt:86-105`: only `execute()` is in try/catch; `r.body?.string()` (line 104) can throw `IOException`, which escapes because callers only catch `QuotaFetchException`. Crashes on the Main dispatcher in the FGS and ViewModel; `START_STICKY` restarts the loop. | Map `IOException` → `QuotaFetchException.NetworkError`; catch-all in `refreshAccount`; `CoroutineExceptionHandler` on the service scope. | S |
| **AU-1** | Android widgets | `A/widget/CompactQuotaWidget.kt:33-36`, `DetailedQuotaWidget.kt:38-41` call `WidgetState.load(context)` **before** `provideContent`, so updates during the ~45 s Glance session are not shown. | Collect the store's `StateFlow`s with `collectAsState` inside the composition. | S |
| **WC-2** | Windows | `W/components/AccountManagerModal.tsx:44, 60-62, 201-233` + `R/auth.rs:271-279`: the plan select is ignored by the WebView login (`openClaudeWebviewLogin(alias)` only) and the Claude-only form lists Gemini presets. | Filter presets to `provider === "claude"`; pass the preset id through, or move the select to after login. | S |
| **RT-1** | Windows token analytics | `shared/pricing.json` rates are wrong (table below). `R/tokens/pricing.rs:209-218` picks the longest prefix that the model id starts with **or contains**, so unknown models land on the wrong entry. | Fix values; narrow Haiku 4.5 prefix `claude-haiku` → `claude-haiku-4`; add the missing entries; add a per-model table test; bump `updatedAt`. | S |

**RT-1 detail** — official rates, $/MTok (input / output / 5-min cache write / cache read):

| Model | Currently applied | Official | Error |
|---|---|---|---|
| `claude-opus-5-5` | cache read 0.40 | 4 / 20 / 5 / **0.20** | cache read 2× too high |
| `claude-sonnet-5-5` | cache read 0.20 | 2 / 10 / 2.50 / **0.10** | cache read 2× too high |
| `claude-haiku-5-5` | no entry → `claude-haiku` prefix → Haiku 4.5 (1 / 5 / 1.25 / 0.10) | 0.10 / 0.50 / 0.125 / 0.01 (prompt > 100K tokens: 0.50 / 2.50 / 0.625 / 0.05) | ~10× too high |
| `claude-fable-5-2` | no entry → `fallbackPricing.claude` (2 / 10 / 2.5 / 0.2) | 8 / 40 / 10 / 0.20 | 4× too low |
| `claude-fable-5-1` | fallback | 10 / 50 / 12.50 / 0.25 | 5× too low |
| `claude-fable-5` | fallback | 10 / 50 / 12.50 / 1.00 | 5× too low |
| `claude-sonnet-4*`, `claude-3-7-sonnet`, `claude-3-5-sonnet` | Sonnet 5 entry (2 / 10) | 3 / 15 / 3.75 / 0.30 | 33% too low |
| `claude-opus-4-1`, `claude-opus-4` (retired) | Opus 5 entry via `claude-opus-4` (5 / 25) | 15 / 75 / 18.75 / 1.50 | 3× too low |

- Opus 4.5–4.8 (5 / 25 / 6.25 / 0.50) and Haiku 4.5 values are correct. Gemini rates were **not** checked.
- Optional refinement: 1-hour cache writes cost 2× input, but `R/tokens/parser.rs:189` reads only the `cache_creation_input_tokens` total and prices it at the 5-min rate (1.25×). Split `cache_creation.ephemeral_1h_input_tokens` when present.

### 1.2 P2
- **RT-3**: Claude JSONL dedup is per file (`R/tokens/parser.rs:34-39, 351-357, 623-627`), so resumed/forked sessions that re-write the same message into another file are counted twice. Fix: global max-merge by real message id during aggregation.
- **XC-2**: `A/notification/QuotaResetReceiver.kt:30-31` runs the "immediate" post-reset sync as `refreshAll(isManual=false)`, which the interval gate (`QuotaSyncWorker.kt:20-23`) skips, so nothing refreshes right after a reset.
- **AU-4**: Android dashboard dialog state uses `remember`, not `rememberSaveable` (`UsagePulseDashboardScreen.kt:75-78, 495`); input is lost on rotation.

### 1.3 P3
- **WK-1**: overlapping token-analytics requests can resolve out of order; a stale response overwrites the latest one.
- **WK-8**: `formatTokenCount` prints `1000K` at unit boundaries; `formatTokens` has no tests.
- **AD-11**: reset alarms keep firing for deleted/disabled accounts (no `accountId` extra on the alarm intent).
- **RT-6**: 400-day retention prunes only `index.jsonl_files`, not `session_json_files` or dead cursors; the index grows forever.
- **AD-4** (=XS-9): Kotlin `Retry-After` parsing does not accept the HTTP-date form (Rust does).
- **RP-11**: non-auth 4xx reported as "network". **RP-12**: a stale cached org id is never re-discovered.
- **WC-12**: clearing a price field stores `$0`. **RT-8**: the `'unknown'` model guard never fires. **RT-12**: hotkey registration failures are silent. **AD-12**: alert dedup keys grow forever.

---

## 2. Spec Drift & Robustness

### 2.1 Spec violations (parity)
- **RS-2 / AU-6 / AD-13** (both platforms, P2): a `stale_empty` snapshot for an account that never succeeded stamps `fetchedAt = now`, so `방금 갱신` / `마지막 갱신` is shown although no fetch ever succeeded. Violates UI_DATA_SPEC §7.1.
- **AD-3 / XC-3** (P2): §3.4 stale past-reset rule is missing in the Android FGS notification (still shows `곧 리셋`) and in the Windows tray icon/tooltip and card threshold badge (raw peak). The rule is also copy-pasted in the Android widget and dashboard → centralise (AU-7).
- **AD-5** (P2): plan inference and org tie-break differ between Kotlin and Rust (`maxByOrNull` keeps the first max, `max_by_key` keeps the last).
- **XS-11**: §4.1 pace-omission rule vs code. **XS-12**: §1.1 labels.

### 2.2 Robustness (P2 unless noted)
- **RS-3**: a corrupt `snapshots.json` or `settings.json` makes `expect()` panic at startup with no visible error. Use `read_json_or_quarantine` like accounts. (S)
- **XS-2 / AD-7**: `EncryptedSharedPreferences` creation is unguarded and there are no `dataExtractionRules`; after a device transfer/backup restore the key mismatch can crash on every launch. `security-crypto 1.1.0-alpha06` is deprecated upstream.
- **AD-8** (=XS-13): the FGS is not restored after boot or app update; `FOREGROUND_SERVICE_DATA_SYNC` is declared but unused.
- **AD-9 / AU-9 / WC-5**: Android re-login creates a duplicate account (`updateCredential` is dead code); the auth-expired card has no reconnect action; neither platform confirms account deletion (Windows also has no busy guard).
- **RS-5**: no per-account in-flight guard; manual refresh and the automatic poll can hit the same account concurrently, and the manual cooldown ignores automatic polls.
- **RP-3**: Gemini `loadCodeAssist` is not cached (2 Google calls per poll) and its errors are swallowed. **RP-2**: loopback Antigravity timeouts show the internet/firewall hint.
- **RT-2**: the whole 400-day `token_index.json` is re-read and pretty-rewritten on every refresh → keep it in memory, write compact JSON.
- **WC-3**: the opacity slider persists settings on every step (debounce). **AU-3 / AU-5**: the 2x1 widget lacks the `마지막` hint; widgets hide auth/error state.
- P3: **RS-4** write amplification on every poll, **RS-12** sequential polls, **AD-6** Main-thread work, **WK-2 / WC-6** cooldown clicks skipped silently and refreshing state is global, **WK-6 / WC-4** fire-and-forget IPC without rollback, **WK-7 / WC-13** double reloads, **RT-4** Gemini walk stats every file twice, **RT-5** OTel dedup.

### 2.3 Security (P3)
- **RS-11 / XS-4**: Tauri CSP is `null`; `claude-login-*` windows can be removed from capabilities.
- **XS-3**: the WebView2 temp profile keeps the `sessionKey` cookie after login → delete the profile when login completes.
- **AD-15 / XS-10**: the Release APK is signed with this machine's debug key and R8 is off. Switching to a dedicated release key breaks in-place updates (one reinstall needed) — ask the user first.

### 2.4 Tests, CI, docs
- Missing tests: `QuotaRepository` state machine (**AD-10**), Gemini window-kind inference (**RP-4**), parser & pricing paths (**RT-7**), `useUsagePulseState` (**WK-9**), part of the Kotlin parity vectors (**XS-8**), **WC-15 / AU-10**.
- **XS-5**: no CI. Proposal: GitHub Actions with a Windows job (`pnpm typecheck`, `pnpm test`, `cargo test`) and an Ubuntu job (`gradle testDebugUnitTest`).
- **XS-1** (=AD-14/RP-5/RS-10/WK-V1): docs still describe pre-Phase-16 backoff — `PROVIDER_SPECS.md` §3 row 244 "Reset consecutiveFailures = 0", row 254 "Network Offline → 120 s", line 236 Gemini cycle prose; `AGENTS.md:135` 5xx sentence; `R/providers/scheduler.rs:94-95` comment says "5 min" (now 1 min).
- **XS-7**: `AGENTS.md` §3 tree and the `UI_DATA_SPEC.md` header are outdated. **XS-14**: `HANDOFF.md` keeps growing → archive completed phases to `docs/`.
- **USER DECISION NEEDED — RP-1**: the spec says 5xx retries at `max(Retry-After, 60s, floor)`, but `ProviderFetchError::ServerError(u16)` carries no `Retry-After` (`R/providers/mod.rs:68-73` maps it to `None`), so a 5xx `Retry-After` is discarded. Either make the code honour it or change the docs to "5xx: fixed 60 s + jitter". The audit recommends changing the docs. Do not implement either without the user's answer.

---

## 3. Duplication & Abstraction

Phase 12 items still partial: X1, X2, X5, X7, C7, C9, C10, P7, W2, W6, W8, W10, A12. **W9 regressed.**

### 3.1 One source of truth across stacks
- **RS-13** (=WK-10/RT-13, X1): `TauriCommandMap` is hand-written and never checked against `generate_handler!` → drift test comparing command names.
- **WK-3** (X2): `W/settingsLimits.ts` copies Rust consts with no drift check, and the Claude Code 60 s manual cooldown is missing → emit `IPC_LIMITS` from `ipc_schema.rs`.
- **XS-6** (X2): the version lives in 4 places → version-bump script.
- **AD-5 / AD-4** (X7): see §2.1 / §1.3.

### 3.2 Copies of the same logic
- **WK-4** (W9 regression): a second `toEpochMs` in `refreshStatus.ts`; the `resetFormatter` parse block exists ×3.
- **XC-1**: `computeDisplayNumberText` is tested but unused; production uses another copy.
- **WC-1 / XC-4**: account status notice built twice (card and widget) with drifting wording (`다시 로그인` vs `다시 연결`), `isDeprecatedAuth` check inline → core `resolveAccountStatus`.
- **AU-7**: stale rule → core `StaleContext.of` (with AD-3).
- **RS-6**: due/backoff/paused rules ×3 in the scheduler. **RS-8**: the vault-missing branch duplicates the failure policy.
- **RT-10** (X5): `clamp_pct_local` copy in `models.rs`. **RT-9** (C7): `month_30d_*` duplicates, `RawDailyTokenSummary` ≈ `DailyTokenBar`. **RT-11** (C10): hotkey string, paths, weekday labels.
- **RP-6**: Antigravity HTTP/HTTPS attempt blocks duplicated; loopback clients rebuilt every poll (`OnceLock`). **RP-14**: UA constant set only for Claude CLI → shared client. **RP-13**: trim-and-drop-empty idiom repeated.

### 3.3 UI components
- **WC-8** (W8): `FloatingWidgetView` is 529 lines → sub-components + `QuotaPercentChip`. **WC-7** (W6): lock/expand toggles duplicated. **WC-9**: `RefreshAgoBadge` and `RefreshStatusLine` duplicate the dot logic. **WC-14** (W10): spinner ×3, pill selects ×2. **WK-5**: `PROVIDER_LABEL` belongs in core.
- **AU-8**: split the 567-line dashboard file; extract `AccountStatusFormatter`. **AU-11**: widget percent and reset-label styling duplicated.

### 3.4 File split & dead code
- **RP-7**: split `antigravity.rs` (~960 production lines) into hub / parse / rpc.
- **RP-9** (=RT-14): legacy vault variants `ClaudeOauth` / `GeminiOauth` have no production writer. Before deleting, confirm old vault files still deserialize.
- **RP-10**: dead `is_pid_running_agy`, `ls_version`. **RP-8**: the csrf redaction test exercises a test-only copy.

---

## 4. Feature Ideas from Reference Apps

References: usage.day, Usage Monitor for Claude, Usage4Claude, claude-meter, Claude Usage Tray, ccusage, Claude-Code-Usage-Monitor, CodexBar, OpenUsage, Antigravity Quota Watcher, Antigravity Usage Monitor, Limi, Burnrate, AIQuota, CUStats, Claude Pulse (Android), ccwatch, AgentMeter and others (~38).

### 4.1 Recommended (passed the feasibility check, mostly narrowed)
1. **Windows desktop alerts (M)** — 70/85% and reset toasts, ported from Android `QuotaAlertEvaluator`. Needs `tauri-plugin-notification` (not in `Cargo.toml` today), a new `alerts.rs`, dedup keys in `state.json`, settings flags. Limits: no click callback in v1; the Portable build has no Start-menu shortcut (AUMID) so toasts may not show; alerts only while the app runs. Write UI_DATA_SPEC §8 first.
2. **Exhaustion forecast (M)** — `이 속도면 HH:MM 소진 (리셋 Xh 전)`, only when `over_pace` and elapsed ≥ 15% of the window and ≥ 30 min. Spec §4.4 + parity vectors first; Windows cards/widget + Android dashboard.
3. **Auth-expiry alert (S)** — one notification on the transition to `AUTH_EXPIRED` (web_session only) with a re-login action.
4. **Tray tooltip breakdown (S)** — per-account 5h/7d lines within 127 UTF-16 units, built in `quota_display.rs`.
5. **Adaptive polling (M)** — slow down when idle / screen off (Windows `GetLastInputInfo` in the 5 s tick; Android `PowerManager.isInteractive` + `SCREEN_ON` receiver). Floors (Claude Code 1 min, others 30 s) unchanged.
6. **Alert noise reduction (S)** — reset alarm only if the window reached ≥ 70% (today any usage > 0 fires: `A/notification/QuotaAlertManager.kt:123`); suppress 5h alerts while 7d is at 100%.
7. **Per-project token analytics (M)** — project key from the Claude Code JSONL `cwd`, index version 3, `by_project`. Defer the sessions list.
8. **Status-file export (S, opt-in)** — `status.json` with `schemaVersion` + a sample Claude Code statusline script. Never write into `~/.claude`; aliases only, no emails.
9. **Widget toggle hotkey (S)** — e.g. `Ctrl+Shift+Y` shows/hides the widget.

### 4.2 Needs a user decision (touches a spec rule or past decision)
- Antigravity extra pools (Claude/GPT) and banked-reset count — reverses the "hidden by design" spec rule.
- User-configurable alert thresholds — affects the fixed 70/85 rule (§5) and parity.
- Claude Code statusline `rate_limits` as a keyless data source.
- Tray shows the soonest-exhausting window.
- Gemini/Antigravity on Android (LAN relay or direct) — conflicts with "Android stays Claude-only" and "serverless".

### 4.3 Not yet feasibility-checked
5-hour block burn rate, analytics CSV/JSON export, extra-usage spend alerts, event hooks, provider status badge, org picker, work-hour pacing, Wear OS tile.

### 4.4 Dropped / not recommended
Daily budget, underuse warning, quiet hours, Android live countdown (conflicts with §3.1 format), quota history chart (L, deferred). Heartbeat / writing to CLI credentials conflicts with the read-only credential rule.

### 4.5 Where we already lead
Cause-specific stale messages; refresh-status transparency line; remaining-% mode keeps colour anchored to used%; 400-day token retention; KRW/ROI cost analytics; allowlisted Antigravity integration; read-only CLI credentials; cross-platform parity vectors; Korean-first UI. Among the surveyed apps, ours was the only multi-provider Windows app with a desktop widget.

---

## 5. Not Covered
- Trivial files skipped by the critic: `.cargo/config.toml`, `vite-env.d.ts`, cfg(test) `test_support.rs`. No `TODO`/`FIXME` markers exist in the source.
- Gemini pricing values in `shared/pricing.json` were not checked against Google's price list.

## 6. Proposed Phases (not registered — confirm with the user first)
- **Phase 17 — bugs & stability**: RS-1 → AD-2 → AD-1 → AU-1 → RT-1 → WC-2 → `stale_empty` `fetchedAt` (RS-2/AU-6/AD-13, both platforms) → RS-3 → XC-2 + AD-11 → XS-1 docs cleanup (after the RP-1 decision) → XS-5 CI → release.
- **Phase 18 — refactoring**: cross-stack single source (RS-13, WK-3, XS-6) → copy cleanup (WK-4, XC-1, WC-1, AU-7) → file splits (WC-8, AU-8, RP-7) → release.
- **Phase 19 — features**: alert noise reduction → Windows alerts → auth-expiry alert → tray tooltip breakdown → exhaustion forecast → release.
