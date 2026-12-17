use super::{build_menu_from_snapshot, build_tray_tooltip, TrayCommand, TrayEvent, TraySnapshot};
use crate::assets::{tray_icon_rgba_for_mode, TrayIconMode};
use muda::{MenuEvent, MenuId};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW,
    PostQuitMessage, RegisterClassW, TranslateMessage, HWND_MESSAGE, MSG, WM_APP, WM_QUIT,
    WNDCLASSW,
};

const WM_TRAY_WAKE: u32 = WM_APP + 1;

struct ThreadState {
    cmd_rx: Receiver<TrayCommand>,
    tray: tray_icon::TrayIcon,
    menu_map: Arc<Mutex<HashMap<MenuId, TrayEvent>>>,
}

thread_local! {
    static THREAD_STATE: std::cell::RefCell<Option<ThreadState>> = const { std::cell::RefCell::new(None) };
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_TRAY_WAKE {
        THREAD_STATE.with(|cell| {
            if let Some(state) = cell.borrow_mut().as_mut() {
                while let Ok(cmd) = state.cmd_rx.try_recv() {
                    match cmd {
                        TrayCommand::UpdateMenu(snap) => {
                            if let Ok((menu, map)) = build_menu_from_snapshot(&snap) {
                                *state.menu_map.lock().unwrap() = map;
                                state.tray.set_menu(Some(Box::new(menu)));
                            }
                        }
                        TrayCommand::UpdateIcon(mode) => {
                            let (rgba, w, h) = tray_icon_rgba_for_mode(mode);
                            if let Ok(icon) = Icon::from_rgba(rgba, w, h) {
                                let _ = state.tray.set_icon(Some(icon));
                            }
                        }
                        TrayCommand::UpdateTooltip(tooltip) => {
                            let _ = state.tray.set_tooltip(Some(tooltip));
                        }
                        TrayCommand::UpdateSpeedTitle(_) => {}
                        TrayCommand::Shutdown => {
                            unsafe { PostQuitMessage(0) };
                        }
                    }
                }
            }
        });
        return 0;
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub struct WindowsTray {
    cmd_tx: SyncSender<TrayCommand>,
    hwnd_raw: isize,
    thread: Option<JoinHandle<()>>,
}

impl WindowsTray {
    pub fn new(
        event_tx: async_channel::Sender<TrayEvent>,
        initial: TraySnapshot,
    ) -> Result<Self, String> {
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<TrayCommand>(64);
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<isize, String>>(1);

        let thread = std::thread::Builder::new()
            .name("rclash-win-tray".into())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
                let hinstance = GetModuleHandleW(std::ptr::null());
                let class_name: Vec<u16> = "RclashTrayMsgClass\0".encode_utf16().collect();
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(wnd_proc),
                    hInstance: hinstance,
                    lpszClassName: class_name.as_ptr(),
                    ..std::mem::zeroed()
                };
                RegisterClassW(&wc);
                let hwnd = CreateWindowExW(
                    0,
                    class_name.as_ptr(),
                    std::ptr::null(),
                    0,
                    0,
                    0,
                    0,
                    0,
                    HWND_MESSAGE,
                    std::ptr::null_mut(),
                    hinstance,
                    std::ptr::null(),
                );
                if hwnd.is_null() {
                    let _ = init_tx.send(Err("CreateWindowExW(HWND_MESSAGE) failed".into()));
                    CoUninitialize();
                    return;
                }

                let (rgba, w, h) = tray_icon_rgba_for_mode(initial.icon_mode());
                let icon = match Icon::from_rgba(rgba, w, h) {
                    Ok(i) => i,
                    Err(e) => {
                        let _ = init_tx.send(Err(e.to_string()));
                        let _ = DestroyWindow(hwnd);
                        CoUninitialize();
                        return;
                    }
                };
                let tooltip = build_tray_tooltip(&initial);
                let (menu, map) = match build_menu_from_snapshot(&initial) {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = init_tx.send(Err(e));
                        let _ = DestroyWindow(hwnd);
                        CoUninitialize();
                        return;
                    }
                };
                let menu_map = Arc::new(Mutex::new(map));
                let tray = match TrayIconBuilder::new()
                    .with_menu(Box::new(menu))
                    .with_tooltip(tooltip)
                    .with_icon(icon)
                    .with_menu_on_left_click(false)
                    .with_menu_on_right_click(true)
                    .build()
                {
                    Ok(t) => t,
                    Err(e) => {
                        let _ = init_tx.send(Err(e.to_string()));
                        let _ = DestroyWindow(hwnd);
                        CoUninitialize();
                        return;
                    }
                };

                let map_ref = menu_map.clone();
                std::thread::spawn(move || {
                    let menu_rx = MenuEvent::receiver();
                    let icon_rx = TrayIconEvent::receiver();
                    loop {
                        while let Ok(ev) = menu_rx.try_recv() {
                            let mapped = map_ref.lock().unwrap().get(&ev.id).cloned();
                            if let Some(action) = mapped {
                                let _ = event_tx.send_blocking(action);
                            }
                        }
                        while let Ok(ev) = icon_rx.try_recv() {
                            if matches!(
                                ev,
                                TrayIconEvent::Click {
                                    button: tray_icon::MouseButton::Left,
                                    button_state: tray_icon::MouseButtonState::Up,
                                    ..
                                } | TrayIconEvent::DoubleClick {
                                    button: tray_icon::MouseButton::Left,
                                    ..
                                }
                            ) {
                                let _ = event_tx.send_blocking(TrayEvent::ShowMainWindow);
                            }
                        }
                        std::thread::sleep(std::time::Duration::from_millis(40));
                    }
                });

                THREAD_STATE.with(|cell| {
                    *cell.borrow_mut() = Some(ThreadState {
                        cmd_rx,
                        tray,
                        menu_map,
                    });
                });

                let _ = init_tx.send(Ok(hwnd as isize));

                let mut msg: MSG = std::mem::zeroed();
                while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                THREAD_STATE.with(|cell| {
                    *cell.borrow_mut() = None;
                });
                let _ = DestroyWindow(hwnd);
                CoUninitialize();
            })
            .map_err(|e| e.to_string())?;

        let hwnd_raw = init_rx
            .recv()
            .map_err(|e| e.to_string())??;

        Ok(Self {
            cmd_tx,
            hwnd_raw,
            thread: Some(thread),
        })
    }

    pub fn update_menu(&mut self, snapshot: TraySnapshot) {
        if self.cmd_tx.try_send(TrayCommand::UpdateMenu(snapshot)).is_ok() {
            unsafe {
                PostMessageW(self.hwnd_raw as HWND, WM_TRAY_WAKE, 0, 0);
            }
        }
    }

    pub fn update_icon(&mut self, mode: TrayIconMode) {
        if self.cmd_tx.try_send(TrayCommand::UpdateIcon(mode)).is_ok() {
            unsafe {
                PostMessageW(self.hwnd_raw as HWND, WM_TRAY_WAKE, 0, 0);
            }
        }
    }

    pub fn update_tooltip(&mut self, tooltip: String) {
        if self.cmd_tx.try_send(TrayCommand::UpdateTooltip(tooltip)).is_ok() {
            unsafe {
                PostMessageW(self.hwnd_raw as HWND, WM_TRAY_WAKE, 0, 0);
            }
        }
    }

    pub fn update_speed_title(&mut self, _title: Option<String>) {}

    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.try_send(TrayCommand::Shutdown);
        unsafe {
            PostMessageW(self.hwnd_raw as HWND, WM_QUIT, 0, 0);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}
