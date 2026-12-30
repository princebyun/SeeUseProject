use crate::models::{ProviderType, APP_IDENTIFIER};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, MutexGuard};
use thiserror::Error;
use windows::core::HSTRING;
use windows::Win32::Foundation::ERROR_NOT_FOUND;
use windows::Win32::Security::Credentials::{
    CredDeleteW, CredEnumerateW, CredFree, CREDENTIALW, CRED_TYPE_GENERIC,
};

const VAULT_KEY_PREFIX: &str = "usagepulse:";
const DEFAULT_KEYRING_SERVICE: &str = APP_IDENTIFIER;

/// What the Windows Credential Manager holds for an account. Logins of local tools are read from
/// their own files and never copied here; copies made by earlier versions are only deleted.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AccountCredentials {
    ClaudeWebSession {
        session_key: String,
    },
}

// Custom Debug implementation ensures secrets are NEVER printed in logs or panics.
impl fmt::Debug for AccountCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AccountCredentials::ClaudeWebSession { .. } => f
                .debug_struct("ClaudeWebSession")
                .field("session_key", &"[REDACTED]")
                .finish(),
        }
    }
}

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("credential not found for account `{0}`")]
    NotFound(String),
    #[error("OS credential manager error: {0}")]
    Keyring(String),
    #[error("credential serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    /// The stored bytes are no text, so a later attempt can not read them either.
    #[error("stored credential is damaged")]
    Damaged,
}

pub fn make_vault_key(provider: ProviderType, account_id: &str) -> String {
    format!("{VAULT_KEY_PREFIX}{}:{}", provider.as_str(), account_id)
}

pub trait CredentialVault: Send + Sync {
    fn put_credentials(
        &self,
        provider: ProviderType,
        account_id: &str,
        creds: &AccountCredentials,
    ) -> Result<(), VaultError>;

    fn get_credentials(
        &self,
        provider: ProviderType,
        account_id: &str,
    ) -> Result<AccountCredentials, VaultError>;

    fn delete_credentials(
        &self,
        provider: ProviderType,
        account_id: &str,
    ) -> Result<(), VaultError>;
}

/// The Credential Manager loses changes that are made at the same time, even of different entries: a
/// deleted login was there again, a saved one could not be read. Every access holds this lock.
fn exclusive_access() -> MutexGuard<'static, ()> {
    static ACCESS: Mutex<()> = Mutex::new(());
    ACCESS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

pub struct OsKeyringVault {
    service_name: String,
}

impl OsKeyringVault {
    pub fn new() -> Self {
        Self {
            service_name: DEFAULT_KEYRING_SERVICE.to_string(),
        }
    }

    pub fn with_service_name(service_name: impl Into<String>) -> Self {
        Self {
            service_name: service_name.into(),
        }
    }

    fn entry(&self, provider: ProviderType, account_id: &str) -> Result<keyring::Entry, VaultError> {
        let user_key = make_vault_key(provider, account_id);
        keyring::Entry::new(&self.service_name, &user_key)
            .map_err(|e| VaultError::Keyring(e.to_string()))
    }

    /// Deletes every login of this app, also of accounts that are no longer in `accounts.json`, and
    /// returns how many there were.
    pub fn delete_all(&self) -> Result<usize, VaultError> {
        let failed = |e: windows::core::Error| VaultError::Keyring(e.to_string());
        let _access = exclusive_access();
        let names = self.saved_names().map_err(failed)?;
        for name in &names {
            // SAFETY: the string outlives the call.
            unsafe { CredDeleteW(&HSTRING::from(name), CRED_TYPE_GENERIC, None) }.map_err(failed)?;
        }
        Ok(names.len())
    }

    /// Names in the Credential Manager. `keyring` calls an entry `<user key>.<service name>`.
    fn saved_names(&self) -> windows::core::Result<Vec<String>> {
        let suffix = format!(".{}", self.service_name);
        let filter = HSTRING::from(format!("{VAULT_KEY_PREFIX}*"));
        let mut count = 0u32;
        let mut entries: *mut *mut CREDENTIALW = std::ptr::null_mut();
        // SAFETY: Windows fills both values, and they are only read after it reports success.
        if let Err(err) = unsafe { CredEnumerateW(&filter, None, &mut count, &mut entries) } {
            return if err.code() == ERROR_NOT_FOUND.to_hresult() {
                Ok(Vec::new())
            } else {
                Err(err)
            };
        }
        // SAFETY: `entries` points to `count` valid credentials until `CredFree`, and the names are
        // copied before that.
        let names = unsafe {
            let names = std::slice::from_raw_parts(entries, count as usize)
                .iter()
                .filter(|entry| (***entry).Type == CRED_TYPE_GENERIC)
                .filter_map(|entry| (**entry).TargetName.to_string().ok())
                .filter(|name| name.starts_with(VAULT_KEY_PREFIX) && name.ends_with(&suffix))
                .collect();
            CredFree(entries.cast());
            names
        };
        Ok(names)
    }
}

impl Default for OsKeyringVault {
    fn default() -> Self {
        Self::new()
    }
}

impl CredentialVault for OsKeyringVault {
    fn put_credentials(
        &self,
        provider: ProviderType,
        account_id: &str,
        creds: &AccountCredentials,
    ) -> Result<(), VaultError> {
        let entry = self.entry(provider, account_id)?;
        let json = serde_json::to_string(creds)?;
        let _access = exclusive_access();
        entry
            .set_password(&json)
            .map_err(|e| VaultError::Keyring(e.to_string()))
    }

    fn get_credentials(
        &self,
        provider: ProviderType,
        account_id: &str,
    ) -> Result<AccountCredentials, VaultError> {
        let entry = self.entry(provider, account_id)?;
        let _access = exclusive_access();
        match entry.get_password() {
            Ok(raw) => Ok(serde_json::from_str(&raw)?),
            Err(keyring::Error::NoEntry) => Err(VaultError::NotFound(account_id.to_string())),
            Err(keyring::Error::BadEncoding(_)) => Err(VaultError::Damaged),
            Err(e) => Err(VaultError::Keyring(e.to_string())),
        }
    }

    fn delete_credentials(
        &self,
        provider: ProviderType,
        account_id: &str,
    ) -> Result<(), VaultError> {
        let entry = self.entry(provider, account_id)?;
        let _access = exclusive_access();
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(VaultError::Keyring(e.to_string())),
        }
    }
}

#[derive(Default)]
pub struct InMemoryVault {
    entries: Mutex<HashMap<String, AccountCredentials>>,
}

impl InMemoryVault {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CredentialVault for InMemoryVault {
    fn put_credentials(
        &self,
        provider: ProviderType,
        account_id: &str,
        creds: &AccountCredentials,
    ) -> Result<(), VaultError> {
        let key = make_vault_key(provider, account_id);
        self.entries
            .lock()
            .expect("vault mutex poisoned")
            .insert(key, creds.clone());
        Ok(())
    }

    fn get_credentials(
        &self,
        provider: ProviderType,
        account_id: &str,
    ) -> Result<AccountCredentials, VaultError> {
        let key = make_vault_key(provider, account_id);
        self.entries
            .lock()
            .expect("vault mutex poisoned")
            .get(&key)
            .cloned()
            .ok_or_else(|| VaultError::NotFound(account_id.to_string()))
    }

    fn delete_credentials(
        &self,
        provider: ProviderType,
        account_id: &str,
    ) -> Result<(), VaultError> {
        let key = make_vault_key(provider, account_id);
        self.entries
            .lock()
            .expect("vault mutex poisoned")
            .remove(&key);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[test]
    fn isolates_multiple_accounts_per_provider_and_redacts_debug() {
        let vault = InMemoryVault::new();

        let claude_personal = AccountCredentials::ClaudeWebSession {
            session_key: "sk-ant-sid01-secret-personal".to_string(),
        };
        let claude_work = AccountCredentials::ClaudeWebSession {
            session_key: "sk-ant-sid01-secret-work".to_string(),
        };
        let same_id_other_provider = AccountCredentials::ClaudeWebSession {
            session_key: "sk-ant-sid01-secret-other".to_string(),
        };

        // Ensure Debug never leaks secret values
        let debug_str = format!("{claude_personal:?}");
        assert!(!debug_str.contains("sk-ant-sid01"));
        assert!(debug_str.contains("[REDACTED]"));

        vault
            .put_credentials(ProviderType::Claude, "acct-personal", &claude_personal)
            .unwrap();
        vault
            .put_credentials(ProviderType::Claude, "acct-work", &claude_work)
            .unwrap();
        vault
            .put_credentials(ProviderType::Gemini, "acct-personal", &same_id_other_provider)
            .unwrap();

        assert_eq!(
            vault
                .get_credentials(ProviderType::Claude, "acct-personal")
                .unwrap(),
            claude_personal
        );
        assert_eq!(
            vault
                .get_credentials(ProviderType::Claude, "acct-work")
                .unwrap(),
            claude_work
        );
        assert_eq!(
            vault
                .get_credentials(ProviderType::Gemini, "acct-personal")
                .unwrap(),
            same_id_other_provider
        );

        vault
            .delete_credentials(ProviderType::Claude, "acct-work")
            .unwrap();
        assert!(matches!(
            vault.get_credentials(ProviderType::Claude, "acct-work"),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn copies_of_old_versions_are_refused_without_showing_their_tokens() {
        let old = r#"{"kind":"claude_oauth","access_token":"sk-ant-oat01-old","refresh_token":null}"#;
        let err = serde_json::from_str::<AccountCredentials>(old).unwrap_err();
        assert!(!err.to_string().contains("sk-ant-oat01"), "{err}");
    }

    #[test]
    fn windows_credential_manager_roundtrip() {
        let test_service = format!("com.usagepulse.desktop.test.{}", Uuid::new_v4());
        let vault = OsKeyringVault::with_service_name(test_service);
        let account_id = format!("test-{}", Uuid::new_v4());

        let creds = AccountCredentials::ClaudeWebSession {
            session_key: "mock-session-key-roundtrip".to_string(),
        };

        vault
            .put_credentials(ProviderType::Claude, &account_id, &creds)
            .expect("write to Windows Credential Manager");

        let loaded = vault
            .get_credentials(ProviderType::Claude, &account_id)
            .expect("read from Windows Credential Manager");
        assert_eq!(loaded, creds);

        vault
            .delete_credentials(ProviderType::Claude, &account_id)
            .expect("delete from Windows Credential Manager");

        assert!(matches!(
            vault.get_credentials(ProviderType::Claude, &account_id),
            Err(VaultError::NotFound(_))
        ));
    }

    #[test]
    fn forgetting_all_logins_leaves_other_programs_alone() {
        let service = format!("com.usagepulse.desktop.test.{}", Uuid::new_v4());
        let vault = OsKeyringVault::with_service_name(service.clone());
        // Another service whose name only begins the same way.
        let other = OsKeyringVault::with_service_name(format!("{service}.other"));
        let creds = AccountCredentials::ClaudeWebSession {
            session_key: "mock-session-key".to_string(),
        };
        for account_id in ["one", "two"] {
            vault
                .put_credentials(ProviderType::Claude, account_id, &creds)
                .unwrap();
        }
        other
            .put_credentials(ProviderType::Claude, "one", &creds)
            .unwrap();

        let deleted = vault.delete_all();
        let second_time = vault.delete_all();
        let kept = other.get_credentials(ProviderType::Claude, "one");
        other
            .delete_credentials(ProviderType::Claude, "one")
            .unwrap();

        assert_eq!(deleted.unwrap(), 2);
        assert_eq!(second_time.unwrap(), 0);
        assert_eq!(kept.unwrap(), creds);
        assert!(matches!(
            vault.get_credentials(ProviderType::Claude, "two"),
            Err(VaultError::NotFound(_))
        ));
    }
}
