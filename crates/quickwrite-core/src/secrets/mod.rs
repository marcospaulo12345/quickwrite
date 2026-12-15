use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
#[cfg(test)]
use std::sync::Mutex;

use thiserror::Error;

use crate::config::APP_ID;

#[allow(dead_code)]
pub const EXTERNAL_API_KEY_NAME: &str = "external_provider_api_key";

#[derive(Debug, Error)]
pub enum SecretError {
    #[error("secret key name cannot be empty")]
    EmptyKey,
    #[error("secret value cannot be empty")]
    EmptyValue,
    #[error("secret backend error: {0}")]
    Backend(String),
}

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Abstraction over credential storage so unit tests never touch the user's real GNOME Keyring.
pub trait SecretStore: Send + Sync {
    fn set_secret<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<(), SecretError>>;
    fn get_secret<'a>(&'a self, key: &'a str)
    -> BoxFuture<'a, Result<Option<String>, SecretError>>;
    fn delete_secret<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), SecretError>>;
}

/// Pure-Rust GNOME Keyring (Freedesktop Secret Service) implementation via `oo7`.
pub struct Oo7SecretStore;

impl Oo7SecretStore {
    pub fn new() -> Self {
        Self
    }

    fn item_attributes(key: &str) -> HashMap<&'static str, String> {
        let mut attrs = HashMap::with_capacity(2);
        attrs.insert("app_id", APP_ID.to_owned());
        attrs.insert("secret_key", key.to_owned());
        attrs
    }
}

impl Default for Oo7SecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretStore for Oo7SecretStore {
    fn set_secret<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<(), SecretError>> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(SecretError::EmptyKey);
            }
            if value.is_empty() {
                return Err(SecretError::EmptyValue);
            }
            let keyring = oo7::Keyring::new()
                .await
                .map_err(|e| SecretError::Backend(e.to_string()))?;
            let attrs = Self::item_attributes(key);
            let label = format!("QuickWrite ({key})");
            keyring
                .create_item(&label, &attrs, oo7::Secret::text(value), true)
                .await
                .map_err(|e| SecretError::Backend(e.to_string()))?;
            Ok(())
        })
    }

    fn get_secret<'a>(
        &'a self,
        key: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, SecretError>> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(SecretError::EmptyKey);
            }
            let keyring = oo7::Keyring::new()
                .await
                .map_err(|e| SecretError::Backend(e.to_string()))?;
            let attrs = Self::item_attributes(key);
            let items = keyring
                .search_items(&attrs)
                .await
                .map_err(|e| SecretError::Backend(e.to_string()))?;
            let Some(item) = items.into_iter().next() else {
                return Ok(None);
            };
            let secret = item
                .secret()
                .await
                .map_err(|e| SecretError::Backend(e.to_string()))?;
            let text = std::str::from_utf8(secret.as_bytes())
                .map_err(|e| SecretError::Backend(format!("stored secret is not UTF-8: {e}")))?
                .to_owned();
            Ok(Some(text))
        })
    }

    fn delete_secret<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), SecretError>> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(SecretError::EmptyKey);
            }
            let keyring = oo7::Keyring::new()
                .await
                .map_err(|e| SecretError::Backend(e.to_string()))?;
            let attrs = Self::item_attributes(key);
            keyring
                .delete(&attrs)
                .await
                .map_err(|e| SecretError::Backend(e.to_string()))?;
            Ok(())
        })
    }
}

/// In-memory secret store used for unit tests without touching system keyring.
#[cfg(test)]
#[derive(Default)]
pub struct InMemorySecretStore {
    values: Mutex<HashMap<String, String>>,
}

#[cfg(test)]
impl SecretStore for InMemorySecretStore {
    fn set_secret<'a>(
        &'a self,
        key: &'a str,
        value: &'a str,
    ) -> BoxFuture<'a, Result<(), SecretError>> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(SecretError::EmptyKey);
            }
            if value.is_empty() {
                return Err(SecretError::EmptyValue);
            }
            self.values
                .lock()
                .map_err(|_| SecretError::Backend("mutex poisoned".to_owned()))?
                .insert(key.to_owned(), value.to_owned());
            Ok(())
        })
    }

    fn get_secret<'a>(
        &'a self,
        key: &'a str,
    ) -> BoxFuture<'a, Result<Option<String>, SecretError>> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(SecretError::EmptyKey);
            }
            Ok(self
                .values
                .lock()
                .map_err(|_| SecretError::Backend("mutex poisoned".to_owned()))?
                .get(key)
                .cloned())
        })
    }

    fn delete_secret<'a>(&'a self, key: &'a str) -> BoxFuture<'a, Result<(), SecretError>> {
        Box::pin(async move {
            if key.trim().is_empty() {
                return Err(SecretError::EmptyKey);
            }
            self.values
                .lock()
                .map_err(|_| SecretError::Backend("mutex poisoned".to_owned()))?
                .remove(key);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn roundtrips_and_deletes_secrets_in_memory() {
        let store = InMemorySecretStore::default();
        assert_eq!(store.get_secret(EXTERNAL_API_KEY_NAME).await.unwrap(), None);

        store
            .set_secret(EXTERNAL_API_KEY_NAME, "gsk_test_12345")
            .await
            .unwrap();
        assert_eq!(
            store.get_secret(EXTERNAL_API_KEY_NAME).await.unwrap(),
            Some("gsk_test_12345".to_owned())
        );

        store.delete_secret(EXTERNAL_API_KEY_NAME).await.unwrap();
        assert_eq!(store.get_secret(EXTERNAL_API_KEY_NAME).await.unwrap(), None);
    }

    #[tokio::test]
    async fn rejects_empty_key_or_value() {
        let store = InMemorySecretStore::default();
        assert!(matches!(
            store.set_secret("", "abc").await,
            Err(SecretError::EmptyKey)
        ));
        assert!(matches!(
            store.set_secret(EXTERNAL_API_KEY_NAME, "").await,
            Err(SecretError::EmptyValue)
        ));
    }
}
