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

#### Strategy B — Anthropic OAuth Endpoint (Windows Auto-Detect Fallback)
Used on Windows when an account is auto-imported from `~/.claude/.credentials.json` without a web `sessionKey`.
- Local credential file (`%USERPROFILE%\.claude\.credentials.json`):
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
- Request: `GET https://api.anthropic.com/api/oauth/usage`
- Headers:
  - `Authorization: Bearer <accessToken>`
  - `anthropic-beta: oauth-2025-04-20`
  - `Accept: application/json`
- Response schema: Identical to Strategy A (`five_hour`, `seven_day`, `seven_day_opus`, `seven_day_sonnet`, `extra_usage`).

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

## 2. Gemini Provider Specification

### 2.1 Authentication Mechanics
1. **Windows Auto-Discovery (`%USERPROFILE%\.gemini\oauth_creds.json`)**:
   ```json
   {
     "access_token": "ya29.a0...",
     "refresh_token": "1//0g...",
     "scope": "https://www.googleapis.com/auth/cloud-platform ...",
     "token_type": "Bearer",
     "expiry_date": 1796603600000
   }
   ```
2. **Windows Manual Multi-Account Login**:
   - System Browser Loopback OAuth 2.0 Authorization Code + PKCE (`http://127.0.0.1:<ephemeral_port>/oauth2callback`) using Google OAuth endpoints (`https://accounts.google.com/o/oauth2/v2/auth` & `https://oauth2.googleapis.com/token`) with `prompt=select_account` so users can add any Google account (`Personal`, `Work`) independent of CLI defaults.
3. **Android Manual Multi-Account Login (Chrome Custom Tabs + In-App Loopback Receiver)**:
   - **NEVER use Android `WebView`** for Google sign-in (Google blocks embedded user-agents with `403 disallowed_useragent`).
   - Open the same authorization URL as Windows (OAuth 2.0 Authorization Code + PKCE `S256`, `prompt=select_account consent`, `access_type=offline`, `state`) in **Chrome Custom Tabs** (`androidx.browser`), with the redirect going to an in-app loopback receiver: `http://127.0.0.1:<ephemeral_port>/oauth2callback` (`ServerSocket` bound to `127.0.0.1`, 180 s timeout, `state` verified before the code exchange). **Do not use a custom URI scheme redirect** (e.g. `com.usagepulse.android:/oauth2redirect`): Google rejects it for the default Desktop client (item 5).
   - Store each account's token state independently in Android Keystore (`EncryptedSharedPreferences`).
4. **Token Refresh**:
   - When `now >= expiry_date - 60_000`, refresh via `POST https://oauth2.googleapis.com/token` (`grant_type=refresh_token` + `client_id` + `client_secret` per item 5) and persist the updated `access_token` + `expiry_date` to the OS Vault.
5. **OAuth Client Credentials (Default = Gemini CLI Public Installed-App Client)**:
   - The default `client_id` `681255809395-oo8ft2oprdrnp9e3aqf6av3hmdib135j.apps.googleusercontent.com` is the Gemini CLI's **Desktop (installed app)** client. Google requires its public `client_secret` (`DEFAULT_GOOGLE_CLIENT_SECRET`, from gemini-cli `packages/core/src/code_assist/oauth2.ts`; not confidential for installed apps per Google's OAuth docs) on **every** token request (`authorization_code` exchange and `refresh_token`); otherwise Google answers `400 invalid_request: client_secret is missing.`
   - Desktop clients accept **only loopback redirects** (`http://127.0.0.1:<port>/...`, any port); custom URI schemes are rejected with `400 invalid_request: Custom scheme URI not allowed.` Windows (item 2) and Android (item 3) therefore both use the loopback redirect.
   - Secret resolution: user-entered custom secret → `USAGEPULSE_GOOGLE_CLIENT_SECRET` (Windows) → default public secret **only when `client_id` is the default** (a custom client ID never receives the default secret). Persist only explicitly provided secrets and resolve the default at request time (this also covers CLI-imported `oauth_creds.json` accounts, which carry no client fields, and Android accounts stored before `T6.3`).
   - On token endpoint failures, surface Google's `error` / `error_description` fields (never token values).

### 2.2 Real-Time Quota Polling (`cloudcode-pa.googleapis.com`)
1. **Optional Tier & Companion Project Lookup** (cached per account):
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
     - If `resetTime - now <= 6 hours`: `rolling_5h` (`18000s`) or `daily_24h` (`86400s` default for Gemini daily reset buckets; if `resetTime - now > 24 hours`, use `weekly_7d` `604800s`). Specifically: default Gemini bucket cycle is `daily_24h` (`86400s`) unless `diff > 86400s` (`weekly_7d`) or bucket metadata explicitly indicates a 5h window.

---

## 3. Rate Limit & Backoff State Machine (Windows & Android)

| Event | Action | Next Poll Delay |
| :--- | :--- | :--- |
| `200 OK` | Reset `consecutiveFailures = 0`, update snapshot | `max(userIntervalSec, 60)` (default `180s`) |
| `429 Too Many Requests` (with `Retry-After`) | Keep last snapshot, set status `rate_limited` | `max(retryAfterSec, 60) + jitter(0..10s)` |
| `429 Too Many Requests` (no header) or `5xx` | Increment `attempt`, keep last snapshot | `min(1800, 60 * 2^attempt) + jitter(0..15s)` |
| `401` / `403` | Try 1x OAuth refresh if `refreshToken` exists; if still `401`/`403`, set `auth_expired` | Pause auto-poll until user re-authenticates |
| Network Offline / DNS Error | Keep last snapshot (`isStale = true`) | Retry on connectivity restore or `120s` |

---

## 4. Windows Local Token Log Formats (`apps/windows` Exclusive)

### 4.1 Claude Code JSONL (`%USERPROFILE%\.claude\projects\**\*.jsonl`)
- Append-only JSON Lines files. Tracked incrementally via `%APPDATA%\com.usagepulse.desktop\token_index.json` storing `{ filePath: { byteOffset, lastSize, seenMessageIds } }`.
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
   - **Incremental File Caching**: Track `(fileSize, modifiedEpochMs)` and per-file aggregated bucket contributions in `token_index.json`. Skip unchanged files in `O(1)` via `std::fs::metadata` without opening them!
2. **Gemini OpenTelemetry JSONL (`%USERPROFILE%\.gemini\**\*.jsonl` / telemetry logs if present)**:
   - Parsed incrementally via `byteOffset` whenever records contain `gen_ai.usage.input_tokens` / `input_token_count`, `output_token_count`, `cached_content_token_count`, `thoughts_token_count`, deduplicated against session `message.id` if present.

### 4.3 API Cost & ROI Formula (`shared/pricing.json`)
For each model's aggregated tokens `(input, output, cache_write, cache_read, thinking)` and unit prices per `1,000,000` tokens `(p_in, p_out, p_cache_write, p_cache_read)`:
$$\text{costUsd} = \frac{\text{input} \cdot p_{\text{in}} + (\text{output} + \text{thinking}) \cdot p_{\text{out}} + \text{cache\_write} \cdot p_{\text{cache\_write}} + \text{cache\_read} \cdot p_{\text{cache\_read}}}{1{,}000{,}000}$$
- `thinking` tokens are **always billed at `p_out` (output rate)**.
- `costKrw = costUsd * usdToKrwRate` (user editable, default in `shared/pricing.json`).
- **ROI Multiplier** (Monthly):
  - `totalMonthlySubscriptionUsd = sum(enabledAccounts.monthlySubscriptionUsd)`
  - If `totalMonthlySubscriptionUsd > 0`: `roiMultiplier = monthlyApiCostUsd / totalMonthlySubscriptionUsd` (e.g., `$312.40 API value / $100.00 sub = 3.12x 본전 회수`).
