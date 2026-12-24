//! Global OS hotkeys for the GPUI desktop app.
//!
//! Reuses `rune-shell`'s native desktop backends (macOS Carbon without Accessibility permission,
//! Windows `RegisterHotKey`, Linux X11/Wayland GlobalShortcuts portal), `rclash_core::hotkeys`'s
//! atomic rollback algorithm adapted from Rplayer, and ZMark's GPUI keystroke formatting.
use crate::state::{
    handle_main_window_closed, open_or_focus_main_window, AppStore, GlobalMainWindow,
};
use gpui::{App, Context, Global, Keystroke, Modifiers, OperatingSystem, Window};
use gpui_component::kbd::Kbd;
use rclash_core::hotkeys::{update_bindings, HotkeyAction, HotkeyPreferences};
use rclash_core::models::ProfileKind;
use rune_shell::shortcuts::{
    backend, system_owner, NativeBackend, Shortcut, ShortcutDetails, ShortcutError, ShortcutId,
    ShortcutPhase, Sink,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

pub struct GlobalHotkeyHost(pub Arc<HotkeyHost>);

impl Global for GlobalHotkeyHost {}

#[derive(Debug, Clone)]
pub struct HotkeyApplyResult {
    pub error: Option<String>,
}

pub enum HotkeyApplyOutcome {
    Ready(HotkeyApplyResult),
    Pending(async_channel::Receiver<HotkeyApplyResult>),
}

type IdMap = Arc<Mutex<HashMap<ShortcutId, HotkeyAction>>>;
type Wanted = Vec<(Shortcut, HotkeyAction)>;

#[cfg(target_os = "linux")]
struct LinuxCommand {
    wanted: Wanted,
    reply: async_channel::Sender<HotkeyApplyResult>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
struct LocalState {
    backend: Option<NativeBackend>,
    ids: HashMap<Shortcut, ShortcutId>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
thread_local! {
    static LOCAL_STATE: std::cell::RefCell<LocalState> = std::cell::RefCell::new(LocalState {
        backend: None,
        ids: HashMap::new(),
    });
}

pub struct HotkeyHost {
    sink: Sink,
    actions: IdMap,
    next_id: Arc<AtomicU32>,
    #[cfg(target_os = "linux")]
    worker: std::sync::mpsc::Sender<Option<LinuxCommand>>,
}

impl HotkeyHost {
    pub fn new(tx: async_channel::Sender<HotkeyAction>) -> Arc<Self> {
        let actions: IdMap = Arc::new(Mutex::new(HashMap::new()));
        let actions_for_sink = actions.clone();
        let sink: Sink = Arc::new(move |id, phase, _| {
            if phase != ShortcutPhase::Pressed {
                return;
            }
            let action = actions_for_sink
                .lock()
                .ok()
                .and_then(|map| map.get(&id).copied());
            if let Some(action) = action {
                let _ = tx.try_send(action);
            }
        });
        let next_id = Arc::new(AtomicU32::new(1));

        #[cfg(target_os = "linux")]
        let worker = {
            let (cmd_tx, cmd_rx) = std::sync::mpsc::channel::<Option<LinuxCommand>>();
            let sink_thread = sink.clone();
            let actions_thread = actions.clone();
            let next_id_thread = next_id.clone();
            std::thread::Builder::new()
                .name("rclash-hotkeys".into())
                .spawn(move || {
                    let mut native: Option<NativeBackend> = None;
                    let mut ids: HashMap<Shortcut, ShortcutId> = HashMap::new();
                    while let Ok(Some(cmd)) = cmd_rx.recv() {
                        let error = apply_on_backend(
                            &mut native,
                            &mut ids,
                            &cmd.wanted,
                            &sink_thread,
                            &actions_thread,
                            &next_id_thread,
                        )
                        .err();
                        let _ = cmd.reply.try_send(HotkeyApplyResult { error });
                    }
                    // Drop remaining registrations and backend on the owning thread.
                    let _ = apply_on_backend(
                        &mut native,
                        &mut ids,
                        &[],
                        &sink_thread,
                        &actions_thread,
                        &next_id_thread,
                    );
                })
                .expect("failed to spawn hotkey worker");
            cmd_tx
        };

        Arc::new(Self {
            sink,
            actions,
            next_id,
            #[cfg(target_os = "linux")]
            worker,
        })
    }

    pub fn apply(&self, prefs: &HotkeyPreferences) -> HotkeyApplyOutcome {
        let wanted = collect_wanted(prefs);
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let error = LOCAL_STATE.with(|cell| {
                let mut state = cell.borrow_mut();
                let LocalState { backend, ids } = &mut *state;
                apply_on_backend(
                    backend,
                    ids,
                    &wanted,
                    &self.sink,
                    &self.actions,
                    &self.next_id,
                )
                .err()
            });
            HotkeyApplyOutcome::Ready(HotkeyApplyResult { error })
        }
        #[cfg(target_os = "linux")]
        {
            let (reply_tx, reply_rx) = async_channel::bounded(1);
            if self
                .worker
                .send(Some(LinuxCommand {
                    wanted,
                    reply: reply_tx,
                }))
                .is_err()
            {
                return HotkeyApplyOutcome::Ready(HotkeyApplyResult {
                    error: Some("Hotkey worker stopped".into()),
                });
            }
            HotkeyApplyOutcome::Pending(reply_rx)
        }
    }

    pub fn shutdown(&self) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            LOCAL_STATE.with(|cell| {
                let mut state = cell.borrow_mut();
                let LocalState { backend, ids } = &mut *state;
                let _ =
                    apply_on_backend(backend, ids, &[], &self.sink, &self.actions, &self.next_id);
                *backend = None;
                ids.clear();
            });
            if let Ok(mut map) = self.actions.lock() {
                map.clear();
            }
        }
        #[cfg(target_os = "linux")]
        {
            let _ = self.worker.send(None);
        }
    }
}

fn collect_wanted(prefs: &HotkeyPreferences) -> Wanted {
    if !prefs.enabled {
        return Vec::new();
    }
    let mut wanted = Vec::new();
    for action in HotkeyAction::ALL {
        let raw = prefs.binding(action).trim();
        if raw.is_empty() {
            continue;
        }
        let Ok(shortcut) = raw.parse::<Shortcut>() else {
            continue;
        };
        if shortcut.require_modifier().is_err() {
            continue;
        }
        if !wanted.iter().any(|(existing, _)| existing == &shortcut) {
            wanted.push((shortcut, action));
        }
    }
    wanted
}

fn format_shortcut_error(shortcut: &Shortcut, err: &ShortcutError) -> String {
    if matches!(err, ShortcutError::Conflict) {
        if let Some(owner) = system_owner(shortcut) {
            return format!("{shortcut} ({err}: {owner})");
        }
    }
    format!("{shortcut} ({err})")
}

fn apply_on_backend(
    slot: &mut Option<NativeBackend>,
    ids: &mut HashMap<Shortcut, ShortcutId>,
    wanted: &[(Shortcut, HotkeyAction)],
    sink: &Sink,
    actions: &IdMap,
    next_id: &AtomicU32,
) -> Result<(), String> {
    if wanted.is_empty() && ids.is_empty() {
        *slot = None;
        return Ok(());
    }
    if slot.is_none() {
        let created = backend(false, sink.clone()).map_err(|err| err.to_string())?;
        *slot = Some(created);
    }
    // update_bindings calls the two callbacks sequentially on the owner thread.
    let native = std::cell::RefCell::new(slot.as_mut().expect("backend initialized"));
    let action_by_chord: HashMap<Shortcut, HotkeyAction> = wanted.iter().cloned().collect();
    let chords: Vec<Shortcut> = wanted.iter().map(|(s, _)| s.clone()).collect();

    let result = update_bindings(
        ids,
        &chords,
        |shortcut| {
            let id = ShortcutId(next_id.fetch_add(1, Ordering::Relaxed));
            let action = action_by_chord[&shortcut];
            let details = ShortcutDetails::named(
                format!("rclash.{}", action.id()),
                format!("Rclash {}", action.id()),
            );
            native.borrow_mut().register_with(id, &shortcut, &details)?;
            if let Ok(mut map) = actions.lock() {
                map.insert(id, action);
            }
            Ok(id)
        },
        |id| {
            let res = native.borrow_mut().unregister(id);
            if matches!(res, Ok(()) | Err(ShortcutError::UnknownId)) {
                if let Ok(mut map) = actions.lock() {
                    map.remove(&id);
                }
            }
            res
        },
        |err| matches!(err, ShortcutError::UnknownId),
        format_shortcut_error,
    );

    if ids.is_empty() {
        *slot = None;
        if let Ok(mut map) = actions.lock() {
            map.clear();
        }
    } else if let Ok(mut map) = actions.lock() {
        // Keep action metadata synced with currently registered IDs after swaps/rollbacks.
        for (chord, id) in ids.iter() {
            if let Some(&action) = action_by_chord.get(chord) {
                map.insert(*id, action);
            }
        }
    }
    result
}

/// Converts a recorded GPUI `Keystroke` into a canonical `rune-shell` global shortcut string.
/// Returns `None` for modifier-only keys, `Escape`, `Tab`, or chords missing a primary modifier /
/// function key (`F1`–`F24`, `PrintScreen`).
pub fn recordable_shortcut_spec(keystroke: &Keystroke) -> Option<String> {
    if keystroke.is_modifier_key() || keystroke.key.is_empty() {
        return None;
    }
    let key = match keystroke.key.to_ascii_lowercase().as_str() {
        "escape" | "tab" => return None,
        "arrowup" => "up".to_owned(),
        "arrowdown" => "down".to_owned(),
        "arrowleft" => "left".to_owned(),
        "arrowright" => "right".to_owned(),
        other => other.to_owned(),
    };
    let mut parts = Vec::with_capacity(5);
    if keystroke.modifiers.control {
        parts.push("ctrl");
    }
    if keystroke.modifiers.alt {
        parts.push("alt");
    }
    if keystroke.modifiers.shift {
        parts.push("shift");
    }
    if keystroke.modifiers.platform {
        parts.push("super");
    }
    parts.push(&key);
    let raw = parts.join("+");
    let parsed = raw.parse::<Shortcut>().ok()?;
    parsed.require_modifier().ok()?;
    Some(parsed.to_string())
}

/// Formats a canonical shortcut string (`ctrl+alt+shift+super+<key>`) via `gpui_component::kbd::Kbd`.
pub fn format_shortcut_spec(spec: &str, _os: OperatingSystem) -> Option<String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parsed = trimmed.parse::<Shortcut>().ok()?;
    let canonical = parsed.to_string();
    let mut modifiers = Modifiers::default();
    let mut key = "";
    for part in canonical.split('+') {
        match part {
            "ctrl" => modifiers.control = true,
            "alt" => modifiers.alt = true,
            "shift" => modifiers.shift = true,
            "super" => modifiers.platform = true,
            other => key = other,
        }
    }
    if key.is_empty() {
        return None;
    }
    let ks = Keystroke {
        modifiers,
        key: key.to_owned(),
        key_char: None,
    };
    Some(Kbd::format(&ks))
}

fn close_main_window_if_tray_available(store: &gpui::Entity<AppStore>, cx: &mut App) {
    if !store.read(cx).tray_available {
        return;
    }
    if let Some(win) = cx
        .try_global::<GlobalMainWindow>()
        .and_then(|g| g.0.lock().ok().and_then(|l| *l))
    {
        let _ = win.update(cx, |_, window, _| {
            window.remove_window();
        });
    }
    handle_main_window_closed(cx);
}

pub fn dispatch_hotkey(action: HotkeyAction, store: &gpui::Entity<AppStore>, cx: &mut App) {
    {
        let state = store.read(cx);
        if !state.preferences.hotkeys.enabled
            || state.hotkey_pending
            || state.hotkey_recording.is_some()
        {
            return;
        }
    }
    match action {
        HotkeyAction::TogglePanel => {
            let is_open = cx
                .try_global::<GlobalMainWindow>()
                .and_then(|g| g.0.lock().ok().map(|l| l.is_some()))
                .unwrap_or(false);
            if is_open {
                close_main_window_if_tray_available(store, cx);
            } else {
                open_or_focus_main_window(cx);
            }
        }
        HotkeyAction::EnterLightweight => {
            close_main_window_if_tray_available(store, cx);
        }
        HotkeyAction::ToggleProxyPower => {
            store.update(cx, |s, cx: &mut Context<AppStore>| s.toggle_proxy_power(cx));
        }
        HotkeyAction::ToggleSystemProxy => {
            store.update(cx, |s, cx: &mut Context<AppStore>| {
                s.toggle_system_proxy(cx)
            });
        }
        HotkeyAction::ToggleTun => {
            store.update(cx, |s, cx: &mut Context<AppStore>| s.toggle_tun(cx));
        }
        HotkeyAction::ReactivateSubscription => {
            store.update(cx, |s, cx: &mut Context<AppStore>| {
                if let Some(active) = s.profile_index.active_profile_or_first().cloned() {
                    match active.kind {
                        ProfileKind::Subscription { .. } => {
                            s.reactivate_subscription(active.id, cx)
                        }
                        ProfileKind::Local { .. } => {
                            if s.session.capabilities.is_managed && s.managed_backend.is_some() {
                                s.reload_managed_core_config(cx);
                            }
                        }
                    }
                }
            });
        }
    }
}

impl AppStore {
    pub fn stop_recording_hotkey(&mut self) {
        self.hotkey_recording = None;
        self.hotkey_interceptor = None;
    }

    pub fn cancel_hotkey_conflict(&mut self, cx: &mut Context<Self>) {
        self.hotkey_conflict = None;
        self.hotkey_notice = None;
        cx.notify();
    }

    pub fn begin_recording_hotkey(
        &mut self,
        action: HotkeyAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.hotkey_pending {
            return;
        }
        if self.hotkey_recording == Some(action) {
            self.stop_recording_hotkey();
            self.hotkey_notice = None;
            cx.notify();
            return;
        }
        self.hotkey_recording = Some(action);
        self.hotkey_conflict = None;
        self.hotkey_notice = None;
        let view = cx.entity().downgrade();
        let target_window = window.window_handle();
        let sub = cx.intercept_keystrokes(move |event, event_window, app| {
            if event_window.window_handle() != target_window || event.keystroke.is_modifier_key() {
                return;
            }
            let ks = event.keystroke.clone();
            let handled = view
                .update(app, |this, cx| this.handle_recorded_hotkey(&ks, cx))
                .unwrap_or(false);
            if handled {
                app.stop_propagation();
            }
        });
        self.hotkey_interceptor = Some(sub);
        cx.notify();
    }

    pub fn handle_recorded_hotkey(
        &mut self,
        keystroke: &Keystroke,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(action) = self.hotkey_recording else {
            return false;
        };
        if keystroke.is_modifier_key() {
            return false;
        }
        let no_primary = !keystroke.modifiers.platform
            && !keystroke.modifiers.control
            && !keystroke.modifiers.alt;
        if no_primary && keystroke.key.eq_ignore_ascii_case("escape") {
            self.stop_recording_hotkey();
            self.hotkey_notice = None;
            cx.notify();
            return true;
        }
        if no_primary && keystroke.key.eq_ignore_ascii_case("tab") {
            self.stop_recording_hotkey();
            self.hotkey_notice = None;
            cx.notify();
            return false;
        }
        if no_primary
            && (keystroke.key.eq_ignore_ascii_case("backspace")
                || keystroke.key.eq_ignore_ascii_case("delete"))
        {
            self.stop_recording_hotkey();
            self.hotkey_conflict = None;
            self.hotkey_notice = None;
            self.set_hotkey_binding(action, None, cx);
            return true;
        }
        let Some(spec) = recordable_shortcut_spec(keystroke) else {
            let msg =
                rclash_core::i18n::I18nStrings::for_locale(self.preferences.effective_locale())
                    .settings_hotkeys_invalid;
            self.hotkey_notice = Some((action, msg));
            cx.notify();
            return true;
        };
        self.hotkey_notice = None;
        if let Some(conflict) = self.preferences.hotkeys.find_conflict(action, &spec) {
            self.stop_recording_hotkey();
            self.hotkey_conflict = Some((action, spec, conflict));
            cx.notify();
            return true;
        }
        self.stop_recording_hotkey();
        self.hotkey_conflict = None;
        self.set_hotkey_binding(action, Some(spec), cx);
        true
    }

    pub fn sync_global_hotkeys(&mut self, cx: &mut Context<Self>) {
        let next = self.preferences.hotkeys.clone();
        self.apply_hotkey_preferences(next, false, cx);
    }

    pub fn set_hotkeys_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.hotkey_pending {
            return;
        }
        let mut next = self.preferences.hotkeys.clone();
        next.enabled = enabled;
        self.apply_hotkey_preferences(next, true, cx);
    }

    pub fn set_hotkey_binding(
        &mut self,
        action: HotkeyAction,
        spec: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.hotkey_pending {
            return;
        }
        self.stop_recording_hotkey();
        self.hotkey_conflict = None;
        self.hotkey_notice = None;
        let mut next = self.preferences.hotkeys.clone();
        next.set_binding(action, spec);
        self.apply_hotkey_preferences(next, true, cx);
    }

    pub fn replace_hotkey_conflict(
        &mut self,
        action: HotkeyAction,
        spec: String,
        conflict: HotkeyAction,
        cx: &mut Context<Self>,
    ) {
        if self.hotkey_pending {
            return;
        }
        self.stop_recording_hotkey();
        self.hotkey_conflict = None;
        self.hotkey_notice = None;
        let mut next = self.preferences.hotkeys.clone();
        next.set_binding(conflict, None);
        next.set_binding(action, Some(spec));
        self.apply_hotkey_preferences(next, true, cx);
    }

    pub fn reset_all_hotkeys(&mut self, cx: &mut Context<Self>) {
        if self.hotkey_pending {
            return;
        }
        self.stop_recording_hotkey();
        self.hotkey_conflict = None;
        self.hotkey_notice = None;
        let mut next = self.preferences.hotkeys.clone();
        next.reset_all();
        self.apply_hotkey_preferences(next, true, cx);
    }

    fn apply_hotkey_preferences(
        &mut self,
        next: HotkeyPreferences,
        save: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = cx.try_global::<GlobalHotkeyHost>().map(|g| g.0.clone()) else {
            if save {
                self.preferences.hotkeys = next;
                self.save_preferences();
            }
            cx.notify();
            return;
        };
        match host.apply(&next) {
            HotkeyApplyOutcome::Ready(result) => {
                self.finish_hotkey_apply(next, result, save, cx);
            }
            HotkeyApplyOutcome::Pending(rx) => {
                self.hotkey_pending = true;
                cx.notify();
                cx.spawn(async move |this, cx| {
                    if let Ok(result) = rx.recv().await {
                        let _ = this.update(cx, |store, cx| {
                            store.finish_hotkey_apply(next, result, save, cx);
                        });
                    }
                })
                .detach();
            }
        }
    }

    fn finish_hotkey_apply(
        &mut self,
        next: HotkeyPreferences,
        result: HotkeyApplyResult,
        save: bool,
        cx: &mut Context<Self>,
    ) {
        self.hotkey_pending = false;
        self.hotkey_error = result.error;
        if self.hotkey_error.is_none() {
            self.preferences.hotkeys = next;
            if save {
                self.save_preferences();
            }
        } else if !next.enabled {
            self.preferences.hotkeys.enabled = false;
            if save {
                self.save_preferences();
            }
        }
        cx.notify();
    }
}
