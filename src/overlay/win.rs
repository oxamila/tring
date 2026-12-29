use std::ffi::c_void;
use std::mem::size_of;
use std::os::windows::ffi::OsStrExt;
use std::time::Duration;

use super::model::{
    color_for, dot_center_x, metrics, snapshot, window_rect, Color, OverlayDot, WindowRect,
    WorkArea,
};
use crate::config::{Config, OverlayConfig};
use crate::event::now_millis;

type Handle = *mut c_void;
type Hwnd = Handle;
type Hdc = Handle;
type Hbitmap = Handle;
type Hgdiobj = Handle;
type Hmodule = Handle;
type Hinstance = Handle;
type Wparam = usize;
type Lparam = isize;
type Lresult = isize;

const ERROR_ALREADY_EXISTS: u32 = 183;
const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;

const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_LAYERED: u32 = 0x0008_0000;
const WS_EX_TRANSPARENT: u32 = 0x0000_0020;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
const WINDOW_EX_STYLE: u32 =
    WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;

const SW_HIDE: i32 = 0;
const SW_SHOWNOACTIVATE: i32 = 4;
const HWND_TOPMOST: Hwnd = (-1isize) as Hwnd;
const SWP_NOSIZE: u32 = 0x0001;
const SWP_NOMOVE: u32 = 0x0002;
const SWP_NOACTIVATE: u32 = 0x0010;

const WM_NCHITTEST: u32 = 0x0084;
const WM_DESTROY: u32 = 0x0002;
const WM_PAINT: u32 = 0x000F;
const WM_CLOSE: u32 = 0x0010;
const WM_QUIT: u32 = 0x0012;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_MOUSEACTIVATE: u32 = 0x0021;
const HTTRANSPARENT: Lresult = -1;
const MA_NOACTIVATE: Lresult = 3;
const PM_REMOVE: u32 = 1;

const ULW_ALPHA: u32 = 0x02;
const AC_SRC_OVER: u8 = 0;
const AC_SRC_ALPHA: u8 = 1;

const SPI_GETWORKAREA: u32 = 0x0030;
const SM_CXSCREEN: i32 = 0;
const SM_CYSCREEN: i32 = 1;
const LOGPIXELSX: i32 = 88;

const DIB_RGB_COLORS: u32 = 0;
const BI_RGB: u32 = 0;

const SYNCHRONIZE: u32 = 0x0010_0000;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

const MUTEX_NAME: &str = "Local\\tring-overlay-v1";
const WINDOW_CLASS: &str = "TringOverlayWindow";
const WINDOW_TITLE: &str = "tring overlay";

#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Size {
    cx: i32,
    cy: i32,
}

#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    w_param: Wparam,
    l_param: Lparam,
    time: u32,
    pt: Point,
}

#[repr(C)]
struct ProcessInformation {
    h_process: Handle,
    h_thread: Handle,
    dw_process_id: u32,
    dw_thread_id: u32,
}

#[repr(C)]
struct StartupInfoW {
    cb: u32,
    lp_reserved: *mut u16,
    lp_desktop: *mut u16,
    lp_title: *mut u16,
    dw_x: u32,
    dw_y: u32,
    dw_x_size: u32,
    dw_y_size: u32,
    dw_x_count_chars: u32,
    dw_y_count_chars: u32,
    dw_fill_attribute: u32,
    dw_flags: u32,
    w_show_window: u16,
    cb_reserved2: u16,
    lp_reserved2: *mut u8,
    h_std_input: Handle,
    h_std_output: Handle,
    h_std_error: Handle,
}

#[repr(C)]
struct BlendFunction {
    blend_op: u8,
    blend_flags: u8,
    source_constant_alpha: u8,
    alpha_format: u8,
}

#[repr(C)]
struct RgbQuad {
    rgb_blue: u8,
    rgb_green: u8,
    rgb_red: u8,
    rgb_reserved: u8,
}

#[repr(C)]
struct BitmapInfoHeader {
    bi_size: u32,
    bi_width: i32,
    bi_height: i32,
    bi_planes: u16,
    bi_bit_count: u16,
    bi_compression: u32,
    bi_size_image: u32,
    bi_x_pels_per_meter: i32,
    bi_y_pels_per_meter: i32,
    bi_clr_used: u32,
    bi_clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    bmi_header: BitmapInfoHeader,
    bmi_colors: [RgbQuad; 1],
}

type WndProc = unsafe extern "system" fn(Hwnd, u32, Wparam, Lparam) -> Lresult;

#[repr(C)]
struct WndClassW {
    style: u32,
    lpfn_wnd_proc: WndProc,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: Hinstance,
    h_icon: Handle,
    h_cursor: Handle,
    hbr_background: Handle,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
}

extern "system" {
    fn RegisterClassW(lp_wnd_class: *const WndClassW) -> u16;
    fn CreateWindowExW(
        dw_ex_style: u32,
        lp_class_name: *const u16,
        lp_window_name: *const u16,
        dw_style: u32,
        x: i32,
        y: i32,
        n_width: i32,
        n_height: i32,
        h_wnd_parent: Hwnd,
        h_menu: Handle,
        h_instance: Hinstance,
        lp_param: *mut c_void,
    ) -> Hwnd;
    fn DefWindowProcW(hwnd: Hwnd, msg: u32, w_param: Wparam, l_param: Lparam) -> Lresult;
    fn ShowWindow(hwnd: Hwnd, n_cmd_show: i32) -> i32;
    fn SetWindowPos(
        hwnd: Hwnd,
        h_wnd_insert_after: Hwnd,
        x: i32,
        y: i32,
        cx: i32,
        cy: i32,
        u_flags: u32,
    ) -> i32;
    fn UpdateLayeredWindow(
        hwnd: Hwnd,
        hdc_dst: Hdc,
        ppt_dst: *const Point,
        psize: *const Size,
        hdc_src: Hdc,
        ppt_src: *const Point,
        cr_key: u32,
        pblend: *const BlendFunction,
        dw_flags: u32,
    ) -> i32;
    fn SystemParametersInfoW(
        ui_action: u32,
        ui_param: u32,
        pv_param: *mut c_void,
        f_win_ini: u32,
    ) -> i32;
    fn GetDC(hwnd: Hwnd) -> Hdc;
    fn ReleaseDC(hwnd: Hwnd, hdc: Hdc) -> i32;
    fn PeekMessageW(
        lp_msg: *mut Msg,
        hwnd: Hwnd,
        w_msg_filter_min: u32,
        w_msg_filter_max: u32,
        w_remove_msg: u32,
    ) -> i32;
    fn TranslateMessage(lp_msg: *const Msg) -> i32;
    fn DispatchMessageW(lp_msg: *const Msg) -> Lresult;
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn PostQuitMessage(exit_code: i32);
    fn ValidateRect(hwnd: Hwnd, lp_rect: *const Rect) -> i32;
    fn GetSystemMetrics(n_index: i32) -> i32;
    fn SetProcessDPIAware() -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn CreateCompatibleDC(hdc: Hdc) -> Hdc;
    fn DeleteDC(hdc: Hdc) -> i32;
    fn CreateDIBSection(
        hdc: Hdc,
        pbmi: *const BitmapInfo,
        usage: u32,
        ppv_bits: *mut *mut c_void,
        h_section: Handle,
        offset: u32,
    ) -> Hbitmap;
    fn SelectObject(hdc: Hdc, h: Hgdiobj) -> Hgdiobj;
    fn DeleteObject(ho: Hgdiobj) -> i32;
    fn GetDeviceCaps(hdc: Hdc, index: i32) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(
        lp_mutex_attributes: *mut c_void,
        b_initial_owner: i32,
        lp_name: *const u16,
    ) -> Handle;
    fn OpenMutexW(dw_desired_access: u32, b_inherit_handle: i32, lp_name: *const u16) -> Handle;
    fn CloseHandle(h_object: Handle) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(dw_err_code: u32);
    fn GetModuleHandleW(lp_module_name: *const u16) -> Hmodule;
    fn GetProcAddress(h_module: Hmodule, lp_proc_name: *const u8) -> *mut c_void;
    fn CreateProcessW(
        lp_application_name: *const u16,
        lp_command_line: *mut u16,
        lp_process_attributes: *mut c_void,
        lp_thread_attributes: *mut c_void,
        b_inherit_handles: i32,
        dw_creation_flags: u32,
        lp_environment: *mut c_void,
        lp_current_directory: *const u16,
        lp_startup_info: *const StartupInfoW,
        lp_process_information: *mut ProcessInformation,
    ) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn enable_dpi_awareness() {
    type SetProcessDpiAwarenessContextFn = unsafe extern "system" fn(isize) -> i32;
    unsafe {
        let user32 = GetModuleHandleW(wide("user32.dll").as_ptr());
        if !user32.is_null() {
            let proc = GetProcAddress(
                user32,
                c"SetProcessDpiAwarenessContext".as_ptr().cast::<u8>(),
            );
            if !proc.is_null() {
                let set_context: SetProcessDpiAwarenessContextFn = std::mem::transmute(proc);
                // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
                if set_context(-4) != 0 {
                    return;
                }
            }
        }
        SetProcessDPIAware();
    }
}

fn system_dpi() -> u32 {
    unsafe {
        let dc = GetDC(std::ptr::null_mut());
        if dc.is_null() {
            return 96;
        }
        let dpi = GetDeviceCaps(dc, LOGPIXELSX);
        ReleaseDC(std::ptr::null_mut(), dc);
        if dpi > 0 {
            dpi as u32
        } else {
            96
        }
    }
}

fn work_area() -> WorkArea {
    let mut rect = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let ok = unsafe {
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut rect as *mut Rect as *mut c_void, 0)
    };
    if ok != 0 && rect.right > rect.left && rect.bottom > rect.top {
        return WorkArea {
            left: rect.left,
            top: rect.top,
            right: rect.right,
            bottom: rect.bottom,
        };
    }
    let width = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1);
    let height = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1);
    WorkArea {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    }
}

/// Spawn `tring overlay` detached when no overlay instance is already running.
pub fn spawn_detached() -> Result<(), String> {
    let name = wide(MUTEX_NAME);
    unsafe {
        let existing = OpenMutexW(SYNCHRONIZE, 0, name.as_ptr());
        if !existing.is_null() {
            CloseHandle(existing);
            return Ok(());
        }
    }
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let exe_wide: Vec<u16> = exe
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut cmdline: Vec<u16> = Vec::new();
    cmdline.push(b'"' as u16);
    cmdline.extend(exe.as_os_str().encode_wide());
    cmdline.push(b'"' as u16);
    cmdline.push(b' ' as u16);
    cmdline.extend("overlay --quiet".encode_utf16());
    cmdline.push(0);

    // Raw CreateProcessW with bInheritHandles=FALSE is deliberate. Rust's Command would spawn
    // with handle inheritance enabled for redirected stdio, which can let the overlay inherit
    // the caller's stdout/stderr pipes and make hooks block until the overlay exits.
    unsafe {
        let mut startup: StartupInfoW = std::mem::zeroed();
        startup.cb = size_of::<StartupInfoW>() as u32;
        let mut info: ProcessInformation = std::mem::zeroed();
        let ok = CreateProcessW(
            exe_wide.as_ptr(),
            cmdline.as_mut_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
            CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP,
            std::ptr::null_mut(),
            std::ptr::null(),
            &startup,
            &mut info,
        );
        if ok == 0 {
            return Err(format!(
                "CreateProcessW overlay failed (error {})",
                GetLastError()
            ));
        }
        if !info.h_process.is_null() {
            CloseHandle(info.h_process);
        }
        if !info.h_thread.is_null() {
            CloseHandle(info.h_thread);
        }
    }
    Ok(())
}

struct InstanceLock(Handle);

impl Drop for InstanceLock {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

fn acquire_instance() -> Result<Option<InstanceLock>, String> {
    let name = wide(MUTEX_NAME);
    unsafe {
        SetLastError(0);
        let handle = CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr());
        if handle.is_null() {
            return Err(format!(
                "cannot create overlay mutex (error {})",
                GetLastError()
            ));
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            CloseHandle(handle);
            return Ok(None);
        }
        Ok(Some(InstanceLock(handle)))
    }
}

struct Renderer {
    hwnd: Hwnd,
    mem_dc: Hdc,
    bitmap: Hbitmap,
    prev_bitmap: Hgdiobj,
    bits: *mut u8,
    pixel_len: usize,
    width: i32,
    height: i32,
    visible: bool,
}

unsafe extern "system" fn wnd_proc(
    hwnd: Hwnd,
    msg: u32,
    w_param: Wparam,
    l_param: Lparam,
) -> Lresult {
    match msg {
        WM_NCHITTEST => HTTRANSPARENT,
        WM_MOUSEACTIVATE => MA_NOACTIVATE,
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            ValidateRect(hwnd, std::ptr::null());
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

impl Renderer {
    fn new() -> Result<Renderer, String> {
        enable_dpi_awareness();
        let class_name = wide(WINDOW_CLASS);
        let title = wide(WINDOW_TITLE);
        unsafe {
            let hinstance = GetModuleHandleW(std::ptr::null());
            if hinstance.is_null() {
                return Err("GetModuleHandleW failed".into());
            }
            let wc = WndClassW {
                style: 0,
                lpfn_wnd_proc: wnd_proc,
                cb_cls_extra: 0,
                cb_wnd_extra: 0,
                h_instance: hinstance,
                h_icon: std::ptr::null_mut(),
                h_cursor: std::ptr::null_mut(),
                hbr_background: std::ptr::null_mut(),
                lpsz_menu_name: std::ptr::null(),
                lpsz_class_name: class_name.as_ptr(),
            };
            SetLastError(0);
            let atom = RegisterClassW(&wc);
            if atom == 0 {
                let err = GetLastError();
                if err != ERROR_CLASS_ALREADY_EXISTS {
                    return Err(format!("RegisterClassW failed (error {err})"));
                }
            }
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                1,
                1,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null_mut(),
            );
            if hwnd.is_null() {
                return Err(format!("CreateWindowExW failed (error {})", GetLastError()));
            }
            let mem_dc = CreateCompatibleDC(std::ptr::null_mut());
            if mem_dc.is_null() {
                DestroyWindow(hwnd);
                return Err(format!(
                    "CreateCompatibleDC failed (error {})",
                    GetLastError()
                ));
            }
            Ok(Renderer {
                hwnd,
                mem_dc,
                bitmap: std::ptr::null_mut(),
                prev_bitmap: std::ptr::null_mut(),
                bits: std::ptr::null_mut(),
                pixel_len: 0,
                width: 0,
                height: 0,
                visible: false,
            })
        }
    }

    fn ensure_surface(&mut self, width: i32, height: i32) -> Result<(), String> {
        if width == self.width && height == self.height && !self.bits.is_null() {
            return Ok(());
        }
        unsafe {
            if !self.bitmap.is_null() {
                if !self.prev_bitmap.is_null() {
                    SelectObject(self.mem_dc, self.prev_bitmap);
                }
                DeleteObject(self.bitmap);
                self.bitmap = std::ptr::null_mut();
                self.prev_bitmap = std::ptr::null_mut();
                self.bits = std::ptr::null_mut();
                self.pixel_len = 0;
            }
            let pixel_len = (width as usize)
                .saturating_mul(height as usize)
                .saturating_mul(4);
            let bmi = BitmapInfo {
                bmi_header: BitmapInfoHeader {
                    bi_size: size_of::<BitmapInfoHeader>() as u32,
                    bi_width: width,
                    bi_height: -height,
                    bi_planes: 1,
                    bi_bit_count: 32,
                    bi_compression: BI_RGB,
                    bi_size_image: pixel_len.min(u32::MAX as usize) as u32,
                    bi_x_pels_per_meter: 0,
                    bi_y_pels_per_meter: 0,
                    bi_clr_used: 0,
                    bi_clr_important: 0,
                },
                bmi_colors: [RgbQuad {
                    rgb_blue: 0,
                    rgb_green: 0,
                    rgb_red: 0,
                    rgb_reserved: 0,
                }],
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                self.mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits,
                std::ptr::null_mut(),
                0,
            );
            if bitmap.is_null() || bits.is_null() {
                return Err(format!(
                    "CreateDIBSection failed (error {})",
                    GetLastError()
                ));
            }
            let prev = SelectObject(self.mem_dc, bitmap);
            if prev.is_null() || prev == (-1isize) as Hgdiobj {
                DeleteObject(bitmap);
                return Err("SelectObject failed for overlay bitmap".into());
            }
            self.bitmap = bitmap;
            self.prev_bitmap = prev;
            self.bits = bits as *mut u8;
            self.pixel_len = pixel_len;
            self.width = width;
            self.height = height;
        }
        Ok(())
    }

    fn hide(&mut self) {
        if self.visible {
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
    }

    fn show_dots(
        &mut self,
        dots: &[OverlayDot],
        cfg: &OverlayConfig,
        dpi: u32,
    ) -> Result<(), String> {
        if dots.is_empty() {
            self.hide();
            return Ok(());
        }
        let Some(rect) = window_rect(work_area(), dots.len(), cfg, dpi) else {
            self.hide();
            return Ok(());
        };
        self.ensure_surface(rect.width, rect.height)?;
        let m = metrics(cfg, dpi);
        let pixels = unsafe { std::slice::from_raw_parts_mut(self.bits, self.pixel_len) };
        pixels.fill(0);
        let cy = rect.height as f32 / 2.0;
        for (index, dot) in dots.iter().enumerate() {
            let cx = dot_center_x(&rect, index, &m);
            draw_dot(
                pixels,
                rect.width as usize,
                rect.height as usize,
                cx,
                cy,
                m.dot_px as f32,
                color_for(dot.state),
            );
        }
        self.present(&rect)
    }

    fn present(&mut self, rect: &WindowRect) -> Result<(), String> {
        let dst = Point {
            x: rect.x,
            y: rect.y,
        };
        let size = Size {
            cx: rect.width,
            cy: rect.height,
        };
        let src = Point { x: 0, y: 0 };
        let blend = BlendFunction {
            blend_op: AC_SRC_OVER,
            blend_flags: 0,
            source_constant_alpha: 255,
            alpha_format: AC_SRC_ALPHA,
        };
        unsafe {
            let screen_dc = GetDC(std::ptr::null_mut());
            if screen_dc.is_null() {
                return Err("GetDC failed for overlay".into());
            }
            let ok = UpdateLayeredWindow(
                self.hwnd,
                screen_dc,
                &dst,
                &size,
                self.mem_dc,
                &src,
                0,
                &blend,
                ULW_ALPHA,
            );
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            if ok == 0 {
                return Err(format!(
                    "UpdateLayeredWindow failed (error {})",
                    GetLastError()
                ));
            }
            if !self.visible {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.visible = true;
            }
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        Ok(())
    }

    /// Re-assert topmost z-order without activating or moving the window.
    ///
    /// Other topmost windows (for example fullscreen video players) can enter the
    /// topmost band after we first show; re-applying HWND_TOPMOST keeps dots above them.
    fn reassert_topmost(&self) {
        if !self.visible {
            return;
        }
        unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        self.hide();
        unsafe {
            if !self.bitmap.is_null() {
                if !self.prev_bitmap.is_null() {
                    SelectObject(self.mem_dc, self.prev_bitmap);
                }
                DeleteObject(self.bitmap);
            }
            if !self.mem_dc.is_null() {
                DeleteDC(self.mem_dc);
            }
            if !self.hwnd.is_null() {
                DestroyWindow(self.hwnd);
            }
        }
    }
}

fn coverage(dist: f32, radius: f32) -> f32 {
    (radius - dist + 0.5).clamp(0.0, 1.0)
}

fn draw_dot(
    pixels: &mut [u8],
    width: usize,
    height: usize,
    cx: f32,
    cy: f32,
    diameter: f32,
    color: Color,
) {
    let radius = (diameter / 2.0).max(0.5);
    let x0 = ((cx - radius - 1.0).floor() as i32).max(0);
    let y0 = ((cy - radius - 1.0).floor() as i32).max(0);
    let x1 = ((cx + radius + 1.0).ceil() as i32).min(width as i32 - 1);
    let y1 = ((cy + radius + 1.0).ceil() as i32).min(height as i32 - 1);
    if x1 < x0 || y1 < y0 {
        return;
    }
    let red = color.r as f32;
    let green = color.g as f32;
    let blue = color.b as f32;

    for y in y0..=y1 {
        for x in x0..=x1 {
            let dx = x as f32 + 0.5 - cx;
            let dy = y as f32 + 0.5 - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            let alpha = coverage(dist, radius);
            if alpha <= 0.0 {
                continue;
            }
            let idx = (y as usize * width + x as usize) * 4;
            pixels[idx] = (blue * alpha).round().clamp(0.0, 255.0) as u8;
            pixels[idx + 1] = (green * alpha).round().clamp(0.0, 255.0) as u8;
            pixels[idx + 2] = (red * alpha).round().clamp(0.0, 255.0) as u8;
            pixels[idx + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        }
    }
}

fn pump_messages() -> bool {
    let mut msg = Msg {
        hwnd: std::ptr::null_mut(),
        message: 0,
        w_param: 0,
        l_param: 0,
        time: 0,
        pt: Point { x: 0, y: 0 },
    };
    loop {
        let got = unsafe { PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) };
        if got == 0 {
            return true;
        }
        if msg.message == WM_QUIT {
            return false;
        }
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn now_ms_u64() -> u64 {
    now_millis().min(u64::MAX as u128) as u64
}

/// Return `false` when the message loop was asked to quit, `true` when no dots remain.
fn run_loop(cfg: &mut Config, renderer: &mut Renderer) -> Result<bool, String> {
    let mut last_dots: Vec<OverlayDot> = Vec::new();
    let mut last_rect: Option<WindowRect> = None;
    let mut last_reload = std::time::Instant::now();
    loop {
        if !pump_messages() {
            renderer.hide();
            return Ok(false);
        }
        if last_reload.elapsed() >= Duration::from_secs(1) {
            last_reload = std::time::Instant::now();
            if let Ok(fresh) = Config::load() {
                if !fresh.overlay.enabled {
                    renderer.hide();
                    return Ok(true);
                }
                *cfg = fresh;
                last_rect = None;
            }
        }
        let now = now_ms_u64();
        let dots = snapshot(&cfg.overlay, cfg.general.stale_after_secs, now);
        if dots.is_empty() {
            let had_visible = !last_dots.is_empty() || last_rect.is_some();
            if had_visible {
                renderer.hide();
            }
            // Give a concurrently-written event a moment to land before exiting.
            std::thread::sleep(Duration::from_millis(150));
            if !pump_messages() {
                renderer.hide();
                return Ok(false);
            }
            let recheck = snapshot(&cfg.overlay, cfg.general.stale_after_secs, now_ms_u64());
            if recheck.is_empty() {
                break;
            }
            let dpi = system_dpi();
            renderer.show_dots(&recheck, &cfg.overlay, dpi)?;
            last_rect = window_rect(work_area(), recheck.len(), &cfg.overlay, dpi);
            last_dots = recheck;
            continue;
        }
        let dpi = system_dpi();
        let rect = window_rect(work_area(), dots.len(), &cfg.overlay, dpi);
        if dots != last_dots || rect != last_rect {
            renderer.show_dots(&dots, &cfg.overlay, dpi)?;
            last_dots = dots;
            last_rect = rect;
        }
        renderer.reassert_topmost();
        std::thread::sleep(Duration::from_millis(250));
    }
    renderer.hide();
    Ok(true)
}

pub fn run(quiet: bool) -> Result<i32, String> {
    let mut cfg = Config::load()?;
    if !cfg.overlay.enabled {
        if !quiet {
            println!("overlay is disabled in config ([overlay] enabled = false)");
        }
        return Ok(0);
    }
    let mut first = true;
    let mut _pid = None;
    loop {
        let Some(lock) = acquire_instance()? else {
            if first && !quiet {
                eprintln!("tring: overlay already running");
            }
            return Ok(0);
        };
        if _pid.is_none() {
            _pid = crate::background::PidFile::create("overlay.pid");
        }
        first = false;
        let mut renderer = Renderer::new()?;
        let empty = run_loop(&mut cfg, &mut renderer)?;
        drop(renderer);
        drop(lock);
        if !empty {
            return Ok(0);
        }
        if let Ok(fresh) = Config::load() {
            cfg = fresh;
        }
        if !cfg.overlay.enabled {
            return Ok(0);
        }
        // Close the event-vs-exit race: once the singleton lock is released, re-check.
        // An event written while we held the lock but after the last poll is visible
        // here; an event written after this check spawns a fresh overlay because the
        // mutex is no longer held.
        let remaining = snapshot(&cfg.overlay, cfg.general.stale_after_secs, now_ms_u64());
        if remaining.is_empty() {
            return Ok(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DEFAULT_OVERLAY_DOT_PX, DEFAULT_OVERLAY_GAP_PX};

    #[test]
    fn dot_pixels_are_premultiplied_and_anti_aliased() {
        let dot = 12.0;
        let size = dot as usize;
        let mut pixels = vec![0u8; size * size * 4];
        draw_dot(
            &mut pixels,
            size,
            size,
            dot / 2.0,
            dot / 2.0,
            dot,
            Color {
                r: 59,
                g: 130,
                b: 246,
            },
        );
        let center = (size / 2 * size + size / 2) * 4;
        assert_eq!(pixels[center + 3], 255);
        assert_eq!(pixels[center], 246);
        assert_eq!(pixels[center + 1], 130);
        assert_eq!(pixels[center + 2], 59);
        let corner = 0;
        assert_eq!(pixels[corner + 3], 0);
        let mut partial = false;
        for pixel in pixels.as_chunks::<4>().0 {
            let a = pixel[3] as u16;
            assert!(pixel[0] as u16 <= a);
            assert!(pixel[1] as u16 <= a);
            assert!(pixel[2] as u16 <= a);
            if (1..255).contains(&a) {
                partial = true;
            }
        }
        assert!(partial, "edge pixels should be anti-aliased");
    }

    #[test]
    fn dot_is_a_plain_colored_disc_without_outline() {
        let size = 18usize;
        let mut pixels = vec![0u8; size * size * 4];
        draw_dot(
            &mut pixels,
            size,
            size,
            9.0,
            9.0,
            18.0,
            Color {
                r: 59,
                g: 130,
                b: 246,
            },
        );
        // Previously this radius was the white outline ring; it must now stay state-colored.
        let idx = (8 * size + 15) * 4;
        assert_eq!(&pixels[idx..idx + 4], &[246, 130, 59, 255]);
        for pixel in pixels.as_chunks::<4>().0 {
            if pixel[3] == 255 {
                assert_eq!(&pixel[..3], &[246, 130, 59]);
            }
        }
    }

    #[test]
    fn default_metrics_match_window_surface_size() {
        let cfg = OverlayConfig::default();
        let m = metrics(&cfg, 96);
        assert_eq!(m.dot_px, DEFAULT_OVERLAY_DOT_PX as i32);
        assert_eq!(m.gap_px, DEFAULT_OVERLAY_GAP_PX as i32);
    }
}
