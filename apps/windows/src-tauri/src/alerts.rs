use crate::models::{
    AccountQuotaSnapshot, AuthMethod, AuthStatus, PersistedState, ProviderAccount, ProviderType,
    QuotaWindow, WindowKind,
};
use crate::quota_display::{evaluate_threshold, format_short_local_time, ThresholdLevel};
use crate::reset_time::normalize_reset_iso;
use crate::storage::AppStorage;
use chrono::{DateTime, Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const MAX_FIRED_ALERT_KEYS: usize = 500;
const WARNING_ALERT_PERCENT: u32 = 70;
const CRITICAL_ALERT_PERCENT: u32 = 85;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArmedResetWindow {
    pub account_id: String,
    pub account_alias: String,
    pub provider: ProviderType,
    pub window_id: String,
    pub window_label: String,
    pub window_kind: WindowKind,
    pub resets_at: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AlertState {
    #[serde(default)]
    pub fired_keys: Vec<String>,
    #[serde(default)]
    pub armed_resets: HashMap<String, ArmedResetWindow>,
    /// One-shot auth-expiry dedup set per `accountId` (`UI_DATA_SPEC.md` §8.5, T19.3).
    #[serde(default)]
    pub auth_expired_notified_accounts: HashSet<String>,
}

impl AlertState {
    pub fn has_fired(&self, key: &str) -> bool {
        self.fired_keys.iter().any(|existing| existing == key)
    }

    pub fn mark_fired_if_new(&mut self, key: String) -> bool {
        if self.has_fired(&key) {
            return false;
        }
        self.fired_keys.push(key);
        if self.fired_keys.len() > MAX_FIRED_ALERT_KEYS {
            let overflow = self.fired_keys.len() - MAX_FIRED_ALERT_KEYS;
            self.fired_keys.drain(0..overflow);
        }
        true
    }

    /// Forgets that `key` fired. Returns `true` when it was recorded.
    fn clear_fired(&mut self, key: &str) -> bool {
        let before = self.fired_keys.len();
        self.fired_keys.retain(|existing| existing != key);
        self.fired_keys.len() != before
    }

    /// Collapses the per-poll duplicates that versions before T22.9 saved for one reset cycle, so
    /// the running cycle is not announced again after the update.
    pub fn normalize_saved_cycles(&mut self) {
        let mut seen = HashSet::new();
        self.fired_keys = std::mem::take(&mut self.fired_keys)
            .iter()
            .map(|key| normalize_saved_key(key))
            .filter(|key| seen.insert(key.clone()))
            .collect();
        for armed in self.armed_resets.values_mut() {
            armed.resets_at = normalize_reset_iso(&armed.resets_at);
        }
    }

    /// Forgets the cycles waiting for a "reset completed" alert. After a new login or another
    /// organization they belong to limits this account no longer shows.
    pub fn disarm_account(&mut self, account_id: &str) -> bool {
        let before = self.armed_resets.len();
        self.armed_resets
            .retain(|_, armed| armed.account_id != account_id);
        self.armed_resets.len() != before
    }

    pub fn remove_account(&mut self, account_id: &str) -> bool {
        let removed_armed = self.disarm_account(account_id);
        let removed_auth = self.auth_expired_notified_accounts.remove(account_id);
        removed_armed || removed_auth
    }

    pub fn has_due_armed_reset(&self, now: DateTime<Utc>) -> bool {
        self.armed_resets.values().any(|armed| {
            DateTime::parse_from_rfc3339(&armed.resets_at)
                .map(|dt| now >= dt.with_timezone(&Utc))
                .unwrap_or(true)
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingDesktopAlert {
    pub dedup_key: String,
    pub title: String,
    pub body: String,
}

/// Returns `true` when the account-wide weekly quota (`seven_day` / `antigravity_gemini_weekly`
/// or any untagged `Weekly7d` window) has reached `100%` (`UI_DATA_SPEC.md` §8).
/// Model-specific weekly sub-caps (e.g. `seven_day_opus`) do not block the full `5h` session.
pub fn is_weekly_cap_exhausted(snapshot: &AccountQuotaSnapshot) -> bool {
    snapshot.windows.iter().any(|w| {
        w.window_kind == WindowKind::Weekly7d
            && (w.model_tag.is_none()
                || w.window_id == "seven_day"
                || w.window_id == "antigravity_gemini_weekly")
            && w.used_percent >= 100.0
    })
}

/// Suppresses `5h` alerts while the account-wide `7d` cap is exhausted (`>= 100%`).
pub fn is_window_suppressed_by_weekly_cap(
    window: &QuotaWindow,
    snapshot: &AccountQuotaSnapshot,
) -> bool {
    window.window_kind == WindowKind::Rolling5h && is_weekly_cap_exhausted(snapshot)
}

pub fn build_threshold_dedup_key(
    account_id: &str,
    window_id: &str,
    resets_at: Option<&str>,
    threshold_percent: u32,
) -> String {
    let cycle_key = resets_at.map_or_else(|| "static".to_string(), normalize_reset_iso);
    format!("{account_id}:{window_id}:{cycle_key}:{threshold_percent}")
}

pub fn build_reset_dedup_key(account_id: &str, window_id: &str, resets_at: &str) -> String {
    format!(
        "reset_done:{account_id}:{window_id}:{}",
        normalize_reset_iso(resets_at)
    )
}

/// Rewrites a key saved before T22.9 (raw sub-second reset time) to the current format.
fn normalize_saved_key(key: &str) -> String {
    let (prefix, rest) = match key.strip_prefix("reset_done:") {
        Some(rest) => ("reset_done:", rest),
        None => ("", key),
    };
    let mut parts = rest.splitn(3, ':');
    let (Some(account_id), Some(window_id), Some(cycle)) =
        (parts.next(), parts.next(), parts.next())
    else {
        return key.to_string();
    };
    let (cycle, threshold) = match cycle.rsplit_once(':') {
        Some((cycle, pct)) if prefix.is_empty() => (cycle, format!(":{pct}")),
        _ => (cycle, String::new()),
    };
    format!(
        "{prefix}{account_id}:{window_id}:{}{threshold}",
        normalize_reset_iso(cycle)
    )
}

pub fn build_auth_expired_dedup_key(account_id: &str) -> String {
    format!("auth_expired:{account_id}")
}

fn armed_window_key(account_id: &str, window_id: &str) -> String {
    format!("{account_id}:{window_id}")
}

fn format_alert_reset_label<Tz: TimeZone>(resets_at: Option<&str>, now: &DateTime<Tz>) -> String
where
    Tz::Offset: std::fmt::Display,
{
    resets_at
        .and_then(|raw| DateTime::parse_from_rfc3339(raw).ok())
        .map(|dt| format_short_local_time(&dt.with_timezone(&now.timezone()), now))
        .unwrap_or_else(|| "시각 미정".to_string())
}

fn build_reset_completed_alert(armed: &ArmedResetWindow, dedup_key: String) -> PendingDesktopAlert {
    PendingDesktopAlert {
        dedup_key,
        title: format!(
            "[한도 리셋 완료] {} ({})",
            armed.account_alias,
            armed.provider.display_title()
        ),
        body: format!(
            "{} 주기가 초기화되었습니다. 지금 다시 사용할 수 있습니다.",
            armed.window_label
        ),
    }
}

/// Pure alert evaluation implementing `UI_DATA_SPEC.md` §8 (70%/85% threshold alerts, `>= 70%`
/// reset-completed alerts, and `5h` suppression while `7d` is at `100%`).
/// Returns `(alerts_to_dispatch, state_mutated)`.
pub fn evaluate_alerts_at<Tz: TimeZone>(
    state: &PersistedState,
    alert_state: &mut AlertState,
    now: DateTime<Tz>,
) -> (Vec<PendingDesktopAlert>, bool)
where
    Tz::Offset: std::fmt::Display,
{
    let now_utc = now.with_timezone(&Utc);
    let mut alerts = Vec::new();
    let mut dirty = false;

    let enabled_accounts: HashMap<&str, &ProviderAccount> = state
        .accounts
        .iter()
        .filter(|a| a.enabled)
        .map(|a| (a.account_id.as_str(), a))
        .collect();

    // 1. Prune armed resets for deleted or disabled accounts so they never fire later,
    //    and prune auth-expiry dedup markers for deleted accounts.
    let all_account_ids: HashSet<&str> = state
        .accounts
        .iter()
        .map(|a| a.account_id.as_str())
        .collect();
    let before_auth_notified = alert_state.auth_expired_notified_accounts.len();
    alert_state
        .auth_expired_notified_accounts
        .retain(|id| all_account_ids.contains(id.as_str()));
    if alert_state.auth_expired_notified_accounts.len() != before_auth_notified {
        dirty = true;
    }

    let enabled_ids: HashSet<&str> = enabled_accounts.keys().copied().collect();
    let before_armed = alert_state.armed_resets.len();
    alert_state
        .armed_resets
        .retain(|_, armed| enabled_ids.contains(armed.account_id.as_str()));
    if alert_state.armed_resets.len() != before_armed {
        dirty = true;
    }

    // 1b. One-shot auth-expiry alert for enabled `web_session` accounts (`UI_DATA_SPEC.md` §8.5, T19.3).
    for acct in state.accounts.iter().filter(|a| a.enabled) {
        if acct.auth_method != AuthMethod::WebSession {
            continue;
        }
        match acct.auth_status {
            AuthStatus::AuthExpired => {
                if alert_state
                    .auth_expired_notified_accounts
                    .insert(acct.account_id.clone())
                {
                    dirty = true;
                    alerts.push(PendingDesktopAlert {
                        dedup_key: build_auth_expired_dedup_key(&acct.account_id),
                        title: format!(
                            "[인증 만료] {} ({})",
                            acct.alias,
                            acct.provider.display_title()
                        ),
                        body: "세션이 만료되어 자동 갱신이 중지되었습니다. 계정 관리에서 다시 로그인해 주세요."
                            .to_string(),
                    });
                }
            }
            AuthStatus::Active => {
                if alert_state
                    .auth_expired_notified_accounts
                    .remove(&acct.account_id)
                {
                    dirty = true;
                }
            }
            AuthStatus::RateLimited | AuthStatus::Error => {}
        }
    }

    // Track per-account weekly cap exhaustion for Part B wall-clock checks.
    let mut weekly_exhausted_by_account: HashMap<&str, bool> = HashMap::new();

    // 2. Evaluate fresh snapshots for threshold alerts, cycle-rollover resets, and arming new cycles.
    for acct in state.accounts.iter().filter(|a| a.enabled) {
        let Some(snap) = state.snapshots.get(&acct.account_id) else {
            continue;
        };
        let weekly_exhausted = is_weekly_cap_exhausted(snap);
        weekly_exhausted_by_account.insert(acct.account_id.as_str(), weekly_exhausted);

        if snap.is_stale {
            continue;
        }

        for win in &snap.windows {
            let arm_key = armed_window_key(&acct.account_id, &win.window_id);

            if is_window_suppressed_by_weekly_cap(win, snap) {
                if alert_state.armed_resets.remove(&arm_key).is_some() {
                    dirty = true;
                }
                continue;
            }

            let level = evaluate_threshold(win.used_percent);

            // Windows without a reset time (Extra usage) have no next cycle that would re-arm
            // their alerts: dropping below 70% (monthly renewal, raised limit) does it instead.
            if win.resets_at.is_none() && level == ThresholdLevel::Normal {
                for pct in [WARNING_ALERT_PERCENT, CRITICAL_ALERT_PERCENT] {
                    let key = build_threshold_dedup_key(&acct.account_id, &win.window_id, None, pct);
                    dirty |= alert_state.clear_fired(&key);
                }
            }

            // 2a. Threshold alerts (70% Warning / 85% Critical)
            if state.settings.threshold_alerts_enabled {
                let alert_spec = match level {
                    ThresholdLevel::Warning => Some((WARNING_ALERT_PERCENT, "주의")),
                    ThresholdLevel::Critical => Some((CRITICAL_ALERT_PERCENT, "경고")),
                    ThresholdLevel::Normal => None,
                };
                if let Some((alert_pct, level_ko)) = alert_spec {
                    let dedup_key = build_threshold_dedup_key(
                        &acct.account_id,
                        &win.window_id,
                        win.resets_at.as_deref(),
                        alert_pct,
                    );
                    if alert_state.mark_fired_if_new(dedup_key.clone()) {
                        dirty = true;
                        if level == ThresholdLevel::Critical {
                            let warn_key = build_threshold_dedup_key(
                                &acct.account_id,
                                &win.window_id,
                                win.resets_at.as_deref(),
                                WARNING_ALERT_PERCENT,
                            );
                            alert_state.mark_fired_if_new(warn_key);
                        }
                        let rounded_used = win.used_percent.round() as u32;
                        let reset_label = format_alert_reset_label(win.resets_at.as_deref(), &now);
                        alerts.push(PendingDesktopAlert {
                            dedup_key,
                            title: format!(
                                "[{level_ko} {alert_pct}% 도달] {} ({}) · {}",
                                acct.alias,
                                acct.provider.display_title(),
                                win.short_label
                            ),
                            body: format!(
                                "{} {}% 사용 중 · 리셋: {}",
                                win.label, rounded_used, reset_label
                            ),
                        });
                    }
                }
            }

            // 2b. If an armed cycle rolled over to a different `resets_at`, fire reset-completed once.
            if let Some(existing_armed) = alert_state.armed_resets.get(&arm_key).cloned() {
                let rolled_over = win
                    .resets_at
                    .as_deref()
                    .map(|cur| {
                        normalize_reset_iso(cur) != normalize_reset_iso(&existing_armed.resets_at)
                    })
                    .unwrap_or(true);
                if rolled_over {
                    alert_state.armed_resets.remove(&arm_key);
                    dirty = true;
                    if state.settings.reset_completed_alerts_enabled {
                        let reset_key = build_reset_dedup_key(
                            &existing_armed.account_id,
                            &existing_armed.window_id,
                            &existing_armed.resets_at,
                        );
                        if alert_state.mark_fired_if_new(reset_key.clone()) {
                            alerts.push(build_reset_completed_alert(&existing_armed, reset_key));
                        }
                    }
                }
            }

            // 2c. Arm reset-completed tracking only when window reached >= 70% with a future `resets_at`.
            if level != ThresholdLevel::Normal {
                if let Some(resets_at) = win.resets_at.as_deref() {
                    if let Ok(reset_dt) = DateTime::parse_from_rfc3339(resets_at) {
                        if reset_dt.with_timezone(&Utc) > now_utc {
                            let next_armed = ArmedResetWindow {
                                account_id: acct.account_id.clone(),
                                account_alias: acct.alias.clone(),
                                provider: acct.provider,
                                window_id: win.window_id.clone(),
                                window_label: win.label.clone(),
                                window_kind: win.window_kind,
                                resets_at: normalize_reset_iso(resets_at),
                            };
                            if alert_state.armed_resets.get(&arm_key) != Some(&next_armed) {
                                alert_state.armed_resets.insert(arm_key, next_armed);
                                dirty = true;
                            }
                        }
                    }
                }
            }
        }
    }

    // 3. Wall-clock reset completion check for armed windows whose `resets_at` has now passed.
    let mut due_keys: Vec<String> = alert_state
        .armed_resets
        .iter()
        .filter_map(|(key, armed)| {
            let is_due = DateTime::parse_from_rfc3339(&armed.resets_at)
                .map(|dt| now_utc >= dt.with_timezone(&Utc))
                .unwrap_or(true);
            if is_due {
                Some(key.clone())
            } else {
                None
            }
        })
        .collect();
    due_keys.sort();

    for key in due_keys {
        let Some(armed) = alert_state.armed_resets.remove(&key) else {
            continue;
        };
        dirty = true;
        if !state.settings.reset_completed_alerts_enabled {
            continue;
        }
        let weekly_exhausted = weekly_exhausted_by_account
            .get(armed.account_id.as_str())
            .copied()
            .unwrap_or(false);
        if armed.window_kind == WindowKind::Rolling5h && weekly_exhausted {
            continue;
        }
        let reset_key =
            build_reset_dedup_key(&armed.account_id, &armed.window_id, &armed.resets_at);
        if alert_state.mark_fired_if_new(reset_key.clone()) {
            alerts.push(build_reset_completed_alert(&armed, reset_key));
        }
    }

    (alerts, dirty)
}

pub fn escape_xml(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

pub fn build_toast_xml(title: &str, body: &str) -> String {
    format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>",
        escape_xml(title),
        escape_xml(body)
    )
}

/// Evaluates current state against persisted `AlertState`, saves `alerts.json` only if mutated,
/// and dispatches native desktop toast notifications outside the storage lock.
pub fn process_alerts_for_state(storage: &AppStorage, state: &PersistedState) {
    let now = Local::now();
    let mut alerts = Vec::new();
    // The alerts count as fired in memory even when `alerts.json` cannot be written, so they must
    // still be shown now: they would never be raised again.
    if let Err(err) = storage.mutate_alert_state(|alert_state| {
        let (due, dirty) = evaluate_alerts_at(state, alert_state, now);
        alerts = due;
        ((), dirty)
    }) {
        crate::diagnostics::log(format_args!("alerts.json write failed: {err}"));
    }
    if !alerts.is_empty() {
        dispatch_desktop_alerts(alerts);
    }
}

#[cfg(all(windows, not(test)))]
fn ensure_windows_aumid_registered() {
    use crate::models::APP_IDENTIFIER;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::OnceLock;
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };

    static REGISTERED: OnceLock<()> = OnceLock::new();
    REGISTERED.get_or_init(|| {
        let subkey = format!("Software\\Classes\\AppUserModelId\\{APP_IDENTIFIER}");
        let subkey_wide: Vec<u16> = OsStr::new(&subkey)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let value_name: Vec<u16> = OsStr::new("DisplayName")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let display_name: Vec<u16> = OsStr::new("UsagePulse")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        unsafe {
            let mut hkey = HKEY::default();
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey_wide.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            )
            .is_ok()
            {
                let bytes = std::slice::from_raw_parts(
                    display_name.as_ptr() as *const u8,
                    display_name.len() * std::mem::size_of::<u16>(),
                );
                let _ = RegSetValueExW(
                    hkey,
                    PCWSTR(value_name.as_ptr()),
                    Some(0),
                    REG_SZ,
                    Some(bytes),
                );
                let _ = RegCloseKey(hkey);
            }
        }
    });
}

#[cfg(all(windows, not(test)))]
fn show_windows_toast(title: &str, body: &str) {
    use crate::models::APP_IDENTIFIER;
    use windows::core::HSTRING;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    use windows::Win32::Foundation::{S_FALSE, S_OK};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    ensure_windows_aumid_registered();

    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let should_uninit = hr == S_OK || hr == S_FALSE;

    let xml_str = build_toast_xml(title, body);
    let _ = (|| -> windows::core::Result<()> {
        let doc = XmlDocument::new()?;
        doc.LoadXml(&HSTRING::from(&xml_str))?;
        let toast = ToastNotification::CreateToastNotification(&doc)?;
        let notifier =
            ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_IDENTIFIER))?;
        notifier.Show(&toast)?;
        Ok(())
    })();

    if should_uninit {
        unsafe {
            CoUninitialize();
        }
    }
}

#[cfg(all(windows, not(test)))]
pub fn dispatch_desktop_alerts(alerts: Vec<PendingDesktopAlert>) {
    if alerts.is_empty() {
        return;
    }
    std::thread::spawn(move || {
        for alert in alerts {
            show_windows_toast(&alert.title, &alert.body);
        }
    });
}

#[cfg(any(not(windows), test))]
pub fn dispatch_desktop_alerts(_alerts: Vec<PendingDesktopAlert>) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AuthMethod, ProviderType};
    use crate::test_support::sample_account;
    use chrono::FixedOffset;

    fn kst(iso: &str) -> DateTime<FixedOffset> {
        let offset = FixedOffset::east_opt(9 * 3600).unwrap();
        DateTime::parse_from_rfc3339(iso)
            .unwrap()
            .with_timezone(&offset)
    }

    fn make_state(accounts: Vec<ProviderAccount>, snapshots: Vec<AccountQuotaSnapshot>) -> PersistedState {
        let mut state = PersistedState {
            accounts,
            ..Default::default()
        };
        for snap in snapshots {
            state.snapshots.insert(snap.account_id.clone(), snap);
        }
        state
    }

    #[test]
    fn emits_70_and_85_once_per_cycle_suppresses_70_on_direct_85_and_rearms_on_next_cycle() {
        let acct = sample_account("c-1", ProviderType::Claude, "Personal", AuthMethod::WebSession);
        let now = kst("2026-12-07T14:48:00+09:00");
        let mut alert_state = AlertState::default();

        // 1. 72% -> 70% warning fires once
        let snap72 = AccountQuotaSnapshot::fresh(
            "c-1",
            ProviderType::Claude,
            "2026-12-07T05:48:00Z",
            vec![QuotaWindow::from_used_percent(
                "five_hour",
                "5h 세션 한도",
                "5h",
                WindowKind::Rolling5h,
                72.0,
                Some("2026-12-07T07:30:00Z".to_string()),
                None,
            )],
        );
        let state72 = make_state(vec![acct.clone()], vec![snap72.clone()]);
        let (first, dirty1) = evaluate_alerts_at(&state72, &mut alert_state, now);
        assert!(dirty1);
        assert_eq!(first.len(), 1);
        assert!(first[0].title.contains("[주의 70% 도달] Personal (Claude) · 5h"));
        assert!(first[0].body.contains("72% 사용 중 · 리셋: 16:30"));

        // Duplicate poll -> no new alert and state not dirty
        let (dup, dirty_dup) = evaluate_alerts_at(&state72, &mut alert_state, now);
        assert!(dup.is_empty());
        assert!(!dirty_dup);

        // 2. Jumps to 89% in same cycle -> 85% critical fires
        let snap89 = AccountQuotaSnapshot::fresh(
            "c-1",
            ProviderType::Claude,
            "2026-12-07T05:50:00Z",
            vec![QuotaWindow::from_used_percent(
                "five_hour",
                "5h 세션 한도",
                "5h",
                WindowKind::Rolling5h,
                89.0,
                Some("2026-12-07T07:30:00Z".to_string()),
                None,
            )],
        );
        let state89 = make_state(vec![acct.clone()], vec![snap89]);
        let (crit, dirty2) = evaluate_alerts_at(&state89, &mut alert_state, now);
        assert!(dirty2);
        assert_eq!(crit.len(), 1);
        assert!(crit[0].title.contains("[경고 85% 도달]"));

        // 3. Direct jump to 90% on a fresh cycle suppresses 70% if it drops later or re-evaluates
        let mut fresh_alert_state = AlertState::default();
        let snap90 = AccountQuotaSnapshot::fresh(
            "c-1",
            ProviderType::Claude,
            "2026-12-07T05:50:00Z",
            vec![QuotaWindow::from_used_percent(
                "five_hour",
                "5h 세션 한도",
                "5h",
                WindowKind::Rolling5h,
                90.0,
                Some("2026-12-07T07:30:00Z".to_string()),
                None,
            )],
        );
        let (direct_crit, _) =
            evaluate_alerts_at(&make_state(vec![acct.clone()], vec![snap90]), &mut fresh_alert_state, now);
        assert_eq!(direct_crit.len(), 1);
        assert!(direct_crit[0].title.contains("85%"));
        let (warn_after_crit, _) =
            evaluate_alerts_at(&state72, &mut fresh_alert_state, now);
        assert!(warn_after_crit.is_empty());

        // 4. Next cycle resets_at advances -> emits reset-completed for old cycle AND re-arms 70%
        let snap_next = AccountQuotaSnapshot::fresh(
            "c-1",
            ProviderType::Claude,
            "2026-12-07T07:35:00Z",
            vec![QuotaWindow::from_used_percent(
                "five_hour",
                "5h 세션 한도",
                "5h",
                WindowKind::Rolling5h,
                75.0,
                Some("2026-12-07T12:30:00Z".to_string()),
                None,
            )],
        );
        let (next_alerts, _) = evaluate_alerts_at(
            &make_state(vec![acct], vec![snap_next]),
            &mut alert_state,
            kst("2026-12-07T16:35:00+09:00"),
        );
        assert_eq!(next_alerts.len(), 2);
        assert!(next_alerts.iter().any(|a| a.title.contains("[한도 리셋 완료]")));
        assert!(next_alerts.iter().any(|a| a.title.contains("[주의 70% 도달]")));
    }

    #[test]
    fn sub_second_reset_time_jitter_is_one_cycle() {
        let acct = sample_account("c-1", ProviderType::Claude, "Personal", AuthMethod::WebSession);
        let now = kst("2026-12-10T12:00:00+09:00");
        let mut alert_state = AlertState::default();
        let mut poll = |resets_at: &str| {
            let snap = AccountQuotaSnapshot::fresh(
                "c-1",
                ProviderType::Claude,
                "2026-12-10T03:00:00Z",
                vec![QuotaWindow::from_used_percent(
                    "seven_day",
                    "7d 주간 전체",
                    "7d",
                    WindowKind::Weekly7d,
                    76.0,
                    Some(resets_at.to_string()),
                    None,
                )],
            );
            evaluate_alerts_at(&make_state(vec![acct.clone()], vec![snap]), &mut alert_state, now)
                .0
                .len()
        };
        assert_eq!(poll("2026-12-14T15:00:00.147237+00:00"), 1);
        // Neither a second `70%` alert nor a false `리셋 완료` for the same reset.
        assert_eq!(poll("2026-12-14T15:00:00.183375+00:00"), 0);
        assert_eq!(poll("2026-12-14T14:59:59.943648+00:00"), 0);
        // A real new cycle still reports the reset and re-arms.
        assert_eq!(poll("2026-12-21T15:00:00.020000+00:00"), 2);
    }

    #[test]
    fn extra_usage_without_reset_time_rearms_after_falling_below_70() {
        let acct = sample_account("c-1", ProviderType::Claude, "Personal", AuthMethod::WebSession);
        let now = kst("2026-12-10T12:00:00+09:00");
        let mut alert_state = AlertState::default();
        let mut poll = |used: f64| {
            let snap = AccountQuotaSnapshot::fresh(
                "c-1",
                ProviderType::Claude,
                "2026-12-10T03:00:00Z",
                vec![QuotaWindow::from_used_percent(
                    "extra_usage",
                    "추가 사용량 (Extra)",
                    "Extra",
                    WindowKind::MonthlyExtra,
                    used,
                    None,
                    None,
                )],
            );
            evaluate_alerts_at(&make_state(vec![acct.clone()], vec![snap]), &mut alert_state, now)
                .0
                .len()
        };
        assert_eq!(poll(72.0), 1);
        assert_eq!(poll(90.0), 1);
        assert_eq!(poll(75.0), 0);
        // Next month: usage starts over, so the same thresholds are announced again.
        assert_eq!(poll(3.0), 0);
        assert_eq!(poll(71.0), 1);
        assert_eq!(poll(86.0), 1);
    }

    #[test]
    fn saved_per_poll_duplicates_collapse_to_one_key_per_cycle() {
        let mut state = AlertState {
            fired_keys: [
                "c-1:seven_day:2026-12-14T15:00:00.147237+00:00:70",
                "reset_done:c-1:seven_day:2026-12-14T15:00:00.147237+00:00",
                "c-1:seven_day:2026-12-14T14:59:59.943648+00:00:70",
                "reset_done:c-1:seven_day:2026-12-14T14:59:59.943648+00:00",
                "c-1:extra_usage:static:85",
                "auth_expired:c-1",
            ]
            .map(String::from)
            .to_vec(),
            ..Default::default()
        };
        state.normalize_saved_cycles();
        assert_eq!(
            state.fired_keys,
            [
                "c-1:seven_day:2026-12-14T15:00:00Z:70",
                "reset_done:c-1:seven_day:2026-12-14T15:00:00Z",
                "c-1:extra_usage:static:85",
                "auth_expired:c-1",
            ]
        );
    }

    #[test]
    fn reset_alert_arms_only_at_or_above_70_fires_at_wall_clock_reset_and_skips_deleted_or_disabled() {
        let acct = sample_account("c-1", ProviderType::Claude, "Work", AuthMethod::WebSession);
        let before_reset = kst("2026-12-07T16:00:00+09:00");
        let after_reset = kst("2026-12-07T16:31:00+09:00");
        let mut alert_state = AlertState::default();

        // 69.9% does NOT arm a reset alert
        let snap69 = AccountQuotaSnapshot::fresh(
            "c-1",
            ProviderType::Claude,
            "2026-12-07T07:00:00Z",
            vec![QuotaWindow::from_used_percent(
                "five_hour",
                "5h 세션 한도",
                "5h",
                WindowKind::Rolling5h,
                69.9,
                Some("2026-12-07T07:30:00Z".to_string()),
                None,
            )],
        );
        let (a0, _) = evaluate_alerts_at(
            &make_state(vec![acct.clone()], vec![snap69]),
            &mut alert_state,
            before_reset,
        );
        assert!(a0.is_empty());
        assert!(alert_state.armed_resets.is_empty());

        // 70.0% arms reset alert
        let snap70 = AccountQuotaSnapshot::fresh(
            "c-1",
            ProviderType::Claude,
            "2026-12-07T07:05:00Z",
            vec![QuotaWindow::from_used_percent(
                "five_hour",
                "5h 세션 한도",
                "5h",
                WindowKind::Rolling5h,
                70.0,
                Some("2026-12-07T07:30:00Z".to_string()),
                None,
            )],
        );
        let state70 = make_state(vec![acct.clone()], vec![snap70.clone()]);
        let (a1, _) = evaluate_alerts_at(&state70, &mut alert_state, before_reset);
        assert_eq!(a1.len(), 1);
        assert_eq!(alert_state.armed_resets.len(), 1);

        // If account is disabled before reset arrives, armed reset is pruned and never fires
        let mut disabled_acct = acct.clone();
        disabled_acct.enabled = false;
        let (a_disabled, _) = evaluate_alerts_at(
            &make_state(vec![disabled_acct], vec![snap70.clone()]),
            &mut alert_state,
            after_reset,
        );
        assert!(a_disabled.is_empty());
        assert!(alert_state.armed_resets.is_empty());

        // Another login or organization: only the armed cycles of that account are forgotten.
        let _ = evaluate_alerts_at(&state70, &mut alert_state, before_reset);
        assert!(!alert_state.disarm_account("other"));
        assert!(alert_state.disarm_account("c-1"));
        assert!(alert_state.armed_resets.is_empty());

        // Re-arm and let wall clock pass reset time -> fires reset-completed alert once
        let _ = evaluate_alerts_at(&state70, &mut alert_state, before_reset);
        assert_eq!(alert_state.armed_resets.len(), 1);
        let (a_reset, _) = evaluate_alerts_at(&state70, &mut alert_state, after_reset);
        assert_eq!(a_reset.len(), 1);
        assert!(a_reset[0].title.contains("[한도 리셋 완료] Work (Claude)"));
        assert!(alert_state.armed_resets.is_empty());

        // Subsequent poll after reset -> does not re-fire
        let (a_again, _) = evaluate_alerts_at(&state70, &mut alert_state, after_reset);
        assert!(a_again.is_empty());
    }

    #[test]
    fn suppresses_5h_threshold_and_reset_alerts_when_7d_is_100_percent_and_respects_settings() {
        let acct = sample_account("c-1", ProviderType::Claude, "Personal", AuthMethod::WebSession);
        let now = kst("2026-12-07T14:48:00+09:00");
        let win5h = QuotaWindow::from_used_percent(
            "five_hour",
            "5h 세션 한도",
            "5h",
            WindowKind::Rolling5h,
            88.0,
            Some("2026-12-07T07:30:00Z".to_string()),
            None,
        );
        let win7d_full = QuotaWindow::from_used_percent(
            "seven_day",
            "7d 주간 전체",
            "7d",
            WindowKind::Weekly7d,
            100.0,
            Some("2026-12-11T01:00:00Z".to_string()),
            None,
        );
        let snap = AccountQuotaSnapshot::fresh(
            "c-1",
            ProviderType::Claude,
            "2026-12-07T05:48:00Z",
            vec![win5h.clone(), win7d_full.clone()],
        );
        let state = make_state(vec![acct.clone()], vec![snap]);
        let mut alert_state = AlertState::default();

        // Only 7d critical fires; 5h threshold & reset arming are suppressed
        let (alerts, _) = evaluate_alerts_at(&state, &mut alert_state, now);
        assert_eq!(alerts.len(), 1);
        assert!(alerts[0].dedup_key.contains("seven_day"));
        assert!(!alert_state.armed_resets.contains_key("c-1:five_hour"));
        assert!(alert_state.armed_resets.contains_key("c-1:seven_day"));

        // Model-specific weekly sub-cap (Opus 100%) does NOT suppress 5h alerts
        let opus_full = QuotaWindow::from_used_percent(
            "seven_day_opus",
            "7d Opus",
            "Opus",
            WindowKind::Weekly7d,
            100.0,
            Some("2026-12-11T01:00:00Z".to_string()),
            Some("Opus".to_string()),
        );
        let opus_state = make_state(
            vec![acct.clone()],
            vec![AccountQuotaSnapshot::fresh(
                "c-1",
                ProviderType::Claude,
                "2026-12-07T05:48:00Z",
                vec![win5h, opus_full],
            )],
        );
        let mut opus_alerts_state = AlertState::default();
        let (opus_alerts, _) = evaluate_alerts_at(&opus_state, &mut opus_alerts_state, now);
        assert_eq!(opus_alerts.len(), 2);

        // Disabling settings toggles suppresses respective alert types
        let mut muted_state = state;
        muted_state.settings.threshold_alerts_enabled = false;
        muted_state.settings.reset_completed_alerts_enabled = false;
        let mut muted_alert_state = AlertState::default();
        let (none_alerts, _) = evaluate_alerts_at(&muted_state, &mut muted_alert_state, now);
        assert!(none_alerts.is_empty());
        let (none_after_reset, _) = evaluate_alerts_at(
            &muted_state,
            &mut muted_alert_state,
            kst("2026-12-11T10:05:00+09:00"),
        );
        assert!(none_after_reset.is_empty());
    }

    #[test]
    fn dedup_keys_bound_at_500_and_toast_xml_escapes_special_characters() {
        let mut alert_state = AlertState::default();
        for i in 0..520 {
            assert!(alert_state.mark_fired_if_new(format!("key-{i}")));
        }
        assert_eq!(alert_state.fired_keys.len(), MAX_FIRED_ALERT_KEYS);
        assert!(!alert_state.has_fired("key-0"));
        assert!(alert_state.has_fired("key-519"));

        let xml = build_toast_xml("A & <B>", "\"Quote\" 'Single' >");
        assert!(xml.contains("<text>A &amp; &lt;B&gt;</text>"));
        assert!(xml.contains("<text>&quot;Quote&quot; &apos;Single&apos; &gt;</text>"));
    }

    #[test]
    fn auth_expiry_alert_fires_once_for_web_session_rearms_on_active_and_ignores_other_methods() {
        let now = kst("2026-12-07T14:48:00+09:00");
        let mut alert_state = AlertState::default();

        let mut web = sample_account("c-web", ProviderType::Claude, "Personal", AuthMethod::WebSession);
        web.auth_status = AuthStatus::AuthExpired;
        let mut cli = sample_account("c-cli", ProviderType::Claude, "CLI", AuthMethod::CliOauth);
        cli.auth_status = AuthStatus::AuthExpired;
        let mut agy = sample_account("g-agy", ProviderType::Gemini, "Agy", AuthMethod::AntigravityLocal);
        agy.auth_status = AuthStatus::AuthExpired;
        let mut legacy = sample_account("g-pkce", ProviderType::Gemini, "Old", AuthMethod::OauthPkce);
        legacy.auth_status = AuthStatus::AuthExpired;
        let mut disabled_web =
            sample_account("c-off", ProviderType::Claude, "Off", AuthMethod::WebSession);
        disabled_web.auth_status = AuthStatus::AuthExpired;
        disabled_web.enabled = false;

        let state = make_state(vec![web.clone(), cli, agy, legacy, disabled_web], Vec::new());

        // First evaluation -> fires ONCE for enabled `WebSession` only.
        let (first, dirty1) = evaluate_alerts_at(&state, &mut alert_state, now);
        assert!(dirty1);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].dedup_key, "auth_expired:c-web");
        assert!(first[0].title.contains("[인증 만료] Personal (Claude)"));

        // Second evaluation while still expired -> no repeat alert.
        let (second, dirty2) = evaluate_alerts_at(&state, &mut alert_state, now);
        assert!(second.is_empty());
        assert!(!dirty2);

        // Account re-authenticates (`Active`) -> clears dedup marker and re-arms.
        let mut recovered = web.clone();
        recovered.auth_status = AuthStatus::Active;
        let (third, dirty3) = evaluate_alerts_at(&make_state(vec![recovered], Vec::new()), &mut alert_state, now);
        assert!(third.is_empty());
        assert!(dirty3);
        assert!(!alert_state.auth_expired_notified_accounts.contains("c-web"));

        // Second expiry -> fires again cleanly.
        let (fourth, dirty4) = evaluate_alerts_at(&make_state(vec![web], Vec::new()), &mut alert_state, now);
        assert!(dirty4);
        assert_eq!(fourth.len(), 1);
        assert_eq!(fourth[0].dedup_key, "auth_expired:c-web");
    }
}
