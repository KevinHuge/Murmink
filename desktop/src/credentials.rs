//! One lazy credential lookup per connection and process. Never serialize this state.
use anyhow::{bail, Result};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use voice::writing::Connection;
use zeroize::Zeroizing;

type Secret = Arc<Zeroizing<String>>;

#[derive(Default, Clone)]
pub struct Vault(Arc<Mutex<HashMap<String, Option<Secret>>>>);

// Keep the existing credential-store identity. A different destination must
// never receive a secret cached for the old one, even with the same config ID.
fn account(c: &Connection) -> Result<String> {
    let identity = format!("{}|{:?}|{}", c.id, c.protocol, c.url()?);
    Ok(format!("{:x}", Sha256::digest(identity)))
}
fn entry(id: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("org.voiceinput.desktop", id)?)
}

impl Vault {
    pub async fn read(&self, c: &Connection, retry: bool) -> Result<Secret> {
        let id = account(c)?;
        let vault = self.clone();
        tauri::async_runtime::spawn_blocking(move || {
            vault.lookup(&id, retry, || match entry(&id)?.get_password() {
                Ok(s) => Ok(s),
                Err(keyring::Error::NoEntry) => Ok(String::new()),
                Err(e) => Err(e.into()),
            })
        })
        .await?
    }

    fn lookup(
        &self,
        id: &str,
        retry: bool,
        load: impl FnOnce() -> Result<String>,
    ) -> Result<Secret> {
        // Serialize the first read with edits and simultaneous test requests.
        let mut cache = self.0.lock().unwrap();
        match cache.get(id) {
            Some(Some(value)) => return Ok(value.clone()),
            Some(None) if !retry => bail!("无法读取密钥，请在 API 连接中测试连接以重试。 / Test the connection to retry credential access."),
            _ => {}
        }
        match load() {
            Ok(s) => {
                let value = Arc::new(Zeroizing::new(s));
                cache.insert(id.into(), Some(value.clone()));
                Ok(value)
            }
            Err(_) => {
                // Denial is not a blank key. No further automatic prompts this run.
                cache.insert(id.into(), None);
                bail!("无法读取密钥，请在 API 连接中测试连接以重试。 / Test the connection to retry credential access.")
            }
        }
    }

    pub fn write(&self, c: &Connection, value: &str) -> Result<()> {
        let id = account(c)?;
        self.replace(&id, value, || {
            if value.is_empty() {
                match entry(&id)?.delete_credential() {
                    Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                    Err(e) => Err(e.into()),
                }
            } else {
                Ok(entry(&id)?.set_password(value)?)
            }
        })
    }

    fn replace(&self, id: &str, value: &str, store: impl FnOnce() -> Result<()>) -> Result<()> {
        let mut cache = self.0.lock().unwrap();
        if value.is_empty() {
            cache.remove(id);
            return store();
        }
        store()?;
        cache.insert(id.into(), Some(Arc::new(Zeroizing::new(value.into()))));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voice::writing::Protocol;

    #[test]
    fn caches_only_for_the_same_endpoint_and_updates_after_writes() -> Result<()> {
        let vault = Vault::default();
        let mut c = Connection {
            id: "editor".into(),
            name: "test".into(),
            protocol: Protocol::Openai,
            base_url: "https://example.test/v1".into(),
            model: "model".into(),
        };
        let id = account(&c)?;
        let mut calls = 0;
        for _ in 0..10 {
            let key = vault.lookup(&id, false, || {
                calls += 1;
                Ok("original".into())
            })?;
            assert_eq!(key.as_str(), "original");
        }
        assert_eq!(calls, 1);
        c.base_url = "https://other.test/v1".into();
        assert_ne!(account(&c)?, id);
        c.base_url = "https://example.test/v1".into();
        c.protocol = Protocol::Anthropic;
        assert_ne!(account(&c)?, id);
        vault.replace(&id, "new", || Ok(()))?;
        assert!(vault.replace(&id, "failed", || bail!("failed")).is_err());
        assert_eq!(vault.lookup(&id, false, || unreachable!())?.as_str(), "new");
        vault.replace(&id, "", || Ok(()))?;
        assert_eq!(vault.lookup(&id, false, || Ok(String::new()))?.as_str(), "");
        Ok(())
    }

    #[test]
    fn denial_requires_explicit_retry() -> Result<()> {
        let v = Vault::default();
        assert!(v.lookup("id", false, || bail!("denied")).is_err());
        assert!(v.lookup("id", false, || unreachable!()).is_err());
        assert_eq!(
            v.lookup("id", true, || Ok("allowed".into()))?.as_str(),
            "allowed"
        );
        assert_eq!(
            v.lookup("id", false, || unreachable!())?.as_str(),
            "allowed"
        );
        Ok(())
    }
}
