use super::{
    has_script_overrides, inject_runtime_params, parse_profile, CoreEngine, CoreError,
    OverridePipeline, PipelineOutcome, RuntimeInjection, YamlSyntaxValidator,
};
use rclash_core::config::{DnsPreferences, Preferences};
use std::sync::Arc;

pub enum MobileProfile {
    Saved,
    Candidate(Arc<String>),
    /// A chain edit already includes the overrides and dialer choices.
    Merged(String),
}

impl OverridePipeline {
    /// Both mobile hosts use embedded Concord. Check the injected document in memory,
    /// then let the core validate the staged bytes before confirming the update.
    pub fn prepare_mobile(
        &self,
        id: &str,
        source: MobileProfile,
        prefs: &Preferences,
        dns: Option<DnsPreferences>,
    ) -> Result<PipelineOutcome, CoreError> {
        let index = self.store.try_load_index()?;
        let profile = index
            .profiles
            .iter()
            .find(|p| p.id == id)
            .ok_or_else(|| CoreError::NotFound("配置不存在".into()))?;
        if has_script_overrides(&index, profile) {
            return Err(CoreError::Unsupported("请先停用 JS 覆写".into()));
        }
        let mut doc = match source {
            MobileProfile::Saved => self.static_chain_doc(&index, profile, None)?,
            MobileProfile::Candidate(yaml) => {
                self.static_chain_doc(&index, profile, Some(&yaml))?
            }
            MobileProfile::Merged(yaml) => parse_profile(&yaml)?,
        };
        let mut injection = RuntimeInjection::managed(prefs, false);
        injection.engine = CoreEngine::Concord;
        injection.allow_lan = false;
        if let Some(dns) = dns {
            injection.dns = dns;
        }
        inject_runtime_params(&mut doc, &injection)?;
        YamlSyntaxValidator::validate_doc(&doc)?;
        let yaml = serde_yaml_ng::to_string(&doc)
            .map_err(|err| CoreError::Serialization(err.to_string()))?;
        Ok(PipelineOutcome {
            success: true,
            rolled_back_to_last_good: false,
            error: None,
            console_logs: Vec::new(),
            base_yaml: String::new(),
            runtime_yaml: Some(yaml),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProfileStore;
    use rclash_core::{
        config::{AppPaths, ProfileIndex},
        models::OverrideKind,
    };

    #[test]
    fn mobile_preparation_applies_overrides_once_and_preserves_rollback() {
        let dir = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(AppPaths {
            config_dir: dir.path().join("config"),
            data_dir: dir.path().join("data"),
        });
        let mut index = ProfileIndex::default();
        let profile = store
            .create_local_profile(&mut index, "mobile", "rules: [saved]")
            .unwrap();
        let id = &profile.id;
        store
            .add_profile_override(
                &mut index,
                id,
                "append",
                OverrideKind::YamlMerge,
                "append-rules: [extra]",
            )
            .unwrap();
        let path = store.paths().runtime_config_file();
        let pipeline = OverridePipeline::new(store.clone());
        let prefs = Preferences {
            managed_mixed_port: 7890,
            managed_allow_lan: true,
            ..Default::default()
        };
        let prepare = |source| pipeline.prepare_mobile(id, source, &prefs, None);
        let saved = prepare(MobileProfile::Saved).unwrap();
        assert!(saved.base_yaml.is_empty());
        let original = saved.runtime_yaml.as_deref().unwrap();
        assert_eq!(
            parse_profile(original).unwrap()["rules"][0].as_str(),
            Some("saved")
        );
        pipeline.stage(&saved).unwrap().confirm().unwrap();
        let no_port = Preferences {
            managed_mixed_port: 0,
            ..prefs.clone()
        };
        assert!(pipeline
            .prepare_mobile(id, MobileProfile::Saved, &no_port, None)
            .is_err());

        index.profiles[0]
            .proxy_chains
            .insert("Exit".into(), "Hop".into());
        store.save_index(&index).unwrap();
        let raw = "proxies: [{name: Exit, type: socks5}, {name: Hop, type: socks5}]\nrules: [new]";
        let candidate = prepare(MobileProfile::Candidate(Arc::new(raw.into()))).unwrap();
        let merged = pipeline
            .prepare_static_chain(&index, &index.profiles[0], raw)
            .unwrap();
        let preview = prepare(MobileProfile::Merged(merged)).unwrap();
        assert_eq!(candidate.runtime_yaml, preview.runtime_yaml);
        let staged = pipeline.stage(&candidate).unwrap();
        let doc = parse_profile(staged.yaml()).unwrap();
        assert_eq!(doc["mixed-port"].as_u64(), Some(7890));
        assert_eq!(doc["allow-lan"].as_bool(), Some(false));
        assert_eq!(doc["proxies"][0]["dialer-proxy"].as_str(), Some("Hop"));
        assert_eq!(doc["rules"].as_sequence().unwrap().len(), 2);
        assert_eq!(doc["rules"][1].as_str(), Some("extra"));
        staged.rollback().unwrap();
        assert!(prepare(MobileProfile::Candidate(Arc::new("rules: []".into()))).is_err());
        assert!(prepare(MobileProfile::Merged("invalid-force-fail: true".into())).is_err());
        store
            .add_global_override(
                &mut index,
                "script",
                OverrideKind::JsScript,
                "function main(c) { return c; }",
            )
            .unwrap();
        assert!(matches!(
            prepare(MobileProfile::Merged("rules: []".into())),
            Err(CoreError::Unsupported(_))
        ));
        assert_eq!(std::fs::read_to_string(path).unwrap(), original);
        assert_eq!(store.read_profile_yaml(&profile).unwrap(), "rules: [saved]");
    }
}
