//! Secrets of ShapeIt — the chat model key, printer API keys — kept only in
//! the keyring of the system: Windows Credential Manager, macOS Keychain,
//! Secret Service on Linux (MY-82 rule 26). They never go to settings
//! files, logs or crash dumps.
//!
//! Code takes a [`SecretStore`], so tests use [`MemoryStore`] and never
//! touch the keyring of the machine they run on.

use std::collections::HashMap;
use std::sync::Mutex;

const SERVICE: &str = "ShapeIt";

/// The secrets ShapeIt keeps.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SecretId {
    /// The key of the external chat model.
    ChatKey,
    /// The API key of a printer, by the printer's id in the settings.
    PrinterKey(String),
}

impl SecretId {
    fn account(&self) -> String {
        match self {
            SecretId::ChatKey => "chat-model-key".to_owned(),
            SecretId::PrinterKey(id) => format!("printer-key:{id}"),
        }
    }
}

/// Why a secret could not be read or written.
#[derive(Debug)]
pub enum SecretError {
    /// The system has no keyring service, or it refused access (for
    /// example, no Secret Service on a minimal Linux desktop).
    Unavailable(String),
}

impl std::fmt::Display for SecretError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SecretError::Unavailable(why) => write!(f, "the system keyring is unavailable: {why}"),
        }
    }
}

impl std::error::Error for SecretError {}

impl SecretError {
    /// Fluent keys of the message and of the next step for the user.
    pub fn message_keys(&self) -> (&'static str, &'static str) {
        ("secret-unavailable", "secret-unavailable-next")
    }
}

/// Where secrets are kept.
pub trait SecretStore: Send + Sync {
    /// The secret, or `None` if none is stored.
    fn get(&self, id: &SecretId) -> Result<Option<String>, SecretError>;
    fn set(&self, id: &SecretId, value: &str) -> Result<(), SecretError>;
    /// Removes the secret; removing a missing one is not an error.
    fn delete(&self, id: &SecretId) -> Result<(), SecretError>;
}

/// The keyring of the system.
#[derive(Debug, Default)]
pub struct SystemStore;

impl SystemStore {
    fn entry(id: &SecretId) -> Result<keyring::Entry, SecretError> {
        keyring::Entry::new(SERVICE, &id.account())
            .map_err(|e| SecretError::Unavailable(e.to_string()))
    }
}

impl SecretStore for SystemStore {
    fn get(&self, id: &SecretId) -> Result<Option<String>, SecretError> {
        match Self::entry(id)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(SecretError::Unavailable(e.to_string())),
        }
    }

    fn set(&self, id: &SecretId, value: &str) -> Result<(), SecretError> {
        Self::entry(id)?
            .set_password(value)
            .map_err(|e| SecretError::Unavailable(e.to_string()))
    }

    fn delete(&self, id: &SecretId) -> Result<(), SecretError> {
        match Self::entry(id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(SecretError::Unavailable(e.to_string())),
        }
    }
}

/// Secrets in memory, for tests and for `serve` sessions that must not
/// touch the keyring.
#[derive(Debug, Default)]
pub struct MemoryStore {
    values: Mutex<HashMap<SecretId, String>>,
}

impl MemoryStore {
    fn lock(&self) -> Result<std::sync::MutexGuard<'_, HashMap<SecretId, String>>, SecretError> {
        self.values
            .lock()
            .map_err(|_| SecretError::Unavailable("store poisoned".to_owned()))
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, id: &SecretId) -> Result<Option<String>, SecretError> {
        Ok(self.lock()?.get(id).cloned())
    }

    fn set(&self, id: &SecretId, value: &str) -> Result<(), SecretError> {
        self.lock()?.insert(id.clone(), value.to_owned());
        Ok(())
    }

    fn delete(&self, id: &SecretId) -> Result<(), SecretError> {
        self.lock()?.remove(id);
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn memory_store_round_trip() {
        let store = MemoryStore::default();
        let id = SecretId::PrinterKey("voron".into());
        assert_eq!(store.get(&id).unwrap(), None);
        store.set(&id, "abc123").unwrap();
        assert_eq!(store.get(&id).unwrap().as_deref(), Some("abc123"));
        store.delete(&id).unwrap();
        store.delete(&id).unwrap();
        assert_eq!(store.get(&id).unwrap(), None);
    }

    #[test]
    fn accounts_are_distinct() {
        assert_ne!(
            SecretId::ChatKey.account(),
            SecretId::PrinterKey("chat-model-key".into()).account()
        );
    }
}
