use crate::script_engine::SubprocessScriptEngine;
use crate::storage::ProfileStore;
use futures::future::BoxFuture;
use rclash_core::config::{write_atomic_secure, CoreEngine, ProfileIndex};
use rclash_core::models::{
    CoreEndpoint, EndpointTransport, LogLevel, Override, OverrideKind, Profile, RoutingMode,
};
use rclash_core::traits::ScriptEngine;
use rclash_core::CoreError;
use serde_yaml_ng::{Mapping, Value};
use std::fs;
use std::path::{Path, PathBuf};
use tokio::process::Command;

pub trait ConfigValidator: Send + Sync {
    fn validate<'a>(
        &'a self,
        runtime_dir: &'a Path,
        candidate_file: &'a Path,
    ) -> BoxFuture<'a, Result<(), CoreError>>;
}

/// Validates candidate YAML by invoking `mihomo -t -d <runtime_dir> -f <candidate_file>`.
#[derive(Debug, Clone)]
pub struct MihomoCliValidator {
    pub mihomo_bin: PathBuf,
}

impl ConfigValidator for MihomoCliValidator {
    fn validate<'a>(
        &'a self,
        runtime_dir: &'a Path,
        candidate_file: &'a Path,
    ) -> BoxFuture<'a, Result<(), CoreError>> {
        Box::pin(async move {
            let output = Command::new(&self.mihomo_bin)
                .arg("-t")
                .arg("-d")
                .arg(runtime_dir)
                .arg("-f")
                .arg(candidate_file)
                .env("CLASH_RS_COMPATIBILITY_MODE", "1")
                .output()
                .await
                .map_err(|e| CoreError::Validation(format!("failed to run mihomo -t: {e}")))?;
            if output.status.success() {
                Ok(())
            } else {
                let stderr = String::from_utf8_lossy(&output.stderr);
                let stdout = String::from_utf8_lossy(&output.stdout);
                Err(CoreError::Validation(format!(
                    "mihomo -t failed: {}{}",
                    stdout.trim(),
                    stderr.trim()
                )))
            }
        })
    }
}

/// Validates a profile using Concord's standalone configuration check.
#[derive(Debug, Clone)]
pub struct ConcordCliValidator {
    pub binary_path: PathBuf,
}

impl ConfigValidator for ConcordCliValidator {
    fn validate<'a>(
        &'a self,
        _runtime_dir: &'a Path,
        candidate_file: &'a Path,
    ) -> BoxFuture<'a, Result<(), CoreError>> {
        Box::pin(async move {
            let output = Command::new(&self.binary_path)
                .args(["-t", "-c"])
                .arg(candidate_file)
                .kill_on_drop(true)
                .output()
                .await
                .map_err(|e| CoreError::Validation(format!("failed to run concord -t: {e}")))?;
            if output.status.success() {
                return Ok(());
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(CoreError::Validation(format!(
                "concord -t failed: {}{}",
                stdout.trim(),
                stderr.trim()
            )))
        })
    }
}

/// Built-in structural YAML validator when `mihomo` binary is not yet bundled (Stage 4).
#[derive(Debug, Clone, Default)]
pub struct YamlSyntaxValidator;

impl ConfigValidator for YamlSyntaxValidator {
    fn validate<'a>(
        &'a self,
        _runtime_dir: &'a Path,
        candidate_file: &'a Path,
    ) -> BoxFuture<'a, Result<(), CoreError>> {
        Box::pin(async move {
            let raw = fs::read_to_string(candidate_file)?;
            let val: Value = serde_yaml_ng::from_str(&raw)
                .map_err(|e| CoreError::Validation(format!("invalid YAML: {e}")))?;
            let Some(map) = val.as_mapping() else {
                return Err(CoreError::Validation(
                    "runtime config root must be a YAML mapping".into(),
                ));
            };
            let has_port = map.contains_key(Value::String("mixed-port".into()))
                || map.contains_key(Value::String("port".into()));
            if !has_port {
                return Err(CoreError::Validation(
                    "runtime config missing mixed-port or port".into(),
                ));
            }
            if map.get(Value::String("invalid-force-fail".into())).and_then(|v| v.as_bool())
                == Some(true)
            {
                return Err(CoreError::Validation(
                    "candidate rejected by validator (invalid-force-fail)".into(),
                ));
            }
            Ok(())
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct RuntimeInjection {
    pub engine: CoreEngine,
    pub mixed_port: u16,
    pub allow_lan: bool,
    pub ipv6: bool,
    pub log_level: LogLevel,
    pub routing_mode: Option<RoutingMode>,
    pub tun_enable: Option<bool>,
    pub external_controller: Option<String>,
    pub external_controller_unix: Option<String>,
    pub external_controller_pipe: Option<String>,
    pub secret: Option<String>,
}

impl RuntimeInjection {
    pub fn with_controller(mut self, endpoint: Option<&CoreEndpoint>) -> Self {
        if let Some(endpoint) = endpoint {
            match &endpoint.transport {
                EndpointTransport::Http { base_url, .. } => {
                    self.external_controller = base_url.strip_prefix("http://").map(str::to_owned);
                }
                EndpointTransport::UnixSocket { path } => {
                    self.external_controller_unix = Some(path.display().to_string());
                }
                EndpointTransport::NamedPipe { path } => {
                    self.external_controller_pipe = Some(path.clone());
                }
            }
            self.secret.clone_from(&endpoint.secret);
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineOutcome {
    pub success: bool,
    pub rolled_back_to_last_good: bool,
    pub error: Option<String>,
    pub console_logs: Vec<String>,
    pub base_yaml: String,
    pub runtime_yaml: Option<String>,
}

/// Deep-merges `patch` into `base`, supporting Clash Verge `prepend-*`, `append-*`, and `delete-*` list operators.
pub fn apply_yaml_merge(base: &mut Value, patch: &Value) {
    if patch.is_null() {
        return;
    }
    let (Some(base_map), Some(patch_map)) = (base.as_mapping_mut(), patch.as_mapping()) else {
        *base = patch.clone();
        return;
    };

    // First apply regular keys recursively (excluding list-operator keys)
    for (k, v) in patch_map {
        if let Some(ks) = k.as_str() {
            if ks.starts_with("prepend-") || ks.starts_with("append-") || ks.starts_with("delete-") {
                continue;
            }
        }
        if let Some(existing) = base_map.get_mut(k) {
            if existing.is_mapping() && v.is_mapping() {
                apply_yaml_merge(existing, v);
            } else {
                *existing = v.clone();
            }
        } else {
            base_map.insert(k.clone(), v.clone());
        }
    }

    // Then apply Clash Verge list operators: prepend-<target>, append-<target>, delete-<target>
    for (k, v) in patch_map {
        let Some(ks) = k.as_str() else {
            continue;
        };
        let Some(items) = v.as_sequence() else {
            continue;
        };
        if let Some(target) = ks.strip_prefix("prepend-") {
            let t_key = Value::String(target.to_string());
            let seq = ensure_sequence(base_map, t_key);
            let mut combined = items.clone();
            combined.append(seq);
            *seq = combined;
        } else if let Some(target) = ks.strip_prefix("append-") {
            let t_key = Value::String(target.to_string());
            let seq = ensure_sequence(base_map, t_key);
            seq.extend(items.iter().cloned());
        } else if let Some(target) = ks.strip_prefix("delete-") {
            let t_key = Value::String(target.to_string());
            if let Some(Value::Sequence(seq)) = base_map.get_mut(&t_key) {
                seq.retain(|entry| !items.iter().any(|del| entry_matches_delete(entry, del)));
            }
        }
    }
}

fn ensure_sequence(map: &mut Mapping, key: Value) -> &mut Vec<Value> {
    if !map.get(&key).is_some_and(Value::is_sequence) {
        map.insert(key.clone(), Value::Sequence(Vec::new()));
    }
    match map.get_mut(&key) {
        Some(Value::Sequence(seq)) => seq,
        _ => unreachable!(),
    }
}

fn entry_matches_delete(entry: &Value, del: &Value) -> bool {
    if entry == del {
        return true;
    }
    if let (Some(e_map), Some(d_str)) = (entry.as_mapping(), del.as_str()) {
        if let Some(name) = e_map
            .get(Value::String("name".into()))
            .and_then(|v| v.as_str())
        {
            return name == d_str;
        }
    }
    false
}

/// 6-stage deterministic OverridePipeline with validation & automatic `last_good` rollback.
pub struct OverridePipeline {
    store: ProfileStore,
}

impl OverridePipeline {
    pub fn new(store: ProfileStore) -> Self {
        Self { store }
    }

    pub async fn apply_and_commit<V: ConfigValidator + ?Sized>(
        &self,
        index: &ProfileIndex,
        profile: &Profile,
        injection: &RuntimeInjection,
        script_engine: &SubprocessScriptEngine,
        validator: &V,
    ) -> PipelineOutcome {
        if let Err(e) = self.store.ensure_layout() {
            return PipelineOutcome {
                success: false,
                rolled_back_to_last_good: false,
                error: Some(e.to_string()),
                console_logs: Vec::new(),
                base_yaml: String::new(),
                runtime_yaml: self.store.read_last_good_config(),
            };
        }

        let base_yaml = match self.store.read_profile_yaml(profile) {
            Ok(raw) => raw,
            Err(e) => {
                return self.rollback_outcome(e.to_string(), Vec::new(), String::new());
            }
        };

        // Stage 1: Parse base Profile YAML and expand YAML `&anchor` / `<<: *anchor`
        let mut doc: Value = match serde_yaml_ng::from_str(&base_yaml) {
            Ok(v) => v,
            Err(e) => {
                return self.rollback_outcome(
                    format!("failed to parse base profile YAML: {e}"),
                    Vec::new(),
                    base_yaml,
                );
            }
        };
        if let Err(e) = doc.apply_merge() {
            return self.rollback_outcome(
                format!("failed to expand YAML merge anchors: {e}"),
                Vec::new(),
                base_yaml,
            );
        }

        // Stage 2: Apply enabled Global YAML Merge overrides
        if let Err(e) = self.apply_yaml_overrides(&mut doc, &index.global_overrides) {
            return self.rollback_outcome(e.to_string(), Vec::new(), base_yaml);
        }

        // Stage 3: Apply enabled Profile YAML Merge overrides
        if let Err(e) = self.apply_yaml_overrides(&mut doc, &profile.overrides) {
            return self.rollback_outcome(e.to_string(), Vec::new(), base_yaml);
        }

        // Stage 4 & 5: Execute Global then Profile JS Script overrides in sandbox
        let mut console_logs = Vec::new();
        for ov in index
            .global_overrides
            .iter()
            .chain(profile.overrides.iter())
            .filter(|o| o.enabled && o.kind == OverrideKind::JsScript)
        {
            let script = match self.store.read_override_source(ov) {
                Ok(s) => s,
                Err(e) => {
                    return self.rollback_outcome(
                        format!("failed to read script {}: {e}", ov.name),
                        console_logs,
                        base_yaml,
                    );
                }
            };
            let config_json = match serde_json::to_string(&doc) {
                Ok(j) => j,
                Err(e) => {
                    return self.rollback_outcome(e.to_string(), console_logs, base_yaml);
                }
            };
            match script_engine
                .execute_with_logs(&script, &config_json, &profile.name)
                .await
            {
                Ok(out) => {
                    console_logs.extend(out.console_logs);
                    match serde_json::from_str::<Value>(&out.config_json) {
                        Ok(next_doc) => doc = next_doc,
                        Err(e) => {
                            return self.rollback_outcome(
                                format!("invalid JSON returned by {}: {e}", ov.name),
                                console_logs,
                                base_yaml,
                            );
                        }
                    }
                }
                Err((err, logs)) => {
                    console_logs.extend(logs);
                    return self.rollback_outcome(
                        format!("script '{}' failed: {err}", ov.name),
                        console_logs,
                        base_yaml,
                    );
                }
            }
        }

        // Stage 6: Inject Rclash managed runtime parameters so scripts cannot cut off control
        inject_runtime_params(&mut doc, injection);

        let candidate_yaml = match serde_yaml_ng::to_string(&doc) {
            Ok(s) => s,
            Err(e) => {
                return self.rollback_outcome(e.to_string(), console_logs, base_yaml);
            }
        };

        let candidate_path = self
            .store
            .paths()
            .runtime_dir()
            .join("runtime_config.candidate.yaml");
        if let Err(e) = write_atomic_secure(&candidate_path, candidate_yaml.as_bytes()) {
            return self.rollback_outcome(e.to_string(), console_logs, base_yaml);
        }

        // Stage 7: Validate candidate and atomically commit or roll back to last_good
        if let Err(err) = validator
            .validate(&self.store.paths().runtime_dir(), &candidate_path)
            .await
        {
            let _ = fs::remove_file(&candidate_path);
            return self.rollback_outcome(err.to_string(), console_logs, base_yaml);
        }
        let _ = fs::remove_file(&candidate_path);

        if let Err(e) = write_atomic_secure(
            &self.store.paths().runtime_config_file(),
            candidate_yaml.as_bytes(),
        ) {
            return self.rollback_outcome(e.to_string(), console_logs, base_yaml);
        }
        let _ = write_atomic_secure(
            &self.store.paths().last_good_config_file(),
            candidate_yaml.as_bytes(),
        );

        PipelineOutcome {
            success: true,
            rolled_back_to_last_good: false,
            error: None,
            console_logs,
            base_yaml,
            runtime_yaml: Some(candidate_yaml),
        }
    }

    /// Variant accepting any `ScriptEngine` trait object (useful for unit testing).
    pub async fn execute_with_trait<E: ScriptEngine + ?Sized, V: ConfigValidator + ?Sized>(
        &self,
        index: &ProfileIndex,
        profile: &Profile,
        injection: &RuntimeInjection,
        engine: &E,
        validator: &V,
    ) -> PipelineOutcome {
        let base_yaml = match self.store.read_profile_yaml(profile) {
            Ok(raw) => raw,
            Err(e) => return self.rollback_outcome(e.to_string(), Vec::new(), String::new()),
        };
        let mut doc: Value = match serde_yaml_ng::from_str(&base_yaml) {
            Ok(v) => v,
            Err(e) => return self.rollback_outcome(e.to_string(), Vec::new(), base_yaml),
        };
        if let Err(e) = doc.apply_merge() {
            return self.rollback_outcome(e.to_string(), Vec::new(), base_yaml);
        }
        if let Err(e) = self.apply_yaml_overrides(&mut doc, &index.global_overrides) {
            return self.rollback_outcome(e.to_string(), Vec::new(), base_yaml);
        }
        if let Err(e) = self.apply_yaml_overrides(&mut doc, &profile.overrides) {
            return self.rollback_outcome(e.to_string(), Vec::new(), base_yaml);
        }
        let mut console_logs = Vec::new();
        for ov in index
            .global_overrides
            .iter()
            .chain(profile.overrides.iter())
            .filter(|o| o.enabled && o.kind == OverrideKind::JsScript)
        {
            let Ok(script) = self.store.read_override_source(ov) else {
                return self.rollback_outcome("missing script".into(), console_logs, base_yaml);
            };
            let Ok(json) = serde_json::to_string(&doc) else {
                return self.rollback_outcome("json encode error".into(), console_logs, base_yaml);
            };
            match engine.execute_override(&script, &json, &profile.name).await {
                Ok(out) => {
                    console_logs.extend(out.console_logs);
                    match serde_json::from_str::<Value>(&out.config_json) {
                        Ok(next) => doc = next,
                        Err(e) => {
                            return self.rollback_outcome(e.to_string(), console_logs, base_yaml);
                        }
                    }
                }
                Err(e) => return self.rollback_outcome(e.to_string(), console_logs, base_yaml),
            }
        }
        inject_runtime_params(&mut doc, injection);
        let Ok(candidate_yaml) = serde_yaml_ng::to_string(&doc) else {
            return self.rollback_outcome("yaml encode error".into(), console_logs, base_yaml);
        };
        let candidate_path = self
            .store
            .paths()
            .runtime_dir()
            .join("runtime_config.candidate.yaml");
        let _ = self.store.ensure_layout();
        if let Err(e) = write_atomic_secure(&candidate_path, candidate_yaml.as_bytes()) {
            return self.rollback_outcome(e.to_string(), console_logs, base_yaml);
        }
        if let Err(err) = validator
            .validate(&self.store.paths().runtime_dir(), &candidate_path)
            .await
        {
            let _ = fs::remove_file(&candidate_path);
            return self.rollback_outcome(err.to_string(), console_logs, base_yaml);
        }
        let _ = fs::remove_file(&candidate_path);
        let _ = write_atomic_secure(
            &self.store.paths().runtime_config_file(),
            candidate_yaml.as_bytes(),
        );
        let _ = write_atomic_secure(
            &self.store.paths().last_good_config_file(),
            candidate_yaml.as_bytes(),
        );
        PipelineOutcome {
            success: true,
            rolled_back_to_last_good: false,
            error: None,
            console_logs,
            base_yaml,
            runtime_yaml: Some(candidate_yaml),
        }
    }

    fn apply_yaml_overrides(&self, doc: &mut Value, overrides: &[Override]) -> Result<(), CoreError> {
        for ov in overrides
            .iter()
            .filter(|o| o.enabled && o.kind == OverrideKind::YamlMerge)
        {
            let raw = self.store.read_override_source(ov)?;
            let mut patch: Value = serde_yaml_ng::from_str(&raw).map_err(|e| {
                CoreError::Validation(format!("invalid YAML merge '{}': {e}", ov.name))
            })?;
            patch
                .apply_merge()
                .map_err(|e| CoreError::Validation(format!("YAML anchor error in '{}': {e}", ov.name)))?;
            apply_yaml_merge(doc, &patch);
        }
        Ok(())
    }

    fn rollback_outcome(
        &self,
        error: String,
        console_logs: Vec<String>,
        base_yaml: String,
    ) -> PipelineOutcome {
        let last_good = self.store.read_last_good_config();
        let rolled_back = if let Some(ref good) = last_good {
            let _ = write_atomic_secure(&self.store.paths().runtime_config_file(), good.as_bytes());
            true
        } else {
            false
        };
        PipelineOutcome {
            success: false,
            rolled_back_to_last_good: rolled_back,
            error: Some(error),
            console_logs,
            base_yaml,
            runtime_yaml: last_good,
        }
    }
}

fn inject_runtime_params(doc: &mut Value, inj: &RuntimeInjection) {
    let Some(map) = doc.as_mapping_mut() else {
        return;
    };
    if inj.mixed_port > 0 {
        map.insert(
            Value::String("mixed-port".into()),
            Value::Number(inj.mixed_port.into()),
        );
    }
    map.insert(
        Value::String("allow-lan".into()),
        Value::Bool(inj.allow_lan),
    );
    map.insert(Value::String("ipv6".into()), Value::Bool(inj.ipv6));
    map.insert(
        Value::String("log-level".into()),
        Value::String(inj.log_level.as_mihomo_str().to_string()),
    );
    if let Some(mode) = inj.routing_mode {
        map.insert(
            Value::String("mode".into()),
            Value::String(mode.as_mihomo_str().to_string()),
        );
    }
    if let Some(tun_en) = inj.tun_enable {
        let tun_key = Value::String("tun".into());
        if !map.get(&tun_key).is_some_and(Value::is_mapping) {
            map.insert(tun_key.clone(), Value::Mapping(Mapping::new()));
        }
        if let Some(Value::Mapping(tun_map)) = map.get_mut(&tun_key) {
            tun_map.insert(Value::String("enable".into()), Value::Bool(tun_en));
            if tun_en {
                let stack_key = Value::String("stack".into());
                if !tun_map.contains_key(&stack_key) {
                    tun_map.insert(stack_key, Value::String("mixed".into()));
                }
                let auto_route_key = Value::String("auto-route".into());
                if !tun_map.contains_key(&auto_route_key) {
                    tun_map.insert(auto_route_key, Value::Bool(true));
                }
                let auto_detect_key = Value::String("auto-detect-interface".into());
                if !tun_map.contains_key(&auto_detect_key) {
                    tun_map.insert(auto_detect_key, Value::Bool(true));
                }
                let hijack_key = Value::String("dns-hijack".into());
                if !tun_map.contains_key(&hijack_key) {
                    tun_map.insert(
                        hijack_key,
                        Value::Sequence(vec![Value::String("any:53".into())]),
                    );
                }
            }
        }
        if tun_en {
            let dns_key = Value::String("dns".into());
            if !map.get(&dns_key).is_some_and(Value::is_mapping) {
                map.insert(dns_key.clone(), Value::Mapping(Mapping::new()));
            }
            if let Some(Value::Mapping(dns_map)) = map.get_mut(&dns_key) {
                let enable_key = Value::String("enable".into());
                if dns_map.get(&enable_key) != Some(&Value::Bool(true)) {
                    dns_map.insert(enable_key, Value::Bool(true));
                }
                let mode_key = Value::String("enhanced-mode".into());
                if !dns_map.contains_key(&mode_key) {
                    dns_map.insert(mode_key, Value::String("fake-ip".into()));
                }
                let ns_key = Value::String("nameserver".into());
                if !dns_map.contains_key(&ns_key) {
                    dns_map.insert(
                        ns_key,
                        Value::Sequence(vec![
                            Value::String("223.5.5.5".into()),
                            Value::String("119.29.29.29".into()),
                        ]),
                    );
                }
            }
        }
    }
    if let Some(ctrl) = &inj.external_controller {
        map.insert(
            Value::String("external-controller".into()),
            Value::String(ctrl.clone()),
        );
    }
    if let Some(unix) = &inj.external_controller_unix {
        map.insert(
            Value::String("external-controller-unix".into()),
            Value::String(unix.clone()),
        );
    }
    if let Some(pipe) = &inj.external_controller_pipe {
        map.insert(
            Value::String("external-controller-pipe".into()),
            Value::String(pipe.clone()),
        );
    }
    if let Some(sec) = &inj.secret {
        map.insert(Value::String("secret".into()), Value::String(sec.clone()));
    }
    match inj.engine {
        CoreEngine::Meow => normalize_dns_for_meow(map),
        CoreEngine::ClashRs => normalize_config_for_clash_rs(map),
        CoreEngine::Concord => {
            map.remove(Value::String("external-controller-unix".into()));
            map.remove(Value::String("external-controller-pipe".into()));
        }
        CoreEngine::Mihomo => {}
    }
}

fn normalize_meow_nameserver_entry(raw: &str) -> String {
    let Some((base, frag)) = raw.split_once('#') else {
        return raw.to_string();
    };
    if !frag.contains('=') {
        return raw.to_string();
    }
    if base.starts_with("https://") || base.starts_with("http://") {
        let sep = if base.contains('?') { '&' } else { '?' };
        format!("{base}{sep}{frag}")
    } else {
        base.to_string()
    }
}

fn normalize_dns_value_for_meow(val: &mut Value) {
    match val {
        Value::String(s) => {
            let normalized = normalize_meow_nameserver_entry(s);
            if normalized != *s {
                *s = normalized;
            }
        }
        Value::Sequence(seq) => {
            for item in seq {
                normalize_dns_value_for_meow(item);
            }
        }
        Value::Mapping(m) => {
            for (_, v) in m {
                normalize_dns_value_for_meow(v);
            }
        }
        _ => {}
    }
}

fn normalize_dns_for_meow(root: &mut Mapping) {
    let Some(Value::Mapping(dns_map)) = root.get_mut(Value::String("dns".into())) else {
        return;
    };
    for key in [
        "nameserver",
        "default-nameserver",
        "proxy-server-nameserver",
        "fallback",
        "direct-nameserver",
        "nameserver-policy",
    ] {
        if let Some(val) = dns_map.get_mut(Value::String(key.into())) {
            normalize_dns_value_for_meow(val);
        }
    }
}

/// Normalizes Mihomo-oriented profiles so `ibigbug/clash-rs` can load them cleanly:
/// - Strips explicit `network: tcp` from proxies (trojan/vmess converters reject `"tcp"` even though omitted `network` means TCP).
/// - Ensures `mmdb` and `geosite` default to Rclash's bundled asset filenames.
fn normalize_config_for_clash_rs(root: &mut Mapping) {
    if let Some(Value::Sequence(proxies)) = root.get_mut(Value::String("proxies".into())) {
        let network_key = Value::String("network".into());
        for entry in proxies {
            if let Some(proxy_map) = entry.as_mapping_mut() {
                let is_tcp = proxy_map
                    .get(&network_key)
                    .and_then(Value::as_str)
                    .is_some_and(|s| s.eq_ignore_ascii_case("tcp"));
                if is_tcp {
                    proxy_map.remove(&network_key);
                }
            }
        }
    }
    let mmdb_key = Value::String("mmdb".into());
    if !root.contains_key(&mmdb_key) {
        root.insert(mmdb_key, Value::String("Country.mmdb".into()));
    }
    let geosite_key = Value::String("geosite".into());
    if !root.contains_key(&geosite_key) {
        root.insert(geosite_key, Value::String("geosite.dat".into()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clash_rs_normalization_strips_network_tcp_and_sets_geodb_defaults() {
        let yaml = r#"
mixed-port: 7890
proxies:
  - name: t1
    type: trojan
    server: example.com
    port: 443
    password: secret
    network: tcp
  - name: v1
    type: vmess
    server: example.com
    port: 443
    uuid: 11111111-1111-1111-1111-111111111111
    alterId: 0
    cipher: auto
    network: ws
"#;
        let mut doc: Value = serde_yaml_ng::from_str(yaml).unwrap();
        let inj = RuntimeInjection {
            engine: CoreEngine::ClashRs,
            mixed_port: 7897,
            ..Default::default()
        };
        inject_runtime_params(&mut doc, &inj);
        let map = doc.as_mapping().unwrap();
        assert_eq!(
            map.get(Value::String("mmdb".into())).and_then(Value::as_str),
            Some("Country.mmdb")
        );
        assert_eq!(
            map.get(Value::String("geosite".into())).and_then(Value::as_str),
            Some("geosite.dat")
        );
        let proxies = map
            .get(Value::String("proxies".into()))
            .and_then(Value::as_sequence)
            .unwrap();
        assert!(!proxies[0]
            .as_mapping()
            .unwrap()
            .contains_key(Value::String("network".into())));
        assert_eq!(
            proxies[1]
                .as_mapping()
                .unwrap()
                .get(Value::String("network".into()))
                .and_then(Value::as_str),
            Some("ws")
        );
    }

    #[test]
    fn inject_runtime_params_writes_remembered_routing_mode() {
        let yaml = "mixed-port: 7890\nmode: rule\n";
        let mut doc: Value = serde_yaml_ng::from_str(yaml).unwrap();
        let inj = RuntimeInjection {
            routing_mode: Some(RoutingMode::Global),
            ..Default::default()
        };
        inject_runtime_params(&mut doc, &inj);
        assert_eq!(
            doc.as_mapping()
                .unwrap()
                .get(Value::String("mode".into()))
                .and_then(Value::as_str),
            Some("global")
        );
    }
}
