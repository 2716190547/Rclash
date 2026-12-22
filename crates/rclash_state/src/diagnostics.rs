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

/// Keep the catch-all index with its immutable rows, including when the table is reset.
#[derive(Default)]
pub struct RuleSnapshot {
    rows: Box<[RuleEntry]>,
    catch_all: Option<usize>,
}

impl From<Vec<RuleEntry>> for RuleSnapshot {
    fn from(rows: Vec<RuleEntry>) -> Self {
        let catch_all = rows.iter().position(|rule| {
            rule.rule_type.eq_ignore_ascii_case("Match")
                || rule.rule_type.eq_ignore_ascii_case("Final")
        });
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
        Some(self.rows[self.catch_all?].proxy.as_str())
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
