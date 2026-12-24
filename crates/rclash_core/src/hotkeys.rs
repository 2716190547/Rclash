//! Shared global hotkey configuration and atomic registration helper.
//! Reused by desktop hosts (GPUI `rclash_app` and Rune `rclash_rune`).
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fmt::Display;
use std::hash::Hash;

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

/// Applies a desired set of global shortcuts atomically (adapted from Rplayer's `hotkeys.rs`).
///
/// New chords are registered before old ones are removed. On any registration failure, only the
/// newly added chords are rolled back so existing bindings remain intact. Any chord whose
/// unregistration fails stays in `ids` so the next update can retry removing it.
pub fn update_bindings<K, Id, E>(
    ids: &mut HashMap<K, Id>,
    wanted: &[K],
    mut register: impl FnMut(K) -> Result<Id, E>,
    mut unregister: impl FnMut(Id) -> Result<(), E>,
    mut is_unknown_id: impl FnMut(&E) -> bool,
    mut format_error: impl FnMut(&K, &E) -> String,
) -> Result<(), String>
where
    K: Clone + Eq + Hash + Display,
    Id: Copy,
{
    let mut added = Vec::new();
    let mut failure = None;
    for key in wanted {
        if ids.contains_key(key) {
            continue;
        }
        match register(key.clone()) {
            Ok(id) => {
                ids.insert(key.clone(), id);
                added.push(key);
            }
            Err(err) => {
                failure = Some(format_error(key, &err));
                break;
            }
        }
    }
    let rollback = failure.is_some();
    ids.retain(|key, id| {
        let keep = if rollback {
            !added.contains(&key)
        } else {
            wanted.contains(key)
        };
        if keep {
            return true;
        }
        match unregister(*id) {
            Ok(()) => false,
            Err(err) if is_unknown_id(&err) => false,
            Err(err) => {
                failure = Some(format_error(key, &err));
                true
            }
        }
    });
    failure.map_or(Ok(()), Err)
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

    #[test]
    fn update_bindings_rolls_back_partial_registration_and_retries_unregister() {
        #[derive(Debug)]
        enum ErrKind {
            Conflict,
            Unknown,
            Busy,
        }
        let mut ids: HashMap<&'static str, u32> = HashMap::new();
        let mut next = 0;
        let err = update_bindings(
            &mut ids,
            &["ctrl+alt+1", "ctrl+alt+2", "ctrl+alt+3"],
            |_| {
                next += 1;
                if next == 3 {
                    Err(ErrKind::Conflict)
                } else {
                    Ok(next)
                }
            },
            |_| Ok(()),
            |e| matches!(e, ErrKind::Unknown),
            |k, e| format!("{k}:{e:?}"),
        )
        .unwrap_err();
        assert!(err.contains("ctrl+alt+3"));
        assert!(ids.is_empty());

        update_bindings(
            &mut ids,
            &["ctrl+alt+1"],
            |_| Ok::<_, ErrKind>(10),
            |_| Ok(()),
            |e| matches!(e, ErrKind::Unknown),
            |k, e| format!("{k}:{e:?}"),
        )
        .unwrap();
        assert!(update_bindings(
            &mut ids,
            &[],
            |_| unreachable!(),
            |_| Err(ErrKind::Busy),
            |e| matches!(e, ErrKind::Unknown),
            |k, e| format!("{k}:{e:?}"),
        )
        .is_err());
        assert_eq!(ids.len(), 1);
        update_bindings(
            &mut ids,
            &[],
            |_| unreachable!(),
            |_| Ok(()),
            |e| matches!(e, ErrKind::Unknown),
            |k, e| format!("{k}:{e:?}"),
        )
        .unwrap();
        assert!(ids.is_empty());
    }
}
