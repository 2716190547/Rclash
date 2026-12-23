use crate::ProfileStore;
use rclash_core::{
    config::{write_atomic_secure, write_new_secure, ProfileIndex},
    models::{Profile, ProfileKind},
    CoreError,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
struct Backup {
    id: String,
    index: ProfileIndex,
    yaml: Option<String>,
    runtime: Option<String>,
}

fn journal(store: &ProfileStore) -> PathBuf {
    store.paths().config_dir.join("subscription.pending.json")
}

fn read_optional(path: &Path) -> Result<Option<String>, CoreError> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Some(fs::read_to_string(path)?)),
        Ok(_) => Err(CoreError::Validation(
            "Invalid subscription transaction file".into(),
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

fn target(store: &ProfileStore, index: &ProfileIndex, id: &str) -> Result<PathBuf, CoreError> {
    let profile = index
        .profiles
        .iter()
        .find(|profile| {
            profile.id == id && matches!(profile.kind, ProfileKind::Subscription { .. })
        })
        .ok_or_else(|| CoreError::Validation("Subscription no longer exists".into()))?;
    let path = store.profile_file_path(profile);
    let dir = store.paths().profiles_dir();
    if path.parent() != Some(dir.as_path()) || !fs::symlink_metadata(dir)?.is_dir() {
        return Err(CoreError::Validation(
            "Invalid subscription directory".into(),
        ));
    }
    Ok(path)
}

pub fn recover_subscription(store: &ProfileStore) -> Result<(), CoreError> {
    let path = journal(store);
    let Some(raw) = read_optional(&path)? else {
        return Ok(());
    };
    let previous: Backup = serde_json::from_str(&raw)
        .map_err(|_| CoreError::Validation("Invalid subscription recovery record".into()))?;
    let yaml = target(store, &previous.index, &previous.id)?;
    if let Some(bytes) = previous.yaml {
        write_atomic_secure(&yaml, bytes.as_bytes())?;
    } else if yaml.try_exists()? {
        fs::remove_file(yaml)?;
    }
    if let Some(runtime) = previous.runtime {
        write_atomic_secure(&store.paths().runtime_config_file(), runtime.as_bytes())?;
    }
    store.save_index(&previous.index)?;
    fs::remove_file(path)?;
    Ok(())
}

pub struct RefreshTransaction {
    store: ProfileStore,
    id: String,
    pending: bool,
}

impl RefreshTransaction {
    pub fn begin(
        store: &ProfileStore,
        index: &ProfileIndex,
        profile: &Profile,
        live: bool,
    ) -> Result<Self, CoreError> {
        let path = target(store, index, &profile.id)?;
        let backup = Backup {
            id: profile.id.clone(),
            index: index.clone(),
            yaml: read_optional(&path)?,
            runtime: if live {
                Some(fs::read_to_string(store.paths().runtime_config_file())?)
            } else {
                None
            },
        };
        let bytes = serde_json::to_vec(&backup)
            .map_err(|_| CoreError::Serialization("Subscription recovery record".into()))?;
        write_new_secure(&journal(store), &bytes)?;
        Ok(Self {
            store: store.clone(),
            id: profile.id.clone(),
            pending: true,
        })
    }

    pub fn commit(mut self, index: &ProfileIndex, yaml: &str) -> Result<(), CoreError> {
        let result = (|| {
            let path = target(&self.store, index, &self.id)?;
            write_atomic_secure(&path, yaml.as_bytes())?;
            self.store.save_index(index)?;
            fs::remove_file(journal(&self.store))?;
            Ok(())
        })();
        if result.is_err() {
            recover_subscription(&self.store)?;
        }
        self.pending = false;
        result
    }
}

impl Drop for RefreshTransaction {
    fn drop(&mut self) {
        if self.pending {
            let _ = recover_subscription(&self.store);
        }
    }
}

#[test]
fn reopening_interrupted_subscription_restores_all_files() {
    let temp = tempfile::tempdir().unwrap();
    let store = ProfileStore::new(rclash_core::config::AppPaths {
        config_dir: temp.path().join("config"),
        data_dir: temp.path().join("data"),
    });
    let mut index = ProfileIndex::default();
    let profile = store
        .create_subscription_profile(
            &mut index,
            "one",
            "https://example.invalid",
            "rules: []",
            None,
            None,
            None,
        )
        .unwrap();
    let runtime = store.paths().runtime_config_file();
    fs::write(&runtime, "old").unwrap();
    let transaction = RefreshTransaction::begin(&store, &index, &profile, true).unwrap();
    store.write_profile_yaml(&profile, "rules: [new]").unwrap();
    fs::write(&runtime, "new").unwrap();
    store.save_index(&ProfileIndex::default()).unwrap();
    std::mem::forget(transaction);
    assert_eq!(super::open_library(&store).unwrap(), index);
    assert_eq!(store.read_profile_yaml(&profile).unwrap(), "rules: []");
    assert_eq!(fs::read_to_string(runtime).unwrap(), "old");
    assert!(!journal(&store).exists());
}
