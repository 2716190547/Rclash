use rclash_backend::profile_sync::SubscriptionSecrets;
use rclash_core::{
    config::{ensure_secure_dir, write_atomic_secure, AppPaths},
    CoreError,
};
use std::{collections::HashMap, fs, path::PathBuf, sync::Mutex};

pub struct FileSecrets {
    path: PathBuf,
    values: Mutex<HashMap<String, String>>,
}

impl FileSecrets {
    pub fn load(paths: &AppPaths) -> Result<Self, CoreError> {
        ensure_secure_dir(&paths.config_dir)?;
        let path = paths.config_dir.join("secrets.json");
        let values = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|_| CoreError::Serialization("Invalid secrets.json".into()))?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
            Err(err) => return Err(err.into()),
        };
        Ok(Self {
            path,
            values: Mutex::new(values),
        })
    }

    fn persist(&self, values: &HashMap<String, String>) -> Result<(), CoreError> {
        let bytes =
            serde_json::to_vec(values).map_err(|e| CoreError::Serialization(e.to_string()))?;
        write_atomic_secure(&self.path, &bytes)
    }
}

#[test]
fn removing_a_secret_then_restarting_keeps_other_references_intact() {
    let temp = tempfile::tempdir().unwrap();
    let paths = AppPaths {
        config_dir: temp.path().into(),
        data_dir: temp.path().into(),
    };
    let vault = FileSecrets::load(&paths).unwrap();
    let first = vault.insert("first").unwrap();
    let second = vault.insert("second").unwrap();
    vault.remove(&first).unwrap();
    let vault = FileSecrets::load(&paths).unwrap();
    let third = vault.insert("third").unwrap();
    assert_ne!(second, third);
    assert_eq!(vault.get(&second).unwrap(), "second");
}

impl SubscriptionSecrets for FileSecrets {
    fn insert(&self, value: &str) -> Result<String, CoreError> {
        let mut values = self
            .values
            .lock()
            .map_err(|_| CoreError::Transport("secret vault lock poisoned".into()))?;
        // Sparse keys survive a restart after another subscription was removed.
        let mut id = values.len();
        while values.contains_key(&id.to_string()) {
            id += 1;
        }
        let key = id.to_string();
        let mut next = values.clone();
        next.insert(key.clone(), value.to_owned());
        self.persist(&next)?;
        *values = next;
        Ok(key)
    }
    fn get(&self, key: &str) -> Result<String, CoreError> {
        self.values
            .lock()
            .map_err(|_| CoreError::Transport("secret vault lock poisoned".into()))?
            .get(key)
            .cloned()
            .ok_or_else(|| CoreError::NotFound("Stored secret".into()))
    }
    fn remove(&self, key: &str) -> Result<(), CoreError> {
        let mut values = self
            .values
            .lock()
            .map_err(|_| CoreError::Transport("secret vault lock poisoned".into()))?;
        let mut next = values.clone();
        next.remove(key);
        self.persist(&next)?;
        *values = next;
        Ok(())
    }
}
