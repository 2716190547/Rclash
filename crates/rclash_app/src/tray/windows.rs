use super::{build_menu_from_snapshot, build_tray_tooltip, TrayCommand, TrayEvent, TraySnapshot};
use crate::assets::{tray_icon_rgba_for_mode, TrayIconMode};
use muda::{MenuEvent, MenuId};
use std::collections::HashMap;
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    GetMessageW, PostMessageW, PostQuitMessage, RegisterClassW, TranslateMessage, ASFW_ANY,
    HWND_MESSAGE, MSG, WM_APP, WM_QUIT, WNDCLASSW,
};

pub(crate) const TRAY_MSG_WINDOW_CLASS: &str = "RclashTrayMsgClass";
const WM_TRAY_WAKE: u32 = WM_APP + 1;
pub(crate) const WM_TRAY_SHOW_WINDOW: u32 = WM_APP + 2;

struct ThreadState {
    cmd_rx: Receiver<TrayCommand>,
    tray: tray_icon::TrayIcon,
    menu_map: Arc<Mutex<HashMap<MenuId, TrayEvent>>>,
    event_tx: async_channel::Sender<TrayEvent>,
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
    if msg == WM_TRAY_SHOW_WINDOW {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
        }
        THREAD_STATE.with(|cell| {
            if let Some(state) = cell.borrow().as_ref() {
                let _ = state.event_tx.try_send(TrayEvent::ShowMainWindow);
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
                let class_name: Vec<u16> = format!("{TRAY_MSG_WINDOW_CLASS}\0")
                    .encode_utf16()
                    .collect();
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
                let tx_for_menu = event_tx.clone();
                MenuEvent::set_event_handler(Some(Arc::new(move |ev: MenuEvent| {
                    let mapped = map_ref
                        .lock()
                        .ok()
                        .and_then(|guard| guard.get(&ev.id).cloned());
                    if let Some(action) = mapped {
                        if matches!(action, TrayEvent::ShowMainWindow) {
                            unsafe {
                                let _ = AllowSetForegroundWindow(ASFW_ANY);
                            }
                        }
                        let _ = tx_for_menu.try_send(action);
                    }
                })));

                let last_left_click = Arc::new(Mutex::new(None::<Instant>));
                let tx_for_icon = event_tx.clone();
                TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
                    if matches!(
                        ev,
                        TrayIconEvent::Click {
                            button: tray_icon::MouseButton::Left,
                            button_state: tray_icon::MouseButtonState::Up,
                            ..
                        }
                    ) {
                        let now = Instant::now();
                        let allow = if let Ok(mut guard) = last_left_click.lock() {
                            if guard.is_some_and(|prev| now.duration_since(prev) < Duration::from_millis(150)) {
                                false
                            } else {
                                *guard = Some(now);
                                true
                            }
                        } else {
                            true
                        };
                        if allow {
                            unsafe {
                                let _ = AllowSetForegroundWindow(ASFW_ANY);
                            }
                            let _ = tx_for_icon.try_send(TrayEvent::ShowMainWindow);
                        }
                    }
                }));

                THREAD_STATE.with(|cell| {
                    *cell.borrow_mut() = Some(ThreadState {
                        cmd_rx,
                        tray,
                        menu_map,
                        event_tx,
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
        MenuEvent::set_event_handler(None);
        TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
        let _ = self.cmd_tx.try_send(TrayCommand::Shutdown);
        unsafe {
            PostMessageW(self.hwnd_raw as HWND, WM_QUIT, 0, 0);
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}
