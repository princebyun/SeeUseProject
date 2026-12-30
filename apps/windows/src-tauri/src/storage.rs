use crate::alerts::AlertState;
use crate::diagnostics;
use crate::models::{
    AccountQuotaSnapshot, AppSettings, PersistedState, ProviderAccount, APP_IDENTIFIER,
    DEFAULT_POLLING_INTERVAL_SECONDS, DEFAULT_WIDGET_COMPACT_HEIGHT,
    DEFAULT_WIDGET_EXPANDED_HEIGHT, DEFAULT_WIDGET_OPACITY, DEFAULT_WIDGET_WIDTH,
    LEGACY_DEFAULT_POLLING_INTERVAL_SECONDS, MAX_WIDGET_OPACITY, MIN_POLLING_INTERVAL_SECONDS,
    MIN_WIDGET_OPACITY, WIDGET_COMPACT_MAX_HEIGHT, WIDGET_COMPACT_MIN_HEIGHT,
    WIDGET_EXPANDED_MAX_HEIGHT, WIDGET_EXPANDED_MIN_HEIGHT, WIDGET_MAX_WIDTH, WIDGET_MIN_WIDTH,
};
use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;
use thiserror::Error;

const APP_DIR_NAME: &str = APP_IDENTIFIER;
const ACCOUNTS_FILE: &str = "accounts.json";
/// Copy of the last account list that was read or changed successfully.
const ACCOUNTS_BACKUP_FILE: &str = "accounts.json.bak";
/// Prefix of the untouched copy kept when `accounts.json` could not be read completely.
const ACCOUNTS_UNREADABLE_PREFIX: &str = "accounts.json.unreadable-";
const SNAPSHOTS_FILE: &str = "snapshots.json";
const SNAPSHOTS_CORRUPT_FILE: &str = "snapshots.json.corrupt";
const SETTINGS_FILE: &str = "settings.json";
const SETTINGS_CORRUPT_FILE: &str = "settings.json.corrupt";
const ALERTS_FILE: &str = "alerts.json";
const ALERTS_CORRUPT_FILE: &str = "alerts.json.corrupt";

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("failed to resolve %APPDATA% directory")]
    MissingAppDataDir,
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("계정 목록 파일을 읽을 수 없습니다.\n{path}\n\n원인: {reason}\n\n파일은 그대로 두었습니다. 다른 프로그램이 파일을 사용 중이면 닫고 다시 실행해 주세요. 파일이 손상됐다면 다른 폴더로 옮긴 뒤 다시 실행하면 빈 계정 목록으로 시작합니다.")]
    AccountsUnreadable { path: String, reason: String },
}

/// JSON file that is written only when its content changed.
struct StateFile {
    path: PathBuf,
    /// Content the file stands for. After a failed write it differs from the state in memory, so
    /// the next save tries again.
    saved: Vec<u8>,
}

impl StateFile {
    /// `loaded` is the value that was just read from the file (or its default).
    fn new<T: Serialize + ?Sized>(path: PathBuf, loaded: &T) -> Result<Self, StorageError> {
        Ok(Self {
            path,
            saved: serde_json::to_vec_pretty(loaded)?,
        })
    }

    /// Returns whether the file was written.
    fn save<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<bool, StorageError> {
        let content = serde_json::to_vec_pretty(value)?;
        if content == self.saved {
            return Ok(false);
        }
        write_bytes_atomic(&self.path, &content)?;
        self.saved = content;
        Ok(true)
    }
}

struct Store {
    state: PersistedState,
    accounts_file: StateFile,
    snapshots_file: StateFile,
    settings_file: StateFile,
}

impl Store {
    fn save_snapshots(&mut self) {
        if let Err(err) = self.snapshots_file.save(&self.state.snapshots) {
            diagnostics::log(format_args!("{SNAPSHOTS_FILE} write failed: {err}"));
        }
    }
}

/// `last_success_at` changes with every poll and equals `fetched_at` of the snapshot saved with it.
/// It is read back from there, so that polling does not rewrite the account list.
fn accounts_for_file(accounts: &[ProviderAccount]) -> Vec<ProviderAccount> {
    let mut accounts = accounts.to_vec();
    for account in &mut accounts {
        account.last_success_at = None;
    }
    accounts
}

pub struct AppStorage {
    base_dir: PathBuf,
    store: Mutex<Store>,
    alert_state: Mutex<AlertState>,
    recovery_notice: Option<String>,
}

fn clamp_dimension(val: f64, fallback: f64, min: f64, max: f64) -> f64 {
    if !val.is_finite() {
        fallback
    } else {
        val.clamp(min, max)
    }
}

fn sanitize_settings(settings: &mut AppSettings) {
    if settings.polling_interval_seconds < MIN_POLLING_INTERVAL_SECONDS {
        settings.polling_interval_seconds = MIN_POLLING_INTERVAL_SECONDS;
    }
    settings.widget_opacity = if settings.widget_opacity.is_finite() {
        settings
            .widget_opacity
            .clamp(MIN_WIDGET_OPACITY, MAX_WIDGET_OPACITY)
    } else {
        DEFAULT_WIDGET_OPACITY
    };
    settings.widget_compact_width = clamp_dimension(
        settings.widget_compact_width,
        DEFAULT_WIDGET_WIDTH,
        WIDGET_MIN_WIDTH,
        WIDGET_MAX_WIDTH,
    );
    settings.widget_compact_height = clamp_dimension(
        settings.widget_compact_height,
        DEFAULT_WIDGET_COMPACT_HEIGHT,
        WIDGET_COMPACT_MIN_HEIGHT,
        WIDGET_COMPACT_MAX_HEIGHT,
    );
    settings.widget_expanded_width = clamp_dimension(
        settings.widget_expanded_width,
        DEFAULT_WIDGET_WIDTH,
        WIDGET_MIN_WIDTH,
        WIDGET_MAX_WIDTH,
    );
    settings.widget_expanded_height = clamp_dimension(
        settings.widget_expanded_height,
        DEFAULT_WIDGET_EXPANDED_HEIGHT,
        WIDGET_EXPANDED_MIN_HEIGHT,
        WIDGET_EXPANDED_MAX_HEIGHT,
    );
}

impl AppStorage {
    pub fn default_base_dir() -> Result<PathBuf, StorageError> {
        let appdata = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(|p| PathBuf::from(p).join("AppData").join("Roaming"))
            })
            .ok_or(StorageError::MissingAppDataDir)?;
        Ok(appdata.join(APP_DIR_NAME))
    }

    pub fn with_base_dir(base_dir: PathBuf) -> Result<Self, StorageError> {
        fs::create_dir_all(&base_dir)?;

        let (mut accounts, recovery_notice) = load_accounts(&base_dir)?;
        let (snapshots, _): (HashMap<String, AccountQuotaSnapshot>, bool) =
            read_json_or_quarantine(
                &base_dir.join(SNAPSHOTS_FILE),
                SNAPSHOTS_CORRUPT_FILE,
                HashMap::new,
            )?;
        for account in &mut accounts {
            if let Some(snapshot) = snapshots.get(&account.account_id) {
                if !snapshot.fetched_at.is_empty() {
                    account.last_success_at = Some(snapshot.fetched_at.clone());
                }
            }
        }
        let (mut settings, _): (AppSettings, bool) = read_json_or_quarantine(
            &base_dir.join(SETTINGS_FILE),
            SETTINGS_CORRUPT_FILE,
            AppSettings::default,
        )?;
        // Upgrade legacy hardcoded 180s default (before the UI selector existed) to the new 30s default once.
        if !settings.polling_interval_customized
            && settings.polling_interval_seconds == LEGACY_DEFAULT_POLLING_INTERVAL_SECONDS
        {
            settings.polling_interval_seconds = DEFAULT_POLLING_INTERVAL_SECONDS;
        }
        sanitize_settings(&mut settings);
        let (mut alert_state, _): (AlertState, bool) = read_json_or_quarantine(
            &base_dir.join(ALERTS_FILE),
            ALERTS_CORRUPT_FILE,
            AlertState::default,
        )?;
        alert_state.normalize_saved_cycles();

        Ok(Self {
            store: Mutex::new(Store {
                accounts_file: StateFile::new(
                    base_dir.join(ACCOUNTS_FILE),
                    &accounts_for_file(&accounts),
                )?,
                snapshots_file: StateFile::new(base_dir.join(SNAPSHOTS_FILE), &snapshots)?,
                settings_file: StateFile::new(base_dir.join(SETTINGS_FILE), &settings)?,
                state: PersistedState {
                    revision: 0,
                    accounts,
                    snapshots,
                    settings,
                },
            }),
            base_dir,
            alert_state: Mutex::new(alert_state),
            recovery_notice,
        })
    }

    /// Message for the user when `accounts.json` was damaged and only partly recovered.
    pub fn recovery_notice(&self) -> Option<&str> {
        self.recovery_notice.as_deref()
    }

    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    fn lock_store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().expect("storage mutex poisoned")
    }

    /// Changes made by the user. They take effect only when they could be saved, so that the app
    /// never shows accounts or settings which a restart would lose.
    fn change<R>(&self, f: impl FnOnce(&mut PersistedState) -> R) -> Result<R, StorageError> {
        let mut store = self.lock_store();
        store.state.revision += 1;
        let mut next = store.state.clone();
        let result = f(&mut next);
        if store
            .accounts_file
            .save(&accounts_for_file(&next.accounts))?
        {
            write_accounts_backup(&self.base_dir, &next.accounts);
        }
        store.state.accounts = next.accounts;
        store.settings_file.save(&next.settings)?;
        store.state.settings = next.settings;
        store.state.snapshots = next.snapshots;
        store.save_snapshots();
        Ok(result)
    }

    /// Results of polling. They always take effect: a full disk must neither hide current values
    /// nor drop a backoff. The next save writes what could not be written now.
    fn record<R>(&self, f: impl FnOnce(&mut PersistedState) -> R) -> R {
        let mut guard = self.lock_store();
        let store = &mut *guard;
        store.state.revision += 1;
        let result = f(&mut store.state);
        if let Err(err) = store
            .accounts_file
            .save(&accounts_for_file(&store.state.accounts))
        {
            diagnostics::log(format_args!("{ACCOUNTS_FILE} write failed: {err}"));
        }
        store.save_snapshots();
        result
    }

    pub fn get_state_snapshot(&self) -> PersistedState {
        self.lock_store().state.clone()
    }

    pub fn list_accounts(&self) -> Vec<ProviderAccount> {
        self.lock_store().state.accounts.clone()
    }

    pub fn find_account(&self, account_id: &str) -> Option<ProviderAccount> {
        find_account_mut(&mut self.lock_store().state, account_id).cloned()
    }

    pub fn upsert_account(&self, account: ProviderAccount) -> Result<ProviderAccount, StorageError> {
        self.change(|state| {
            match find_account_mut(state, &account.account_id) {
                Some(existing) => *existing = account.clone(),
                None => state.accounts.push(account.clone()),
            }
            account
        })
    }

    /// Changes an existing account. Returns `Ok(None)` when `account_id` is absent (e.g. deleted
    /// concurrently), so that late updates never resurrect removed accounts (RS-1).
    pub fn update_account(
        &self,
        account_id: &str,
        f: impl FnOnce(&mut ProviderAccount),
    ) -> Result<Option<ProviderAccount>, StorageError> {
        self.change(|state| modify_account(state, account_id, f))
    }

    /// [`Self::update_account`] for the outcome of a poll, which holds even if it cannot be saved.
    pub fn record_account(
        &self,
        account_id: &str,
        f: impl FnOnce(&mut ProviderAccount),
    ) -> Option<ProviderAccount> {
        self.record(|state| modify_account(state, account_id, f))
    }

    pub fn remove_account(&self, account_id: &str) -> Result<bool, StorageError> {
        let removed = self.change(|state| {
            let before = state.accounts.len();
            state.accounts.retain(|a| a.account_id != account_id);
            state.snapshots.remove(account_id);
            state.accounts.len() != before
        })?;
        if removed {
            let _ = self.mutate_alert_state(|alerts| {
                let changed = alerts.remove_account(account_id);
                ((), changed)
            });
        }
        Ok(removed)
    }

    /// Reads, mutates, and persists `alerts.json` only when `f` reports `dirty == true` (T19.2).
    pub fn mutate_alert_state<R>(
        &self,
        f: impl FnOnce(&mut AlertState) -> (R, bool),
    ) -> Result<R, StorageError> {
        let mut guard = self
            .alert_state
            .lock()
            .expect("alert_state mutex poisoned");
        let (result, dirty) = f(&mut guard);
        if dirty {
            write_json_atomic(&self.base_dir.join(ALERTS_FILE), &*guard)?;
        }
        Ok(result)
    }

    pub fn has_due_armed_reset(&self, now: DateTime<Utc>) -> bool {
        self.alert_state
            .lock()
            .expect("alert_state mutex poisoned")
            .has_due_armed_reset(now)
    }

    /// Keeps the values of a poll unless the account was deleted meanwhile (RS-1). Returns whether
    /// the account still exists.
    pub fn record_snapshot(&self, snapshot: AccountQuotaSnapshot) -> bool {
        self.record(|state| {
            let exists = find_account_mut(state, &snapshot.account_id).is_some();
            if exists {
                state
                    .snapshots
                    .insert(snapshot.account_id.clone(), snapshot);
            }
            exists
        })
    }

    /// Reads, mutates, sanitizes, and atomically persists `AppSettings` under a single lock (C3).
    pub fn modify_settings(
        &self,
        f: impl FnOnce(&mut AppSettings),
    ) -> Result<AppSettings, StorageError> {
        self.change(|state| {
            f(&mut state.settings);
            sanitize_settings(&mut state.settings);
            state.settings.clone()
        })
    }

    /// Replaces every setting at once; production code merges single fields instead.
    #[cfg(test)]
    pub fn update_settings(&self, settings: AppSettings) -> Result<AppSettings, StorageError> {
        self.modify_settings(|current| *current = settings)
    }

    pub fn update_widget_size(
        &self,
        width: f64,
        height: f64,
    ) -> Result<AppSettings, StorageError> {
        self.modify_settings(|settings| {
            if settings.widget_expanded {
                settings.widget_expanded_width = width;
                settings.widget_expanded_height = height;
            } else {
                settings.widget_compact_width = width;
                settings.widget_compact_height = height;
            }
        })
    }
}

fn find_account_mut<'a>(
    state: &'a mut PersistedState,
    account_id: &str,
) -> Option<&'a mut ProviderAccount> {
    state
        .accounts
        .iter_mut()
        .find(|a| a.account_id == account_id)
}

fn modify_account(
    state: &mut PersistedState,
    account_id: &str,
    f: impl FnOnce(&mut ProviderAccount),
) -> Option<ProviderAccount> {
    let account = find_account_mut(state, account_id)?;
    f(account);
    Some(account.clone())
}

/// Best effort: a failed backup must never fail the account change it follows.
fn write_accounts_backup(base_dir: &Path, accounts: &[ProviderAccount]) {
    if let Err(err) = write_json_atomic(&base_dir.join(ACCOUNTS_BACKUP_FILE), accounts) {
        diagnostics::log(format_args!("{ACCOUNTS_BACKUP_FILE} write failed: {err}"));
    }
}

/// Reads a file, waiting out short locks by antivirus, backup or sync tools.
/// Returns `None` when the file does not exist.
fn read_with_retry(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    const RETRY_DELAYS_MS: [u64; 5] = [20, 50, 100, 250, 500];
    let mut delays = RETRY_DELAYS_MS.iter();
    loop {
        match fs::read(path) {
            Ok(raw) => return Ok(Some(raw)),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => match delays.next() {
                Some(ms) if is_transient_file_error(&err) => {
                    std::thread::sleep(Duration::from_millis(*ms));
                }
                _ => return Err(err),
            },
        }
    }
}

fn is_blank(raw: &[u8]) -> bool {
    raw.iter().all(u8::is_ascii_whitespace)
}

/// Parses an account list entry by entry. Returns the readable accounts and how many entries were
/// not readable, or an error when the file is not a JSON list at all.
fn parse_accounts(raw: &[u8]) -> Result<(Vec<ProviderAccount>, usize), serde_json::Error> {
    let entries: Vec<serde_json::Value> = serde_json::from_slice(raw)?;
    let total = entries.len();
    let accounts: Vec<ProviderAccount> = entries
        .into_iter()
        .filter_map(|entry| serde_json::from_value(entry).ok())
        .collect();
    let unreadable = total - accounts.len();
    Ok((accounts, unreadable))
}

/// Loads `accounts.json` without ever discarding it: damage is repaired from the readable entries
/// or the last good backup only after an untouched copy was saved next to it. Otherwise startup
/// fails with a message that names the file. The second value is a notice for the user.
fn load_accounts(base_dir: &Path) -> Result<(Vec<ProviderAccount>, Option<String>), StorageError> {
    let path = base_dir.join(ACCOUNTS_FILE);
    let unreadable = |reason: String| StorageError::AccountsUnreadable {
        path: path.display().to_string(),
        reason,
    };

    let Some(raw) = read_with_retry(&path).map_err(|err| unreadable(err.to_string()))? else {
        return Ok((Vec::new(), None));
    };
    let parsed = if is_blank(&raw) {
        None
    } else {
        Some(parse_accounts(&raw))
    };
    if let Some(Ok((accounts, 0))) = parsed {
        write_accounts_backup(base_dir, &accounts);
        return Ok((accounts, None));
    }

    let backup = read_with_retry(&base_dir.join(ACCOUNTS_BACKUP_FILE))
        .ok()
        .flatten()
        .filter(|raw| !is_blank(raw))
        .and_then(|raw| parse_accounts(&raw).ok())
        .map(|(accounts, _)| accounts);
    let accounts = match (parsed, backup) {
        // Entries this version cannot read are taken from the backup when it still has them.
        (Some(Ok((mut accounts, _))), Some(backup)) => {
            for saved in backup {
                if !accounts.iter().any(|a| a.account_id == saved.account_id) {
                    accounts.push(saved);
                }
            }
            accounts
        }
        (Some(Ok((accounts, _))), None) => accounts,
        (_, Some(backup)) => backup,
        (None, None) => return Ok((Vec::new(), None)),
        (Some(Err(err)), None) => return Err(unreadable(err.to_string())),
    };

    let copy_name = format!(
        "{ACCOUNTS_UNREADABLE_PREFIX}{}",
        Utc::now().format("%Y%m%d%H%M%S")
    );
    fs::copy(&path, base_dir.join(&copy_name)).map_err(|err| unreadable(err.to_string()))?;
    write_json_atomic(&path, &accounts)?;
    let notice = format!(
        "계정 목록 파일이 손상되어 읽을 수 있는 계정 {}개를 복구했습니다.\n빠진 계정이 있으면 다시 연결해 주세요.\n\n원본 보관 위치:\n{}",
        accounts.len(),
        base_dir.join(&copy_name).display()
    );
    Ok((accounts, Some(notice)))
}

/// Reads JSON from `path`; if parsing fails, quarantines the corrupt file to `corrupt_filename`
/// using `rename_with_retry` (with copy+remove fallback) and returns `(default_fn(), true)`.
/// Used for recoverable files (`snapshots.json`, `settings.json`, `token_index.json`),
/// NEVER for `accounts.json`.
pub fn read_json_or_quarantine<T>(
    path: &Path,
    corrupt_filename: &str,
    default_fn: impl FnOnce() -> T,
) -> Result<(T, bool), StorageError>
where
    T: DeserializeOwned,
{
    let raw = match read_with_retry(path)? {
        Some(raw) if !is_blank(&raw) => raw,
        _ => return Ok((default_fn(), false)),
    };
    match serde_json::from_slice::<T>(&raw) {
        Ok(val) => Ok((val, false)),
        Err(parse_err) => {
            let corrupt_path = path.with_file_name(corrupt_filename);
            if corrupt_path.exists() {
                let _ = fs::remove_file(&corrupt_path);
            }
            if let Err(rename_err) = rename_with_retry(path, &corrupt_path) {
                let _ = fs::copy(path, &corrupt_path);
                let _ = fs::remove_file(path);
                diagnostics::log(format_args!(
                    "{} parse failed ({parse_err}); rename fallback used ({rename_err}), rebuilding cache",
                    path.display()
                ));
            } else {
                diagnostics::log(format_args!(
                    "{} parse failed ({parse_err}); moved aside to {corrupt_filename} and rebuilding cache",
                    path.display()
                ));
            }
            Ok((default_fn(), true))
        }
    }
}

static ATOMIC_TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

fn build_unique_temp_path(path: &Path) -> PathBuf {
    let seq = ATOMIC_TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "state".to_string());
    path.with_file_name(format!("{file_name}.{pid}-{seq}.tmp"))
}

/// Access denied (5), sharing violation (32) or lock violation (33).
fn is_transient_file_error(err: &std::io::Error) -> bool {
    err.kind() == std::io::ErrorKind::PermissionDenied
        || matches!(err.raw_os_error(), Some(5) | Some(32) | Some(33))
}

pub fn rename_with_retry(from: &Path, to: &Path) -> Result<(), std::io::Error> {
    let mut last_err = None;
    for attempt in 0..6 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(err) if attempt < 5 && is_transient_file_error(&err) => {
                last_err = Some(err);
                std::thread::sleep(Duration::from_millis(5 * (attempt as u64 + 1)));
            }
            Err(err) => return Err(err),
        }
    }
    Err(last_err
        .unwrap_or_else(|| std::io::Error::other("atomic rename failed")))
}

pub fn write_json_atomic<T>(path: &Path, value: &T) -> Result<(), StorageError>
where
    T: Serialize + ?Sized,
{
    write_bytes_atomic(path, &serde_json::to_vec_pretty(value)?)
}

/// [`write_json_atomic`] without indentation, for large files that nobody edits by hand.
pub fn write_json_compact_atomic<T>(path: &Path, value: &T) -> Result<(), StorageError>
where
    T: Serialize + ?Sized,
{
    write_bytes_atomic(path, &serde_json::to_vec(value)?)
}

fn write_bytes_atomic(path: &Path, content: &[u8]) -> Result<(), StorageError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp_path = build_unique_temp_path(path);
    let write_res = (|| -> Result<(), std::io::Error> {
        let mut file = fs::File::create(&tmp_path)?;
        file.write_all(content)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }

    if let Err(err) = rename_with_retry(&tmp_path, path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AuthMethod, ProviderType};
    use crate::test_support::sample_account;
    use tempfile::tempdir;

    #[test]
    fn persists_accounts_and_enforces_polling_floor() {
        let dir = tempdir().expect("tempdir");
        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("init store");

        let mut acct = sample_account(
            "acct-1",
            ProviderType::Claude,
            "Personal",
            AuthMethod::WebSession,
        );
        acct.email_or_identifier = Some("dev@example.com".to_string());
        acct.organization_id = Some("org-123".to_string());
        store.upsert_account(acct).expect("upsert");

        let mut custom_settings = AppSettings::default();
        assert_eq!(
            custom_settings.usd_to_krw_rate,
            crate::tokens::pricing::embedded_pricing_catalog()
                .currency_defaults
                .usd_to_krw
        );
        custom_settings.polling_interval_seconds = 15; // removed `15초` option, below the 30s floor
        let saved = store.update_settings(custom_settings).expect("settings");
        assert_eq!(saved.polling_interval_seconds, MIN_POLLING_INTERVAL_SECONDS);

        // Reload from disk to verify atomic persistence
        let reloaded = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("reload");
        assert_eq!(reloaded.list_accounts().len(), 1);
        assert_eq!(reloaded.list_accounts()[0].alias, "Personal");
        assert_eq!(
            reloaded.get_state_snapshot().settings.polling_interval_seconds,
            MIN_POLLING_INTERVAL_SECONDS
        );
    }

    fn seed_two_accounts(dir: &Path) -> serde_json::Value {
        let store = AppStorage::with_base_dir(dir.to_path_buf()).expect("seed");
        for id in ["acct-a", "acct-b"] {
            store
                .upsert_account(sample_account(
                    id,
                    ProviderType::Claude,
                    id,
                    AuthMethod::WebSession,
                ))
                .expect("upsert");
        }
        serde_json::from_slice(&fs::read(dir.join(ACCOUNTS_FILE)).unwrap()).unwrap()
    }

    fn account_ids(store: &AppStorage) -> Vec<String> {
        store.list_accounts().into_iter().map(|a| a.account_id).collect()
    }

    fn unreadable_copies(dir: &Path) -> Vec<PathBuf> {
        fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(ACCOUNTS_UNREADABLE_PREFIX)
            })
            .map(|e| e.path())
            .collect()
    }

    #[test]
    fn one_unreadable_account_entry_does_not_lose_the_others() {
        let dir = tempdir().expect("tempdir");
        let mut json = seed_two_accounts(dir.path());
        json[1]["provider"] = "some_future_provider".into();
        json[1]["accountId"] = "acct-future".into();
        let damaged = serde_json::to_vec(&json).unwrap();
        fs::write(dir.path().join(ACCOUNTS_FILE), &damaged).unwrap();
        fs::remove_file(dir.path().join(ACCOUNTS_BACKUP_FILE)).unwrap();

        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("recover");
        assert_eq!(account_ids(&store), ["acct-a"]);
        assert!(store.recovery_notice().is_some());
        let copies = unreadable_copies(dir.path());
        assert_eq!(copies.len(), 1);
        assert_eq!(fs::read(&copies[0]).unwrap(), damaged);

        // The repaired list was saved, so the next start is normal and makes no further copy.
        let again = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("restart");
        assert_eq!(account_ids(&again), ["acct-a"]);
        assert!(again.recovery_notice().is_none());
        assert_eq!(unreadable_copies(dir.path()).len(), 1);
    }

    #[test]
    fn truncated_or_blank_accounts_file_is_restored_from_the_backup() {
        for damaged in ["[{\"accountId\": \"acct-a\", \"prov", "  "] {
            let dir = tempdir().expect("tempdir");
            seed_two_accounts(dir.path());
            fs::write(dir.path().join(ACCOUNTS_FILE), damaged).unwrap();

            let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("recover");
            assert_eq!(account_ids(&store), ["acct-a", "acct-b"]);
            assert!(store.recovery_notice().is_some());
            assert_eq!(unreadable_copies(dir.path()).len(), 1);
        }
    }

    #[test]
    fn unreadable_accounts_without_backup_stop_startup_and_keep_the_file() {
        let dir = tempdir().expect("tempdir");
        fs::write(dir.path().join(ACCOUNTS_FILE), "{broken").unwrap();

        let err = AppStorage::with_base_dir(dir.path().to_path_buf())
            .err()
            .expect("startup must report the problem");
        assert!(matches!(err, StorageError::AccountsUnreadable { .. }));
        assert!(err.to_string().contains(ACCOUNTS_FILE));
        assert_eq!(
            fs::read_to_string(dir.path().join(ACCOUNTS_FILE)).unwrap(),
            "{broken"
        );
    }

    #[test]
    fn removed_account_is_not_restored_from_the_backup() {
        let dir = tempdir().expect("tempdir");
        seed_two_accounts(dir.path());
        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("load");
        assert!(store.remove_account("acct-b").expect("remove"));
        fs::write(dir.path().join(ACCOUNTS_FILE), "[{").unwrap();

        let recovered = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("recover");
        assert_eq!(account_ids(&recovered), ["acct-a"]);
    }

    #[test]
    fn read_retry_waits_for_a_locked_file() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("locked.json");
        fs::write(&path, "[]").unwrap();
        let exclusive = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .expect("lock file");
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(60));
            drop(exclusive);
        });
        assert_eq!(read_with_retry(&path).unwrap(), Some(b"[]".to_vec()));
        release.join().unwrap();
        assert!(read_with_retry(&dir.path().join("missing.json")).unwrap().is_none());
    }

    #[test]
    fn settings_patch_changes_only_the_sent_fields() {
        let dir = tempdir().expect("tempdir");
        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("init store");
        store
            .modify_settings(|s| {
                s.usd_to_krw_rate = 1385.0;
                s.widget_opacity = 0.5;
                s.threshold_alerts_enabled = false;
                s.widget_compact_width = 520.0;
                s.custom_model_pricing.insert(
                    "claude-opus-5-5".to_string(),
                    crate::models::ModelPricingOverride {
                        input_per_million_usd: Some(9.0),
                        ..Default::default()
                    },
                );
            })
            .expect("seed settings");

        let patch: crate::models::AppSettingsPatch =
            serde_json::from_str(r#"{"showPaceMarker": false, "usdToKrwRate": null}"#)
                .expect("parse patch");
        store
            .modify_settings(|s| patch.apply_to(s))
            .expect("apply patch");

        let reloaded = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("reload");
        let s = reloaded.get_state_snapshot().settings;
        assert!(!s.show_pace_marker);
        assert_eq!(s.usd_to_krw_rate, 1385.0);
        assert_eq!(s.widget_opacity, 0.5);
        assert!(!s.threshold_alerts_enabled);
        assert_eq!(s.widget_compact_width, 520.0);
        assert_eq!(
            s.custom_model_pricing["claude-opus-5-5"].input_per_million_usd,
            Some(9.0)
        );
    }

    #[test]
    fn legacy_settings_without_show_pace_marker_default_to_true_and_persist_false() {
        let dir = tempdir().expect("tempdir");
        // v0.2.0 settings.json written before the showPaceMarker key existed.
        let legacy = r#"{
            "quotaDisplayMode": "remaining",
            "compactResetMode": "countdown",
            "pollingIntervalSeconds": 240,
            "usdToKrwRate": 1400.0,
            "widgetAlwaysOnTop": true,
            "widgetExpanded": true,
            "widgetOpacity": 0.8,
            "widgetClickThrough": false,
            "customModelPricing": {}
        }"#;
        fs::write(dir.path().join(SETTINGS_FILE), legacy).expect("write legacy");

        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("init store");
        let settings = store.get_state_snapshot().settings;
        assert!(settings.show_pace_marker);
        // Existing values are preserved (no settings wipe).
        assert_eq!(settings.polling_interval_seconds, 240);
        assert!(settings.widget_expanded);

        let mut hidden = settings.clone();
        hidden.show_pace_marker = false;
        store.update_settings(hidden).expect("save");

        let reloaded = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("reload");
        let reloaded_settings = reloaded.get_state_snapshot().settings;
        assert!(!reloaded_settings.show_pace_marker);
        assert_eq!(reloaded_settings.polling_interval_seconds, 240);

        let raw = fs::read_to_string(dir.path().join(SETTINGS_FILE)).expect("read");
        assert!(raw.contains("\"showPaceMarker\": false") || raw.contains("\"showPaceMarker\":false"));
    }

    #[test]
    fn concurrent_write_json_atomic_calls_leave_valid_json() {
        use std::sync::Arc;

        let dir = tempdir().expect("tempdir");
        let target = Arc::new(dir.path().join("concurrent.json"));
        let mut handles = Vec::new();

        for thread_id in 0..8usize {
            let target_path = Arc::clone(&target);
            handles.push(std::thread::spawn(move || {
                for iter in 0..20usize {
                    let mut payload = HashMap::new();
                    payload.insert("thread".to_string(), thread_id);
                    payload.insert("iter".to_string(), iter);
                    payload.insert("checksum".to_string(), thread_id * 1000 + iter);
                    write_json_atomic(&target_path, &payload).expect("atomic write succeeds");
                }
            }));
        }

        for h in handles {
            h.join().expect("thread finished cleanly");
        }

        let parsed: HashMap<String, usize> =
            serde_json::from_slice(&fs::read(target.as_path()).expect("read final JSON"))
                .expect("final JSON must be valid");
        let t = parsed.get("thread").copied().expect("thread key");
        let i = parsed.get("iter").copied().expect("iter key");
        let c = parsed.get("checksum").copied().expect("checksum key");
        assert_eq!(c, t * 1000 + i);

        // No leftover .tmp files should remain after successful writes
        let leftover_tmps: Vec<_> = fs::read_dir(dir.path())
            .expect("read_dir")
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftover_tmps.is_empty(), "leftover tmp files: {leftover_tmps:?}");
    }

    #[test]
    fn persists_and_clamps_custom_widget_dimensions_for_compact_and_expanded() {
        let dir = tempdir().expect("tempdir");
        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("init");

        // Compact mode defaults
        let init = store.get_state_snapshot().settings;
        assert_eq!(init.widget_compact_width, DEFAULT_WIDGET_WIDTH);
        assert_eq!(init.widget_compact_height, DEFAULT_WIDGET_COMPACT_HEIGHT);
        assert_eq!(init.widget_expanded_width, DEFAULT_WIDGET_WIDTH);
        assert_eq!(init.widget_expanded_height, DEFAULT_WIDGET_EXPANDED_HEIGHT);

        // Save custom compact size (too small gets clamped to min)
        let saved_compact = store.update_widget_size(120.0, 50.0).expect("compact clamp");
        assert_eq!(saved_compact.widget_compact_width, WIDGET_MIN_WIDTH);
        assert_eq!(saved_compact.widget_compact_height, WIDGET_COMPACT_MIN_HEIGHT);

        // Save custom compact size within valid range
        let saved_compact_ok = store.update_widget_size(520.0, 128.0).expect("compact ok");
        assert_eq!(saved_compact_ok.widget_compact_width, 520.0);
        assert_eq!(saved_compact_ok.widget_compact_height, 128.0);

        // Switch to expanded and save custom expanded size
        let mut expanded = saved_compact_ok;
        expanded.widget_expanded = true;
        store.update_settings(expanded).expect("expand");
        let saved_exp = store.update_widget_size(480.0, 440.0).expect("expanded ok");
        assert_eq!(saved_exp.widget_expanded_width, 480.0);
        assert_eq!(saved_exp.widget_expanded_height, 440.0);
        // Compact dimensions preserved
        assert_eq!(saved_exp.widget_compact_width, 520.0);
        assert_eq!(saved_exp.widget_compact_height, 128.0);

        // Reload from disk verifies persistence
        let reloaded = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("reload");
        let s = reloaded.get_state_snapshot().settings;
        assert_eq!(s.widget_compact_width, 520.0);
        assert_eq!(s.widget_compact_height, 128.0);
        assert_eq!(s.widget_expanded_width, 480.0);
        assert_eq!(s.widget_expanded_height, 440.0);
    }

    #[test]
    fn migrates_legacy_180s_default_to_30s_and_preserves_explicit_custom_choice() {
        let dir = tempdir().expect("tempdir");
        // Legacy settings.json saved before pollingIntervalCustomized existed (hardcoded 180s default)
        let legacy = r#"{
            "quotaDisplayMode": "used",
            "compactResetMode": "datetime",
            "pollingIntervalSeconds": 180,
            "usdToKrwRate": 1420.0,
            "widgetAlwaysOnTop": true,
            "widgetExpanded": false,
            "widgetOpacity": 0.92,
            "widgetClickThrough": false,
            "customModelPricing": {}
        }"#;
        fs::write(dir.path().join(SETTINGS_FILE), legacy).expect("write legacy");

        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("load legacy");
        assert_eq!(
            store.get_state_snapshot().settings.polling_interval_seconds,
            DEFAULT_POLLING_INTERVAL_SECONDS
        );

        // When user explicitly picks 180s (3분), polling_interval_customized=true preserves 180s across reload
        let mut custom_3m = store.get_state_snapshot().settings;
        custom_3m.polling_interval_seconds = 180;
        custom_3m.polling_interval_customized = true;
        store.update_settings(custom_3m).expect("save 3m");

        let reloaded = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("reload 3m");
        assert_eq!(
            reloaded.get_state_snapshot().settings.polling_interval_seconds,
            180
        );
        assert!(reloaded.get_state_snapshot().settings.polling_interval_customized);
    }

    #[test]
    fn saved_15s_selection_loads_as_30s_after_option_removal() {
        let dir = tempdir().expect("tempdir");
        // settings.json saved by v0.2.3–v0.2.6 after the user picked the removed `15초` option.
        let saved_15s = r#"{
            "quotaDisplayMode": "used",
            "compactResetMode": "datetime",
            "pollingIntervalSeconds": 15,
            "pollingIntervalCustomized": true,
            "usdToKrwRate": 1420.0,
            "widgetAlwaysOnTop": true,
            "widgetExpanded": false,
            "widgetOpacity": 0.92,
            "widgetClickThrough": false,
            "customModelPricing": {}
        }"#;
        fs::write(dir.path().join(SETTINGS_FILE), saved_15s).expect("write 15s settings");

        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("load 15s settings");
        let settings = store.get_state_snapshot().settings;
        assert_eq!(settings.polling_interval_seconds, MIN_POLLING_INTERVAL_SECONDS);
        assert_eq!(MIN_POLLING_INTERVAL_SECONDS, 30);
        assert!(settings.polling_interval_customized);
    }

    #[test]
    fn late_results_never_resurrect_deleted_accounts() {
        let dir = tempdir().expect("tempdir");
        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("init");
        let acct = sample_account("acct-race", ProviderType::Claude, "Original", AuthMethod::WebSession);
        store.upsert_account(acct).expect("upsert");

        // Mutating an existing account updates it in place and persists to disk.
        let updated = store
            .update_account("acct-race", |a| {
                a.alias = "Renamed".to_string();
                a.enabled = false;
            })
            .expect("update")
            .expect("account exists");
        assert_eq!(updated.alias, "Renamed");
        assert!(!updated.enabled);

        // Saving a snapshot for an existing account succeeds.
        let snap = AccountQuotaSnapshot::stale_empty(
            "acct-race".to_string(),
            ProviderType::Claude,
            "err".to_string(),
        );
        assert!(store.record_snapshot(snap.clone()));

        // Delete the account; later results must not bring it back.
        assert!(store.remove_account("acct-race").expect("remove"));
        assert!(store
            .update_account("acct-race", |a| a.alias = "Ghost".to_string())
            .expect("update missing")
            .is_none());
        assert!(store.record_account("acct-race", |a| a.enabled = true).is_none());
        assert!(!store.record_snapshot(snap));

        let reloaded = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("reload");
        assert!(reloaded.list_accounts().is_empty());
        assert!(reloaded.get_state_snapshot().snapshots.is_empty());
    }

    #[test]
    fn corrupt_snapshots_and_settings_are_quarantined_without_losing_accounts() {
        let dir = tempdir().expect("tempdir");
        let seed_store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("seed");
        seed_store
            .upsert_account(sample_account(
                "acct-keep",
                ProviderType::Claude,
                "Personal",
                AuthMethod::WebSession,
            ))
            .expect("upsert");

        // Corrupt both snapshots.json and settings.json (e.g., partial write on power loss).
        fs::write(dir.path().join(SNAPSHOTS_FILE), "{not valid json").expect("corrupt snapshots");
        fs::write(dir.path().join(SETTINGS_FILE), "<<<corrupt>>>").expect("corrupt settings");

        let recovered =
            AppStorage::with_base_dir(dir.path().to_path_buf()).expect("startup must recover");
        let state = recovered.get_state_snapshot();
        assert_eq!(state.accounts.len(), 1);
        assert_eq!(state.accounts[0].account_id, "acct-keep");
        assert!(state.snapshots.is_empty());
        assert_eq!(
            state.settings.polling_interval_seconds,
            DEFAULT_POLLING_INTERVAL_SECONDS
        );
        assert!(dir.path().join(SNAPSHOTS_CORRUPT_FILE).exists());
        assert!(dir.path().join(SETTINGS_CORRUPT_FILE).exists());
        assert!(!dir.path().join(SNAPSHOTS_FILE).exists());
        assert!(!dir.path().join(SETTINGS_FILE).exists());
    }

    #[test]
    fn persists_alert_state_quarantines_corrupt_alerts_and_defaults_legacy_alert_settings() {
        let dir = tempdir().expect("tempdir");
        // Legacy settings without thresholdAlertsEnabled / resetCompletedAlertsEnabled load as true.
        fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{
              "quotaDisplayMode": "used",
              "compactResetMode": "datetime",
              "pollingIntervalSeconds": 30,
              "pollingIntervalCustomized": true,
              "usdToKrwRate": 1400.0,
              "widgetAlwaysOnTop": true,
              "widgetExpanded": false,
              "widgetOpacity": 0.9,
              "widgetClickThrough": false
            }"#,
        )
        .expect("write legacy settings");
        fs::write(dir.path().join(ALERTS_FILE), "{corrupt").expect("write corrupt alerts");

        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("recover");
        let settings = store.get_state_snapshot().settings;
        assert!(settings.threshold_alerts_enabled);
        assert!(settings.reset_completed_alerts_enabled);
        assert!(dir.path().join(ALERTS_CORRUPT_FILE).exists());

        store
            .mutate_alert_state(|alerts| {
                let inserted = alerts.mark_fired_if_new("acct:five_hour:ts:70".to_string());
                ((), inserted)
            })
            .expect("save alerts");
        assert!(dir.path().join(ALERTS_FILE).exists());

        let reloaded = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("reload");
        let fired = reloaded
            .mutate_alert_state(|alerts| (alerts.has_fired("acct:five_hour:ts:70"), false))
            .expect("read alerts");
        assert!(fired);
    }

    fn success_snapshot(account_id: &str, fetched_at: &str) -> AccountQuotaSnapshot {
        AccountQuotaSnapshot {
            fetched_at: fetched_at.to_string(),
            is_stale: false,
            error_message: None,
            ..AccountQuotaSnapshot::stale_empty(
                account_id.to_string(),
                ProviderType::Claude,
                String::new(),
            )
        }
    }

    #[test]
    fn files_are_written_only_when_their_content_changed() {
        let dir = tempdir().expect("tempdir");
        seed_two_accounts(dir.path());
        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("load");
        let files = [ACCOUNTS_FILE, SNAPSHOTS_FILE, SETTINGS_FILE];
        let clear = || {
            for file in files {
                let _ = fs::remove_file(dir.path().join(file));
            }
        };
        let written = || files.map(|file| dir.path().join(file).exists());

        clear();
        store.modify_settings(|s| s.widget_opacity = DEFAULT_WIDGET_OPACITY).unwrap();
        store.update_account("acct-a", |_| {}).unwrap();
        assert_eq!(written(), [false, false, false]);

        // A successful poll changes the values, not the account list.
        let fetched_at = "2026-12-30T01:00:00Z";
        store.record_account("acct-a", |a| a.last_success_at = Some(fetched_at.to_string()));
        assert!(store.record_snapshot(success_snapshot("acct-a", fetched_at)));
        assert_eq!(written(), [false, true, false]);

        clear();
        store.modify_settings(|s| s.widget_opacity = 0.5).unwrap();
        assert_eq!(written(), [false, false, true]);

        clear();
        store.record_account("acct-a", |a| a.backoff_until = Some(fetched_at.to_string()));
        assert_eq!(written(), [true, false, false]);
    }

    #[test]
    fn time_of_the_last_success_is_restored_from_the_snapshot() {
        let dir = tempdir().expect("tempdir");
        seed_two_accounts(dir.path());
        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("load");
        store.record_snapshot(success_snapshot("acct-a", "2026-12-30T01:00:00Z"));

        let reloaded = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("reload");
        let last_success = |id: &str| reloaded.find_account(id).unwrap().last_success_at;
        assert_eq!(last_success("acct-a").as_deref(), Some("2026-12-30T01:00:00Z"));
        assert_eq!(last_success("acct-b"), None);
    }

    #[test]
    fn unsaved_user_changes_are_undone_but_poll_results_hold_and_are_saved_later() {
        let dir = tempdir().expect("tempdir");
        seed_two_accounts(dir.path());
        let store = AppStorage::with_base_dir(dir.path().to_path_buf()).expect("load");
        // A folder in place of the file makes every write fail.
        let block = |file: &str| {
            let path = dir.path().join(file);
            let _ = fs::remove_file(&path);
            fs::create_dir(&path).unwrap();
        };
        block(ACCOUNTS_FILE);
        block(SETTINGS_FILE);

        assert!(store.modify_settings(|s| s.widget_opacity = 0.5).is_err());
        assert!(store.update_account("acct-a", |a| a.enabled = false).is_err());
        assert!(store.remove_account("acct-b").is_err());
        let state = store.get_state_snapshot();
        assert_eq!(state.settings.widget_opacity, DEFAULT_WIDGET_OPACITY);
        assert!(state.accounts[0].enabled);
        assert_eq!(account_ids(&store), ["acct-a", "acct-b"]);

        let until = "2026-12-30T01:00:00Z";
        let limited = store.record_account("acct-a", |a| a.backoff_until = Some(until.to_string()));
        assert!(limited.is_some());

        fs::remove_dir(dir.path().join(ACCOUNTS_FILE)).unwrap();
        store.record_account("acct-a", |_| {});
        let (accounts, _) = load_accounts(dir.path()).unwrap();
        assert_eq!(accounts[0].backoff_until.as_deref(), Some(until));
    }
}
