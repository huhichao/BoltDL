mod picker;

use crate::add_download::Batch;

use crate::platform::{
    batch_actions, card_layout, empty_text, export_embedded_extension, extension_install_dir,
    extract_http_urls, fit_middle, format_startup_secs, format_task_meta, format_task_right_status,
    has_embedded_extension, localized, open_browser_extensions_page, open_file, open_url,
    progress_sweep, reveal_in_folder, reveal_task_in_folder, search_hint, DownloadSettings,
    FilterTab, APP_AUTHOR, APP_LICENSE, CHROME_EXTENSIONS_URL, EXTENSION_RELEASE_ZIP_URL,
    GITHUB_RELEASES_URL, GITHUB_REPO_URL,
};
use boltdl_core::{
    format_speed, tr, BridgeHandle, BridgeHooks, CloseDecision, DownloadManager, DownloadRequest,
    DownloadTask, EngineEvent, EngineSnapshot, Language, TaskId, TaskStatus, ThemeMode,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{define_class, msg_send, sel, DefinedClass, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSAppearance, NSAppearanceNameAqua,
    NSAppearanceNameDarkAqua, NSApplication, NSApplicationActivationOptions,
    NSApplicationActivationPolicy, NSApplicationDelegate, NSBackingStoreType, NSBezelStyle,
    NSBezierPath, NSBorderType, NSButton, NSCellImagePosition, NSColor, NSCompositingOperation,
    NSControlStateValueOff, NSControlStateValueOn, NSCursor, NSDragOperation, NSDraggingInfo,
    NSEvent, NSEventModifierFlags, NSFont, NSFontAttributeName, NSFontWeightMedium,
    NSFontWeightRegular, NSFontWeightSemibold, NSForegroundColorAttributeName, NSImage,
    NSImageSymbolConfiguration, NSMenu, NSMenuItem, NSOpenPanel, NSPanel, NSPasteboard,
    NSPasteboardTypeFileURL, NSPasteboardTypeString, NSPasteboardTypeURL, NSRunningApplication,
    NSScrollView, NSSearchField, NSSecureTextField, NSStatusBar, NSStatusItem, NSStringDrawing,
    NSTabView, NSTabViewItem, NSTextAlignment, NSTextDelegate, NSTextField, NSTextView,
    NSTextViewDelegate, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowDelegate, NSWindowStyleMask,
    NSWindowTitleVisibility,
};
use objc2_core_foundation::{CGFloat, CGPoint, CGRect, CGSize};
use objc2_foundation::{
    MainThreadMarker, NSArray, NSDictionary, NSNotification, NSObjectProtocol,
    NSRunLoopCommonModes, NSString,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

const SIDEBAR_W: CGFloat = 204.0;
const TOOLBAR_H: CGFloat = 56.0;
const CARD_PAD_X: CGFloat = 18.0;
const CARD_GAP_Y: CGFloat = 10.0;
const NS_VARIABLE_STATUS_ITEM_LENGTH: CGFloat = -1.0;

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

#[derive(Clone, Copy)]
struct CardHit {
    rect: CGRect,
    id: TaskId,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SidebarAction {
    Tab(FilterTab),
    ToggleTheme,
    OpenSettings,
    OpenAbout,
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
    updater: crate::updates::Updater,
    manager: DownloadManager,
    version: Arc<AtomicU64>,
    refresh_queued: Arc<AtomicBool>,
    delegate_addr: Arc<AtomicUsize>,
    query: RefCell<String>,
    filter: RefCell<FilterTab>,
    cached_snapshot: RefCell<EngineSnapshot>,
    startup_ms: Cell<f64>,
    context_task_id: Cell<Option<TaskId>>,
    force_quitting: Cell<bool>,
}

impl SharedUi {
    fn new(manager: DownloadManager) -> Arc<Self> {
        let snap = manager.snapshot();
        let delegate_addr = Arc::new(AtomicUsize::new(0));
        let refresh_queued = Arc::new(AtomicBool::new(false));
        let addr = delegate_addr.clone();
        let queued = refresh_queued.clone();
        Arc::new(Self {
            updater: crate::updates::Updater::new(move || wake_main_ui(&addr, &queued)),
            manager,
            version: Arc::new(AtomicU64::new(1)),
            refresh_queued,
            delegate_addr,
            query: RefCell::default(),
            filter: RefCell::new(FilterTab::All),
            cached_snapshot: RefCell::new(snap),
            startup_ms: Cell::new(0.0),
            context_task_id: Cell::new(None),
            force_quitting: Cell::new(false),
        })
    }

    fn bump(&self) {
        *self.cached_snapshot.borrow_mut() = self.manager.snapshot();
        self.version.fetch_add(1, Ordering::Release);
    }

    fn refresh_if_needed(&self, last_seen: &Cell<u64>) -> bool {
        let cur = self.version.load(Ordering::Acquire);
        if cur != last_seen.get() {
            last_seen.set(cur);
            *self.cached_snapshot.borrow_mut() = self.manager.snapshot();
            true
        } else {
            false
        }
    }
}

/// Zero-overhead single-instance check via AppKit `NSRunningApplication`.
pub fn activate_existing_instance() -> bool {
    let cur_pid = std::process::id() as i32;
    let apps =
        NSRunningApplication::runningApplicationsWithBundleIdentifier(&ns_str("com.boltdl.desktop"));
    for app in apps.iter() {
        if app.processIdentifier() != cur_pid {
            #[allow(deprecated)]
            app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
            return true;
        }
    }
    false
}

fn wake_main_ui(delegate_addr: &AtomicUsize, refresh_queued: &AtomicBool) {
    let addr = delegate_addr.load(Ordering::Acquire);
    if addr == 0 {
        return;
    }
    if !refresh_queued.swap(true, Ordering::AcqRel) {
        unsafe {
            let target = &*(addr as *const AnyObject);
            let modes = NSArray::from_slice(&[NSRunLoopCommonModes]);
            let _: () = msg_send![
                target,
                performSelectorOnMainThread: sel!(onEngineWake:),
                withObject: Option::<&AnyObject>::None,
                waitUntilDone: false,
                modes: &*modes
            ];
        }
    }
}

fn copy_to_pasteboard(text: &str) {
    let pb = NSPasteboard::generalPasteboard();
    pb.clearContents();
    pb.setString_forType(&ns_str(text), unsafe { NSPasteboardTypeString });
}

fn read_pasteboard_download(pb: &NSPasteboard) -> Option<String> {
    if let Some(items) = pb.pasteboardItems() {
        let mut files = Vec::new();
        for item in items.iter() {
            if let Some(s) = unsafe { item.stringForType(NSPasteboardTypeFileURL) } {
                if let Some(u) = extract_http_urls(&s.to_string()) {
                    files.push(u);
                }
            }
        }
        if !files.is_empty() {
            return Some(files.join("\n"));
        }
    }
    if let Some(s) = unsafe { pb.stringForType(NSPasteboardTypeFileURL) } {
        if let Some(u) = extract_http_urls(&s.to_string()) {
            return Some(u);
        }
    }
    if let Some(s) = unsafe { pb.stringForType(NSPasteboardTypeURL) } {
        if let Some(u) = extract_http_urls(&s.to_string()) {
            return Some(u);
        }
    }
    unsafe { pb.stringForType(NSPasteboardTypeString) }
        .map(|s| s.to_string())
        .and_then(|raw| extract_http_urls(&raw))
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

/// The sidebar and toolbar are flipped NSViews. Let AppKit choose the correct
/// symbol representation at the current screen scale and preserve its aspect ratio.
fn draw_symbol_label(
    rect: CGRect, symbol: &str, label: &str, font: &NSFont, color: &NSColor,
) {
    let text = measure_text(label, font);
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &ns_str(symbol), Some(&ns_str(label)),
    );
    let mut x = rect.origin.x + (rect.size.width - text.width) / 2.;
    let cy = rect.origin.y + rect.size.height / 2.;
    if let Some(image) = image {
        let style = NSImageSymbolConfiguration::configurationWithPointSize_weight(
            14., unsafe { NSFontWeightMedium },
        ).configurationByApplyingConfiguration(
            &NSImageSymbolConfiguration::configurationWithHierarchicalColor(color),
        );
        let image = image.imageWithSymbolConfiguration(&style).unwrap_or(image);
        let size = image.size();
        let scale = 16. / size.width.max(size.height).max(1.);
        let (w, h) = (size.width * scale, size.height * scale);
        x -= 11.;
        let dest = CGRect::new(CGPoint::new(x + (16. - w) / 2., cy - h / 2.), CGSize::new(w, h));
        unsafe {
            image.drawInRect_fromRect_operation_fraction_respectFlipped_hints(
                dest, CGRect::default(), NSCompositingOperation::SourceOver, 1., true, None,
            );
        }
        x += 22.;
    }
    draw_text(label, CGPoint::new(x, cy - text.height / 2.), font, color);
}

fn accent_text(dark: bool) -> Retained<NSColor> {
    if dark {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.38, 0.68, 1.0, 1.0)
    } else {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.059, 0.435, 1.0, 1.0)
    }
}

fn primary_button_color(dark: bool) -> Retained<NSColor> {
    if dark {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.145, 0.482, 1.0, 1.0) // #257BFF
    } else {
        accent_blue() // #0F6FFF
    }
}

fn status_green(dark: bool, for_bar: bool) -> Retained<NSColor> {
    if dark {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.196, 0.824, 0.447, 1.0) // #32D272
    } else if for_bar {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.157, 0.769, 0.416, 1.0) // #28C46A
    } else {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.094, 0.608, 0.322, 1.0) // #189B52
    }
}

fn status_orange(dark: bool, for_bar: bool) -> Retained<NSColor> {
    if dark {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.984, 0.690, 0.231, 1.0) // #FBB03B
    } else if for_bar {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.961, 0.620, 0.043, 1.0) // #F59E0B
    } else {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.808, 0.467, 0.024, 1.0) // #CE7706
    }
}

fn status_red(dark: bool) -> Retained<NSColor> {
    if dark {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.973, 0.443, 0.443, 1.0) // #F87171
    } else {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.898, 0.224, 0.208, 1.0) // #E53935
    }
}

fn list_canvas_bg(dark: bool) -> Retained<NSColor> {
    if dark {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.110, 0.114, 0.122, 1.0) // #1C1D1F
    } else {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.965, 0.969, 0.976, 1.0) // #F6F7F9
    }
}

fn toolbar_surface_bg(dark: bool) -> Retained<NSColor> {
    if dark {
        NSColor::colorWithSRGBRed_green_blue_alpha(0.125, 0.129, 0.137, 1.0) // #202123
    } else {
        NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 1.0)
    }
}

fn draw_rounded_rect(
    rect: CGRect,
    radius: CGFloat,
    fill: Option<&NSColor>,
    stroke: Option<&NSColor>,
) {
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

/// Draws the small-size optical cut (`assets/logo/dist/desktop/boltdl-menubar-black.svg`)
/// with a wider air gap for 16–24px macOS menu bar legibility.
fn draw_velocity_bolt_menubar(origin: CGPoint, size: CGFloat, color: &NSColor) {
    let s = size / 256.0;
    let pt = |x: CGFloat, y: CGFloat| CGPoint::new(origin.x + x * s, origin.y + y * s);

    color.setFill();

    let top = NSBezierPath::bezierPath();
    top.moveToPoint(pt(145.1, 18.0));
    top.lineToPoint(pt(201.1, 18.0));
    top.lineToPoint(pt(176.9, 60.0));
    top.lineToPoint(pt(120.9, 60.0));
    top.closePath();
    top.fill();

    let body = NSBezierPath::bezierPath();
    body.moveToPoint(pt(107.0, 84.0));
    body.lineToPoint(pt(163.0, 84.0));
    body.lineToPoint(pt(142.2, 120.0));
    body.lineToPoint(pt(197.3, 120.0));
    body.lineToPoint(pt(128.0, 240.0));
    body.lineToPoint(pt(57.0, 169.0));
    body.lineToPoint(pt(104.0, 169.0));
    body.lineToPoint(pt(120.7, 140.0));
    body.lineToPoint(pt(74.7, 140.0));
    body.closePath();
    body.fill();
}

/// Creates a resolution-independent macOS menu bar template `NSImage` for `NSStatusBarButton`.
fn create_menubar_icon() -> Retained<NSImage> {
    let size = CGSize::new(16.0, 18.0);
    let handler = block2::RcBlock::new(|rect: CGRect| -> objc2::runtime::Bool {
        let icon_size = rect.size.height;
        let origin = CGPoint::new(
            rect.origin.x + (rect.size.width - icon_size) / 2.0,
            rect.origin.y,
        );
        draw_velocity_bolt_menubar(origin, icon_size, &NSColor::blackColor());
        objc2::runtime::Bool::YES
    });
    let img = NSImage::imageWithSize_flipped_drawingHandler(size, true, &handler);
    img.setTemplate(true);
    img.setAccessibilityDescription(Some(&ns_str("BoltDL")));
    img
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
        "BT" => NSColor::colorWithSRGBRed_green_blue_alpha(0.08, 0.72, 0.56, 0.20),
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
        "BT" => NSColor::systemTealColor(),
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
    on_about: OnceCell<Box<dyn Fn()>>,
    on_refresh: OnceCell<Box<dyn Fn()>>,
}

impl Default for SidebarIvars {
    fn default() -> Self {
        Self {
            shared: OnceCell::new(),
            hits: RefCell::new(Vec::new()),
            on_settings: OnceCell::new(),
            on_about: OnceCell::new(),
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

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            let hand = NSCursor::pointingHandCursor();
            for h in self.ivars().hits.borrow().iter() {
                self.addCursorRect_cursor(h.rect, &hand);
            }
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: CGRect) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let snap = shared.cached_snapshot.borrow();
            let s = tr(snap.config.language);
            let cur_tab = *shared.filter.borrow();
            let bounds = self.bounds();
            let mut hits = Vec::new();

            let brand_rect = CGRect::new(
                CGPoint::new(10.0, 34.0),
                CGSize::new(bounds.size.width - 20.0, 52.0),
            );
            hits.push(SidebarHit {
                rect: brand_rect,
                action: SidebarAction::OpenAbout,
            });

            draw_velocity_bolt(CGPoint::new(16.0, 41.0), 22.0, None);
            let brand_font = NSFont::systemFontOfSize_weight(17.0, unsafe { NSFontWeightSemibold });
            draw_text("BoltDL", CGPoint::new(43.0, 42.0), &brand_font, &NSColor::labelColor());

            let ver_font =
                NSFont::monospacedDigitSystemFontOfSize_weight(10.5, unsafe { NSFontWeightRegular });
            let ver_text = format!(
                "v{} · {}",
                env!("CARGO_PKG_VERSION"),
                format_startup_secs(shared.startup_ms.get())
            );
            draw_text(
                &ver_text,
                CGPoint::new(20.0, 66.0),
                &ver_font,
                &NSColor::secondaryLabelColor(),
            );

            let dark = is_effective_dark(MainThreadMarker::from(self));
            let query = shared.query.borrow();
            let tabs = FilterTab::tabs(&snap.tasks, snap.config.language, &query);
            let nav_font = NSFont::systemFontOfSize_weight(13.5, unsafe { NSFontWeightMedium });
            let count_font =
                NSFont::monospacedDigitSystemFontOfSize_weight(11.5, unsafe { NSFontWeightMedium });

            let mut y = 128.0;
            for (tab, label, count) in tabs {
                let rect =
                    CGRect::new(CGPoint::new(12.0, y), CGSize::new(bounds.size.width - 24.0, 34.0));
                let selected = tab == cur_tab;
                if selected {
                    let fill = primary_button_color(dark)
                        .colorWithAlphaComponent(if dark { 0.22 } else { 0.12 });
                    draw_rounded_rect(rect, 8.0, Some(&fill), None);
                }
                let text_col = if selected {
                    accent_text(dark)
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
                y += 38.0;
            }

            let footer_top = (bounds.size.height - 116.0).max(y + 20.0);
            let sep = CGRect::new(
                CGPoint::new(16.0, footer_top),
                CGSize::new(bounds.size.width - 32.0, 1.0),
            );
            draw_rounded_rect(sep, 0.0, Some(&NSColor::separatorColor()), None);

            let speed_font =
                NSFont::monospacedDigitSystemFontOfSize_weight(13.0, unsafe { NSFontWeightSemibold });
            let speed_str = format_speed(snap.total_speed_bps);
            let speed_col = if snap.total_speed_bps > 0 {
                accent_text(dark)
            } else {
                NSColor::secondaryLabelColor()
            };
            let speed_rect = CGRect::new(
                CGPoint::new(16., footer_top + 11.),
                CGSize::new(measure_text(&speed_str, &speed_font).width + 22., 24.),
            );
            draw_symbol_label(speed_rect, "arrow.down.to.line", &speed_str, &speed_font, &speed_col);

            let pill_y = footer_top + 46.0;
            let pill_h = 32.0;
            let half_w = (bounds.size.width - 36.0) / 2.0;
            let pill_bg = NSColor::labelColor().colorWithAlphaComponent(0.06);
            let pill_border = NSColor::separatorColor();
            let btn_font = NSFont::systemFontOfSize_weight(12.0, unsafe { NSFontWeightMedium });

            let theme_rect = CGRect::new(CGPoint::new(14.0, pill_y), CGSize::new(half_w, pill_h));
            draw_rounded_rect(theme_rect, 7.0, Some(&pill_bg), Some(&pill_border));
            let (icon, label) = match snap.config.theme {
                ThemeMode::System => ("display", s.theme_auto_short),
                ThemeMode::Light => ("sun.max", s.theme_light),
                ThemeMode::Dark => ("moon", s.theme_dark),
            };
            draw_symbol_label(theme_rect, icon, label, &btn_font, &NSColor::labelColor());
            hits.push(SidebarHit {
                rect: theme_rect,
                action: SidebarAction::ToggleTheme,
            });

            let set_rect = CGRect::new(
                CGPoint::new(14.0 + half_w + 8.0, pill_y),
                CGSize::new(half_w, pill_h),
            );
            draw_rounded_rect(set_rect, 7.0, Some(&pill_bg), Some(&pill_border));
            draw_symbol_label(set_rect, "gearshape", s.btn_settings, &btn_font, &NSColor::labelColor());
            hits.push(SidebarHit {
                rect: set_rect,
                action: SidebarAction::OpenSettings,
            });

            let right_edge = CGRect::new(
                CGPoint::new(bounds.size.width - 1.0, 0.0),
                CGSize::new(1.0, bounds.size.height),
            );
            draw_rounded_rect(right_edge, 0.0, Some(&NSColor::separatorColor()), None);

            *self.ivars().hits.borrow_mut() = hits;
            if let Some(w) = self.window() {
                w.invalidateCursorRectsForView(self);
            }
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
                            *shared.filter.borrow_mut() = tab;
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
                        SidebarAction::OpenAbout => {
                            if let Some(cb) = self.ivars().on_about.get() {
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
        on_about: Box<dyn Fn()>,
        on_refresh: Box<dyn Fn()>,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(SidebarIvars::default());
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let _ = view.ivars().shared.set(shared);
        let _ = view.ivars().on_settings.set(on_settings);
        let _ = view.ivars().on_about.set(on_about);
        let _ = view.ivars().on_refresh.set(on_refresh);
        view
    }
}

// ---------- About Brand Header View ----------

#[derive(Default)]
struct AboutHeroIvars {
    lang: Cell<Option<Language>>,
}

define_class!(
    #[unsafe(super = NSView)]
    #[name = "BoltAboutHeroView"]
    #[thread_kind = MainThreadOnly]
    #[ivars = AboutHeroIvars]
    struct AboutHeroView;

    impl AboutHeroView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: CGRect) {
            let bounds = self.bounds();
            let w = bounds.size.width;
            let lang = self.ivars().lang.get().unwrap_or(Language::ZhCn);
            let s = tr(lang);

            // Centered squircle emblem with Velocity Bolt vector mark
            let badge_sz = 58.0;
            let badge_rect = CGRect::new(
                CGPoint::new((w - badge_sz) / 2.0, 20.0),
                CGSize::new(badge_sz, badge_sz),
            );
            let badge_bg = NSColor::controlAccentColor().colorWithAlphaComponent(0.11);
            let badge_border = NSColor::controlAccentColor().colorWithAlphaComponent(0.24);
            draw_rounded_rect(badge_rect, 15.0, Some(&badge_bg), Some(&badge_border));
            let bolt_sz = 36.0;
            draw_velocity_bolt(
                CGPoint::new(
                    badge_rect.origin.x + (badge_sz - bolt_sz) / 2.0,
                    badge_rect.origin.y + (badge_sz - bolt_sz) / 2.0,
                ),
                bolt_sz,
                None,
            );

            // Brand title
            let title_font = NSFont::systemFontOfSize_weight(20.0, unsafe { NSFontWeightSemibold });
            let title_sz = measure_text(s.app_name, &title_font);
            draw_text(
                s.app_name,
                CGPoint::new((w - title_sz.width) / 2.0, 88.0),
                &title_font,
                &NSColor::labelColor(),
            );

            // Version pill
            let ver_str = format!("v{}", env!("CARGO_PKG_VERSION"));
            let ver_font =
                NSFont::monospacedDigitSystemFontOfSize_weight(11.0, unsafe { NSFontWeightMedium });
            let ver_sz = measure_text(&ver_str, &ver_font);
            let pill_w = ver_sz.width + 18.0;
            let pill_h = 20.0;
            let pill_rect = CGRect::new(
                CGPoint::new((w - pill_w) / 2.0, 117.0),
                CGSize::new(pill_w, pill_h),
            );
            let pill_bg = NSColor::controlAccentColor().colorWithAlphaComponent(0.12);
            draw_rounded_rect(pill_rect, 10.0, Some(&pill_bg), None);
            draw_text(
                &ver_str,
                CGPoint::new(
                    pill_rect.origin.x + (pill_w - ver_sz.width) / 2.0,
                    pill_rect.origin.y + 3.0,
                ),
                &ver_font,
                &NSColor::controlAccentColor(),
            );

            // Tagline
            let tag_font = NSFont::systemFontOfSize_weight(13.0, unsafe { NSFontWeightMedium });
            let tag_sz = measure_text(s.about_tagline, &tag_font);
            draw_text(
                s.about_tagline,
                CGPoint::new((w - tag_sz.width) / 2.0, 149.0),
                &tag_font,
                &NSColor::labelColor(),
            );

            // Metadata card (Author · License · Pure Rust)
            let meta_rect = CGRect::new(CGPoint::new(24.0, 228.0), CGSize::new(w - 48.0, 32.0));
            let meta_bg = NSColor::labelColor().colorWithAlphaComponent(0.04);
            let meta_border = NSColor::separatorColor();
            draw_rounded_rect(meta_rect, 8.0, Some(&meta_bg), Some(&meta_border));
            let meta_str = format!(
                "{}: {}  ·  {}: {}  ·  Pure Rust",
                s.about_author_label, APP_AUTHOR, s.about_license_label, APP_LICENSE
            );
            let meta_font = NSFont::systemFontOfSize_weight(11.5, unsafe { NSFontWeightRegular });
            let meta_sz = measure_text(&meta_str, &meta_font);
            draw_text(
                &meta_str,
                CGPoint::new(
                    meta_rect.origin.x + (meta_rect.size.width - meta_sz.width) / 2.0,
                    meta_rect.origin.y + 8.5,
                ),
                &meta_font,
                &NSColor::secondaryLabelColor(),
            );

            // Footer divider
            let div = CGRect::new(CGPoint::new(0.0, bounds.size.height - 1.0), CGSize::new(w, 1.0));
            draw_rounded_rect(div, 0.0, Some(&NSColor::separatorColor()), None);
        }
    }
);

impl AboutHeroView {
    fn new(mtm: MainThreadMarker, frame: CGRect, lang: Language) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(AboutHeroIvars::default());
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        view.ivars().lang.set(Some(lang));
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

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            let hand = NSCursor::pointingHandCursor();
            for h in self.ivars().hits.borrow().iter() {
                self.addCursorRect_cursor(h.rect, &hand);
            }
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: CGRect) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let snap = shared.cached_snapshot.borrow();
            let s = tr(snap.config.language);
            let bounds = self.bounds();

            let dark = is_effective_dark(MainThreadMarker::from(self));
            toolbar_surface_bg(dark).setFill();
            NSBezierPath::fillRect(bounds);

            let mut hits = Vec::new();
            let btn_font = NSFont::systemFontOfSize_weight(12.5, unsafe { NSFontWeightMedium });
            let btn_h = 30.0;
            let btn_y = (bounds.size.height - btn_h) / 2.0 + 1.0;

            let nsz = measure_text(s.btn_new_download, &btn_font);
            let new_rect =
                CGRect::new(CGPoint::new(18.0, btn_y), CGSize::new(nsz.width + 46.0, btn_h));
            let primary = primary_button_color(dark);
            draw_rounded_rect(new_rect, 8.0, Some(&primary), None);
            draw_symbol_label(new_rect, "plus", s.btn_new_download, &btn_font, &NSColor::whiteColor());
            hits.push(ToolbarHit {
                rect: new_rect,
                action: ToolbarAction::NewDownload,
            });

            let mut x = new_rect.origin.x + new_rect.size.width + 10.0;
            let secondary_bg = if dark {
                NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.065)
            } else {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.04)
            };
            let disabled_bg = if dark {
                NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.025)
            } else {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.018)
            };
            let secondary_border = if dark {
                NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.11)
            } else {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.10)
            };
            let disabled_border = if dark {
                NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.05)
            } else {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.05)
            };
            for ((label, action), enabled) in [
                (s.btn_pause_all, ToolbarAction::PauseAll),
                (s.btn_resume_all, ToolbarAction::ResumeAll),
                (s.btn_clear_done, ToolbarAction::ClearDone),
            ].into_iter().zip(batch_actions(&snap.tasks)) {
                let sz = measure_text(label, &btn_font);
                let rect = CGRect::new(CGPoint::new(x, btn_y), CGSize::new(sz.width + 22.0, btn_h));
                draw_rounded_rect(
                    rect,
                    8.0,
                    Some(if enabled { &secondary_bg } else { &disabled_bg }),
                    Some(if enabled { &secondary_border } else { &disabled_border }),
                );
                draw_text(
                    label,
                    CGPoint::new(rect.origin.x + 11.0, btn_y + 6.5),
                    &btn_font,
                    &*if enabled { NSColor::labelColor() } else { NSColor::disabledControlTextColor() },
                );
                if enabled {
                    hits.push(ToolbarHit { rect, action });
                }
                x += rect.size.width + 8.0;
            }

            let line = CGRect::new(
                CGPoint::new(0.0, bounds.size.height - 1.0),
                CGSize::new(bounds.size.width, 1.0),
            );
            draw_rounded_rect(line, 0.0, Some(&NSColor::separatorColor()), None);

            *self.ivars().hits.borrow_mut() = hits;
            if let Some(w) = self.window() {
                w.invalidateCursorRectsForView(self);
            }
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

// ---------- Task List Canvas View (crisp Retina cards + context menu + drag & drop) ----------

struct TaskListIvars {
    frame_pending: Cell<bool>,
    animation_start: Instant,
    shared: OnceCell<Arc<SharedUi>>,
    hits: RefCell<Vec<HitButton>>,
    cards: RefCell<Vec<CardHit>>,
    on_refresh: OnceCell<Box<dyn Fn()>>,
    on_drop_url: OnceCell<Box<dyn Fn(String)>>,
    delegate_ptr: Cell<usize>,
}

impl Default for TaskListIvars {
    fn default() -> Self {
        Self {
            frame_pending: Cell::new(false),
            animation_start: Instant::now(),
            shared: OnceCell::new(),
            hits: RefCell::new(Vec::new()),
            cards: RefCell::new(Vec::new()),
            on_refresh: OnceCell::new(),
            on_drop_url: OnceCell::new(),
            delegate_ptr: Cell::new(0),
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
        #[unsafe(method(onProgressFrame:))]
        fn on_progress_frame(&self, _sender: Option<&AnyObject>) {
            self.ivars().frame_pending.set(false);
            if self.window().is_some_and(|w| w.isVisible() && !w.isMiniaturized()) {
                self.setNeedsDisplay(true);
            }
        }

        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(resetCursorRects))]
        fn reset_cursor_rects(&self) {
            let hand = NSCursor::pointingHandCursor();
            for h in self.ivars().hits.borrow().iter() {
                self.addCursorRect_cursor(h.rect, &hand);
            }
        }

        #[unsafe(method(draggingEntered:))]
        fn dragging_entered(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> NSDragOperation {
            let pb = sender.draggingPasteboard();
            if read_pasteboard_download(&pb).is_some() {
                NSDragOperation::Copy
            } else {
                NSDragOperation::None
            }
        }

        #[unsafe(method(performDragOperation:))]
        fn perform_drag_operation(&self, sender: &ProtocolObject<dyn NSDraggingInfo>) -> bool {
            let pb = sender.draggingPasteboard();
            if let Some(url_text) = read_pasteboard_download(&pb) {
                if let Some(cb) = self.ivars().on_drop_url.get() {
                    cb(url_text);
                    true
                } else {
                    false
                }
            } else {
                false
            }
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: CGRect) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let snap = shared.cached_snapshot.borrow();
            let lang = snap.config.language;
            let s = tr(lang);
            let filter = *shared.filter.borrow();
            let bounds = self.bounds();
            let dark = is_effective_dark(MainThreadMarker::from(self));

            list_canvas_bg(dark).setFill();
            NSBezierPath::fillRect(bounds);

            let tasks: Vec<&DownloadTask> = snap.tasks.iter().filter(|t| filter.matches(t, &shared.query.borrow())).collect();
            let mut hits = Vec::new();
            let mut cards = Vec::new();

            if tasks.is_empty() {
                let (title, subtitle) = empty_text(lang, filter != FilterTab::All || !shared.query.borrow().is_empty(), s.empty_subtitle_mac);
                let title_font =
                    NSFont::systemFontOfSize_weight(15.0, unsafe { NSFontWeightSemibold });
                let sub_font =
                    NSFont::systemFontOfSize_weight(12.5, unsafe { NSFontWeightRegular });

                let cy = (bounds.size.height * 0.38).max(110.0);
                draw_velocity_bolt(
                    CGPoint::new((bounds.size.width - 44.0) / 2.0, cy - 48.0),
                    44.0,
                    None,
                );
                let tsz = measure_text(title, &title_font);
                draw_text(
                    title,
                    CGPoint::new((bounds.size.width - tsz.width) / 2.0, cy + 8.0),
                    &title_font,
                    &NSColor::labelColor(),
                );
                let ssz = measure_text(subtitle, &sub_font);
                draw_text(
                    subtitle,
                    CGPoint::new((bounds.size.width - ssz.width) / 2.0, cy + 34.0),
                    &sub_font,
                    &NSColor::secondaryLabelColor(),
                );
                *self.ivars().hits.borrow_mut() = hits;
                *self.ivars().cards.borrow_mut() = cards;
                return;
            }

            let accent = accent_text(dark);
            let active_bar = primary_button_color(dark);
            let visible = self.visibleRect();
            let name_font = NSFont::systemFontOfSize_weight(13.5, unsafe { NSFontWeightSemibold });
            let meta_font =
                NSFont::monospacedDigitSystemFontOfSize_weight(11.5, unsafe { NSFontWeightRegular });
            let speed_font =
                NSFont::monospacedDigitSystemFontOfSize_weight(12.5, unsafe { NSFontWeightSemibold });
            let badge_font = NSFont::systemFontOfSize_weight(10.0, unsafe { NSFontWeightSemibold });
            let action_font = NSFont::systemFontOfSize_weight(11.5, unsafe { NSFontWeightMedium });

            let card_bg = if dark {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.145, 0.149, 0.161, 1.0) // #252629
            } else {
                NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 1.0)
            };
            let card_border = if dark {
                NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.085)
            } else {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.08)
            };
            let track_bg = if dark {
                NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.095)
            } else {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.068)
            };
            let primary_pill_bg = if dark {
                NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.095)
            } else {
                NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 1.0)
            };
            let primary_pill_border = if dark {
                NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.15)
            } else {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.14)
            };
            let pill_bg = if dark {
                NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.045)
            } else {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.035)
            };
            let pill_border = if dark {
                NSColor::colorWithSRGBRed_green_blue_alpha(1.0, 1.0, 1.0, 0.09)
            } else {
                NSColor::colorWithSRGBRed_green_blue_alpha(0.0, 0.0, 0.0, 0.085)
            };
            let secondary_pill_text = NSColor::labelColor().colorWithAlphaComponent(0.82);
            let card_w = (bounds.size.width - CARD_PAD_X * 2.0).max(320.0);

            let mut y = 16.0;
            for task in tasks {
                let layout = card_layout(task);
                let card_h = CGFloat::from(layout.height);
                let card_rect =
                    CGRect::new(CGPoint::new(CARD_PAD_X, y), CGSize::new(card_w, card_h));
                if y + card_h < visible.origin.y || y > visible.origin.y + visible.size.height {
                    y += card_h + CARD_GAP_Y;
                    continue;
                }
                draw_rounded_rect(card_rect, 12.0, Some(&card_bg), Some(&card_border));
                cards.push(CardHit {
                    rect: card_rect,
                    id: task.id,
                });

                let ext = task.extension_badge();
                let b_rect = CGRect::new(
                    CGPoint::new(CARD_PAD_X + 14.0, y + ((card_h - 40.0) / 2.0).round()),
                    CGSize::new(40.0, 40.0),
                );
                draw_rounded_rect(b_rect, 10.0, Some(&badge_color(&ext)), None);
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

                let right_text = format_task_right_status(task, lang);
                let right_col = match &task.status {
                    TaskStatus::Downloading | TaskStatus::Probing => accent.clone(),
                    TaskStatus::Queued | TaskStatus::Canceled => NSColor::secondaryLabelColor(),
                    TaskStatus::Paused => status_orange(dark, false),
                    TaskStatus::Completed => status_green(dark, false),
                    TaskStatus::Failed(_) => status_red(dark),
                };
                let rsz = measure_text(&right_text, &speed_font);
                draw_text(
                    &right_text,
                    CGPoint::new(content_right - rsz.width, y + 14.0),
                    &speed_font,
                    &right_col,
                );

                let display_name = fit_middle(&task.filename, content_w - rsz.width - 16., |text| {
                    measure_text(text, &name_font).width
                });
                draw_text(
                    &display_name,
                    CGPoint::new(content_x, y + 14.0),
                    &name_font,
                    &NSColor::labelColor(),
                );

                if layout.progress {
                    let bar_y = y + 39.0;
                    let bar_h = 6.0;
                    let track_rect =
                        CGRect::new(CGPoint::new(content_x, bar_y), CGSize::new(content_w, bar_h));
                    draw_rounded_rect(track_rect, 3.0, Some(&track_bg), None);

                    let ratio = task.progress_ratio();
                    if task.is_indeterminate_progress() {
                        // Only a visible, indeterminate row schedules another frame.
                        if !self.ivars().frame_pending.replace(true) {
                            unsafe {
                                let _: () = msg_send![self, performSelector: sel!(onProgressFrame:),
                                    withObject: Option::<&AnyObject>::None, afterDelay: 1.0_f64 / 30.0];
                            }
                        }
                        let elapsed = self.ivars().animation_start.elapsed().as_millis();
                        let (offset, length) = progress_sweep(elapsed, content_w);
                        let fill_rect = CGRect::new(
                            CGPoint::new(content_x + offset, bar_y), CGSize::new(length, bar_h),
                        );
                        draw_rounded_rect(fill_rect, 3.0, Some(&active_bar), None);
                    } else {
                        let fill_w = (content_w * ratio).max(if ratio > 0.0 { 4.0 } else { 0.0 });
                        if fill_w > 0.0 {
                            let fill_col = match task.status {
                                TaskStatus::Completed => status_green(dark, true),
                                TaskStatus::Paused => status_orange(dark, true),
                                TaskStatus::Failed(_) => status_red(dark),
                                _ => active_bar.clone(),
                            };
                            let fill_rect =
                                CGRect::new(CGPoint::new(content_x, bar_y), CGSize::new(fill_w, bar_h));
                            draw_rounded_rect(fill_rect, 3.0, Some(&fill_col), None);
                        }
                    }

                    if layout.segments {
                        if let Some(total) = task.total_size.filter(|&v| v > 0) {
                            let seg_y = bar_y + 10.0;
                            let seg_h = 4.0;
                            let seg_bg = CGRect::new(
                                CGPoint::new(content_x, seg_y),
                                CGSize::new(content_w, seg_h),
                            );
                            draw_rounded_rect(seg_bg, 2.0, Some(&track_bg), None);

                            let active_col =
                                NSColor::colorWithSRGBRed_green_blue_alpha(0.15, 0.73, 0.98, 0.95);
                            let done_col =
                                NSColor::colorWithSRGBRed_green_blue_alpha(0.12, 0.50, 0.96, 0.65);

                            for seg in &task.segments {
                                if seg.downloaded == 0 {
                                    continue;
                                }
                                let sx = content_x + (seg.start as f64 / total as f64) * content_w;
                                let sw = ((seg.downloaded as f64 / total as f64) * content_w).max(1.5);
                                let col = if seg.active { &active_col } else { &done_col };
                                let sr = CGRect::new(
                                    CGPoint::new(sx, seg_y),
                                    CGSize::new(sw.min(content_right - sx), seg_h),
                                );
                                draw_rounded_rect(sr, 2.0, Some(col), None);
                            }
                        }
                    }
                }

                let meta_y = y + CGFloat::from(layout.meta_y);
                let meta_str = format_task_meta(task, lang, 52);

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

                let mut rx_cursor = content_right;
                for (label, act) in actions {
                    let is_primary = matches!(
                        act,
                        CardAction::Pause(_) | CardAction::Resume(_) | CardAction::Open(_)
                    );
                    let sz = measure_text(label, &action_font);
                    let pw = sz.width + 20.0;
                    let ph = 23.0;
                    rx_cursor -= pw;
                    let prect = CGRect::new(CGPoint::new(rx_cursor, meta_y), CGSize::new(pw, ph));
                    draw_rounded_rect(
                        prect,
                        6.5,
                        Some(if is_primary { &primary_pill_bg } else { &pill_bg }),
                        Some(if is_primary { &primary_pill_border } else { &pill_border }),
                    );
                    draw_text(
                        label,
                        CGPoint::new(prect.origin.x + 10.0, prect.origin.y + 4.0),
                        &action_font,
                        &*if is_primary {
                            NSColor::labelColor()
                        } else {
                            secondary_pill_text.clone()
                        },
                    );
                    hits.push(HitButton {
                        rect: prect,
                        action: act,
                    });
                    rx_cursor -= 6.0;
                }

                let display_meta = fit_middle(&meta_str, rx_cursor - content_x - 6., |text| {
                    measure_text(text, &meta_font).width
                });
                draw_text(
                    &display_meta,
                    CGPoint::new(content_x, meta_y + 4.0),
                    &meta_font,
                    &NSColor::secondaryLabelColor(),
                );

                y += card_h + CARD_GAP_Y;
            }

            *self.ivars().hits.borrow_mut() = hits;
            *self.ivars().cards.borrow_mut() = cards;
            if let Some(w) = self.window() {
                w.invalidateCursorRectsForView(self);
            }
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
                return;
            }

            // Double-clicking a card opens completed files directly or reveals active `.part` files!
            if event.clickCount() == 2 {
                let card_id = self
                    .ivars()
                    .cards
                    .borrow()
                    .iter()
                    .find(|c| point_in_rect(loc, c.rect))
                    .map(|c| c.id);
                if let (Some(id), Some(shared)) = (card_id, self.ivars().shared.get()) {
                    if let Some(t) = shared.manager.get_task(id) {
                        if matches!(t.status, TaskStatus::Completed) {
                            open_file(&t.final_path);
                        } else {
                            reveal_task_in_folder(&t);
                        }
                    }
                }
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            let loc = self.convertPoint_fromView(event.locationInWindow(), None);
            let card_id = self
                .ivars()
                .cards
                .borrow()
                .iter()
                .find(|c| point_in_rect(loc, c.rect))
                .map(|c| c.id);
            let del_ptr = self.ivars().delegate_ptr.get();
            if let (Some(id), Some(shared)) = (card_id, self.ivars().shared.get()) {
                if del_ptr == 0 {
                    return;
                }
                let Some(task) = shared.manager.get_task(id) else {
                    return;
                };
                shared.context_task_id.set(Some(id));

                let mtm = MainThreadMarker::from(self);
                let s = tr(shared.manager.config().language);
                let menu = NSMenu::new(mtm);
                let target: &AnyObject = unsafe { &*(del_ptr as *const AnyObject) };

                unsafe {
                    if matches!(task.status, TaskStatus::Completed) {
                        let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                            mtm.alloc(),
                            &ns_str(s.btn_open),
                            Some(sel!(onCtxOpenFile:)),
                            &ns_str(""),
                        );
                        item.setTarget(Some(target));
                        menu.addItem(&item);
                    }

                    let rev = NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &ns_str(s.btn_reveal),
                        Some(sel!(onCtxReveal:)),
                        &ns_str(""),
                    );
                    rev.setTarget(Some(target));
                    menu.addItem(&rev);

                    menu.addItem(&NSMenuItem::separatorItem(mtm));

                    let copy_u = NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &ns_str(s.btn_copy_url),
                        Some(sel!(onCtxCopyUrl:)),
                        &ns_str(""),
                    );
                    copy_u.setTarget(Some(target));
                    menu.addItem(&copy_u);

                    if !matches!(task.status, TaskStatus::Completed) && !task.is_torrent() {
                        let upd = NSMenuItem::initWithTitle_action_keyEquivalent(
                            mtm.alloc(),
                            &ns_str(s.menu_update_url),
                            Some(sel!(onCtxUpdateUrl:)),
                            &ns_str(""),
                        );
                        upd.setTarget(Some(target));
                        menu.addItem(&upd);
                    }

                    if task.is_media()
                        || (matches!(task.status, TaskStatus::Failed(_)) && !task.is_torrent())
                    {
                        let open_web = NSMenuItem::initWithTitle_action_keyEquivalent(
                            mtm.alloc(),
                            &ns_str(s.menu_open_in_browser),
                            Some(sel!(onCtxOpenInBrowser:)),
                            &ns_str(""),
                        );
                        open_web.setTarget(Some(target));
                        menu.addItem(&open_web);
                    }

                    if matches!(task.status, TaskStatus::Failed(_)) {
                        let err_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                            mtm.alloc(),
                            &ns_str(s.menu_view_error),
                            Some(sel!(onCtxViewError:)),
                            &ns_str(""),
                        );
                        err_item.setTarget(Some(target));
                        menu.addItem(&err_item);
                    }

                    menu.addItem(&NSMenuItem::separatorItem(mtm));

                    let del_rec = NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &ns_str(s.menu_delete_record),
                        Some(sel!(onCtxDeleteRecord:)),
                        &ns_str(""),
                    );
                    del_rec.setTarget(Some(target));
                    menu.addItem(&del_rec);

                    if matches!(task.status, TaskStatus::Completed) && task.final_path.exists() {
                        let del_all = NSMenuItem::initWithTitle_action_keyEquivalent(
                            mtm.alloc(),
                            &ns_str(s.menu_delete_with_file),
                            Some(sel!(onCtxDeleteWithFile:)),
                            &ns_str(""),
                        );
                        del_all.setTarget(Some(target));
                        menu.addItem(&del_all);
                    }
                }

                NSMenu::popUpContextMenu_withEvent_forView(&menu, event, self);
            }
        }
    }
);

impl TaskListView {
    fn new(
        mtm: MainThreadMarker,
        frame: CGRect,
        shared: Arc<SharedUi>,
        delegate_ptr: usize,
        on_refresh: Box<dyn Fn()>,
        on_drop_url: Box<dyn Fn(String)>,
    ) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(TaskListIvars::default());
        let view: Retained<Self> = unsafe { msg_send![super(this), initWithFrame: frame] };
        let _ = view.ivars().shared.set(shared);
        view.ivars().delegate_ptr.set(delegate_ptr);
        let _ = view.ivars().on_refresh.set(on_refresh);
        let _ = view.ivars().on_drop_url.set(on_drop_url);
        let drag_types = unsafe {
            NSArray::from_slice(&[
                NSPasteboardTypeFileURL,
                NSPasteboardTypeURL,
                NSPasteboardTypeString,
            ])
        };
        view.registerForDraggedTypes(&drag_types);
        view
    }

    fn desired_height(&self, min_h: CGFloat) -> CGFloat {
        let Some(shared) = self.ivars().shared.get() else {
            return min_h;
        };
        let snap = shared.cached_snapshot.borrow();
        let filter = *shared.filter.borrow();
        let mut h: CGFloat = 32.0;
        for t in snap
            .tasks
            .iter()
            .filter(|t| filter.matches(t, &shared.query.borrow()))
        {
            h += CGFloat::from(card_layout(t).height) + CARD_GAP_Y;
        }
        h.max(min_h)
    }
}

// ---------- Root App Controller / Delegate ----------

struct AppDelegateIvars {
    shared: OnceCell<Arc<SharedUi>>,
    start_instant: Cell<Option<Instant>>,
    last_seen_ver: Cell<u64>,
    window: OnceCell<Retained<NSWindow>>,
    status_item: OnceCell<Retained<NSStatusItem>>,
    status_show_item: OnceCell<Retained<NSMenuItem>>,
    status_new_item: OnceCell<Retained<NSMenuItem>>,
    status_pause_item: OnceCell<Retained<NSMenuItem>>,
    status_resume_item: OnceCell<Retained<NSMenuItem>>,
    status_quit_item: OnceCell<Retained<NSMenuItem>>,
    sidebar_effect: OnceCell<Retained<NSVisualEffectView>>,
    sidebar: OnceCell<Retained<SidebarView>>,
    toolbar: OnceCell<Retained<ToolbarView>>,
    scroll: OnceCell<Retained<NSScrollView>>,
    task_list: OnceCell<Retained<TaskListView>>,
    add_panel: RefCell<Option<AddModalHandles>>,
    search: OnceCell<Retained<NSSearchField>>,
    settings_panel: RefCell<Option<SettingsModalHandles>>,
    about_panel: RefCell<Option<Retained<NSPanel>>>,
    update_button: RefCell<Option<Retained<NSButton>>>,
    ext_panel: RefCell<Option<ExtGuideHandles>>,
}

struct ExtGuideHandles {
    panel: Retained<NSPanel>,
    status_label: Retained<NSTextField>,
    copy_path_btn: Option<Retained<NSButton>>,
}

struct AddModalHandles {
    panel: Retained<NSPanel>,
    top: Retained<NSView>,
    advanced: Retained<NSView>,
    toggle: Retained<NSButton>,
    summary: Retained<NSTextField>,
    start: Retained<NSButton>,
    url_field: Retained<NSTextView>,
    headers_field: Retained<NSTextView>,
    dir_field: Retained<NSTextField>,
    name_label: Retained<NSTextField>,
    name_field: Retained<NSTextField>,
    threads_field: Retained<NSTextField>,
    thread_label: Retained<NSTextField>,
    lang: Language,
}

impl AddModalHandles {
    fn refresh(&self) {
        let preview = Batch::parse(&self.url_field.string().to_string(), self.lang).preview;
        self.summary
            .setStringValue(&ns_str(&preview.hint(self.lang)));
        let color = if preview.invalid > 0 {
            NSColor::systemOrangeColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        self.summary.setTextColor(Some(&color));
        self.start.setTitle(&ns_str(&preview.button(self.lang)));
        self.start.setEnabled(preview.valid > 0);
        self.name_label.setHidden(preview.batch());
        self.name_field.setHidden(preview.batch());
        let x = if preview.batch() { 0.0 } else { 362.0 };
        self.threads_field.setFrameOrigin(CGPoint::new(x, 96.0));
        self.thread_label.setFrameOrigin(CGPoint::new(x, 124.0));
    }

    fn expand(&self, expanded: bool) {
        if expanded != self.advanced.isHidden() {
            return;
        }
        let extra = self.advanced.frame().size.height;
        let delta = if expanded { extra } else { -extra };
        let mut frame = self.panel.frame();
        frame.origin.y -= delta;
        frame.size.height += delta;
        if !expanded {
            self.panel.makeFirstResponder(Some(&self.url_field));
        }
        self.panel.setFrame_display(frame, true);
        self.top.setFrameOrigin(CGPoint::new(
            22.0,
            60.0 + if expanded { extra } else { 0.0 },
        ));
        self.advanced.setHidden(!expanded);
        let title = localized(self.lang, "高级选项", "Advanced options");
        self.toggle.setTitle(&ns_str(&format!(
            "{} {title}",
            if expanded { "▾" } else { "▸" }
        )));
    }
}

struct SettingsModalHandles {
    panel: Retained<NSPanel>,
    dir_field: Retained<NSTextField>,
    threads_field: Retained<NSTextField>,
    concurrent_field: Retained<NSTextField>,
    speed_field: Retained<NSTextField>,
    proxy_field: Retained<NSTextField>,
    hf_token_field: Retained<NSSecureTextField>,
    hf_cap_field: Retained<NSTextField>,
    media_status_label: Retained<NSTextField>,
    media_tools_btn: Retained<NSButton>,
    bridge_enable_btn: Retained<NSButton>,
    bridge_port_field: Retained<NSTextField>,
    theme_system_btn: Retained<NSButton>,
    theme_light_btn: Retained<NSButton>,
    theme_dark_btn: Retained<NSButton>,
    close_min_btn: Retained<NSButton>,
    close_quit_btn: Retained<NSButton>,
    lang_zh_btn: Retained<NSButton>,
    lang_en_btn: Retained<NSButton>,
}

impl Default for AppDelegateIvars {
    fn default() -> Self {
        Self {
            shared: OnceCell::new(),
            start_instant: Cell::new(None),
            last_seen_ver: Cell::new(0),
            window: OnceCell::new(),
            status_item: OnceCell::new(),
            status_show_item: OnceCell::new(),
            status_new_item: OnceCell::new(),
            status_pause_item: OnceCell::new(),
            status_resume_item: OnceCell::new(),
            status_quit_item: OnceCell::new(),
            sidebar_effect: OnceCell::new(),
            sidebar: OnceCell::new(),
            toolbar: OnceCell::new(),
            scroll: OnceCell::new(),
            task_list: OnceCell::new(),
            add_panel: RefCell::new(None),
            search: OnceCell::new(),
            settings_panel: RefCell::new(None),
            about_panel: RefCell::new(None),
            update_button: RefCell::new(None),
            ext_panel: RefCell::new(None),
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

    unsafe impl NSTextViewDelegate for AppDelegate {}

    unsafe impl NSTextDelegate for AppDelegate {
        #[unsafe(method(textDidChange:))]
        fn text_did_change(&self, _note: &NSNotification) {
            if let Some(h) = self.ivars().add_panel.borrow().as_ref() {
                h.refresh();
            }
        }
    }

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _notification: &NSNotification) {
            let mtm = MainThreadMarker::from(self);
            if let Some(shared) = self.ivars().shared.get() {
                shared
                    .delegate_addr
                    .store(self as *const Self as usize, Ordering::Release);
                apply_app_theme(mtm, shared.manager.config().theme);
            }
            self.setup_menus(mtm);
            self.setup_status_bar(mtm);
            self.setup_main_window(mtm);

            if let (Some(t0), Some(shared)) =
                (self.ivars().start_instant.get(), self.ivars().shared.get())
            {
                shared.startup_ms.set(t0.elapsed().as_secs_f64() * 1000.0);
                shared.updater.check(&shared.manager, false);
                shared.bump();
            }
            self.on_engine_wake(sel!(onEngineWake:), None);
            self.redraw_all();
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn should_handle_reopen(&self, _sender: &NSApplication, has_visible: bool) -> bool {
            if !has_visible {
                self.show_main_window();
            }
            true
        }

        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn should_terminate_after_last_window_closed(&self, _sender: &NSApplication) -> bool {
            if let Some(shared) = self.ivars().shared.get() {
                if shared.force_quitting.get() {
                    true
                } else {
                    !shared.manager.config().minimize_to_tray
                }
            } else {
                true
            }
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _notification: &NSNotification) {
            if let Some(shared) = self.ivars().shared.get() {
                shared.delegate_addr.store(0, Ordering::Release);
                shared.manager.shutdown();
            }
        }
    }

    unsafe impl NSWindowDelegate for AppDelegate {
        #[unsafe(method(windowDidResize:))]
        fn window_did_resize(&self, _notification: &NSNotification) {
            self.layout_views();
        }

        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, sender: &NSWindow) -> bool {
            if let Some(shared) = self.ivars().shared.get() {
                if shared.force_quitting.get() {
                    true
                } else {
                    match shared.manager.close_decision() {
                        CloseDecision::Minimize => {
                            // Hide cleanly to Menu Bar / Dock without terminating!
                            sender.orderOut(None);
                            false
                        }
                        CloseDecision::QuitDirectly => {
                            self.close_modals();
                            shared.force_quitting.set(true);
                            true
                        }
                        CloseDecision::ConfirmQuit => {
                            let mtm = MainThreadMarker::from(self);
                            if self.confirm_quit_dialog(mtm, shared) {
                                self.close_modals();
                                shared.force_quitting.set(true);
                                true
                            } else {
                                false
                            }
                        }
                    }
                }
            } else {
                true
            }
        }
    }

    impl AppDelegate {
        /// Event-driven main-thread wakeup (0.0% idle CPU, replaces permanent 150ms NSTimer!).
        #[unsafe(method(onEngineWake:))]
        fn on_engine_wake(&self, _sender: Option<&AnyObject>) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            shared.refresh_queued.store(false, Ordering::Release);
            if shared.updater.drain(&shared.manager, |message, ask| {
                let lang = shared.manager.config().language;
                let alert = NSAlert::new(MainThreadMarker::from(self));
                alert.setMessageText(&ns_str(localized(lang, "BoltDL 软件更新", "BoltDL Update")));
                alert.setInformativeText(&ns_str(message));
                if ask {
                    alert.addButtonWithTitle(&ns_str(localized(lang, "下载并校验", "Download and verify")));
                    alert.addButtonWithTitle(&ns_str(localized(lang, "稍后", "Later")));
                }
                alert.runModal() == NSAlertFirstButtonReturn
            }) {
                self.refresh_update_button(shared);
            }
            crate::picker::drain(&shared.manager, |request, zh| {
                self.show_main_window();
                picker::show(MainThreadMarker::from(self), request, zh)
            });
            if shared.refresh_if_needed(&self.ivars().last_seen_ver) {
                self.redraw_all();
            }
        }

        #[unsafe(method(onQuitApp:))]
        fn on_quit_app(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            if let Some(shared) = self.ivars().shared.get() {
                if shared.manager.has_active_tasks() && !self.confirm_quit_dialog(mtm, shared) {
                    return;
                }
                shared.force_quitting.set(true);
            }
            self.close_modals();
            NSApplication::sharedApplication(mtm).terminate(None);
        }

        #[unsafe(method(onNewDownload:))]
        fn on_new_download(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            self.show_main_window();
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

        #[unsafe(method(onFindTask:))]
        fn on_find_task(&self, _sender: Option<&AnyObject>) {
            if let (Some(window), Some(search)) = (self.ivars().window.get(), self.ivars().search.get()) {
                if window.isKeyWindow() {
                    window.makeFirstResponder(Some(search));
                    unsafe { search.selectText(None) };
                }
            }
        }

        #[unsafe(method(onSearch:))]
        fn on_search(&self, sender: &NSSearchField) {
            if let Some(shared) = self.ivars().shared.get() {
                *shared.query.borrow_mut() = sender.stringValue().to_string().trim().to_lowercase();
                self.redraw_all();
                if let Some(list) = self.ivars().task_list.get() {
                    list.scrollPoint(CGPoint::new(0.0, 0.0));
                }
            }
        }

        #[unsafe(method(onOpenSettings:))]
        fn on_open_settings(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            self.show_main_window();
            self.open_settings_modal(mtm);
        }

        #[unsafe(method(onOpenAbout:))]
        fn on_open_about(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            self.show_main_window();
            self.open_about_modal(mtm);
        }

        #[unsafe(method(onAboutOpenGitHub:))]
        fn on_about_open_github(&self, _sender: Option<&AnyObject>) {
            open_url(GITHUB_REPO_URL);
        }

        #[unsafe(method(onAboutCheckUpdates:))]
        fn on_about_check_updates(&self, _sender: Option<&AnyObject>) {
            if let Some(shared) = self.ivars().shared.get() {
                shared.updater.check(&shared.manager, true);
                self.refresh_update_button(shared);
            }
        }

        #[unsafe(method(onOpenExtGuide:))]
        fn on_open_ext_guide(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            self.show_main_window();
            self.open_extension_guide_modal(mtm);
        }

        #[unsafe(method(onExtExportOpen:))]
        fn on_ext_export_open(&self, _sender: Option<&AnyObject>) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let s = tr(shared.manager.config().language);
            match export_embedded_extension() {
                Ok(dir) => {
                    reveal_in_folder(&dir);
                    if let Some(h) = self.ivars().ext_panel.borrow().as_ref() {
                        h.status_label.setTextColor(Some(&accent_blue()));
                        h.status_label.setStringValue(&ns_str(&format!(
                            "{}\n{}",
                            s.ext_exported_msg,
                            dir.display()
                        )));
                    }
                }
                Err(err) => {
                    if let Some(h) = self.ivars().ext_panel.borrow().as_ref() {
                        h.status_label.setTextColor(Some(&NSColor::systemRedColor()));
                        h.status_label.setStringValue(&ns_str(&err));
                    }
                }
            }
        }

        #[unsafe(method(onExtDownloadOnline:))]
        fn on_ext_download_online(&self, _sender: Option<&AnyObject>) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let s = tr(shared.manager.config().language);
            match shared
                .manager
                .add_download(DownloadRequest::new(EXTENSION_RELEASE_ZIP_URL))
            {
                Ok(_) => {
                    shared.bump();
                    self.redraw_all();
                    if let Some(h) = self.ivars().ext_panel.borrow().as_ref() {
                        h.status_label.setTextColor(Some(&accent_blue()));
                        h.status_label.setStringValue(&ns_str(s.ext_download_queued_msg));
                    }
                }
                Err(_) => {
                    if let Some(h) = self.ivars().ext_panel.borrow().as_ref() {
                        h.status_label.setTextColor(Some(&NSColor::systemRedColor()));
                        h.status_label.setStringValue(&ns_str(s.ext_download_failed_msg));
                    }
                }
            }
        }

        #[unsafe(method(onExtCopyPath:))]
        fn on_ext_copy_path(&self, _sender: Option<&AnyObject>) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let s = tr(shared.manager.config().language);
            let dir = export_embedded_extension().unwrap_or_else(|_| extension_install_dir());
            copy_to_pasteboard(&dir.to_string_lossy());
            if let Some(h) = self.ivars().ext_panel.borrow().as_ref() {
                if let Some(btn) = &h.copy_path_btn {
                    btn.setTitle(&ns_str(s.btn_copied_path));
                }
                h.status_label.setTextColor(Some(&accent_blue()));
                h.status_label.setStringValue(&ns_str(&format!(
                    "{}\n{}",
                    s.ext_exported_msg,
                    dir.display()
                )));
            }
        }

        #[unsafe(method(onExtOpenBrowserPage:))]
        fn on_ext_open_browser_page(&self, _sender: Option<&AnyObject>) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let s = tr(shared.manager.config().language);
            match open_browser_extensions_page() {
                Ok(_) => {
                    if let Some(h) = self.ivars().ext_panel.borrow().as_ref() {
                        h.status_label.setTextColor(Some(&accent_blue()));
                        h.status_label.setStringValue(&ns_str(s.ext_opened_browser_msg));
                    }
                }
                Err(()) => {
                    copy_to_pasteboard(CHROME_EXTENSIONS_URL);
                    if let Some(h) = self.ivars().ext_panel.borrow().as_ref() {
                        h.status_label.setTextColor(Some(&NSColor::secondaryLabelColor()));
                        h.status_label.setStringValue(&ns_str(s.ext_copied_fallback_msg));
                    }
                }
            }
        }

        #[unsafe(method(onExtOpenReleases:))]
        fn on_ext_open_releases(&self, _sender: Option<&AnyObject>) {
            open_url(GITHUB_RELEASES_URL);
        }

        #[unsafe(method(onToggleLanguage:))]
        fn on_toggle_language(&self, _sender: Option<&AnyObject>) {
            if let Some(shared) = self.ivars().shared.get() {
                shared.manager.toggle_language();
                if let Some(search) = self.ivars().search.get() {
                    search.setPlaceholderString(Some(&ns_str(search_hint(shared.manager.config().language))));
                }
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
            self.show_main_window();
        }

        #[unsafe(method(onPauseAll:))]
        fn on_pause_all(&self, _sender: Option<&AnyObject>) {
            if let Some(shared) = self.ivars().shared.get() {
                shared.manager.pause_all();
                shared.bump();
                self.redraw_all();
            }
        }

        #[unsafe(method(onResumeAll:))]
        fn on_resume_all(&self, _sender: Option<&AnyObject>) {
            if let Some(shared) = self.ivars().shared.get() {
                shared.manager.resume_all();
                shared.bump();
                self.redraw_all();
            }
        }

        // ---------- Context Menu Actions ----------

        #[unsafe(method(onCtxOpenFile:))]
        fn on_ctx_open_file(&self, _sender: Option<&AnyObject>) {
            if let Some(shared) = self.ivars().shared.get() {
                if let Some(id) = shared.context_task_id.get() {
                    if let Some(t) = shared.manager.get_task(id) {
                        open_file(&t.final_path);
                    }
                }
            }
        }

        #[unsafe(method(onCtxReveal:))]
        fn on_ctx_reveal(&self, _sender: Option<&AnyObject>) {
            if let Some(shared) = self.ivars().shared.get() {
                if let Some(id) = shared.context_task_id.get() {
                    if let Some(t) = shared.manager.get_task(id) {
                        reveal_task_in_folder(&t);
                    }
                }
            }
        }

        #[unsafe(method(onCtxCopyUrl:))]
        fn on_ctx_copy_url(&self, _sender: Option<&AnyObject>) {
            if let Some(shared) = self.ivars().shared.get() {
                if let Some(id) = shared.context_task_id.get() {
                    if let Some(t) = shared.manager.get_task(id) {
                        copy_to_pasteboard(&t.url);
                    }
                }
            }
        }

        #[unsafe(method(onCtxUpdateUrl:))]
        fn on_ctx_update_url(&self, _sender: Option<&AnyObject>) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let Some(id) = shared.context_task_id.get() else {
                return;
            };
            let Some(task) = shared.manager.get_task(id) else {
                return;
            };

            let mtm = MainThreadMarker::from(self);
            let s = tr(shared.manager.config().language);
            let alert = NSAlert::new(mtm);
            alert.setAlertStyle(NSAlertStyle::Informational);
            alert.setMessageText(&ns_str(s.modal_update_url_title));
            alert.setInformativeText(&ns_str(s.modal_update_url_prompt));
            alert.addButtonWithTitle(&ns_str(s.btn_save));
            alert.addButtonWithTitle(&ns_str(s.btn_close));

            let input = NSTextField::initWithFrame(
                mtm.alloc(),
                CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(360.0, 26.0)),
            );
            let prefill = read_pasteboard_download(&NSPasteboard::generalPasteboard())
                .unwrap_or(task.url);
            input.setStringValue(&ns_str(&prefill));
            alert.setAccessoryView(Some(&input));

            if alert.runModal() == NSAlertFirstButtonReturn {
                let raw = input.stringValue().to_string();
                if shared.manager.update_task_url(id, &raw).is_ok() {
                    shared.bump();
                    self.redraw_all();
                }
            }
        }

        #[unsafe(method(onCtxOpenInBrowser:))]
        fn on_ctx_open_in_browser(&self, _sender: Option<&AnyObject>) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let Some(id) = shared.context_task_id.get() else {
                return;
            };
            if let Some(task) = shared.manager.get_task(id) {
                if task.url.starts_with("http://") || task.url.starts_with("https://") {
                    open_url(&task.url);
                }
            }
        }

        #[unsafe(method(onSettingsInstallMediaTools:))]
        fn on_settings_install_media_tools(&self, _sender: Option<&AnyObject>) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            if shared.manager.media_tools_install_state().installing {
                return;
            }
            let cfg = shared.manager.config();
            let s = tr(cfg.language);
            let force_update = shared.manager.media_tools_status().is_ready();
            if let Some(h) = self.ivars().settings_panel.borrow().as_ref() {
                h.media_status_label
                    .setStringValue(&ns_str(s.status_installing_tools));
                h.media_tools_btn.setEnabled(false);
            }
            let mgr = shared.manager.clone();
            mgr.runtime_handle().spawn(async move {
                let _ = mgr.install_media_tools_async(force_update).await;
            });
        }

        #[unsafe(method(onCtxViewError:))]
        fn on_ctx_view_error(&self, _sender: Option<&AnyObject>) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let Some(id) = shared.context_task_id.get() else {
                return;
            };
            let Some(task) = shared.manager.get_task(id) else {
                return;
            };
            if let TaskStatus::Failed(err) = task.status {
                let mtm = MainThreadMarker::from(self);
                let alert = NSAlert::new(mtm);
                alert.setAlertStyle(NSAlertStyle::Warning);
                alert.setMessageText(&ns_str(&task.filename));
                alert.setInformativeText(&ns_str(&format!("{err}\n\nURL: {}", task.url)));
                alert.runModal();
            }
        }

        #[unsafe(method(onCtxDeleteRecord:))]
        fn on_ctx_delete_record(&self, _sender: Option<&AnyObject>) {
            if let Some(shared) = self.ivars().shared.get() {
                if let Some(id) = shared.context_task_id.get() {
                    let _ = shared.manager.remove(id, false);
                    shared.bump();
                    self.redraw_all();
                }
            }
        }

        #[unsafe(method(onCtxDeleteWithFile:))]
        fn on_ctx_delete_with_file(&self, _sender: Option<&AnyObject>) {
            let Some(shared) = self.ivars().shared.get() else {
                return;
            };
            let Some(id) = shared.context_task_id.get() else {
                return;
            };
            let mtm = MainThreadMarker::from(self);
            let s = tr(shared.manager.config().language);
            let alert = NSAlert::new(mtm);
            alert.setAlertStyle(NSAlertStyle::Warning);
            alert.setMessageText(&ns_str(s.confirm_delete_file_title));
            alert.setInformativeText(&ns_str(s.confirm_delete_file_msg));
            alert.addButtonWithTitle(&ns_str(s.btn_delete));
            alert.addButtonWithTitle(&ns_str(s.btn_close));
            if alert.runModal() == NSAlertFirstButtonReturn {
                let _ = shared.manager.remove(id, true);
                shared.bump();
                self.redraw_all();
            }
        }

        // ---------- Modal Handlers ----------

        #[unsafe(method(onAddPickTorrent:))]
        fn on_add_pick_torrent(&self, _sender: Option<&AnyObject>) {
            let mtm = MainThreadMarker::from(self);
            if let Some(path) = pick_torrent_file(mtm) {
                if let Some(h) = self.ivars().add_panel.borrow().as_ref() {
                    h.url_field.setString(&ns_str(&path.to_string_lossy()));
                    h.refresh();
                }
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

        #[unsafe(method(onAddAdvanced:))]
        fn on_add_advanced(&self, _sender: Option<&AnyObject>) {
            if let Some(h) = self.ivars().add_panel.borrow().as_ref() {
                h.expand(h.advanced.isHidden());
            }
        }

        #[unsafe(method(onAddConfirm:))]
        fn on_add_confirm(&self, _sender: Option<&AnyObject>) {
            let Some(shared) = self.ivars().shared.get() else { return };
            let result = {
                let handles = self.ivars().add_panel.borrow();
                let Some(h) = handles.as_ref() else { return };
                let threads = h.threads_field.stringValue().to_string();
                let batch = Batch::parse(&h.url_field.string().to_string(), h.lang);
                let multiple = batch.preview.batch();
                let result = batch.submit(h.lang, &h.dir_field.stringValue().to_string(),
                    &h.name_field.stringValue().to_string(), &threads,
                    &h.headers_field.string().to_string(), |req| shared.manager.add_download(req).is_ok());
                if let Err(err) = &result {
                    if !matches!(threads.trim().parse::<usize>(), Ok(1..=32)) {
                        h.expand(true);
                    } else {
                        h.url_field.setString(&ns_str(&err.remaining));
                        if multiple { h.name_field.setStringValue(&ns_str("")); }
                        h.refresh();
                    }
                }
                result
            };
            shared.bump();
            self.redraw_all();
            match result {
                Ok(()) => {
                    if let Some(h) = self.ivars().add_panel.borrow_mut().take() {
                        h.panel.close();
                    }
                }
                Err(err) => {
                    let alert = NSAlert::new(MainThreadMarker::from(self));
                    alert.setAlertStyle(NSAlertStyle::Warning);
                    alert.setMessageText(&ns_str(&err.message));
                    alert.runModal();
                }
            }
        }

        #[unsafe(method(onAddCancel:))]
        fn on_add_cancel(&self, _sender: Option<&AnyObject>) {
            if let Some(h) = self.ivars().add_panel.borrow_mut().take() {
                h.panel.close();
            }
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

        #[unsafe(method(onSettingsCloseMin:))]
        fn on_settings_close_min(&self, _sender: Option<&AnyObject>) {
            if let Some(h) = self.ivars().settings_panel.borrow().as_ref() {
                h.close_min_btn.setState(NSControlStateValueOn);
                h.close_quit_btn.setState(NSControlStateValueOff);
            }
        }

        #[unsafe(method(onSettingsCloseQuit:))]
        fn on_settings_close_quit(&self, _sender: Option<&AnyObject>) {
            if let Some(h) = self.ivars().settings_panel.borrow().as_ref() {
                h.close_min_btn.setState(NSControlStateValueOff);
                h.close_quit_btn.setState(NSControlStateValueOn);
            }
        }

        #[unsafe(method(onSettingsSave:))]
        fn on_settings_save(&self, _sender: Option<&AnyObject>) {
            let handles = self.ivars().settings_panel.borrow_mut().take();
            if let (Some(h), Some(shared)) = (handles, self.ivars().shared.get()) {
                let mut cfg = shared.manager.config();
                let lang = cfg.language;
                let report = |message: &str| {
                    let alert = NSAlert::new(MainThreadMarker::from(self));
                    alert.setMessageText(&ns_str(tr(lang).modal_settings_title));
                    alert.setInformativeText(&ns_str(message));
                    alert.runModal();
                };
                let fields = DownloadSettings {
                    dir: &h.dir_field.stringValue().to_string(),
                    threads: &h.threads_field.stringValue().to_string(),
                    concurrent: &h.concurrent_field.stringValue().to_string(),
                    speed: &h.speed_field.stringValue().to_string(),
                    port: &h.bridge_port_field.stringValue().to_string(),
                    hf_cap: &h.hf_cap_field.stringValue().to_string(),
                };
                if let Err(message) = fields.apply(&mut cfg) {
                    *self.ivars().settings_panel.borrow_mut() = Some(h);
                    report(message);
                    return;
                }
                let proxy = h.proxy_field.stringValue().to_string();
                cfg.proxy_url = if proxy.trim().is_empty() {
                    None
                } else {
                    Some(proxy.trim().to_string())
                };
                let hf_tok = h.hf_token_field.stringValue().to_string();
                cfg.hf_token = if hf_tok.trim().is_empty() {
                    None
                } else {
                    Some(hf_tok.trim().to_string())
                };
                cfg.browser_bridge_enabled = h.bridge_enable_btn.state() == NSControlStateValueOn;
                cfg.theme = if h.theme_light_btn.state() == NSControlStateValueOn {
                    ThemeMode::Light
                } else if h.theme_dark_btn.state() == NSControlStateValueOn {
                    ThemeMode::Dark
                } else {
                    ThemeMode::System
                };
                cfg.minimize_to_tray = h.close_min_btn.state() == NSControlStateValueOn;
                cfg.language = if h.lang_en_btn.state() == NSControlStateValueOn {
                    Language::EnUs
                } else {
                    Language::ZhCn
                };
                let applied_theme = cfg.theme;
                let language = cfg.language;
                if shared.manager.update_config(cfg).is_err() {
                    *self.ivars().settings_panel.borrow_mut() = Some(h);
                    report(localized(lang, "保存失败，请检查代理地址和配置文件权限。", "Cannot save. Check the proxy address and config file permissions."));
                    return;
                }
                if let Some(search) = self.ivars().search.get() {
                    search.setPlaceholderString(Some(&ns_str(search_hint(language))));
                }
                h.panel.close();
                let mtm = MainThreadMarker::from(self);
                apply_app_theme(mtm, applied_theme);
                shared.bump();
                self.redraw_all();
            }
        }

        #[unsafe(method(onSettingsCancel:))]
        fn on_settings_cancel(&self, _sender: Option<&AnyObject>) {
            if let Some(h) = self.ivars().settings_panel.borrow_mut().take() {
                h.panel.close();
            }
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

    fn close_modals(&self) {
        if let Some(h) = self.ivars().add_panel.borrow_mut().take() {
            h.panel.close();
        }
        if let Some(h) = self.ivars().settings_panel.borrow_mut().take() {
            h.panel.close();
        }
        if let Some(h) = self.ivars().ext_panel.borrow_mut().take() {
            h.panel.close();
        }
    }

    fn show_main_window(&self) {
        let mtm = MainThreadMarker::from(self);
        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        if let Some(win) = self.ivars().window.get() {
            if win.isMiniaturized() {
                win.deminiaturize(None);
            }
            win.makeKeyAndOrderFront(None);
        }
    }

    fn confirm_quit_dialog(&self, mtm: MainThreadMarker, shared: &SharedUi) -> bool {
        let lang = shared.manager.config().language;
        let s = tr(lang);
        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&ns_str(s.confirm_quit_title));
        alert.setInformativeText(&ns_str(s.confirm_quit_message));
        alert.addButtonWithTitle(&ns_str(s.btn_quit_confirm));
        alert.addButtonWithTitle(&ns_str(s.btn_close));
        alert.runModal() == NSAlertFirstButtonReturn
    }

    /// Native macOS Menu Bar live speed indicator (`NSStatusItem`).
    fn setup_status_bar(&self, mtm: MainThreadMarker) {
        let status_bar = NSStatusBar::systemStatusBar();
        let item = status_bar.statusItemWithLength(NS_VARIABLE_STATUS_ITEM_LENGTH);
        if let Some(btn) = item.button(mtm) {
            let font =
                NSFont::monospacedDigitSystemFontOfSize_weight(12.0, unsafe { NSFontWeightMedium });
            btn.setFont(Some(&font));
            let icon = create_menubar_icon();
            btn.setImage(Some(&icon));
            btn.setImagePosition(NSCellImagePosition::ImageOnly);
            btn.setImageHugsTitle(true);
            btn.setTitle(&ns_str(""));
        }

        let menu = NSMenu::new(mtm);
        unsafe {
            let show_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Show Window"),
                Some(sel!(onShowWindow:)),
                &ns_str(""),
            );
            show_item.setTarget(Some(self));
            menu.addItem(&show_item);

            let new_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("New Download"),
                Some(sel!(onNewDownload:)),
                &ns_str(""),
            );
            new_item.setTarget(Some(self));
            menu.addItem(&new_item);

            menu.addItem(&NSMenuItem::separatorItem(mtm));

            let pause_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Pause All"),
                Some(sel!(onPauseAll:)),
                &ns_str(""),
            );
            pause_item.setTarget(Some(self));
            menu.addItem(&pause_item);

            let resume_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Resume All"),
                Some(sel!(onResumeAll:)),
                &ns_str(""),
            );
            resume_item.setTarget(Some(self));
            menu.addItem(&resume_item);

            menu.addItem(&NSMenuItem::separatorItem(mtm));

            let quit_item = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Quit BoltDL"),
                Some(sel!(onQuitApp:)),
                &ns_str(""),
            );
            quit_item.setTarget(Some(self));
            menu.addItem(&quit_item);

            let _ = self.ivars().status_show_item.set(show_item);
            let _ = self.ivars().status_new_item.set(new_item);
            let _ = self.ivars().status_pause_item.set(pause_item);
            let _ = self.ivars().status_resume_item.set(resume_item);
            let _ = self.ivars().status_quit_item.set(quit_item);
        }

        item.setMenu(Some(&menu));
        let _ = self.ivars().status_item.set(item);
    }

    fn update_status_bar(&self, mtm: MainThreadMarker, snap: &EngineSnapshot) {
        let s = tr(snap.config.language);
        if let Some(item) = self.ivars().status_item.get() {
            if let Some(btn) = item.button(mtm) {
                if snap.active_count > 0 {
                    btn.setImagePosition(NSCellImagePosition::ImageLeft);
                    btn.setTitle(&ns_str(&format!(" {}", format_speed(snap.total_speed_bps))));
                } else {
                    btn.setImagePosition(NSCellImagePosition::ImageOnly);
                    btn.setTitle(&ns_str(""));
                }
            }
        }
        if let Some(it) = self.ivars().status_show_item.get() {
            it.setTitle(&ns_str(s.tray_show));
        }
        if let Some(it) = self.ivars().status_new_item.get() {
            it.setTitle(&ns_str(s.btn_new_download));
        }
        if let Some(it) = self.ivars().status_pause_item.get() {
            it.setTitle(&ns_str(s.btn_pause_all));
        }
        if let Some(it) = self.ivars().status_resume_item.get() {
            it.setTitle(&ns_str(s.btn_resume_all));
        }
        if let Some(it) = self.ivars().status_quit_item.get() {
            it.setTitle(&ns_str(s.tray_quit));
        }
    }

    fn setup_menus(&self, mtm: MainThreadMarker) {
        let app = NSApplication::sharedApplication(mtm);
        let main_menu = NSMenu::new(mtm);

        let app_item = NSMenuItem::new(mtm);
        main_menu.addItem(&app_item);
        let app_menu = NSMenu::new(mtm);
        unsafe {
            let about = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("About BoltDL / 关于 BoltDL"),
                Some(sel!(onOpenAbout:)),
                &ns_str(""),
            );
            about.setTarget(Some(self));
            app_menu.addItem(&about);

            app_menu.addItem(&NSMenuItem::separatorItem(mtm));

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
                Some(sel!(onQuitApp:)),
                &ns_str("q"),
            );
            quit.setTarget(Some(self));
            app_menu.addItem(&quit);
        }
        app_item.setSubmenu(Some(&app_menu));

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
                &ns_str("Close Window / 关闭窗口"),
                Some(sel!(performClose:)),
                &ns_str("w"),
            );
            file_menu.addItem(&close_item);
        }
        file_item.setSubmenu(Some(&file_menu));

        let edit_item = NSMenuItem::new(mtm);
        main_menu.addItem(&edit_item);
        let edit_menu = NSMenu::initWithTitle(mtm.alloc(), &ns_str("Edit"));
        unsafe {
            let find = NSMenuItem::initWithTitle_action_keyEquivalent(
                mtm.alloc(),
                &ns_str("Find Task / 搜索任务"),
                Some(sel!(onFindTask:)),
                &ns_str("f"),
            );
            find.setTarget(Some(self));
            edit_menu.addItem(&find);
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

    fn setup_main_window(&self, mtm: MainThreadMarker) {
        let shared = self.ivars().shared.get().unwrap().clone();
        let rect = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(920.0, 590.0));
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable
            | NSWindowStyleMask::FullSizeContentView;

        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                mtm.alloc(),
                rect,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        window.setTitle(&ns_str("BoltDL"));
        window.setTitlebarAppearsTransparent(true);
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        window.setMovableByWindowBackground(true);
        window.setMinSize(CGSize::new(720.0, 490.0));
        window.setDelegate(Some(ProtocolObject::from_ref(self)));
        window.center();

        let content = window.contentView().expect("contentView");

        let sidebar_effect = NSVisualEffectView::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(SIDEBAR_W, 590.0)),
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
        let on_about = Box::new(move || unsafe {
            let del = &*(self_ptr as *const AppDelegate);
            let mtm = MainThreadMarker::from(del);
            del.open_about_modal(mtm);
        });
        let on_refresh_1 = Box::new(move || unsafe {
            let del = &*(self_ptr as *const AppDelegate);
            del.redraw_all();
        });
        let sidebar = SidebarView::new(
            mtm,
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(SIDEBAR_W, 590.0)),
            shared.clone(),
            on_settings,
            on_about,
            on_refresh_1,
        );
        let search = NSSearchField::initWithFrame(
            mtm.alloc(),
            CGRect::new(
                CGPoint::new(12.0, 92.0),
                CGSize::new(SIDEBAR_W - 24.0, 25.0),
            ),
        );
        search.setPlaceholderString(Some(&ns_str(search_hint(shared.manager.config().language))));
        search.setSendsSearchStringImmediately(true);
        unsafe {
            search.setTarget(Some(self));
            search.setAction(Some(sel!(onSearch:)));
        }
        sidebar.addSubview(&search);
        let _ = self.ivars().search.set(search);
        sidebar_effect.addSubview(&sidebar);
        content.addSubview(&sidebar_effect);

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
            CGRect::new(
                CGPoint::new(SIDEBAR_W, 590.0 - TOOLBAR_H),
                CGSize::new(920.0 - SIDEBAR_W, TOOLBAR_H),
            ),
            shared.clone(),
            on_new_dl,
            on_refresh_2,
        );
        content.addSubview(&toolbar);

        let scroll = NSScrollView::initWithFrame(
            mtm.alloc(),
            CGRect::new(
                CGPoint::new(SIDEBAR_W, 0.0),
                CGSize::new(920.0 - SIDEBAR_W, 590.0 - TOOLBAR_H),
            ),
        );
        scroll.setHasVerticalScroller(true);
        scroll.setDrawsBackground(true);
        scroll.setBackgroundColor(&NSColor::windowBackgroundColor());

        let on_refresh_3 = Box::new(move || unsafe {
            let del = &*(self_ptr as *const AppDelegate);
            del.redraw_all();
        });
        let on_drop_url = Box::new(move |dropped: String| unsafe {
            let del = &*(self_ptr as *const AppDelegate);
            let mtm = MainThreadMarker::from(del);
            del.open_add_modal(mtm, Some(dropped));
        });
        let task_list = TaskListView::new(
            mtm,
            CGRect::new(
                CGPoint::new(0.0, 0.0),
                CGSize::new(920.0 - SIDEBAR_W, 590.0 - TOOLBAR_H),
            ),
            shared,
            self_ptr,
            on_refresh_3,
            on_drop_url,
        );
        scroll.setDocumentView(Some(&task_list));
        content.addSubview(&scroll);

        let _ = self.ivars().sidebar_effect.set(sidebar_effect);
        let _ = self.ivars().sidebar.set(sidebar);
        let _ = self.ivars().toolbar.set(toolbar);
        let _ = self.ivars().scroll.set(scroll);
        let _ = self.ivars().task_list.set(task_list);
        let _ = self.ivars().window.set(window);

        self.layout_views();

        let app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        if let Some(w) = self.ivars().window.get() {
            w.makeKeyAndOrderFront(None);
            w.makeFirstResponder(None);
        }
    }

    fn layout_views(&self) {
        let Some(win) = self.ivars().window.get() else {
            return;
        };
        let Some(content) = win.contentView() else {
            return;
        };
        let bounds = content.bounds();
        let w = bounds.size.width;
        let h = bounds.size.height;
        let right_w = (w - SIDEBAR_W).max(200.0);
        let list_h = (h - TOOLBAR_H).max(120.0);

        if let Some(se) = self.ivars().sidebar_effect.get() {
            se.setFrame(CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(SIDEBAR_W, h)));
        }
        if let Some(sb) = self.ivars().sidebar.get() {
            sb.setFrame(CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(SIDEBAR_W, h)));
        }
        if let Some(tb) = self.ivars().toolbar.get() {
            tb.setFrame(CGRect::new(
                CGPoint::new(SIDEBAR_W, h - TOOLBAR_H),
                CGSize::new(right_w, TOOLBAR_H),
            ));
        }
        if let Some(sc) = self.ivars().scroll.get() {
            sc.setFrame(CGRect::new(
                CGPoint::new(SIDEBAR_W, 0.0),
                CGSize::new(right_w, list_h),
            ));
        }
        if let Some(tl) = self.ivars().task_list.get() {
            let doc_h = tl.desired_height(list_h);
            tl.setFrame(CGRect::new(
                CGPoint::new(0.0, 0.0),
                CGSize::new(right_w, doc_h),
            ));
        }
    }

    fn update_settings_media_status(&self) {
        let Some(shared) = self.ivars().shared.get() else {
            return;
        };
        let panel_ref = self.ivars().settings_panel.borrow();
        let Some(h) = panel_ref.as_ref() else {
            return;
        };
        let cfg = shared.manager.config();
        let s = tr(cfg.language);
        let ist = shared.manager.media_tools_install_state();
        if ist.installing {
            let text = if ist.speed_bps > 0 {
                format!(
                    "{} {}% · {}",
                    s.status_installing_tools,
                    ist.percent,
                    format_speed(ist.speed_bps)
                )
            } else if ist.percent > 1 {
                format!("{} {}%", s.status_installing_tools, ist.percent)
            } else {
                s.status_installing_tools.to_string()
            };
            h.media_status_label.setStringValue(&ns_str(&text));
            h.media_tools_btn.setEnabled(false);
        } else {
            let tools_ready = shared.manager.media_tools_status().is_ready();
            h.media_tools_btn.setEnabled(true);
            h.media_tools_btn.setTitle(&ns_str(if tools_ready {
                s.btn_update_media_tools
            } else {
                s.btn_install_media_tools
            }));
            if tools_ready {
                h.media_status_label
                    .setStringValue(&ns_str(s.media_tools_ready));
            } else if let Some(ref err) = ist.last_error {
                let short: String = err.chars().take(64).collect();
                h.media_status_label
                    .setStringValue(&ns_str(&format!("✗ {short}")));
            } else {
                h.media_status_label
                    .setStringValue(&ns_str(s.media_tools_missing));
            }
        }
    }

    fn redraw_all(&self) {
        if let Some(shared) = self.ivars().shared.get() {
            let mtm = MainThreadMarker::from(self);
            let snap = shared.cached_snapshot.borrow();
            self.update_status_bar(mtm, &snap);
        }
        self.update_settings_media_status();

        // Skip view rasterization work while window is hidden in menu bar!
        if let Some(win) = self.ivars().window.get() {
            if !win.isVisible() {
                return;
            }
        }

        self.layout_views();
        if let Some(se) = self.ivars().sidebar_effect.get() {
            se.setNeedsDisplay(true);
        }
        if let Some(sb) = self.ivars().sidebar.get() {
            sb.setNeedsDisplay(true);
        }
        if let Some(tb) = self.ivars().toolbar.get() {
            tb.setNeedsDisplay(true);
        }
        if let Some(sc) = self.ivars().scroll.get() {
            sc.setNeedsDisplay(true);
        }
        if let Some(tl) = self.ivars().task_list.get() {
            tl.setNeedsDisplay(true);
        }
    }

    fn trigger_quick_paste(&self, mtm: MainThreadMarker) {
        let clip = read_pasteboard_download(&NSPasteboard::generalPasteboard());
        self.show_main_window();
        self.open_add_modal(mtm, clip);
    }

    fn open_add_modal(&self, mtm: MainThreadMarker, prefill_url: Option<String>) {
        if let Some(old) = self.ivars().add_panel.borrow_mut().take() {
            old.panel.close();
        }
        let shared = self.ivars().shared.get().unwrap();
        let cfg = shared.manager.config();
        let s = tr(cfg.language);

        let initial_url =
            prefill_url.or_else(|| read_pasteboard_download(&NSPasteboard::generalPasteboard()));

        let lang = cfg.language;
        let rect = |x, y, w, h| CGRect::new(CGPoint::new(x, y), CGSize::new(w, h));
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            rect(0.0, 0.0, 550.0, 336.0),
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setTitle(&ns_str(s.modal_new_title));
        panel.setFloatingPanel(true);
        panel.center();
        let content = panel.contentView().unwrap();
        let top = NSView::initWithFrame(mtm.alloc(), rect(22.0, 60.0, 506.0, 276.0));
        let advanced = NSView::initWithFrame(mtm.alloc(), rect(22.0, 60.0, 506.0, 148.0));
        advanced.setHidden(true);
        content.addSubview(&top);
        content.addSubview(&advanced);

        let label = |parent: &NSView, text: &str, frame| {
            let lbl = NSTextField::labelWithString(&ns_str(text), mtm);
            lbl.setFrame(frame);
            lbl.setFont(Some(&NSFont::systemFontOfSize_weight(12.0, unsafe {
                NSFontWeightMedium
            })));
            lbl.setTextColor(Some(&NSColor::secondaryLabelColor()));
            parent.addSubview(&lbl);
            lbl
        };
        let button = |parent: &NSView, text: &str, action, frame| {
            let btn = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &ns_str(text),
                    Some(self),
                    Some(action),
                    mtm,
                )
            };
            btn.setFrame(frame);
            btn.setBezelStyle(NSBezelStyle::Push);
            parent.addSubview(&btn);
            btn
        };
        let editor = |parent: &NSView, frame| {
            let scroll = NSTextView::scrollableTextView(mtm);
            scroll.setFrame(frame);
            scroll.setBorderType(NSBorderType::BezelBorder);
            scroll.setAutohidesScrollers(true);
            let text = scroll
                .documentView()
                .unwrap()
                .downcast::<NSTextView>()
                .unwrap();
            text.setRichText(false);
            text.setAutomaticQuoteSubstitutionEnabled(false);
            text.setAutomaticDashSubstitutionEnabled(false);
            text.setAutomaticTextReplacementEnabled(false);
            text.setAutomaticSpellingCorrectionEnabled(false);
            text.setTextContainerInset(CGSize::new(4.0, 6.0));
            text.setFont(Some(&NSFont::systemFontOfSize(13.0)));
            parent.addSubview(&scroll);
            text
        };

        label(
            &top,
            localized(lang, "下载链接", "Download links"),
            rect(0.0, 240.0, 320.0, 18.0),
        );
        button(
            &top,
            s.btn_open_torrent,
            sel!(onAddPickTorrent:),
            rect(370.0, 235.0, 136.0, 30.0),
        );
        let url_field = editor(&top, rect(0.0, 136.0, 506.0, 94.0));
        if let Some(u) = initial_url {
            url_field.setString(&ns_str(&u));
        }
        url_field.setDelegate(Some(ProtocolObject::from_ref(self)));
        let summary = label(&top, "", rect(0.0, 111.0, 506.0, 19.0));
        label(&top, s.label_save_dir, rect(0.0, 82.0, 506.0, 18.0));
        let dir_field = NSTextField::initWithFrame(mtm.alloc(), rect(0.0, 52.0, 412.0, 24.0));
        dir_field.setStringValue(&ns_str(&cfg.default_dir.to_string_lossy()));
        top.addSubview(&dir_field);
        button(
            &top,
            s.btn_browse,
            sel!(onAddBrowseDir:),
            rect(420.0, 48.0, 86.0, 32.0),
        );
        let toggle = button(
            &top,
            localized(lang, "▸ 高级选项", "▸ Advanced options"),
            sel!(onAddAdvanced:),
            rect(0.0, 6.0, 156.0, 32.0),
        );
        toggle.setBordered(false);
        toggle.setAlignment(NSTextAlignment::Left);
        let name_label = label(&advanced, s.label_filename, rect(0.0, 124.0, 340.0, 18.0));
        let name_field = NSTextField::initWithFrame(mtm.alloc(), rect(0.0, 96.0, 344.0, 24.0));
        name_field.setPlaceholderString(Some(&ns_str(s.placeholder_filename)));
        advanced.addSubview(&name_field);
        let thread_label = label(&advanced, s.label_threads, rect(362.0, 124.0, 144.0, 18.0));
        let threads_field = NSTextField::initWithFrame(mtm.alloc(), rect(362.0, 96.0, 144.0, 24.0));
        threads_field.setStringValue(&ns_str(&cfg.default_connections.to_string()));
        advanced.addSubview(&threads_field);
        label(&advanced, s.label_headers, rect(0.0, 68.0, 506.0, 18.0));
        let headers_field = editor(&advanced, rect(0.0, 4.0, 506.0, 60.0));

        let cancel = button(
            &content,
            s.btn_close,
            sel!(onAddCancel:),
            rect(270.0, 16.0, 86.0, 32.0),
        );
        cancel.setKeyEquivalent(&ns_str("\x1b"));
        let start = button(
            &content,
            s.btn_start,
            sel!(onAddConfirm:),
            rect(364.0, 16.0, 164.0, 32.0),
        );
        start.setKeyEquivalent(&ns_str("\r"));
        let handles = AddModalHandles {
            panel,
            top,
            advanced,
            toggle,
            summary,
            start,
            url_field,
            headers_field,
            dir_field,
            name_label,
            name_field,
            thread_label,
            threads_field,
            lang,
        };
        handles.refresh();
        handles.panel.makeKeyAndOrderFront(None);
        handles.panel.makeFirstResponder(Some(&handles.url_field));
        *self.ivars().add_panel.borrow_mut() = Some(handles);
    }

    fn open_settings_modal(&self, mtm: MainThreadMarker) {
        if let Some(old) = self.ivars().settings_panel.borrow_mut().take() {
            old.panel.close();
        }
        let shared = self.ivars().shared.get().unwrap();
        let cfg = shared.manager.config();
        let s = tr(cfg.language);

        let panel_w = 520.0;
        let panel_h = 422.0;
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(panel_w, panel_h)),
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setTitle(&ns_str(s.modal_settings_title));
        panel.setFloatingPanel(true);
        panel.center();

        let content = panel.contentView().unwrap();
        let tabs = NSTabView::initWithFrame(
            mtm.alloc(),
            CGRect::new(
                CGPoint::new(12.0, 60.0),
                CGSize::new(panel_w - 24.0, panel_h - 74.0),
            ),
        );
        content.addSubview(&tabs);
        let page = |title: &str| {
            let item = NSTabViewItem::init(mtm.alloc());
            item.setLabel(&ns_str(title));
            let view = NSView::initWithFrame(mtm.alloc(), tabs.contentRect());
            item.setView(Some(&view));
            tabs.addTabViewItem(&item);
            view
        };
        let lang = cfg.language;
        let download = page(localized(lang, "下载与网络", "Downloads & Network"));
        let tools = page(localized(lang, "工具与扩展", "Tools & Extensions"));
        let general = page(localized(lang, "外观与行为", "Appearance & Behavior"));
        let add_label = |parent: &NSView, text: &str, x: CGFloat, y: CGFloat, w: CGFloat| {
            let lbl = NSTextField::labelWithString(&ns_str(text), mtm);
            lbl.setFrame(CGRect::new(CGPoint::new(x, y), CGSize::new(w, 18.0)));
            lbl.setFont(Some(&NSFont::systemFontOfSize_weight(
                12.0,
                unsafe { NSFontWeightMedium },
            )));
            lbl.setTextColor(Some(&NSColor::secondaryLabelColor()));
            parent.addSubview(&lbl);
        };

        let page_w = tabs.contentRect().size.width;
        add_label(&download, s.label_save_dir, 20.0, 248.0, page_w - 40.0);
        let dir_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 218.0), CGSize::new(page_w - 130.0, 24.0)),
        );
        dir_field.setStringValue(&ns_str(&cfg.default_dir.to_string_lossy()));
        download.addSubview(&dir_field);

        let browse_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(s.btn_browse),
                Some(self),
                Some(sel!(onSettingsBrowseDir:)),
                mtm,
            )
        };
        browse_btn.setFrame(CGRect::new(
            CGPoint::new(page_w - 102.0, 214.0),
            CGSize::new(82.0, 32.0),
        ));
        browse_btn.setBezelStyle(NSBezelStyle::Push);
        download.addSubview(&browse_btn);

        add_label(&download, s.label_threads, 20.0, 186.0, 200.0);
        let threads_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 156.0), CGSize::new(208.0, 24.0)),
        );
        threads_field.setStringValue(&ns_str(&cfg.default_connections.to_string()));
        download.addSubview(&threads_field);

        add_label(&download, s.label_max_concurrent, 245.0, 186.0, 212.0);
        let concurrent_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(245.0, 156.0), CGSize::new(212.0, 24.0)),
        );
        concurrent_field.setStringValue(&ns_str(&cfg.max_concurrent_tasks.to_string()));
        download.addSubview(&concurrent_field);

        add_label(&download, s.label_speed_limit, 20.0, 124.0, page_w - 40.0);
        let speed_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 94.0), CGSize::new(page_w - 40.0, 24.0)),
        );
        speed_field.setStringValue(&ns_str(&(cfg.speed_limit_bps / 1024).to_string()));
        download.addSubview(&speed_field);

        add_label(&download, s.label_proxy, 20.0, 64.0, page_w - 40.0);
        let proxy_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 34.0), CGSize::new(page_w - 40.0, 24.0)),
        );
        proxy_field.setPlaceholderString(Some(&ns_str(s.placeholder_proxy)));
        if let Some(p) = &cfg.proxy_url {
            proxy_field.setStringValue(&ns_str(p));
        }
        download.addSubview(&proxy_field);

        add_label(&tools, s.label_hf_token, 20.0, 252.0, 420.0);
        let hf_token_field = NSSecureTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 224.0), CGSize::new(420.0, 24.0)),
        );
        hf_token_field.setPlaceholderString(Some(&ns_str(s.placeholder_hf_token)));
        if let Some(tok) = &cfg.hf_token {
            hf_token_field.setStringValue(&ns_str(tok));
        }
        tools.addSubview(&hf_token_field);

        add_label(&tools, s.label_hf_anon_cap, 20.0, 190.0, 420.0);
        let hf_cap_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(20.0, 162.0), CGSize::new(108.0, 24.0)),
        );
        hf_cap_field.setStringValue(&ns_str(&cfg.hf_anon_max_connections.to_string()));
        tools.addSubview(&hf_cap_field);

        add_label(&tools, s.label_media_tools, 20.0, 124.0, page_w - 40.0);
        let tools_ready = shared.manager.media_tools_status().is_ready();
        let media_status_label = NSTextField::labelWithString(
            &ns_str(if tools_ready {
                s.media_tools_ready
            } else {
                s.media_tools_missing
            }),
            mtm,
        );
        media_status_label.setFrame(CGRect::new(
            CGPoint::new(20.0, 96.0),
            CGSize::new(280.0, 18.0),
        ));
        media_status_label.setFont(Some(&NSFont::systemFontOfSize_weight(
            11.5,
            unsafe { NSFontWeightRegular },
        )));
        media_status_label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        tools.addSubview(&media_status_label);

        let media_tools_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(if tools_ready {
                    s.btn_update_media_tools
                } else {
                    s.btn_install_media_tools
                }),
                Some(self),
                Some(sel!(onSettingsInstallMediaTools:)),
                mtm,
            )
        };
        media_tools_btn.setFrame(CGRect::new(
            CGPoint::new(308.0, 90.0),
            CGSize::new(132.0, 32.0),
        ));
        media_tools_btn.setBezelStyle(NSBezelStyle::Push);
        tools.addSubview(&media_tools_btn);

        add_label(&tools, s.label_browser_ext, 20.0, 62.0, page_w - 40.0);
        let bridge_enable_btn = unsafe {
            NSButton::checkboxWithTitle_target_action(
                &ns_str(s.browser_ext_enable),
                None,
                None,
                mtm,
            )
        };
        bridge_enable_btn.setFrame(CGRect::new(
            CGPoint::new(20.0, 32.0),
            CGSize::new(136.0, 22.0),
        ));
        bridge_enable_btn.setState(if cfg.browser_bridge_enabled {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        tools.addSubview(&bridge_enable_btn);

        add_label(&tools, s.browser_ext_port_label, 160.0, 34.0, 56.0);
        let bridge_port_field = NSTextField::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(220.0, 32.0), CGSize::new(78.0, 24.0)),
        );
        bridge_port_field.setStringValue(&ns_str(&cfg.browser_bridge_port.to_string()));
        tools.addSubview(&bridge_port_field);

        let ext_guide_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(s.btn_install_ext),
                Some(self),
                Some(sel!(onOpenExtGuide:)),
                mtm,
            )
        };
        ext_guide_btn.setFrame(CGRect::new(
            CGPoint::new(308.0, 28.0),
            CGSize::new(132.0, 32.0),
        ));
        ext_guide_btn.setBezelStyle(NSBezelStyle::Push);
        tools.addSubview(&ext_guide_btn);

        add_label(&general, s.label_theme, 20.0, 246.0, page_w - 40.0);
        let theme_system_btn = unsafe {
            NSButton::radioButtonWithTitle_target_action(
                &ns_str(s.theme_system),
                Some(self),
                Some(sel!(onSettingsThemeSystem:)),
                mtm,
            )
        };
        theme_system_btn.setFrame(CGRect::new(
            CGPoint::new(20.0, 216.0),
            CGSize::new(112.0, 22.0),
        ));
        theme_system_btn.setState(if cfg.theme == ThemeMode::System {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        general.addSubview(&theme_system_btn);

        let theme_light_btn = unsafe {
            NSButton::radioButtonWithTitle_target_action(
                &ns_str(s.theme_light),
                Some(self),
                Some(sel!(onSettingsThemeLight:)),
                mtm,
            )
        };
        theme_light_btn.setFrame(CGRect::new(
            CGPoint::new(138.0, 216.0),
            CGSize::new(88.0, 22.0),
        ));
        theme_light_btn.setState(if cfg.theme == ThemeMode::Light {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        general.addSubview(&theme_light_btn);

        let theme_dark_btn = unsafe {
            NSButton::radioButtonWithTitle_target_action(
                &ns_str(s.theme_dark),
                Some(self),
                Some(sel!(onSettingsThemeDark:)),
                mtm,
            )
        };
        theme_dark_btn.setFrame(CGRect::new(
            CGPoint::new(232.0, 216.0),
            CGSize::new(88.0, 22.0),
        ));
        theme_dark_btn.setState(if cfg.theme == ThemeMode::Dark {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        general.addSubview(&theme_dark_btn);

        add_label(&general, s.label_close_action, 20.0, 168.0, page_w - 40.0);
        let close_min_btn = unsafe {
            NSButton::radioButtonWithTitle_target_action(
                &ns_str(s.close_minimize),
                Some(self),
                Some(sel!(onSettingsCloseMin:)),
                mtm,
            )
        };
        close_min_btn.setFrame(CGRect::new(
            CGPoint::new(20.0, 138.0),
            CGSize::new(196.0, 22.0),
        ));
        close_min_btn.setState(if cfg.minimize_to_tray {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        general.addSubview(&close_min_btn);

        let close_quit_btn = unsafe {
            NSButton::radioButtonWithTitle_target_action(
                &ns_str(s.close_quit),
                Some(self),
                Some(sel!(onSettingsCloseQuit:)),
                mtm,
            )
        };
        close_quit_btn.setFrame(CGRect::new(
            CGPoint::new(222.0, 138.0),
            CGSize::new(140.0, 22.0),
        ));
        close_quit_btn.setState(if !cfg.minimize_to_tray {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        general.addSubview(&close_quit_btn);

        add_label(&general, s.label_language, 20.0, 90.0, 140.0);
        let lang_zh_btn = unsafe {
            NSButton::radioButtonWithTitle_target_action(
                &ns_str("简体中文"),
                Some(self),
                Some(sel!(onSettingsLangZh:)),
                mtm,
            )
        };
        lang_zh_btn.setFrame(CGRect::new(
            CGPoint::new(20.0, 60.0),
            CGSize::new(100.0, 22.0),
        ));
        lang_zh_btn.setState(if cfg.language == Language::ZhCn {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        general.addSubview(&lang_zh_btn);

        let lang_en_btn = unsafe {
            NSButton::radioButtonWithTitle_target_action(
                &ns_str("English"),
                Some(self),
                Some(sel!(onSettingsLangEn:)),
                mtm,
            )
        };
        lang_en_btn.setFrame(CGRect::new(
            CGPoint::new(124.0, 60.0),
            CGSize::new(90.0, 22.0),
        ));
        lang_en_btn.setState(if cfg.language == Language::EnUs {
            NSControlStateValueOn
        } else {
            NSControlStateValueOff
        });
        general.addSubview(&lang_en_btn);

        let about_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(&format!("{} · v{}", s.btn_about_updates, env!("CARGO_PKG_VERSION"))),
                Some(self),
                Some(sel!(onOpenAbout:)),
                mtm,
            )
        };
        about_btn.setFrame(CGRect::new(
            CGPoint::new(20.0, 20.0),
            CGSize::new(178.0, 32.0),
        ));
        about_btn.setBezelStyle(NSBezelStyle::Push);
        content.addSubview(&about_btn);

        let cancel_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(s.btn_close),
                Some(self),
                Some(sel!(onSettingsCancel:)),
                mtm,
            )
        };
        cancel_btn.setFrame(CGRect::new(
            CGPoint::new(panel_w - 196.0, 20.0),
            CGSize::new(82.0, 32.0),
        ));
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
        save_btn.setFrame(CGRect::new(
            CGPoint::new(panel_w - 108.0, 20.0),
            CGSize::new(88.0, 32.0),
        ));
        save_btn.setBezelStyle(NSBezelStyle::Push);
        save_btn.setKeyEquivalent(&ns_str("\r"));
        content.addSubview(&save_btn);

        panel.makeKeyAndOrderFront(None);

        *self.ivars().settings_panel.borrow_mut() = Some(SettingsModalHandles {
            panel,
            dir_field,
            threads_field,
            concurrent_field,
            speed_field,
            proxy_field,
            hf_token_field,
            hf_cap_field,
            media_status_label,
            media_tools_btn,
            bridge_enable_btn,
            bridge_port_field,
            theme_system_btn,
            theme_light_btn,
            theme_dark_btn,
            close_min_btn,
            close_quit_btn,
            lang_zh_btn,
            lang_en_btn,
        });
        self.update_settings_media_status();
    }

    fn refresh_update_button(&self, shared: &SharedUi) {
        if let Some(button) = self.ivars().update_button.borrow().as_ref() {
            let lang = shared.cached_snapshot.borrow().config.language;
            let label = shared.updater.label(lang);
            if button.title().to_string() != label {
                button.setTitle(&ns_str(label));
            }
        }
    }

    fn open_about_modal(&self, mtm: MainThreadMarker) {
        if let Some(old) = self.ivars().about_panel.borrow_mut().take() {
            old.close();
        }
        let shared = self.ivars().shared.get().unwrap();
        let lang = shared.manager.config().language;
        let s = tr(lang);

        let panel_w = 384.0;
        let panel_h = 336.0;
        let footer_h = 60.0;
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(panel_w, panel_h)),
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setTitle(&ns_str(s.modal_about_title));
        panel.setFloatingPanel(true);
        panel.center();

        let content = panel.contentView().unwrap();

        let hero = AboutHeroView::new(
            mtm,
            CGRect::new(
                CGPoint::new(0.0, footer_h),
                CGSize::new(panel_w, panel_h - footer_h),
            ),
            lang,
        );
        let desc_lbl = NSTextField::wrappingLabelWithString(&ns_str(s.about_desc), mtm);
        desc_lbl.setFrame(CGRect::new(
            CGPoint::new(26.0, 172.0),
            CGSize::new(panel_w - 52.0, 48.0),
        ));
        desc_lbl.setFont(Some(&NSFont::systemFontOfSize_weight(
            11.5,
            unsafe { NSFontWeightRegular },
        )));
        desc_lbl.setTextColor(Some(&NSColor::secondaryLabelColor()));
        desc_lbl.setAlignment(NSTextAlignment::Center);
        hero.addSubview(&desc_lbl);
        content.addSubview(&hero);

        let btn_w = (panel_w - 48.0 - 12.0) / 2.0;
        let github_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(s.btn_github),
                Some(self),
                Some(sel!(onAboutOpenGitHub:)),
                mtm,
            )
        };
        github_btn.setFrame(CGRect::new(
            CGPoint::new(24.0, 14.0),
            CGSize::new(btn_w, 32.0),
        ));
        github_btn.setBezelStyle(NSBezelStyle::Push);
        content.addSubview(&github_btn);

        let updates_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(shared.updater.label(lang)),
                Some(self),
                Some(sel!(onAboutCheckUpdates:)),
                mtm,
            )
        };
        updates_btn.setFrame(CGRect::new(
            CGPoint::new(24.0 + btn_w + 12.0, 14.0),
            CGSize::new(btn_w, 32.0),
        ));
        updates_btn.setBezelStyle(NSBezelStyle::Push);
        updates_btn.setKeyEquivalent(&ns_str("\r"));
        content.addSubview(&updates_btn);
        *self.ivars().update_button.borrow_mut() = Some(updates_btn);

        panel.makeKeyAndOrderFront(None);
        *self.ivars().about_panel.borrow_mut() = Some(panel);
    }

    fn open_extension_guide_modal(&self, mtm: MainThreadMarker) {
        if let Some(old) = self.ivars().ext_panel.borrow_mut().take() {
            old.panel.close();
        }
        let shared = self.ivars().shared.get().unwrap();
        shared.manager.mark_ext_guide_seen();
        let lang = shared.manager.config().language;
        let s = tr(lang);
        let embedded = has_embedded_extension();

        let panel_w = 548.0;
        let panel_h = 266.0;
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(panel_w, panel_h)),
            style,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setTitle(&ns_str(s.modal_ext_title));
        panel.setFloatingPanel(true);
        panel.center();

        let content = panel.contentView().unwrap();

        let badge = NSTextField::wrappingLabelWithString(
            &ns_str(if embedded {
                s.ext_badge_offline_ready
            } else {
                s.ext_badge_online_fallback
            }),
            mtm,
        );
        badge.setFrame(CGRect::new(
            CGPoint::new(22.0, panel_h - 42.0),
            CGSize::new(panel_w - 44.0, 22.0),
        ));
        badge.setFont(Some(&NSFont::systemFontOfSize_weight(
            12.5,
            unsafe { NSFontWeightSemibold },
        )));
        let badge_color = if embedded {
            accent_blue()
        } else {
            NSColor::secondaryLabelColor()
        };
        badge.setTextColor(Some(&badge_color));
        content.addSubview(&badge);

        let steps = NSTextField::wrappingLabelWithString(&ns_str(s.ext_guide_steps), mtm);
        steps.setFrame(CGRect::new(
            CGPoint::new(22.0, 108.0),
            CGSize::new(panel_w - 44.0, 106.0),
        ));
        steps.setFont(Some(&NSFont::systemFontOfSize_weight(
            13.0,
            unsafe { NSFontWeightRegular },
        )));
        steps.setTextColor(Some(&NSColor::labelColor()));
        content.addSubview(&steps);

        let initial_status = if embedded {
            match export_embedded_extension() {
                Ok(dir) => format!("{}\n{}", s.ext_exported_msg, dir.display()),
                Err(err) => err,
            }
        } else {
            String::new()
        };

        let status_label = NSTextField::wrappingLabelWithString(&ns_str(&initial_status), mtm);
        status_label.setSelectable(true);
        status_label.setFrame(CGRect::new(
            CGPoint::new(22.0, 58.0),
            CGSize::new(panel_w - 44.0, 44.0),
        ));
        status_label.setFont(Some(&NSFont::systemFontOfSize_weight(
            11.5,
            unsafe { NSFontWeightRegular },
        )));
        status_label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        content.addSubview(&status_label);

        let primary_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(if embedded {
                    s.btn_export_open_ext
                } else {
                    s.btn_download_ext_online
                }),
                Some(self),
                Some(if embedded {
                    sel!(onExtExportOpen:)
                } else {
                    sel!(onExtDownloadOnline:)
                }),
                mtm,
            )
        };
        primary_btn.setFrame(CGRect::new(
            CGPoint::new(22.0, 18.0),
            CGSize::new(136.0, 32.0),
        ));
        primary_btn.setBezelStyle(NSBezelStyle::Push);
        primary_btn.setKeyEquivalent(&ns_str("\r"));
        content.addSubview(&primary_btn);

        let copy_path_btn = if embedded {
            let btn = unsafe {
                NSButton::buttonWithTitle_target_action(
                    &ns_str(s.btn_copy_ext_path),
                    Some(self),
                    Some(sel!(onExtCopyPath:)),
                    mtm,
                )
            };
            btn.setFrame(CGRect::new(
                CGPoint::new(166.0, 18.0),
                CGSize::new(90.0, 32.0),
            ));
            btn.setBezelStyle(NSBezelStyle::Push);
            content.addSubview(&btn);
            Some(btn)
        } else {
            None
        };

        let open_browser_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(s.btn_open_ext_page),
                Some(self),
                Some(sel!(onExtOpenBrowserPage:)),
                mtm,
            )
        };
        open_browser_btn.setFrame(CGRect::new(
            CGPoint::new(264.0, 18.0),
            CGSize::new(148.0, 32.0),
        ));
        open_browser_btn.setBezelStyle(NSBezelStyle::Push);
        content.addSubview(&open_browser_btn);

        let releases_btn = unsafe {
            NSButton::buttonWithTitle_target_action(
                &ns_str(s.btn_open_releases),
                Some(self),
                Some(sel!(onExtOpenReleases:)),
                mtm,
            )
        };
        releases_btn.setFrame(CGRect::new(
            CGPoint::new(420.0, 18.0),
            CGSize::new(106.0, 32.0),
        ));
        releases_btn.setBezelStyle(NSBezelStyle::Push);
        content.addSubview(&releases_btn);

        panel.makeKeyAndOrderFront(None);

        *self.ivars().ext_panel.borrow_mut() = Some(ExtGuideHandles {
            panel,
            status_label,
            copy_path_btn,
        });
    }
}

fn pick_torrent_file(mtm: MainThreadMarker) -> Option<PathBuf> {
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(false);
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

    // Zero-polling push updates: wake Cocoa RunLoop ONLY when engine emits events (0% idle CPU!).
    let version = shared.version.clone();
    let del_addr = shared.delegate_addr.clone();
    let queued = shared.refresh_queued.clone();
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
                    wake_main_ui(&del_addr, &queued);
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    // Local 127.0.0.1 HTTP Bridge for the BoltDL browser extension (0% idle CPU).
    let del_addr_show = shared.delegate_addr.clone();
    let bridge = BridgeHandle::start(
        manager.clone(),
        BridgeHooks {
            show_window: Some(Arc::new(move || {
                let addr = del_addr_show.load(Ordering::Acquire);
                if addr != 0 {
                    unsafe {
                        let target = &*(addr as *const AnyObject);
                        let modes = NSArray::from_slice(&[NSRunLoopCommonModes]);
                        let _: () = msg_send![
                            target,
                            performSelectorOnMainThread: sel!(onShowWindow:),
                            withObject: Option::<&AnyObject>::None,
                            waitUntilDone: false,
                            modes: &*modes
                        ];
                    }
                }
            })),
            reveal_path: Some(Arc::new(|path| {
                reveal_in_folder(&path);
            })),
            open_path: Some(Arc::new(|path| {
                open_file(&path);
            })),
        },
    );

    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

    let delegate = AppDelegate::new(mtm, shared, start_instant);
    let proto = ProtocolObject::from_ref(&*delegate);
    app.setDelegate(Some(proto));
    app.run();
    bridge.stop();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_menubar_icon_is_template() {
        let icon = create_menubar_icon();
        assert!(icon.isTemplate());
        assert_eq!(icon.size(), CGSize::new(16.0, 18.0));
        assert_eq!(
            icon.accessibilityDescription().map(|s| s.to_string()),
            Some("BoltDL".to_string())
        );
    }
}
