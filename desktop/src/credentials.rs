//! Local 0600 credential file + in-memory zeroizing cache.
//!
//! Storing API keys in a dedicated user-only (0600) file outside `settings.db`
//! avoids repeated macOS login Keychain password prompts across ad-hoc signed
//! builds while still isolating secrets by connection ID, protocol, and URL.
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
use voice::writing::Connection;
use zeroize::Zeroizing;

type Secret = Arc<Zeroizing<String>>;

#[derive(Clone)]
pub struct Vault {
    path: PathBuf,
    cache: Arc<Mutex<HashMap<String, Secret>>>,
}

// A different destination must never receive a secret stored for the old one,
// even when reusing the same config ID.
fn account(c: &Connection) -> Result<String> {
    let identity = format!("{}|{:?}|{}", c.id, c.protocol, c.url()?);
    Ok(format!("{:x}", Sha256::digest(identity)))
}

fn read_store(path: &Path) -> Result<BTreeMap<String, String>> {
    match std::fs::read_to_string(path) {
        Ok(raw) if !raw.trim().is_empty() => Ok(serde_json::from_str(&raw)?),
        Ok(_) => Ok(BTreeMap::new()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
        Err(e) => Err(e.into()),
    }
}

fn write_store(path: &Path, map: &BTreeMap<String, String>) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let data = serde_json::to_vec_pretty(map)?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)?;
        f.write_all(&data)?;
        f.sync_all()?;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    {
        std::fs::write(&tmp, &data)?;
    }
    std::fs::rename(&tmp, path)?;
    Ok(())
}

impl Vault {
    pub fn new(root: &Path) -> Self {
        Self {
            path: root.join("credentials.json"),
            cache: Arc::default(),
        }
    }

    pub async fn read(&self, c: &Connection, _retry: bool) -> Result<Secret> {
        let id = account(c)?;
        let vault = self.clone();
        tauri::async_runtime::spawn_blocking(move || vault.read_sync(&id)).await?
    }

    fn read_sync(&self, id: &str) -> Result<Secret> {
        let mut cache = self.cache.lock().unwrap();
        if let Some(value) = cache.get(id) {
            return Ok(value.clone());
        }
        let map = read_store(&self.path)?;
        let value = Arc::new(Zeroizing::new(map.get(id).cloned().unwrap_or_default()));
        cache.insert(id.into(), value.clone());
        Ok(value)
    }

    pub fn write(&self, c: &Connection, value: &str) -> Result<()> {
        let id = account(c)?;
        self.write_sync(&id, value)
    }

    fn write_sync(&self, id: &str, value: &str) -> Result<()> {
        let mut cache = self.cache.lock().unwrap();
        let mut map = read_store(&self.path)?;
        if value.is_empty() {
            map.remove(id);
            write_store(&self.path, &map)?;
            cache.remove(id);
        } else {
            map.insert(id.into(), value.into());
            write_store(&self.path, &map)?;
            cache.insert(id.into(), Arc::new(Zeroizing::new(value.into())));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voice::writing::Protocol;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "murmink-vault-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn isolates_by_endpoint_and_persists_with_user_only_permissions() -> Result<()> {
        let dir = temp_dir("persist");
        let vault = Vault::new(&dir);
        let mut c = Connection {
            id: "editor".into(),
            name: "test".into(),
            protocol: Protocol::Openai,
            base_url: "https://example.test/v1".into(),
            model: "model".into(),
        };
        assert_eq!(vault.read_sync(&account(&c)?)?.as_str(), "");
        vault.write(&c, "secret-1")?;
        assert_eq!(vault.read_sync(&account(&c)?)?.as_str(), "secret-1");

        // Fresh Vault instance reads the persisted key from disk.
        let reloaded = Vault::new(&dir);
        assert_eq!(reloaded.read_sync(&account(&c)?)?.as_str(), "secret-1");

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("credentials.json"))?
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600);
        }

        // Changing base URL or protocol never leaks the old secret.
        c.base_url = "https://other.test/v1".into();
        assert_eq!(reloaded.read_sync(&account(&c)?)?.as_str(), "");
        c.base_url = "https://example.test/v1".into();
        c.protocol = Protocol::Anthropic;
        assert_eq!(reloaded.read_sync(&account(&c)?)?.as_str(), "");

        // Deleting clears both cache and file entry.
        c.protocol = Protocol::Openai;
        reloaded.write(&c, "")?;
        assert_eq!(Vault::new(&dir).read_sync(&account(&c)?)?.as_str(), "");

        std::fs::remove_dir_all(dir)?;
        Ok(())
    }
}
