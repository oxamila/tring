//! macOS AppKit overlay backend.
//!
//! One borderless, transparent, non-opaque `NSWindow` sits at status-window level, joins all
//! spaces (including over full-screen apps), ignores mouse events so clicks pass through, and
//! hosts a small `NSView` that draws one colored disc per visible session. The process pumps
//! AppKit events manually and exits when no sessions remain, so there is no daemon.

use std::cell::RefCell;

use objc2::rc::{autoreleasepool, Retained};
use objc2::{define_class, msg_send, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSBezierPath, NSColor,
    NSCompositingOperation, NSEventMask, NSRectFillUsingOperation, NSScreen, NSStatusWindowLevel,
    NSView, NSWindow, NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{
    MainThreadMarker, NSDate, NSDefaultRunLoopMode, NSObjectProtocol, NSPoint, NSRect, NSSize,
};

use super::model::{
    color_for, dot_center_x, metrics, snapshot, window_rect, Color, OverlayDot, WindowRect,
    WorkArea,
};
use super::unix;
use crate::config::{Config, OverlayConfig};
use crate::event::now_millis;

const LOGICAL_DPI: u32 = 96;

#[derive(Clone, Copy)]
struct DotDraw {
    cx: f64,
    diameter: f64,
    color: Color,
}

#[derive(Default)]
struct DotViewIvars {
    dots: RefCell<Vec<DotDraw>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements, and DotView does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = DotViewIvars]
    struct DotView;

    // SAFETY: NSObjectProtocol has no extra requirements for NSView subclasses.
    unsafe impl NSObjectProtocol for DotView {}

    impl DotView {
        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty_rect: NSRect) {
            let bounds = self.bounds();
            // Copy with a clear source clears the previous frame without touching the desktop.
            NSColor::clearColor().setFill();
            NSRectFillUsingOperation(bounds, NSCompositingOperation::Copy);
            let dots = self.ivars().dots.borrow();
            let cy = bounds.size.height / 2.0;
            for dot in dots.iter() {
                let rect = NSRect::new(
                    NSPoint::new(dot.cx - dot.diameter / 2.0, cy - dot.diameter / 2.0),
                    NSSize::new(dot.diameter, dot.diameter),
                );
                let color = NSColor::colorWithSRGBRed_green_blue_alpha(
                    f64::from(dot.color.r) / 255.0,
                    f64::from(dot.color.g) / 255.0,
                    f64::from(dot.color.b) / 255.0,
                    1.0,
                );
                color.setFill();
                NSBezierPath::bezierPathWithOvalInRect(rect).fill();
            }
        }
    }
);

struct Overlay {
    app: Retained<NSApplication>,
    window: Retained<NSWindow>,
    view: Retained<DotView>,
    mtm: MainThreadMarker,
    visible: bool,
}

fn primary_work_area(mtm: MainThreadMarker) -> Option<(WorkArea, f64)> {
    let screens = NSScreen::screens(mtm);
    if screens.count() == 0 {
        return None;
    }
    let primary = screens.objectAtIndex(0);
    let frame = primary.frame();
    let primary_top = frame.origin.y + frame.size.height;
    let visible = primary.visibleFrame();
    if visible.size.width <= 0.0 || visible.size.height <= 0.0 {
        return None;
    }
    let work = WorkArea {
        left: visible.origin.x.round() as i32,
        top: (primary_top - (visible.origin.y + visible.size.height)).round() as i32,
        right: (visible.origin.x + visible.size.width).round() as i32,
        bottom: (primary_top - visible.origin.y).round() as i32,
    };
    Some((work, primary_top))
}

impl Overlay {
    fn new(mtm: MainThreadMarker) -> Result<Self, String> {
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();

        let initial = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1.0, 1.0));
        // SAFETY: DotView is a freshly allocated NSView subclass initialized with initWithFrame:.
        let view: Retained<DotView> = unsafe {
            let allocated = DotView::alloc(mtm).set_ivars(DotViewIvars::default());
            msg_send![super(allocated), initWithFrame: initial]
        };
        // SAFETY: The window is created on the main thread and retained for the overlay lifetime.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                initial,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: We keep the window retained ourselves, so closing it must not release it.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setLevel(NSStatusWindowLevel);
        window.setIgnoresMouseEvents(true);
        window.setHidesOnDeactivate(false);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );
        window.setContentView(Some(&view));

        Ok(Overlay {
            app,
            window,
            view,
            mtm,
            visible: false,
        })
    }

    fn hide(&mut self) {
        if self.visible {
            self.window.orderOut(None);
            self.visible = false;
        }
    }

    fn reassert_topmost(&self) {
        if self.visible {
            self.window.setLevel(NSStatusWindowLevel);
            self.window.orderFrontRegardless();
        }
    }

    fn update(&mut self, dots: &[OverlayDot], cfg: &OverlayConfig) -> Result<(), String> {
        if dots.is_empty() {
            self.hide();
            return Ok(());
        }
        let Some((work, primary_top)) = primary_work_area(self.mtm) else {
            self.hide();
            return Ok(());
        };
        let Some(rect) = window_rect(work, dots.len(), cfg, LOGICAL_DPI) else {
            self.hide();
            return Ok(());
        };
        let m = metrics(cfg, LOGICAL_DPI);
        let draws: Vec<DotDraw> = dots
            .iter()
            .enumerate()
            .map(|(index, dot)| DotDraw {
                cx: f64::from(dot_center_x(&rect, index, &m)),
                diameter: f64::from(m.dot_px),
                color: color_for(dot.state),
            })
            .collect();
        *self.view.ivars().dots.borrow_mut() = draws;

        // Model coordinates use a top-left origin; AppKit window frames use bottom-left.
        let frame = NSRect::new(
            NSPoint::new(
                f64::from(rect.x),
                primary_top - (f64::from(rect.y) + f64::from(rect.height)),
            ),
            NSSize::new(f64::from(rect.width), f64::from(rect.height)),
        );
        self.view.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(f64::from(rect.width), f64::from(rect.height)),
        ));
        self.window.setFrame_display(frame, true);
        self.view.setNeedsDisplay(true);
        self.window.setLevel(NSStatusWindowLevel);
        self.window.orderFrontRegardless();
        self.visible = true;
        Ok(())
    }
}

fn pump_events(app: &NSApplication, timeout_secs: f64) {
    let mut first = true;
    loop {
        let wait = if first { timeout_secs } else { 0.0 };
        first = false;
        let date = NSDate::dateWithTimeIntervalSinceNow(wait);
        // SAFETY: NSDefaultRunLoopMode is an immutable Foundation constant.
        let mode = unsafe { NSDefaultRunLoopMode };
        let event = app.nextEventMatchingMask_untilDate_inMode_dequeue(
            NSEventMask::Any,
            Some(&date),
            mode,
            true,
        );
        match event {
            Some(event) => app.sendEvent(&event),
            None => break,
        }
    }
}

fn now_ms_u64() -> u64 {
    now_millis().min(u64::MAX as u128) as u64
}

/// Return `true` when no dots remain.
fn run_loop(cfg: &mut Config, overlay: &mut Overlay) -> Result<bool, String> {
    let mut last_dots: Vec<OverlayDot> = Vec::new();
    let mut last_rect: Option<WindowRect> = None;
    let mut last_reload = std::time::Instant::now();
    loop {
        autoreleasepool(|_| pump_events(&overlay.app, 0.25));
        if last_reload.elapsed() >= std::time::Duration::from_secs(1) {
            last_reload = std::time::Instant::now();
            if let Ok(fresh) = Config::load() {
                if !fresh.overlay.enabled {
                    overlay.hide();
                    return Ok(true);
                }
                *cfg = fresh;
                last_rect = None;
            }
        }
        let mut dots = snapshot(&cfg.overlay, cfg.general.stale_after_secs, now_ms_u64());
        if dots.is_empty() {
            if overlay.visible {
                overlay.hide();
            }
            last_dots.clear();
            last_rect = None;
            // Give a concurrently-written event a moment to land before exiting.
            autoreleasepool(|_| pump_events(&overlay.app, 0.15));
            let recheck = snapshot(&cfg.overlay, cfg.general.stale_after_secs, now_ms_u64());
            if recheck.is_empty() {
                break;
            }
            dots = recheck;
        }
        let rect = primary_work_area(overlay.mtm)
            .and_then(|(work, _)| window_rect(work, dots.len(), &cfg.overlay, LOGICAL_DPI));
        if dots != last_dots || rect != last_rect {
            autoreleasepool(|_| overlay.update(&dots, &cfg.overlay))?;
            last_dots = dots;
            last_rect = rect;
        }
        overlay.reassert_topmost();
    }
    overlay.hide();
    Ok(true)
}

fn run_with_pool(quiet: bool) -> Result<i32, String> {
    let mut cfg = Config::load()?;
    if !cfg.overlay.enabled {
        if !quiet {
            println!("overlay is disabled in config ([overlay] enabled = false)");
        }
        return Ok(0);
    }
    let mtm = MainThreadMarker::new().ok_or("macOS overlay must run on the main thread")?;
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
        let mut overlay = Overlay::new(mtm)?;
        let empty = run_loop(&mut cfg, &mut overlay)?;
        drop(overlay);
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

pub fn run(quiet: bool) -> Result<i32, String> {
    autoreleasepool(|_| run_with_pool(quiet))
}
