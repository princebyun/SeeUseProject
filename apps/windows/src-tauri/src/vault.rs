use crate::models::{ProviderType, APP_IDENTIFIER};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::sync::Mutex;
use thiserror::Error;

const DEFAULT_KEYRING_SERVICE: &str = APP_IDENTIFIER;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AccountCredentials {
    ClaudeWebSession {
        session_key: String,
    },
    ClaudeOauth {
        access_token: String,
        refresh_token: Option<String>,
        expires_at_ms: Option<i64>,
    },
    GeminiOauth {
        access_token: String,
        refresh_token: Option<String>,
        expiry_date_ms: Option<i64>,
        client_id: Option<String>,
        client_secret: Option<String>,
        companion_project: Option<String>,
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
            AccountCredentials::ClaudeOauth { expires_at_ms, .. } => f
                .debug_struct("ClaudeOauth")
                .field("access_token", &"[REDACTED]")
                .field("refresh_token", &"[REDACTED]")
                .field("expires_at_ms", expires_at_ms)
                .finish(),
            AccountCredentials::GeminiOauth {
                expiry_date_ms,
                companion_project,
                ..
            } => f
                .debug_struct("GeminiOauth")
                .field("access_token", &"[REDACTED]")
                .field("refresh_token", &"[REDACTED]")
                .field("expiry_date_ms", expiry_date_ms)
                .field("companion_project", companion_project)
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
}

pub fn make_vault_key(provider: ProviderType, account_id: &str) -> String {
    format!("usagepulse:{}:{}", provider.as_str(), account_id)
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
        match entry.get_password() {
            Ok(raw) => Ok(serde_json::from_str(&raw)?),
            Err(keyring::Error::NoEntry) => Err(VaultError::NotFound(account_id.to_string())),
            Err(e) => Err(VaultError::Keyring(e.to_string())),
        }
    }

    fn delete_credentials(
        &self,
        provider: ProviderType,
        account_id: &str,
    ) -> Result<(), VaultError> {
        let entry = self.entry(provider, account_id)?;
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
        let gemini_personal = AccountCredentials::GeminiOauth {
            access_token: "ya29.personal-token".to_string(),
            refresh_token: Some("1//personal-refresh".to_string()),
            expiry_date_ms: Some(1_800_000_000_000),
            client_id: None,
            client_secret: None,
            companion_project: Some("proj-1".to_string()),
        };

        // Ensure Debug never leaks secret values
        let debug_str = format!("{claude_personal:?} {gemini_personal:?}");
        assert!(!debug_str.contains("sk-ant-sid01"));
        assert!(!debug_str.contains("ya29."));
        assert!(debug_str.contains("[REDACTED]"));

        vault
            .put_credentials(ProviderType::Claude, "acct-personal", &claude_personal)
            .unwrap();
        vault
            .put_credentials(ProviderType::Claude, "acct-work", &claude_work)
            .unwrap();
        vault
            .put_credentials(ProviderType::Gemini, "acct-personal", &gemini_personal)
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
            gemini_personal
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
}
