use super::{build_menu_from_snapshot, build_tray_tooltip, TrayCommand, TrayEvent, TraySnapshot};
use crate::assets::{tray_icon_rgba_for_mode, TrayIconMode};
use muda::{MenuEvent, MenuId};
use std::collections::HashMap;
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use tray_icon::{Icon, TrayIconBuilder, TrayIconEvent};

pub struct LinuxTray {
    cmd_tx: SyncSender<TrayCommand>,
    thread: Option<JoinHandle<()>>,
}

impl LinuxTray {
    pub fn new(
        event_tx: async_channel::Sender<TrayEvent>,
        initial: TraySnapshot,
    ) -> Result<Self, String> {
        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<TrayCommand>(32);
        let (init_tx, init_rx) = mpsc::sync_channel::<Result<(), String>>(1);

        let thread = std::thread::Builder::new()
            .name("rclash-ksni-tray".into())
            .spawn(move || {
                let (rgba, w, h) = tray_icon_rgba_for_mode(initial.icon_mode());
                let icon = match Icon::from_rgba(rgba, w, h) {
                    Ok(i) => i,
                    Err(e) => {
                        let _ = init_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                let tooltip = build_tray_tooltip(&initial);
                let (menu, map) = match build_menu_from_snapshot(&initial) {
                    Ok(v) => v,
                    Err(e) => {
                        let _ = init_tx.send(Err(e));
                        return;
                    }
                };
                let menu_map = Arc::new(Mutex::new(map));
                let tray = match TrayIconBuilder::new()
                    .with_menu(Box::new(menu))
                    .with_tooltip(tooltip)
                    .with_icon(icon)
                    .build()
                {
                    Ok(t) => t,
                    Err(e) => {
                        let _ = init_tx.send(Err(e.to_string()));
                        return;
                    }
                };

                let _ = init_tx.send(Ok(()));
                let menu_rx = MenuEvent::receiver();
                let icon_rx = TrayIconEvent::receiver();

                loop {
                    while let Ok(cmd) = cmd_rx.try_recv() {
                        match cmd {
                            TrayCommand::UpdateMenu(snap) => {
                                if let Ok((menu, map)) = build_menu_from_snapshot(&snap) {
                                    *menu_map.lock().unwrap() = map;
                                    tray.set_menu(Some(Box::new(menu)));
                                }
                            }
                            TrayCommand::UpdateIcon(mode) => {
                                let (rgba, w, h) = tray_icon_rgba_for_mode(mode);
                                if let Ok(icon) = Icon::from_rgba(rgba, w, h) {
                                    let _ = tray.set_icon(Some(icon));
                                }
                            }
                            TrayCommand::UpdateTooltip(tooltip) => {
                                let _ = tray.set_tooltip(Some(tooltip));
                            }
                            TrayCommand::UpdateSpeedTitle(_) => {}
                            TrayCommand::Shutdown => return,
                        }
                    }
                    while let Ok(ev) = menu_rx.try_recv() {
                        let mapped = menu_map.lock().unwrap().get(&ev.id).cloned();
                        if let Some(action) = mapped {
                            let _ = event_tx.send_blocking(action);
                        }
                    }
                    while let Ok(ev) = icon_rx.try_recv() {
                        if matches!(
                            ev,
                            TrayIconEvent::Click { .. } | TrayIconEvent::DoubleClick { .. }
                        ) {
                            let _ = event_tx.send_blocking(TrayEvent::ShowMainWindow);
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            })
            .map_err(|e| e.to_string())?;

        init_rx.recv().map_err(|e| e.to_string())??;
        Ok(Self {
            cmd_tx,
            thread: Some(thread),
        })
    }

    pub fn update_menu(&mut self, snapshot: TraySnapshot) {
        let _ = self.cmd_tx.try_send(TrayCommand::UpdateMenu(snapshot));
    }

    pub fn update_icon(&mut self, mode: TrayIconMode) {
        let _ = self.cmd_tx.try_send(TrayCommand::UpdateIcon(mode));
    }

    pub fn update_tooltip(&mut self, tooltip: String) {
        let _ = self.cmd_tx.try_send(TrayCommand::UpdateTooltip(tooltip));
    }

    pub fn update_speed_title(&mut self, _title: Option<String>) {}

    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.try_send(TrayCommand::Shutdown);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}
