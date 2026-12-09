use crate::auth::resolve_user_home_dir;
use crate::models::{
    AccountQuotaSnapshot, AuthMethod, AuthStatus, ProviderAccount, ProviderType,
    MIN_POLLING_INTERVAL_SECONDS, MIN_REMOTE_CLAUDE_POLLING_INTERVAL_SECONDS,
};
use crate::providers::antigravity::fetch_antigravity_quota_from_home;
use crate::providers::claude::{
    fetch_claude_cli_quota_from_home, fetch_claude_quota, CLAUDE_CLI_REFRESH_HINT,
};
use crate::providers::gemini::{
    fetch_gemini_cli_quota_from_home, GEMINI_CLI_REFRESH_HINT, LEGACY_OAUTH_PKCE_HINT,
};
use crate::providers::{compute_backoff_delay_seconds, ProviderFetchError};
use crate::storage::AppStorage;
use crate::tokens::pricing::embedded_pricing_catalog;
use crate::vault::CredentialVault;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

const MANUAL_REFRESH_COOLDOWN_SECS: i64 = 5;
const BACKGROUND_TICK_SECS: u64 = 5;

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

/// Computes the effective polling interval for a given account (D7):
/// - Remote Claude quota endpoints (`web_session` and `cli_oauth`) never poll more often than 30s,
///   even if the user selected 15s globally.
/// - Local sources (Antigravity, Gemini CLI) follow the user's configured interval (floor 15s).
pub fn effective_polling_interval_seconds(
    account: &ProviderAccount,
    configured_interval_secs: u64,
) -> i64 {
    let base = configured_interval_secs.max(MIN_POLLING_INTERVAL_SECONDS);
    if account.provider == ProviderType::Claude {
        base.max(MIN_REMOTE_CLAUDE_POLLING_INTERVAL_SECONDS) as i64
    } else {
        base as i64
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

    pub async fn poll_account(
        &self,
        account: ProviderAccount,
        is_manual: bool,
        storage: &AppStorage,
        vault: &dyn CredentialVault,
    ) -> Option<AccountQuotaSnapshot> {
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
    ) -> Option<AccountQuotaSnapshot> {
        if !account.enabled {
            return None;
        }
        if !is_manual && account.auth_status == AuthStatus::AuthExpired {
            return None;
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
                        return None;
                    }
                }
            }
        }

        // Enforce 5s manual refresh cooldown per account
        {
            let mut guard = self.runtime.lock().expect("scheduler mutex poisoned");
            let entry = guard.entry(account.account_id.clone()).or_default();
            if is_manual {
                if let Some(last_manual) = entry.last_manual_at {
                    if (now - last_manual).num_seconds() < MANUAL_REFRESH_COOLDOWN_SECS {
                        return None;
                    }
                }
                entry.last_manual_at = Some(now);
            }
            entry.last_attempt_at = Some(now);
        }

        // Branch on (provider, auth_method) BEFORE vault lookup:
        // - AntigravityLocal, Gemini CliOauth, and Claude CliOauth read local files directly with NO vault copy.
        // - Legacy Gemini OauthPkce is no longer supported (keep visible, pause polling).
        let fetch_result: Result<
            (AccountQuotaSnapshot, Option<String>, Option<String>, Option<String>),
            ProviderFetchError,
        > = match (account.provider, account.auth_method) {
            (ProviderType::Gemini, AuthMethod::AntigravityLocal) => match home_dir {
                Some(dir) => fetch_antigravity_quota_from_home(&account.account_id, dir)
                    .await
                    .map(|o| {
                        (
                            o.snapshot,
                            None,
                            o.discovered_plan_label,
                            o.discovered_email,
                        )
                    }),
                None => Err(ProviderFetchError::SourceNotRunning(
                    crate::providers::antigravity::ANTIGRAVITY_NOT_RUNNING_HINT.to_string(),
                )),
            },
            (ProviderType::Gemini, AuthMethod::CliOauth) => match home_dir {
                Some(dir) => {
                    fetch_gemini_cli_quota_from_home(&self.http, &account, dir, vault)
                        .await
                        .map(|o| (o.snapshot, None, o.discovered_plan_label, None))
                }
                None => Err(ProviderFetchError::SourceNotRunning(
                    GEMINI_CLI_REFRESH_HINT.to_string(),
                )),
            },
            (ProviderType::Gemini, AuthMethod::OauthPkce) => Err(
                ProviderFetchError::AuthExpired(LEGACY_OAUTH_PKCE_HINT.to_string()),
            ),
            (ProviderType::Claude, AuthMethod::CliOauth) => match home_dir {
                Some(dir) => {
                    fetch_claude_cli_quota_from_home(&self.http, &account, dir, vault)
                        .await
                        .map(|o| (o.snapshot, o.discovered_org_id, o.discovered_plan_label, None))
                }
                None => Err(ProviderFetchError::SourceNotRunning(
                    CLAUDE_CLI_REFRESH_HINT.to_string(),
                )),
            },
            (ProviderType::Claude, _) | (ProviderType::Gemini, AuthMethod::WebSession) => {
                let creds = match vault.get_credentials(account.provider, &account.account_id) {
                    Ok(c) => c,
                    Err(e) => {
                        let mut updated = account.clone();
                        updated.auth_status = AuthStatus::AuthExpired;
                        let _ = storage.upsert_account(updated);
                        return self.mark_stale_snapshot(
                            storage,
                            &account,
                            format!("저장된 인증 정보가 없습니다: {e}"),
                        );
                    }
                };

                fetch_claude_quota(&self.http, &account, &creds)
                    .await
                    .map(|o| (o.snapshot, o.discovered_org_id, o.discovered_plan_label, None))
            }
        };

        match fetch_result {
            Ok((snapshot, discovered_org, discovered_plan, discovered_email)) => {
                {
                    let mut guard = self.runtime.lock().expect("scheduler mutex poisoned");
                    if let Some(entry) = guard.get_mut(&account.account_id) {
                        entry.consecutive_failures = 0;
                    }
                }
                let mut updated = account.clone();
                updated.auth_status = AuthStatus::Active;
                updated.backoff_until = None;
                updated.last_success_at = Some(snapshot.fetched_at.clone());
                apply_discovered_metadata(
                    &mut updated,
                    discovered_org,
                    discovered_plan,
                    discovered_email,
                );
                let _ = storage.upsert_account(updated);
                let _ = storage.save_snapshot(snapshot.clone());
                Some(snapshot)
            }
            Err(err) => {
                let attempt = {
                    let mut guard = self.runtime.lock().expect("scheduler mutex poisoned");
                    let entry = guard.entry(account.account_id.clone()).or_default();
                    let cur = entry.consecutive_failures;
                    entry.consecutive_failures = entry.consecutive_failures.saturating_add(1);
                    cur
                };

                let mut updated = account.clone();
                let error_message = match &err {
                    ProviderFetchError::RateLimited {
                        retry_after_seconds,
                    } => {
                        let delay = compute_backoff_delay_seconds(attempt, *retry_after_seconds);
                        let until = now + ChronoDuration::seconds(delay as i64);
                        updated.auth_status = AuthStatus::RateLimited;
                        updated.backoff_until = Some(until.to_rfc3339());
                        err.to_string()
                    }
                    ProviderFetchError::ServerError(_) => {
                        let delay = compute_backoff_delay_seconds(attempt, None);
                        let until = now + ChronoDuration::seconds(delay as i64);
                        updated.auth_status = AuthStatus::Error;
                        updated.backoff_until = Some(until.to_rfc3339());
                        err.to_string()
                    }
                    ProviderFetchError::AuthExpired(_) => {
                        updated.auth_status = AuthStatus::AuthExpired;
                        updated.backoff_until = None;
                        err.to_string()
                    }
                    ProviderFetchError::SourceNotRunning(msg)
                    | ProviderFetchError::LocalUnauthorized(msg) => {
                        // Local source unavailable or CSRF rotated: stay Active, keep normal poll interval.
                        {
                            let mut guard = self.runtime.lock().expect("scheduler mutex poisoned");
                            if let Some(entry) = guard.get_mut(&account.account_id) {
                                entry.consecutive_failures = 0;
                            }
                        }
                        updated.auth_status = AuthStatus::Active;
                        updated.backoff_until = None;
                        msg.clone()
                    }
                    ProviderFetchError::Network(_) | ProviderFetchError::Parse(_) => {
                        let delay = compute_backoff_delay_seconds(attempt, None);
                        let until = now + ChronoDuration::seconds(delay as i64);
                        updated.auth_status = AuthStatus::Error;
                        updated.backoff_until = Some(until.to_rfc3339());
                        err.to_string()
                    }
                };
                let _ = storage.upsert_account(updated);
                self.mark_stale_snapshot(storage, &account, error_message)
            }
        }
    }

    pub async fn poll_all_due(
        &self,
        is_manual: bool,
        storage: &AppStorage,
        vault: &dyn CredentialVault,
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
            if let Some(snap) = self.poll_account(account, is_manual, storage, vault).await {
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
    ) -> Option<AccountQuotaSnapshot> {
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
            None => AccountQuotaSnapshot {
                account_id: account.account_id.clone(),
                provider: account.provider,
                fetched_at: Utc::now().to_rfc3339(),
                windows: Vec::new(),
                peak_used_percent: 0.0,
                is_stale: true,
                error_message: Some(error_message),
            },
        };
        let _ = storage.save_snapshot(stale.clone());
        Some(stale)
    }
}

impl Default for QuotaScheduler {
    fn default() -> Self {
        Self::new()
    }
}

pub fn spawn_background_polling_loop(
    app: AppHandle,
    scheduler: Arc<QuotaScheduler>,
    storage: Arc<AppStorage>,
    vault: Arc<dyn CredentialVault>,
) {
    tauri::async_runtime::spawn(async move {
        // Initial poll shortly after startup
        tokio::time::sleep(Duration::from_secs(2)).await;
        let initial = scheduler
            .poll_all_due(false, storage.as_ref(), vault.as_ref())
            .await;
        if !initial.is_empty() {
            let snap = storage.get_state_snapshot();
            crate::tray::refresh_tray_from_state(&app, &snap);
            let _ = app.emit("usagepulse://quotas-updated", snap);
        }

        let mut ticker = tokio::time::interval(Duration::from_secs(BACKGROUND_TICK_SECS));
        loop {
            ticker.tick().await;
            let updated = scheduler
                .poll_all_due(false, storage.as_ref(), vault.as_ref())
                .await;
            if !updated.is_empty() {
                let snap = storage.get_state_snapshot();
                crate::tray::refresh_tray_from_state(&app, &snap);
                let _ = app.emit("usagepulse://quotas-updated", snap);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{QuotaWindow, WindowKind};
    use crate::providers::antigravity::ANTIGRAVITY_NOT_RUNNING_HINT;
    use crate::vault::InMemoryVault;
    use tempfile::tempdir;

    #[tokio::test]
    async fn antigravity_not_running_keeps_last_snapshot_active_without_vault_or_backoff() {
        let state_dir = tempdir().unwrap();
        let fake_home = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();
        let scheduler = QuotaScheduler::new();

        let acct = ProviderAccount {
            account_id: "agy-local-1".to_string(),
            provider: ProviderType::Gemini,
            alias: "Antigravity".to_string(),
            email_or_identifier: None,
            organization_id: None,
            auth_method: AuthMethod::AntigravityLocal,
            plan_label: Some("Google AI Pro".to_string()),
            monthly_subscription_usd: 19.99,
            plan_customized: false,
            enabled: true,
            auth_status: AuthStatus::Active,
            created_at: Utc::now().to_rfc3339(),
            last_success_at: Some("2026-12-08T00:00:00Z".to_string()),
            backoff_until: None,
        };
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

        let legacy_acct = ProviderAccount {
            account_id: "g-legacy-pkce".to_string(),
            provider: ProviderType::Gemini,
            alias: "Old Gemini".to_string(),
            email_or_identifier: Some("user@example.com".to_string()),
            organization_id: None,
            auth_method: AuthMethod::OauthPkce,
            plan_label: Some("Google AI Pro".to_string()),
            monthly_subscription_usd: 19.99,
            plan_customized: false,
            enabled: true,
            auth_status: AuthStatus::Active,
            created_at: Utc::now().to_rfc3339(),
            last_success_at: None,
            backoff_until: None,
        };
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
        let rate_limited_acct = ProviderAccount {
            account_id: "claude-rl-1".to_string(),
            provider: ProviderType::Claude,
            alias: "Claude CLI".to_string(),
            email_or_identifier: None,
            organization_id: None,
            auth_method: AuthMethod::CliOauth,
            plan_label: Some("Claude Max (5x)".to_string()),
            monthly_subscription_usd: 100.0,
            plan_customized: false,
            enabled: true,
            auth_status: AuthStatus::RateLimited,
            created_at: Utc::now().to_rfc3339(),
            last_success_at: Some("2026-12-08T05:00:00Z".to_string()),
            backoff_until: Some(backoff_until.clone()),
        };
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
        assert!(outcome.is_none());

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

        let acct = ProviderAccount {
            account_id: "claude-cli-expired".to_string(),
            provider: ProviderType::Claude,
            alias: "Claude CLI".to_string(),
            email_or_identifier: None,
            organization_id: None,
            auth_method: AuthMethod::CliOauth,
            plan_label: Some("Claude Max (5x)".to_string()),
            monthly_subscription_usd: 100.0,
            plan_customized: false,
            enabled: true,
            auth_status: AuthStatus::Active,
            created_at: Utc::now().to_rfc3339(),
            last_success_at: None,
            backoff_until: None,
        };
        storage.upsert_account(acct.clone()).unwrap();

        let snap = scheduler
            .poll_account_with_home(acct, true, &storage, &vault, Some(fake_home.path()))
            .await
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
    fn remote_claude_polling_enforces_30s_floor_while_local_sources_keep_15s() {
        let make = |provider: ProviderType, auth_method: AuthMethod| ProviderAccount {
            account_id: "id".to_string(),
            provider,
            alias: "A".to_string(),
            email_or_identifier: None,
            organization_id: None,
            auth_method,
            plan_label: None,
            monthly_subscription_usd: 20.0,
            plan_customized: false,
            enabled: true,
            auth_status: AuthStatus::Active,
            created_at: "2026-12-09T00:00:00Z".to_string(),
            last_success_at: None,
            backoff_until: None,
        };

        let claude_cli = make(ProviderType::Claude, AuthMethod::CliOauth);
        let claude_web = make(ProviderType::Claude, AuthMethod::WebSession);
        let agy_local = make(ProviderType::Gemini, AuthMethod::AntigravityLocal);

        assert_eq!(effective_polling_interval_seconds(&claude_cli, 15), 30);
        assert_eq!(effective_polling_interval_seconds(&claude_web, 15), 30);
        assert_eq!(effective_polling_interval_seconds(&claude_cli, 60), 60);
        assert_eq!(effective_polling_interval_seconds(&agy_local, 15), 15);
        assert_eq!(effective_polling_interval_seconds(&agy_local, 5), 15);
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
