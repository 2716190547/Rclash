use gpui::{actions, App, KeyBinding};

actions!(
    rclash,
    [
        ToggleCommandPalette,
        ToggleSidebar,
        NavigateHome,
        NavigateProxies,
        NavigateProfiles,
        NavigateConnections,
        NavigateRules,
        NavigateLogs,
        NavigateSettings,
        OpenMainWindow,
        OpenSettings,
        CheckForUpdates,
        ToggleProxyPower,
        SetModeRule,
        SetModeGlobal,
        SetModeDirect,
        ToggleSystemProxy,
        ToggleTun,
        RefreshProxies,
        CopyShellProxy,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        HideApp,
        HideOthers,
        ShowAll,
        MinimizeWindow,
        ZoomWindow,
        OpenConfigDir,
        OpenDataDir,
        OpenWebsite,
        OpenGitHub,
        QuitApp,
        CloseWindow,
    ]
);

pub fn bind_default_keys(cx: &mut App) {
    cx.bind_keys(default_bindings());
}

fn default_bindings() -> Vec<KeyBinding> {
    macro_rules! shortcut {
        ($key:literal) => {
            if cfg!(target_os = "macos") {
                concat!("cmd-", $key)
            } else {
                concat!("ctrl-", $key)
            }
        };
    }

    let mut bindings = vec![
        KeyBinding::new(shortcut!("k"), ToggleCommandPalette, None),
        KeyBinding::new(shortcut!("b"), ToggleSidebar, None),
        KeyBinding::new(shortcut!("1"), NavigateHome, None),
        KeyBinding::new(shortcut!("2"), NavigateProxies, None),
        KeyBinding::new(shortcut!("3"), NavigateProfiles, None),
        KeyBinding::new(shortcut!("4"), NavigateConnections, None),
        KeyBinding::new(shortcut!("5"), NavigateRules, None),
        KeyBinding::new(shortcut!("6"), NavigateLogs, None),
        KeyBinding::new(shortcut!("7"), NavigateSettings, None),
        KeyBinding::new(shortcut!(","), OpenSettings, None),
        KeyBinding::new(shortcut!("r"), RefreshProxies, None),
        KeyBinding::new(shortcut!("shift-p"), ToggleProxyPower, None),
        KeyBinding::new(shortcut!("="), ZoomIn, None),
        KeyBinding::new(shortcut!("-"), ZoomOut, None),
        KeyBinding::new(shortcut!("0"), ZoomReset, None),
        KeyBinding::new(shortcut!("q"), QuitApp, None),
        KeyBinding::new(shortcut!("w"), CloseWindow, None),
    ];

    if cfg!(target_os = "macos") {
        bindings.extend([
            KeyBinding::new("cmd-h", HideApp, None),
            KeyBinding::new("cmd-alt-h", HideOthers, None),
            KeyBinding::new("cmd-m", MinimizeWindow, None),
        ]);
    }

    bindings
}

#[test]
fn default_shortcuts_parse_on_this_platform() {
    // Use the same static parser as startup. KeyBinding::new panics on unsupported modifiers.
    let bindings = default_bindings();
    assert!(!bindings.is_empty());
    for binding in bindings {
        let modifiers = binding.keystrokes()[0].inner().modifiers;
        assert_eq!(modifiers.platform, cfg!(target_os = "macos"));
        assert_eq!(modifiers.control, !cfg!(target_os = "macos"));
    }
}
