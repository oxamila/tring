//! Linux/BSD X11 overlay backend (also works inside XWayland).
//!
//! The overlay is one override-redirect window whose bounding Shape region is the set of
//! status dots and whose input Shape region is empty, so clicks pass through and the
//! window needs no compositor or alpha visual. It is raised above normal windows on every
//! poll and unmapped as soon as no sessions are visible.

use std::time::Duration;

use x11rb::connection::Connection;
use x11rb::protocol::shape::{self, SK, SO};
use x11rb::protocol::xproto::{
    self, Arc, Atom, AtomEnum, ChangeGCAux, ClipOrdering, ConfigureWindowAux, CreateGCAux,
    CreateWindowAux, EventMask, Gcontext, Gravity, Pixmap, PropMode, Rectangle, StackMode, Window,
    WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT};

use super::model::{
    color_for, dot_center_x, metrics, snapshot, window_rect, Color, Metrics, OverlayDot,
    WindowRect, WorkArea,
};
use super::unix;
use crate::config::{Config, OverlayConfig};
use crate::event::now_millis;

const LOGICAL_DPI: u32 = 96;
const ARC_FULL_CIRCLE: i16 = 360 * 64;

fn hex_err(context: &str, err: impl std::fmt::Display) -> String {
    format!("{context}: {err}")
}

fn intern(conn: &RustConnection, name: &str) -> Result<Atom, String> {
    let cookie = xproto::intern_atom(conn, false, name.as_bytes())
        .map_err(|e| hex_err("X11 intern_atom failed", e))?;
    let reply = cookie
        .reply()
        .map_err(|e| hex_err("X11 intern_atom reply failed", e))?;
    Ok(reply.atom)
}

fn find_visual_masks(screen: &xproto::Screen, visual_id: u32) -> Option<(u32, u32, u32)> {
    for depth in &screen.allowed_depths {
        for visual in &depth.visuals {
            if visual.visual_id == visual_id {
                return Some((visual.red_mask, visual.green_mask, visual.blue_mask));
            }
        }
    }
    None
}

fn parse_xft_dpi(resources: &str) -> Option<u32> {
    for line in resources.lines() {
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        if key.trim() != "Xft.dpi" {
            continue;
        }
        let value = value.trim_matches(|c: char| c.is_whitespace() || c == '\0');
        let Ok(dpi) = value.parse::<f32>() else {
            continue;
        };
        if !dpi.is_finite() || dpi <= 0.0 {
            continue;
        }
        let rounded = dpi.round();
        if rounded < 1.0 {
            continue;
        }
        return Some(rounded.min(u32::MAX as f32) as u32);
    }
    None
}

fn xft_dpi(conn: &RustConnection, root: Window) -> u32 {
    let Ok(resource_manager) = intern(conn, "RESOURCE_MANAGER") else {
        return LOGICAL_DPI;
    };
    let Ok(cookie) = xproto::get_property(
        conn,
        false,
        root,
        resource_manager,
        AtomEnum::STRING,
        0,
        16_384,
    ) else {
        return LOGICAL_DPI;
    };
    let Ok(reply) = cookie.reply() else {
        return LOGICAL_DPI;
    };
    let resources = String::from_utf8_lossy(&reply.value);
    parse_xft_dpi(&resources).unwrap_or(LOGICAL_DPI)
}

fn scale_channel(value: u8, mask: u32) -> u32 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let width = (mask >> shift).count_ones();
    let mask_bits = if width >= 32 {
        u32::MAX as u64
    } else {
        (1u64 << width) - 1
    };
    let scaled = if width >= 8 {
        (value as u64) << (width - 8)
    } else {
        (value as u64 * mask_bits + 127) / 255
    };
    ((scaled & mask_bits) as u32) << shift
}

fn color_pixel(color: Color, masks: (u32, u32, u32)) -> u32 {
    scale_channel(color.r, masks.0)
        | scale_channel(color.g, masks.1)
        | scale_channel(color.b, masks.2)
}

fn set_atom_property(
    conn: &RustConnection,
    window: Window,
    property: Atom,
    type_: Atom,
    atoms: &[Atom],
) -> Result<(), String> {
    let mut data = Vec::with_capacity(atoms.len().saturating_mul(4));
    for atom in atoms {
        data.extend_from_slice(&atom.to_ne_bytes());
    }
    let len = u32::try_from(atoms.len()).map_err(|_| "too many X11 atoms".to_string())?;
    xproto::change_property(
        conn,
        PropMode::REPLACE,
        window,
        property,
        type_,
        32,
        len,
        &data,
    )
    .map_err(|e| hex_err("X11 change_property failed", e))?;
    Ok(())
}

struct Renderer {
    conn: RustConnection,
    root: Window,
    root_width: i32,
    root_height: i32,
    workarea_atom: Atom,
    desktop_atom: Atom,
    masks: (u32, u32, u32),
    dpi: u32,
    window: Window,
    gc: Gcontext,
    mask_pixmap: Pixmap,
    visible: bool,
}

impl Renderer {
    fn new() -> Result<Self, String> {
        let (conn, screen_num) = x11rb::connect(None)
            .map_err(|e| format!("cannot connect to X11 display (is DISPLAY set?): {e}"))?;

        let version = shape::query_version(&conn)
            .map_err(|e| format!("this X server lacks the Shape extension ({e})"))?
            .reply()
            .map_err(|e| format!("this X server lacks the Shape extension ({e})"))?;
        if version.major_version == 0 && version.minor_version == 0 {
            return Err("this X server has no usable Shape extension".into());
        }

        let (root, root_width, root_height, root_visual, black_pixel, colormap) = {
            let setup = conn.setup();
            let screen = setup
                .roots
                .get(screen_num)
                .ok_or_else(|| format!("X11 screen {screen_num} not found"))?;
            (
                screen.root,
                i32::from(screen.width_in_pixels),
                i32::from(screen.height_in_pixels),
                screen.root_visual,
                screen.black_pixel,
                screen.default_colormap,
            )
        };
        let visual = conn
            .setup()
            .roots
            .get(screen_num)
            .and_then(|screen| find_visual_masks(screen, root_visual))
            .unwrap_or((0x00ff_0000, 0x0000_ff00, 0x0000_00ff));

        let window = conn
            .generate_id()
            .map_err(|e| hex_err("X11 generate_id failed", e))?;
        let aux = CreateWindowAux::new()
            .background_pixel(black_pixel)
            .border_pixel(0u32)
            .bit_gravity(Gravity::STATIC)
            .override_redirect(1u32)
            .event_mask(EventMask::EXPOSURE | EventMask::STRUCTURE_NOTIFY)
            .colormap(colormap);
        xproto::create_window(
            &conn,
            COPY_DEPTH_FROM_PARENT,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            COPY_FROM_PARENT,
            &aux,
        )
        .map_err(|e| hex_err("X11 create_window failed", e))?;

        let win_type = intern(&conn, "_NET_WM_WINDOW_TYPE")?;
        let notification = intern(&conn, "_NET_WM_WINDOW_TYPE_NOTIFICATION")?;
        set_atom_property(
            &conn,
            window,
            win_type,
            u32::from(AtomEnum::ATOM),
            &[notification],
        )?;

        let net_state = intern(&conn, "_NET_WM_STATE")?;
        let state_atoms = [
            intern(&conn, "_NET_WM_STATE_ABOVE")?,
            intern(&conn, "_NET_WM_STATE_STICKY")?,
            intern(&conn, "_NET_WM_STATE_SKIP_TASKBAR")?,
            intern(&conn, "_NET_WM_STATE_SKIP_PAGER")?,
        ];
        set_atom_property(
            &conn,
            window,
            net_state,
            u32::from(AtomEnum::ATOM),
            &state_atoms,
        )?;

        let title = b"tring overlay";
        xproto::change_property(
            &conn,
            PropMode::REPLACE,
            window,
            AtomEnum::WM_NAME,
            AtomEnum::STRING,
            8,
            title.len() as u32,
            title,
        )
        .map_err(|e| hex_err("X11 change_property(WM_NAME) failed", e))?;
        let wm_class = b"tring\0tring overlay\0";
        xproto::change_property(
            &conn,
            PropMode::REPLACE,
            window,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            8,
            wm_class.len() as u32,
            wm_class,
        )
        .map_err(|e| hex_err("X11 change_property(WM_CLASS) failed", e))?;

        let gc = conn
            .generate_id()
            .map_err(|e| hex_err("X11 generate_id failed", e))?;
        let gc_aux = CreateGCAux::new()
            .foreground(0u32)
            .background(0u32)
            .line_width(0u32)
            .graphics_exposures(0u32);
        xproto::create_gc(&conn, gc, window, &gc_aux)
            .map_err(|e| hex_err("X11 create_gc failed", e))?;

        let workarea_atom = intern(&conn, "_NET_WORKAREA").unwrap_or(0);
        let desktop_atom = intern(&conn, "_NET_CURRENT_DESKTOP").unwrap_or(0);
        let dpi = xft_dpi(&conn, root);
        conn.flush().map_err(|e| hex_err("X11 flush failed", e))?;

        Ok(Renderer {
            conn,
            root,
            root_width,
            root_height,
            workarea_atom,
            desktop_atom,
            masks: visual,
            dpi,
            window,
            gc,
            mask_pixmap: 0,
            visible: false,
        })
    }

    fn cardinals(&self, property: Atom, max_len: u32) -> Vec<u32> {
        if property == 0 {
            return Vec::new();
        }
        let Ok(cookie) = xproto::get_property(
            &self.conn,
            false,
            self.root,
            property,
            AtomEnum::CARDINAL,
            0,
            max_len,
        ) else {
            return Vec::new();
        };
        let Ok(reply) = cookie.reply() else {
            return Vec::new();
        };
        reply
            .value32()
            .map(|values| values.collect())
            .unwrap_or_default()
    }

    fn work_area(&self) -> WorkArea {
        let fallback = WorkArea {
            left: 0,
            top: 0,
            right: self.root_width.max(1),
            bottom: self.root_height.max(1),
        };
        let desktop = self
            .cardinals(self.desktop_atom, 1)
            .first()
            .copied()
            .unwrap_or(0) as usize;
        let values = self.cardinals(self.workarea_atom, 256);
        let start = desktop.saturating_mul(4);
        let Some(area) = values.get(start..start.saturating_add(4)) else {
            return fallback;
        };
        let (x, y, w, h) = (area[0], area[1], area[2], area[3]);
        if w == 0 || h == 0 {
            return fallback;
        }
        let clamp_i32 = |v: i64| v.clamp(i32::MIN as i64, i32::MAX as i64) as i32;
        let left = x as i64;
        let top = y as i64;
        let right = left + w as i64;
        let bottom = top + h as i64;
        WorkArea {
            left: clamp_i32(left),
            top: clamp_i32(top),
            right: clamp_i32(right),
            bottom: clamp_i32(bottom),
        }
    }

    fn dot_arcs(&self, rect: &WindowRect, count: usize, m: &Metrics) -> Result<Vec<Arc>, String> {
        let diameter = u16::try_from(m.dot_px).map_err(|_| "invalid overlay dot size")?;
        let center_y = rect.height as f32 / 2.0;
        let top = (center_y - m.dot_px as f32 / 2.0).round() as i64;
        let y = i16::try_from(top).map_err(|_| "overlay dot is outside X11 coordinates")?;
        let mut arcs = Vec::with_capacity(count);
        for index in 0..count {
            let cx = dot_center_x(rect, index, m);
            let left = (cx - m.dot_px as f32 / 2.0).round() as i64;
            let x = i16::try_from(left).map_err(|_| "overlay dot is outside X11 coordinates")?;
            arcs.push(Arc {
                x,
                y,
                width: diameter,
                height: diameter,
                angle1: 0,
                angle2: ARC_FULL_CIRCLE,
            });
        }
        Ok(arcs)
    }

    fn build_mask(&self, rect: &WindowRect, count: usize, m: &Metrics) -> Result<Pixmap, String> {
        let width = u16::try_from(rect.width).map_err(|_| "overlay window is too wide")?;
        let height = u16::try_from(rect.height).map_err(|_| "overlay window is too tall")?;
        let pixmap = self
            .conn
            .generate_id()
            .map_err(|e| hex_err("X11 generate_id failed", e))?;
        xproto::create_pixmap(&self.conn, 1, pixmap, self.window, width, height)
            .map_err(|e| hex_err("X11 shape pixmap creation failed", e))?;
        let gc = self
            .conn
            .generate_id()
            .map_err(|e| hex_err("X11 generate_id failed", e))?;
        let gc_aux = CreateGCAux::new()
            .foreground(0u32)
            .background(0u32)
            .line_width(0u32)
            .graphics_exposures(0u32);
        xproto::create_gc(&self.conn, gc, pixmap, &gc_aux)
            .map_err(|e| hex_err("X11 shape GC creation failed", e))?;
        xproto::poly_fill_rectangle(
            &self.conn,
            pixmap,
            gc,
            &[Rectangle {
                x: 0,
                y: 0,
                width,
                height,
            }],
        )
        .map_err(|e| hex_err("X11 shape clear failed", e))?;
        xproto::change_gc(&self.conn, gc, &ChangeGCAux::new().foreground(1u32))
            .map_err(|e| hex_err("X11 shape GC update failed", e))?;
        let arcs = self.dot_arcs(rect, count, m)?;
        xproto::poly_fill_arc(&self.conn, pixmap, gc, &arcs)
            .map_err(|e| hex_err("X11 shape draw failed", e))?;
        xproto::free_gc(&self.conn, gc).map_err(|e| hex_err("X11 free_gc failed", e))?;
        Ok(pixmap)
    }

    fn show_dots(&mut self, dots: &[OverlayDot], cfg: &OverlayConfig) -> Result<(), String> {
        if dots.is_empty() {
            return self.hide();
        }
        let work = self.work_area();
        let Some(rect) = window_rect(work, dots.len(), cfg, self.dpi) else {
            return self.hide();
        };
        let width = u16::try_from(rect.width).map_err(|_| "overlay window is too wide")?;
        let height = u16::try_from(rect.height).map_err(|_| "overlay window is too tall")?;
        let x = i16::try_from(rect.x).map_err(|_| "overlay window is outside X11 coordinates")?;
        let y = i16::try_from(rect.y).map_err(|_| "overlay window is outside X11 coordinates")?;
        let m = metrics(cfg, self.dpi);

        if self.mask_pixmap != 0 {
            xproto::free_pixmap(&self.conn, self.mask_pixmap)
                .map_err(|e| hex_err("X11 free_pixmap failed", e))?;
            self.mask_pixmap = 0;
        }
        let mask = self.build_mask(&rect, dots.len(), &m)?;
        self.mask_pixmap = mask;

        let configure = ConfigureWindowAux::new()
            .x(i32::from(x))
            .y(i32::from(y))
            .width(u32::from(width))
            .height(u32::from(height))
            .border_width(0u32)
            .stack_mode(StackMode::ABOVE);
        xproto::configure_window(&self.conn, self.window, &configure)
            .map_err(|e| hex_err("X11 configure_window failed", e))?;
        shape::mask(&self.conn, SO::SET, SK::BOUNDING, self.window, 0, 0, mask)
            .map_err(|e| hex_err("X11 bounding shape failed", e))?;
        shape::rectangles(
            &self.conn,
            SO::SET,
            SK::INPUT,
            ClipOrdering::UNSORTED,
            self.window,
            0,
            0,
            &[],
        )
        .map_err(|e| hex_err("X11 input shape failed", e))?;

        let arcs = self.dot_arcs(&rect, dots.len(), &m)?;
        xproto::change_gc(&self.conn, self.gc, &ChangeGCAux::new().foreground(0u32))
            .map_err(|e| hex_err("X11 GC update failed", e))?;
        xproto::poly_fill_rectangle(
            &self.conn,
            self.window,
            self.gc,
            &[Rectangle {
                x: 0,
                y: 0,
                width,
                height,
            }],
        )
        .map_err(|e| hex_err("X11 window clear failed", e))?;
        for (dot, arc) in dots.iter().zip(arcs.iter()) {
            let pixel = color_pixel(color_for(dot.state), self.masks);
            xproto::change_gc(&self.conn, self.gc, &ChangeGCAux::new().foreground(pixel))
                .map_err(|e| hex_err("X11 GC update failed", e))?;
            xproto::poly_fill_arc(&self.conn, self.window, self.gc, std::slice::from_ref(arc))
                .map_err(|e| hex_err("X11 dot draw failed", e))?;
        }
        if !self.visible {
            xproto::map_window(&self.conn, self.window)
                .map_err(|e| hex_err("X11 map_window failed", e))?;
            self.visible = true;
        }
        self.conn
            .flush()
            .map_err(|e| hex_err("X11 flush failed", e))
    }

    fn hide(&mut self) -> Result<(), String> {
        if self.visible {
            xproto::unmap_window(&self.conn, self.window)
                .map_err(|e| hex_err("X11 unmap_window failed", e))?;
            self.visible = false;
            self.conn
                .flush()
                .map_err(|e| hex_err("X11 flush failed", e))?;
        }
        Ok(())
    }

    fn reassert_topmost(&self) -> Result<(), String> {
        if !self.visible {
            return Ok(());
        }
        let configure = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
        xproto::configure_window(&self.conn, self.window, &configure)
            .map_err(|e| hex_err("X11 configure_window failed", e))?;
        self.conn
            .flush()
            .map_err(|e| hex_err("X11 flush failed", e))
    }

    fn drain_events(&self) -> Result<bool, String> {
        let mut redraw = false;
        while let Some(event) = self
            .conn
            .poll_for_event()
            .map_err(|e| hex_err("X11 event read failed", e))?
        {
            if matches!(event, Event::Expose(_)) {
                redraw = true;
            }
        }
        Ok(redraw)
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        if self.visible {
            let _ = xproto::unmap_window(&self.conn, self.window);
        }
        if self.mask_pixmap != 0 {
            let _ = xproto::free_pixmap(&self.conn, self.mask_pixmap);
        }
        let _ = xproto::free_gc(&self.conn, self.gc);
        let _ = xproto::destroy_window(&self.conn, self.window);
        let _ = self.conn.flush();
    }
}

fn now_ms_u64() -> u64 {
    now_millis().min(u64::MAX as u128) as u64
}

/// Return `false` when the X connection closed, `true` when no dots remain.
fn run_loop(cfg: &mut Config, renderer: &mut Renderer) -> Result<bool, String> {
    let mut last_dots: Vec<OverlayDot> = Vec::new();
    let mut last_rect: Option<WindowRect> = None;
    let mut needs_redraw = false;
    let mut last_reload = std::time::Instant::now();
    loop {
        needs_redraw |= renderer.drain_events()?;
        if last_reload.elapsed() >= Duration::from_secs(1) {
            last_reload = std::time::Instant::now();
            if let Ok(fresh) = Config::load() {
                if !fresh.overlay.enabled {
                    renderer.hide()?;
                    return Ok(true);
                }
                *cfg = fresh;
                last_rect = None;
                needs_redraw = true;
            }
        }
        let now = now_ms_u64();
        let mut dots = snapshot(&cfg.overlay, cfg.general.stale_after_secs, now);
        if dots.is_empty() {
            if renderer.visible {
                renderer.hide()?;
            }
            last_dots.clear();
            last_rect = None;
            // Give a concurrently-written event a moment to land before exiting.
            std::thread::sleep(Duration::from_millis(150));
            needs_redraw |= renderer.drain_events()?;
            let recheck = snapshot(&cfg.overlay, cfg.general.stale_after_secs, now_ms_u64());
            if recheck.is_empty() {
                break;
            }
            dots = recheck;
        }
        let rect = window_rect(renderer.work_area(), dots.len(), &cfg.overlay, renderer.dpi);
        if needs_redraw || dots != last_dots || rect != last_rect {
            renderer.show_dots(&dots, &cfg.overlay)?;
            last_dots = dots;
            last_rect = rect;
            needs_redraw = false;
        }
        renderer.reassert_topmost()?;
        std::thread::sleep(Duration::from_millis(250));
    }
    renderer.hide()?;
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
        let Some(lock) = unix::acquire_instance()? else {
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
        // Close the event-vs-exit race: check once more after releasing the singleton lock.
        let remaining = snapshot(&cfg.overlay, cfg.general.stale_after_secs, now_ms_u64());
        if remaining.is_empty() {
            return Ok(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xft_dpi_is_parsed_from_resource_manager() {
        assert_eq!(
            parse_xft_dpi("Xft.dpi:\t144\nXft.antialias: 1\n"),
            Some(144)
        );
        assert_eq!(
            parse_xft_dpi("Xcursor.size: 24\nXft.dpi: 120.0\n"),
            Some(120)
        );
        assert_eq!(parse_xft_dpi("Xft.antialias: 1\n"), None);
        assert_eq!(parse_xft_dpi("Xft.dpi: 0\n"), None);
        assert_eq!(parse_xft_dpi("Xft.dpi: not-a-number\n"), None);
    }

    #[test]
    fn truecolor_channels_map_into_visual_masks() {
        let masks = (0x00ff_0000, 0x0000_ff00, 0x0000_00ff);
        assert_eq!(
            color_pixel(
                Color {
                    r: 59,
                    g: 130,
                    b: 246,
                },
                masks,
            ),
            0x003b_82f6
        );
        assert_eq!(
            color_pixel(
                Color {
                    r: 245,
                    g: 158,
                    b: 11,
                },
                (0x0000_00ff, 0x0000_ff00, 0x00ff_0000),
            ),
            0x000b_9ef5
        );
    }
}
