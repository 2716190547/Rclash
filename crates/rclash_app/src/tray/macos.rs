use super::{build_menu_from_snapshot, build_tray_tooltip, TrayEvent, TraySnapshot};
use crate::assets::{tray_icon_rgba_for_mode, TrayIconMode};
use muda::{MenuEvent, MenuId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub struct MacosTray {
    tray: TrayIcon,
    menu_map: Arc<Mutex<HashMap<MenuId, TrayEvent>>>,
}

impl MacosTray {
    pub fn new(
        event_tx: async_channel::Sender<TrayEvent>,
        initial: &TraySnapshot,
    ) -> Result<Self, String> {
        let (rgba, w, h) = tray_icon_rgba_for_mode(initial.icon_mode());
        let icon = Icon::from_rgba(rgba, w, h).map_err(|e| e.to_string())?;
        let tooltip = build_tray_tooltip(initial);
        let (menu, map) = build_menu_from_snapshot(initial)?;
        let menu_map = Arc::new(Mutex::new(map));

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(tooltip)
            .with_icon_templated(icon)
            .build()
            .map_err(|e| e.to_string())?;

        // Event-driven MenuEvent & TrayIconEvent forwarding (zero polling threads in background).
        let map_for_menu = menu_map.clone();
        let tx_for_menu = event_tx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |ev: MenuEvent| {
            let mapped = map_for_menu
                .lock()
                .ok()
                .and_then(|guard| guard.get(&ev.id).cloned());
            if let Some(action) = mapped {
                let _ = tx_for_menu.try_send(action);
            }
        })));

        TrayIconEvent::set_event_handler(Some(move |ev: TrayIconEvent| {
            if matches!(ev, TrayIconEvent::DoubleClick { .. }) {
                let _ = event_tx.try_send(TrayEvent::ShowMainWindow);
            }
        }));

        Ok(Self { tray, menu_map })
    }

    pub fn update_menu(&mut self, snapshot: TraySnapshot) {
        if let Ok((menu, map)) = build_menu_from_snapshot(&snapshot) {
            *self.menu_map.lock().unwrap() = map;
            self.tray.set_menu(Some(Box::new(menu)));
        }
    }

    pub fn update_icon(&mut self, mode: TrayIconMode) {
        let (rgba, w, h) = tray_icon_rgba_for_mode(mode);
        if let Ok(icon) = Icon::from_rgba(rgba, w, h) {
            let _ = self.tray.set_icon_templated(Some(icon));
        }
    }

    pub fn update_tooltip(&mut self, tooltip: String) {
        let _ = self.tray.set_tooltip(Some(tooltip));
    }

    pub fn update_speed_title(&mut self, title: Option<String>) {
        self.tray.set_title(title);
    }

    pub fn shutdown(&mut self) {
        MenuEvent::set_event_handler(None);
        TrayIconEvent::set_event_handler(None::<fn(TrayIconEvent)>);
    }
}
