use crate::platform::{
    extract_http_urls, open_file, reveal_task_in_folder, truncate_middle, FilterTab, UiSessionState,
};
use block2::RcBlock;
use boltdl_core::{
    format_bytes, format_eta, format_speed, reclaim_process_memory, theme_button_label, tr,
    DownloadManager, DownloadTask, EngineEvent, EngineSnapshot, Language, TaskId, TaskStatus,
    ThemeMode,
};
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSApplication, NSApplicationActivationPolicy, NSApplicationDelegate, NSBackingStoreType,
    NSBezierPath, NSBezelStyle, NSButton, NSColor, NSControlStateValueOff, NSControlStateValueOn,
    NSEvent, NSEventModifierFlags, NSFont, NSFontWeightMedium, NSFontWeightRegular,
    NSFontWeightSemibold, NSForegroundColorAttributeName, NSFontAttributeName, NSMenu, NSMenuItem,
    NSOpenPanel, NSPanel, NSPasteboard, NSPasteboardTypeString, NSScrollView, NSStatusBar,
    NSStatusItem, NSStringDrawing, NSTextField, NSVariableStatusItemLength, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindow, NSWindowDelegate, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSDictionary, NSNotification, NSObjectProtocol, NSString, NSTimer,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SIDEBAR_W: CGFloat = 204.0;
const TOOLBAR_H: CGFloat = 56.0;
const CARD_PAD_X: CGFloat = 18.0;
const CARD_GAP_Y: CGFloat = 10.0;
const CARD_H_ACTIVE: CGFloat = 106.0;
const CARD_H_COMPACT: CGFloat = 86.0;
const STATUS_UPDATE_MIN_INTERVAL: Duration = Duration::from_secs(1);

unsafe extern "C" {
    static _dispatch_main_q: core::ffi::c_void;
    fn dispatch_async_f(
        queue: *const core::ffi::c_void,
        context: *mut core::ffi::c_void,
        work: unsafe extern "C" fn(*mut core::ffi::c_void),
    );
}

/// Dispatches a `Send` closure onto the macOS main GCD queue inside an `autoreleasepool`.
fn dispatch_main_async<F: FnOnce() + Send + 'static>(f: F) {
    unsafe extern "C" fn trampoline<F: FnOnce()>(ctx: *mut core::ffi::c_void) {
        autoreleasepool(|_| {
            let boxed = unsafe { Box::from_raw(ctx as *mut F) };
            boxed();
        });
    }
    let ctx = Box::into_raw(Box::new(f)) as *mut core::ffi::c_void;
    unsafe {
        dispatch_async_f(
            core::ptr::addr_of!(_dispatch_main_q),
            ctx,
            trampoline::<F>,
        );
    }
}

/// Dispatches a main-thread-only closure to the next main RunLoop / main queue turn
/// inside an independent `autoreleasepool`.
fn dispatch_main_async_local<F: FnOnce() + 'static>(_mtm: MainThreadMarker, f: F) {
    unsafe extern "C" fn trampoline<F: FnOnce()>(ctx: *mut core::ffi::c_void) {
        autoreleasepool(|_| {
            let boxed = unsafe { Box::from_raw(ctx as *mut F) };
            boxed();
        });
    }
    let ctx = Box::into_raw(Box::new(f)) as *mut core::ffi::c_void;
    unsafe {
        dispatch_async_f(
            core::ptr::addr_of!(_dispatch_main_q),
            ctx,
            trampoline::<F>,
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CardAction {
    Pause(TaskId),
    Resume(TaskId),
    Cancel(TaskId),
    Delete(TaskId),
    Open(TaskId),
    Reveal(TaskId),
}

#[derive(Clone, Copy)]
struct HitButton {
    rect: CGRect,
    action: CardAction,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidebarAction {
    Tab(FilterTab),
    ToggleTheme,
    OpenSettings,
}

#[derive(Clone, Copy)]
struct SidebarHit {
    rect: CGRect,
    action: SidebarAction,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToolbarAction {
    NewDownload,
    PauseAll,
    ResumeAll,
    ClearDone,
}

#[derive(Clone, Copy)]
struct ToolbarHit {
    rect: CGRect,
    action: ToolbarAction,
}

struct SharedUi {
    manager: DownloadManager,
    version: Arc<AtomicU64>,
    session: RefCell<UiSessionState>,
    cached_snapshot: RefCell<Option<EngineSnapshot>>,
    foreground_active: Arc<AtomicBool>,
    status_timer_active: Arc<AtomicBool>,
    bg_wakeup_pending: Arc<AtomicBool>,
    app_alive: Arc<AtomicBool>,
}

impl SharedUi {
    fn new(manager: DownloadManager) -> Arc<Self> {
        let cfg = manager.config();
        Arc::new(Self {
            manager,
            version: Arc::new(AtomicU64::new(1)),
            session: RefCell::new(UiSessionState::from_config(&cfg)),
            cached_snapshot: RefCell::new(None),
            foreground_active: Arc::new(AtomicBool::new(false)),
            status_timer_active: Arc::new(AtomicBool::new(false)),
            bg_wakeup_pending: Arc::new(AtomicBool::new(false)),
            app_alive: Arc::new(AtomicBool::new(true)),
        })
    }

    fn refresh_snapshot_now(&self) {
        let snap = self.manager.snapshot();
        self.session.borrow_mut().sync_from_config(&snap.config);
        *self.cached_snapshot.borrow_mut() = Some(snap);
    }

    fn clear_cached_snapshot(&self) {
        *self.cached_snapshot.borrow_mut() = None;
    }

    fn bump(&self) {
        if self.foreground_active.load(Ordering::Acquire) {
            self.refresh_snapshot_now();
        } else {
            let cfg = self.manager.config();
            self.session.borrow_mut().sync_from_config(&cfg);
        }
        self.version.fetch_add(1, Ordering::Release);
    }

    fn refresh_if_needed(&self, last_seen: &Cell<u64>) -> bool {
        let cur = self.version.load(Ordering::Acquire);
        if cur != last_seen.get() {
            last_seen.set(cur);
            self.refresh_snapshot_now();
            true
        } else {
            false
        }
    }
}

// ---------- Helper drawing utilities ----------

fn ns_str(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

fn draw_text(text: &str, point: CGPoint, font: &NSFont, color: &NSColor) {
    let s = ns_str(text);
    unsafe {
        let keys = [NSFontAttributeName, NSForegroundColorAttributeName];
        let font_obj: &AnyObject = &*(font as *const NSFont as *const AnyObject);
        let color_obj: &AnyObject = &*(color as *const NSColor as *const AnyObject);
        let vals = [font_obj, color_obj];
        let attrs: Retained<NSDictionary<NSString, AnyObject>> =
            NSDictionary::from_slices(&keys, &vals);
        s.drawAtPoint_withAttributes(point, Some(&attrs));
    }
}

fn measure_text(text: &str, font: &NSFont) -> CGSize {
    let s = ns_str(text);
    unsafe {
        let keys = [NSFontAttributeName];
        let font_obj: &AnyObject = &*(font as *const NSFont as *const AnyObject);
        let vals = [font_obj];
        let attrs: Retained<NSDictionary<NSString, AnyObject>> =
            NSDictionary::from_slices(&keys, &vals);
        s.sizeWithAttributes(Some(&attrs))
    }
}

fn draw_rounded_rect(rect: CGRect, radius: CGFloat, fill: Option<&NSColor>, stroke: Option<&NSColor>) {
    let path = NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, radius, radius);
    if let Some(c) = fill {
        c.setFill();
        path.fill();
    }
    if let Some(c) = stroke {
        c.setStroke();
        path.setLineWidth(1.0);
        path.stroke();
    }
}

fn point_in_rect(p: CGPoint, r: CGRect) -> bool {
    p.x >= r.origin.x
        && p.x <= r.origin.x + r.size.width
        && p.y >= r.origin.y
        && p.y <= r.origin.y + r.size.height
}

fn accent_blue() -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(0.059, 0.435, 1.0, 1.0) // #0F6FFF
}

fn mach_cyan() -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(0.133, 0.780, 1.0, 1.0) // #22C7FF
}

/// Draws the official BoltDL Velocity Bolt geometric mark directly via CoreGraphics/AppKit paths.
fn draw_velocity_bolt(origin: CGPoint, size: CGFloat, mono_color: Option<&NSColor>) {
    let s = size / 256.0;
    let pt = |x: CGFloat, y: CGFloat| CGPoint::new(origin.x + x * s, origin.y + y * s);

    // Upper 60° Mach Cyan impulse streak
    let top = NSBezierPath::bezierPath();
    top.moveToPoint(pt(143.4, 20.0));
    top.lineToPoint(pt(195.4, 20.0));
    top.lineToPoint(pt(172.3, 60.0));
    top.lineToPoint(pt(120.3, 60.0));
    top.closePath();
    if let Some(c) = mono_color {
        c.setFill();
    } else {
        mach_cyan().setFill();
    }
    top.fill();

    // Lower Electric Blue kinetic bolt-arrow
    let body = NSBezierPath::bezierPath();
    body.moveToPoint(pt(109.9, 78.0));
    body.lineToPoint(pt(161.9, 78.0));
    body.lineToPoint(pt(138.8, 118.0));
    body.lineToPoint(pt(197.0, 118.0));
    body.lineToPoint(pt(127.0, 239.2));
    body.lineToPoint(pt(59.0, 171.2));
    body.lineToPoint(pt(105.0, 171.2));
    body.lineToPoint(pt(123.5, 139.2));
    body.lineToPoint(pt(74.5, 139.2));
    body.closePath();
    if let Some(c) = mono_color {
        c.setFill();
    } else {
        accent_blue().setFill();
    }
    body.fill();
}

fn apply_app_theme(mtm: MainThreadMarker, theme: ThemeMode) {
    let app = NSApplication::sharedApplication(mtm);
    let appearance = match theme {
        ThemeMode::System => None,
        ThemeMode::Light => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua }),
        ThemeMode::Dark => NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }),
    };
    app.setAppearance(appearance.as_deref());
}

fn is_effective_dark(mtm: MainThreadMarker) -> bool {
    let app = NSApplication::sharedApplication(mtm);
    let eff = app.effectiveAppearance();
    let names = unsafe { NSArray::from_slice(&[NSAppearanceNameAqua, NSAppearanceNameDarkAqua]) };
    eff.bestMatchFromAppearancesWithNames(&names)
        .map(|matched| matched.to_string().contains("Dark"))
        .unwrap_or(false)
}

fn badge_color(ext: &str) -> Retained<NSColor> {
    match ext {
        "ZIP" | "RAR" | "7Z" | "GZ" | "TAR" | "XZ" => {
            NSColor::colorWithSRGBRed_green_blue_alpha(0.88, 0.56, 0.14, 0.18)
        }
        "DMG" | "PKG" | "ISO" | "EXE" | "MSI" => {
            NSColor::colorWithSRGBRed_green_blue_alpha(0.16, 0.52, 0.96, 0.18)
        }
        "MP4" | "MKV" | "MOV" | "AVI" | "MP3" | "FLAC" => {
            NSColor::colorWithSRGBRed_green_blue_alpha(0.62, 0.34, 0.92, 0.18)
        }
        "PDF" | "DOC" | "DOCX" | "EPUB" => {
            NSColor::colorWithSRGBRed_green_blue_alpha(0.86, 0.28, 0.30, 0.18)
        }
        _ => NSColor::colorWithSRGBRed_green_blue_alpha(0.45, 0.50, 0.58, 0.16),
    }
}

fn badge_text_color(ext: &str) -> Retained<NSColor> {
    match ext {
        "ZIP" | "RAR" | "7Z" | "GZ" | "TAR" | "XZ" => NSColor::systemOrangeColor(),
        "DMG" | "PKG" | "ISO" | "EXE" | "MSI" => NSColor::systemBlueColor(),
        "MP4" | "MKV" | "MOV" | "AVI" | "MP3" | "FLAC" => NSColor::systemPurpleColor(),
        "PDF" | "DOC" | "DOCX" | "EPUB" => NSColor::systemRedColor(),
        _ => NSColor::secondaryLabelColor(),
    }
}

// ---------- Sidebar View ----------

struct SidebarIvars {
    shared: OnceCell<Arc<SharedUi>>,
    hits: RefCell<Vec<SidebarHit>>,
    on_settings: OnceCell<Box<dyn Fn()>>,
    on_refresh: OnceCell<Box<dyn Fn()>>,
}

impl Default for SidebarIvars {
    fn default() -> Self {
        Self {
            shared: OnceCell::new(),
            hits: RefCell::new(Vec::new()),
            on_settings: OnceCell::new(),
            on_refresh: OnceCell::new(),
        }
    }
}

define_class!(
    #[unsafe(super = NSView)]
    #[name = "BoltSidebarView"]
    #[thread_kind = MainThreadOnly]
    #[ivars = SidebarIvars]
    struct SidebarView;

    impl SidebarView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: CGRect) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let snap_guard = shared.cached_snapshot.borrow();
            let Some(snap) = snap_guard.as_ref() else {
                return;
            };
            let s = tr(snap.config.language);
            let (cur_tab, startup_ms) = {
                let sess = shared.session.borrow();
                (sess.filter, sess.startup_ms)
            };
            let bounds = self.bounds();
            let mut hits = Vec::new();

            // Brand header (below macOS traffic lights) with official Velocity Bolt vector mark
            draw_velocity_bolt(CGPoint::new(16.0, 41.0), 22.0, None);
            let brand_font = NSFont::systemFontOfSize_weight(17.0, unsafe { NSFontWeightSemibold });
            draw_text("BoltDL", CGPoint::new(43.0, 42.0), &brand_font, &NSColor::labelColor());

            let ver_font = NSFont::monospacedDigitSystemFontOfSize_weight(10.5, unsafe { NSFontWeightRegular });
            let ver_text = format!("v0.1 · {:.0}ms", startup_ms);
            draw_text(&ver_text, CGPoint::new(20.0, 66.0), &ver_font, &NSColor::tertiaryLabelColor());

            // Nav tabs
            let tabs = [
                (FilterTab::All, s.nav_all, snap.tasks.len()),
                (FilterTab::Active, s.nav_active, snap.active_count),
                (FilterTab::Completed, s.nav_completed, snap.completed_count),
            ];
            let nav_font = NSFont::systemFontOfSize_weight(13.5, unsafe { NSFontWeightMedium });
            let count_font = NSFont::monospacedDigitSystemFontOfSize_weight(11.5, unsafe { NSFontWeightMedium });

            let mut y = 104.0;
            for (tab, label, count) in tabs {
                let rect = CGRect::new(CGPoint::new(12.0, y), CGSize::new(bounds.size.width - 24.0, 34.0));
                let selected = tab == cur_tab;
                if selected {
                    let fill = NSColor::controlAccentColor().colorWithAlphaComponent(0.16);
                    draw_rounded_rect(rect, 8.0, Some(&fill), None);
                }
                let text_col = if selected {
                    NSColor::controlAccentColor()
                } else {
                    NSColor::labelColor()
                };
                draw_text(label, CGPoint::new(24.0, y + 8.0), &nav_font, &text_col);

                let count_str = count.to_string();
                let sz = measure_text(&count_str, &count_font);
                let sec_col = NSColor::secondaryLabelColor();
                draw_text(
                    &count_str,
                    CGPoint::new(bounds.size.width - 24.0 - sz.width, y + 9.5),
                    &count_font,
                    if selected { &text_col } else { &sec_col },
                );

                hits.push(SidebarHit {
                    rect,
                    action: SidebarAction::Tab(tab),
                });
                y += 40.0;
            }

            // Bottom footer: speed + theme toggle + settings
            let footer_top = (bounds.size.height - 116.0).max(y + 20.0);
            let sep = CGRect::new(CGPoint::new(16.0, footer_top), CGSize::new(bounds.size.width - 32.0, 1.0));
            draw_rounded_rect(sep, 0.0, Some(&NSColor::separatorColor()), None);

            let speed_font = NSFont::monospacedDigitSystemFontOfSize_weight(13.0, unsafe { NSFontWeightSemibold });
            let speed_str = format!("↓ {}", format_speed(snap.total_speed_bps));
            let speed_col = if snap.total_speed_bps > 0 {
                accent_blue()
            } else {
                NSColor::secondaryLabelColor()
            };
            draw_text(&speed_str, CGPoint::new(18.0, footer_top + 14.0), &speed_font, &speed_col);

            let mtm = MainThreadMarker::from(self);
            let pill_y = footer_top + 46.0;
            let pill_h = 28.0;
            let half_w = (bounds.size.width - 32.0) / 2.0 - 4.0;
            let pill_bg = NSColor::labelColor().colorWithAlphaComponent(0.06);
            let pill_border = NSColor::separatorColor();
            let btn_font = NSFont::systemFontOfSize_weight(12.0, unsafe { NSFontWeightMedium });

            // Theme toggle pill
            let theme_rect = CGRect::new(CGPoint::new(14.0, pill_y), CGSize::new(half_w, pill_h));
            draw_rounded_rect(theme_rect, 7.0, Some(&pill_bg), Some(&pill_border));
            let theme_label = theme_button_label(
                snap.config.theme,
                is_effective_dark(mtm),
                snap.config.language,
            );
            let tsz = measure_text(&theme_label, &btn_font);
            draw_text(
                &theme_label,
                CGPoint::new(
                    theme_rect.origin.x + (theme_rect.size.width - tsz.width) / 2.0,
                    pill_y + 6.0,
                ),
                &btn_font,
                &NSColor::labelColor(),
            );
            hits.push(SidebarHit {
                rect: theme_rect,
                action: SidebarAction::ToggleTheme,
            });

            // Settings pill
            let set_rect = CGRect::new(
                CGPoint::new(14.0 + half_w + 8.0, pill_y),
                CGSize::new(half_w, pill_h),
            );
            draw_rounded_rect(set_rect, 7.0, Some(&pill_bg), Some(&pill_border));
            let set_label = format!("⚙ {}", s.btn_settings);
            let ssz = measure_text(&set_label, &btn_font);
            draw_text(
                &set_label,
                CGPoint::new(
                    set_rect.origin.x + (set_rect.size.width - ssz.width) / 2.0,
                    pill_y + 6.0,
                ),
                &btn_font,
                &NSColor::labelColor(),
            );
            hits.push(SidebarHit {
                rect: set_rect,
                action: SidebarAction::OpenSettings,
            });

            // Subtle right edge hairline
            let right_edge = CGRect::new(CGPoint::new(bounds.size.width - 1.0, 0.0), CGSize::new(1.0, bounds.size.height));
            draw_rounded_rect(right_edge, 0.0, Some(&NSColor::separatorColor()), None);

            *self.ivars().hits.borrow_mut() = hits;
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let loc = self.convertPoint_fromView(event.locationInWindow(), None);
            let clicked = self
                .ivars()
                .hits
                .borrow()
                .iter()
                .find(|h| point_in_rect(loc, h.rect))
                .map(|h| h.action);

            if let Some(action) = clicked {
                if let Some(shared) = self.ivars().shared.get() {
                    match action {
                        SidebarAction::Tab(tab) => {
                            {
                                let mut sess = shared.session.borrow_mut();
                                sess.filter = tab;
                                sess.scroll_y = 0.0;
                            }
                            shared.bump();
                            if let Some(cb) = self.ivars().on_refresh.get() {
                                cb();
                            }
                        }
                        SidebarAction::ToggleTheme => {
                            let mtm = MainThreadMarker::from(self);
                            let next = shared.manager.toggle_theme(is_effective_dark(mtm));
                            apply_app_theme(mtm, next);
                            shared.bump();
                            if let Some(cb) = self.ivars().on_refresh.get() {
                                cb();
                            }
                        }
                        SidebarAction::OpenSettings => {
                            if let Some(cb) = self.ivars().on_settings.get() {
                                cb();
                            }
                        }
                    }
                }
            }
        }
    }
);

impl SidebarView {
    fn new(
        mtm: MainThreadMarker,
        frame: CGRect,
        shared: Arc<SharedUi>,
        on_settings: Box<dyn Fn()>,
        on_refresh: Box<dyn Fn()>,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(SidebarIvars::default());
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let _ = view.ivars().shared.set(shared);
        let _ = view.ivars().on_settings.set(on_settings);
        let _ = view.ivars().on_refresh.set(on_refresh);
        view
    }
}

// ---------- Top Toolbar View ----------

struct ToolbarIvars {
    shared: OnceCell<Arc<SharedUi>>,
    hits: RefCell<Vec<ToolbarHit>>,
    on_new_download: OnceCell<Box<dyn Fn()>>,
    on_refresh: OnceCell<Box<dyn Fn()>>,
}

impl Default for ToolbarIvars {
    fn default() -> Self {
        Self {
            shared: OnceCell::new(),
            hits: RefCell::new(Vec::new()),
            on_new_download: OnceCell::new(),
            on_refresh: OnceCell::new(),
        }
    }
}

define_class!(
    #[unsafe(super = NSView)]
    #[name = "BoltToolbarView"]
    #[thread_kind = MainThreadOnly]
    #[ivars = ToolbarIvars]
    struct ToolbarView;

    impl ToolbarView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: CGRect) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let snap_guard = shared.cached_snapshot.borrow();
            let Some(snap) = snap_guard.as_ref() else {
                return;
            };
            let s = tr(snap.config.language);
            let bounds = self.bounds();

            NSColor::windowBackgroundColor().setFill();
            NSBezierPath::fillRect(bounds);

            let mut hits = Vec::new();
            let btn_font = NSFont::systemFontOfSize_weight(12.5, unsafe { NSFontWeightMedium });
            let btn_h = 30.0;
            let btn_y = (bounds.size.height - btn_h) / 2.0 + 2.0;

            // Primary "+ New Download" button
            let new_label = format!("+ {}", s.btn_new_download);
            let nsz = measure_text(&new_label, &btn_font);
            let new_rect = CGRect::new(CGPoint::new(18.0, btn_y), CGSize::new(nsz.width + 26.0, btn_h));
            draw_rounded_rect(new_rect, 8.0, Some(&accent_blue()), None);
            draw_text(
                &new_label,
                CGPoint::new(new_rect.origin.x + 13.0, btn_y + 6.5),
                &btn_font,
                &NSColor::whiteColor(),
            );
            hits.push(ToolbarHit {
                rect: new_rect,
                action: ToolbarAction::NewDownload,
            });

            // Secondary action pills
            let mut x = new_rect.origin.x + new_rect.size.width + 10.0;
            let secondary_bg = NSColor::labelColor().colorWithAlphaComponent(0.055);
            let secondary_border = NSColor::separatorColor();
            for (label, action) in [
                (s.btn_pause_all, ToolbarAction::PauseAll),
                (s.btn_resume_all, ToolbarAction::ResumeAll),
                (s.btn_clear_done, ToolbarAction::ClearDone),
            ] {
                let sz = measure_text(label, &btn_font);
                let rect = CGRect::new(CGPoint::new(x, btn_y), CGSize::new(sz.width + 22.0, btn_h));
                draw_rounded_rect(rect, 8.0, Some(&secondary_bg), Some(&secondary_border));
                draw_text(
                    label,
                    CGPoint::new(rect.origin.x + 11.0, btn_y + 6.5),
                    &btn_font,
                    &NSColor::labelColor(),
                );
                hits.push(ToolbarHit { rect, action });
                x += rect.size.width + 8.0;
            }

            // Bottom hairline divider
            let line = CGRect::new(CGPoint::new(0.0, bounds.size.height - 1.0), CGSize::new(bounds.size.width, 1.0));
            draw_rounded_rect(line, 0.0, Some(&NSColor::separatorColor()), None);

            *self.ivars().hits.borrow_mut() = hits;
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let loc = self.convertPoint_fromView(event.locationInWindow(), None);
            let clicked = self
                .ivars()
                .hits
                .borrow()
                .iter()
                .find(|h| point_in_rect(loc, h.rect))
                .map(|h| h.action);

            if let Some(action) = clicked {
                if let Some(shared) = self.ivars().shared.get() {
                    match action {
                        ToolbarAction::NewDownload => {
                            if let Some(cb) = self.ivars().on_new_download.get() {
                                cb();
                            }
                        }
                        ToolbarAction::PauseAll => {
                            shared.manager.pause_all();
                            shared.bump();
                            if let Some(cb) = self.ivars().on_refresh.get() {
                                cb();
                            }
                        }
                        ToolbarAction::ResumeAll => {
                            shared.manager.resume_all();
                            shared.bump();
                            if let Some(cb) = self.ivars().on_refresh.get() {
                                cb();
                            }
                        }
                        ToolbarAction::ClearDone => {
                            shared.manager.clear_completed();
                            shared.bump();
                            if let Some(cb) = self.ivars().on_refresh.get() {
                                cb();
                            }
                        }
                    }
                }
            }
        }
    }
);

impl ToolbarView {
    fn new(
        mtm: MainThreadMarker,
        frame: CGRect,
        shared: Arc<SharedUi>,
        on_new_download: Box<dyn Fn()>,
        on_refresh: Box<dyn Fn()>,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ToolbarIvars::default());
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let _ = view.ivars().shared.set(shared);
        let _ = view.ivars().on_new_download.set(on_new_download);
        let _ = view.ivars().on_refresh.set(on_refresh);
        view
    }
}

// ---------- Task List Canvas View (crisp Retina cards + live segment bars) ----------

struct TaskListIvars {
    shared: OnceCell<Arc<SharedUi>>,
    hits: RefCell<Vec<HitButton>>,
    on_refresh: OnceCell<Box<dyn Fn()>>,
}

impl Default for TaskListIvars {
    fn default() -> Self {
        Self {
            shared: OnceCell::new(),
            hits: RefCell::new(Vec::new()),
            on_refresh: OnceCell::new(),
        }
    }
}

define_class!(
    #[unsafe(super = NSView)]
    #[name = "BoltTaskListView"]
    #[thread_kind = MainThreadOnly]
    #[ivars = TaskListIvars]
    struct TaskListView;

    impl TaskListView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: CGRect) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let snap_guard = shared.cached_snapshot.borrow();
            let Some(snap) = snap_guard.as_ref() else {
                return;
            };
            let lang = snap.config.language;
            let s = tr(lang);
            let filter = shared.session.borrow().filter;
            let bounds = self.bounds();

            NSColor::windowBackgroundColor().setFill();
            NSBezierPath::fillRect(bounds);

            let tasks: Vec<&DownloadTask> = snap.tasks.iter().filter(|t| filter.matches(t)).collect();
            let mut hits = Vec::new();

            if tasks.is_empty() {
                let title_font = NSFont::systemFontOfSize_weight(15.0, unsafe { NSFontWeightSemibold });
                let sub_font = NSFont::systemFontOfSize_weight(12.5, unsafe { NSFontWeightRegular });

                let cy = (bounds.size.height * 0.38).max(110.0);
                draw_velocity_bolt(
                    CGPoint::new((bounds.size.width - 44.0) / 2.0, cy - 48.0),
                    44.0,
                    None,
                );
                let tsz = measure_text(s.empty_title, &title_font);
                draw_text(
                    s.empty_title,
                    CGPoint::new((bounds.size.width - tsz.width) / 2.0, cy + 8.0),
                    &title_font,
                    &NSColor::labelColor(),
                );
                let ssz = measure_text(s.empty_subtitle_mac, &sub_font);
                draw_text(
                    s.empty_subtitle_mac,
                    CGPoint::new((bounds.size.width - ssz.width) / 2.0, cy + 34.0),
                    &sub_font,
                    &NSColor::secondaryLabelColor(),
                );
                *self.ivars().hits.borrow_mut() = hits;
                return;
            }

            let name_font = NSFont::systemFontOfSize_weight(13.5, unsafe { NSFontWeightMedium });
            let meta_font = NSFont::monospacedDigitSystemFontOfSize_weight(11.5, unsafe { NSFontWeightRegular });
            let speed_font = NSFont::monospacedDigitSystemFontOfSize_weight(12.5, unsafe { NSFontWeightSemibold });
            let badge_font = NSFont::systemFontOfSize_weight(10.0, unsafe { NSFontWeightSemibold });
            let action_font = NSFont::systemFontOfSize_weight(11.5, unsafe { NSFontWeightMedium });

            let card_bg = NSColor::controlBackgroundColor();
            let card_border = NSColor::separatorColor();
            let track_bg = NSColor::labelColor().colorWithAlphaComponent(0.08);
            let card_w = (bounds.size.width - CARD_PAD_X * 2.0).max(320.0);

            let mut y = 16.0;
            for task in tasks {
                let show_segments = task.segments.len() > 1
                    && matches!(task.status, TaskStatus::Downloading | TaskStatus::Paused);
                let card_h = if show_segments {
                    CARD_H_ACTIVE
                } else {
                    CARD_H_COMPACT
                };
                let card_rect = CGRect::new(CGPoint::new(CARD_PAD_X, y), CGSize::new(card_w, card_h));
                draw_rounded_rect(card_rect, 11.0, Some(&card_bg), Some(&card_border));

                // Left file-type badge
                let ext = task.extension_badge();
                let b_rect = CGRect::new(CGPoint::new(CARD_PAD_X + 14.0, y + 16.0), CGSize::new(40.0, 40.0));
                draw_rounded_rect(b_rect, 9.0, Some(&badge_color(&ext)), None);
                let bsz = measure_text(&ext, &badge_font);
                draw_text(
                    &ext,
                    CGPoint::new(
                        b_rect.origin.x + (b_rect.size.width - bsz.width) / 2.0,
                        b_rect.origin.y + (b_rect.size.height - bsz.height) / 2.0,
                    ),
                    &badge_font,
                    &badge_text_color(&ext),
                );

                let content_x = CARD_PAD_X + 66.0;
                let content_right = CARD_PAD_X + card_w - 16.0;
                let content_w = (content_right - content_x).max(160.0);

                // Right-aligned speed or status
                let (right_text, right_col) = match &task.status {
                    TaskStatus::Downloading => (format_speed(task.speed_bps), accent_blue()),
                    TaskStatus::Probing => (s.status_probing.to_string(), accent_blue()),
                    TaskStatus::Queued => (s.status_queued.to_string(), NSColor::secondaryLabelColor()),
                    TaskStatus::Paused => (s.status_paused.to_string(), NSColor::systemOrangeColor()),
                    TaskStatus::Completed => (s.status_completed.to_string(), NSColor::systemGreenColor()),
                    TaskStatus::Failed(_) => (s.status_failed.to_string(), NSColor::systemRedColor()),
                    TaskStatus::Canceled => (s.status_canceled.to_string(), NSColor::secondaryLabelColor()),
                };
                let rsz = measure_text(&right_text, &speed_font);
                draw_text(
                    &right_text,
                    CGPoint::new(content_right - rsz.width, y + 14.0),
                    &speed_font,
                    &right_col,
                );

                // Filename (middle truncated so it never overlaps speed)
                let max_chars = ((content_w - rsz.width - 16.0) / 7.5).max(16.0) as usize;
                let display_name = truncate_middle(&task.filename, max_chars);
                draw_text(&display_name, CGPoint::new(content_x, y + 14.0), &name_font, &NSColor::labelColor());

                // Main smooth progress bar
                let bar_y = y + 39.0;
                let bar_h = 5.5;
                let track_rect = CGRect::new(CGPoint::new(content_x, bar_y), CGSize::new(content_w, bar_h));
                draw_rounded_rect(track_rect, 2.75, Some(&track_bg), None);

                let ratio = task.progress_ratio();
                let fill_w = (content_w * ratio).max(if ratio > 0.0 { 4.0 } else { 0.0 });
                if fill_w > 0.0 {
                    let fill_col = match task.status {
                        TaskStatus::Completed => NSColor::systemGreenColor(),
                        TaskStatus::Paused => NSColor::systemOrangeColor(),
                        TaskStatus::Failed(_) => NSColor::systemRedColor(),
                        _ => accent_blue(),
                    };
                    let fill_rect = CGRect::new(CGPoint::new(content_x, bar_y), CGSize::new(fill_w, bar_h));
                    draw_rounded_rect(fill_rect, 2.75, Some(&fill_col), None);
                }

                // Live multi-segment dynamic work-stealing visualizer!
                if show_segments {
                    if let Some(total) = task.total_size.filter(|&v| v > 0) {
                        let seg_y = bar_y + 10.0;
                        let seg_h = 4.0;
                        let seg_bg = CGRect::new(CGPoint::new(content_x, seg_y), CGSize::new(content_w, seg_h));
                        draw_rounded_rect(seg_bg, 2.0, Some(&track_bg), None);

                        let active_col = NSColor::colorWithSRGBRed_green_blue_alpha(0.16, 0.72, 0.98, 0.95);
                        let done_col = NSColor::colorWithSRGBRed_green_blue_alpha(0.10, 0.50, 0.96, 0.65);

                        for seg in &task.segments {
                            if seg.downloaded == 0 {
                                continue;
                            }
                            let sx = content_x + (seg.start as f64 / total as f64) * content_w;
                            let sw = ((seg.downloaded as f64 / total as f64) * content_w).max(1.5);
                            let col = if seg.active { &active_col } else { &done_col };
                            let sr = CGRect::new(CGPoint::new(sx, seg_y), CGSize::new(sw.min(content_right - sx), seg_h));
                            draw_rounded_rect(sr, 1.5, Some(col), None);
                        }
                    }
                }

                // Bottom row: metadata + inline action pills
                let meta_y = if show_segments { y + 66.0 } else { y + 54.0 };
                let meta_str = match &task.status {
                    TaskStatus::Failed(err) => truncate_middle(err, 52),
                    TaskStatus::Completed => {
                        format!(
                            "{} · 100%",
                            format_bytes(task.total_size.unwrap_or(task.downloaded_bytes))
                        )
                    }
                    _ => {
                        let total_s = task
                            .total_size
                            .map(format_bytes)
                            .unwrap_or_else(|| s.unit_unknown_size.to_string());
                        let pct = task.progress_ratio() * 100.0;
                        let threads = task.active_workers.max(if task.status.is_active() { 1 } else { 0 });
                        if threads > 0 {
                            format!(
                                "{} / {} · {:.1}% · {} {} · {} {}",
                                format_bytes(task.downloaded_bytes),
                                total_s,
                                pct,
                                s.unit_eta_prefix,
                                format_eta(task.eta_secs, lang),
                                threads,
                                s.unit_threads
                            )
                        } else {
                            format!(
                                "{} / {} · {:.1}%",
                                format_bytes(task.downloaded_bytes),
                                total_s,
                                pct
                            )
                        }
                    }
                };
                // Right-aligned inline action pills
                let actions: Vec<(&str, CardAction)> = match task.status {
                    TaskStatus::Downloading | TaskStatus::Probing | TaskStatus::Queued => vec![
                        (s.btn_cancel, CardAction::Cancel(task.id)),
                        (s.btn_reveal, CardAction::Reveal(task.id)),
                        (s.btn_pause, CardAction::Pause(task.id)),
                    ],
                    TaskStatus::Paused => vec![
                        (s.btn_delete, CardAction::Delete(task.id)),
                        (s.btn_reveal, CardAction::Reveal(task.id)),
                        (s.btn_resume, CardAction::Resume(task.id)),
                    ],
                    TaskStatus::Failed(_) => vec![
                        (s.btn_delete, CardAction::Delete(task.id)),
                        (s.btn_reveal, CardAction::Reveal(task.id)),
                        (s.btn_retry, CardAction::Resume(task.id)),
                    ],
                    TaskStatus::Canceled => vec![
                        (s.btn_delete, CardAction::Delete(task.id)),
                        (s.btn_retry, CardAction::Resume(task.id)),
                    ],
                    TaskStatus::Completed => vec![
                        (s.btn_delete, CardAction::Delete(task.id)),
                        (s.btn_reveal, CardAction::Reveal(task.id)),
                        (s.btn_open, CardAction::Open(task.id)),
                    ],
                };

                let pill_bg = NSColor::labelColor().colorWithAlphaComponent(0.06);
                let mut rx_cursor = content_right;
                for (label, act) in actions {
                    let sz = measure_text(label, &action_font);
                    let pw = sz.width + 18.0;
                    let ph = 22.0;
                    rx_cursor -= pw;
                    let prect = CGRect::new(CGPoint::new(rx_cursor, meta_y), CGSize::new(pw, ph));
                    draw_rounded_rect(prect, 6.0, Some(&pill_bg), Some(&card_border));
                    draw_text(
                        label,
                        CGPoint::new(prect.origin.x + 9.0, prect.origin.y + 3.5),
                        &action_font,
                        &NSColor::labelColor(),
                    );
                    hits.push(HitButton { rect: prect, action: act });
                    rx_cursor -= 6.0;
                }

                let meta_avail_w = (rx_cursor - content_x - 6.0).max(80.0);
                let display_meta = if measure_text(&meta_str, &meta_font).width > meta_avail_w {
                    let max_meta_chars = (meta_avail_w / 6.8).max(12.0) as usize;
                    truncate_middle(&meta_str, max_meta_chars)
                } else {
                    meta_str
                };
                draw_text(
                    &display_meta,
                    CGPoint::new(content_x, meta_y + 3.0),
                    &meta_font,
                    &NSColor::secondaryLabelColor(),
                );

                y += card_h + CARD_GAP_Y;
            }

            *self.ivars().hits.borrow_mut() = hits;
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let loc = self.convertPoint_fromView(event.locationInWindow(), None);
            let clicked = self
                .ivars()
                .hits
                .borrow()
                .iter()
                .find(|h| point_in_rect(loc, h.rect))
                .map(|h| h.action);

            if let Some(action) = clicked {
                if let Some(shared) = self.ivars().shared.get() {
                    match action {
                        CardAction::Pause(id) => {
                            let _ = shared.manager.pause(id);
                        }
                        CardAction::Resume(id) => {
                            let _ = shared.manager.resume(id);
                        }
                        CardAction::Cancel(id) => {
                            let _ = shared.manager.cancel(id);
                        }
                        CardAction::Delete(id) => {
                            let _ = shared.manager.remove(id, false);
                        }
                        CardAction::Open(id) => {
                            if let Some(t) = shared.manager.get_task(id) {
                                open_file(&t.final_path);
                            }
                        }
                        CardAction::Reveal(id) => {
                            if let Some(t) = shared.manager.get_task(id) {
                                reveal_task_in_folder(&t);
                            }
                        }
                    }
                    shared.bump();
                    if let Some(cb) = self.ivars().on_refresh.get() {
                        cb();
                    }
                }
            }
        }
    }
);

impl TaskListView {
    fn new(
        mtm: MainThreadMarker,
        frame: CGRect,
        shared: Arc<SharedUi>,
        on_refresh: Box<dyn Fn()>,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(TaskListIvars::default());
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let _ = view.ivars().shared.set(shared);
        let _ = view.ivars().on_refresh.set(on_refresh);
        view
    }

    fn desired_height(&self, min_h: CGFloat) -> CGFloat {
        let Some(shared) = self.ivars().shared.get() else {
            return min_h;
        };
        let snap_guard = shared.cached_snapshot.borrow();
        let Some(snap) = snap_guard.as_ref() else {
            return min_h;
        };
        let filter = shared.session.borrow().filter;
        let mut h: CGFloat = 32.0;
        for t in snap.tasks.iter().filter(|t| filter.matches(t)) {
            let show_seg = t.segments.len() > 1
                && matches!(t.status, TaskStatus::Downloading | TaskStatus::Paused);
            h += if show_seg { CARD_H_ACTIVE } else { CARD_H_COMPACT } + CARD_GAP_Y;
        }
        h.max(min_h)
    }
}

// ---------- Root App Controller / Delegate ----------

struct MainWindowViews {
    sidebar_effect: Retained<NSVisualEffectView>,
    sidebar: Retained<SidebarView>,
    toolbar: Retained<ToolbarView>,
    scroll: Retained<NSScrollView>,
    task_list: Retained<TaskListView>,
}

impl MainWindowViews {
    fn detach_and_clear(self) {
        self.sidebar.ivars().hits.borrow_mut().clear();
        self.sidebar.ivars().hits.borrow_mut().shrink_to_fit();
        self.toolbar.ivars().hits.borrow_mut().clear();
        self.toolbar.ivars().hits.borrow_mut().shrink_to_fit();
        self.task_list.ivars().hits.borrow_mut().clear();
        self.task_list.ivars().hits.borrow_mut().shrink_to_fit();

        self.scroll.setDocumentView(None);
        self.sidebar.removeFromSuperview();
        self.sidebar_effect.removeFromSuperview();
        self.toolbar.removeFromSuperview();
        self.scroll.removeFromSuperview();
        drop(self);
    }
}

struct MainWindowShell {
    window: Retained<NSWindow>,
    views: Option<MainWindowViews>,
    is_miniaturized: bool,
}

struct AppDelegateIvars {
    shared: OnceCell<Arc<SharedUi>>,
    start_instant: Cell<Option<Instant>>,
    last_seen_ver: Cell<u64>,
    window_generation: Cell<u64>,
    main_window: RefCell<Option<MainWindowShell>>,
    status_item: OnceCell<Retained<NSStatusItem>>,
    last_status_title: RefCell<String>,
    last_status_update: Cell<Option<Instant>>,
    ui_timer: RefCell<Option<Retained<NSTimer>>>,
    status_timer: RefCell<Option<Retained<NSTimer>>>,
    // Active modal panels & fields
    add_panel: RefCell<Option<AddModalHandles>>,
    settings_panel: RefCell<Option<SettingsModalHandles>>,
}

struct AddModalHandles {
    panel: Retained<NSPanel>,
    url_field: Retained<NSTextField>,
    dir_field: Retained<NSTextField>,
    name_field: Retained<NSTextField>,
    threads_field: Retained<NSTextField>,
}

struct SettingsModalHandles {
    panel: Retained<NSPanel>,
    dir_field: Retained<NSTextField>,
    threads_field: Retained<NSTextField>,
    concurrent_field: Retained<NSTextField>,
    speed_field: Retained<NSTextField>,
    proxy_field: Retained<NSTextField>,
    theme_system_btn: Retained<NSButton>,
    theme_light_btn: Retained<NSButton>,
    theme_dark_btn: Retained<NSButton>,
    lang_zh_btn: Retained<NSButton>,
    lang_en_btn: Retained<NSButton>,
}

impl Default for AppDelegateIvars {
    fn default() -> Self {
        Self {
            shared: OnceCell::new(),
            start_instant: Cell::new(None),
            last_seen_ver: Cell::new(0),
            window_generation: Cell::new(0),
            main_window: RefCell::new(None),
            status_item: OnceCell::new(),
            last_status_title: RefCell::new("⚡".to_string()),
            last_status_update: Cell::new(None),
            ui_timer: RefCell::new(None),
            status_timer: RefCell::new(None),
            add_panel: RefCell::new(None),
            settings_panel: RefCell::new(None),
        }
    }
}

define_class!(
    #[unsafe(super = NSObject)]
    #[name = "BoltAppDelegate"]
    #[thread_kind = MainThreadOnly]
    #[ivars = AppDelegateIvars]
    struct AppDelegate;

    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            let mtm = MainThreadMarker::from(self);
            if let Some(shared) = self.ivars().shared.get() {
                apply_app_theme(mtm, shared.manager.config().theme);
            }
            self.setup_menus(mtm);
            self.setup_status_item(mtm);
            self.ensure_main_window_visible(mtm);

            if let (Some(t0), Some(shared)) =
                (self.ivars().start_instant.get(), self.ivars().shared.get())
            {
                shared.session.borrow_mut().startup_ms = t0.elapsed().as_secs_f64() * 1000.0;
                shared.bump();
            }
            self.redraw_all();
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _sender: &NSApplication, has_visible: bool) -> bool {
            if !has_visible {
                let mtm = MainThreadMarker::from(self);
                self.ensure_main_window_visible(mtm);
            }
            true
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            self.stop_ui_timer();
            self.stop_status_timer();
            if let Some(shared) = self.ivars().shared.get() {
                shared.app_alive.store(false, Ordering::Release);
                shared.manager.shutdown();
            }
        }
    }

    unsafe impl NSWindowDelegate for AppDelegate {
        #[unsafe(method(windowDidResize:))]
        fn window_did_resize(&self, notification: &NSNotification) {
            if self.notification_is_main_window(notification) {
                self.layout_views();
            }
        }

        #[unsafe(method(windowDidMiniaturize:))]
        fn window_did_miniaturize(&self, notification: &NSNotification) {
            if !self.notification_is_main_window(notification) {
                return;
            }
            let mtm = MainThreadMarker::from(self);
            self.unload_main_window_for_miniaturize(mtm);
        }

        #[unsafe(method(windowDidDeminiaturize:))]
        fn window_did_deminiaturize(&self, notification: &NSNotification) {
            if !self.notification_is_main_window(notification) {
                return;
            }
            let mtm = MainThreadMarker::from(self);
            self.restore_main_window_after_deminiaturize(mtm);
        }

        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, sender: &NSWindow) -> bool {
            let mtm = MainThreadMarker::from(self);
            let sender_ptr = sender as *const NSWindow as usize;

            let is_add = self
                .ivars()
                .add_panel
                .borrow()
                .as_ref()
                .is_some_and(|h| (&*h.panel as *const NSPanel as usize) == sender_ptr);
            let is_settings = self
                .ivars()
                .settings_panel
                .borrow()
                .as_ref()
                .is_some_and(|h| (&*h.panel as *const NSPanel as usize) == sender_ptr);
            let is_main = self
                .ivars()
                .main_window
                .borrow()
                .as_ref()
                .is_some_and(|shell| (&*shell.window as *const NSWindow as usize) == sender_ptr);

            if is_add {
                self.dismiss_add_modal(mtm);
                false
            } else if is_settings {
                self.dismiss_settings_modal(mtm);
                false
            } else if is_main {
                // Save frame + scroll offset, hide immediately, stop foreground UI timer,
                // and asynchronously tear down NSWindow on the next RunLoop/main-queue turn.
                self.capture_main_window_session_state();
                sender.orderOut(None);
                self.stop_ui_timer();
                if let Some(shared) = self.ivars().shared.get() {
                    shared.foreground_active.store(false, Ordering::Release);
                }

                let expected_gen = self.ivars().window_generation.get();
                let self_ptr = self as *const Self as usize;
                dispatch_main_async_local(mtm, move || unsafe {
                    let del = &*(self_ptr as *const AppDelegate);
                    if del.ivars().window_generation.get() != expected_gen {
                        return;
                    }
                    let mtm = MainThreadMarker::from(del);
                    del.teardown_main_window_now(mtm);
                });
                false
            } else {
                true
            }
        }
    }

    impl AppDelegate {
        #[unsafe(method(onNewDownload:))]
        fn on_new_download(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            self.open_add_modal(mtm, None);
        }

        #[unsafe(method(paste:))]
        fn on_paste(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            self.trigger_quick_paste(mtm);
        }

        #[unsafe(method(onQuickPaste:))]
        fn on_quick_paste(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            self.trigger_quick_paste(mtm);
        }

        #[unsafe(method(onOpenSettings:))]
        fn on_open_settings(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            self.open_settings_modal(mtm);
        }

        #[unsafe(method(onToggleLanguage:))]
        fn on_toggle_language(&self, _sender: Option<&AnyObject>) {
            if let Some(shared) = self.ivars().shared.get() {
                shared.manager.toggle_language();
                shared.bump();
                self.redraw_all();
            }
        }

        #[unsafe(method(onToggleTheme:))]
        fn on_toggle_theme(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            if let Some(shared) = self.ivars().shared.get() {
                let next = shared.manager.toggle_theme(is_effective_dark(mtm));
                apply_app_theme(mtm, next);
                shared.bump();
                self.redraw_all();
            }
        }

        #[unsafe(method(onShowWindow:))]
        fn on_show_window(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            self.ensure_main_window_visible(mtm);
        }

        #[unsafe(method(onPauseAll:))]
        fn on_pause_all(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            if let Some(shared) = self.ivars().shared.get() {
                shared.manager.pause_all();
                shared.bump();
                self.redraw_all();
                self.sync_timers(mtm);
            }
        }

        #[unsafe(method(onAddBrowseDir:))]
        fn on_add_browse_dir(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            if let Some(dir) = pick_directory(mtm) {
                if let Some(h) = self.ivars().add_panel.borrow().as_ref() {
                    h.dir_field.setStringValue(&ns_str(&dir.to_string_lossy()));
                }
            }
        }

        #[unsafe(method(onAddConfirm:))]
        fn on_add_confirm(&self, _sender: Option<&AnyObject>) {
            let maybe_data = self.ivars().add_panel.borrow().as_ref().map(|h| {
                let url = h.url_field.stringValue().to_string();
                let dir = h.dir_field.stringValue().to_string();
                let name = h.name_field.stringValue().to_string();
                let threads = h.threads_field.stringValue().to_string().trim().parse::<usize>().ok();
                (url, dir, name, threads)
            });

            if let (Some((url, dir, name, threads)), Some(shared)) =
                (maybe_data, self.ivars().shared.get())
            {
                let save_dir = if dir.trim().is_empty() {
                    None
                } else {
                    Some(PathBuf::from(dir.trim()))
                };
                let custom_name = if name.trim().is_empty() {
                    None
                } else {
                    Some(name.trim().to_string())
                };
                let results = shared.manager.add_batch_urls(&url, save_dir, custom_name, threads);
                if results.iter().any(|r| r.is_ok()) {
                    let mtm = MainThreadMarker::from(self);
                    self.dismiss_add_modal(mtm);
                    shared.bump();
                    self.redraw_all();
                    self.sync_timers(mtm);
                }
            }
        }

        #[unsafe(method(onAddCancel:))]
        fn on_add_cancel(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            self.dismiss_add_modal(mtm);
        }

        #[unsafe(method(onSettingsBrowseDir:))]
        fn on_settings_browse_dir(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            if let Some(dir) = pick_directory(mtm) {
                if let Some(h) = self.ivars().settings_panel.borrow().as_ref() {
                    h.dir_field.setStringValue(&ns_str(&dir.to_string_lossy()));
                }
            }
        }

        #[unsafe(method(onSettingsThemeSystem:))]
        fn on_settings_theme_system(&self, _sender: Option<&AnyObject>) {
            if let Some(h) = self.ivars().settings_panel.borrow().as_ref() {
                h.theme_system_btn.setState(NSControlStateValueOn);
                h.theme_light_btn.setState(NSControlStateValueOff);
                h.theme_dark_btn.setState(NSControlStateValueOff);
            }
        }

        #[unsafe(method(onSettingsThemeLight:))]
        fn on_settings_theme_light(&self, _sender: Option<&AnyObject>) {
            if let Some(h) = self.ivars().settings_panel.borrow().as_ref() {
                h.theme_system_btn.setState(NSControlStateValueOff);
                h.theme_light_btn.setState(NSControlStateValueOn);
                h.theme_dark_btn.setState(NSControlStateValueOff);
            }
        }

        #[unsafe(method(onSettingsThemeDark:))]
        fn on_settings_theme_dark(&self, _sender: Option<&AnyObject>) {
            if let Some(h) = self.ivars().settings_panel.borrow().as_ref() {
                h.theme_system_btn.setState(NSControlStateValueOff);
                h.theme_light_btn.setState(NSControlStateValueOff);
                h.theme_dark_btn.setState(NSControlStateValueOn);
            }
        }

        #[unsafe(method(onSettingsLangZh:))]
        fn on_settings_lang_zh(&self, _sender: Option<&AnyObject>) {
            if let Some(h) = self.ivars().settings_panel.borrow().as_ref() {
                h.lang_zh_btn.setState(NSControlStateValueOn);
                h.lang_en_btn.setState(NSControlStateValueOff);
            }
        }

        #[unsafe(method(onSettingsLangEn:))]
        fn on_settings_lang_en(&self, _sender: Option<&AnyObject>) {
            if let Some(h) = self.ivars().settings_panel.borrow().as_ref() {
                h.lang_zh_btn.setState(NSControlStateValueOff);
                h.lang_en_btn.setState(NSControlStateValueOn);
            }
        }

        #[unsafe(method(onSettingsSave:))]
        fn on_settings_save(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            let maybe_cfg = {
                let borrow = self.ivars().settings_panel.borrow();
                match (borrow.as_ref(), self.ivars().shared.get()) {
                    (Some(h), Some(shared)) => {
                        let mut cfg = shared.manager.config();
                        let dir_str = h.dir_field.stringValue().to_string();
                        if !dir_str.trim().is_empty() {
                            cfg.default_dir = PathBuf::from(dir_str.trim());
                        }
                        if let Ok(t) = h.threads_field.stringValue().to_string().trim().parse::<usize>() {
                            cfg.default_connections = t.clamp(1, 32);
                        }
                        if let Ok(c) = h.concurrent_field.stringValue().to_string().trim().parse::<usize>() {
                            cfg.max_concurrent_tasks = c.clamp(1, 16);
                        }
                        if let Ok(kb) = h.speed_field.stringValue().to_string().trim().parse::<u64>() {
                            cfg.speed_limit_bps = kb.saturating_mul(1024);
                        }
                        let proxy = h.proxy_field.stringValue().to_string();
                        cfg.proxy_url = if proxy.trim().is_empty() {
                            None
                        } else {
                            Some(proxy.trim().to_string())
                        };
                        cfg.theme = if h.theme_light_btn.state() == NSControlStateValueOn {
                            ThemeMode::Light
                        } else if h.theme_dark_btn.state() == NSControlStateValueOn {
                            ThemeMode::Dark
                        } else {
                            ThemeMode::System
                        };
                        cfg.language = if h.lang_en_btn.state() == NSControlStateValueOn {
                            Language::EnUs
                        } else {
                            Language::ZhCn
                        };
                        Some(cfg)
                    }
                    _ => None,
                }
            };

            if let (Some(cfg), Some(shared)) = (maybe_cfg, self.ivars().shared.get()) {
                let applied_theme = cfg.theme;
                let _ = shared.manager.update_config(cfg);
                self.dismiss_settings_modal(mtm);
                apply_app_theme(mtm, applied_theme);
                shared.bump();
                self.redraw_all();
                self.sync_timers(mtm);
            }
        }

        #[unsafe(method(onSettingsCancel:))]
        fn on_settings_cancel(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            self.dismiss_settings_modal(mtm);
        }
    }
);

impl AppDelegate {
    fn new(mtm: MainThreadMarker, shared: Arc<SharedUi>, start_instant: Instant) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(AppDelegateIvars::default());
        let obj: Retained<Self> = unsafe { msg_send![super(this), init] };
        let _ = obj.ivars().shared.set(shared);
        obj.ivars().start_instant.set(Some(start_instant));
        obj
    }

    fn setup_menus(&self, mtm: MainThreadMarker) {
        let app = NSApplication::sharedApplication(mtm);
        let main_menu = NSMenu::new(mtm);

        // App menu
        let app_item = NSMenuItem::new(mtm);
        main_menu.addItem(&app_item);
        let app_menu = NSMenu::new(mtm);
        unsafe {
            let prefs = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Preferences / 设置..."),
                Some(sel!(onOpenSettings:)),
                &ns_str(","),
            );
            prefs.setTarget(Some(self));
            app_menu.addItem(&prefs);

            let lang_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Switch Language (中 / EN)"),
                Some(sel!(onToggleLanguage:)),
                &ns_str("l"),
            );
            lang_item.setTarget(Some(self));
            app_menu.addItem(&lang_item);

            let theme_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Switch Theme / 切换明暗主题"),
                Some(sel!(onToggleTheme:)),
                &ns_str("t"),
            );
            theme_item.setTarget(Some(self));
            app_menu.addItem(&theme_item);

            app_menu.addItem(&NSMenuItem::separatorItem(mtm));

            let quit = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Quit BoltDL"),
                Some(sel!(terminate:)),
                &ns_str("q"),
            );
            app_menu.addItem(&quit);
        }
        app_item.setSubmenu(Some(&app_menu));

        // File menu (Cmd+N New, Cmd+Shift+V Quick Paste, Cmd+W Close)
        let file_item = NSMenuItem::new(mtm);
        main_menu.addItem(&file_item);
        let file_menu = NSMenu::initWithTitle(mtm.alloc(), &ns_str("File"));
        unsafe {
            let new_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("New Download / 新建下载"),
                Some(sel!(onNewDownload:)),
                &ns_str("n"),
            );
            new_item.setTarget(Some(self));
            file_menu.addItem(&new_item);

            let paste_dl = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Paste URL / 粘贴链接下载"),
                Some(sel!(onQuickPaste:)),
                &ns_str("v"),
            );
            paste_dl.setKeyEquivalentModifierMask(
                NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
            );
            paste_dl.setTarget(Some(self));
            file_menu.addItem(&paste_dl);

            let close_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Hide Window / 隐藏到菜单栏"),
                Some(sel!(performClose:)),
                &ns_str("w"),
            );
            file_menu.addItem(&close_item);
        }
        file_item.setSubmenu(Some(&file_menu));

        // Standard Edit menu so Cmd+C / Cmd+V / Cmd+A work natively in text fields!
        let edit_item = NSMenuItem::new(mtm);
        main_menu.addItem(&edit_item);
        let edit_menu = NSMenu::initWithTitle(mtm.alloc(), &ns_str("Edit"));
        unsafe {
            for (title, action, key) in [
                ("Cut", sel!(cut:), "x"),
                ("Copy", sel!(copy:), "c"),
                ("Paste", sel!(paste:), "v"),
                ("Select All", sel!(selectAll:), "a"),
            ] {
                let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc(),
                    &ns_str(title),
                    Some(action),
                    &ns_str(key),
                );
                edit_menu.addItem(&item);
            }
        }
        edit_item.setSubmenu(Some(&edit_menu));

        app.setMainMenu(Some(&main_menu));
    }

    fn notification_is_main_window(&self, notification: &NSNotification) -> bool {
        let Some(obj) = notification.object() else {
            return false;
        };
        let obj_ptr = Retained::as_ptr(&obj) as usize;
        self.ivars()
            .main_window
            .borrow()
            .as_ref()
            .is_some_and(|shell| (&*shell.window as *const NSWindow as usize) == obj_ptr)
    }

    fn build_main_window_views(
        &self,
        mtm: MainThreadMarker,
        content: &NSView,
        shared: Arc<SharedUi>,
    ) -> MainWindowViews {
        let bounds = content.bounds();
        let w = bounds.size.width.max(720.0);
        let h = bounds.size.height.max(440.0);
        let right_w = (w - SIDEBAR_W).max(200.0);
        let list_h = (h - TOOLBAR_H).max(120.0);

        // Left native vibrancy sidebar (100% preserved foreground visual fidelity)
        let sidebar_effect = NSVisualEffectView::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(SIDEBAR_W, h)),
        );
        sidebar_effect.setMaterial(NSVisualEffectMaterial::Sidebar);
        sidebar_effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
        sidebar_effect.setState(NSVisualEffectState::FollowsWindowActiveState);

        let self_ptr = self as *const Self as usize;
        let on_settings = Box::new(move || unsafe {
            let del = &*(self_ptr as *const AppDelegate);
            let mtm = MainThreadMarker::from(del);
            del.open_settings_modal(mtm);
        });
        let on_refresh_1 = Box::new(move || unsafe {
            let del = &*(self_ptr as *const AppDelegate);
            del.redraw_all();
        });
        let sidebar = SidebarView::new(
            mtm,
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(SIDEBAR_W, h)),
            shared.clone(),
            on_settings,
            on_refresh_1,
        );
        sidebar_effect.addSubview(&sidebar);
        content.addSubview(&sidebar_effect);

        // Top toolbar
        let on_new_dl = Box::new(move || unsafe {
            let del = &*(self_ptr as *const AppDelegate);
            let mtm = MainThreadMarker::from(del);
            del.open_add_modal(mtm, None);
        });
        let on_refresh_2 = Box::new(move || unsafe {
            let del = &*(self_ptr as *const AppDelegate);
            del.redraw_all();
        });
        let toolbar = ToolbarView::new(
            mtm,
            CGRect::new(CGPoint::new(SIDEBAR_W, h - TOOLBAR_H), CGSize::new(right_w, TOOLBAR_H)),
            shared.clone(),
            on_new_dl,
            on_refresh_2,
        );
        content.addSubview(&toolbar);

        // Scrollable task list
        let scroll = NSScrollView::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(SIDEBAR_W, 0.0), CGSize::new(right_w, list_h)),
        );
        scroll.setHasVerticalScroller(true);
        scroll.setDrawsBackground(true);
        scroll.setBackgroundColor(&NSColor::windowBackgroundColor());

        let on_refresh_3 = Box::new(move || unsafe {
            let del = &*(self_ptr as *const AppDelegate);
            del.redraw_all();
        });
        let task_list = TaskListView::new(
            mtm,
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(right_w, list_h)),
            shared,
            on_refresh_3,
        );
        scroll.setDocumentView(Some(&task_list));
        content.addSubview(&scroll);

        MainWindowViews {
            sidebar_effect,
            sidebar,
            toolbar,
            scroll,
            task_list,
        }
    }

    fn capture_main_window_session_state(&self) {
        let Some(shared) = self.ivars().shared.get() else {
            return;
        };
        let borrow = self.ivars().main_window.borrow();
        let Some(shell) = borrow.as_ref() else {
            return;
        };
        let mut sess = shared.session.borrow_mut();
        if !shell.is_miniaturized {
            let f = shell.window.frame();
            sess.save_window_bounds(f.origin.x, f.origin.y, f.size.width, f.size.height, false);
        }
        if let Some(views) = shell.views.as_ref() {
            let origin_y = views.scroll.contentView().bounds().origin.y;
            sess.scroll_y = origin_y.max(0.0);
        }
    }

    fn restore_scroll_offset(&self) {
        let Some(shared) = self.ivars().shared.get() else {
            return;
        };
        let target_y = shared.session.borrow().scroll_y.max(0.0);
        if target_y <= 0.0 {
            return;
        }
        let borrow = self.ivars().main_window.borrow();
        let Some(shell) = borrow.as_ref() else {
            return;
        };
        let Some(views) = shell.views.as_ref() else {
            return;
        };
        let clip = views.scroll.contentView();
        let visible_h = clip.bounds().size.height;
        let doc_h = views.task_list.frame().size.height;
        let max_y = (doc_h - visible_h).max(0.0);
        let clamped_y = target_y.min(max_y);
        clip.scrollToPoint(CGPoint::new(0.0, clamped_y));
        views.scroll.reflectScrolledClipView(&clip);
    }

    fn ensure_main_window_visible(&self, mtm: MainThreadMarker) {
        let shared = self.ivars().shared.get().unwrap().clone();
        // Bump generation to cancel any pending async teardown from a rapid close->reopen.
        self.ivars()
            .window_generation
            .set(self.ivars().window_generation.get().wrapping_add(1));

        apply_app_theme(mtm, shared.manager.config().theme);
        shared.refresh_snapshot_now();

        let existing_state = {
            let borrow = self.ivars().main_window.borrow();
            borrow
                .as_ref()
                .map(|shell| (shell.is_miniaturized, shell.views.is_none()))
        };

        match existing_state {
            Some((true, _)) => {
                // Window is miniaturized in Dock: deminiaturize triggers view rebuild.
                let win = self
                    .ivars()
                    .main_window
                    .borrow()
                    .as_ref()
                    .map(|s| s.window.clone());
                if let Some(win) = win {
                    let app = NSApplication::sharedApplication(mtm);
                    #[allow(deprecated)]
                    app.activateIgnoringOtherApps(true);
                    win.deminiaturize(None);
                    win.makeKeyAndOrderFront(None);
                }
            }
            Some((false, needs_views)) => {
                if needs_views {
                    self.restore_main_window_after_deminiaturize(mtm);
                }
                let win = self
                    .ivars()
                    .main_window
                    .borrow()
                    .as_ref()
                    .map(|s| s.window.clone());
                if let Some(win) = win {
                    let app = NSApplication::sharedApplication(mtm);
                    #[allow(deprecated)]
                    app.activateIgnoringOtherApps(true);
                    win.makeKeyAndOrderFront(None);
                }
                shared.foreground_active.store(true, Ordering::Release);
                self.sync_timers(mtm);
                self.redraw_all();
            }
            None => {
                // Rebuild transient NSWindow shell from lightweight UiSessionState.
                let saved_bounds = shared.session.borrow().window_bounds;
                let init_rect = match saved_bounds {
                    Some(b) => CGRect::new(CGPoint::new(b.x, b.y), CGSize::new(b.width, b.height)),
                    None => CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(920.0, 590.0)),
                };
                let style = NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::Resizable
                    | NSWindowStyleMask::FullSizeContentView;

                let window = unsafe {
                    NSWindow::initWithContentRect_styleMask_backing_defer(
                        mtm.alloc(),
                        init_rect,
                        style,
                        NSBackingStoreType::Buffered,
                        false,
                    )
                };
                // Ownership strictly controlled by Rust `Retained<NSWindow>` — prevents double-free!
                unsafe {
                    window.setReleasedWhenClosed(false);
                }
                #[allow(deprecated)]
                window.setOneShot(true);
                window.setTitle(&ns_str("BoltDL"));
                window.setTitlebarAppearsTransparent(true);
                window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
                window.setMovableByWindowBackground(true);
                window.setMinSize(CGSize::new(720.0, 440.0));
                window.setDelegate(Some(ProtocolObject::from_ref(self)));
                if let Some(b) = saved_bounds {
                    window.setFrame_display(
                        CGRect::new(CGPoint::new(b.x, b.y), CGSize::new(b.width, b.height)),
                        false,
                    );
                } else {
                    window.center();
                }

                let content = window.contentView().expect("contentView");
                let views = self.build_main_window_views(mtm, &content, shared.clone());

                *self.ivars().main_window.borrow_mut() = Some(MainWindowShell {
                    window: window.clone(),
                    views: Some(views),
                    is_miniaturized: false,
                });

                shared.foreground_active.store(true, Ordering::Release);
                self.ivars()
                    .last_seen_ver
                    .set(shared.version.load(Ordering::Acquire));

                self.layout_views();
                self.restore_scroll_offset();
                self.sync_timers(mtm);

                let app = NSApplication::sharedApplication(mtm);
                #[allow(deprecated)]
                app.activateIgnoringOtherApps(true);
                window.makeKeyAndOrderFront(None);
                self.redraw_all();
            }
        }
    }

    /// Runs asynchronously on the next main RunLoop tick (inside an independent autoreleasepool)
    /// to safely release `NSWindow`, its WindowServer CGSWindow backing store, `NSVisualEffectView`,
    /// and Retina layer buffers.
    fn teardown_main_window_now(&self, mtm: MainThreadMarker) {
        autoreleasepool(|_| {
            let shell = self.ivars().main_window.borrow_mut().take();
            if let Some(mut shell) = shell {
                shell.window.setDelegate(None);
                if let Some(views) = shell.views.take() {
                    views.detach_and_clear();
                }
                shell.window.setContentView(None);
                // Shrink backing surface to 1x1 before closing so WindowServer/CoreAnimation
                // immediately releases the full-window Retina IOSurface swapchain.
                shell.window.setMinSize(CGSize::new(1.0, 1.0));
                shell.window.setContentSize(CGSize::new(1.0, 1.0));
                shell.window.displayIfNeeded();
                shell.window.close();
                drop(shell);
            }
            if let Some(cls) = objc2::runtime::AnyClass::get(c"CATransaction") {
                let _: () = unsafe { msg_send![cls, flush] };
            }
            if let Some(shared) = self.ivars().shared.get() {
                shared.foreground_active.store(false, Ordering::Release);
                shared.clear_cached_snapshot();
            }
        });
        self.sync_timers(mtm);
        reclaim_process_memory();
        // Run a follow-up pressure relief pass on the next RunLoop tick after AppKit's
        // deferred window/CA transaction releases complete.
        let self_ptr = self as *const Self as usize;
        let expected_gen = self.ivars().window_generation.get();
        let blk = RcBlock::new(move |_t: std::ptr::NonNull<NSTimer>| unsafe {
            let del = &*(self_ptr as *const AppDelegate);
            if del.ivars().window_generation.get() == expected_gen {
                if let Some(cls) = objc2::runtime::AnyClass::get(c"CATransaction") {
                    let _: () = msg_send![cls, flush];
                }
                reclaim_process_memory();
            }
        });
        unsafe {
            let _ = NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.25, false, &blk);
        }
    }

    /// Keeps the `NSWindow` alive so the Dock minimized tile stays intact, but swaps its
    /// `contentView` to an empty lightweight `NSView` to release vibrancy & Retina buffers.
    fn unload_main_window_for_miniaturize(&self, mtm: MainThreadMarker) {
        self.capture_main_window_session_state();
        self.stop_ui_timer();
        autoreleasepool(|_| {
            let mut borrow = self.ivars().main_window.borrow_mut();
            if let Some(shell) = borrow.as_mut() {
                shell.is_miniaturized = true;
                if let Some(views) = shell.views.take() {
                    views.detach_and_clear();
                }
                let empty = NSView::initWithFrame(
                    mtm.alloc(),
                    CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(1.0, 1.0)),
                );
                shell.window.setContentView(Some(&empty));
            }
            if let Some(cls) = objc2::runtime::AnyClass::get(c"CATransaction") {
                let _: () = unsafe { msg_send![cls, flush] };
            }
            if let Some(shared) = self.ivars().shared.get() {
                shared.foreground_active.store(false, Ordering::Release);
                shared.clear_cached_snapshot();
            }
        });
        self.sync_timers(mtm);
        reclaim_process_memory();
    }

    /// Reconstructs the full vibrancy + Retina `contentView` from `UiSessionState` on deminiaturize.
    fn restore_main_window_after_deminiaturize(&self, mtm: MainThreadMarker) {
        let Some(shared) = self.ivars().shared.get().cloned() else {
            return;
        };
        autoreleasepool(|_| {
            shared.refresh_snapshot_now();
            let mut borrow = self.ivars().main_window.borrow_mut();
            if let Some(shell) = borrow.as_mut() {
                shell.is_miniaturized = false;
                if shell.views.is_none() {
                    let frame = shell.window.frame();
                    let content_rect = shell.window.contentRectForFrameRect(frame);
                    let root = if let Some(existing) = shell.window.contentView() {
                        existing.setFrame(CGRect::new(CGPoint::new(0.0, 0.0), content_rect.size));
                        existing
                    } else {
                        let v = NSView::initWithFrame(
                            mtm.alloc(),
                            CGRect::new(CGPoint::new(0.0, 0.0), content_rect.size),
                        );
                        shell.window.setContentView(Some(&v));
                        v
                    };
                    let views = self.build_main_window_views(mtm, &root, shared.clone());
                    shell.views = Some(views);
                }
            }
        });
        shared.foreground_active.store(true, Ordering::Release);
        self.ivars()
            .last_seen_ver
            .set(shared.version.load(Ordering::Acquire));
        self.layout_views();
        self.restore_scroll_offset();
        self.sync_timers(mtm);
        self.redraw_all();
    }

    fn setup_status_item(&self, mtm: MainThreadMarker) {
        let bar = NSStatusBar::systemStatusBar();
        let item = bar.statusItemWithLength(NSVariableStatusItemLength);
        if let Some(btn) = item.button(mtm) {
            btn.setTitle(&ns_str("⚡"));
        }

        let menu = NSMenu::new(mtm);
        unsafe {
            let show_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Show BoltDL / 显示主窗口"),
                Some(sel!(onShowWindow:)),
                &ns_str(""),
            );
            show_item.setTarget(Some(self));
            menu.addItem(&show_item);

            let new_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("New Download / 新建下载"),
                Some(sel!(onNewDownload:)),
                &ns_str(""),
            );
            new_item.setTarget(Some(self));
            menu.addItem(&new_item);

            let pause_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Pause All / 全部暂停"),
                Some(sel!(onPauseAll:)),
                &ns_str(""),
            );
            pause_item.setTarget(Some(self));
            menu.addItem(&pause_item);

            menu.addItem(&NSMenuItem::separatorItem(mtm));

            let quit_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Quit BoltDL / 退出"),
                Some(sel!(terminate:)),
                &ns_str(""),
            );
            menu.addItem(&quit_item);
        }
        item.setMenu(Some(&menu));
        let _ = self.ivars().status_item.set(item);
    }

    fn update_status_item_throttled(
        &self,
        mtm: MainThreadMarker,
        total_speed_bps: u64,
        bypass_throttle: bool,
    ) {
        let Some(item) = self.ivars().status_item.get() else {
            return;
        };
        let now = Instant::now();
        if !bypass_throttle && total_speed_bps > 0 {
            if let Some(prev) = self.ivars().last_status_update.get() {
                if now.duration_since(prev) < STATUS_UPDATE_MIN_INTERVAL {
                    return;
                }
            }
        }
        let next_title = if total_speed_bps > 0 {
            format!("⚡ {}", format_speed(total_speed_bps))
        } else {
            "⚡".to_string()
        };
        if *self.ivars().last_status_title.borrow() == next_title {
            return;
        }
        autoreleasepool(|_| {
            if let Some(btn) = item.button(mtm) {
                btn.setTitle(&ns_str(&next_title));
            }
        });
        *self.ivars().last_status_title.borrow_mut() = next_title;
        self.ivars().last_status_update.set(Some(now));
    }

    fn start_ui_timer(&self) {
        if self.ivars().ui_timer.borrow().is_some() {
            return;
        }
        let self_ptr = self as *const Self as usize;
        let block = RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| unsafe {
            autoreleasepool(|_| {
                let del = &*(self_ptr as *const AppDelegate);
                if let Some(shared) = del.ivars().shared.get() {
                    if shared.foreground_active.load(Ordering::Acquire)
                        && shared.refresh_if_needed(&del.ivars().last_seen_ver)
                    {
                        del.redraw_all();
                    }
                }
            });
        });
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(0.15, true, &block)
        };
        *self.ivars().ui_timer.borrow_mut() = Some(timer);
    }

    fn stop_ui_timer(&self) {
        if let Some(t) = self.ivars().ui_timer.borrow_mut().take() {
            t.invalidate();
        }
    }

    fn start_status_timer(&self) {
        if self.ivars().status_timer.borrow().is_some() {
            return;
        }
        if let Some(shared) = self.ivars().shared.get() {
            shared.status_timer_active.store(true, Ordering::Release);
        }
        let self_ptr = self as *const Self as usize;
        let block = RcBlock::new(move |_timer: std::ptr::NonNull<NSTimer>| unsafe {
            autoreleasepool(|_| {
                let del = &*(self_ptr as *const AppDelegate);
                let mtm = MainThreadMarker::from(del);
                let Some(shared) = del.ivars().shared.get() else {
                    return;
                };
                if shared.foreground_active.load(Ordering::Acquire) {
                    del.stop_status_timer();
                    return;
                }
                let (active, speed) = shared.manager.active_summary();
                del.update_status_item_throttled(mtm, speed, active == 0);
                if active == 0 {
                    // Stop status timer completely while idle in background (zero CPU & zero leaks).
                    del.stop_status_timer();
                }
            });
        });
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_repeats_block(1.0, true, &block)
        };
        *self.ivars().status_timer.borrow_mut() = Some(timer);
    }

    fn stop_status_timer(&self) {
        if let Some(t) = self.ivars().status_timer.borrow_mut().take() {
            t.invalidate();
        }
        if let Some(shared) = self.ivars().shared.get() {
            shared.status_timer_active.store(false, Ordering::Release);
        }
    }

    fn sync_timers(&self, mtm: MainThreadMarker) {
        let Some(shared) = self.ivars().shared.get() else {
            return;
        };
        if shared.foreground_active.load(Ordering::Acquire) {
            self.stop_status_timer();
            self.start_ui_timer();
        } else {
            self.stop_ui_timer();
            let (active, speed) = shared.manager.active_summary();
            self.update_status_item_throttled(mtm, speed, active == 0);
            if active > 0 {
                self.start_status_timer();
            } else {
                self.stop_status_timer();
            }
        }
    }

    fn on_background_engine_event(&self, mtm: MainThreadMarker) {
        let Some(shared) = self.ivars().shared.get() else {
            return;
        };
        shared.bg_wakeup_pending.store(false, Ordering::Release);
        if shared.foreground_active.load(Ordering::Acquire) {
            return;
        }
        self.sync_timers(mtm);
    }

    fn layout_views(&self) {
        let borrow = self.ivars().main_window.borrow();
        let Some(shell) = borrow.as_ref() else {
            return;
        };
        if shell.is_miniaturized {
            return;
        }
        let Some(views) = shell.views.as_ref() else {
            return;
        };
        let Some(content) = shell.window.contentView() else {
            return;
        };
        let bounds = content.bounds();
        let w = bounds.size.width;
        let h = bounds.size.height;
        let right_w = (w - SIDEBAR_W).max(200.0);
        let list_h = (h - TOOLBAR_H).max(120.0);

        views
            .sidebar_effect
            .setFrame(CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(SIDEBAR_W, h)));
        views
            .sidebar
            .setFrame(CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(SIDEBAR_W, h)));
        views.toolbar.setFrame(CGRect::new(
            CGPoint::new(SIDEBAR_W, h - TOOLBAR_H),
            CGSize::new(right_w, TOOLBAR_H),
        ));
        views
            .scroll
            .setFrame(CGRect::new(CGPoint::new(SIDEBAR_W, 0.0), CGSize::new(right_w, list_h)));
        let doc_h = views.task_list.desired_height(list_h);
        views
            .task_list
            .setFrame(CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(right_w, doc_h)));
    }

    fn redraw_all(&self) {
        let mtm = MainThreadMarker::from(self);
        self.layout_views();
        {
            let borrow = self.ivars().main_window.borrow();
            if let Some(shell) = borrow.as_ref() {
                if !shell.is_miniaturized {
                    if let Some(views) = shell.views.as_ref() {
                        views.sidebar_effect.setNeedsDisplay(true);
                        views.sidebar.setNeedsDisplay(true);
                        views.toolbar.setNeedsDisplay(true);
                        views.scroll.setNeedsDisplay(true);
                        views.task_list.setNeedsDisplay(true);
                    }
                }
            }
        }

        // Update menu bar status speed badge (throttled to <= 1Hz and only on text change).
        if let Some(shared) = self.ivars().shared.get() {
            let (active, speed) = if let Some(snap) = shared.cached_snapshot.borrow().as_ref() {
                (snap.active_count, snap.total_speed_bps)
            } else {
                shared.manager.active_summary()
            };
            self.update_status_item_throttled(mtm, speed, active == 0);
        }
    }

    fn dismiss_add_modal(&self, mtm: MainThreadMarker) {
        if let Some(h) = self.ivars().add_panel.borrow().as_ref() {
            h.panel.orderOut(None);
        }
        let self_ptr = self as *const Self as usize;
        dispatch_main_async_local(mtm, move || unsafe {
            let del = &*(self_ptr as *const AppDelegate);
            if let Some(h) = del.ivars().add_panel.borrow_mut().take() {
                h.panel.setDelegate(None);
                h.panel.setContentView(None);
                h.panel.setMinSize(CGSize::new(1.0, 1.0));
                h.panel.setContentSize(CGSize::new(1.0, 1.0));
                h.panel.displayIfNeeded();
                h.panel.close();
                drop(h);
                if let Some(cls) = objc2::runtime::AnyClass::get(c"CATransaction") {
                    let _: () = msg_send![cls, flush];
                }
                if del
                    .ivars()
                    .shared
                    .get()
                    .is_some_and(|s| !s.foreground_active.load(Ordering::Acquire))
                {
                    reclaim_process_memory();
                }
            }
        });
    }

    fn dismiss_settings_modal(&self, mtm: MainThreadMarker) {
        if let Some(h) = self.ivars().settings_panel.borrow().as_ref() {
            h.panel.orderOut(None);
        }
        let self_ptr = self as *const Self as usize;
        dispatch_main_async_local(mtm, move || unsafe {
            let del = &*(self_ptr as *const AppDelegate);
            if let Some(h) = del.ivars().settings_panel.borrow_mut().take() {
                h.panel.setDelegate(None);
                h.panel.setContentView(None);
                h.panel.setMinSize(CGSize::new(1.0, 1.0));
                h.panel.setContentSize(CGSize::new(1.0, 1.0));
                h.panel.displayIfNeeded();
                h.panel.close();
                drop(h);
                if let Some(cls) = objc2::runtime::AnyClass::get(c"CATransaction") {
                    let _: () = msg_send![cls, flush];
                }
                if del
                    .ivars()
                    .shared
                    .get()
                    .is_some_and(|s| !s.foreground_active.load(Ordering::Acquire))
                {
                    reclaim_process_memory();
                }
            }
        });
    }

    fn trigger_quick_paste(&self, mtm: MainThreadMarker) {
        let pb = NSPasteboard::generalPasteboard();
        let clip = unsafe { pb.stringForType(NSPasteboardTypeString) }
            .map(|s| s.to_string())
            .and_then(|raw| extract_http_urls(&raw));
        self.open_add_modal(mtm, clip);
    }

    fn open_add_modal(&self, mtm: MainThreadMarker, prefill_url: Option<String>) {
        if let Some(old) = self.ivars().add_panel.borrow_mut().take() {
            old.panel.orderOut(None);
            old.panel.setDelegate(None);
            old.panel.setContentView(None);
            drop(old);
        }
        let shared = self.ivars().shared.get().unwrap();
        let cfg = shared.manager.config();
        let s = tr(cfg.language);

        // Auto-detect clipboard URL if not explicitly provided
        let initial_url = prefill_url.or_else(|| {
            let pb = NSPasteboard::generalPasteboard();
            unsafe { pb.stringForType(NSPasteboardTypeString) }
                .map(|v| v.to_string())
                .and_then(|raw| extract_http_urls(&raw))
        });

        let panel_w = 480.0;
        let panel_h = 300.0;
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(panel_w, panel_h)),
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        unsafe {
            panel.setReleasedWhenClosed(false);
        }
        panel.setDelegate(Some(ProtocolObject::from_ref(self)));
        panel.setTitle(&ns_str(s.modal_new_title));
        panel.setFloatingPanel(true);
        panel.center();

        let content = panel.contentView().unwrap();
        let add_label = |text: &str, y: CGFloat| {
            let lbl = NSTextField::labelWithString(&ns_str(text), mtm);
            lbl.setFrame(CGRect::new(CGPoint::new(20.0, y), CGSize::new(panel_w - 40.0, 18.0)));
            lbl.setFont(Some(&NSFont::systemFontOfSize_weight(12.0, unsafe { NSFontWeightMedium })));
            lbl.setTextColor(Some(&NSColor::secondaryLabelColor()));
            content.addSubview(&lbl);
        };

        // Note: standard NSView uses bottom-up coordinates!
        add_label(s.label_url, 262.0);
        let url_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 206.0), CGSize::new(panel_w - 40.0, 50.0)),
        );
        url_field.setPlaceholderString(Some(&ns_str(s.placeholder_url)));
        if let Some(u) = initial_url {
            url_field.setStringValue(&ns_str(&u));
        }
        content.addSubview(&url_field);

        add_label(s.label_save_dir, 178.0);
        let dir_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 148.0), CGSize::new(panel_w - 130.0, 24.0)),
        );
        dir_field.setStringValue(&ns_str(&cfg.default_dir.to_string_lossy()));
        content.addSubview(&dir_field);

        let browse_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(s.btn_browse),
                Some(self),
                Some(sel!(onAddBrowseDir:)),
                mtm,
            )
        };
        browse_btn.setFrame(CGRect::new(CGPoint::new(panel_w - 102.0, 144.0), CGSize::new(82.0, 32.0)));
        browse_btn.setBezelStyle(NSBezelStyle::Push);
        content.addSubview(&browse_btn);

        add_label(s.label_filename, 118.0);
        let name_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 88.0), CGSize::new(290.0, 24.0)),
        );
        name_field.setPlaceholderString(Some(&ns_str(s.placeholder_filename)));
        content.addSubview(&name_field);

        let th_lbl = NSTextField::labelWithString(&ns_str(s.label_threads), mtm);
        th_lbl.setFrame(CGRect::new(CGPoint::new(324.0, 118.0), CGSize::new(136.0, 18.0)));
        th_lbl.setFont(Some(&NSFont::systemFontOfSize_weight(12.0, unsafe { NSFontWeightMedium })));
        th_lbl.setTextColor(Some(&NSColor::secondaryLabelColor()));
        content.addSubview(&th_lbl);

        let threads_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(324.0, 88.0), CGSize::new(136.0, 24.0)),
        );
        threads_field.setStringValue(&ns_str(&cfg.default_connections.to_string()));
        content.addSubview(&threads_field);

        // Action buttons
        let cancel_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(s.btn_close),
                Some(self),
                Some(sel!(onAddCancel:)),
                mtm,
            )
        };
        cancel_btn.setFrame(CGRect::new(CGPoint::new(panel_w - 208.0, 20.0), CGSize::new(88.0, 32.0)));
        cancel_btn.setBezelStyle(NSBezelStyle::Push);
        cancel_btn.setKeyEquivalent(&ns_str("\x1b"));
        content.addSubview(&cancel_btn);

        let start_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(s.btn_start),
                Some(self),
                Some(sel!(onAddConfirm:)),
                mtm,
            )
        };
        start_btn.setFrame(CGRect::new(CGPoint::new(panel_w - 114.0, 20.0), CGSize::new(94.0, 32.0)));
        start_btn.setBezelStyle(NSBezelStyle::Push);
        start_btn.setKeyEquivalent(&ns_str("\r"));
        content.addSubview(&start_btn);

        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        panel.makeKeyAndOrderFront(None);
        panel.makeFirstResponder(Some(&url_field));

        *self.ivars().add_panel.borrow_mut() = Some(AddModalHandles {
            panel,
            url_field,
            dir_field,
            name_field,
            threads_field,
        });
    }

    fn open_settings_modal(&self, mtm: MainThreadMarker) {
        if let Some(old) = self.ivars().settings_panel.borrow_mut().take() {
            old.panel.orderOut(None);
            old.panel.setDelegate(None);
            old.panel.setContentView(None);
            drop(old);
        }
        let shared = self.ivars().shared.get().unwrap();
        let cfg = shared.manager.config();
        let s = tr(cfg.language);

        let panel_w = 460.0;
        let panel_h = 400.0;
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(panel_w, panel_h)),
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        unsafe {
            panel.setReleasedWhenClosed(false);
        }
        panel.setDelegate(Some(ProtocolObject::from_ref(self)));
        panel.setTitle(&ns_str(s.modal_settings_title));
        panel.setFloatingPanel(true);
        panel.center();

        let content = panel.contentView().unwrap();
        let add_label = |text: &str, x: CGFloat, y: CGFloat, w: CGFloat| {
            let lbl = NSTextField::labelWithString(&ns_str(text), mtm);
            lbl.setFrame(CGRect::new(CGPoint::new(x, y), CGSize::new(w, 18.0)));
            lbl.setFont(Some(&NSFont::systemFontOfSize_weight(12.0, unsafe { NSFontWeightMedium })));
            lbl.setTextColor(Some(&NSColor::secondaryLabelColor()));
            content.addSubview(&lbl);
        };

        add_label(s.label_save_dir, 20.0, 360.0, panel_w - 40.0);
        let dir_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 330.0), CGSize::new(panel_w - 130.0, 24.0)),
        );
        dir_field.setStringValue(&ns_str(&cfg.default_dir.to_string_lossy()));
        content.addSubview(&dir_field);

        let browse_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(s.btn_browse),
                Some(self),
                Some(sel!(onSettingsBrowseDir:)),
                mtm,
            )
        };
        browse_btn.setFrame(CGRect::new(CGPoint::new(panel_w - 102.0, 326.0), CGSize::new(82.0, 32.0)));
        browse_btn.setBezelStyle(NSBezelStyle::Push);
        content.addSubview(&browse_btn);

        add_label(s.label_threads, 20.0, 298.0, 200.0);
        let threads_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 268.0), CGSize::new(195.0, 24.0)),
        );
        threads_field.setStringValue(&ns_str(&cfg.default_connections.to_string()));
        content.addSubview(&threads_field);

        add_label(s.label_max_concurrent, 235.0, 298.0, 205.0);
        let concurrent_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(235.0, 268.0), CGSize::new(205.0, 24.0)),
        );
        concurrent_field.setStringValue(&ns_str(&cfg.max_concurrent_tasks.to_string()));
        content.addSubview(&concurrent_field);

        add_label(s.label_speed_limit, 20.0, 236.0, panel_w - 40.0);
        let speed_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 206.0), CGSize::new(panel_w - 40.0, 24.0)),
        );
        speed_field.setStringValue(&ns_str(&(cfg.speed_limit_bps / 1024).to_string()));
        content.addSubview(&speed_field);

        add_label(s.label_proxy, 20.0, 176.0, panel_w - 40.0);
        let proxy_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 146.0), CGSize::new(panel_w - 40.0, 24.0)),
        );
        proxy_field.setPlaceholderString(Some(&ns_str(s.placeholder_proxy)));
        if let Some(p) = &cfg.proxy_url {
            proxy_field.setStringValue(&ns_str(p));
        }
        content.addSubview(&proxy_field);

        // Theme selector
        add_label(s.label_theme, 20.0, 116.0, panel_w - 40.0);
        let theme_system_btn = unsafe {
            NSButton::radioButtonWithTitle_target_action(
                &ns_str(s.theme_system),
                Some(self),
                Some(sel!(onSettingsThemeSystem:)),
                mtm,
            )
        };
        theme_system_btn.setFrame(CGRect::new(CGPoint::new(20.0, 88.0), CGSize::new(112.0, 22.0)));
        theme_system_btn.setState(if cfg.theme == ThemeMode::System {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        content.addSubview(&theme_system_btn);

        let theme_light_btn = unsafe {
            NSButton::radioButtonWithTitle_target_action(
                &ns_str(s.theme_light),
                Some(self),
                Some(sel!(onSettingsThemeLight:)),
                mtm,
            )
        };
        theme_light_btn.setFrame(CGRect::new(CGPoint::new(138.0, 88.0), CGSize::new(88.0, 22.0)));
        theme_light_btn.setState(if cfg.theme == ThemeMode::Light {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        content.addSubview(&theme_light_btn);

        let theme_dark_btn = unsafe {
            NSButton::radioButtonWithTitle_target_action(
                &ns_str(s.theme_dark),
                Some(self),
                Some(sel!(onSettingsThemeDark:)),
                mtm,
            )
        };
        theme_dark_btn.setFrame(CGRect::new(CGPoint::new(232.0, 88.0), CGSize::new(88.0, 22.0)));
        theme_dark_btn.setState(if cfg.theme == ThemeMode::Dark {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        content.addSubview(&theme_dark_btn);

        // Language selector
        add_label(s.label_language, 20.0, 56.0, 140.0);
        let lang_zh_btn = unsafe {
            NSButton::radioButtonWithTitle_target_action(
                &ns_str("简体中文"),
                Some(self),
                Some(sel!(onSettingsLangZh:)),
                mtm,
            )
        };
        lang_zh_btn.setFrame(CGRect::new(CGPoint::new(20.0, 26.0), CGSize::new(100.0, 22.0)));
        lang_zh_btn.setState(if cfg.language == Language::ZhCn {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        content.addSubview(&lang_zh_btn);

        let lang_en_btn = unsafe {
            NSButton::radioButtonWithTitle_target_action(
                &ns_str("English"),
                Some(self),
                Some(sel!(onSettingsLangEn:)),
                mtm,
            )
        };
        lang_en_btn.setFrame(CGRect::new(CGPoint::new(124.0, 26.0), CGSize::new(90.0, 22.0)));
        lang_en_btn.setState(if cfg.language == Language::EnUs {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        content.addSubview(&lang_en_btn);

        // Cancel & Save buttons
        let cancel_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(s.btn_close),
                Some(self),
                Some(sel!(onSettingsCancel:)),
                mtm,
            )
        };
        cancel_btn.setFrame(CGRect::new(CGPoint::new(panel_w - 196.0, 20.0), CGSize::new(82.0, 32.0)));
        cancel_btn.setBezelStyle(NSBezelStyle::Push);
        cancel_btn.setKeyEquivalent(&ns_str("\x1b"));
        content.addSubview(&cancel_btn);

        let save_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(s.btn_save),
                Some(self),
                Some(sel!(onSettingsSave:)),
                mtm,
            )
        };
        save_btn.setFrame(CGRect::new(CGPoint::new(panel_w - 108.0, 20.0), CGSize::new(88.0, 32.0)));
        save_btn.setBezelStyle(NSBezelStyle::Push);
        save_btn.setKeyEquivalent(&ns_str("\r"));
        content.addSubview(&save_btn);

        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        panel.makeKeyAndOrderFront(None);

        *self.ivars().settings_panel.borrow_mut() = Some(SettingsModalHandles {
            panel,
            dir_field,
            threads_field,
            concurrent_field,
            speed_field,
            proxy_field,
            theme_system_btn,
            theme_light_btn,
            theme_dark_btn,
            lang_zh_btn,
            lang_en_btn,
        });
    }
}

fn pick_directory(mtm: MainThreadMarker) -> Option<PathBuf> {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    panel.setAllowsMultipleSelection(false);
    if panel.runModal() == 1 {
        panel
            .URL()
            .and_then(|u| u.path())
            .map(|p| PathBuf::from(p.to_string()))
    } else {
        None
    }
}

pub fn run(manager: DownloadManager, start_instant: Instant) {
    let mtm = MainThreadMarker::new().expect("macOS GUI must run on the main thread");
    let shared = SharedUi::new(manager.clone());

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

    let delegate = AppDelegate::new(mtm, shared.clone(), start_instant);
    let delegate_ptr = Retained::as_ptr(&delegate) as usize;

    // Subscribe to engine events in background: atomically bump version, and only wake the main
    // thread when hidden/minimized without an active 1s status timer (zero idle CPU overhead).
    let version = shared.version.clone();
    let fg_active = shared.foreground_active.clone();
    let status_active = shared.status_timer_active.clone();
    let bg_wakeup = shared.bg_wakeup_pending.clone();
    let app_alive = shared.app_alive.clone();
    let mut rx = manager.subscribe();
    manager.runtime_handle().spawn(async move {
        loop {
            match rx.recv().await {
                Ok(EngineEvent::SnapshotUpdated)
                | Ok(EngineEvent::TaskCompleted { .. })
                | Ok(EngineEvent::TaskFailed { .. })
                | Ok(EngineEvent::ConfigUpdated)
                | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    version.fetch_add(1, Ordering::Release);
                    if app_alive.load(Ordering::Acquire)
                        && !fg_active.load(Ordering::Acquire)
                        && !status_active.load(Ordering::Acquire)
                        && bg_wakeup
                            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                            .is_ok()
                    {
                        let alive = app_alive.clone();
                        dispatch_main_async(move || {
                            if !alive.load(Ordering::Acquire) {
                                return;
                            }
                            unsafe {
                                let del = &*(delegate_ptr as *const AppDelegate);
                                let mtm = MainThreadMarker::from(del);
                                del.on_background_engine_event(mtm);
                            }
                        });
                    }
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let proto = ProtocolObject::from_ref(&*delegate);
    app.setDelegate(Some(proto));
    app.run();
    shared.app_alive.store(false, Ordering::Release);
}
