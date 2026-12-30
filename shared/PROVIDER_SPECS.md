# shared/PROVIDER_SPECS.md — Provider APIs, Auth Flows & Local Log Parsing Spec

This document specifies all external provider endpoints, JSON schemas, authentication mechanics, rate-limit protections, and Windows local token log formats.

---

## 1. Claude Provider Specification

### 1.1 Real-Time Quota Polling (Primary: Web Session, Fallback: CLI OAuth)

#### Strategy A — `claude.ai` Web Session (Preferred on Windows & Mandatory on Android)
Prevents OAuth `429` throttling by querying the first-party web usage endpoint with the account's encrypted `sessionKey` cookie.

1. **Discover Organization UUID** (cached per `ProviderAccount` after first fetch):
   - Request: `GET https://claude.ai/api/organizations`
   - Headers:
     - `Cookie: sessionKey=<SESSION_KEY>`
     - `Accept: application/json`
     - `User-Agent: Mozilla/5.0 ...` (standard browser UA)
   - Response (`200 OK`):
     ```json
     [
       {
         "uuid": "550e8400-e29b-41d4-a716-446655440000",
         "name": "Personal",
         "rate_limit_tier": "default_claude_max_5x",
         "capabilities": ["chat", "claude_max"]
       }
     ]
     ```
   - Selection rule: Prefer the organization containing `"claude_max"` / `"claude_pro"` / `"chat"` capability (or user-selected `organizationId` if multiple paid orgs exist).
   - Plan (T23.2): taken from `rate_limit_tier` (`20x`, `5x` / `max`, `team`, `pro`), else from the `claude_max` / `claude_pro` capability. When neither names a plan, keep the placeholder instead of guessing.
   - The session cookie is sent only to `claude.ai`: redirects are never followed, on both platforms (T27.2).
   - A `sessionKey` typed by the user may be the value or a whole `Cookie` header. It must start with `sk-ant-`, have at least 20 characters and contain only characters allowed in a cookie value; otherwise it is not saved (T27.2).
   - Android login screen (T27.7): only `https` pages. Sign-in services, server redirects (company logins) and pages reached from them stay in the screen and their host is shown; other links on `claude.ai` open in the browser. Cookies and web storage are removed before the page loads and when the screen closes.
   - The chosen id is cached per account. A re-login clears it. When usage of the cached organization answers `403` / `404`, list the organizations once more: while the login still belongs to the cached one, report the original refusal; otherwise continue with the best remaining one (T23.2, T23.5).
   - The user can choose another organization on the account card (web sessions only). The choice replaces the cached id and, unless the user edited it, the plan; the previous values and armed reset alerts are dropped and the account is polled at once (T23.5).
   - An answer that arrives after the login or organization of the account changed is discarded (T23.5).

2. **Fetch Organization Usage**:
   - Request: `GET https://claude.ai/api/organizations/{org_id}/usage`
   - Headers: `Cookie: sessionKey=<SESSION_KEY>`, `Accept: application/json`
   - Response (`200 OK`):
     ```json
     {
       "five_hour": {
         "utilization": 37.0,
         "resets_at": "2026-12-07T07:30:00.000000+00:00"
       },
       "seven_day": {
         "utilization": 26.0,
         "resets_at": "2026-12-11T01:00:00.000000+00:00"
       },
       "seven_day_opus": {
         "utilization": 14.0,
         "resets_at": "2026-12-11T01:00:00.000000+00:00"
       },
       "seven_day_sonnet": {
         "utilization": 5.0,
         "resets_at": "2026-12-12T04:00:00.000000+00:00"
       },
       "extra_usage": {
         "is_enabled": true,
         "monthly_limit": 5000,
         "used_credits": 1250,
         "utilization": 25.0
       }
     }
     ```

#### Strategy B — Anthropic OAuth Endpoint (Windows Read-Only CLI Fallback)
Used on Windows when an account is imported from `%USERPROFILE%\.claude\.credentials.json` without a web `sessionKey`.
- Local credential file (`%USERPROFILE%\.claude\.credentials.json`), **read directly on every poll**:
  ```json
  {
    "claudeAiOauth": {
      "accessToken": "sk-ant-oat01-...",
      "refreshToken": "sk-ant-ort01-...",
      "expiresAt": 1796600000000,
      "subscriptionType": "max",
      "rateLimitTier": "default_claude_max_5x"
    }
  }
  ```
- **Strictly Read-Only**:
  - UsagePulse **never copies** Claude CLI tokens into Windows Credential Manager and **never refreshes** them using `refreshToken` (refreshing rotates Claude Code's single-use refresh token and logs the CLI out). Claude Code rotates the file itself (~every 8 hours).
  - Existing `cli_oauth` accounts upgraded from earlier versions switch to direct file reading on their first poll and purge any legacy vault copy.
  - When `.credentials.json` is missing, unreadable, expired (`now >= expiresAt`), or rejected with `401`/`403`, retain the last snapshot (`isStale = true`), set `errorMessage = "Claude Code를 실행하면 갱신됩니다"`, keep `authStatus = "active"` (never `auth_expired`), and continue normal polling without exponential backoff.
- Request: `GET https://api.anthropic.com/api/oauth/usage`
- Headers:
  - `Authorization: Bearer <accessToken>`
  - `anthropic-beta: oauth-2025-04-20`
  - `User-Agent: UsagePulse/<appVersion>` (honest client identification, T14.2). **Never** send Claude Code's own User-Agent (e.g. `claude-code/...` / `claude-cli/...`) to get around the endpoint's rate limit.
  - `Accept: application/json`
- Response schema: Identical to Strategy A (`five_hour`, `seven_day`, `seven_day_opus`, `seven_day_sonnet`, `extra_usage`).
- **Rate limiting (field reports, 2026-12)**: this endpoint rate-limits aggressively and Claude Code itself also calls it, so polling every 30–60s produces `429` loops that can last hours. Its `429` carries `retry-after: 0` or no `Retry-After` at all (body `{"error":{"type":"rate_limit_error","message":"Rate limited. Please try again later."}}`). Windows polls `cli_oauth` at most every **1 minute** (T14.2 used 5 minutes; lowered by user decision in T15.1), retries a `429` after a fixed `max(Retry-After, 60s)` without escalation (§3), and limits manual refresh to once per **60s**. With this interval a `429` can repeat on every retry until the server lifts the limit. The `claude.ai` web session (Strategy A) uses a different endpoint and is the recommended connection for frequent updates.

#### Normalization Rules for Claude Usage JSON
- `utilization` is already `0.0 .. 100.0` (`usedPercent`). Note: defensively check if an endpoint ever returns `0..1` only when explicitly flagged, otherwise `utilization` in Claude API is percentage points (`37.0` = `37%`). Clamp to `[0.0, 100.0]`.
- Emit `QuotaWindow` items in order:
  1. `five_hour` (if non-null) -> `windowId: "five_hour"`, `label: "5h 세션"`, `windowKind: "rolling_5h"`
  2. `seven_day` (if non-null) -> `windowId: "seven_day"`, `label: "7d 전체"`, `windowKind: "weekly_7d"`
  3. `seven_day_opus` (if non-null) -> `windowId: "seven_day_opus"`, `label: "7d Opus"`, `windowKind: "weekly_7d"`, `modelTag: "Opus"`
  4. `seven_day_sonnet` (if non-null) -> `windowId: "seven_day_sonnet"`, `label: "7d Sonnet"`, `windowKind: "weekly_7d"`, `modelTag: "Sonnet"`
  5. `extra_usage` (ONLY when `extra_usage != null && extra_usage.is_enabled == true`):
     - `usedPercent`: `extra_usage.utilization` (or `(used_credits / monthly_limit) * 100` if `utilization` is null and `monthly_limit > 0`).
     - Note on credits unit: `monthly_limit` and `used_credits` in Claude's API are integer cents (e.g. `5000` = `$50.00`). Convert cents -> USD (`value / 100.0`) for `extraCreditsUsedUsd` and `extraCreditsLimitUsd`.

---

## 2. Gemini Provider Specification (Windows-Only)

Android is **Claude-only** and has no Gemini provider. On Windows, UsagePulse reads Gemini quota exclusively from local, user-operated tools without in-app Google sign-in or embedded OAuth client credentials.

### 2.1 Local Sources & Authentication Mechanics

#### Source A — Antigravity Local Agent (`antigravity_local`, Preferred on Windows)
Reads Gemini pool utilization directly from the locally running Antigravity agent (`%USERPROFILE%\.gemini\bin\agy.exe`) over loopback (`127.0.0.1`) with zero Google login and zero stored secrets.
> Note: This is an undocumented internal interface (`lsVersion` verified on `2.38.0`). Parse defensively and surface a clear error naming `lsVersion` if the response shape changes.

1. **Live Hub Discovery**:
   - Scan `%USERPROFILE%\.gemini\antigravity\daemon\hub_<httpPort>.json`.
   - Each hub JSON contains `pid`, `httpPort`, `httpsPort`, `lsVersion`, and `csrfToken`.
   - Antigravity creates a new hub file on every launch and never deletes old ones. **Never delete hub files** (they belong to Antigravity).
   - Filter exclusively to files whose `pid` is a currently running Antigravity binary directly inside `%USERPROFILE%\.gemini\bin` whose file name is `agy.exe` or `agy.exe.old.<suffix>` (case-insensitive; Antigravity's self-updater renames the live binary to `agy.exe.old.<hash>` while running). Check via native Windows APIs (`OpenProcess` + `GetExitCodeProcess` + `QueryFullProcessImageNameW`), never spawning `tasklist`. Requiring the `.gemini\bin` parent directory preserves PID-reuse protection against stale hub files.
   - Sort live hubs by file modified time descending (newest first) and fall back to the next live hub on failure.
2. **Read-Only Requests (Strict Two-Method Allowlist: `GetUserStatus` + `RetrieveUserQuotaSummary`)**:
   - **Primary metadata + fallback pool request (`GetUserStatus`)**:
     ```http
     POST http://127.0.0.1:<httpPort>/exa.language_server_pb.LanguageServerService/GetUserStatus
     Content-Type: application/json
     Connect-Protocol-Version: 1
     X-Codeium-Csrf-Token: <csrfToken>

     {"metadata":{"ideName":"antigravity","extensionName":"antigravity","locale":"en"}}
     ```
   - **Quota summary request (`RetrieveUserQuotaSummary`)**:
     ```http
     POST http://127.0.0.1:<httpPort>/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary
     Content-Type: application/json
     Connect-Protocol-Version: 1
     X-Codeium-Csrf-Token: <csrfToken>

     {}
     ```
     - Never set `forceRefresh: true`.
     - If `RetrieveUserQuotaSummary` does not exist (`404` / `501` / `unimplemented`), cannot be parsed, or contains no Gemini group, fall back cleanly to the `GetUserStatus` Gemini pools.
     - Any other failure (timeout, `5xx`, `429`, `401`) fails the poll, so the last 5h/weekly windows stay on screen as stale. Never replace them with pools: the pools use other window ids, which removes the weekly bar and fires alerts again (T22.4).
   - Without a valid CSRF token, the agent responds `401 {"code":"unauthenticated","message":"unauthenticated: missing CSRF token"}`. On `401`, re-read the hub file on the next poll.
   - Prefer plain HTTP on `httpPort` (no TLS bypass). Fall back to `httpsPort` with self-signed cert bypass **only** on a dedicated `127.0.0.1`-only HTTP client (`.no_proxy()`, short timeout). When all ports/hubs fail, preserve the most specific error (`Parse` > `LocalUnauthorized` > `ServerError` > `Network` > `SourceNotRunning`) so a fallback connect/TLS failure never masks a concrete HTTP response error.
3. **Response Fields & Gemini-Only Pool/Window Normalization**:
   - Plan label: `userStatus.userTier.description` (e.g., `Google AI Pro`) and `userStatus.planStatus.planInfo.planName` (e.g., `Pro`).
   - Account identifier: `userStatus.email` may be stored locally as the account's display `emailOrIdentifier` (never logged or committed in fixtures).
   - **Primary `RetrieveUserQuotaSummary` mapping (`response.groups[]`)**:
     - Include Gemini groups only (group `displayName` contains `"gemini"`, case-insensitive); **hide Claude and other model groups**.
     - Skip buckets with `disabled == true` and skip `remainingAmount`-only buckets (no denominator to derive a percentage).
     - Cycle resolution per bucket: inspect `window` label first (`"5h"` → `rolling_5h` / `18000s`; `"weekly"` / `"7d"` → `weekly_7d` / `604800s`), falling back to `resetTime - now` inference (`0 <= delta <= 5h 5m` → `rolling_5h`, `delta > 24h` → `weekly_7d`, otherwise `unknown` / `null`).
     - Emit stable IDs & labels ordered `5h` before `weekly`: `antigravity_gemini_5h` (`Gemini 5h 한도` / `5h`) and `antigravity_gemini_weekly` (`Gemini 주간 한도` / `7d`), or `antigravity_gemini_pool_<n>` for unknown cycles.
   - **Fallback `GetUserStatus` mapping (`userStatus.cascadeModelConfigData.clientModelConfigs[]`)**:
     - Group entries with identical `(resetTime, remainingFraction)` into one `QuotaWindow` per pool containing at least one `Gemini` model (hide non-Gemini pools).
     - Infer cycle duration from `resetTime - now` (`<= 5h 5m` → `rolling_5h` `18000s`, `> 24h` → `weekly_7d` `604800s`, otherwise `unknown` / `null`) so 5 h pools display a Pace Marker while unknown-cycle plans stay safe.
   - **Proto3 Zero-Value Edge Case**: Same rule as §2.2 item 3 — if `remainingFraction` is omitted/null while `resetTime` is present, treat as `rem = 0.0` (`usedPercent = 100.0`).
4. **Mandatory Security & Privacy Rules**:
   - **Never persist, log, display, or include `csrfToken` in error messages or `Debug` output.** Always read it transiently from the live hub file per request.
   - **Strict Two-Method Allowlist**: Route every loopback call through one allowlisted helper accepting **ONLY** `GetUserStatus` and `RetrieveUserQuotaSummary`. **NEVER call `ClaimBankedQuotaReset`** (consumes a banked quota reset) or any other RPC method.
   - **Exclude `name`, `email`, and `profilePictureUrl`** from logs and test fixtures (use synthetic placeholders in tests).
   - **Source Not Running**: When no live `agy.exe` hub is found or loopback connection is refused, retain the last snapshot (`isStale = true`), set `errorMessage = "Antigravity를 실행하면 갱신됩니다"`, keep `authStatus = "active"` (never `auth_expired`), and continue polling at the normal interval without exponential backoff.
5. **Observed `RetrieveUserQuotaSummary` Probe Result (`T9.2`, 2026-12-08, `lsVersion: 2.38.0`, Plan: `Google AI Pro`)**:
   - Endpoint: `POST http://127.0.0.1:<httpPort>/exa.language_server_pb.LanguageServerService/RetrieveUserQuotaSummary` (same `Content-Type`, `Connect-Protocol-Version: 1`, `X-Codeium-Csrf-Token` headers; body `{}`; `forceRefresh` omitted).
   - Top-level flags: `overageInfo` absent, `fromBusinessAiCode` absent, `bankedResets` empty (`count = 0`, no claimable entries).
   - Observed `response.groups[]` (redacted, no IDs/emails):
     - Group **`Gemini Models`** (`description` lists Gemini 4 Neon/Carbon/Hydrogen + Orchestrator models):
       - `displayName: "Weekly Limit Remaining"`, `window: "weekly"`, `remainingFraction: 0.5666234`, `disabled: false`, `resetTime` ~`126.31h` ahead.
       - `displayName: "Five Hour Limit Remaining"`, `window: "5h"`, `remainingFraction: 0.7377466`, `disabled: false`, `resetTime` ~`2.31h` ahead.
     - Group **`Claude and GPT models`** (`description` lists Claude Opus 5.5, Claude Sonnet 5.5 — hidden by design):
       - `displayName: "Weekly Limit Remaining"`, `window: "weekly"`, `remainingFraction: 1`, `disabled: false`, `resetTime: null`.
       - `displayName: "Five Hour Limit Remaining"`, `window: "5h"`, `remainingFraction: 1`, `disabled: false`, `resetTime: null`.
   - **Gate Decision**: Both `5h` and `weekly` Gemini buckets are present with explicit `window` labels (`"5h"`, `"weekly"`) and `resetTime` timestamps → proceed with full `T9.3` scope (strict two-method allowlist: `GetUserStatus` + `RetrieveUserQuotaSummary`; **never** call `ClaimBankedQuotaReset`).

#### Source B — Gemini CLI Login File (`cli_oauth`, Read-Only on Windows)
- Reads `%USERPROFILE%\.gemini\oauth_creds.json` **directly on every poll**:
  ```json
  {
    "access_token": "ya29.a0...",
    "refresh_token": "1//0g...",
    "scope": "https://www.googleapis.com/auth/cloud-platform ...",
    "token_type": "Bearer",
    "expiry_date": 1796603600000
  }
  ```
- **Strictly Read-Only**:
  - UsagePulse **never copies** Gemini CLI tokens into Windows Credential Manager and **never refreshes** them (no embedded Google OAuth client ID or client secret). Gemini CLI refreshes the file itself when the user runs it.
  - Existing `cli_oauth` accounts upgraded from earlier versions switch to direct file reading on their first poll and purge any legacy vault copy.
  - When `oauth_creds.json` is missing, unreadable, expired (`now >= expiry_date`), or rejected with `401`/`403`, retain the last snapshot (`isStale = true`), set `errorMessage = "Gemini CLI를 실행하면 갱신됩니다"`, keep `authStatus = "active"` (never `auth_expired`), and continue normal polling without exponential backoff.

#### One Account per Local Source (T23.1)
Each local source (Claude Code file, Gemini CLI file, Antigravity) holds one login, so it has at most one account. Connecting it again switches the existing account back on and keeps its alias, plan and any running `429` wait.

#### Legacy `oauth_pkce` Accounts (Windows Backward Compatibility Only)
- In-app browser Google OAuth login is removed; new `oauth_pkce` accounts are never created.
- Existing `oauth_pkce` accounts remain deserializable so user state is never corrupted. Without token refresh, they cannot renew credentials; when expired or polled, retain the last snapshot (`isStale = true`), mark `authStatus = "auth_expired"`, pause auto-polling, and display `"더 이상 지원하지 않는 연결 방식입니다. 계정을 삭제해 주세요."`.

### 2.2 Real-Time Quota Polling (`cloudcode-pa.googleapis.com` — Gemini CLI Path)
1. **Optional Tier & Companion Project Lookup** (once per access token, which Gemini CLI renews about every hour, and again after a failed quota request; T27.6):
   - Request: `POST https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist`
   - Headers: `Authorization: Bearer <access_token>`, `Content-Type: application/json`
   - Body: `{"metadata":{"ideType":"IDE_UNSPECIFIED","platform":"PLATFORM_UNSPECIFIED","pluginType":"GEMINI"}}`
   - Extracts `cloudaicompanionProject` (string) and `currentTier.name` / `currentTier.id`.
2. **Retrieve User Quota**:
   - Request: `POST https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota`
   - Headers: `Authorization: Bearer <access_token>`, `Content-Type: application/json`
   - Body: `{}` (or `{"project": "<cloudaicompanionProject>"}` if non-empty)
   - Response (`200 OK`):
     ```json
     {
       "buckets": [
         {
           "modelId": "gemini-4-carbon",
           "tokenType": "REQUESTS",
           "remainingFraction": 0.62,
           "resetTime": "2026-12-07T07:30:00Z"
         },
         {
           "modelId": "gemini-3.1-pro",
           "tokenType": "REQUESTS",
           "remainingFraction": 0.80,
           "resetTime": "2026-12-08T00:00:00Z"
         },
         {
           "modelId": "gemini-3-flash",
           "tokenType": "REQUESTS",
           "remainingFraction": 0.95,
           "resetTime": "2026-12-08T00:00:00Z"
         }
       ]
     }
     ```
3. **Normalization Rules for Gemini Buckets**:
   - **Proto3 Zero-Value Edge Case**: In Proto3 JSON serialization, `remainingFraction: 0.0` (completely exhausted quota) may be omitted from the JSON object!
     - If `remainingFraction` is present: `rem = clamp(remainingFraction, 0.0, 1.0)`
     - If `remainingFraction` is missing/`null` AND `resetTime` is present: `rem = 0.0` (`usedPercent = 100.0`)
     - If both `remainingFraction` and `resetTime` are missing: `rem = 1.0` (`usedPercent = 0.0`)
   - `usedPercent = (1.0 - rem) * 100.0`, `remainingPercent = rem * 100.0`.
   - **Tier Grouping & Friendly Labels**:
     - Map `modelId` to friendly tier labels (`gemini-4-carbon*` -> `Carbon`, `gemini-*pro*` -> `Pro`, `gemini-*flash*` -> `Flash`, etc.). If multiple buckets share the exact same tier family and `resetTime` + `remainingFraction`, deduplicate cleanly into one tier bar (while keeping distinct models separate when their quotas differ).
   - **Window Cycle Inference**:
     - If `resetTime - now > 24 hours` (`> 86400s`): `weekly_7d` (`604800s`).
     - Else if `0 < resetTime - now <= 5 hours` (`<= 18000s`) and `modelId` contains `"carbon"` (case-insensitive): `rolling_5h` (`18000s`).
     - Otherwise: `daily_24h` (`86400s`).

---

## 3. Rate Limit & Backoff State Machine (Windows & Android)

| Event | Action | Next Poll Delay |
| :--- | :--- | :--- |
| `200 OK` | Clear `backoffUntil`, set status `active`, update snapshot | Windows: Claude Code (`cli_oauth`, `/api/oauth/usage`) `max(userIntervalSec, 60)`; every other source & token scan `max(userIntervalSec, 30)` (default `30s`, options `30s`/`60s`/`180s`; `15s` removed in T14.1); Android: `max(userIntervalSec, 60)` (default `180s`, options `60s`/`180s`/`300s`) |
| `429 Too Many Requests` (with or without `Retry-After`) | Keep last snapshot, set status `rate_limited`; **manual refresh also honors active `backoffUntil`** | Fixed `max(retryAfterSec ?? 0, 60, source floor) + jitter(0..15s)` — no growth on consecutive `429`s (T15.1). A short or zero `Retry-After` falls back to `60s`; a longer one is honored up to 24 hours (T27.5) |
| `5xx` / network / parse error (remote sources) | Keep last snapshot, set status `error` | Fixed `max(60s, source floor) + jitter(0..15s)` — does not use `Retry-After` and does **not** grow with consecutive failures (user decisions, T16.1 & T17.9) |
| Manual refresh (`refresh_account_quota` / `refresh_all_quotas`) | Per-account cooldown | Windows `5s`, Claude Code (`cli_oauth`) `60s`; Android `15s` |
| Poll requested while the same account is already being polled (Windows, T20.5) | Skip it without recording an attempt or starting the manual cooldown; the running poll broadcasts its result | Unchanged |
| Several accounts due at once (Windows, T25.6) | Ask at most 4 accounts at the same time and show each result as it arrives. An account that answers slowly holds back neither the others nor the next background round. States carry a growing `revision`; a receiver ignores an older one | Unchanged (per account) |
| Computer or device clock put back (T27.5) | The last attempt lies in the future, or more than 24 hours of a backoff are left: polling interval, manual cooldown and backoff no longer count. A backoff counts from the answer, not from the start of the request | At once |
| `403` with `Content-Type: text/html` or a `cf-mitigated` header, any remote source (T27.4) | A web firewall refused the request; it says nothing about the login. Same as `5xx`: keep last snapshot, set status `error`, never `auth_expired`, no organization lookup | Same as `5xx` |
| `401` / other `403` (Claude `web_session`) | Keep last snapshot (`isStale = true`), set status `auth_expired` | Pause auto-poll until user re-authenticates |
| Claude CLI file missing / expired / `401`/`403` (read-only `cli_oauth`) | Keep last snapshot (`isStale = true`), `errorMessage = "Claude Code를 실행하면 갱신됩니다"`, keep status `active` | Normal interval (no backoff) |
| Antigravity not running / loopback refused (`antigravity_local`) | Keep last snapshot (`isStale = true`), `errorMessage = "Antigravity를 실행하면 갱신됩니다"`, keep status `active` | Normal interval (no backoff) |
| Antigravity `401` (`antigravity_local`, rotated CSRF token) | Keep last snapshot (`isStale = true`), keep status `active` | Re-read hub file on next normal poll |
| Gemini CLI file missing / expired / `401`/`403` (read-only `cli_oauth`) | Keep last snapshot (`isStale = true`), `errorMessage = "Gemini CLI를 실행하면 갱신됩니다"`, keep status `active` | Normal interval (no backoff) |
| Legacy Windows `oauth_pkce` Gemini account | Keep last snapshot (`isStale = true`), `errorMessage = "더 이상 지원하지 않는 연결 방식입니다. 계정을 삭제해 주세요."`, set status `auth_expired` | Pause auto-poll (no refresh) |
| Network Offline / DNS Error | Keep last snapshot (`isStale = true`), set status `error` | Same fixed `max(60s, source floor) + jitter(0..15s)` network-error backoff |

---

## 4. Windows Local Token Log Formats (`apps/windows` Exclusive)

### 4.1 Claude Code JSONL (`%USERPROFILE%\.claude\projects\**\*.jsonl`)
- Append-only JSON Lines files. Tracked incrementally via `%APPDATA%\com.usagepulse.desktop\token_index.json` storing `{ filePath: { byteOffset, lastSize, turns } }`. The index stays in memory and is saved at most every 5 minutes. Claude Code deletes old logs, so the index is the only record of older months: other index versions are backed up (`token_index.v<N>.bak.json`) and migrated, never reset.
- Only parse up to the last `\n` byte so partially written lines are retried on the next scan. If `currentFileSize < savedByteOffset`, reset `byteOffset = 0` for that file.
- Target record structure:
  ```json
  {
    "type": "assistant",
    "timestamp": "2026-12-07T02:14:22.410Z",
    "requestId": "req_01...",
    "message": {
      "id": "msg_01...",
      "model": "claude-opus-5-5-20261001",
      "usage": {
        "input_tokens": 1240,
        "output_tokens": 890,
        "cache_creation_input_tokens": 15400,
        "cache_read_input_tokens": 48200,
        "thinking_tokens": 0
      }
    }
  }
  ```
- **Deduplication rule**: Claude Code may emit multiple streaming snapshot lines sharing the same `message.id` / `requestId` where the final line holds the cumulative `usage` for that turn. Key by `dedupId = message.id ?? requestId` and retain the latest/maximum usage record per `dedupId`!
- **Cross-file rule (T20.1)**: Resumed or forked sessions copy earlier messages into another JSONL file. During aggregation, merge records with the same `dedupId` across all Claude files into one turn (maximum per token field, earliest local date). 5-minute and 1-hour cache writes count as one quantity here (T22.8): take both from the copy with the larger sum, and from the copy that reports the 1-hour part when the sums are equal. Lines without any id use a file-local `offset:<byte>` key and are never merged across files.

### 4.2 Gemini CLI Session JSON & OTel Logs
1. **Session Chat JSON (`%USERPROFILE%\.gemini\tmp\**\chats\*.json`)**:
   - Single JSON object containing `"messages": [...]`.
   - Assistant messages (`type == "gemini"`) include:
     ```json
     {
       "id": "msg-uuid",
       "timestamp": "2026-12-07T02:20:10.100Z",
       "type": "gemini",
       "model": "gemini-4-carbon",
       "tokens": {
         "input": 25000,
         "output": 620,
         "cached": 20000,
         "thoughts": 1150,
         "tool": 140,
         "total": 26910
       }
     }
     ```
   - **Token mapping**:
     - `cache_read = tokens.cached ?? 0`
     - `nonCachedInput = max(0, (tokens.input ?? 0) - cache_read)` *(Note: Gemini `tokens.input` reports total prompt tokens inclusive of `cached`; subtracting `cached` avoids double-billing cached input tokens!)*
     - `output = (tokens.output ?? 0) + (tokens.tool ?? 0)`
     - `thinking = tokens.thoughts ?? 0`
     - `cache_write = 0`
   - **Appended sessions (T22.7, `chats/**/*.jsonl`, current Gemini CLI)**: one JSON record per line; subagent sessions sit in `chats/<parentSessionId>/`. Read the same `type == "gemini"` messages with `tokens`, also inside `messages` / `$set.messages` checkpoints. Ignore every other record (metadata, `$set`, `$patch`, `$rewindTo`: rewound turns were still billed). A message is appended again when its tokens become known, so keep the maximum per `id`.
   - **Cross-file rule (T22.7)**: resuming an old `.json` session copies its messages, with the same `id`, into a `.jsonl` file and keeps the old file. Merge messages with the same `id` across all Gemini files into one turn, as in the cross-file rule of §4.1.
   - **Incremental File Caching**: Track `(fileSize, modifiedEpochMs)` and per-file aggregated bucket contributions in `token_index.json`. Skip unchanged files in `O(1)` via `std::fs::metadata` without opening them!
2. **Gemini OpenTelemetry JSONL (`%USERPROFILE%\.gemini\**\*.jsonl` / telemetry logs if present)**:
   - Parsed incrementally via `byteOffset` whenever records contain `gen_ai.usage.input_tokens` / `input_token_count`, `output_token_count`, `cached_content_token_count`, `thoughts_token_count`, deduplicated against session `message.id` if present.
   - **Directory Pruning**: Skip Antigravity-owned top-level directories (`%USERPROFILE%\.gemini\antigravity*`, e.g., `antigravity`, `antigravity-ide`, `antigravity-cli`, `antigravity-browser-profile`, `antigravity-backup`) and `%USERPROFILE%\.gemini\bin` during the walk so Antigravity browser profiles and internal transcripts are never scanned or indexed.

### 4.3 API Cost & ROI Formula (`shared/pricing.json`)
For each model's aggregated tokens `(input, output, cache_write, cache_read, thinking)` and unit prices per `1,000,000` tokens `(p_in, p_out, p_cache_write, p_cache_read)`:
$$\text{costUsd} = \frac{\text{input} \cdot p_{\text{in}} + (\text{output} + \text{thinking}) \cdot p_{\text{out}} + \text{cache\_write} \cdot p_{\text{cache\_write}} + \text{cache\_read} \cdot p_{\text{cache\_read}}}{1{,}000{,}000}$$
- `thinking` tokens are **always billed at `p_out` (output rate)**.
- 1-hour cache writes are billed at `2 × p_in`; `p_cache_write` is the 5-minute rate.
- **Model matching (T22.5)**: a model id uses a catalog entry only when it names the same version. A newer version that is not in the catalog (`claude-opus-5-7`) uses `fallbackPricing` and is listed under its own id; it never inherits the price of an older version. Such a model is marked `추정 단가` in the Dashboard (`isEstimatedRate`) unless the user set a price for it, and the panel shows the date of the price table (`updatedAt`) (T25.5).
- **Known limit**: Claude Haiku 5.5 costs 5× more for requests whose prompt exceeds 100,000 tokens (official price page, read 2026-12-30). The token index stores daily sums, not single requests, so the lower rate is always used.
- `costKrw = costUsd * usdToKrwRate` (user editable, default in `shared/pricing.json`).
- **ROI Multiplier** (Monthly):
  - `totalMonthlySubscriptionUsd = sum(accounts.monthlySubscriptionUsd)`, including paused accounts: their subscription is still paid (T23.5)
  - If `totalMonthlySubscriptionUsd > 0`: `roiMultiplier = monthlyApiCostUsd / totalMonthlySubscriptionUsd` (e.g., `$312.40 API value / $100.00 sub = 3.12x 본전 회수`).
