//! Windows and macOS tray backend using the small standalone `tray-icon`/`muda` crates.
//! No WebView or Tauri runtime is involved.

#[cfg(windows)]
use std::time::Duration;

use tray_icon::menu::accelerator::Accelerator;
use tray_icon::menu::{
    CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon, TrayIconBuilder};

use super::{handle_action, icon_rgba, menu_model, MenuNode, Outcome, Settings, ICON_SIZE};

trait MenuAppend {
    fn add_item(&self, item: &dyn IsMenuItem) -> Result<(), String>;
}

impl MenuAppend for Menu {
    fn add_item(&self, item: &dyn IsMenuItem) -> Result<(), String> {
        self.append(item).map_err(|e| e.to_string())
    }
}

impl MenuAppend for Submenu {
    fn add_item(&self, item: &dyn IsMenuItem) -> Result<(), String> {
        self.append(item).map_err(|e| e.to_string())
    }
}

fn append_nodes<P: MenuAppend + ?Sized>(parent: &P, nodes: &[MenuNode]) -> Result<(), String> {
    for node in nodes {
        match node {
            MenuNode::Header(label) => {
                let item = MenuItem::with_id("__tring_header", label, false, None::<Accelerator>);
                parent.add_item(&item)?;
            }
            MenuNode::Item { id, label } => {
                let item = MenuItem::with_id(id.clone(), label, true, None::<Accelerator>);
                parent.add_item(&item)?;
            }
            MenuNode::Check { id, label, checked } => {
                let item =
                    CheckMenuItem::with_id(id.clone(), label, true, *checked, None::<Accelerator>);
                parent.add_item(&item)?;
            }
            MenuNode::Submenu { label, items } => {
                let sub = Submenu::with_id(format!("__sub_{label}"), label, true);
                append_nodes(&sub, items)?;
                parent.add_item(&sub)?;
            }
            MenuNode::Separator => {
                let sep = PredefinedMenuItem::separator();
                parent.add_item(&sep)?;
            }
        }
    }
    Ok(())
}

fn build_menu(settings: &Settings) -> Result<Menu, String> {
    let menu = Menu::new();
    append_nodes(&menu, &menu_model(settings))?;
    Ok(menu)
}

#[cfg(windows)]
struct Platform;
#[cfg(target_os = "macos")]
type Platform = objc2::rc::Retained<objc2_app_kit::NSApplication>;

#[cfg(windows)]
fn init_platform() -> Result<Platform, String> {
    Ok(Platform)
}

#[cfg(target_os = "macos")]
fn init_platform() -> Result<Platform, String> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
    let mtm = MainThreadMarker::new().ok_or("macOS tray must run on the main thread")?;
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.finishLaunching();
    Ok(app)
}

#[cfg(windows)]
fn pump_platform(_: &Platform) {
    pump_win32_messages();
    std::thread::sleep(Duration::from_millis(50));
}

#[cfg(target_os = "macos")]
fn pump_platform(app: &Platform) {
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::NSEventMask;
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode};
    autoreleasepool(|_| {
        let date = NSDate::dateWithTimeIntervalSinceNow(0.05);
        // SAFETY: NSDefaultRunLoopMode is an immutable Foundation constant.
        let mode = unsafe { NSDefaultRunLoopMode };
        let event = app.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::Any,
            Some(&date),
            mode,
            true,
        );
        if let Some(event) = event {
            app.sendEvent(&event);
        }
    });
}

#[cfg(windows)]
fn pump_win32_messages() {
    use std::ffi::c_void;

    const PM_REMOVE: u32 = 1;

    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    struct Msg {
        hwnd: *mut c_void,
        message: u32,
        w_param: usize,
        l_param: isize,
        time: u32,
        pt: Point,
    }

    #[link(name = "user32")]
    extern "system" {
        fn PeekMessageW(msg: *mut Msg, hwnd: *mut c_void, min: u32, max: u32, remove: u32) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
    }

    // SAFETY: MSG is a plain Win32 struct; PeekMessageW fills it for this thread's queue.
    unsafe {
        let mut msg: Msg = std::mem::zeroed();
        while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

pub fn run() -> Result<i32, String> {
    let platform = init_platform()?;
    pump_platform(&platform);

    let settings = Settings::load();
    let menu = build_menu(&settings)?;
    let icon = Icon::from_rgba(icon_rgba(ICON_SIZE), ICON_SIZE, ICON_SIZE)
        .map_err(|e| format!("cannot build tray icon: {e}"))?;
    let tray = TrayIconBuilder::new()
        .with_id("tring-tray")
        .with_tooltip("tring quick settings")
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(true)
        .build()
        .map_err(|e| format!("cannot create tray icon: {e}"))?;

    let mut quit = false;
    while !quit {
        pump_platform(&platform);
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            let id = event.id().0.clone();
            match handle_action(&id) {
                Outcome::Quit => {
                    quit = true;
                    break;
                }
                Outcome::Changed => {
                    let settings = Settings::load();
                    let menu = build_menu(&settings)?;
                    tray.set_menu(Some(Box::new(menu)));
                }
                Outcome::None => {}
            }
        }
    }
    let _ = tray.set_visible(false);
    Ok(0)
}
