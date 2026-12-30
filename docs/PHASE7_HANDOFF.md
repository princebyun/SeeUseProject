# Phase 7 Handoff Brief: Distribution-Ready Gemini Sources

> **For**: the relay agent who takes over Phase 7 without the planning conversation (Gemini 4 Carbon, or a new Claude Opus 5.5 session).
> **Written**: 2026-12-07 by Claude Opus 5.5. **Status**: planned, not started. `T7.1` is READY but waits for the user's approval.
> **Related**: [`PHASE7_PLAN.md`](PHASE7_PLAN.md) (Korean; the plan the user reviews: rationale, decisions, design) · [`TASKS.md`](../TASKS.md) Phase 7 · [`HANDOFF.md`](../HANDOFF.md) (live relay state; it wins where it disagrees with this snapshot).

## 0. Start here
1. Run your startup checklist (`GEMINI.md` / `CLAUDE.md`): `AGENTS.md` → `shared/UI_DATA_SPEC.md` → `shared/PROVIDER_SPECS.md` → `TASKS.md` → `HANDOFF.md` → `git status; git log -n 5 --oneline`.
2. Read this brief, then `docs/PHASE7_PLAN.md` §2 (decisions) and §4 (design).
3. **Approval gate**: do not start `T7.1` until the user approves the plan. If `HANDOFF.md` still says "start only after the user approves", ask the user. In the `T7.1` pre-flight, record in `HANDOFF.md` the approval date and any D1–D4 overrides (§1).
4. Work `T7.1` → `T7.6` in order. Make one commit per micro-task and push after each commit (§2).

## 1. What Phase 7 changes and why
Phase 6 got Gemini sign-in working by putting the Gemini CLI's public Google OAuth client (client ID + client secret) into both apps. That works for personal use but is wrong for distribution:
- On Google's consent screen the app signs in as "Gemini CLI". That is a policy risk, and if Google blocks it, Gemini breaks for every user.
- GitHub push protection flags the values. The user allowed them once on 2026-12-07.
- Android has no other source, because phones have neither Gemini CLI nor Antigravity.

User decisions (2026-12-07):
1. Android drops Gemini and becomes Claude-only.
2. Windows keeps Claude and Gemini.
3. Windows reads Gemini usage from two sources:
   - (a) the local **Antigravity** agent (`GetUserStatus`; no Google sign-in, no secret);
   - (b) the **Gemini CLI** login file, read-only.
4. Antigravity's non-Gemini model quotas (e.g. its Claude models) are not shown.
5. As a result, the in-app Google OAuth sign-in and the embedded Gemini CLI client values are removed from both apps.

Pending user choices. The defaults apply unless `HANDOFF.md` records an override:

| # | Topic | Default | Alternative |
|---|---|---|---|
| D1 | Gemini CLI client values already in the pushed git history | Leave the history as is (Google publishes these values; the GitHub alerts are bypassed) | Rewrite history and force-push (changes every commit hash; only with the user's explicit approval) |
| D2 | Android status-bar "Claude + Gemini" Dual mode | Remove it; keep only Single Peak mode | Repurpose it as Claude 5h + 7d dual icons |
| D3 | Version | 0.2.0 | 0.1.1 |
| D4 | Existing Windows `oauth_pkce` Gemini accounts | Keep them; show "no longer supported" and suggest deleting | Delete them automatically on update |

## 2. Rules for this phase
**Process**
- Relay loop per `AGENTS.md` §1.2:
  1. Pre-flight: set `[~]` in `TASKS.md` and update `HANDOFF.md`.
  2. Implement.
  3. Verify (§7).
  4. Set `[x]` and update `HANDOFF.md`.
  5. Make one atomic commit.
- **Push after every commit** with `git push origin main` (also in `GEMINI.md` and `CLAUDE.md`).
  - `origin` is `https://github.com/princebyun/SeeUseProject.git`; this is the user's instruction of 2026-12-07.
  - Say in your report whether the push happened.
- Don't edit the `> **Relay Rule**` line in `TASKS.md`; the user rejected a change to its task range. Only flip checkboxes and append tasks.
- Parity: whatever you change in `shared/UI_DATA_SPEC.md` (models, display rules) must be implemented identically on Windows (`apps/windows/src/core`, `src-tauri/src/models.rs`) and Android (`core/`), even if only Windows produces that data.

**Secrets and privacy**
- Never print, log, store or commit tokens from `~/.claude` or `~/.gemini`.
- The Antigravity `csrfToken` counts as such a token. The app reads it from the hub file on each request and must never:
  - persist, log or display it;
  - put it in error text or `Debug` output.
- `GEMINI.md` forbids reading real credentials from `~/.gemini` during development. The hub file holds the `csrfToken`, so ask the user before any live check that reads it (§5.4).
- Call **only** `GetUserStatus` on the Antigravity agent. The same token authorizes agent-control methods, so never call any other method.
- `GetUserStatus` also returns the user's `name`, `email` and `profilePictureUrl`.
  - Keep them out of logs and test fixtures; use placeholders instead.
  - The email may be stored locally as the account's display identifier, as for other accounts.
- Turn off TLS certificate checks only on a dedicated client that talks to `127.0.0.1`.
- Add no Google OAuth client values, real or fake. GitHub push protection also flagged fake test IDs that used the Google client-ID format.
- If push protection blocks a push, stop and ask the user. Never obfuscate or split a value to get past secret scanning.
- Don't delete Antigravity's hub files. They belong to Antigravity, even though they pile up.

## 3. Repository state at handoff
- `main` equals `origin/main` at the commit that adds this brief. Earlier commits: `103c137` Phase 7 plan, `d9cfa69` README, `a2c0611` `T6.3`.
- Phases 0–6 are complete. Every Phase 7 task is `[ ]`.
- The Gemini CLI client values currently live here (T7.1, T7.2 and T7.5 remove them):
  - `apps/windows/src-tauri/src/auth.rs`: `DEFAULT_GOOGLE_CLIENT_ID`, `DEFAULT_GOOGLE_CLIENT_SECRET`, `resolve_google_client_secret`, `run_gemini_loopback_pkce_login` (which reads `USAGEPULSE_GOOGLE_CLIENT_ID` / `USAGEPULSE_GOOGLE_CLIENT_SECRET`), and their tests.
  - `apps/windows/src-tauri/src/providers/gemini.rs`: `refresh_google_access_token`, and tests that assert the secret.
  - `apps/android/app/src/main/java/com/usagepulse/android/auth/GoogleOAuthLoopback.kt`: `GoogleOAuthConfig.DEFAULT_CLIENT_ID` / `DEFAULT_CLIENT_SECRET`.
  - `shared/PROVIDER_SPECS.md` §2.1 item 5, which quotes the client ID.
  - `README.md` security section, which explains the secret and the environment overrides (no values).
- `releases/` (gitignored) holds the v0.1.0 binaries, rebuilt on 2026-12-07 with the Phase 6 fixes.

## 4. Workstation gotchas
- **Endpoint firewall `S1 VP`** drops outbound internet TCP of programs that the user has not allowed yet, such as a newly built app and `cargo test` binaries. Loopback (`127.0.0.1`) is not affected. (Corrected on 2026-12-30: it asks per program and does not judge by signature, see `HANDOFF.md`.)
  - Tests must use loopback fakes.
  - Check live Google or Claude endpoints only with `curl.exe`, and never with real tokens.
  - `cargo` can download new crates (seen on 2026-12-30). Still prefer crate versions already in `Cargo.lock`, and try `cargo check --offline`.
- **PowerShell 5.1**
  - There is no `&&` / `||`; use `; if ($LASTEXITCODE -ne 0) { ... }` instead.
  - Arguments to native commands that contain `"` get mangled, so pass JSON bodies through a file (`curl.exe --data-binary "@file"`).
  - Write multi-line commit messages to a file and commit with `git commit -F <file>`.
  - `Select-Object -First` on a native command's output can end with exit code 255 even when the output is fine.
- **Gradle** works with `--offline`, because the dependencies are cached.
- **No Gemini CLI login on this PC**: `%USERPROFILE%\.gemini\oauth_creds.json` does not exist. The Gemini CLI path can only be tested with fixtures and temporary home folders.
- **Antigravity is installed and usually running on this PC**, so the T7.3 live check is possible with the user's OK.
- **The Android release APK is signed with the local debug key** (`app/build.gradle.kts`: `signingConfig = signingConfigs.getByName("debug")`). A build from another PC has a different signature and cannot update an installed app. A real release keystore is outside Phase 7; raise it with the user if distribution needs one.

## 5. Antigravity local API (verified 2026-12-07, `lsVersion` 2.38.0)
This is an undocumented internal interface. Parse defensively, and fail with a clear message.

### 5.1 Discovery
- Agent process: `%USERPROFILE%\.gemini\bin\agy.exe` (signed), started as `agy.exe --hub --hub-port=<n>`.
- Connection files: `%USERPROFILE%\.gemini\antigravity\daemon\hub_<httpPort>.json`, with keys `pid`, `httpPort`, `httpsPort`, `lsVersion` and `csrfToken` (36 characters).
- Every agent start writes a new file, and old files are never deleted (100+ on this PC).
  - Use only files whose `pid` is a running `agy.exe`.
  - Two live hubs were seen at once. Take the newest live one (by file modified time) and fall back to the next if it fails.
- Process check: `windows-sys` (`OpenProcess` + `QueryFullProcessImageNameW`) is the natural choice, and several `windows-sys` versions are already in `Cargo.lock`. Don't spawn `tasklist` from the GUI app.

### 5.2 Request
```http
POST https://127.0.0.1:<httpsPort>/exa.language_server_pb.LanguageServerService/GetUserStatus
Content-Type: application/json
Connect-Protocol-Version: 1
X-Codeium-Csrf-Token: <csrfToken>

{"metadata":{"ideName":"antigravity","extensionName":"antigravity","locale":"en"}}
```
- Without the token the agent answers `401 {"code":"unauthenticated","message":"unauthenticated: missing CSRF token"}`.
- The certificate is self-signed.
- Not checked yet: whether the plain-HTTP `httpPort` serves the same method. If it does, prefer it and drop the TLS bypass (T7.3).

### 5.3 Response fields
- Plan label: `userStatus.userTier.description` (e.g. `Google AI Pro`) and `userStatus.planStatus.planInfo.planName` (e.g. `Pro`).
- Quotas: `userStatus.cascadeModelConfigData.clientModelConfigs[]` → `label`, `quotaInfo.remainingFraction` (0–1), `quotaInfo.resetTime` (RFC 3339 UTC).
- Present but not analyzed yet: `cascadeModelConfigData.groupedModels`, `clientModelSorts` and `defaultOverrideModelConfig`.
- Sensitive: `name`, `email` and `profilePictureUrl` (§2).
- Shape observed on 2026-12-07: 20 entries in two pools.

  | Pool | Labels | `remainingFraction` | `resetTime` |
  |---|---|---|---|
  | Gemini | `Gemini 4 Neon (Low/Medium/High/XHigh)`, `Gemini 4 Carbon (Low/Medium/High)`, `Gemini 4 Hydrogen (Low/Medium/High/XHigh)`, `Orchestrator (Neon/Carbon/Argon)` | `0.3254452` for all | `2026-12-07T08:53:40Z` for all |
  | Claude (not shown, decision 4) | `Claude Opus 5.5 (Low/Medium/High)`, `Claude Sonnet 5.5 (Low/Medium/High)` | `1` for all | `2026-12-07T12:33:51Z` for all |

  Show one bar per pool, and hide pools that contain no `Gemini` model. In T7.3, check whether `groupedModels` gives the grouping directly. If it doesn't, group entries with identical `remainingFraction` + `resetTime`.
- When `remainingFraction` is missing but `resetTime` is present, the pool should count as 0% left. This is the Proto3 rule of `PROVIDER_SPECS.md` §2.2 item 3; confirm it in T7.3.
- **Cycle length** is not in the response.
  - Hint: the unused Claude pool's `resetTime` moved later between two readings on the same day (`11:56:10Z` → `12:33:51Z`). The second reading was taken about 4 h 55 min before its reset. That fits a 5-hour window that starts on first use.
  - Not confirmed yet. In T7.3, watch the Gemini pool's `resetTime` right after a reset, and record the result in `HANDOFF.md`.
  - Until then, show no Pace marker for Antigravity pools.

### 5.4 Live check (ask the user first)
Tested on 2026-12-07. The script reads the token from the hub file, but prints only quota fields: never the token, name or email.
```powershell
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$hub = $null
foreach ($f in (Get-ChildItem "$env:USERPROFILE\.gemini\antigravity\daemon\hub_*.json" | Sort-Object LastWriteTime -Descending)) {
  $h = Get-Content $f.FullName -Raw | ConvertFrom-Json
  $p = Get-Process -Id $h.pid -ErrorAction SilentlyContinue
  if ($p -and $p.ProcessName -eq 'agy') { $hub = $h; break }
}
if (-not $hub) { 'Antigravity is not running'; return }
$bodyFile = Join-Path $env:TEMP 'agy-status-body.json'
'{"metadata":{"ideName":"antigravity","extensionName":"antigravity","locale":"en"}}' | Set-Content -Encoding ascii -NoNewline $bodyFile
$raw = curl.exe -sk -X POST "https://127.0.0.1:$($hub.httpsPort)/exa.language_server_pb.LanguageServerService/GetUserStatus" -H "Content-Type: application/json" -H "Connect-Protocol-Version: 1" -H "X-Codeium-Csrf-Token: $($hub.csrfToken)" --data-binary "@$bodyFile"
Remove-Item $bodyFile
"lsVersion=$($hub.lsVersion)"
(($raw -join "`n") | ConvertFrom-Json).userStatus.cascadeModelConfigData.clientModelConfigs |
  Select-Object label, @{n='remainingFraction';e={$_.quotaInfo.remainingFraction}}, @{n='resetTime';e={$_.quotaInfo.resetTime}} |
  Format-Table -AutoSize
```

## 6. Task briefs
Paths: Windows Rust lives under `apps/windows/src-tauri/src/`, the Windows UI under `apps/windows/src/`, and Android under `apps/android/app/src/{main,test}/java/com/usagepulse/android/`.

### T7.1: Specs and architecture docs (small, docs only)
- `shared/PROVIDER_SPECS.md`
  - §2.1: delete items 2–5 (Windows browser sign-in, Android sign-in, token refresh with a client secret, client credentials including the quoted client ID).
  - §2.1 item 1: rewrite it as read-only.
    - Re-read `oauth_creds.json` on every poll.
    - No vault copy and no refresh.
    - When the token has expired, keep the last snapshot and show "Gemini CLI를 실행하면 갱신됩니다".
  - Add an Antigravity local-source subsection, based on §5 above: discovery, request, fields, pooling, the Proto3 rule and the security rules.
  - Keep §2.2 (`loadCodeAssist`, `retrieveUserQuota`), because the Gemini CLI path still uses it. §4.2 (the Gemini CLI logs read by the token parser) is unaffected.
  - §3 backoff table: the `401/403` row assumes an OAuth refresh. Define the Gemini CLI read-only case and the "Antigravity not running" case.
- `shared/UI_DATA_SPEC.md`
  - §1.1: Gemini is Windows-only.
    - Its auth methods are `"antigravity_local"` and `"cli_oauth"` (read-only).
    - `"oauth_pkce"` is legacy: still read, never created.
  - Settle and document two open points. My suggestions:
    - **Unknown cycle**: allow `cycleDurationSeconds: null` in `QuotaWindow` (§1.3), hide the Pace marker when it is null, and decide which `windowKind` such a window carries. Mirror this in the TS, Rust and Kotlin core (parity).
    - **Source not running** (Antigravity closed, or the Gemini CLI token expired):
      - Keep the last snapshot with `isStale: true` and an `errorMessage` (§1.4).
      - The account stays `active`, never `auth_expired`.
      - No exponential backoff: the local check is cheap, so keep the normal polling interval.
- `AGENTS.md`
  - §2 item 3: rewrite the Gemini shared-core bullet (Antigravity + `retrieveUserQuota`). Remove the Gemini Custom Tabs sign-in and the Dual icons mode from the Android extensions.
  - §3: update the tree comments for `auth.rs` and Android `data/` / `auth/`, and add `docs/`.
  - §4 item 3: update the 401/403 refresh rule.
- Done when:
  - The three docs match the decisions and the design.
  - No Android Gemini sign-in or client-secret text remains.
  - `git grep -n -E "GOCSPX-|apps\.googleusercontent\.com" -- shared AGENTS.md` prints nothing.

### T7.2: Android Claude-only (medium)
- **Delete**
  - `auth/GeminiAppAuthManager.kt`, `auth/GoogleOAuthLoopback.kt`, `auth/GoogleTokenClient.kt`, `data/GeminiQuotaClient.kt`.
  - Tests: `auth/GeminiAppAuthManagerTest.kt`, `auth/GoogleOAuthLoopbackTest.kt`, `auth/GoogleTokenClientTest.kt`, `data/GeminiTokenRefreshTest.kt`. After that, `testutil/FakeHttp.kt` is unused unless you reuse it.
- **Edit**
  - `MainActivity.kt`: remove `launchGeminiLogin` and `CustomTabsIntent`. Then remove the `androidx.browser:browser` dependency from `app/build.gradle.kts`; `MainActivity.kt` is its only user.
  - `ui/dashboard/UsagePulseViewModel.kt`: remove `beginGeminiLogin`, `onGeminiBrowserUnavailable`, `cancelPendingGeminiLogin`, and the Gemini part of `onCleared`.
  - `ui/dashboard/UsagePulseDashboardScreen.kt`: remove the Gemini sign-in button and text, and the Dual-mode option.
  - `data/QuotaRepository.kt`: remove the Gemini client and the `ProviderType.GEMINI` fetch branch.
  - `data/SecureAccountStore.kt`: remove `StoredCredential.GeminiPkceCredential`.
  - `service/QuotaForegroundService.kt`: remove the Dual mode (`providerFilter`, `NOTIFICATION_ID_DUAL_GEMINI`, `GROUP_SLOT_GEMINI`).
  - `widget/DetailedQuotaWidget.kt`: remove its Gemini reference.
  - Tests `data/QuotaParsingAndBackoffTest.kt` (Gemini cases) and `data/SecureAccountStoreTest.kt` (Gemini credential cases): replace those cases with legacy-compatibility tests.
- **Legacy-data trap** (verified in code):
  - `SecureAccountStore.loadAccountsFromDisk()` returns an empty list on any decode error.
  - `SecureAccountStore.loadSettingsFromDisk()` falls back to the default settings on any decode error.
  - The store's `Json` sets `ignoreUnknownKeys` and `encodeDefaults`, but not `coerceInputValues`.
  - So removing `ProviderType.GEMINI`, `AuthMethod.OAUTH_PKCE` or `StatusBarHeaderMode.DUAL_CLAUDE_GEMINI` would silently wipe every account (Claude included) or reset every setting. Keep these values, mark them deprecated, and treat Dual as Single Peak.
- **One-time purge at startup**
  - Remove Gemini accounts, their credentials and their snapshots. Delete credentials by account ID, without decoding the `gemini_pkce` blobs.
  - Rewrite a saved Dual setting to Single Peak.
- Done when:
  - `apps/android` has no Gemini sign-in or quota code, and no Gemini UI.
  - Tests prove that a saved Dual setting loads as Single Peak.
  - Tests prove that a mixed account list keeps the Claude accounts and purges the Gemini ones.

### T7.3: Windows Antigravity provider (medium)
- Add `providers/antigravity.rs` and register it in `providers/mod.rs`. It contains:
  - **Live hub lookup**: scan `hub_*.json`, keep live `agy.exe` pids, newest first.
  - **HTTP client**: a dedicated `reqwest::Client` with `danger_accept_invalid_certs(true)` (only here), `.no_proxy()` and a short timeout. It calls `GetUserStatus` and nothing else.
  - **Parser**: plan label, Gemini pools only, the Proto3 rule, no Pace while the cycle is unknown.
- Errors:
  - No live hub, or connection refused: a distinct "source not running" error, never `AuthExpired`.
  - `401`: re-read the hub file on the next poll.
  - Unexpected response shape: a parse error that names `lsVersion`.
- Anything that holds the token gets a hand-written `Debug` implementation (follow `AccountCredentials` in `vault.rs`).
- Tests go in an inline `#[cfg(test)]` module, as in the other modules; `tempfile` is already a dev-dependency. Cover:
  - live-hub selection, using temporary folders;
  - parsing a redacted fixture shaped like §5.3;
  - pool filtering and the Proto3 rule;
  - that the token never appears in `Debug` output or error text.
- Live check: with the user's OK, run §5.4 or an `#[ignore]` test.
- Record in `HANDOFF.md`: the `httpPort` result, the grouping rule, and the cycle observation.

### T7.4: Windows integration (medium)
- Auth method:
  - `models.rs` `AuthMethod`: add `AntigravityLocal` (`antigravity_local`).
  - `types/models.ts` `AuthMethod`: add `"antigravity_local"`.
- `lib.rs`: add commands to detect Antigravity (installed, running) and to connect it.
  - Connecting creates a single Gemini account with no vault entry.
  - Later responses update its plan label and email.
- `providers/scheduler.rs`: `poll_account` loads vault credentials for **every** account and marks the account `AuthExpired` when none exist (around lines 89–101).
  - Branch on `auth_method` before that lookup.
  - Map "source not running" to the T7.1 rule.
- UI:
  - `services/tauriBridge.ts` and `hooks/useUsagePulseState.ts`: detection state and calls.
  - `components/AccountManagerModal.tsx`: an "Antigravity 사용량 연결" button.
  - Dashboard, floating widget and tray: the pool label, no Pace for an unknown cycle, and the "Antigravity를 실행하면 갱신됩니다" notice.
- Manual check with `pnpm tauri dev`:
  1. Connect Antigravity: Gemini usage appears.
  2. Quit Antigravity: the last value and the notice stay on screen.
- On this PC a new dev build cannot reach the internet until the user allows it in the `S1 VP` window, so Claude polling fails in dev runs. Antigravity uses loopback and still works.

### T7.5: Windows: remove Google sign-in, make Gemini CLI read-only (medium)
- **Remove**
  - `auth.rs`: the client constants, `resolve_google_client_secret`, the token-form helpers, and `run_gemini_loopback_pkce_login` with its environment overrides. Also remove their tests, including the fake client IDs.
  - `lib.rs`: the `start_gemini_pkce_login` command and its `invoke_handler` entry.
  - `providers/gemini.rs`: `refresh_google_access_token`, the refresh and vault write-back paths, and the tests that assert the secret.
  - UI:
    - `startGeminiPkceLogin` in `tauriBridge.ts`.
    - The "Gemini 브라우저 OAuth PKCE 로그인" button and its inputs in `AccountManagerModal.tsx`.
    - `geminiHasRefreshToken`, if it becomes unused.
- **Change**
  - `import_gemini_cli_from_home` / `import_gemini_cli_account`: create the account without copying tokens into the vault.
  - `fetch_gemini_quota`: read `%USERPROFILE%\.gemini\oauth_creds.json` on every poll. The scheduler therefore needs the same branch before the vault lookup as in T7.4.
  - An expired token shows the T7.1 stale notice.
  - Existing `cli_oauth` Gemini accounts switch to the file on their first poll, and their vault copy is deleted.
- **Legacy**
  - Keep `AccountCredentials::GeminiOauth` decodable, including its `client_id` / `client_secret` fields.
  - Old `oauth_pkce` accounts follow D4. Without token refresh they expire within about an hour.
- Done when:
  - `git grep -n -E "GOCSPX-|apps\.googleusercontent\.com" -- apps shared` shows no real client values.
  - Gemini CLI accounts poll from the file only.

### T7.6: Wrap-up (small)
- `README.md` (Korean):
  - Android is Claude-only. Windows reads Gemini through Antigravity or Gemini CLI; add the connection steps.
  - Remove the client-secret explanation and the `USAGEPULSE_GOOGLE_*` overrides.
  - Note that Antigravity or Gemini CLI must run for Gemini values to refresh, and that the internal API can break.
- Set the version per D3 (default 0.2.0) in:
  - `apps/windows/package.json`
  - `apps/windows/src-tauri/Cargo.toml` (then `Cargo.lock`)
  - `apps/windows/src-tauri/tauri.conf.json`
  - `apps/android/app/build.gradle.kts` (`versionName`, and `versionCode = 2`)
- Run the full verification and the release builds (§7).
- Copy the outputs into `releases/`. It is gitignored; never commit binaries.

  | Build output | Copy to `releases/` as |
  |---|---|
  | `apps/windows/src-tauri/target/release/bundle/nsis/UsagePulse_<ver>_x64-setup.exe` | `UsagePulse_Windows_Setup_v<ver>_x64.exe` |
  | `apps/windows/src-tauri/target/release/usagepulse-windows.exe` | `UsagePulse_Windows_Portable_v<ver>.exe` |
  | `apps/android/app/build/outputs/apk/release/app-release.apk` | `UsagePulse_Android_Release_v<ver>.apk` |
  | `apps/android/app/build/outputs/apk/debug/app-debug.apk` | `UsagePulse_Android_Debug_v<ver>.apk` |

- Update "Packaged Distributables" in `HANDOFF.md`.

## 7. Verification commands
Run each line from the repository root.
```powershell
# Windows UI
Set-Location apps/windows; pnpm typecheck; pnpm test
# Windows Rust
Set-Location apps/windows/src-tauri; cargo check; cargo test
# Android
Set-Location apps/android; .\gradlew.bat --offline testDebugUnitTest compileDebugKotlin assembleDebug
# Release builds (T7.6)
Set-Location apps/windows; pnpm tauri build --bundles nsis
Set-Location apps/android; .\gradlew.bat assembleRelease assembleDebug
# Secret check (T7.5, T7.6)
git grep -n -E "GOCSPX-|apps\.googleusercontent\.com" -- apps shared
```

## 8. Open points
| Owner | Question | When |
|---|---|---|
| User | Approve the plan; any D1–D4 overrides | Before `T7.1` |
| `T7.1` | How to represent an unknown cycle; status and backoff for "source not running" | Specs |
| `T7.3` | Does `httpPort` work? Does `groupedModels` give the grouping? Is `remainingFraction` omitted at 0? What is the cycle length (5-hour hint)? | Provider module |
