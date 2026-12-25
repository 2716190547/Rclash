use rclash_core::{
    models::{ConnectionSnapshot, RuleEntry, RuleProvider},
    traits::CoreBackend,
    CoreError,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProviderKind {
    Proxy,
    Rule,
}

impl ProviderKind {
    pub async fn refresh(self, backend: &dyn CoreBackend, name: String) -> Result<(), CoreError> {
        match self {
            Self::Proxy => backend.refresh_proxy_provider(name).await,
            Self::Rule => backend.refresh_rule_provider(name).await,
        }
    }
}

pub async fn fetch_rules(
    backend: &dyn CoreBackend,
) -> (
    Result<RuleSnapshot, CoreError>,
    Result<Vec<RuleProvider>, CoreError>,
) {
    let (rules, providers) = futures::join!(backend.get_rules(), backend.get_rule_providers());
    (rules.map(RuleSnapshot::from), providers)
}

#[derive(Default)]
pub struct RuleSnapshot {
    rows: Box<[RuleEntry]>,
    catch_all: Option<String>,
}

impl From<Vec<RuleEntry>> for RuleSnapshot {
    fn from(rows: Vec<RuleEntry>) -> Self {
        let catch_all = rows
            .iter()
            .find(|rule| {
                rule.rule_type.eq_ignore_ascii_case("Match")
                    || rule.rule_type.eq_ignore_ascii_case("Final")
            })
            .map(|rule| rule.proxy.to_string());
        Self {
            rows: rows.into_boxed_slice(),
            catch_all,
        }
    }
}

impl std::ops::Deref for RuleSnapshot {
    type Target = [RuleEntry];

    fn deref(&self) -> &Self::Target {
        &self.rows
    }
}

impl RuleSnapshot {
    pub fn catch_all_target(&self) -> Option<&str> {
        self.catch_all.as_deref()
    }

    pub fn release_rows(&mut self) {
        self.rows = Box::default();
    }
}

impl crate::RowIndices {
    pub fn rules(rows: &[RuleEntry], query: &str) -> Self {
        if query.trim().is_empty() {
            Self::All(rows.len())
        } else {
            Self::Mapped(rclash_core::formatting::filter_rules_indices(rows, query).into())
        }
    }
}

pub async fn close_connections(
    backend: &dyn CoreBackend,
    id: Option<String>,
) -> Result<ConnectionSnapshot, CoreError> {
    match id {
        Some(id) => backend.close_connection(id).await?,
        None => backend.close_all_connections().await?,
    }
    backend.get_connections().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RowIndices;

    #[test]
    fn releasing_rules_keeps_only_the_first_catch_all_target() {
        let mut rules = RuleSnapshot::from(vec![
            RuleEntry {
                rule_type: "FINAL".into(),
                proxy: "Auto".into(),
                ..Default::default()
            },
            RuleEntry {
                rule_type: "Match".into(),
                proxy: "Fallback".into(),
                ..Default::default()
            },
        ]);
        assert!(matches!(RowIndices::rules(&rules, " "), RowIndices::All(2)));
        assert_eq!(RowIndices::rules(&rules, "fallback").source(0), 1);
        rules.release_rows();
        assert!(rules.is_empty());
        assert_eq!(rules.catch_all_target(), Some("Auto"));
    }
}
