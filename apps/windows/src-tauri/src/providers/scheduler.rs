use crate::auth::resolve_user_home_dir;
use crate::diagnostics;
use crate::events::poll_and_broadcast;
use crate::models::{
    AccountPollStatus, AccountQuotaSnapshot, AuthMethod, AuthStatus, PersistedState, PollState,
    ProviderAccount, ProviderType, RefreshSkipReason, SkippedRefresh, MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS,
    MIN_POLLING_INTERVAL_SECONDS,
};
use crate::providers::antigravity::fetch_antigravity_quota_from_home;
use crate::providers::claude::{
    fetch_claude_cli_quota_from_home, fetch_claude_quota, ClaudeOrganizationOption,
};
use crate::providers::gemini::{
    fetch_gemini_cli_quota_from_home, GeminiPlanCache, LEGACY_OAUTH_PKCE_HINT,
};
use crate::providers::{
    compute_backoff_delay_seconds, ErrorDisposition, ProviderFetchError, MAX_BACKOFF_SECONDS,
    MIN_BACKOFF_SECONDS,
};
use crate::storage::AppStorage;
use crate::tokens::pricing::embedded_pricing_catalog;
use crate::vault::CredentialVault;
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use futures_util::stream::{self, StreamExt};
use std::collections::{HashMap, HashSet};
use std::future::Future;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use tauri::AppHandle;
use tokio::time::MissedTickBehavior;

pub const MANUAL_REFRESH_COOLDOWN_SECS: i64 = 5;
/// Claude Code (`cli_oauth`) manual refresh cooldown (T14.2): its usage endpoint rate-limits
/// aggressively, so repeated clicks must not burn the shared request budget.
pub const CLAUDE_CLI_MANUAL_REFRESH_COOLDOWN_SECS: i64 = 60;
const BACKGROUND_TICK_SECS: u64 = 5;
/// Accounts asked at the same time in one round (T25.6).
const MAX_CONCURRENT_POLLS: usize = 4;

#[derive(Debug, Clone)]
pub enum PollOutcome {
    Fetched(AccountQuotaSnapshot),
    /// Not asked now, for a reason the user should know after a manual refresh.
    Postponed(SkippedRefresh),
    /// Nothing to tell: the account is paused, was deleted or changed meanwhile.
    Skipped,
}

/// Outcomes of one round over all accounts.
#[derive(Debug, Default)]
pub struct PollRound {
    pub fetched: Vec<AccountQuotaSnapshot>,
    pub postponed: Vec<SkippedRefresh>,
}

impl PollRound {
    pub fn add(&mut self, outcome: PollOutcome) {
        match outcome {
            PollOutcome::Fetched(snapshot) => self.fetched.push(snapshot),
            PollOutcome::Postponed(skipped) => self.postponed.push(skipped),
            PollOutcome::Skipped => {}
        }
    }
}

#[cfg(test)]
impl PollOutcome {
    fn into_snapshot(self) -> Option<AccountQuotaSnapshot> {
        match self {
            PollOutcome::Fetched(snap) => Some(snap),
            _ => None,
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
/// - CLI connections also follow the discovered plan when the catalog has its price: their plan was
///   filled in at import, never chosen by the user (T22.6). Other tier names (Gemini Code Assist)
///   do not say what the user pays, so the import default stays.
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
        let preset = catalog.find_preset_by_label(&plan);
        let should_replace = match account.auth_method {
            AuthMethod::AntigravityLocal => true,
            AuthMethod::CliOauth => preset.is_some(),
            _ => catalog.is_placeholder_plan(account.plan_label.as_deref()),
        };
        if should_replace {
            set_plan(account, plan);
        }
    }
}

/// Sets the plan and, when the catalog knows it, its monthly price.
fn set_plan(account: &mut ProviderAccount, plan: String) {
    if let Some(preset) = embedded_pricing_catalog().find_preset_by_label(&plan) {
        account.monthly_subscription_usd = preset.monthly_usd;
    }
    account.plan_label = Some(plan);
}

/// Switches a web account to the organization the user chose, including its plan unless the user
/// edited the plan (T23.5).
pub fn apply_selected_organization(
    account: &mut ProviderAccount,
    organization: &ClaudeOrganizationOption,
) {
    account.organization_id = Some(organization.id.clone());
    if !account.plan_customized {
        if let Some(plan) = &organization.plan_label {
            set_plan(account, plan.clone());
        }
    }
}

/// `true` for Claude Code read-only connections, which poll `api.anthropic.com/api/oauth/usage`.
fn is_claude_cli(account: &ProviderAccount) -> bool {
    account.provider == ProviderType::Claude && account.auth_method == AuthMethod::CliOauth
}

/// Computes the effective polling interval for a given account (D7, T14.1, T14.2, T15.1):
/// - No source polls more often than `MIN_POLLING_INTERVAL_SECONDS` (30s), even for a legacy
///   saved value below it.
/// - Claude Code (`cli_oauth`) polls at most every `MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS`
///   (1 min): `/api/oauth/usage` answers faster polling with long-lasting `429`s.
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

/// Minimum backoff of `account`: never shorter than the source's own polling floor.
pub fn backoff_base_seconds(account: &ProviderAccount) -> u64 {
    if is_claude_cli(account) {
        MIN_CLAUDE_CLI_POLLING_INTERVAL_SECONDS.max(MIN_BACKOFF_SECONDS)
    } else {
        MIN_BACKOFF_SECONDS
    }
}

/// The end of the wait after a failure while it lasts. A computer clock that was put back must not
/// make the wait longer (T27.5): it is over when the last attempt lies in the future, or when more
/// is left than any wait may take (the last attempt is unknown after a restart).
fn active_backoff(
    account: &ProviderAccount,
    last_attempt_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> Option<DateTime<Utc>> {
    if last_attempt_at.is_some_and(|last| last > now) {
        return None;
    }
    let until = DateTime::parse_from_rfc3339(account.backoff_until.as_deref()?)
        .ok()?
        .with_timezone(&Utc);
    let longest = ChronoDuration::seconds(MAX_BACKOFF_SECONDS as i64);
    (until > now && until - now <= longest).then_some(until)
}

/// When background polling asks `account` next (T13.1, `UI_DATA_SPEC.md` §7):
/// - `paused` when the account is disabled or `auth_expired` (background polling skips it).
/// - `backoff` when an active `backoffUntil` is later than the normal due time.
/// - otherwise `scheduled` at `lastAttemptAt + effectiveInterval` (or `now` before the first poll and
///   after the computer clock was put back behind the last one).
fn next_poll(
    account: &ProviderAccount,
    configured_interval_secs: u64,
    last_attempt_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> (PollState, Option<DateTime<Utc>>) {
    if !account.enabled || account.auth_status == AuthStatus::AuthExpired {
        return (PollState::Paused, None);
    }
    let effective = effective_polling_interval_seconds(account, configured_interval_secs);
    let due = last_attempt_at
        .filter(|last| *last <= now)
        .map(|last| last + ChronoDuration::seconds(effective))
        .unwrap_or(now);
    match active_backoff(account, last_attempt_at, now).filter(|until| *until > due) {
        Some(until) => (PollState::Backoff, Some(until)),
        None => (PollState::Scheduled, Some(due)),
    }
}

/// The visible polling schedule of one account. The background ticker runs every
/// `BACKGROUND_TICK_SECS`, so the actual poll may start up to that many seconds after `nextPollAt`.
pub fn compute_poll_status(
    account: &ProviderAccount,
    configured_interval_secs: u64,
    last_attempt_at: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
) -> AccountPollStatus {
    let effective = effective_polling_interval_seconds(account, configured_interval_secs);
    let effective_u64 = effective.max(0) as u64;
    let (poll_state, next_poll_at) =
        next_poll(account, configured_interval_secs, last_attempt_at, now);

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

/// Applies a failed poll onto `account` in place (status + `backoffUntil`).
/// - `429`: fixed `max(Retry-After ?? 0, 60s, source floor) + jitter(0..15s)` (T15.1).
/// - `5xx` / network / parse: fixed `max(60s, source floor) + jitter(0..15s)` without `Retry-After`
///   (T16.1 / T17.9, user decisions). Neither grows with consecutive failures.
fn apply_failure_to_account(
    account: &mut ProviderAccount,
    err: &ProviderFetchError,
    now: DateTime<Utc>,
) -> String {
    let (disposition, error_message) = err.disposition();
    match disposition {
        ErrorDisposition::Backoff {
            status,
            retry_after_seconds,
        } => {
            let delay =
                compute_backoff_delay_seconds(retry_after_seconds, backoff_base_seconds(account));
            let until = now + ChronoDuration::seconds(delay as i64);
            account.auth_status = status;
            account.backoff_until = Some(until.to_rfc3339());
        }
        ErrorDisposition::AuthExpired => {
            account.auth_status = AuthStatus::AuthExpired;
            account.backoff_until = None;
        }
        ErrorDisposition::LocalSourceHint => {
            // Local/CLI source unavailable or rotated: stay Active, keep normal poll interval.
            account.auth_status = AuthStatus::Active;
            account.backoff_until = None;
        }
    }
    error_message
}

#[cfg(test)]
fn account_after_failure(
    account: &ProviderAccount,
    err: &ProviderFetchError,
    now: DateTime<Utc>,
) -> (ProviderAccount, String) {
    let mut updated = account.clone();
    let error_message = apply_failure_to_account(&mut updated, err, now);
    (updated, error_message)
}

fn postponed(
    account: &ProviderAccount,
    reason: RefreshSkipReason,
    retry_at: Option<DateTime<Utc>>,
) -> PollOutcome {
    PollOutcome::Postponed(SkippedRefresh {
        account_id: account.account_id.clone(),
        reason,
        retry_at: retry_at.map(|at| at.to_rfc3339()),
    })
}

/// Runs `task` for every item, at most `limit` at a time. `on_done` sees each result as soon as it
/// is ready; the returned results are in the order of `items`.
async fn run_bounded<T, O, F: Future<Output = O>>(
    items: Vec<T>,
    limit: usize,
    task: impl Fn(T) -> F,
    mut on_done: impl FnMut(&O),
) -> Vec<O> {
    let mut running = stream::iter(items.into_iter().enumerate())
        .map(|(index, item)| {
            let result = task(item);
            async move { (index, result.await) }
        })
        .buffer_unordered(limit);
    let mut done = Vec::new();
    while let Some((index, result)) = running.next().await {
        on_done(&result);
        done.push((index, result));
    }
    done.sort_by_key(|(index, _)| *index);
    done.into_iter().map(|(_, result)| result).collect()
}

#[derive(Debug, Default, Clone)]
struct AccountRuntimePollState {
    last_attempt_at: Option<DateTime<Utc>>,
    last_manual_at: Option<DateTime<Utc>>,
    /// Failure in the diagnostic log, so that a lasting one is written only once.
    logged_error: Option<String>,
}

pub struct QuotaScheduler {
    http: reqwest::Client,
    runtime: Mutex<HashMap<String, AccountRuntimePollState>>,
    in_flight: Mutex<HashSet<String>>,
    gemini_plan: GeminiPlanCache,
}

/// Marks one account as being polled; dropping it (also on cancellation) releases the account.
struct InFlightPoll<'a> {
    in_flight: &'a Mutex<HashSet<String>>,
    account_id: String,
}

impl Drop for InFlightPoll<'_> {
    fn drop(&mut self) {
        self.in_flight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&self.account_id);
    }
}

/// Client for provider requests. It follows the Windows proxy settings and trusts the certificates
/// of the Windows store besides the bundled ones, because company networks often need both (T27.1).
fn build_provider_client() -> reqwest::Client {
    // No provider answers with a redirect. Following one could send a session to another host.
    let builder = || {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect(reqwest::redirect::Policy::none())
    };
    builder()
        .build()
        .or_else(|err| {
            diagnostics::log(format_args!("Windows certificates not used: {err}"));
            builder().tls_built_in_native_certs(false).build()
        })
        .expect("failed to build reqwest client")
}

impl QuotaScheduler {
    pub fn new() -> Self {
        Self {
            http: build_provider_client(),
            runtime: Mutex::new(HashMap::new()),
            in_flight: Mutex::new(HashSet::new()),
            gemini_plan: GeminiPlanCache::default(),
        }
    }

    /// Claims `account_id` for one poll, or `None` while another poll of it is running (RS-5).
    fn begin_poll(&self, account_id: &str) -> Option<InFlightPoll<'_>> {
        let claimed = self
            .in_flight
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(account_id.to_string());
        claimed.then(|| InFlightPoll {
            in_flight: &self.in_flight,
            account_id: account_id.to_string(),
        })
    }

    /// Client for one-off requests of commands that need the same timeout and proxy settings.
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// Drops in-memory polling timestamps of an account: when it is deleted (RS-1), or to make the
    /// next background tick poll it.
    pub fn remove_account_runtime(&self, account_id: &str) {
        let mut guard = self.runtime.lock().expect("scheduler mutex poisoned");
        guard.remove(account_id);
    }

    /// Current polling schedule for every account in `state` (runtime only, never persisted).
    pub fn poll_statuses(&self, state: &PersistedState) -> Vec<AccountPollStatus> {
        let guard = self.runtime.lock().expect("scheduler mutex poisoned");
        // Read after the lock was taken, so that no attempt can be later unless the clock changed.
        let now = Utc::now();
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

        let last_attempt = self.last_attempt_at(&account.account_id);
        let now = Utc::now();

        // Enforce backoff window:
        // - During active 429 rate limiting, BOTH automatic and manual refreshes honor `Retry-After`
        //   (`backoff_until`) so clicks never reset or extend the server's rate-limit window (F2).
        // - For other error statuses, automatic polls honor backoff while manual refresh may retry.
        let honor_backoff = !is_manual || account.auth_status == AuthStatus::RateLimited;
        if honor_backoff {
            if let Some(until) = active_backoff(&account, last_attempt, now) {
                return postponed(&account, RefreshSkipReason::RateLimited, Some(until));
            }
        }

        // A manual refresh and the automatic poll never request the same account concurrently.
        // Checked before the cooldown so a skipped click does not consume it; the running poll
        // broadcasts its own result.
        let Some(_in_flight) = self.begin_poll(&account.account_id) else {
            return postponed(&account, RefreshSkipReason::InProgress, None);
        };

        // Enforce the per-account manual refresh cooldown (5s; 60s for Claude Code `cli_oauth`).
        {
            let cooldown_secs = manual_refresh_cooldown_seconds(&account);
            let mut guard = self.runtime.lock().expect("scheduler mutex poisoned");
            let entry = guard.entry(account.account_id.clone()).or_default();
            if is_manual {
                // One in the future is left from before the computer clock was put back.
                if let Some(last_manual) = entry.last_manual_at.filter(|last| *last <= now) {
                    let retry_at = last_manual + ChronoDuration::seconds(cooldown_secs);
                    if now < retry_at {
                        return postponed(&account, RefreshSkipReason::Cooldown, Some(retry_at));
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
                        let plan_cache = &self.gemini_plan;
                        fetch_gemini_cli_quota_from_home(&self.http, &account, dir, vault, plan_cache)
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
                    match vault.get_credentials(account.provider, &account.account_id) {
                        Ok(creds) => fetch_claude_quota(&self.http, &account, &creds)
                            .await
                            .map(|o| FetchOutcome {
                                snapshot: o.snapshot,
                                discovered_org_id: o.discovered_org_id,
                                discovered_plan_label: o.discovered_plan_label,
                                discovered_email: None,
                            }),
                        Err(err) => Err(err.into()),
                    }
                }
            };

        // The login or the organization was changed while this request ran, so the answer belongs to
        // the previous one. The change itself made the account due again.
        let source_changed = storage
            .find_account(&account.account_id)
            .is_some_and(|current| current.organization_id != account.organization_id);
        if source_changed {
            return PollOutcome::Skipped;
        }

        self.log_poll_result(&account, fetch_result.as_ref().err().map(|e| e.to_string()));
        match fetch_result {
            Ok(outcome) => {
                let fetched_at = outcome.snapshot.fetched_at.clone();
                let discovered_org_id = outcome.discovered_org_id;
                let discovered_plan_label = outcome.discovered_plan_label;
                let discovered_email = outcome.discovered_email;
                let updated = storage
                    .record_account(&account.account_id, |existing| {
                        existing.auth_status = AuthStatus::Active;
                        existing.backoff_until = None;
                        existing.last_success_at = Some(fetched_at);
                        apply_discovered_metadata(
                            existing,
                            discovered_org_id,
                            discovered_plan_label,
                            discovered_email,
                        );
                    });
                if updated.is_none() {
                    self.remove_account_runtime(&account.account_id);
                    return PollOutcome::Skipped;
                }
                if storage.record_snapshot(outcome.snapshot.clone()) {
                    PollOutcome::Fetched(outcome.snapshot)
                } else {
                    self.remove_account_runtime(&account.account_id);
                    PollOutcome::Skipped
                }
            }
            Err(err) => {
                let now = Utc::now();
                let mut error_message = String::new();
                let updated = storage
                    .record_account(&account.account_id, |existing| {
                        error_message = apply_failure_to_account(existing, &err, now);
                    });
                if updated.is_none() {
                    self.remove_account_runtime(&account.account_id);
                    return PollOutcome::Skipped;
                }
                match self.mark_stale_snapshot(storage, &account, error_message) {
                    Some(stale) => PollOutcome::Fetched(stale),
                    None => PollOutcome::Skipped,
                }
            }
        }
    }

    fn last_attempt_at(&self, account_id: &str) -> Option<DateTime<Utc>> {
        self.runtime
            .lock()
            .expect("scheduler mutex poisoned")
            .get(account_id)
            .and_then(|r| r.last_attempt_at)
    }

    /// Whether the automatic poll of `account` should run now.
    fn is_due(&self, account: &ProviderAccount, configured_interval_secs: u64) -> bool {
        let last_attempt = self.last_attempt_at(&account.account_id);
        let now = Utc::now();
        let (_, next) = next_poll(account, configured_interval_secs, last_attempt, now);
        next.is_some_and(|at| at <= now)
    }

    /// Polls every enabled account (manual) or every account that is due. A few accounts are asked
    /// at the same time, and `on_fetched` runs after each one whose stored values changed, so a slow
    /// account does not hold back the others. Rounds may overlap.
    pub async fn poll_all_due(
        &self,
        is_manual: bool,
        storage: &AppStorage,
        vault: &dyn CredentialVault,
        on_fetched: impl FnMut(),
    ) -> PollRound {
        let home = resolve_user_home_dir().ok();
        self.poll_all_due_with_home(is_manual, storage, vault, home.as_deref(), on_fetched)
            .await
    }

    pub async fn poll_all_due_with_home(
        &self,
        is_manual: bool,
        storage: &AppStorage,
        vault: &dyn CredentialVault,
        home_dir: Option<&Path>,
        mut on_fetched: impl FnMut(),
    ) -> PollRound {
        let state = storage.get_state_snapshot();
        let configured_interval_secs = state.settings.polling_interval_seconds;
        let account_ids: Vec<String> = state.accounts.into_iter().map(|a| a.account_id).collect();

        // Each account is read and checked when its turn comes: it may have been changed, deleted or
        // polled by an overlapping round while it waited.
        let poll = |account_id: String| async move {
            match storage.find_account(&account_id) {
                Some(account) if is_manual || self.is_due(&account, configured_interval_secs) => {
                    self.poll_account_with_home(account, is_manual, storage, vault, home_dir)
                        .await
                }
                _ => PollOutcome::Skipped,
            }
        };
        let outcomes = run_bounded(account_ids, MAX_CONCURRENT_POLLS, poll, |outcome| {
            if matches!(outcome, PollOutcome::Fetched(_)) {
                on_fetched();
            }
        })
        .await;

        let mut round = PollRound::default();
        for outcome in outcomes {
            round.add(outcome);
        }
        round
    }

    /// Writes the result to the diagnostic log when it differs from the previous poll.
    fn log_poll_result(&self, account: &ProviderAccount, error: Option<String>) {
        let mut guard = self.runtime.lock().expect("scheduler mutex poisoned");
        let Some(entry) = guard.get_mut(&account.account_id) else {
            return;
        };
        if entry.logged_error == error {
            return;
        }
        let short_id: String = account.account_id.chars().take(8).collect();
        diagnostics::log(format_args!(
            "poll {:?}/{:?} {short_id}: {}",
            account.provider,
            account.auth_method,
            error.as_deref().unwrap_or("works again")
        ));
        entry.logged_error = error;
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
            None => AccountQuotaSnapshot::stale_empty(
                account.account_id.clone(),
                account.provider,
                error_message,
            ),
        };
        if storage.record_snapshot(stale.clone()) {
            Some(stale)
        } else {
            self.remove_account_runtime(&account.account_id);
            None
        }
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

        let mut ticker = tokio::time::interval(Duration::from_secs(BACKGROUND_TICK_SECS));
        // One round after the computer slept, not one for every missed tick.
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            ticker.tick().await;
            // Not awaited: accounts that become due must not wait for a slow one.
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                poll_and_broadcast(&app, false, true).await;
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{QuotaWindow, WindowKind};
    use crate::providers::antigravity::ANTIGRAVITY_NOT_RUNNING_HINT;
    use crate::providers::claude::CLAUDE_CLI_REFRESH_HINT;
    use crate::test_support::{sample_account, serve_once};
    use crate::vault::{AccountCredentials, InMemoryVault, VaultError};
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
        assert!(storage.record_snapshot(AccountQuotaSnapshot {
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
            }));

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
        assert!(storage.record_snapshot(AccountQuotaSnapshot {
                account_id: "claude-rl-1".to_string(),
                provider: ProviderType::Claude,
                fetched_at: "2026-12-08T05:00:00Z".to_string(),
                windows: Vec::new(),
                peak_used_percent: 50.0,
                is_stale: true,
                error_message: Some("rate limited (HTTP 429)".to_string()),
            }));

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
        assert_eq!(
            skip_of(outcome),
            (RefreshSkipReason::RateLimited, Some(ts(&backoff_until)))
        );

        // B5: poll_all_due MUST return empty while accounts are in backoff (prevents 5s redraw/broadcast spam).
        let bg_updated = scheduler
            .poll_all_due_with_home(false, &storage, &vault, Some(fake_home.path()), || {})
            .await;
        assert!(bg_updated.fetched.is_empty());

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
        assert!(snap.fetched_at.is_empty());
        assert!(!snap.has_successful_fetch());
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
    fn claude_code_polls_at_most_every_minute_and_other_sources_at_30s() {
        let claude_cli = sample_account("id", ProviderType::Claude, "A", AuthMethod::CliOauth);
        let claude_web = sample_account("id", ProviderType::Claude, "A", AuthMethod::WebSession);
        let gemini_cli = sample_account("id", ProviderType::Gemini, "A", AuthMethod::CliOauth);
        let agy_local =
            sample_account("id", ProviderType::Gemini, "A", AuthMethod::AntigravityLocal);

        // Claude Code (`/api/oauth/usage`) is floored to 1 minute (T15.1).
        assert_eq!(effective_polling_interval_seconds(&claude_cli, 30), 60);
        assert_eq!(effective_polling_interval_seconds(&claude_cli, 60), 60);
        assert_eq!(effective_polling_interval_seconds(&claude_cli, 180), 180);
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
        assert_eq!(backoff_base_seconds(&claude_cli), 60);
        assert_eq!(backoff_base_seconds(&claude_web), 60);
        assert_eq!(backoff_base_seconds(&agy_local), 60);
    }

    #[test]
    fn repeated_429_and_5xx_retry_at_a_fixed_interval() {
        let now = ts("2026-12-09T03:00:00Z");
        // Anthropic `/api/oauth/usage` answers `429` with `retry-after: 0`.
        let rate_limited = ProviderFetchError::RateLimited {
            retry_after_seconds: Some(0),
        };
        let backoff_secs = |acct: &ProviderAccount| {
            (ts(acct.backoff_until.as_deref().expect("backoffUntil")) - now).num_seconds()
        };

        // Claude Code: every consecutive `429` waits the same 60s (+ jitter), no escalation.
        let mut cli =
            sample_account("claude-cli-429", ProviderType::Claude, "C", AuthMethod::CliOauth);
        for _ in 0..6 {
            let (next, message) = account_after_failure(&cli, &rate_limited, now);
            assert_eq!(next.auth_status, AuthStatus::RateLimited);
            assert_eq!(message, "요청 제한 (HTTP 429)");
            assert!((60..=75).contains(&backoff_secs(&next)));
            cli = next;
        }

        // A longer server `Retry-After` is still honored.
        let long_retry = ProviderFetchError::RateLimited {
            retry_after_seconds: Some(600),
        };
        let (waited, _) = account_after_failure(&cli, &long_retry, now);
        assert!((600..=615).contains(&backoff_secs(&waited)));

        // `5xx` and network errors also wait the same fixed 60s (+ jitter) every time (T16.1).
        let mut web =
            sample_account("claude-web-5xx", ProviderType::Claude, "W", AuthMethod::WebSession);
        let server_error = ProviderFetchError::ServerError(503);
        for _ in 0..6 {
            let (next, _) = account_after_failure(&web, &server_error, now);
            assert_eq!(next.auth_status, AuthStatus::Error);
            assert!((60..=75).contains(&backoff_secs(&next)));
            web = next;
        }
        let network = ProviderFetchError::Network("connection reset".to_string());
        for _ in 0..3 {
            let (next, _) = account_after_failure(&web, &network, now);
            assert!((60..=75).contains(&backoff_secs(&next)));
            web = next;
        }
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
        let (reason, retry_at) = skip_of(cli_outcome);
        assert_eq!(reason, RefreshSkipReason::Cooldown);
        let wait = (retry_at.unwrap() - Utc::now()).num_seconds();
        assert!((40..=50).contains(&wait), "60s cooldown, 10s passed: {wait}");

        let agy_outcome = scheduler
            .poll_account_with_home(agy, true, &storage, &vault, Some(fake_home.path()))
            .await;
        assert!(matches!(agy_outcome, PollOutcome::Fetched(_)));
    }

    fn skip_of(outcome: PollOutcome) -> (RefreshSkipReason, Option<DateTime<Utc>>) {
        match outcome {
            PollOutcome::Postponed(skipped) => {
                (skipped.reason, skipped.retry_at.as_deref().map(ts))
            }
            other => panic!("expected a postponed poll, got {other:?}"),
        }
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

        // Claude Code (`cli_oauth`): 1-minute floor and 60s manual refresh cooldown.
        let cli = sample_account("c2", ProviderType::Claude, "C", AuthMethod::CliOauth);
        let s = compute_poll_status(&cli, 30, Some(last), now);
        assert_eq!(s.configured_interval_seconds, 30);
        assert_eq!(s.effective_interval_seconds, 60);
        assert!(s.interval_floor_applied);
        assert_eq!(s.manual_refresh_cooldown_seconds, 60);
        assert_eq!(
            s.next_poll_at.as_deref(),
            Some(ts("2026-12-09T03:01:00Z").to_rfc3339().as_str())
        );
        // Selecting 60s or more needs no floor.
        assert!(!compute_poll_status(&cli, 60, Some(last), now).interval_floor_applied);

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

    #[test]
    fn clock_put_back_neither_stops_polling_nor_extends_a_backoff() {
        let now = ts("2026-12-09T03:00:00Z");
        let mut account = sample_account("c1", ProviderType::Claude, "A", AuthMethod::WebSession);
        let due_now = (PollState::Scheduled, Some(now));

        // The last attempt was made before the clock went back by three hours.
        let before_change = now + ChronoDuration::hours(3);
        assert_eq!(next_poll(&account, 30, Some(before_change), now), due_now);

        account.auth_status = AuthStatus::RateLimited;
        let until = before_change + ChronoDuration::seconds(60);
        account.backoff_until = Some(until.to_rfc3339());
        assert_eq!(next_poll(&account, 30, Some(before_change), now), due_now);
        assert_eq!(active_backoff(&account, Some(before_change), now), None);

        // After a restart only a wait that is too long to be real tells.
        assert_eq!(active_backoff(&account, None, now), Some(until));
        account.backoff_until = Some((now + ChronoDuration::hours(25)).to_rfc3339());
        assert_eq!(next_poll(&account, 30, None, now), due_now);
    }

    #[test]
    fn extreme_retry_after_waits_a_day() {
        let now = ts("2026-12-09T03:00:00Z");
        let account = sample_account("c1", ProviderType::Claude, "A", AuthMethod::WebSession);
        let err = ProviderFetchError::RateLimited {
            retry_after_seconds: Some(u64::MAX),
        };
        let (limited, _) = account_after_failure(&account, &err, now);
        let tomorrow = Some(now + ChronoDuration::days(1));
        assert_eq!(active_backoff(&limited, Some(now), now), tomorrow);
    }

    #[tokio::test]
    async fn manual_refresh_ignores_a_cooldown_from_before_a_clock_change() {
        let state_dir = tempdir().unwrap();
        let fake_home = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let scheduler = QuotaScheduler::new();
        let account =
            sample_account("agy", ProviderType::Gemini, "A", AuthMethod::AntigravityLocal);
        storage.upsert_account(account.clone()).unwrap();
        scheduler
            .runtime
            .lock()
            .unwrap()
            .entry("agy".to_string())
            .or_default()
            .last_manual_at = Some(Utc::now() + ChronoDuration::hours(3));

        let outcome = scheduler
            .poll_account_with_home(
                account,
                true,
                &storage,
                &InMemoryVault::new(),
                Some(fake_home.path()),
            )
            .await;
        assert!(matches!(outcome, PollOutcome::Fetched(_)));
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

        let before = scheduler.poll_statuses(&storage.get_state_snapshot());
        assert_eq!(before.len(), 1);
        assert_eq!(before[0].last_attempt_at, None);

        let started = Utc::now();
        let _ = scheduler
            .poll_all_due_with_home(false, &storage, &vault, Some(fake_home.path()), || {})
            .await;

        let state = storage.get_state_snapshot();
        let after = scheduler.poll_statuses(&state);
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

    #[test]
    fn selected_organization_brings_its_plan_unless_the_user_edited_it() {
        let team = ClaudeOrganizationOption {
            id: "team-org".to_string(),
            name: Some("Team".to_string()),
            plan_label: Some("Claude Team".to_string()),
        };
        let mut acct =
            sample_account("web-1", ProviderType::Claude, "Web", AuthMethod::WebSession);
        apply_selected_organization(&mut acct, &team);
        assert_eq!(acct.organization_id.as_deref(), Some("team-org"));
        assert_eq!(acct.plan_label.as_deref(), Some("Claude Team"));
        assert_eq!(acct.monthly_subscription_usd, 30.0);

        let unknown_plan = ClaudeOrganizationOption {
            id: "other-org".to_string(),
            plan_label: None,
            ..team.clone()
        };
        apply_selected_organization(&mut acct, &unknown_plan);
        assert_eq!(acct.organization_id.as_deref(), Some("other-org"));
        assert_eq!(acct.plan_label.as_deref(), Some("Claude Team"));

        acct.plan_label = Some("Company".to_string());
        acct.plan_customized = true;
        apply_selected_organization(&mut acct, &team);
        assert_eq!(acct.plan_label.as_deref(), Some("Company"));
    }

    #[test]
    fn cli_accounts_follow_the_discovered_plan_until_the_user_edits_it() {
        let discover = |acct: &mut ProviderAccount, plan: &str| {
            apply_discovered_metadata(acct, None, Some(plan.to_string()), None);
            (acct.plan_label.clone().unwrap(), acct.monthly_subscription_usd)
        };

        let mut claude =
            sample_account("cli-1", ProviderType::Claude, "CLI", AuthMethod::CliOauth);
        assert_eq!(
            discover(&mut claude, "Claude Max (20x)"),
            ("Claude Max (20x)".to_string(), 200.0)
        );

        let mut gemini =
            sample_account("cli-2", ProviderType::Gemini, "CLI", AuthMethod::CliOauth);
        assert_eq!(
            discover(&mut gemini, "Gemini Code Assist for individuals"),
            ("Google AI Pro".to_string(), 19.99)
        );
        assert_eq!(
            discover(&mut gemini, "Google AI Ultra"),
            ("Google AI Ultra".to_string(), 249.99)
        );

        gemini.plan_customized = true;
        assert_eq!(
            discover(&mut gemini, "Google AI Pro"),
            ("Google AI Ultra".to_string(), 249.99)
        );

        // A plan picked at web login stays.
        let mut web =
            sample_account("web-1", ProviderType::Claude, "Web", AuthMethod::WebSession);
        assert_eq!(
            discover(&mut web, "Claude Pro"),
            ("Claude Max (5x)".to_string(), 100.0)
        );
    }

    #[tokio::test]
    async fn provider_requests_do_not_follow_redirects() {
        let status = "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/elsewhere";
        let (url, server) = serve_once("/usage", status, "").await;
        let answer = build_provider_client().get(url).send().await.unwrap();
        assert_eq!(answer.status().as_u16(), 302);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn bounded_run_reports_fast_results_first_and_keeps_the_order() {
        let running = std::cell::Cell::new(0);
        let peak = std::cell::Cell::new(0);
        let mut seen = Vec::new();
        let results = run_bounded(
            vec![120u64, 10, 40, 20],
            2,
            |delay_ms| {
                let (running, peak) = (&running, &peak);
                async move {
                    running.set(running.get() + 1);
                    peak.set(peak.get().max(running.get()));
                    tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                    running.set(running.get() - 1);
                    delay_ms
                }
            },
            |delay_ms| seen.push(*delay_ms),
        )
        .await;

        assert_eq!(peak.get(), 2);
        assert_eq!(seen, [10, 40, 20, 120]);
        assert_eq!(results, [120, 10, 40, 20]);
    }

    #[tokio::test]
    async fn round_reports_each_result_and_leaves_out_accounts_that_are_not_due() {
        let state_dir = tempdir().unwrap();
        let fake_home = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();
        let scheduler = QuotaScheduler::new();
        for id in ["a", "b", "paused"] {
            let mut acct = sample_account(id, ProviderType::Gemini, id, AuthMethod::AntigravityLocal);
            acct.enabled = id != "paused";
            storage.upsert_account(acct).unwrap();
        }

        let mut reported = 0;
        let round = scheduler
            .poll_all_due_with_home(false, &storage, &vault, Some(fake_home.path()), || {
                reported += 1;
            })
            .await;
        assert_eq!(round.fetched.len(), 2);
        assert_eq!(reported, 2);

        let logged = scheduler.runtime.lock().unwrap()["a"].logged_error.clone();
        assert!(logged.unwrap().contains("not running"), "the cause is kept for the log");

        // Polled just now, so the next (or an overlapping) round asks nobody.
        let next = scheduler
            .poll_all_due_with_home(false, &storage, &vault, Some(fake_home.path()), || {
                panic!("nothing is due")
            })
            .await;
        assert!(next.fetched.is_empty() && next.postponed.is_empty());
    }

    #[tokio::test]
    async fn poll_is_skipped_while_the_same_account_is_already_being_polled() {
        let state_dir = tempdir().unwrap();
        let fake_home = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();
        let scheduler = QuotaScheduler::new();
        let [busy, other] = ["busy", "other"].map(|id| {
            let acct = sample_account(
                id,
                ProviderType::Gemini,
                id,
                AuthMethod::AntigravityLocal,
            );
            storage.upsert_account(acct.clone()).unwrap();
            acct
        });
        let poll = |acct: &ProviderAccount, is_manual: bool| {
            scheduler.poll_account_with_home(
                acct.clone(),
                is_manual,
                &storage,
                &vault,
                Some(fake_home.path()),
            )
        };

        let running = scheduler.begin_poll("busy").expect("first poll claims the account");
        for is_manual in [true, false] {
            let skipped = skip_of(poll(&busy, is_manual).await);
            assert_eq!(skipped, (RefreshSkipReason::InProgress, None));
        }
        assert!(
            !scheduler.runtime.lock().unwrap().contains_key("busy"),
            "a skipped poll must not record an attempt or start the manual cooldown"
        );
        assert!(matches!(poll(&other, true).await, PollOutcome::Fetched(_)));

        // Released when the running poll ends, and again after a normal poll.
        drop(running);
        assert!(matches!(poll(&busy, true).await, PollOutcome::Fetched(_)));
        assert!(scheduler.begin_poll("busy").is_some());
    }

    /// A Credential Manager that refuses every call.
    struct LockedVault;

    impl CredentialVault for LockedVault {
        fn put_credentials(
            &self,
            _: ProviderType,
            _: &str,
            _: &AccountCredentials,
        ) -> Result<(), VaultError> {
            Err(VaultError::Keyring("locked".to_string()))
        }

        fn get_credentials(&self, _: ProviderType, _: &str) -> Result<AccountCredentials, VaultError> {
            Err(VaultError::Keyring("locked".to_string()))
        }

        fn delete_credentials(&self, _: ProviderType, _: &str) -> Result<(), VaultError> {
            Err(VaultError::Keyring("locked".to_string()))
        }
    }

    #[tokio::test]
    async fn locked_credential_store_is_a_temporary_failure_and_a_missing_login_is_not() {
        let state_dir = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let web = sample_account("web", ProviderType::Claude, "Web", AuthMethod::WebSession);
        storage.upsert_account(web.clone()).unwrap();
        // Not manual: a new scheduler has no cooldown, and an expired login would be skipped.
        let poll = |vault: Box<dyn CredentialVault>| {
            let account = storage.find_account("web").unwrap();
            let storage = &storage;
            async move {
                QuotaScheduler::new()
                    .poll_account_with_home(account, false, storage, vault.as_ref(), None)
                    .await
                    .into_snapshot()
                    .expect("the card is updated")
            }
        };

        let before = Utc::now();
        let snapshot = poll(Box::new(LockedVault)).await;
        assert_eq!(
            snapshot.error_message.as_deref(),
            Some("보안 저장소를 일시적으로 사용할 수 없음")
        );
        let saved = storage.find_account("web").unwrap();
        assert_eq!(saved.auth_status, AuthStatus::Error);
        let until = active_backoff(&saved, None, before).expect("retries on its own");
        assert!((until - before).num_seconds() >= MIN_BACKOFF_SECONDS as i64);

        storage
            .record_account("web", |account| account.backoff_until = None)
            .unwrap();
        let snapshot = poll(Box::new(InMemoryVault::new())).await;
        assert_eq!(
            snapshot.error_message.as_deref(),
            Some("암호화 저장소에 인증 정보가 없습니다.")
        );
        let saved = storage.find_account("web").unwrap();
        assert_eq!(saved.auth_status, AuthStatus::AuthExpired);
        assert_eq!(saved.backoff_until, None);
    }

    #[tokio::test]
    async fn poll_does_not_resurrect_deleted_account_and_drops_runtime_entry() {
        let state_dir = tempdir().unwrap();
        let fake_home = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();
        let scheduler = QuotaScheduler::new();

        // Case 1: CLI/local failure path after the account was deleted.
        let cli = sample_account("deleted-cli", ProviderType::Claude, "CLI", AuthMethod::CliOauth);
        storage.upsert_account(cli.clone()).unwrap();
        storage.remove_account("deleted-cli").unwrap();

        let cli_outcome = scheduler
            .poll_account_with_home(cli, true, &storage, &vault, Some(fake_home.path()))
            .await;
        assert!(matches!(cli_outcome, PollOutcome::Skipped));
        assert!(storage.list_accounts().is_empty());
        assert!(storage.get_state_snapshot().snapshots.is_empty());
        assert!(!scheduler.runtime.lock().unwrap().contains_key("deleted-cli"));

        // Case 2: WebSession missing-vault path after the account was deleted.
        let web = sample_account("deleted-web", ProviderType::Claude, "Web", AuthMethod::WebSession);
        storage.upsert_account(web.clone()).unwrap();
        storage.remove_account("deleted-web").unwrap();

        let web_outcome = scheduler
            .poll_account_with_home(web, true, &storage, &vault, Some(fake_home.path()))
            .await;
        assert!(matches!(web_outcome, PollOutcome::Skipped));
        assert!(storage.list_accounts().is_empty());
        assert!(storage.get_state_snapshot().snapshots.is_empty());
        assert!(!scheduler.runtime.lock().unwrap().contains_key("deleted-web"));
    }

    #[tokio::test]
    async fn poll_preserves_concurrent_rename_disable_and_plan_edits() {
        let state_dir = tempdir().unwrap();
        let fake_home = tempdir().unwrap();
        let storage = AppStorage::with_base_dir(state_dir.path().to_path_buf()).unwrap();
        let vault = InMemoryVault::new();
        let scheduler = QuotaScheduler::new();

        let stale_clone = sample_account(
            "edited-cli",
            ProviderType::Claude,
            "Before Rename",
            AuthMethod::CliOauth,
        );
        storage.upsert_account(stale_clone.clone()).unwrap();

        // Simulate user renaming, disabling, and customizing plan while a poll using `stale_clone` is running.
        storage
            .update_account("edited-cli", |a| {
                a.alias = "After Rename".to_string();
                a.enabled = false;
                a.plan_label = Some("Team Custom".to_string());
                a.monthly_subscription_usd = 30.0;
                a.plan_customized = true;
            })
            .unwrap();

        let outcome = scheduler
            .poll_account_with_home(stale_clone, true, &storage, &vault, Some(fake_home.path()))
            .await;
        assert!(matches!(outcome, PollOutcome::Fetched(_)));

        let saved = storage.find_account("edited-cli").expect("still exists");
        assert_eq!(saved.alias, "After Rename");
        assert!(!saved.enabled);
        assert_eq!(saved.plan_label.as_deref(), Some("Team Custom"));
        assert_eq!(saved.monthly_subscription_usd, 30.0);
        assert!(saved.plan_customized);

        // An organization chosen while the request ran: the answer belongs to the previous one.
        let before_choice = saved.clone();
        storage
            .update_account("edited-cli", |a| {
                a.organization_id = Some("chosen".to_string())
            })
            .unwrap();
        let outcome = scheduler
            .poll_account_with_home(before_choice, true, &storage, &vault, Some(fake_home.path()))
            .await;
        assert!(matches!(outcome, PollOutcome::Skipped));

        // Explicit runtime cleanup clears scheduler history.
        assert!(scheduler.runtime.lock().unwrap().contains_key("edited-cli"));
        scheduler.remove_account_runtime("edited-cli");
        assert!(!scheduler.runtime.lock().unwrap().contains_key("edited-cli"));
    }
}
