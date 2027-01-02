//! Windows and macOS tray backend using the small standalone `tray-icon`/`muda` crates.
//! No WebView or Tauri runtime is involved.

#[cfg(windows)]
use std::time::{Duration, Instant};

use tray_icon::menu::accelerator::Accelerator;
use tray_icon::menu::{
    CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu,
};
use tray_icon::{Icon, TrayIconBuilder};

use super::{handle_action, icon_rgba, menu_model, MenuNode, Outcome, Settings, ICON_SIZE};

/// Fixed notification-area identity. Windows stores the user's "always show" choice per GUID,
/// so it survives binary updates instead of resetting every version.
const TRAY_GUID: u128 = 0x7a3d_2c1b_9e4f_4a6d_b8c2_5e9f_0a1d_3b7c;

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::sync::OnceLock;

    use super::TRAY_GUID;

    const NIF_GUID: u32 = 0x20;
    const NIM_MODIFY: u32 = 0x1;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    impl Guid {
        const fn from_u128(uuid: u128) -> Self {
            Guid {
                data1: (uuid >> 96) as u32,
                data2: (uuid >> 80 & 0xffff) as u16,
                data3: (uuid >> 64 & 0xffff) as u16,
                data4: (uuid as u64).to_be_bytes(),
            }
        }
    }

    #[cfg_attr(target_arch = "x86", repr(C, packed(1)))]
    #[cfg_attr(not(target_arch = "x86"), repr(C))]
    struct NotifyIconDataW {
        cb_size: u32,
        hwnd: *mut c_void,
        u_id: u32,
        u_flags: u32,
        u_callback_message: u32,
        h_icon: *mut c_void,
        sz_tip: [u16; 128],
        dw_state: u32,
        dw_state_mask: u32,
        sz_info: [u16; 256],
        version: u32,
        sz_info_title: [u16; 64],
        dw_info_flags: u32,
        guid_item: Guid,
        h_balloon_icon: *mut c_void,
    }

    #[link(name = "shell32")]
    extern "system" {
        fn Shell_NotifyIconW(message: u32, data: *const NotifyIconDataW) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn FreeConsole() -> i32;
        fn GetConsoleProcessList(list: *mut u32, count: u32) -> u32;
        fn GetConsoleWindow() -> *mut c_void;
    }

    #[link(name = "user32")]
    extern "system" {
        fn RegisterWindowMessageW(name: *const u16) -> u32;
        fn PostMessageW(hwnd: *mut c_void, msg: u32, wparam: usize, lparam: isize) -> i32;
        fn ShowWindow(hwnd: *mut c_void, command: i32) -> i32;
    }

    fn owns_console(attached_processes: u32) -> bool {
        attached_processes == 1
    }

    /// Detach the console created for a login-startup `tring tray` so no terminal window is left
    /// behind (and closing that window cannot terminate the tray). A terminal shared with another
    /// process, such as a shell running `tring tray` manually, is left alone.
    pub fn detach_owned_console() {
        let mut process = 0u32;
        // SAFETY: the buffer holds one PID, and the return value is the total attached count.
        let attached = unsafe { GetConsoleProcessList(&mut process, 1) };
        if !owns_console(attached) {
            return;
        }
        // SAFETY: both calls only act on this process's current console.
        unsafe {
            let window = GetConsoleWindow();
            if !window.is_null() {
                ShowWindow(window, 0); // SW_HIDE
            }
            FreeConsole();
        }
    }

    fn wide(value: &str) -> Vec<u16> {
        value.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// True when Explorer still knows about our notification-area icon. Hidden overflow icons
    /// count as present; `Shell_NotifyIconGetRect` cannot be used because it fails for them.
    pub fn icon_present(hwnd: *mut c_void) -> bool {
        // SAFETY: all-zero is a valid base value for NOTIFYICONDATAW.
        let mut nid: NotifyIconDataW = unsafe { std::mem::zeroed() };
        nid.cb_size = std::mem::size_of::<NotifyIconDataW>() as u32;
        nid.hwnd = hwnd;
        nid.u_flags = NIF_GUID;
        nid.guid_item = Guid::from_u128(TRAY_GUID);
        // SAFETY: nid is fully initialized and only read for this call.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) != 0 }
    }

    /// Ask `tray-icon`'s hidden window to re-register the icon. Its message handler runs the
    /// same remove-then-add path as a real Explorer restart.
    pub fn request_reconcile(hwnd: *mut c_void) {
        static TASKBAR_CREATED: OnceLock<u32> = OnceLock::new();
        let message = *TASKBAR_CREATED.get_or_init(|| {
            let name = wide("TaskbarCreated");
            // SAFETY: name is NUL-terminated for the duration of the call.
            unsafe { RegisterWindowMessageW(name.as_ptr()) }
        });
        if message != 0 {
            // SAFETY: hwnd is owned by the live tray icon on this thread.
            unsafe {
                PostMessageW(hwnd, message, 0, 0);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::owns_console;

        #[test]
        fn detaches_only_a_console_owned_by_this_process() {
            assert!(owns_console(1));
            assert!(!owns_console(0));
            assert!(!owns_console(2));
        }
    }
}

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
    #[cfg(windows)]
    win::detach_owned_console();
    let platform = init_platform()?;
    pump_platform(&platform);

    let settings = Settings::load();
    let menu = build_menu(&settings)?;
    let icon = Icon::from_rgba(icon_rgba(ICON_SIZE), ICON_SIZE, ICON_SIZE)
        .map_err(|e| format!("cannot build tray icon: {e}"))?;
    let tray = TrayIconBuilder::new()
        .with_id("tring-tray")
        .with_guid(TRAY_GUID)
        .with_autosave_name("tring")
        .with_tooltip("tring quick settings")
        .with_icon(icon)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(true)
        .build()
        .map_err(|e| format!("cannot create tray icon: {e}"))?;

    // `tray-icon` keeps its hidden window alive when Explorer is not ready yet, but only retries
    // when the TaskbarCreated broadcast arrives. That broadcast can be missed if the tray starts
    // during login, so probe the icon and ask for a re-register until it is really there.
    #[cfg(windows)]
    let tray_hwnd = tray.window_handle();
    #[cfg(windows)]
    let mut next_icon_check = Instant::now();

    let mut quit = false;
    while !quit {
        pump_platform(&platform);
        #[cfg(windows)]
        if Instant::now() >= next_icon_check {
            if !win::icon_present(tray_hwnd) {
                win::request_reconcile(tray_hwnd);
            }
            next_icon_check = Instant::now() + Duration::from_secs(1);
        }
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
