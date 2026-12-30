# shared/UI_DATA_SPEC.md — Common Core Data, Reset Formatting, Pace & Threshold Spec

This specification defines the **100% shared core contract** implemented identically in:
- **Windows**: `apps/windows/src/core/` (TypeScript) & `apps/windows/src-tauri/src/models.rs` (Rust)
- **Android**: `apps/android/app/src/main/java/com/usagepulse/android/core/` (Kotlin)

---

## 1. Canonical Domain Models

### 1.1 `ProviderType` & `AuthMethod`
- `ProviderType`: `"claude"` (Windows & Android) | `"gemini"` (Windows-only; enum retained on Android for legacy deserialization compatibility)
- `AuthMethod`:
  - Claude: `"web_session"` (preferred `claude.ai` cookie) | `"cli_oauth"` (read-only `~/.claude/.credentials.json` on Windows, no stored credential, never refreshed)
  - Gemini (Windows-only): `"antigravity_local"` (local Antigravity agent `GetUserStatus` + `RetrieveUserQuotaSummary`, no stored credential) | `"cli_oauth"` (read-only `~/.gemini/oauth_creds.json`, no stored credential)
  - Legacy (read-only backward compatibility, never created): `"oauth_pkce"`

### 1.2 `ProviderAccount`
Each connected account is strictly independent (`Personal`, `Work`, etc.):
```json
{
  "accountId": "uuid-v4",
  "provider": "claude",
  "alias": "Personal",
  "emailOrIdentifier": "user@example.com",
  "organizationId": "org-uuid-optional",
  "authMethod": "web_session",
  "planLabel": "Max 5x",
  "monthlySubscriptionUsd": 100.0,
  "enabled": true,
  "authStatus": "active",
  "createdAt": "2026-12-07T02:00:00Z",
  "lastSuccessAt": "2026-12-07T02:55:00Z",
  "backoffUntil": null
}
```
- `authStatus`: `"active"` | `"rate_limited"` | `"auth_expired"` | `"error"`
- Secret credentials (`sessionKey`, `accessToken`, `refreshToken`) are **NEVER** stored in `ProviderAccount` JSON; they are stored exclusively in Windows Credential Manager or Android Keystore indexed by `usagepulse:<provider>:<accountId>`.

### 1.3 `QuotaWindow` (Normalized Limit Entry)
Every quota bar on both Windows and Android renders from a normalized `QuotaWindow`:
```json
{
  "windowId": "five_hour",
  "label": "5h 세션 한도",
  "shortLabel": "5h",
  "windowKind": "rolling_5h",
  "cycleDurationSeconds": 18000,
  "usedPercent": 64.5,
  "remainingPercent": 35.5,
  "resetsAt": "2026-12-07T07:30:00Z",
  "modelTag": null,
  "extraCreditsUsedUsd": null,
  "extraCreditsLimitUsd": null
}
```
- `windowKind`:
  - `"rolling_5h"` (`cycleDurationSeconds = 18000`) — Claude 5-hour session window (or Gemini 5h bucket if applicable)
  - `"daily_24h"` (`cycleDurationSeconds = 86400`) — Gemini 24-hour rolling/daily quota window (default for Gemini CLI buckets whose remaining reset delta `<= 24h`)
  - `"weekly_7d"` (`cycleDurationSeconds = 604800`) — Claude `7d` all-models, `7d Opus`, `7d Sonnet` (or Gemini CLI buckets whose reset delta `> 24h`)
  - `"monthly_extra"` (`cycleDurationSeconds = 2592000`) — Claude Extra Usage monthly spend cap
  - `"unknown"` (`cycleDurationSeconds = null`) — Sources whose cycle length cannot be determined from window metadata or reset-delta inference (e.g., Antigravity buckets with unrecognized window labels and ambiguous reset deltas); Pace Marker is omitted when `cycleDurationSeconds` is `null` or `<= 0`
- `cycleDurationSeconds`: positive integer in seconds, or `null` when the cycle length is unknown (`windowKind = "unknown"`).
- **Percentage invariant**:
  - `usedPercent = clamp(rawUsedPercent, 0.0, 100.0)`
  - `remainingPercent = clamp(100.0 - usedPercent, 0.0, 100.0)`
  - Display rounding: integer (`Math.round(val)`) in compact badges/status bar icons, `0` or `1` decimal place (`64.5%` or `65%`) in detailed cards.

### 1.4 `AccountQuotaSnapshot`
```json
{
  "accountId": "uuid-v4",
  "provider": "claude",
  "fetchedAt": "2026-12-07T02:56:00Z",
  "windows": [],
  "peakUsedPercent": 64.5,
  "isStale": false,
  "errorMessage": null
}
```
- `peakUsedPercent`: maximum `usedPercent` across active primary/model windows (`rolling_5h`, `daily_24h`, `weekly_7d`, `unknown`) for this account, used for Tray / Android Status Bar summary icons and threshold alerts.
- **Source Not Running / Stale Local Source Rule** (Windows `antigravity_local` when Antigravity is closed, Windows Claude `cli_oauth` when `~/.claude/.credentials.json` is missing/expired/rejected, or Windows Gemini `cli_oauth` when `oauth_creds.json` is missing/expired/rejected):
  - Retain the last known `windows` and `peakUsedPercent` with `isStale = true` and a user-facing `errorMessage` (`"Antigravity를 실행하면 갱신됩니다"`, `"Claude Code를 실행하면 갱신됩니다"`, or `"Gemini CLI를 실행하면 갱신됩니다"`). If no prior snapshot exists, emit an empty `windows` array with `isStale = true` and `errorMessage`.
  - Keep `ProviderAccount.authStatus = "active"` (never mark `"auth_expired"`).
  - Do **not** apply exponential backoff; continue checking on the normal polling interval so recovery is automatic when the local tool runs.

---

## 2. Global Display Mode (`사용한 %` ↔ `남은 %`)

Users can toggle `quotaDisplayMode` globally between:
1. **`"used"` (`사용한 %`, Default)**:
   - Numeric text shows `usedPercent` (e.g., `65% 사용` / `65%`).
   - Progress bar fill width = `usedPercent%`.
2. **`"remaining"` (`남은 %`)**:
   - Numeric text shows `remainingPercent` (e.g., `35% 남음` / `35%`).
   - Progress bar fill width = `remainingPercent%` (or visually distinct remaining gauge), **while keeping the color threshold strictly anchored to `usedPercent`**!
   - Example: `88% used` (`12% remaining`) MUST still render in **Critical Red (`>= 85% used`)** even when displaying `12% 남음`, so low remaining quota immediately signals danger.

---

## 3. Precision Local Reset Date + Time + Countdown Formatting (Mandatory)

All provider timestamps (`resets_at`, `resetTime`) arrive in UTC ISO-8601 (e.g., `2026-12-07T07:30:00Z` or `+00:00`) and MUST be converted to the device's local timezone before formatting.

Let:
- `nowLocal`: current local date-time
- `resetLocal`: target reset local date-time
- `diffMs = max(0, resetEpochMs - nowEpochMs)`
- Korean weekday map: `일`, `월`, `화`, `수`, `목`, `금`, `토`
- 12-hour Korean meridiem time (`meridiemTime`):
  - `hour24 == 0` -> `오전 12:MM`
  - `1 <= hour24 < 12` -> `오전 H:MM` (hour without leading zero, minute zero-padded 2 digits)
  - `hour24 == 12` -> `오후 12:MM`
  - `13 <= hour24 <= 23` -> `오후 (H-12):MM`
- 24-hour compact time (`time24`): `HH:MM` (both zero-padded to 2 digits, e.g., `10:00`, `02:15`, `16:30`)
- Date with weekday (`dateWithDay`): `MM/DD(요일)` (zero-padded 2-digit month and day, e.g., `12/08(화)`, `12/11(금)`)

### 3.1 Countdown Formatting (`formatCountdown(diffMs)`)
- If `diffMs <= 0`: `"곧 리셋"` (compact: `"0m"`)
- Total minutes: `totalMinutes = floor(diffMs / 60000)` (if `0 < diffMs < 60000`, treat as `<1m` -> `"1m 미만 후"`, compact `"<1m"`)
- Let `days = floor(totalMinutes / 1440)`, `hours = floor((totalMinutes % 1440) / 60)`, `minutes = totalMinutes % 60`:
  - If `days >= 1`: `"${days}d ${hours}h"` (e.g., `3d 22h`; full suffix: `"3d 22h 후"`)
  - Else if `hours >= 1`: `"${hours}h ${minutes}m"` (e.g., `1h 42m`; full suffix: `"1h 42m 후"`)
  - Else: `"${minutes}m"` (e.g., `28m`; full suffix: `"28m 후"`)

### 3.2 Full Reset Label Rules (`formatResetFull(resetIso, nowIso, windowKind)`)
1. **Short-term & unknown-cycle windows (`"rolling_5h"`, `"daily_24h"`, or `"unknown"`)**:
   - **Same local calendar day** (`resetLocal.date == nowLocal.date`):
     - Format: `오늘 ${meridiemTime} (${countdown} 후)`
     - Example: `오늘 오후 4:30 (1h 42m 후)`
   - **Next local calendar day** (`resetLocal.date == nowLocal.date + 1 day`):
     - Format: `내일 ${dateWithDay} ${meridiemTime} (${countdown} 후)`
     - Example: `내일 12/08(화) 오전 2:15 (4h 10m 후)`
   - **Any other date** (e.g., clock skew or >1 day):
     - Format: `${dateWithDay} ${meridiemTime} (${countdown} 후)`
2. **Weekly / Multi-day windows (`"weekly_7d"` or `"monthly_extra"`)**:
   - Always include `MM/DD(요일)` + meridiem time + countdown so exact date, weekday, and clock time are unmistakable:
     - Format: `${dateWithDay} ${meridiemTime} (${countdown} 후)`
     - Example: `12/11(금) 오전 10:00 (3d 22h 후)`

### 3.3 Compact Widget Toggle Format (`formatResetCompact(resetIso, nowIso, mode)`)
For narrow surfaces (Windows Compact Floating Bar, Android `2x1` / `4x2` Glance Widgets, compact badges), support toggling `compactResetMode` between `"datetime"` and `"countdown"`:
- `mode == "datetime"`:
  - Same calendar day & non-multi-day (`"rolling_5h"`, `"daily_24h"`, or `"unknown"`): `오늘 ${time24}` (e.g., `오늘 16:30`)
  - Otherwise (including all `weekly_7d` / `monthly_extra` windows and midnight rollover): `${dateWithDay} ${time24}` (e.g., `12/11(금) 10:00`, `12/08(화) 02:15`)
- `mode == "countdown"`:
  - Short countdown without `"후"` (e.g., `3d 22h`, `1h 42m`, `28m`)

### 3.4 Stale Past-Reset Display Rule (Windows & Android Parity)
When a snapshot is stale (`isStale == true`) AND a window's reset timestamp has already passed (`resetEpochMs < nowEpochMs`), the old quota percentage is likely obsolete (actual usage after reset is near `0%`). Do **not** display `"곧 리셋"`:
- **Full label**: `리셋 지남 · <원인별 안내>`

| Staleness Cause | Label |
| :--- | :--- |
| `authStatus == "rate_limited"` | `리셋 지남 · ${retryTime} 자동 재시도` (`HH:MM` same local day or `MM/DD HH:MM` other day from `backoffUntil`; if missing: `리셋 지남 · 자동 재시도 대기`) |
| `authStatus == "active"` & Claude `cli_oauth` | `리셋 지남 · Claude Code를 실행하면 갱신됩니다` |
| `authStatus == "active"` & Gemini `antigravity_local` | `리셋 지남 · Antigravity를 실행하면 갱신됩니다` |
| `authStatus == "active"` & Gemini `cli_oauth` | `리셋 지남 · Gemini CLI를 실행하면 갱신됩니다` |
| `authStatus == "auth_expired"` & `oauth_pkce` | `리셋 지남 · 계정 삭제 필요` |
| `authStatus == "auth_expired"` (other) | `리셋 지남 · 다시 로그인 필요` |
| `authStatus == "error"` / other network failure | `리셋 지남 · 연결 확인 후 자동 재시도` |
| `enabled == false` (paused, takes precedence over every row above) | `리셋 지남 · 다시 시작하면 갱신됩니다` |

- **Compact label**: `"리셋 지남"` (with the full label as tooltip where supported).
- **Bar & Percentage Treatment**: Render the progress bar dimmed (neutral grey), omit the Pace Marker, and show the stale percentage only as a muted `"마지막 값"` hint (e.g., `마지막 값 50% 사용` / compact `마지막 50%`).

---

## 4. Pace Marker Calculation (Usage.day Style)

Every cyclic quota bar (`rolling_5h`, `daily_24h`, `weekly_7d`) displays a vertical **Pace Marker tick** on the progress track representing how much of the current time window has elapsed.

Given:
- `cycleMs = cycleDurationSeconds * 1000` (`5h = 18,000,000`, `24h = 86,400,000`, `7d = 604,800,000`)
- `remainingMs = clamp(resetEpochMs - nowEpochMs, 0, cycleMs)`
- `elapsedMs = cycleMs - remainingMs`
- `elapsedPercent = clamp((elapsedMs / cycleMs) * 100.0, 0.0, 100.0)`

### 4.1 Visual Positioning
- When `quotaDisplayMode == "used"`: Pace Marker tick is positioned at `left = ${elapsedPercent}%` from the start of the bar.
- When `quotaDisplayMode == "remaining"`: Pace Marker tick is positioned at `left = ${100.0 - elapsedPercent}%` (representing expected remaining budget at linear burn).
- If `cycleDurationSeconds == null` or `cycleDurationSeconds <= 0` or `resetsAt == null` or (`usedPercent == 0 && remainingMs == 0`), omit the Pace Marker (`showPaceMarker = false`).

### 4.2 Pace Delta & Verdict (`paceDelta = usedPercent - elapsedPercent`)
- `paceDelta <= -5.0`: `"under_pace"` (`안정적 여유` — burning slower than clock)
- `-5.0 < paceDelta <= +10.0`: `"on_pace"` (`적정 속도` — tracking close to linear pace)
- `paceDelta > +10.0`: `"over_pace"` (`소진 빠름` — burning significantly faster than elapsed time; highlight Pace Marker in amber/red)

### 4.3 User Display Toggle (`showPaceMarker` Setting)
Both Windows and Android expose a global user setting `showPaceMarker` (boolean, **default `true`**) alongside `quotaDisplayMode`:
- The setting is a **display-only** switch: it never changes the calculation above, thresholds, alerts, or `peakUsedPercent`.
- Effective visibility per bar: `renderPace = settings.showPaceMarker && pace.showPaceMarker` (the second operand is the §4.1 omission rule).
- When `renderPace == false`, hide **all** pace visual elements together:
  1. The vertical Pace Marker tick on the progress track.
  2. The pace verdict badge (`안정적 여유` / `적정 속도` / `소진 빠름`).
  3. The elapsed cycle percentage text (`시간 경과 X%` on Windows, `경과 X%` on Android).
  4. The §4.4 exhaustion forecast line (when present).
- **Backward compatibility**: saved settings without a `showPaceMarker` key (Windows `state.json` `settings`, Android `settings_v1`) MUST load as `showPaceMarker = true`; existing settings are never reset.

### 4.4 Exhaustion Forecast (Phase 19, Windows & Android Parity)
When consumption is running significantly faster than the cycle clock, estimate when the quota will hit `100%` at the current average burn rate:
- **Eligibility gates** (omit / return `null` if any condition fails):
  1. `pace.showPaceMarker == true` and `pace.verdict == "over_pace"` (`paceDelta > +10.0`).
  2. `elapsedPercent >= 15.0` **and** `elapsedMs >= 1,800,000` (30 minutes — avoids noisy early-cycle spikes).
  3. `0.0 < usedPercent < 100.0` (already-exhausted windows need no forecast).
  4. `rawRemainingMs = resetEpochMs - nowEpochMs > 0` (also hidden whenever the window is stale past reset per §3.4 or `settings.showPaceMarker == false`).
- **Linear projection**:
  - `msToExhaust = round(((100.0 - usedPercent) / usedPercent) * elapsedMs)`
  - `exhaustAtMs = nowEpochMs + msToExhaust`
  - `leadBeforeResetMs = resetEpochMs - exhaustAtMs`
  - Omit if `leadBeforeResetMs <= 0` (projected exhaustion is at or after reset).
- **Canonical formatting**:
  - `exhaustTime = formatShortLocalTime(exhaustAtMs, nowEpochMs)` (`HH:MM` on the same local calendar day, otherwise `MM/DD HH:MM`).
  - `leadCompact = formatCountdown(leadBeforeResetMs).compact` (e.g. `1h 40m`, `3d 0h`).
  - **Full label** (Dashboard cards on Windows & Android): `이 속도면 ${exhaustTime} 소진 (리셋 ${leadCompact} 전)`
  - **Compact label** (Windows Expanded Floating Widget): `이 속도면 ${exhaustTime} 소진` (with full label as hover tooltip).

---

## 5. Unified Color Thresholds

Thresholds are **strictly evaluated against `usedPercent`**:

| Level | Condition (`usedPercent`) | Korean Label | Dark UI Hex | Light UI Hex | Meaning |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `"normal"` | `0.0 <= used < 70.0` | `안정` | `#10B981` (Emerald) / `#3B82F6` (Blue) | `#059669` / `#2563EB` | Safe consumption zone |
| `"warning"` | `70.0 <= used < 85.0` | `주의` | `#F59E0B` (Amber) | `#D97706` | Approaching cap (triggers 70% alert) |
| `"critical"` | `85.0 <= used <= 100.0` | `경고` | `#EF4444` (Rose/Red) | `#DC2626` | Imminent lockout (triggers 85% alert) |

- Provider accent tints when in `"normal"` state (optional subtle distinction while staying within Green/Blue safe palette):
  - Safe Emerald `#10B981` or Provider Safe Blue `#3B82F6`; at `>= 70%` and `>= 85%`, **both providers strictly switch to Warning Orange (`#F59E0B`) and Critical Red (`#EF4444`)**.

---

## 6. Canonical Cross-Platform Test Vectors (KST `UTC+09:00`)

Both Windows (`Vitest` / `cargo test`) and Android (`JUnit`) MUST pass these exact test cases (assuming timezone `Asia/Seoul`, `now = 2026-12-07T14:48:00+09:00` [Monday]):
1. **Same-day 5h reset**: `reset = 2026-12-07T16:30:00+09:00` (`diff = 1h 42m`)
   - Full (`rolling_5h`): `"오늘 오후 4:30 (1h 42m 후)"`
   - Compact datetime: `"오늘 16:30"` | Compact countdown: `"1h 42m"`
2. **Midnight-crossing 5h reset**: `now = 2026-12-07T22:05:00+09:00`, `reset = 2026-12-08T02:15:00+09:00` (`diff = 4h 10m`)
   - Full (`rolling_5h`): `"내일 12/08(화) 오전 2:15 (4h 10m 후)"`
   - Compact datetime: `"12/08(화) 02:15"` | Compact countdown: `"4h 10m"`
3. **Weekly 7d reset**: `now = 2026-12-07T12:00:00+09:00`, `reset = 2026-12-11T10:00:00+09:00` (`diff = 3d 22h`)
   - Full (`weekly_7d`): `"12/11(금) 오전 10:00 (3d 22h 후)"`
   - Compact datetime: `"12/11(금) 10:00"` | Compact countdown: `"3d 22h"`
4. **Thresholds**:
   - `69.9%` -> `"normal"`, `70.0%` -> `"warning"`, `84.9%` -> `"warning"`, `85.0%` -> `"critical"`, `100.0%` -> `"critical"`.
5. **Exhaustion Forecast (§4.4, KST `Asia/Seoul`)**:
   - **Same-day 5h over-pace**: `now = 2026-12-07T14:00:00+09:00`, `reset = 2026-12-07T16:30:00+09:00` (`5h` cycle, `50%` elapsed = `150m`), `used = 75.0%`
     - Full: `"이 속도면 14:50 소진 (리셋 1h 40m 전)"` | Compact: `"이 속도면 14:50 소진"`
   - **Multi-day 7d over-pace crossing midnight**: `now = 2026-12-07T12:00:00+09:00`, `reset = 2026-12-11T12:00:00+09:00` (`7d` cycle, `72h` elapsed = `42.86%`), `used = 75.0%`
     - Full: `"이 속도면 12/08 12:00 소진 (리셋 3d 0h 전)"` | Compact: `"이 속도면 12/08 12:00 소진"`
   - **Suppressed cases**: `< 15%` elapsed, `< 30m` elapsed, `on_pace`/`under_pace`, or `used >= 100.0%` -> `null`.

---

## 7. Refresh Status Display (Phase 13)

Users must be able to see that automatic refresh is running at the chosen interval, even when the quota values themselves did not change.

### 7.1 Last Refreshed Time (Windows & Android Parity)
- Source: `AccountQuotaSnapshot.fetchedAt` = time of the last **successful** fetch. Stale snapshots (`isStale == true`) keep their old `fetchedAt`, so the label honestly shows how old the displayed values are.
- Absolute label: `마지막 갱신 ${shortTime}` where `shortTime` uses the §3.4 retry-time rule: `HH:MM` when `fetchedAt` is on the same local day as now, otherwise `MM/DD HH:MM` (e.g. `마지막 갱신 14:32`, `마지막 갱신 12/08 23:50`).
- Omit the label when there is no snapshot or `fetchedAt` does not parse.

### 7.2 Windows Dashboard Status Line (Windows-only)
Each account card shows one live line (re-rendered every second), e.g. `● 12초 전 갱신 · 다음 확인 18초 후 · 30초 주기`. Inputs: `fetchedAt` and the runtime `AccountPollStatus` (`get_poll_status` / `usagepulse://poll-status-updated`).
1. **Refreshed ago** (`formatRefreshedAgo`, `elapsed = max(0, now - fetchedAt)`):
   - `< 10s`: `방금 갱신`
   - `< 60s`: `${floor(s)}초 전 갱신`
   - `< 60m`: `${floor(m)}분 전 갱신`
   - `< 24h`: `${floor(h)}시간 전 갱신`
   - otherwise: `${MM/DD HH:MM} 갱신`
2. **Next check** (`formatNextCheck`):
   - `pollState == "paused"`: `자동 갱신 중지`
   - `pollState == "backoff"`: `${shortTime(nextPollAt)} 재시도 대기`
   - `pollState == "scheduled"`, `remaining = nextPollAt - now`:
     - `remaining <= 0`: `확인 중…` (the 5s background ticker starts the poll shortly)
     - `< 60s`: `다음 확인 ${ceil(s)}초 후`
     - otherwise: `다음 확인 ${m}분 ${s}초 후` (`${m}분 후` when `s == 0`), using `ceil` total seconds.
3. **Interval** (`formatIntervalLabel(effectiveIntervalSeconds)`): `< 60` → `${s}초`, whole minutes → `${m}분`, else `${m}분 ${s}초`; rendered as `${label} 주기`. When `intervalFloorApplied == true` append `(최소)` and add the tooltip line `선택한 ${formatIntervalLabel(configuredIntervalSeconds)} 대신 ${formatIntervalLabel(effectiveIntervalSeconds)}마다 조회합니다 (요청 제한(429) 보호를 위한 최소 간격)` (e.g. Claude Code `cli_oauth` with `30초` selected: `1분 주기(최소)`, PROVIDER_SPECS §1 Strategy B).
4. **Pulse dot**: a small dot (Emerald = scheduled, Amber = backoff, Slate = paused) briefly pings whenever `lastAttemptAt` changes, so each automatic or manual check is visible even when values are unchanged.
5. **Interval selector hint**: for every non-paused account with `intervalFloorApplied == true`, show `${source} 최소 ${formatIntervalLabel(effectiveIntervalSeconds)}` next to the Dashboard `갱신` selector, deduplicated and joined with ` · ` (`source` = `Claude Code` for Claude `cli_oauth`, otherwise `Claude` / `Gemini`), e.g. `Claude Code 최소 1분`.
6. **Manual refresh tooltip** (T14.3): the card refresh button title is `이 계정 즉시 새로고침 (${formatIntervalLabel(manualRefreshCooldownSeconds)} 쿨다운)` — `5초`, or `1분` for Claude Code (`cli_oauth`). During an active `429` backoff it stays `${shortTime(backoffUntil)} 이후 재시도 가능 (429 요청 제한)`.
7. **Claude Code `429` tip** (T14.3): under the `429 요청 제한 — …` banner of a Claude `cli_oauth` card, add the line `Claude Code 연결은 요청 제한이 엄격해 최소 1분 간격으로 조회합니다. 더 자주 갱신하려면 계정 관리 → Claude 내장 WebView 로그인(claude.ai)으로 연결해 보세요.`
8. **Skipped refresh notice** (T25.1): when a refresh by the user leaves accounts out, the Dashboard shows `새로고침을 건너뛰었습니다: ${alias} (${reason})` for 10 seconds, accounts joined with `, `. The floating widget shows the badge `건너뜀` with the same text as tooltip. Reasons:
   - active `429` backoff: `요청 제한 중 · ${shortTime(backoffUntil)} 이후 가능`
   - manual cooldown: `방금 조회함 · ${formatIntervalLabel(remaining)} 뒤 가능`
   - another refresh of the account is running: `이미 조회하는 중`

### 7.3 Outdated Value Notice on Narrow Surfaces (Android widgets & status bar notification, T22.1)
Widgets and the status bar notification have no room for the account banner, so they show one short notice when the values are no longer live:

| Condition | Notice |
| :--- | :--- |
| `authStatus == "auth_expired"` | `로그인 필요` (immediately) |
| Stale (`isStale` or `authStatus != "active"`) and last successful fetch `>= 10` minutes ago or never: `rate_limited` | `요청 제한` |
| … `error` | `연결 오류` |
| … `active` | `갱신 지연` |

- A notice dims the percentage and bar like §3.4 and prefixes the value with `마지막`. The 2x1 widget shows the notice in place of the reset label; the 4x2 widget shows it next to the account name; the notification adds it to the title and to each line.
- `auth_expired` accounts are excluded from the status bar icon number (`--` when no other account is live).
- The notification is re-rendered every minute so countdowns and notices stay correct while nothing is fetched.

### 7.4 Paused Accounts (Windows & Android Parity, T23.5)
The card of every account has a pause / resume action (`enabled`).
- A paused account is not polled (automatic or manual) and raises no alerts; armed reset alerts are dropped. Resuming polls it at once. A new login resumes it.
- Its card keeps the last values, treats them as stale (§3.4), shows the badge `일시 중지` in place of the threshold badge and the banner `일시 중지됨 — 자동 갱신과 알림이 멈춰 있습니다.` in place of any other status banner, and disables its refresh button.
- It is hidden in the floating widget, the tray, the Android widgets and the status bar notification. When every account is paused, the widgets and the notification say `모든 계정이 일시 중지되었습니다`.

### 7.5 Failure Causes (Windows & Android Parity, T25.1)
`errorMessage` of a failed remote poll names the cause without technical details:

| Failure | `errorMessage` |
| :--- | :--- |
| `429` | `요청 제한 (HTTP 429)` |
| `401` / `403` | `로그인 만료 (HTTP ${code})` |
| `403` from a web firewall (`PROVIDER_SPECS.md` §3) | `접속이 일시적으로 차단됨 (HTTP 403)` |
| `5xx` | `서버 오류 (HTTP ${code})` |
| any other status | `예상하지 못한 응답 (HTTP ${code})` |
| no connection, timeout | `네트워크 연결 실패` |
| unreadable answer | `응답 형식을 해석하지 못함` |
| login without an organization | `연결된 Claude 조직을 찾을 수 없음` |
| Windows Credential Manager or Android Keystore does not answer (T27.9, T29.1) | `보안 저장소를 일시적으로 사용할 수 없음` |
| no usable saved login (counts as `auth_expired`) | `암호화 저장소에 인증 정보가 없습니다.` |

The banner of an account with `authStatus == "error"` is `조회 오류 — ${errorMessage} · 마지막 성공 ${shortTime} · ${shortTime(backoffUntil)} 이후 자동 재시도`; unknown parts are left out.

**Connection tip** (T28.1, Windows only): a firewall that asks before it lets a new program connect only causes a timeout, which looks like a lost connection. Under the banner of a card with the cause `네트워크 연결 실패`, add the line `인터넷이 되는데도 계속 실패하면, 보안 프로그램이 띄운 연결 허용 창에서 UsagePulse를 허용하세요. 새 버전은 처음 켤 때 다시 물어볼 수 있습니다.` Not for `antigravity_local`, which is asked inside the PC.

### 7.6 Selection on Android Widgets (T25.3)
The widgets have room for a few values only, so they must never hide the limit that is reached first. The **most critical window** of an account is the one behind its effective peak (§3.4): the highest `usedPercent` among the primary windows that are not stale past reset; the first one when several are equal.
- **2x1**: one window per account, the most critical one, for the two accounts with the highest effective peak (accounts without one come last). They are shown in the order of the account list. The header shows `외 ${n}개 계정` for enabled accounts that are left out.
- **4x2**: every enabled account (scrollable) with two windows: the most critical one and the first other one, in their usual order.
- Without any current window, the first windows are shown as before.

### 7.7 Polling Interval on Android (T25.4)
- The settings offer `1분`, `3분` (default) and `5분` for `pollingIntervalSeconds`. The interval counts from the last poll, so a new selection applies at once. Backoff and the floor of `PROVIDER_SPECS.md` §3 still apply.
- It is used while the status bar service runs. With the status bar turned off Android allows only a background sync about every 15 minutes: the choices are disabled and the settings say `상태 표시줄 표시를 끄면 약 15분마다 갱신합니다.`
- While the device sleeps the service cannot poll on time. When the screen turns on, the status bar is drawn again and a poll that became overdue runs at once; values that are younger than the interval are kept (T25.7).
- Without any enabled account there is no automatic poll. It resumes as soon as an account is added or enabled.

---

## 8. Cross-Platform Alert Rules (Phase 19)

UsagePulse emits local notifications on both Android and Windows with identical noise-reduction and deduplication rules:

0. **Cycle Identity (T22.9)**: provider reset times are rounded to the nearest minute in UTC (`2026-12-14T15:00:00Z`) before they are stored for Claude and before any alert key or cycle comparison on either platform. The Claude API returns different sub-second digits for the same reset on every call (`15:00:00.147237`, `14:59:59.943648`), so a raw string must never identify a cycle. Keys saved by older versions are converted on load.
1. **Threshold Alerts (`70%` Warning / `85%` Critical)**:
   - Evaluated on fresh (`isStale == false`) snapshots only.
   - Deduplicated per `(accountId, windowId, resetsAt, thresholdPercent)` where `thresholdPercent` is `70` or `85`.
   - Firing `85%` on a cycle where `70%` did not previously fire also suppresses `70%` for that same cycle.
   - Re-arms automatically when `resetsAt` advances to the next cycle. Windows without `resetsAt` (`monthly_extra`) re-arm when a fresh snapshot shows `usedPercent < 70.0` (T22.3).
2. **Reset-Completed Alerts (`>= 70%` Gate)**:
   - Armed / scheduled **only** when a window reached Caution (`usedPercent >= 70.0`) during its cycle (prevents low-usage reset spam).
   - Deduplicated per `(accountId, windowId, resetsAt)`.
   - Never delivered for deleted or disabled accounts.
3. **`7d` Exhaustion Suppression of `5h` Alerts**:
   - When the account-wide weekly quota (`windowKind == "weekly_7d"` and `modelTag == null` or `windowId` in `{"seven_day", "antigravity_gemini_weekly"}`) is at `>= 100.0%`, **suppress both `5h` (`rolling_5h`) threshold alerts and `5h` reset-completed alerts** because the user remains blocked by the weekly cap.
   - Model-specific weekly sub-caps (e.g., `seven_day_opus`, `seven_day_sonnet`) do **not** suppress `5h` alerts.
   - The `7d` window itself continues to receive its own threshold and reset-completed alerts.
4. **Settings, Persistence & Delivery Parity**:
   - Both Windows (`AppSettings`) and Android (`AndroidAppSettings`) expose `thresholdAlertsEnabled` (default `true`) and `resetCompletedAlertsEnabled` (default `true`). Legacy saved settings without these keys load as `true`.
   - **Android**: Schedules `AlarmManager` broadcasts for armed reset times and delivers high-priority local notifications via `NotificationChannels.ALERTS`. Android forgets these alarms when the device restarts or the app is force-stopped, so every app start (a device boot starts the app) sets them again from the saved snapshots, stale ones included, before the first poll. A reset of the last 24 hours that was not announced is announced then; an older one is not (T29.2).
   - **Windows**: Tracks deduplication keys (bounded to the most recent 500 keys) and armed `>= 70%` reset windows in `%APPDATA%/com.usagepulse.desktop/alerts.json` (quarantined if corrupt), firing reset-completed alerts when either a fresh poll observes a new cycle or wall-clock time passes `resetsAt` while the account remains enabled. Delivers native Windows toasts via WinRT `ToastNotificationManager` using AUMID `com.usagepulse.desktop` (registered under `HKCU\Software\Classes\AppUserModelId\com.usagepulse.desktop` with `DisplayName = UsagePulse` for portable and installed builds alike).
5. **Auth-Expiry Alert (One-Shot, `web_session` Only, T19.3)**:
   - Fires **only** for enabled `web_session` accounts (`authMethod == "web_session"`) whose `authStatus` transitions to `"auth_expired"`.
   - **Never** fires for deprecated `oauth_pkce` accounts or read-only local/CLI sources (`antigravity_local`, `cli_oauth`).
   - Deduplicated per `accountId` (`auth_expired:<accountId>`) so it fires once and does not repeat on subsequent polls or restarts while still expired; clears and re-arms automatically when `authStatus` returns to `"active"` or when the account is deleted.
   - **Android** attaches a `"다시 로그인"` notification action that opens the Claude WebView login flow directly for that account; **Windows** sends a desktop toast directing the user to re-authenticate in Account Manager.
   - **Re-login in place (T23.1)**: the card of an `auth_expired` `web_session` account shows a `"다시 로그인"` button on both platforms. A re-login replaces the stored session of that account and keeps its id, alias, plan and history; it never adds a second account.
   - **Android notification (T23.3)**: one tap opens the login screen once (not again after rotation, process restore or reopening from recent apps). The notification is removed when the account is logged in again or deleted, and a tap for a deleted account only shows a message.
