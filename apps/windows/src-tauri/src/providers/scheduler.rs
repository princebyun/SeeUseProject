use crate::auth::resolve_user_home_dir;
use crate::events::poll_and_broadcast;
use crate::models::{
    AccountPollStatus, AccountQuotaSnapshot, AuthMethod, AuthStatus, PersistedState, PollState,
    ProviderAccount, ProviderType, MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS,
    MIN_POLLING_INTERVAL_SECONDS,
};
use crate::providers::antigravity::fetch_antigravity_quota_from_home;
use crate::providers::claude::{fetch_claude_cli_quota_from_home, fetch_claude_quota};
use crate::providers::gemini::{fetch_gemini_cli_quota_from_home, LEGACY_OAUTH_PKCE_HINT};
use crate::providers::{
    compute_backoff_delay_seconds, ErrorDisposition, ProviderFetchError, MIN_BACKOFF_SECONDS,
};
use crate::storage::AppStorage;
use crate::tokens::pricing::embedded_pricing_catalog;
use crate::vault::CredentialVault;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;

pub const MANUAL_REFRESH_COOLDOWN_SECS: i64 = 5;
/// Claude Code (`cli_oauth`) manual refresh cooldown (T14.2): its usage endpoint rate-limits
/// aggressively, so repeated clicks must not burn the shared request budget.
pub const CLAUDE_CLI_MANUAL_REFRESH_COOLDOWN_SECS: i64 = 60;
const BACKGROUND_TICK_SECS: u64 = 5;

#[derive(Debug, Clone)]
pub enum PollOutcome {
    Fetched(AccountQuotaSnapshot),
    Skipped,
}

impl PollOutcome {
    pub fn into_snapshot(self) -> Option<AccountQuotaSnapshot> {
        match self {
            PollOutcome::Fetched(snap) => Some(snap),
            PollOutcome::Skipped => None,
        }
    }
}

struct FetchOutcome {
    snapshot: AccountQuotaSnapshot,
    discovered_org_id: Option<String>,
    discovered_plan_label: Option<String>,
    discovered_email: Option<String>,
}

/// Applies provider-discovered metadata onto `account` after a successful poll (B4 / D2):
/// - Replaces `None` or catalog placeholder plans (e.g., `"Claude Pro / Max"`) with the discovered
///   plan label and matching catalog monthly price, as long as the user has not customized the plan.
/// - Never overwrites user edits (`plan_customized == true`).
pub fn apply_discovered_metadata(
    account: &mut ProviderAccount,
    discovered_org: Option<String>,
    discovered_plan: Option<String>,
    discovered_email: Option<String>,
) {
    if let Some(org) = discovered_org {
        account.organization_id = Some(org);
    }
    if account.auth_method == AuthMethod::AntigravityLocal {
        if let Some(email) = discovered_email {
            account.email_or_identifier = Some(email);
        }
    }
    if account.plan_customized {
        return;
    }
    if let Some(plan) = discovered_plan {
        let catalog = embedded_pricing_catalog();
        let should_replace = account.auth_method == AuthMethod::AntigravityLocal
            || catalog.is_placeholder_plan(account.plan_label.as_deref());
        if should_replace {
            if let Some(preset) = catalog.find_preset_by_label(&plan) {
                account.monthly_subscription_usd = preset.monthly_usd;
            }
            account.plan_label = Some(plan);
        }
    }
}

/// `true` for Claude Code read-only connections, which poll `api.anthropic.com/api/oauth/usage`.
fn is_claude_cli(account: &ProviderAccount) -> bool {
    account.provider == ProviderType::Claude && account.auth_method == AuthMethod::CliOauth
}

/// Computes the effective polling interval for a given account (D7, T14.1, T14.2):
/// - No source polls more often than `MIN_POLLING_INTERVAL_SECONDS` (30s), even for a legacy
///   saved value below it.
/// - Claude Code (`cli_oauth`) polls at most every `MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS`
///   (5 min): `/api/oauth/usage` answers faster polling with long-lasting `429`s.
pub fn effective_polling_interval_seconds(
    account: &ProviderAccount,
    configured_interval_secs: u64,
) -> i64 {
    let base = configured_interval_secs.max(MIN_POLLING_INTERVAL_SECONDS);
    if is_claude_cli(account) {
        base.max(MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS) as i64
    } else {
        base as i64
    }
}

/// Minimum seconds between manual refreshes of `account` (5s; 60s for Claude Code).
pub fn manual_refresh_cooldown_seconds(account: &ProviderAccount) -> i64 {
    if is_claude_cli(account) {
        CLAUDE_CLI_MANUAL_REFRESH_COOLDOWN_SECS
    } else {
        MANUAL_REFRESH_COOLDOWN_SECS
    }
}

/// First delay of the escalating error backoff: never shorter than the source's polling floor,
/// so a Claude Code `429` waits 5 → 10 → 20 → 30 min instead of retrying every minute.
pub fn backoff_base_seconds(account: &ProviderAccount) -> u64 {
    if is_claude_cli(account) {
        MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS.max(MIN_BACKOFF_SECONDS)
    } else {
        MIN_BACKOFF_SECONDS
    }
}

/// Derives the visible polling schedule of one account (T13.1, `UI_DATA_SPEC.md` §7):
/// - `paused` when the account is disabled or `auth_expired` (background polling skips it).
/// - `backoff` when an active `backoffUntil` is later than the normal due time.
/// - otherwise `scheduled` at `lastAttemptAt + effectiveInterval` (or `now` before the first poll).
///
/// The background ticker runs every `BACKGROUND_TICK_SECS`, so the actual poll may start up to
/// that many seconds after `nextPollAt`.
pub fn compute_poll_status(
    account: &ProviderAccount,
    configured_interval_secs: u64,
    last_attempt_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> AccountPollStatus {
    let effective = effective_polling_interval_seconds(account, configured_interval_secs);
    let effective_u64 = effective.max(0) as u64;
    let paused = !account.enabled || account.auth_status == AuthStatus::AuthExpired;

    let (poll_state, next_poll_at) = if paused {
        (PollState::Paused, None)
    } else {
        let due = last_attempt_at
            .map(|last| last + ChronoDuration::seconds(effective))
            .unwrap_or(now);
        let backoff_until = account
            .backoff_until
            .as_deref()
            .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
            .map(|dt| dt.with_timezone(&Utc))
            .filter(|until| *until > now && *until > due);
        match backoff_until {
            Some(until) => (PollState::Backoff, Some(until)),
            None => (PollState::Scheduled, Some(due)),
        }
    };

    AccountPollStatus {
        account_id: account.account_id.clone(),
        configured_interval_seconds: configured_interval_secs,
        effective_interval_seconds: effective_u64,
        interval_floor_applied: effective_u64 > configured_interval_secs,
        last_attempt_at: last_attempt_at.map(|dt| dt.to_rfc3339()),
        next_poll_at: next_poll_at.map(|dt| dt.to_rfc3339()),
        poll_state,
        manual_refresh_cooldown_seconds: manual_refresh_cooldown_seconds(account).max(0) as u64,
    }
}

#[derive(Debug, Default, Clone)]
struct AccountRuntimePollState {
    consecutive_failures: u32,
    last_attempt_at: Option<DateTime<Utc>>,
    last_manual_at: Option<DateTime<Utc>>,
}

pub struct QuotaScheduler {
    http: reqwest::Client,
    runtime: Mutex<HashMap<String, AccountRuntimePollState>>,
}

impl QuotaScheduler {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .expect("failed to build reqwest client");
        Self {
            http,
            runtime: Mutex::new(HashMap::new()),
        }
    }

    /// Current polling schedule for every account in `state` (runtime only, never persisted).
    pub fn poll_statuses(
        &self,
        state: &PersistedState,
        now: DateTime<Utc>,
    ) -> Vec<AccountPollStatus> {
        let guard = self.runtime.lock().expect("scheduler mutex poisoned");
        state
            .accounts
            .iter()
            .map(|account| {
                let last_attempt = guard
                    .get(&account.account_id)
                    .and_then(|r| r.last_attempt_at);
                compute_poll_status(
                    account,
                    state.settings.polling_interval_seconds,
                    last_attempt,
                    now,
                )
            })
            .collect()
    }

    fn reset_failure_counter(&self, account_id: &str) {
        let mut guard = self.runtime.lock().expect("scheduler mutex poisoned");
        if let Some(entry) = guard.get_mut(account_id) {
            entry.consecutive_failures = 0;
        }
    }

    pub async fn poll_account(
        &self,
        account: ProviderAccount,
        is_manual: bool,
        storage: &AppStorage,
        vault: &dyn CredentialVault,
    ) -> PollOutcome {
        let home = resolve_user_home_dir().ok();
        self.poll_account_with_home(account, is_manual, storage, vault, home.as_deref())
            .await
    }

    pub async fn poll_account_with_home(
        &self,
        account: ProviderAccount,
        is_manual: bool,
        storage: &AppStorage,
        vault: &dyn CredentialVault,
        home_dir: Option<&Path>,
    ) -> PollOutcome {
        if !account.enabled {
            return PollOutcome::Skipped;
        }
        if !is_manual && account.auth_status == AuthStatus::AuthExpired {
            return PollOutcome::Skipped;
        }

        let now = Utc::now();

        // Enforce backoff window:
        // - During active 429 rate limiting, BOTH automatic and manual refreshes honor `Retry-After`
        //   (`backoff_until`) so clicks never reset or extend the server's rate-limit window (F2).
        // - For other error statuses, automatic polls honor backoff while manual refresh may retry.
        let honor_backoff = !is_manual || account.auth_status == AuthStatus::RateLimited;
        if honor_backoff {
            if let Some(backoff_str) = &account.backoff_until {
                if let Ok(until_dt) = DateTime::parse_from_rfc3339(backoff_str) {
                    if now < until_dt.with_timezone(&Utc) {
                        return PollOutcome::Skipped;
                    }
                }
            }
        }

        // Enforce the per-account manual refresh cooldown (5s; 60s for Claude Code `cli_oauth`).
        {
            let cooldown_secs = manual_refresh_cooldown_seconds(&account);
            let mut guard = self.runtime.lock().expect("scheduler mutex poisoned");
            let entry = guard.entry(account.account_id.clone()).or_default();
            if is_manual {
                if let Some(last_manual) = entry.last_manual_at {
                    if (now - last_manual).num_seconds() < cooldown_secs {
                        return PollOutcome::Skipped;
                    }
                }
                entry.last_manual_at = Some(now);
            }
            entry.last_attempt_at = Some(now);
        }

        // Branch on (provider, auth_method) BEFORE vault lookup:
        // - AntigravityLocal, Gemini CliOauth, and Claude CliOauth read local files directly with NO vault copy.
        // - Legacy Gemini OauthPkce is no longer supported (keep visible, pause polling).
        let fetch_result: Result<FetchOutcome, ProviderFetchError> =
            match (account.provider, account.auth_method) {
                (ProviderType::Gemini, AuthMethod::AntigravityLocal) => match home_dir {
                    Some(dir) => fetch_antigravity_quota_from_home(&account.account_id, dir)
                        .await
                        .map(|o| FetchOutcome {
                            snapshot: o.snapshot,
                            discovered_org_id: None,
                            discovered_plan_label: o.discovered_plan_label,
                            discovered_email: o.discovered_email,
                        }),
                    None => Err(ProviderFetchError::antigravity_not_running()),
                },
                (ProviderType::Gemini, AuthMethod::CliOauth) => match home_dir {
                    Some(dir) => {
                        fetch_gemini_cli_quota_from_home(&self.http, &account, dir, vault)
                            .await
                            .map(|o| FetchOutcome {
                                snapshot: o.snapshot,
                                discovered_org_id: None,
                                discovered_plan_label: o.discovered_plan_label,
                                discovered_email: None,
                            })
                    }
                    None => Err(ProviderFetchError::gemini_cli_not_ready()),
                },
                (ProviderType::Gemini, AuthMethod::OauthPkce) => Err(
                    ProviderFetchError::AuthExpired(LEGACY_OAUTH_PKCE_HINT.to_string()),
                ),
                (ProviderType::Claude, AuthMethod::CliOauth) => match home_dir {
                    Some(dir) => {
                        fetch_claude_cli_quota_from_home(&self.http, &account, dir, vault)
                            .await
                            .map(|o| FetchOutcome {
                                snapshot: o.snapshot,
                                discovered_org_id: o.discovered_org_id,
                                discovered_plan_label: o.discovered_plan_label,
                                discovered_email: None,
                            })
                    }
                    None => Err(ProviderFetchError::claude_cli_not_ready()),
                },
                (ProviderType::Claude, _) | (ProviderType::Gemini, AuthMethod::WebSession) => {
                    let creds = match vault.get_credentials(account.provider, &account.account_id) {
                        Ok(c) => c,
                        Err(e) => {
                            let mut updated = account.clone();
                            updated.auth_status = AuthStatus::AuthExpired;
                            let _ = storage.upsert_account(updated);
                            return PollOutcome::Fetched(self.mark_stale_snapshot(
                                storage,
                                &account,
                                format!("저장된 인증 정보가 없습니다: {e}"),
                            ));
                        }
                    };

                    fetch_claude_quota(&self.http, &account, &creds)
                        .await
                        .map(|o| FetchOutcome {
                            snapshot: o.snapshot,
                            discovered_org_id: o.discovered_org_id,
                            discovered_plan_label: o.discovered_plan_label,
                            discovered_email: None,
                        })
                }
            };

        match fetch_result {
            Ok(outcome) => {
                self.reset_failure_counter(&account.account_id);
                let mut updated = account.clone();
                updated.auth_status = AuthStatus::Active;
                updated.backoff_until = None;
                updated.last_success_at = Some(outcome.snapshot.fetched_at.clone());
                apply_discovered_metadata(
                    &mut updated,
                    outcome.discovered_org_id,
                    outcome.discovered_plan_label,
                    outcome.discovered_email,
                );
                let _ = storage.upsert_account(updated);
                let _ = storage.save_snapshot(outcome.snapshot.clone());
                PollOutcome::Fetched(outcome.snapshot)
            }
            Err(err) => {
                let (updated, error_message) =
                    self.account_after_failure(&account, &err, Utc::now());
                let _ = storage.upsert_account(updated);
                PollOutcome::Fetched(self.mark_stale_snapshot(storage, &account, error_message))
            }
        }
    }

    /// Applies a failed poll to `account` (status + `backoffUntil`) and advances its consecutive
    /// failure counter, which escalates the next backoff (`compute_backoff_delay_seconds`).
    fn account_after_failure(
        &self,
        account: &ProviderAccount,
        err: &ProviderFetchError,
        now: DateTime<Utc>,
    ) -> (ProviderAccount, String) {
        let attempt = {
            let mut guard = self.runtime.lock().expect("scheduler mutex poisoned");
            let entry = guard.entry(account.account_id.clone()).or_default();
            let cur = entry.consecutive_failures;
            entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
            cur
        };

        let mut updated = account.clone();
        let (disposition, error_message) = err.disposition();
        match disposition {
            ErrorDisposition::Backoff {
                status,
                retry_after_seconds,
            } => {
                let delay = compute_backoff_delay_seconds(
                    attempt,
                    retry_after_seconds,
                    backoff_base_seconds(account),
                );
                let until = now + ChronoDuration::seconds(delay as i64);
                updated.auth_status = status;
                updated.backoff_until = Some(until.to_rfc3339());
            }
            ErrorDisposition::AuthExpired => {
                updated.auth_status = AuthStatus::AuthExpired;
                updated.backoff_until = None;
            }
            ErrorDisposition::LocalSourceHint => {
                // Local/CLI source unavailable or rotated: stay Active, keep normal poll interval.
                self.reset_failure_counter(&account.account_id);
                updated.auth_status = AuthStatus::Active;
                updated.backoff_until = None;
            }
        }
        (updated, error_message)
    }

    pub async fn poll_all_due(
        &self,
        is_manual: bool,
        storage: &AppStorage,
        vault: &dyn CredentialVault,
    ) -> Vec<AccountQuotaSnapshot> {
        let home = resolve_user_home_dir().ok();
        self.poll_all_due_with_home(is_manual, storage, vault, home.as_deref())
            .await
    }

    pub async fn poll_all_due_with_home(
        &self,
        is_manual: bool,
        storage: &AppStorage,
        vault: &dyn CredentialVault,
        home_dir: Option<&Path>,
    ) -> Vec<AccountQuotaSnapshot> {
        let state = storage.get_state_snapshot();
        let configured_interval_secs = state.settings.polling_interval_seconds;
        let now = Utc::now();

        let mut results = Vec::new();
        for account in state.accounts {
            if !account.enabled {
                continue;
            }
            if !is_manual {
                let account_interval_secs =
                    effective_polling_interval_seconds(&account, configured_interval_secs);
                let is_due = {
                    let guard = self.runtime.lock().expect("scheduler mutex poisoned");
                    match guard
                        .get(&account.account_id)
                        .and_then(|r| r.last_attempt_at)
                    {
                        Some(last_dt) => (now - last_dt).num_seconds() >= account_interval_secs,
                        None => true,
                    }
                };
                if !is_due {
                    continue;
                }
            }
            if let PollOutcome::Fetched(snap) = self
                .poll_account_with_home(account, is_manual, storage, vault, home_dir)
                .await
            {
                results.push(snap);
            }
        }
        results
    }

    fn mark_stale_snapshot(
        &self,
        storage: &AppStorage,
        account: &ProviderAccount,
        error_message: String,
    ) -> AccountQuotaSnapshot {
        let existing = storage
            .get_state_snapshot()
            .snapshots
            .get(&account.account_id)
            .cloned();
        let stale = match existing {
            Some(mut snap) => {
                snap.is_stale = true;
                snap.error_message = Some(error_message);
                snap
            }
            None => AccountQuotaSnapshot::stale_empty(
                account.account_id.clone(),
                account.provider,
                Utc::now().to_rfc3339(),
                error_message,
            ),
        };
        let _ = storage.save_snapshot(stale.clone());
        stale
    }
}

impl Default for QuotaScheduler {
    fn default() -> Self {
        Self::new()
    }
}

pub fn spawn_background_polling_loop(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        // Initial poll shortly after startup
        tokio::time::sleep(Duration::from_secs(2)).await;
        let _ = poll_and_broadcast(&app, false, true).await;

        let mut ticker = tokio::time::interval(Duration::from_secs(BACKGROUND_TICK_SECS));
        loop {
            ticker.tick().await;
            let _ = poll_and_broadcast(&app, false, true).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{QuotaWindow, WindowKind};
    use crate::providers::antigravity::ANTIGRAVITY_NOT_RUNNING_HINT;
    use crate::providers::claude::CLAUDE_CLI_REFRESH_HINT;
    use crate::test_support::sample_account;
    use crate::vault::InMemoryVault;
    use tempfile::tempdir;

    #[tokio::test]
    async fn antigravity_not_running_keeps_last_snapshot_active_without_vault_or_backoff() {
        let state_dir = tempdir().unwrap();
        let fake_home = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();
        let scheduler = QuotaScheduler::new();

        let mut acct = sample_account(
            "agy-local-1",
            ProviderType::Gemini,
            "Antigravity",
            AuthMethod::AntigravityLocal,
        );
        acct.last_success_at = Some("2026-12-08T00:00:00Z".to_string());
        storage.upsert_account(acct.clone()).unwrap();
        storage
            .save_snapshot(AccountQuotaSnapshot {
                account_id: acct.account_id.clone(),
                provider: ProviderType::Gemini,
                fetched_at: "2026-12-08T00:00:00Z".to_string(),
                windows: vec![QuotaWindow {
                    window_id: "antigravity_gemini_pool_1".to_string(),
                    label: "Gemini 통합 한도".to_string(),
                    short_label: "Gemini".to_string(),
                    window_kind: WindowKind::Unknown,
                    cycle_duration_seconds: None,
                    used_percent: 33.0,
                    remaining_percent: 67.0,
                    resets_at: Some("2026-12-08T04:00:00Z".to_string()),
                    model_tag: Some("Gemini".to_string()),
                    extra_credits_used_usd: None,
                    extra_credits_limit_usd: None,
                }],
                peak_used_percent: 33.0,
                is_stale: false,
                error_message: None,
            })
            .unwrap();

        let snap = scheduler
            .poll_account_with_home(acct.clone(), true, &storage, &vault, Some(fake_home.path()))
            .await
            .into_snapshot()
            .unwrap();

        // Retains previous window data, marks stale with notice
        assert!(snap.is_stale);
        assert_eq!(
            snap.error_message.as_deref(),
            Some(ANTIGRAVITY_NOT_RUNNING_HINT)
        );
        assert_eq!(snap.windows.len(), 1);
        assert_eq!(snap.peak_used_percent, 33.0);

        // Account stays Active with NO backoff (never AuthExpired!)
        let persisted = storage.get_state_snapshot();
        let saved_acct = persisted
            .accounts
            .iter()
            .find(|a| a.account_id == "agy-local-1")
            .unwrap();
        assert_eq!(saved_acct.auth_status, AuthStatus::Active);
        assert_eq!(saved_acct.backoff_until, None);
    }

    #[tokio::test]
    async fn legacy_gemini_oauth_pkce_marks_auth_expired_with_unsupported_notice() {
        let state_dir = tempdir().unwrap();
        let fake_home = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();
        let scheduler = QuotaScheduler::new();

        let mut legacy_acct = sample_account(
            "g-legacy-pkce",
            ProviderType::Gemini,
            "Old Gemini",
            AuthMethod::OauthPkce,
        );
        legacy_acct.email_or_identifier = Some("user@example.com".to_string());
        storage.upsert_account(legacy_acct.clone()).unwrap();

        let snap = scheduler
            .poll_account_with_home(
                legacy_acct,
                true,
                &storage,
                &vault,
                Some(fake_home.path()),
            )
            .await
            .into_snapshot()
            .unwrap();

        assert!(snap.is_stale);
        assert!(snap
            .error_message
            .as_deref()
            .unwrap_or_default()
            .contains(LEGACY_OAUTH_PKCE_HINT));
        let persisted = storage.get_state_snapshot();
        let saved = persisted
            .accounts
            .iter()
            .find(|a| a.account_id == "g-legacy-pkce")
            .unwrap();
        assert_eq!(saved.auth_status, AuthStatus::AuthExpired);
    }

    #[tokio::test]
    async fn manual_refresh_honors_active_rate_limit_backoff_until() {
        let state_dir = tempdir().unwrap();
        let fake_home = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();
        let scheduler = QuotaScheduler::new();

        let backoff_until = (Utc::now() + ChronoDuration::minutes(30)).to_rfc3339();
        let mut rate_limited_acct = sample_account(
            "claude-rl-1",
            ProviderType::Claude,
            "Claude CLI",
            AuthMethod::CliOauth,
        );
        rate_limited_acct.auth_status = AuthStatus::RateLimited;
        rate_limited_acct.last_success_at = Some("2026-12-08T05:00:00Z".to_string());
        rate_limited_acct.backoff_until = Some(backoff_until.clone());
        storage.upsert_account(rate_limited_acct.clone()).unwrap();
        storage
            .save_snapshot(AccountQuotaSnapshot {
                account_id: "claude-rl-1".to_string(),
                provider: ProviderType::Claude,
                fetched_at: "2026-12-08T05:00:00Z".to_string(),
                windows: Vec::new(),
                peak_used_percent: 50.0,
                is_stale: true,
                error_message: Some("rate limited (HTTP 429)".to_string()),
            })
            .unwrap();

        // Even manual refresh MUST skip while rate_limited backoff_until is still in the future.
        let outcome = scheduler
            .poll_account_with_home(
                rate_limited_acct,
                true,
                &storage,
                &vault,
                Some(fake_home.path()),
            )
            .await;
        assert!(matches!(outcome, PollOutcome::Skipped));

        // B5: poll_all_due MUST return empty while accounts are in backoff (prevents 5s redraw/broadcast spam).
        let bg_updated = scheduler
            .poll_all_due_with_home(false, &storage, &vault, Some(fake_home.path()))
            .await;
        assert!(bg_updated.is_empty());

        let persisted = storage.get_state_snapshot();
        let saved = persisted
            .accounts
            .iter()
            .find(|a| a.account_id == "claude-rl-1")
            .unwrap();
        assert_eq!(saved.auth_status, AuthStatus::RateLimited);
        assert_eq!(saved.backoff_until.as_deref(), Some(backoff_until.as_str()));
        assert_eq!(
            persisted.snapshots["claude-rl-1"].error_message.as_deref(),
            Some("rate limited (HTTP 429)")
        );
    }

    #[tokio::test]
    async fn claude_cli_missing_or_expired_token_stays_active_with_hint_and_no_backoff() {
        let state_dir = tempdir().unwrap();
        let fake_home = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();
        let scheduler = QuotaScheduler::new();

        let acct = sample_account(
            "claude-cli-expired",
            ProviderType::Claude,
            "Claude CLI",
            AuthMethod::CliOauth,
        );
        storage.upsert_account(acct.clone()).unwrap();

        let snap = scheduler
            .poll_account_with_home(acct, true, &storage, &vault, Some(fake_home.path()))
            .await
            .into_snapshot()
            .unwrap();
        assert!(snap.is_stale);
        assert_eq!(snap.error_message.as_deref(), Some(CLAUDE_CLI_REFRESH_HINT));

        let persisted = storage.get_state_snapshot();
        let saved = persisted
            .accounts
            .iter()
            .find(|a| a.account_id == "claude-cli-expired")
            .unwrap();
        assert_eq!(saved.auth_status, AuthStatus::Active);
        assert_eq!(saved.backoff_until, None);
    }

    #[test]
    fn claude_code_polls_at_most_every_5_minutes_and_other_sources_at_30s() {
        let claude_cli = sample_account("id", ProviderType::Claude, "A", AuthMethod::CliOauth);
        let claude_web = sample_account("id", ProviderType::Claude, "A", AuthMethod::WebSession);
        let gemini_cli = sample_account("id", ProviderType::Gemini, "A", AuthMethod::CliOauth);
        let agy_local =
            sample_account("id", ProviderType::Gemini, "A", AuthMethod::AntigravityLocal);

        // Claude Code (`/api/oauth/usage`) is floored to 5 minutes for every selectable interval.
        assert_eq!(effective_polling_interval_seconds(&claude_cli, 30), 300);
        assert_eq!(effective_polling_interval_seconds(&claude_cli, 60), 300);
        assert_eq!(effective_polling_interval_seconds(&claude_cli, 180), 300);
        assert_eq!(effective_polling_interval_seconds(&claude_cli, 600), 600);
        // Every other source follows the selection (floor 30s).
        assert_eq!(effective_polling_interval_seconds(&claude_web, 30), 30);
        assert_eq!(effective_polling_interval_seconds(&gemini_cli, 30), 30);
        assert_eq!(effective_polling_interval_seconds(&agy_local, 30), 30);
        assert_eq!(effective_polling_interval_seconds(&agy_local, 180), 180);
        // Legacy values below the removed `15초` option are raised to 30s.
        assert_eq!(effective_polling_interval_seconds(&claude_web, 15), 30);
        assert_eq!(effective_polling_interval_seconds(&agy_local, 15), 30);
        assert_eq!(effective_polling_interval_seconds(&agy_local, 5), 30);

        assert_eq!(manual_refresh_cooldown_seconds(&claude_cli), 60);
        assert_eq!(manual_refresh_cooldown_seconds(&claude_web), 5);
        assert_eq!(manual_refresh_cooldown_seconds(&gemini_cli), 5);
        assert_eq!(backoff_base_seconds(&claude_cli), 300);
        assert_eq!(backoff_base_seconds(&claude_web), 60);
        assert_eq!(backoff_base_seconds(&agy_local), 60);
    }

    #[test]
    fn claude_code_429_with_zero_retry_after_escalates_from_the_5_minute_floor() {
        let scheduler = QuotaScheduler::new();
        let now = ts("2026-12-09T03:00:00Z");
        // Anthropic `/api/oauth/usage` answers `429` with `retry-after: 0`.
        let rate_limited = ProviderFetchError::RateLimited {
            retry_after_seconds: Some(0),
        };
        let backoff_secs = |acct: &ProviderAccount| {
            (ts(acct.backoff_until.as_deref().expect("backoffUntil")) - now).num_seconds()
        };

        let cli = sample_account("claude-cli-429", ProviderType::Claude, "C", AuthMethod::CliOauth);
        let (first, message) = scheduler.account_after_failure(&cli, &rate_limited, now);
        assert_eq!(first.auth_status, AuthStatus::RateLimited);
        assert_eq!(message, "rate limited (HTTP 429)");
        assert!((300..=315).contains(&backoff_secs(&first)));

        let (second, _) = scheduler.account_after_failure(&first, &rate_limited, now);
        assert!((600..=615).contains(&backoff_secs(&second)));
        let (third, _) = scheduler.account_after_failure(&second, &rate_limited, now);
        assert!((1200..=1215).contains(&backoff_secs(&third)));
        let (fourth, _) = scheduler.account_after_failure(&third, &rate_limited, now);
        assert!((1800..=1815).contains(&backoff_secs(&fourth)));
        let (fifth, _) = scheduler.account_after_failure(&fourth, &rate_limited, now);
        assert!((1800..=1815).contains(&backoff_secs(&fifth)));

        // A successful poll resets the escalation.
        scheduler.reset_failure_counter("claude-cli-429");
        let (after_success, _) = scheduler.account_after_failure(&fifth, &rate_limited, now);
        assert!((300..=315).contains(&backoff_secs(&after_success)));

        // Other remote sources start at 60s and also escalate despite `retry-after: 0`.
        let web = sample_account("claude-web-429", ProviderType::Claude, "W", AuthMethod::WebSession);
        let (web_first, _) = scheduler.account_after_failure(&web, &rate_limited, now);
        assert!((60..=75).contains(&backoff_secs(&web_first)));
        let (web_second, _) = scheduler.account_after_failure(&web_first, &rate_limited, now);
        assert!((120..=135).contains(&backoff_secs(&web_second)));
    }

    #[tokio::test]
    async fn claude_code_manual_refresh_waits_60s_while_other_sources_wait_5s() {
        let state_dir = tempdir().unwrap();
        let fake_home = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();
        let scheduler = QuotaScheduler::new();

        let cli = sample_account("claude-cli-cd", ProviderType::Claude, "C", AuthMethod::CliOauth);
        let agy = sample_account(
            "agy-cd",
            ProviderType::Gemini,
            "Antigravity",
            AuthMethod::AntigravityLocal,
        );
        storage.upsert_account(cli.clone()).unwrap();
        storage.upsert_account(agy.clone()).unwrap();

        // Both accounts were refreshed manually 10 seconds ago.
        {
            let mut guard = scheduler.runtime.lock().unwrap();
            for id in ["claude-cli-cd", "agy-cd"] {
                guard.entry(id.to_string()).or_default().last_manual_at =
                    Some(Utc::now() - ChronoDuration::seconds(10));
            }
        }

        let cli_outcome = scheduler
            .poll_account_with_home(cli, true, &storage, &vault, Some(fake_home.path()))
            .await;
        assert!(matches!(cli_outcome, PollOutcome::Skipped));

        let agy_outcome = scheduler
            .poll_account_with_home(agy, true, &storage, &vault, Some(fake_home.path()))
            .await;
        assert!(matches!(agy_outcome, PollOutcome::Fetched(_)));
    }

    fn ts(raw: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(raw)
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn poll_status_schedules_next_poll_from_last_attempt_and_reports_floor() {
        let now = ts("2026-12-09T03:00:10Z");
        let last = ts("2026-12-09T03:00:00Z");
        let claude = sample_account("c1", ProviderType::Claude, "A", AuthMethod::WebSession);
        let agy = sample_account("g1", ProviderType::Gemini, "B", AuthMethod::AntigravityLocal);

        // User picked 30s: every source polls at the selected interval.
        let c = compute_poll_status(&claude, 30, Some(last), now);
        assert_eq!(c.poll_state, PollState::Scheduled);
        assert_eq!(c.configured_interval_seconds, 30);
        assert_eq!(c.effective_interval_seconds, 30);
        assert!(!c.interval_floor_applied);
        assert_eq!(c.last_attempt_at.as_deref(), Some(last.to_rfc3339().as_str()));
        assert_eq!(
            c.next_poll_at.as_deref(),
            Some(ts("2026-12-09T03:00:30Z").to_rfc3339().as_str())
        );

        assert_eq!(c.manual_refresh_cooldown_seconds, 5);

        // A legacy 15s value (option removed in T14.1) is raised to 30s and reported as floored.
        let g = compute_poll_status(&agy, 15, Some(last), now);
        assert_eq!(g.effective_interval_seconds, 30);
        assert!(g.interval_floor_applied);
        assert_eq!(
            g.next_poll_at.as_deref(),
            Some(ts("2026-12-09T03:00:30Z").to_rfc3339().as_str())
        );

        // Claude Code (`cli_oauth`): 5-minute floor and 60s manual refresh cooldown.
        let cli = sample_account("c2", ProviderType::Claude, "C", AuthMethod::CliOauth);
        let s = compute_poll_status(&cli, 30, Some(last), now);
        assert_eq!(s.configured_interval_seconds, 30);
        assert_eq!(s.effective_interval_seconds, 300);
        assert!(s.interval_floor_applied);
        assert_eq!(s.manual_refresh_cooldown_seconds, 60);
        assert_eq!(
            s.next_poll_at.as_deref(),
            Some(ts("2026-12-09T03:05:00Z").to_rfc3339().as_str())
        );

        // 60s selection is above every floor.
        let c60 = compute_poll_status(&claude, 60, Some(last), now);
        assert_eq!(c60.effective_interval_seconds, 60);
        assert!(!c60.interval_floor_applied);

        // Before the first attempt the next poll is "now" (startup poll pending).
        let fresh = compute_poll_status(&claude, 30, None, now);
        assert_eq!(fresh.last_attempt_at, None);
        assert_eq!(fresh.next_poll_at.as_deref(), Some(now.to_rfc3339().as_str()));
    }

    #[test]
    fn poll_status_reports_backoff_and_paused_states() {
        let now = ts("2026-12-09T03:00:10Z");
        let last = ts("2026-12-09T03:00:00Z");

        let mut limited = sample_account("c1", ProviderType::Claude, "A", AuthMethod::WebSession);
        limited.auth_status = AuthStatus::RateLimited;
        limited.backoff_until = Some("2026-12-09T03:10:00+00:00".to_string());
        let s = compute_poll_status(&limited, 30, Some(last), now);
        assert_eq!(s.poll_state, PollState::Backoff);
        assert_eq!(
            s.next_poll_at.as_deref(),
            Some(ts("2026-12-09T03:10:00Z").to_rfc3339().as_str())
        );

        // An already-expired backoff falls back to the normal schedule.
        limited.backoff_until = Some("2026-12-09T03:00:05+00:00".to_string());
        let s = compute_poll_status(&limited, 30, Some(last), now);
        assert_eq!(s.poll_state, PollState::Scheduled);

        let mut expired = sample_account("c2", ProviderType::Claude, "B", AuthMethod::WebSession);
        expired.auth_status = AuthStatus::AuthExpired;
        let s = compute_poll_status(&expired, 30, Some(last), now);
        assert_eq!(s.poll_state, PollState::Paused);
        assert_eq!(s.next_poll_at, None);

        let mut disabled = sample_account("g1", ProviderType::Gemini, "C", AuthMethod::CliOauth);
        disabled.enabled = false;
        let s = compute_poll_status(&disabled, 30, None, now);
        assert_eq!(s.poll_state, PollState::Paused);
        assert_eq!(s.next_poll_at, None);
    }

    #[tokio::test]
    async fn poll_statuses_track_last_attempt_after_a_poll() {
        let state_dir = tempdir().unwrap();
        let fake_home = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();
        let scheduler = QuotaScheduler::new();

        let acct = sample_account(
            "agy-status-1",
            ProviderType::Gemini,
            "Antigravity",
            AuthMethod::AntigravityLocal,
        );
        storage.upsert_account(acct.clone()).unwrap();

        let before = scheduler.poll_statuses(&storage.get_state_snapshot(), Utc::now());
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].last_attempt_at, None);

        let started = Utc::now();
        let _ = scheduler
            .poll_all_due_with_home(false, &storage, &vault, Some(fake_home.path()))
            .await;

        let state = storage.get_state_snapshot();
        let after = scheduler.poll_statuses(&state, Utc::now());
        let status = &after[0];
        assert_eq!(status.account_id, "agy-status-1");
        assert_eq!(status.poll_state, PollState::Scheduled);
        let last = ts(status.last_attempt_at.as_deref().unwrap());
        assert!(last >= started - ChronoDuration::seconds(1));
        let next = ts(status.next_poll_at.as_deref().unwrap());
        assert_eq!(
            (next - last).num_seconds(),
            status.effective_interval_seconds as i64
        );
        assert_eq!(
            status.effective_interval_seconds,
            state.settings.polling_interval_seconds
        );
    }

    #[test]
    fn discovered_plan_replaces_claude_placeholder_without_overwriting_user_edits() {
        let mut acct = ProviderAccount::new_active(
            "claude-web-1".to_string(),
            ProviderType::Claude,
            "Personal".to_string(),
            Some("claude.ai Web Session".to_string()),
            None,
            AuthMethod::WebSession,
            Some("Claude Pro / Max".to_string()),
            20.0,
        );

        // Placeholder is replaced with discovered plan AND its catalog price ($100).
        apply_discovered_metadata(
            &mut acct,
            Some("org-1".to_string()),
            Some("Claude Max (5x)".to_string()),
            None,
        );
        assert_eq!(acct.organization_id.as_deref(), Some("org-1"));
        assert_eq!(acct.plan_label.as_deref(), Some("Claude Max (5x)"));
        assert_eq!(acct.monthly_subscription_usd, 100.0);

        // Once replaced with a non-placeholder plan or customized by user, discovery does not overwrite.
        acct.plan_label = Some("Company Custom".to_string());
        acct.monthly_subscription_usd = 45.0;
        acct.plan_customized = true;
        apply_discovered_metadata(&mut acct, None, Some("Claude Pro".to_string()), None);
        assert_eq!(acct.plan_label.as_deref(), Some("Company Custom"));
        assert_eq!(acct.monthly_subscription_usd, 45.0);
    }
}
