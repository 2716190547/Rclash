use crate::EndpointSession;
use rclash_core::{
    buffers::redact_secrets,
    config::Preferences,
    models::{CoreConfig, CoreConfigPatch, RoutingMode},
    traits::CoreBackend,
    CoreError,
};

#[derive(Default)]
pub struct ModeChanges {
    pending: Option<RoutingMode>,
    pub(crate) revision: u64,
}

#[derive(Clone, Copy)]
pub struct ModeRequest {
    epoch: u64,
    revision: u64,
    target: RoutingMode,
}

pub struct ModeUpdate {
    pub save: bool,
    pub refresh_exit: bool,
    pub error: Option<String>,
    pub next: Option<ModeRequest>,
}

impl ModeRequest {
    pub async fn execute(self, backend: &dyn CoreBackend) -> Result<(), CoreError> {
        backend
            .patch_configs(CoreConfigPatch {
                mode: Some(self.target),
                ..Default::default()
            })
            .await
    }
}

impl EndpointSession {
    pub fn can_change_mode(&self) -> bool {
        self.capabilities.allow_runtime_config_patch
            || (self.backend.is_none() && self.active_endpoint.is_none())
    }

    pub fn pending_mode(&self) -> Option<RoutingMode> {
        self.modes.pending
    }

    pub fn begin_mode(&mut self, target: RoutingMode) -> Option<ModeRequest> {
        if !self.capabilities.allow_runtime_config_patch
            || self.modes.pending.replace(target).is_some()
        {
            return None;
        }
        Some(ModeRequest {
            epoch: self.epoch,
            revision: self.modes.revision,
            target,
        })
    }

    pub fn finish_mode(
        &mut self,
        request: ModeRequest,
        result: Result<(), CoreError>,
        config: &mut CoreConfig,
        preferences: &mut Preferences,
    ) -> Option<ModeUpdate> {
        if request.epoch != self.epoch || request.revision != self.modes.revision {
            return None;
        }
        let wanted = self.modes.pending.take()?;
        self.modes.revision = self.modes.revision.wrapping_add(1);
        let save = result.is_ok();
        let refresh_exit = save && config.mode != request.target;
        if save {
            config.mode = request.target;
            preferences.routing_mode = request.target;
        }
        let next = if wanted != request.target && wanted != config.mode {
            self.begin_mode(wanted)
        } else {
            None
        };
        let error = result
            .err()
            .filter(|_| wanted == request.target)
            .map(|err| redact_secrets(&err.to_string()));
        Some(ModeUpdate {
            save,
            refresh_exit,
            error,
            next,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rclash_core::BackendCapabilities;

    #[test]
    fn serialized_modes_only_persist_confirmations() {
        let mut session = EndpointSession::default();
        assert!(session.begin_mode(RoutingMode::Direct).is_none());
        assert!(session.pending_mode().is_none());
        session.capabilities = BackendCapabilities::managed();
        let mut config = CoreConfig::default();
        let mut prefs = Preferences::default();
        let first = session.begin_mode(RoutingMode::Global).unwrap();
        assert!(session.begin_mode(RoutingMode::Direct).is_none());
        assert_eq!(config.mode, RoutingMode::Rule);
        let confirmed = session
            .finish_mode(first, Ok(()), &mut config, &mut prefs)
            .unwrap();
        assert!(confirmed.refresh_exit);
        let second = confirmed.next.unwrap();
        assert!(session
            .finish_mode(first, Ok(()), &mut config, &mut prefs)
            .is_none());
        let failed = session
            .finish_mode(
                second,
                Err(CoreError::Unauthorized),
                &mut config,
                &mut prefs,
            )
            .unwrap();
        assert!(failed.error.is_some() && !failed.save && !failed.refresh_exit);
        assert_eq!(config.mode, RoutingMode::Global);
        assert_eq!(prefs.routing_mode, RoutingMode::Global);
        let late = session.begin_mode(RoutingMode::Direct).unwrap();
        session.disconnect();
        assert!(session
            .finish_mode(late, Ok(()), &mut config, &mut prefs)
            .is_none());
        assert_eq!(prefs.routing_mode, RoutingMode::Global);
    }
}
