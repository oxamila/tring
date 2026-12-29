//! Linux/BSD tray backend: freedesktop StatusNotifierItem + DBusMenu over the session bus
//! using the lightweight pure-Rust `ksni` crate (libdbus is vendored, so no system GUI toolkit).

use std::sync::{Arc, Mutex};

use ksni::menu::{CheckmarkItem, MenuItem, StandardItem, SubMenu};
use ksni::{Handle, Icon, ToolTip, Tray, TrayService};

use super::{handle_action, icon_argb, menu_model, MenuNode, Outcome, Settings, ICON_SIZE};

struct LinuxTray {
    settings: Settings,
    // Set right after TrayService::new, so Quit can stop the D-Bus loop and let the PID-file
    // guard drop normally instead of calling process::exit.
    handle: Arc<Mutex<Option<Handle<LinuxTray>>>>,
}

impl LinuxTray {
    fn trigger(&mut self, id: &str) {
        match handle_action(id) {
            Outcome::Quit => {
                if let Ok(slot) = self.handle.lock() {
                    if let Some(handle) = slot.as_ref() {
                        handle.shutdown();
                    }
                }
            }
            Outcome::Changed => self.settings = Settings::load(),
            Outcome::None => {}
        }
    }
}

fn node_to_item(node: &MenuNode) -> MenuItem<LinuxTray> {
    match node {
        MenuNode::Header(label) => StandardItem {
            label: label.clone(),
            enabled: false,
            ..Default::default()
        }
        .into(),
        MenuNode::Item { id, label } => {
            let id = id.clone();
            StandardItem {
                label: label.clone(),
                activate: Box::new(move |this: &mut LinuxTray| this.trigger(&id)),
                ..Default::default()
            }
            .into()
        }
        MenuNode::Check { id, label, checked } => {
            let id = id.clone();
            CheckmarkItem {
                label: label.clone(),
                checked: *checked,
                activate: Box::new(move |this: &mut LinuxTray| this.trigger(&id)),
                ..Default::default()
            }
            .into()
        }
        MenuNode::Submenu { label, items } => SubMenu {
            label: label.clone(),
            submenu: items.iter().map(node_to_item).collect(),
            ..Default::default()
        }
        .into(),
        MenuNode::Separator => MenuItem::Separator,
    }
}

impl Tray for LinuxTray {
    fn id(&self) -> String {
        "tring".into()
    }

    fn title(&self) -> String {
        "tring".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![Icon {
            width: ICON_SIZE as i32,
            height: ICON_SIZE as i32,
            data: icon_argb(ICON_SIZE),
        }]
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            icon_pixmap: self.icon_pixmap(),
            title: "tring".into(),
            description: "tring quick settings".into(),
            ..Default::default()
        }
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        menu_model(&self.settings)
            .iter()
            .map(node_to_item)
            .collect()
    }
}

pub fn run() -> Result<i32, String> {
    let handle = Arc::new(Mutex::new(None));
    let service = TrayService::new(LinuxTray {
        settings: Settings::load(),
        handle: handle.clone(),
    });
    if let Ok(mut slot) = handle.lock() {
        *slot = Some(service.handle());
    }
    service
        .run()
        .map_err(|e| format!("tray D-Bus service failed: {e}"))?;
    Ok(0)
}
