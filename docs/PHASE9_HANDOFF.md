# Phase 9 Handoff Brief: Local Token Analytics Fix & Antigravity Weekly Quota

> **For**: the next relay agent (Gemini 4 Carbon / Gemini 4 Neon / Claude Opus 5.5).
> **Written**: 2026-12-08 by Claude Opus 5.5. **Status**: **APPROVED & READY** — investigation finished, no Phase 9 code written yet. The user ended the Claude session after asking for this brief.
> **Related**: [`TASKS.md`](../TASKS.md) Phase 9 · [`HANDOFF.md`](../HANDOFF.md) · [`shared/PROVIDER_SPECS.md`](../shared/PROVIDER_SPECS.md) (Gemini Source A, §4.2) · [`shared/UI_DATA_SPEC.md`](../shared/UI_DATA_SPEC.md) §1.3.

---

## 0. Start Here
1. Run the startup checklist (`AGENTS.md` §1.1, `CLAUDE.md` / `GEMINI.md`): `AGENTS.md` → `shared/UI_DATA_SPEC.md` → `shared/PROVIDER_SPECS.md` → `TASKS.md` → `HANDOFF.md` → `git status; git log -n 5 --oneline`.
2. Work `T9.1` → `T9.2` → `T9.3` → `T9.4` strictly in order. One atomic commit per task, then `git push origin main`.
3. Rules that matter in this phase:
   - **Security**: never print, store, or commit the Antigravity `csrfToken`, Claude `sessionKey`, or OAuth tokens. Redact `email`, `name`, and `profilePictureUrl` in logs and fixtures.
   - **Antigravity RPC boundary**: until `T9.3` lands, the app calls **only** `GetUserStatus`. `T9.2` is the single approved manual exception (one read-only call). **Never call `ClaimBankedQuotaReset`**: it consumes a banked quota reset (state-changing).
   - **Release-only packaging + Release Cleanup Rule** (`AGENTS.md` §5): build only the 3 Release artifacts. After they are copied and verified, delete older-version files from `releases/` and report which files were removed.
4. Workstation: the `S1 VP` firewall blocks internet access of programs that the user has not allowed yet but **not loopback** (corrected on 2026-12-30). Use `--offline` with `cargo` and `.\gradlew.bat`, and loopback fakes in tests. Use PowerShell 5.1 syntax (`;` and `$LASTEXITCODE`, not `&&`).

---

## 1. User Decisions (2026-12-08)
| # | Decision | Task |
| :--- | :--- | :--- |
| 1 | Fix the Windows dashboard panel `PC 로컬 토큰 상세 집계 & AI API 환산 가치`, which shows nothing. | `T9.1` |
| 2 | Antigravity shows no weekly limit while Claude shows `7d`: investigate and add it to Phase 9. | `T9.2`, `T9.3` |
| 3 | The one-time read-only `RetrieveUserQuotaSummary` probe belongs in Phase 9. It was **not** run during the investigation session. | `T9.2` |
| 4 | Accepted scope: if the probe confirms a weekly Gemini bucket, the app may also call `RetrieveUserQuotaSummary` (read-only) and show the 5 h and weekly windows. Also show the 5 h cycle with its Pace Marker. | `T9.3` |
| 5 | Release `0.2.2` as Release-only artifacts and delete the older release files (Release Cleanup Rule). | `T9.4` |

---

## 2. Issue A — Local Token Panel Is Empty (`T9.1`)

### Symptom
`TokenAnalyticsPanel` shows zeros and `아직 감지된 로컬 Claude Code / Gemini CLI 토큰 로그가 없습니다.` (`apps/windows/src/components/TokenAnalyticsPanel.tsx:273`), even though Claude Code logs exist.

### Evidence (this workstation, 2026-12-08)
- `%APPDATA%\com.usagepulse.desktop\token_index.json` (2,113,506 bytes, last modified **2026-12-07 13:39 KST**) is **invalid JSON**: `Expecting property name ... line 1356 column 32 (char 45056)`. At byte 45056 (`0xB000`, page-aligned), `"provider": "claude",` is immediately followed by `,` and `"outputTokens": ...`. The `modelId` / `inputTokens` span is missing, which means two writes were spliced together.
- Claude Code logs kept growing (`~/.claude/projects/**/*.jsonl`: 112 files, 208 MB, newest 2026-12-08 09:52), but the index never changed. Every scan since 2026-12-07 13:39 has failed.
- 13:39 is three minutes after commit `6c63c8a`, the first release build that ran both the dashboard and floating-widget windows.
- A scan against a **clean** temp cache works (temporary ignored test, real home directory, release build): first scan 2.97 s, second scan 1.41 s. Today 8,796,373, 7d 188,556,437, 30d 686,692,102 tokens. Models: `claude-fable-5-2`, `claude-haiku-4-5-20251001`, `claude-haiku-5-5`, `claude-opus-5-5`. The parser logic is fine; the corrupt cache is what blocks the panel.
- Gemini: this PC has **no `~/.gemini/tmp`** (no Gemini CLI chats). `~/.gemini` is 6.7 GB with 15,644 files, mostly Antigravity-owned: `antigravity-browser-profile` 4.4 GB, `antigravity` 1.4 GB, `antigravity-ide` 629 MB. The scan parses 941 Antigravity `brain/**/.system_generated/logs/*.jsonl` files (about 190 MB) as "Gemini OTel" and finds **0 turns**. After the fix, Gemini local tokens will correctly stay `0` on this PC.

### Root cause
1. **Concurrent scans**: `tauri.conf.json` creates two webviews (`dashboard`, `widget`). Both render `App` → `useUsagePulseState`, which calls `fetchLocalTokenAnalytics()` at these points:
   - on mount (`apps/windows/src/hooks/useUsagePulseState.ts:53`)
   - every 45 s (`:80`)
   - on `usagepulse://settings-updated` (`:112-115`)
   - on refresh-all (`:148`)

   `get_local_token_analytics` (`src-tauri/src/lib.rs:78`) runs `scan_and_aggregate_local_tokens` (`src-tauri/src/tokens/parser.rs:462`) in `spawn_blocking` **without any lock**.
2. **Shared temp path**: `write_json_atomic` (`src-tauri/src/storage.rs:147`) always writes to `<file>.json.tmp` (`:154`) and then renames it. On Windows, Rust std opens files with read/write/delete sharing. Two concurrent `File::create` + `write_all` calls interleave in the same temp file, and the spliced result is renamed into place. `HashMap` key order differs per thread, so any splice produces invalid JSON. Writes to accounts, snapshots, and settings are safe because they run under the `AppStorage` mutex; the token index does not.
3. **No self-heal**: `read_json_or_default` (`storage.rs:133`, called at `parser.rs:468`) returns the parse error. The command fails before scanning, so the file is never rewritten.
4. **Silent UI**: the hook swallows the error (`.catch(() => null)`), so the panel shows the "no logs" empty state.

### Required fix
1. **Serialize scans process-wide**: for example, add an `AppServices.token_scan_lock` and hold it for the whole scan. Recommended: if a scan finished less than about 5 s ago, return that cached `LocalTokenAnalytics`, so the two windows share one scan.
2. **Unique temp file per write** in `write_json_atomic`: for example `<file>.<pid>-<monotonic counter>.tmp`. Remove the temp file on error and keep the rename-into-place step.
3. **Self-heal the token cache only** (accounts and settings must still fail loudly). If `token_index.json` fails to parse:
   - rename it to `token_index.json.corrupt`, overwriting any older copy
   - log a non-sensitive warning
   - continue with `TokenScanIndex::default()`
4. **Prune Antigravity-owned directories** from the Gemini walk (`parser.rs:491-493`, `WalkDir::filter_entry`). Skip `~/.gemini/antigravity*` (`antigravity`, `antigravity-ide`, `antigravity-cli`, `antigravity-browser-profile`, `antigravity-backup`) and `~/.gemini/bin`. Update `shared/PROVIDER_SPECS.md` §4.2 item 2 (`%USERPROFILE%\.gemini\**\*.jsonl`) to document the exclusion.
5. **UI**: keep the last good analytics. When the command fails, show a short error line in `TokenAnalyticsPanel` (e.g. `로컬 토큰 집계 실패: <message>`) instead of the empty-state text.
6. **Tests**:
   - Rust (a): N threads scanning the same cache dir concurrently. The index must parse afterwards, and totals must equal the single-thread result.
   - Rust (b): a synthetic spliced or corrupt index. The scan must succeed, `token_index.json.corrupt` must exist, and totals must be correct.
   - Rust (c): a `.jsonl` file under `~/.gemini/antigravity/brain/...` is not scanned or indexed, while `~/.gemini/tmp/**/chats/*.json` still is.
   - Rust (d): concurrent `write_json_atomic` calls leave valid JSON.
   - Vitest: the error line renders.
7. **Real-machine check**: leave the corrupt `%APPDATA%\com.usagepulse.desktop\token_index.json` in place; it is the live repro, so do not delete it by hand. Launch the new build and expect all of the following:
   - `token_index.json.corrupt` exists
   - `token_index.json` is rebuilt (fresh mtime)
   - Today, 7d, and 30d are non-zero (Claude only)

---

## 3. Issue B — Antigravity Shows No Weekly Limit (`T9.2`, `T9.3`)

### Symptom
The Claude account shows `5h` and `7d` bars. The Antigravity account shows a single `Gemini 통합 한도` bar with an unknown cycle (no Pace Marker) and no weekly bar.

### Evidence from `GetUserStatus`
Live response, `lsVersion` 2.38.0, `userTier.id = g1-pro-tier` (Google AI Pro), captured 2026-12-08T01:03Z:
- `cascadeModelConfigData.clientModelConfigs[]` has 20 entries. Every `quotaInfo` contains **only** `remainingFraction` and `resetTime`. **No weekly or second window field exists anywhere in the response.**
- Gemini pool (14 labels: Gemini 4 Neon/Carbon/Hydrogen × thinking levels, plus `Orchestrator (Neon|Carbon|Argon)`): `remainingFraction 0.7377466`, `resetTime 2026-12-08T03:52:33Z` (2.83 h ahead).
- Claude pool (6 labels, hidden by design): `remainingFraction 1`, `resetTime 2026-12-08T06:01:19Z` (4.97 h ahead).
- Other quota-like fields are credits, not limits:
  - `planStatus.planInfo.monthlyPromptCredits 50000`, `monthlyFlowCredits 150000`
  - `planStatus.availablePromptCredits 500`, `availableFlowCredits 100`
  - `userTier.availableCredits[{creditType: GOOGLE_ONE_AI, minimumCreditAmountForUsage: "50"}]`
- **Conclusion**: the app cannot show a weekly limit because `GetUserStatus` does not carry one.

### Cycle evidence (5 h)
An unused pool reports `resetTime ≈ now + 5 h`, because the rolling window starts on first use:
- 2026-12-07T23:28Z → 04:25:32Z (4 h 57 m)
- 2026-12-08T01:03Z → 06:01:19Z (4 h 58 m)

The active Gemini pool's reset (03:52:33Z) is also within 5 h. For this plan, `GetUserStatus` pools are 5-hour windows.

### The richer RPC: `RetrieveUserQuotaSummary`
The method is defined in the embedded proto descriptors of `%USERPROFILE%\.gemini\bin\agy.exe` (2.38.0). The Antigravity IDE quota UI uses it (`%LOCALAPPDATA%\Programs\Antigravity IDE\resources\app\out\jetskiAgent\main.js`):
- The IDE calls `cloudCodeService.retrieveUserQuotaSummary(undefined, forceRefresh)`.
- It renders every `response.groups[].buckets[]` with:
  - `Math.round(remainingFraction*100)%`
  - `description` as the refresh text
  - `Resets in Xd Yh` computed from `resetTime`

Path: `POST /exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary` (same headers as `GetUserStatus`).

```text
exa.language_server_pb.RetrieveUserQuotaSummaryRequest {
  request: google.internal.cloud.code.v1internal.RetrieveUserQuotaSummaryRequest { project: string }  // the IDE leaves this empty
  forceRefresh: bool                                                                                   // keep false / omitted
}
exa.language_server_pb.RetrieveUserQuotaSummaryResponse {
  response: google.internal.cloud.code.v1internal.RetrieveUserQuotaSummaryResponse {
    buckets: QuotaSummaryBucket[]
    groups: QuotaSummaryGroup[]             // { displayName, description, buckets: QuotaSummaryBucket[] }
    description: string
    modelAvailabilities: map<string, { state: ModelAvailabilityState, explanation: string }>
    bankedResets: QuotaSummaryBankedReset[] // { resetId, displayLabel, expireTime, claimable, ineligibleReason, remainingCount, bucketIds[] }
  }
  overageInfo: { enabled: bool }
  fromBusinessAiCode: bool
}
QuotaSummaryBucket {
  bucketId, displayName, description: string
  window: string                                      // refresh-window label; values NOT yet observed
  remainingFraction: double | remainingAmount: int64  // oneof "remaining"
  disabled: bool
  resetTime: google.protobuf.Timestamp (RFC 3339 in JSON)
}
```
> **DANGER**: the same service also exposes `ClaimBankedQuotaReset` (`{ resetId, requestId }`), which **consumes** a banked quota reset. Never call it. Never call any method other than `GetUserStatus` and `RetrieveUserQuotaSummary`.

---

## 4. Task Briefs

### T9.1: Local token analytics — concurrency, self-heal, scan scope, error state
- **Files**:
  - `apps/windows/src-tauri/src/storage.rs` (`write_json_atomic`)
  - `src-tauri/src/tokens/parser.rs` (index load and self-heal, Gemini walk pruning)
  - `src-tauri/src/lib.rs` (`get_local_token_analytics` lock and short result cache, `AppServices`)
  - `src/hooks/useUsagePulseState.ts` (keep an error message instead of swallowing it)
  - `src/components/TokenAnalyticsPanel.tsx` (error line) and its tests
  - `shared/PROVIDER_SPECS.md` §4.2
- **Do**: everything in §2 "Required fix", including the tests.
- **Verify**:
  ```powershell
  Set-Location apps/windows; pnpm typecheck; pnpm test; cargo test --offline --manifest-path src-tauri/Cargo.toml
  ```
  Then run the real-machine check (§2 item 7). Record the result in `HANDOFF.md`.

### T9.2: One read-only `RetrieveUserQuotaSummary` probe (user-approved)
- Run it **once**. Re-run only if the first attempt never reached the agent (for example, no live hub). Antigravity must be running.
- Use the script below from a scratch or temp directory. **Do not commit it** and do not paste any token anywhere. The script:
  - checks that the hub `pid` is a live `agy.exe`
  - sends the CSRF token only as a header and never prints it
  - writes a redacted copy of the response
- Record the result in `shared/PROVIDER_SPECS.md`, in a new subsection under Gemini Source A:
  - observed groups and buckets: `displayName`, `window`, `remainingFraction`, `resetTime` hours ahead, `disabled`
  - the `bankedResets` count and `claimable` flags (no IDs)
  - `lsVersion` and the plan
- Add a **synthetic** fixture (placeholders, no real IDs or emails) for the `T9.3` tests.
- **Gate** (report the outcome to the user in either case):
  - **A weekly Gemini bucket exists** (`window` mentions week/7d, or `resetTime` is more than 24 h ahead) → `T9.3` full scope.
  - **No weekly bucket** → tell the user that Antigravity (Google AI Pro) exposes no weekly limit, and implement only the 5 h cycle part of `T9.3` (no new RPC in the app).
  - **Error** (`unimplemented`, `invalid_argument` about `project`, `401`, …) → record it, report to the user, and do not try other RPCs (no `LoadCodeAssist`, etc.).
- **Commit**: `docs(spec): T9.2 완료 - Antigravity RetrieveUserQuotaSummary 조회 결과 기록` (commit messages are in Korean: Commit Message Language Rule, `AGENTS.md` §5).

```powershell
# PowerShell: pass live agy.exe PIDs to the probe
$agyPids = (Get-Process agy -ErrorAction SilentlyContinue).Id
python -I probe_quota_summary.py $agyPids
```

```python
"""probe_quota_summary.py - ONE read-only Antigravity RetrieveUserQuotaSummary call (Phase 9 / T9.2).
Never prints or stores the CSRF token. Never calls any other RPC (especially never ClaimBankedQuotaReset).
"""
import glob, json, os, re, sys, urllib.error, urllib.request
from datetime import datetime, timezone

PATH = "/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary"
live_pids = {int(p) for p in sys.argv[1:]}
home = os.environ["USERPROFILE"]
hubs = []
for hub_path in glob.glob(os.path.join(home, ".gemini", "antigravity", "daemon", "hub_*.json")):
    try:
        with open(hub_path, encoding="utf-8") as fh:
            hub = json.load(fh)
    except Exception:
        continue
    if hub.get("pid") in live_pids:
        hubs.append((os.path.getmtime(hub_path), hub))
if not hubs:
    sys.exit("no live agy.exe hub - start Antigravity first")
hub = max(hubs, key=lambda h: h[0])[1]
csrf = hub.get("csrfToken") or ""

request = urllib.request.Request(
    f"http://127.0.0.1:{hub['httpPort']}{PATH}",
    data=b"{}",  # same as the IDE: empty request, never forceRefresh
    method="POST",
    headers={"Content-Type": "application/json", "Connect-Protocol-Version": "1", "X-Codeium-Csrf-Token": csrf},
)
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
try:
    raw = opener.open(request, timeout=15).read()
except urllib.error.HTTPError as err:
    text = err.read().decode("utf-8", "replace")
    if csrf:
        text = text.replace(csrf, "[REDACTED]")
    sys.exit(f"HTTP {err.code}: {text[:300]}")
except Exception as err:  # noqa: BLE001
    sys.exit(f"request failed: {type(err).__name__}")

doc = json.loads(raw)
EMAIL = re.compile(r"[^@\s\"']+@[^@\s\"']+\.[a-z]{2,}", re.I)

def redact(node, key=""):
    k = key.lower()
    if isinstance(node, dict):
        return {kk: redact(v, kk) for kk, v in node.items()}
    if isinstance(node, list):
        return [redact(v, key) for v in node]
    if isinstance(node, str):
        if k in {"email", "name", "project", "resetid", "bucketid"} or "token" in k or k.endswith("url"):
            return f"<redacted:{k}>"
        return EMAIL.sub("<redacted-email>", node)
    return node

def hours_ahead(ts):
    if not ts:
        return None
    ts = re.sub(r"(\.\d{6})\d+", r"\1", ts.replace("Z", "+00:00"))
    return round((datetime.fromisoformat(ts) - datetime.now(timezone.utc)).total_seconds() / 3600, 2)

out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "quota_summary_redacted.json")
with open(out, "w", encoding="utf-8") as fh:
    json.dump(redact(doc), fh, ensure_ascii=False, indent=2)

resp = doc.get("response") or {}
print("lsVersion:", hub.get("lsVersion"), "| overageInfo:", doc.get("overageInfo"), "| fromBusinessAiCode:", doc.get("fromBusinessAiCode"))
def show(b, prefix):
    rem = b.get("remainingFraction", b.get("remainingAmount"))
    print(f"{prefix}{b.get('displayName')!r} window={b.get('window')!r} remaining={rem} disabled={b.get('disabled', False)} "
          f"reset={b.get('resetTime')} ({hours_ahead(b.get('resetTime'))}h ahead) desc={b.get('description')!r}")
for g in resp.get("groups", []):
    print(f"group {g.get('displayName')!r} desc={g.get('description')!r}")
    for b in g.get("buckets", []):
        show(b, "  - ")
for b in resp.get("buckets", []):
    show(b, "top-level - ")
print("bankedResets:", [{k: r.get(k) for k in ("displayLabel", "claimable", "remainingCount", "expireTime")} for r in resp.get("bankedResets", [])])
print("redacted copy:", out)
```

### T9.3: Windows Antigravity 5 h / weekly windows
- **RPC allowlist in code**:
  - Add `RETRIEVE_USER_QUOTA_SUMMARY_PATH` next to `GET_USER_STATUS_PATH` (`src-tauri/src/providers/antigravity.rs:14`).
  - Route every loopback request through one helper that only accepts these two paths.
  - Test with the existing fake loopback server that only allowed paths are ever requested.
- **Per poll**:
  1. Call `GetUserStatus` (plan, email, pools).
  2. Then call `RetrieveUserQuotaSummary` with body `{}` (no `forceRefresh`).
  3. If the summary fails or has no Gemini group, fall back to the `GetUserStatus` pools.
  4. Source-not-running, stale, and 401 behavior stays unchanged.
- **Mapping**:
  - Use Gemini groups only. Confirm how to detect them from the `T9.2` data, and keep hiding Claude and other groups (Phase 7 decision 4).
  - Cycle per bucket: decide from the `window` label first. If the label is unclear, fall back to `resetTime - now`:
    - `≤ 5 h 5 m` → `rolling_5h` (18000)
    - `> 24 h` → `weekly_7d` (604800)
    - anything else → `unknown`
  - Apply the Proto3 rule (`remainingFraction` absent while `resetTime` is present → 100 % used).
  - Skip buckets with `disabled: true`, and skip `remainingAmount`-only buckets (no total to derive a percent).
- **IDs and labels**:
  - Stable `windowId`s: `antigravity_gemini_5h`, `antigravity_gemini_weekly`. Keep `antigravity_gemini_pool_<n>` for unknown cycles.
  - Labels: `Gemini 5h 한도` / `5h` and `Gemini 주간 한도` / `7d`.
- **`GetUserStatus` fallback**: replace the fixed `WindowKind::Unknown` / `cycle_duration_seconds: None` (`antigravity.rs:487-488`) with the same reset-delta inference. This enables the Pace Marker on 5 h pools and stays safe for plans with other cycles.
- **Specs and docs**:
  - `shared/PROVIDER_SPECS.md` Gemini Source A: items 3–4 (allowlist of exactly two methods, explicit `ClaimBankedQuotaReset` ban, mapping, cycle inference)
  - `shared/UI_DATA_SPEC.md` §1.3 (`unknown` example) and line 15 (`antigravity_local` description)
  - `AGENTS.md` §2 (lines that say `GetUserStatus` only)
- **Tests**:
  - synthetic summary fixture → 5 h and weekly windows, Claude group hidden
  - fallback when the summary RPC errors or returns `unimplemented`
  - cycle inference thresholds
  - allowlist
  - existing stale / not-running tests still pass
- **Verify**:
  ```powershell
  Set-Location apps/windows; pnpm typecheck; pnpm test; cargo test --offline --manifest-path src-tauri/Cargo.toml
  ```
  Then do a live check with Antigravity running: dashboard, floating widget, and tray show the new bars.

### T9.4: Version `0.2.2`, verification, Release-only packaging, old-release cleanup
- **Bump to `0.2.2`** in:
  - `apps/windows/package.json`
  - `apps/windows/src-tauri/Cargo.toml` and the `usagepulse-windows` entry in `Cargo.lock`
  - `apps/windows/src-tauri/tauri.conf.json`
  - `apps/android/app/build.gradle.kts` (`versionCode = 4`, `versionName = "0.2.2"`)

  Keep one monorepo version even though Android has no Phase 9 changes, so `releases/` always holds all 3 current artifacts.
- **README**: Antigravity `5h` / weekly display. Mention the local token panel fix if useful.
- **Verify and build**:
  ```powershell
  Set-Location apps/windows; pnpm typecheck; pnpm test; cargo test --offline --manifest-path src-tauri/Cargo.toml; pnpm tauri build --bundles nsis
  Set-Location apps/android; .\gradlew.bat --offline testDebugUnitTest assembleRelease
  ```
- **Package**: copy exactly 3 files into `releases/`:
  - `UsagePulse_Windows_Setup_v0.2.2_x64.exe` (from `src-tauri/target/release/bundle/nsis/UsagePulse_0.2.2_x64-setup.exe`)
  - `UsagePulse_Windows_Portable_v0.2.2.exe` (from `src-tauri/target/release/usagepulse-windows.exe`)
  - `UsagePulse_Android_Release_v0.2.2.apk` (from `app/build/outputs/apk/release/app-release.apk`)
- **Clean up**: once all 3 are confirmed present, delete the `releases/*_v0.2.1*` files (Release Cleanup Rule). Report the removed files in `HANDOFF.md` and to the user. Never build or copy a Debug APK.
