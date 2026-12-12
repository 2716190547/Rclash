---
Status: accepted
---

# Destroy-on-Close Window Lifecycle and Cross-Platform Tray

Rclash configures GPUI with `QuitMode::Explicit` and destroys the main `Window` on close while keeping `RclashAppState` alive in a GPUI `Global`, recreating the window asynchronously when reopened from the tray or Dock. Because GPUI has no uniform cross-platform `Window::hide()` (and Wayland forbids hiding/restoring an existing `xdg_toplevel` surface), destroy-on-close works identically across macOS, Windows, and Linux while releasing GPU swapchain memory during background residency.

## Considered Options

- **Keep hidden windows alive in background**: Fails on Wayland, wastes GPU framebuffer memory while idle, and diverges across OS backends.
- **Use `tray-icon` default `libappindicator` (GTK3) on Linux**: Requires an active GTK main loop that conflicts with GPUI's `calloop`/Wayland/X11 event loop.

## Consequences

- **Linux tray**: Uses `tray-icon = 0.28.0` with `default-features = false, features = ["ksni"]` and `muda = 0.22.2` (`features = ["snapshot"]`) on a dedicated D-Bus worker thread (zero GTK dependency), degrading gracefully to quit-on-close with a Settings notice when no `StatusNotifierWatcher` is present.
- **Windows tray**: Runs `TrayIcon` and `muda::Menu` on a dedicated STA thread owning a hidden `HWND_MESSAGE` window; cross-thread updates push `TrayCommand` into a bounded channel and wake `WndProc` via `PostMessageW(msg_hwnd, WM_APP + 1, 0, 0)` (avoiding `PostThreadMessageW` drops during modal menus), joining cleanly via `WM_QUIT`.
- **macOS tray & Dock**: Runs on the main thread inside `app.run()`, keeps Dock `Regular` by default (optional Settings toggle switches to `Accessory` when zero windows are open), formats optional live speed with fixed-width padding, suppresses identical redraws, and pauses updates on `NSWorkspaceScreensDidSleepNotification`.
- **3-OS window chrome**: Inherits ZMark's `platform.rs` policy—transparent titlebar + static `(14, 12)` traffic lights + `76px` collapsed-sidebar safe area on macOS; custom `46px` caption buttons on Windows; `WindowDecorations::Server` on Linux with in-app caption controls rendered only when `window.window_decorations()` resolves to `Decorations::Client` and `!window.is_fullscreen()`.
