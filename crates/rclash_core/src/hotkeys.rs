//! Shared global hotkey configuration.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyAction {
    TogglePanel,
    ToggleProxyPower,
    ToggleSystemProxy,
    ToggleTun,
    EnterLightweight,
    ReactivateSubscription,
}

impl HotkeyAction {
    pub const ALL: [Self; 6] = [
        Self::TogglePanel,
        Self::ToggleProxyPower,
        Self::ToggleSystemProxy,
        Self::ToggleTun,
        Self::EnterLightweight,
        Self::ReactivateSubscription,
    ];

    pub fn label(self, i18n: &'static crate::i18n::I18nStrings) -> &'static str {
        match self {
            HotkeyAction::TogglePanel => i18n.hotkey_toggle_panel,
            HotkeyAction::ToggleProxyPower => i18n.hotkey_toggle_proxy,
            HotkeyAction::ToggleSystemProxy => i18n.hotkey_toggle_sysproxy,
            HotkeyAction::ToggleTun => i18n.hotkey_toggle_tun,
            HotkeyAction::EnterLightweight => i18n.hotkey_enter_lightweight,
            HotkeyAction::ReactivateSubscription => i18n.hotkey_reactivate_subscription,
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Self::TogglePanel => "toggle_panel",
            Self::ToggleProxyPower => "toggle_proxy_power",
            Self::ToggleSystemProxy => "toggle_system_proxy",
            Self::ToggleTun => "toggle_tun",
            Self::EnterLightweight => "enter_lightweight",
            Self::ReactivateSubscription => "reactivate_subscription",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyPreferences {
    pub enabled: bool,
    /// Canonical lowercase shortcut strings (`ctrl+alt+shift+super+<key>`).
    /// Missing entries are unbound by default so enabling hotkeys never hijacks existing shortcuts.
    pub bindings: BTreeMap<HotkeyAction, String>,
}

impl HotkeyPreferences {
    pub fn binding(&self, action: HotkeyAction) -> &str {
        self.bindings.get(&action).map(String::as_str).unwrap_or("")
    }

    pub fn set_binding(&mut self, action: HotkeyAction, spec: Option<String>) {
        match spec.map(|s| s.trim().to_ascii_lowercase()) {
            Some(clean) if !clean.is_empty() => {
                self.bindings.insert(action, clean);
            }
            _ => {
                self.bindings.remove(&action);
            }
        }
    }

    pub fn reset_all(&mut self) {
        self.bindings.clear();
    }

    pub fn find_conflict(&self, target: HotkeyAction, candidate: &str) -> Option<HotkeyAction> {
        let normalized = candidate.trim();
        if normalized.is_empty() {
            return None;
        }
        HotkeyAction::ALL
            .into_iter()
            .find(|&other| other != target && self.binding(other).eq_ignore_ascii_case(normalized))
    }

    pub fn has_bindings(&self) -> bool {
        self.bindings.values().any(|s| !s.trim().is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_round_trip_and_detect_conflicts() {
        let mut prefs = HotkeyPreferences::default();
        assert!(!prefs.enabled);
        assert!(!prefs.has_bindings());
        prefs.set_binding(HotkeyAction::TogglePanel, Some("Ctrl+Alt+P".into()));
        assert_eq!(prefs.binding(HotkeyAction::TogglePanel), "ctrl+alt+p");
        assert_eq!(
            prefs.find_conflict(HotkeyAction::ToggleTun, "ctrl+alt+p"),
            Some(HotkeyAction::TogglePanel)
        );
        assert_eq!(
            prefs.find_conflict(HotkeyAction::TogglePanel, "ctrl+alt+p"),
            None
        );
        prefs.set_binding(HotkeyAction::TogglePanel, None);
        assert!(!prefs.has_bindings());
    }
}
