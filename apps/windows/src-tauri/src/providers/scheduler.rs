use crate::models::{AccountQuotaSnapshot, AuthStatus, ProviderAccount, ProviderType};
use crate::providers::claude::fetch_claude_quota;
use crate::providers::gemini::fetch_gemini_quota;
use crate::providers::{compute_backoff_delay_seconds, ProviderFetchError};
use crate::storage::AppStorage;
use crate::vault::CredentialVault;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

const MANUAL_REFRESH_COOLDOWN_SECS: i64 = 15;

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
        if !account.enabled {
            return None;
        }
        if !is_manual && account.auth_status == AuthStatus::AuthExpired {
            return None;
        }

        let now = Utc::now();

        // Enforce backoff window unless user explicitly triggered a manual refresh after auth fix
        if !is_manual {
            if let Some(backoff_str) = &account.backoff_until {
                if let Ok(until_dt) = DateTime::parse_from_rfc3339(backoff_str) {
                    if now < until_dt.with_timezone(&Utc) {
                        return storage
                            .get_state_snapshot()
                            .snapshots
                            .get(&account.account_id)
                            .cloned();
                    }
                }
            }
        }

        // Enforce 15s manual refresh cooldown per account
        {
            let mut guard = self.runtime.lock().expect("scheduler mutex poisoned");
            let entry = guard.entry(account.account_id.clone()).or_default();
            if is_manual {
                if let Some(last_manual) = entry.last_manual_at {
                    if (now - last_manual).num_seconds() < MANUAL_REFRESH_COOLDOWN_SECS {
                        return storage
                            .get_state_snapshot()
                            .snapshots
                            .get(&account.account_id)
                            .cloned();
                    }
                }
                entry.last_manual_at = Some(now);
            }
            entry.last_attempt_at = Some(now);
        }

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

        let fetch_result = match account.provider {
            ProviderType::Claude => fetch_claude_quota(&self.http, &account, &creds)
                .await
                .map(|o| (o.snapshot, o.discovered_org_id, o.discovered_plan_label)),
            ProviderType::Gemini => fetch_gemini_quota(&self.http, &account, &creds, vault)
                .await
                .map(|o| (o.snapshot, None, o.discovered_plan_label)),
        };

        match fetch_result {
            Ok((snapshot, discovered_org, discovered_plan)) => {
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
                if let Some(org) = discovered_org {
                    updated.organization_id = Some(org);
                }
                if updated.plan_label.is_none() {
                    updated.plan_label = discovered_plan;
                }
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
        let interval_secs = state.settings.polling_interval_seconds.max(60) as i64;
        let now = Utc::now();

        let mut results = Vec::new();
        for account in state.accounts {
            if !account.enabled {
                continue;
            }
            if !is_manual {
                let is_due = {
                    let guard = self.runtime.lock().expect("scheduler mutex poisoned");
                    match guard
                        .get(&account.account_id)
                        .and_then(|r| r.last_attempt_at)
                    {
                        Some(last_dt) => (now - last_dt).num_seconds() >= interval_secs,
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

        let mut ticker = tokio::time::interval(Duration::from_secs(15));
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
