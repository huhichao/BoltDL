#![allow(unsafe_op_in_unsafe_fn)]

use crate::platform::{
    extract_http_urls, open_file, reveal_task_in_folder, truncate_middle, FilterTab, UiSessionState,
};
use boltdl_core::{
    format_bytes, format_eta, format_speed, reclaim_process_memory, theme_button_label, tr,
    DownloadManager, DownloadTask, EngineEvent, EngineSnapshot, Language, TaskId, TaskStatus,
    ThemeMode,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetStockObject,
    InvalidateRect, Polygon, RoundRect, SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_MEDIUM, FW_NORMAL, FW_SEMIBOLD,
    HBITMAP, HBRUSH, HDC, HFONT, HGDIOBJ, HPEN, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, OpenClipboard,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Registry::{
    RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetKeyState, VK_CONTROL};
use windows::Win32::UI::Shell::{
    FileOpenDialog, IFileOpenDialog, Shell_NotifyIconW, FOS_PICKFOLDERS, NIF_ICON, NIF_MESSAGE,
    NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, GetClientRect, GetCursorPos, GetMessageW, GetWindowPlacement,
    GetWindowTextLengthW, GetWindowTextW, LoadCursorW, LoadIconW, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SendMessageW, SetForegroundWindow, SetWindowPlacement,
    SetWindowTextW, ShowWindow, TrackPopupMenu, TranslateMessage, BM_GETCHECK, BM_SETCHECK,
    BS_AUTORADIOBUTTON, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT,
    ES_AUTOHSCROLL, ES_MULTILINE, ES_WANTRETURN, HMENU, IDC_ARROW, IDI_APPLICATION, MF_SEPARATOR,
    MF_STRING, MSG, SIZE_MAXIMIZED, SIZE_MINIMIZED, SIZE_RESTORED, SW_RESTORE, SW_SHOW,
    SW_SHOWMAXIMIZED, SW_SHOWNORMAL, TPM_BOTTOMALIGN, TPM_LEFTALIGN, WINDOWPLACEMENT, WM_APP,
    WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONUP,
    WM_MOUSEWHEEL, WM_NULL, WM_PAINT, WM_RBUTTONUP, WM_SETFONT, WM_SETTINGCHANGE, WM_SIZE,
    WNDCLASSW, WS_BORDER, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_GROUP,
    WS_OVERLAPPEDWINDOW, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const WM_APP_REFRESH: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const TRAY_TIP_THROTTLE: Duration = Duration::from_secs(1);

const TRAY_CMD_SHOW: usize = 4001;
const TRAY_CMD_NEW: usize = 4002;
const TRAY_CMD_PAUSE_ALL: usize = 4003;
const TRAY_CMD_QUIT: usize = 4004;

const ID_ADD_URL: usize = 1001;
const ID_ADD_DIR: usize = 1002;
const ID_ADD_BROWSE: usize = 1003;
const ID_ADD_NAME: usize = 1004;
const ID_ADD_THREADS: usize = 1005;
const ID_ADD_OK: usize = 1006;
const ID_ADD_CANCEL: usize = 1007;

const ID_SET_DIR: usize = 2001;
const ID_SET_BROWSE: usize = 2002;
const ID_SET_THREADS: usize = 2003;
const ID_SET_CONCURRENT: usize = 2004;
const ID_SET_SPEED: usize = 2005;
const ID_SET_PROXY: usize = 2006;
const ID_SET_ZH: usize = 2007;
const ID_SET_EN: usize = 2008;
const ID_SET_OK: usize = 2009;
const ID_SET_CANCEL: usize = 2010;
const ID_SET_THEME_SYSTEM: usize = 2011;
const ID_SET_THEME_LIGHT: usize = 2012;
const ID_SET_THEME_DARK: usize = 2013;

const SIDEBAR_W: i32 = 204;
const TOOLBAR_H: i32 = 56;
const CARD_PAD_X: i32 = 18;
const CARD_GAP_Y: i32 = 10;
const CARD_H_ACTIVE: i32 = 106;
const CARD_H_COMPACT: i32 = 86;

const CF_UNICODETEXT_ID: u32 = 13;

#[derive(Clone, Copy)]
enum HitAction {
    Tab(FilterTab),
    ToggleTheme,
    OpenSettings,
    NewDownload,
    PauseAll,
    ResumeAll,
    ClearDone,
    Pause(TaskId),
    Resume(TaskId),
    Cancel(TaskId),
    Delete(TaskId),
    Open(TaskId),
    Reveal(TaskId),
}

#[derive(Clone, Copy)]
struct HitZone {
    rect: RECT,
    action: HitAction,
}

struct Palette {
    bg: COLORREF,
    sidebar_bg: COLORREF,
    card_bg: COLORREF,
    border: COLORREF,
    text: COLORREF,
    text_muted: COLORREF,
    accent: COLORREF,
    accent_soft: COLORREF,
    pill_bg: COLORREF,
    track_bg: COLORREF,
    green: COLORREF,
    orange: COLORREF,
    red: COLORREF,
    seg_active: COLORREF,
    seg_done: COLORREF,
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

impl Palette {
    fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                bg: rgb(24, 24, 27),
                sidebar_bg: rgb(30, 30, 35),
                card_bg: rgb(34, 34, 40),
                border: rgb(54, 54, 62),
                text: rgb(244, 244, 246),
                text_muted: rgb(156, 160, 172),
                accent: rgb(42, 136, 255),
                accent_soft: rgb(34, 56, 86),
                pill_bg: rgb(44, 44, 52),
                track_bg: rgb(52, 52, 62),
                green: rgb(52, 211, 128),
                orange: rgb(245, 166, 35),
                red: rgb(242, 92, 92),
                seg_active: rgb(56, 189, 248),
                seg_done: rgb(38, 122, 232),
            }
        } else {
            Self {
                bg: rgb(248, 249, 251),
                sidebar_bg: rgb(240, 242, 246),
                card_bg: rgb(255, 255, 255),
                border: rgb(224, 228, 234),
                text: rgb(24, 26, 32),
                text_muted: rgb(110, 118, 132),
                accent: rgb(18, 118, 246),
                accent_soft: rgb(225, 238, 254),
                pill_bg: rgb(242, 244, 248),
                track_bg: rgb(232, 235, 240),
                green: rgb(22, 163, 74),
                orange: rgb(217, 119, 6),
                red: rgb(220, 38, 38),
                seg_active: rgb(14, 165, 233),
                seg_done: rgb(37, 99, 235),
            }
        }
    }
}

/// Lazily-allocated GDI offscreen back-buffer for flicker-free ClearType double buffering.
/// Explicitly released on `SIZE_MINIMIZED` and `WM_CLOSE`/`WM_DESTROY` to free full-window
/// bitmap memory immediately.
#[derive(Default)]
struct BackBuffer {
    mem_dc: HDC,
    mem_bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    width: i32,
    height: i32,
}

impl BackBuffer {
    unsafe fn ensure(&mut self, hdc: HDC, width: i32, height: i32) -> Option<HDC> {
        if width <= 0 || height <= 0 {
            return None;
        }
        if !self.mem_dc.0.is_null()
            && !self.mem_bmp.0.is_null()
            && self.width == width
            && self.height == height
        {
            return Some(self.mem_dc);
        }
        self.release();
        let dc = CreateCompatibleDC(Some(hdc));
        if dc.0.is_null() {
            return None;
        }
        let bmp = CreateCompatibleBitmap(hdc, width, height);
        if bmp.0.is_null() {
            let _ = DeleteDC(dc);
            return None;
        }
        let old = SelectObject(dc, HGDIOBJ(bmp.0));
        self.mem_dc = dc;
        self.mem_bmp = bmp;
        self.old_bmp = old;
        self.width = width;
        self.height = height;
        Some(self.mem_dc)
    }

    unsafe fn release(&mut self) {
        if !self.mem_dc.0.is_null() {
            if !self.old_bmp.0.is_null() {
                SelectObject(self.mem_dc, self.old_bmp);
                self.old_bmp = HGDIOBJ::default();
            }
            if !self.mem_bmp.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(self.mem_bmp.0));
                self.mem_bmp = HBITMAP::default();
            }
            let _ = DeleteDC(self.mem_dc);
            self.mem_dc = HDC::default();
        } else if !self.mem_bmp.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(self.mem_bmp.0));
            self.mem_bmp = HBITMAP::default();
        }
        self.width = 0;
        self.height = 0;
    }
}

struct MainWindowRuntime {
    hwnd: HWND,
    back_buffer: BackBuffer,
    hits: Vec<HitZone>,
    max_scroll_y: i32,
    is_minimized: bool,
}

struct WinAppState {
    manager: DownloadManager,
    tray_hwnd: HWND,
    taskbar_created_msg: u32,
    session: UiSessionState,
    dark_mode: bool,
    snapshot: Option<EngineSnapshot>,
    main_window: Option<MainWindowRuntime>,
    add_hwnd: Option<HWND>,
    add_font: Option<HFONT>,
    settings_hwnd: Option<HWND>,
    settings_font: Option<HFONT>,
    last_tray_tip: String,
    last_tray_update: Option<Instant>,
    quitting: bool,
}

impl WinAppState {
    fn main_hwnd(&self) -> Option<HWND> {
        self.main_window.as_ref().map(|m| m.hwnd)
    }

    fn is_main_foreground(&self) -> bool {
        self.main_window.as_ref().is_some_and(|m| !m.is_minimized)
    }

    fn refresh_snapshot(&mut self) {
        let snap = self.manager.snapshot();
        self.session.sync_from_config(&snap.config);
        self.dark_mode = resolve_dark_mode(snap.config.theme);
        self.snapshot = Some(snap);
    }
}

thread_local! {
    static APP_STATE: RefCell<Option<WinAppState>> = const { RefCell::new(None) };
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn scale(px: i32, dpi: u32) -> i32 {
    (px * dpi as i32 + 48) / 96
}

fn detect_dark_mode() -> bool {
    let mut val: u32 = 1;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as *mut std::ffi::c_void),
            Some(&mut size),
        )
    };
    res.is_ok() && val == 0
}

fn resolve_dark_mode(theme: ThemeMode) -> bool {
    match theme {
        ThemeMode::System => detect_dark_mode(),
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
    }
}

unsafe fn apply_window_theme(hwnd: HWND, dark_mode: bool) {
    let dark_val: i32 = if dark_mode { 1 } else { 0 };
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &dark_val as *const i32 as *const std::ffi::c_void,
        std::mem::size_of::<i32>() as u32,
    );
}

fn read_clipboard_text(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return None;
        }
        let result = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT_ID).ok()?;
            let ptr = GlobalLock(windows::Win32::Foundation::HGLOBAL(handle.0)) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while *ptr.add(len) != 0 && len < 65536 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let s = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(windows::Win32::Foundation::HGLOBAL(handle.0));
            Some(s)
        })();
        let _ = CloseClipboard();
        result
    }
}

fn get_control_text(parent: HWND, id: usize) -> String {
    unsafe {
        let Ok(child) = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(Some(parent), id as i32) else {
            return String::new();
        };
        let len = GetWindowTextLengthW(child);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len + 1) as usize];
        let copied = GetWindowTextW(child, &mut buf);
        String::from_utf16_lossy(&buf[..copied as usize])
    }
}

fn pick_folder_windows(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let opts = dialog.GetOptions().ok()?;
        dialog.SetOptions(opts | FOS_PICKFOLDERS).ok()?;
        if dialog.Show(Some(owner)).is_err() {
            return None;
        }
        let item = dialog.GetResult().ok()?;
        let pwstr = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path_str = pwstr.to_string().ok();
        CoTaskMemFree(Some(pwstr.0 as *const std::ffi::c_void));
        path_str.map(PathBuf::from)
    }
}

unsafe fn create_ui_font(pt: i32, weight: i32, dpi: u32) -> HFONT {
    let height = -((pt * dpi as i32) / 72);
    CreateFontW(
        height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
        w!("Microsoft YaHei UI"),
    )
}

unsafe fn draw_velocity_bolt(hdc: HDC, ox: i32, oy: i32, size: i32) {
    let s = size as f64 / 256.0;
    let pt = |x: f64, y: f64| POINT {
        x: ox + (x * s).round() as i32,
        y: oy + (y * s).round() as i32,
    };

    let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));

    // Upper 60° Mach Cyan impulse streak (#22C7FF)
    let cyan_brush = CreateSolidBrush(rgb(34, 199, 255));
    let old_brush = SelectObject(hdc, HGDIOBJ(cyan_brush.0));
    let top_pts = [
        pt(143.4, 20.0),
        pt(195.4, 20.0),
        pt(172.3, 60.0),
        pt(120.3, 60.0),
    ];
    let _ = Polygon(hdc, &top_pts);
    SelectObject(hdc, old_brush);
    let _ = DeleteObject(HGDIOBJ(cyan_brush.0));

    // Lower Electric Blue kinetic bolt-arrow (#0F6FFF)
    let blue_brush = CreateSolidBrush(rgb(15, 111, 255));
    let old_brush2 = SelectObject(hdc, HGDIOBJ(blue_brush.0));
    let body_pts = [
        pt(109.9, 78.0),
        pt(161.9, 78.0),
        pt(138.8, 118.0),
        pt(197.0, 118.0),
        pt(127.0, 239.2),
        pt(59.0, 171.2),
        pt(105.0, 171.2),
        pt(123.5, 139.2),
        pt(74.5, 139.2),
    ];
    let _ = Polygon(hdc, &body_pts);
    SelectObject(hdc, old_brush2);
    let _ = DeleteObject(HGDIOBJ(blue_brush.0));

    SelectObject(hdc, old_pen);
}

unsafe fn draw_round_box(
    hdc: HDC,
    r: RECT,
    radius: i32,
    fill: COLORREF,
    border: Option<COLORREF>,
) {
    let brush = CreateSolidBrush(fill);
    let old_brush = SelectObject(hdc, HGDIOBJ(brush.0));
    let pen_opt: Option<HPEN> = border.map(|c| CreatePen(PS_SOLID, 1, c));
    let old_pen = match pen_opt {
        Some(p) => SelectObject(hdc, HGDIOBJ(p.0)),
        None => SelectObject(hdc, GetStockObject(NULL_PEN)),
    };
    let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(hdc, old_brush);
    SelectObject(hdc, old_pen);
    let _ = DeleteObject(HGDIOBJ(brush.0));
    if let Some(p) = pen_opt {
        let _ = DeleteObject(HGDIOBJ(p.0));
    }
}

unsafe fn draw_text_rect(
    hdc: HDC,
    text: &str,
    mut r: RECT,
    font: HFONT,
    color: COLORREF,
    flags: windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT,
) {
    let old_font = SelectObject(hdc, HGDIOBJ(font.0));
    SetTextColor(hdc, color);
    SetBkMode(hdc, TRANSPARENT);
    let mut wide = to_wide(text);
    let wlen = wide.len().saturating_sub(1);
    let _ = DrawTextW(hdc, &mut wide[..wlen], &mut r, flags | DT_NOPREFIX);
    SelectObject(hdc, old_font);
}

fn pt_in_rect(x: i32, y: i32, r: RECT) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn format_tray_tip(speed_bps: u64) -> String {
    if speed_bps > 0 {
        format!("BoltDL - {}", format_speed(speed_bps))
    } else {
        "BoltDL".to_string()
    }
}

fn add_or_update_tray_raw(tray_hwnd: HWND, tip: &str, add: bool) {
    unsafe {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: tray_hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_APP_TRAY,
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            ..Default::default()
        };
        let tip_w = to_wide(tip);
        let n = tip_w.len().min(nid.szTip.len());
        nid.szTip[..n].copy_from_slice(&tip_w[..n]);
        let _ = Shell_NotifyIconW(if add { NIM_ADD } else { NIM_MODIFY }, &nid);
    }
}

fn sync_tray_tooltip(st: &mut WinAppState, speed_bps: u64, force: bool) {
    let now = Instant::now();
    if !force && speed_bps > 0 {
        if let Some(prev) = st.last_tray_update {
            if now.duration_since(prev) < TRAY_TIP_THROTTLE {
                return;
            }
        }
    }
    let next_tip = format_tray_tip(speed_bps);
    if !force && st.last_tray_tip == next_tip {
        return;
    }
    add_or_update_tray_raw(st.tray_hwnd, &next_tip, false);
    st.last_tray_tip = next_tip;
    st.last_tray_update = Some(now);
}

fn remove_tray(tray_hwnd: HWND) {
    unsafe {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: tray_hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

unsafe fn capture_window_placement(hwnd: HWND, session: &mut UiSessionState) {
    let mut wp = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    if GetWindowPlacement(hwnd, &mut wp).is_ok() {
        let rc = wp.rcNormalPosition;
        let width = (rc.right - rc.left) as f64;
        let height = (rc.bottom - rc.top) as f64;
        let is_max = wp.showCmd == SW_SHOWMAXIMIZED.0 as u32;
        session.save_window_bounds(rc.left as f64, rc.top as f64, width, height, is_max);
    }
}

unsafe fn ensure_main_window_visible() -> Option<HWND> {
    let existing = APP_STATE.with(|c| {
        let mut borrow = c.borrow_mut();
        let st = borrow.as_mut()?;
        st.refresh_snapshot();
        st.main_window
            .as_ref()
            .map(|m| (m.hwnd, m.is_minimized, st.dark_mode))
    });

    if let Some((hwnd, was_minimized, dark_mode)) = existing {
        apply_window_theme(hwnd, dark_mode);
        if was_minimized {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }
        let _ = SetForegroundWindow(hwnd);
        let _ = InvalidateRect(Some(hwnd), None, false);
        return Some(hwnd);
    }

    // Create fresh transient main HWND from resident UiSessionState.
    let (saved_bounds, dark_mode) = APP_STATE.with(|c| {
        let mut borrow = c.borrow_mut();
        let st = borrow.as_mut().unwrap();
        st.refresh_snapshot();
        (st.session.window_bounds, st.dark_mode)
    });

    let hinst = GetModuleHandleW(None).unwrap_or_default();
    let (x, y, w, h) = match saved_bounds {
        Some(b) => (b.x as i32, b.y as i32, b.width as i32, b.height as i32),
        None => (CW_USEDEFAULT, CW_USEDEFAULT, 920, 600),
    };

    let Ok(hwnd) = CreateWindowExW(
        Default::default(),
        w!("BoltDLMainWindow"),
        w!("BoltDL"),
        WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
        x,
        y,
        w,
        h,
        None,
        None,
        Some(hinst.into()),
        None,
    ) else {
        return None;
    };

    apply_window_theme(hwnd, dark_mode);

    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.main_window = Some(MainWindowRuntime {
                hwnd,
                back_buffer: BackBuffer::default(),
                hits: Vec::new(),
                max_scroll_y: 0,
                is_minimized: false,
            });
        }
    });

    if let Some(b) = saved_bounds {
        let wp = WINDOWPLACEMENT {
            length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
            showCmd: if b.is_maximized {
                SW_SHOWMAXIMIZED.0 as u32
            } else {
                SW_SHOWNORMAL.0 as u32
            },
            rcNormalPosition: RECT {
                left: b.x as i32,
                top: b.y as i32,
                right: (b.x + b.width) as i32,
                bottom: (b.y + b.height) as i32,
            },
            ..Default::default()
        };
        let _ = SetWindowPlacement(hwnd, &wp);
    } else {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }

    let _ = SetForegroundWindow(hwnd);
    let _ = InvalidateRect(Some(hwnd), None, false);
    Some(hwnd)
}

unsafe fn paint_main_window(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);

    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let width = rc.right - rc.left;
    let height = rc.bottom - rc.top;
    if width <= 0 || height <= 0 {
        let _ = EndPaint(hwnd, &ps);
        return;
    }
    let dpi = GetDpiForWindow(hwnd).max(96);

    let f_brand = create_ui_font(14, FW_SEMIBOLD.0 as i32, dpi);
    let f_title = create_ui_font(10, FW_SEMIBOLD.0 as i32, dpi);
    let f_body = create_ui_font(10, FW_MEDIUM.0 as i32, dpi);
    let f_meta = create_ui_font(9, FW_NORMAL.0 as i32, dpi);
    let f_badge = create_ui_font(8, FW_SEMIBOLD.0 as i32, dpi);

    APP_STATE.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(st) = borrow.as_mut() else {
            return;
        };
        if st.snapshot.is_none() {
            st.refresh_snapshot();
        }
        let Some(main_win) = st.main_window.as_mut() else {
            return;
        };
        if main_win.is_minimized {
            return;
        }
        let Some(mem_dc) = main_win.back_buffer.ensure(hdc, width, height) else {
            return;
        };
        let Some(snap) = st.snapshot.as_ref() else {
            return;
        };
        let pal = Palette::for_theme(st.dark_mode);
        let lang = snap.config.language;
        let s = tr(lang);
        let filter = st.session.filter;
        let startup_ms = st.session.startup_ms;
        let mut scroll_y = st.session.scroll_y.round() as i32;
        let mut hits = Vec::new();

        let sw = scale(SIDEBAR_W, dpi);
        let th = scale(TOOLBAR_H, dpi);

        // Background fills
        let bg_brush = CreateSolidBrush(pal.bg);
        FillRect(mem_dc, &rc, bg_brush);
        let _ = DeleteObject(HGDIOBJ(bg_brush.0));

        let sb_rect = RECT {
            left: 0,
            top: 0,
            right: sw,
            bottom: height,
        };
        let sb_brush = CreateSolidBrush(pal.sidebar_bg);
        FillRect(mem_dc, &sb_rect, sb_brush);
        let _ = DeleteObject(HGDIOBJ(sb_brush.0));

        // Sidebar divider
        let div_brush = CreateSolidBrush(pal.border);
        FillRect(
            mem_dc,
            &RECT {
                left: sw - 1,
                top: 0,
                right: sw,
                bottom: height,
            },
            div_brush,
        );
        FillRect(
            mem_dc,
            &RECT {
                left: sw,
                top: th - 1,
                right: width,
                bottom: th,
            },
            div_brush,
        );
        let _ = DeleteObject(HGDIOBJ(div_brush.0));

        // Brand title with official Velocity Bolt vector mark
        draw_velocity_bolt(mem_dc, scale(16, dpi), scale(20, dpi), scale(22, dpi));
        draw_text_rect(
            mem_dc,
            "BoltDL",
            RECT {
                left: scale(44, dpi),
                top: scale(18, dpi),
                right: sw - scale(14, dpi),
                bottom: scale(46, dpi),
            },
            f_brand,
            pal.text,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text_rect(
            mem_dc,
            &format!("v0.1 · {:.0}ms", startup_ms),
            RECT {
                left: scale(20, dpi),
                top: scale(44, dpi),
                right: sw - scale(14, dpi),
                bottom: scale(62, dpi),
            },
            f_meta,
            pal.text_muted,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        // Sidebar nav items
        let tabs = [
            (FilterTab::All, s.nav_all, snap.tasks.len()),
            (FilterTab::Active, s.nav_active, snap.active_count),
            (FilterTab::Completed, s.nav_completed, snap.completed_count),
        ];
        let mut ny = scale(78, dpi);
        for (tab, label, count) in tabs {
            let r = RECT {
                left: scale(12, dpi),
                top: ny,
                right: sw - scale(12, dpi),
                bottom: ny + scale(34, dpi),
            };
            let selected = tab == filter;
            if selected {
                draw_round_box(mem_dc, r, scale(10, dpi), pal.accent_soft, None);
            }
            let tc = if selected { pal.accent } else { pal.text };
            draw_text_rect(
                mem_dc,
                label,
                RECT {
                    left: r.left + scale(12, dpi),
                    top: r.top,
                    right: r.right - scale(36, dpi),
                    bottom: r.bottom,
                },
                f_body,
                tc,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            draw_text_rect(
                mem_dc,
                &count.to_string(),
                RECT {
                    left: r.right - scale(42, dpi),
                    top: r.top,
                    right: r.right - scale(12, dpi),
                    bottom: r.bottom,
                },
                f_meta,
                if selected { pal.accent } else { pal.text_muted },
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
            hits.push(HitZone {
                rect: r,
                action: HitAction::Tab(tab),
            });
            ny += scale(40, dpi);
        }

        // Sidebar bottom footer
        let footer_y = (height - scale(96, dpi)).max(ny + scale(16, dpi));
        let speed_col = if snap.total_speed_bps > 0 {
            pal.accent
        } else {
            pal.text_muted
        };
        draw_text_rect(
            mem_dc,
            &format!("↓ {}", format_speed(snap.total_speed_bps)),
            RECT {
                left: scale(18, dpi),
                top: footer_y,
                right: sw - scale(16, dpi),
                bottom: footer_y + scale(24, dpi),
            },
            f_title,
            speed_col,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let pill_y = footer_y + scale(36, dpi);
        let pill_h = scale(30, dpi);
        let half_w = (sw - scale(32, dpi)) / 2 - scale(4, dpi);

        let theme_r = RECT {
            left: scale(14, dpi),
            top: pill_y,
            right: scale(14, dpi) + half_w,
            bottom: pill_y + pill_h,
        };
        draw_round_box(mem_dc, theme_r, scale(8, dpi), pal.pill_bg, Some(pal.border));
        let theme_label = theme_button_label(snap.config.theme, st.dark_mode, lang);
        draw_text_rect(
            mem_dc,
            &theme_label,
            theme_r,
            f_meta,
            pal.text,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        hits.push(HitZone {
            rect: theme_r,
            action: HitAction::ToggleTheme,
        });

        let set_r = RECT {
            left: theme_r.right + scale(8, dpi),
            top: pill_y,
            right: sw - scale(14, dpi),
            bottom: pill_y + pill_h,
        };
        draw_round_box(mem_dc, set_r, scale(8, dpi), pal.pill_bg, Some(pal.border));
        draw_text_rect(
            mem_dc,
            &format!("⚙ {}", s.btn_settings),
            set_r,
            f_meta,
            pal.text,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        hits.push(HitZone {
            rect: set_r,
            action: HitAction::OpenSettings,
        });

        // Top toolbar buttons
        let btn_y = scale(13, dpi);
        let btn_h = scale(30, dpi);
        let mut bx = sw + scale(18, dpi);

        let new_w = scale(104, dpi);
        let new_r = RECT {
            left: bx,
            top: btn_y,
            right: bx + new_w,
            bottom: btn_y + btn_h,
        };
        draw_round_box(mem_dc, new_r, scale(8, dpi), pal.accent, None);
        draw_text_rect(
            mem_dc,
            &format!("+ {}", s.btn_new_download),
            new_r,
            f_body,
            rgb(255, 255, 255),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        hits.push(HitZone {
            rect: new_r,
            action: HitAction::NewDownload,
        });
        bx = new_r.right + scale(10, dpi);

        for (label, bw, action) in [
            (s.btn_pause_all, 84, HitAction::PauseAll),
            (s.btn_resume_all, 84, HitAction::ResumeAll),
            (s.btn_clear_done, 92, HitAction::ClearDone),
        ] {
            let r = RECT {
                left: bx,
                top: btn_y,
                right: bx + scale(bw, dpi),
                bottom: btn_y + btn_h,
            };
            draw_round_box(mem_dc, r, scale(8, dpi), pal.pill_bg, Some(pal.border));
            draw_text_rect(
                mem_dc,
                label,
                r,
                f_meta,
                pal.text,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            hits.push(HitZone { rect: r, action });
            bx = r.right + scale(8, dpi);
        }

        // Main task list
        let tasks: Vec<&DownloadTask> = snap
            .tasks
            .iter()
            .filter(|t| filter.matches(t))
            .collect();

        if tasks.is_empty() {
            let cy = th + (height - th) / 2 - scale(24, dpi);
            draw_text_rect(
                mem_dc,
                s.empty_title,
                RECT {
                    left: sw,
                    top: cy,
                    right: width,
                    bottom: cy + scale(26, dpi),
                },
                f_brand,
                pal.text,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            draw_text_rect(
                mem_dc,
                s.empty_subtitle_win,
                RECT {
                    left: sw,
                    top: cy + scale(30, dpi),
                    right: width,
                    bottom: cy + scale(52, dpi),
                },
                f_meta,
                pal.text_muted,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
            main_win.max_scroll_y = 0;
            scroll_y = 0;
        } else {
            let pad_x = scale(CARD_PAD_X, dpi);
            let gap_y = scale(CARD_GAP_Y, dpi);
            let card_left = sw + pad_x;
            let card_right = (width - pad_x).max(card_left + scale(260, dpi));

            let mut total_content_h = scale(28, dpi);
            for t in &tasks {
                let seg = t.segments.len() > 1
                    && matches!(t.status, TaskStatus::Downloading | TaskStatus::Paused);
                total_content_h += scale(if seg { CARD_H_ACTIVE } else { CARD_H_COMPACT }, dpi) + gap_y;
            }
            let view_h = (height - th).max(1);
            main_win.max_scroll_y = (total_content_h - view_h).max(0);
            scroll_y = scroll_y.clamp(0, main_win.max_scroll_y);

            let mut y = th + scale(14, dpi) - scroll_y;
            for task in tasks {
                let show_seg = task.segments.len() > 1
                    && matches!(task.status, TaskStatus::Downloading | TaskStatus::Paused);
                let card_h = scale(if show_seg { CARD_H_ACTIVE } else { CARD_H_COMPACT }, dpi);

                if y + card_h >= th && y <= height {
                    let card_r = RECT {
                        left: card_left,
                        top: y,
                        right: card_right,
                        bottom: y + card_h,
                    };
                    draw_round_box(mem_dc, card_r, scale(12, dpi), pal.card_bg, Some(pal.border));

                    // File extension badge
                    let ext = task.extension_badge();
                    let b_r = RECT {
                        left: card_left + scale(14, dpi),
                        top: y + scale(16, dpi),
                        right: card_left + scale(54, dpi),
                        bottom: y + scale(56, dpi),
                    };
                    draw_round_box(mem_dc, b_r, scale(10, dpi), pal.accent_soft, None);
                    draw_text_rect(
                        mem_dc,
                        &ext,
                        b_r,
                        f_badge,
                        pal.accent,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );

                    let cx = card_left + scale(66, dpi);
                    let cright = card_right - scale(16, dpi);
                    let cw = (cright - cx).max(120);

                    // Filename & right speed/status
                    let (right_s, right_col) = match &task.status {
                        TaskStatus::Downloading => (format_speed(task.speed_bps), pal.accent),
                        TaskStatus::Probing => (s.status_probing.to_string(), pal.accent),
                        TaskStatus::Queued => (s.status_queued.to_string(), pal.text_muted),
                        TaskStatus::Paused => (s.status_paused.to_string(), pal.orange),
                        TaskStatus::Completed => (s.status_completed.to_string(), pal.green),
                        TaskStatus::Failed(_) => (s.status_failed.to_string(), pal.red),
                        TaskStatus::Canceled => (s.status_canceled.to_string(), pal.text_muted),
                    };
                    draw_text_rect(
                        mem_dc,
                        &truncate_middle(&task.filename, 46),
                        RECT {
                            left: cx,
                            top: y + scale(12, dpi),
                            right: cright - scale(110, dpi),
                            bottom: y + scale(32, dpi),
                        },
                        f_title,
                        pal.text,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                    draw_text_rect(
                        mem_dc,
                        &right_s,
                        RECT {
                            left: cright - scale(120, dpi),
                            top: y + scale(12, dpi),
                            right: cright,
                            bottom: y + scale(32, dpi),
                        },
                        f_title,
                        right_col,
                        DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                    );

                    // Main progress bar
                    let bar_y = y + scale(39, dpi);
                    let bar_h = scale(6, dpi);
                    let track_r = RECT {
                        left: cx,
                        top: bar_y,
                        right: cright,
                        bottom: bar_y + bar_h,
                    };
                    draw_round_box(mem_dc, track_r, bar_h, pal.track_bg, None);

                    let ratio = task.progress_ratio();
                    let fill_w = ((cw as f64) * ratio) as i32;
                    if fill_w > 0 {
                        let fill_col = match task.status {
                            TaskStatus::Completed => pal.green,
                            TaskStatus::Paused => pal.orange,
                            TaskStatus::Failed(_) => pal.red,
                            _ => pal.accent,
                        };
                        let fr = RECT {
                            left: cx,
                            top: bar_y,
                            right: cx + fill_w.max(scale(4, dpi)).min(cw),
                            bottom: bar_y + bar_h,
                        };
                        draw_round_box(mem_dc, fr, bar_h, fill_col, None);
                    }

                    // Live dynamic segment visualizer
                    if show_seg {
                        if let Some(total) = task.total_size.filter(|&v| v > 0) {
                            let sy = bar_y + scale(10, dpi);
                            let sh = scale(4, dpi);
                            draw_round_box(
                                mem_dc,
                                RECT {
                                    left: cx,
                                    top: sy,
                                    right: cright,
                                    bottom: sy + sh,
                                },
                                sh,
                                pal.track_bg,
                                None,
                            );
                            for seg in &task.segments {
                                if seg.downloaded == 0 {
                                    continue;
                                }
                                let sx = cx + ((seg.start as f64 / total as f64) * cw as f64) as i32;
                                let sw_px = (((seg.downloaded as f64 / total as f64) * cw as f64) as i32)
                                    .max(2);
                                let col = if seg.active { pal.seg_active } else { pal.seg_done };
                                draw_round_box(
                                    mem_dc,
                                    RECT {
                                        left: sx,
                                        top: sy,
                                        right: (sx + sw_px).min(cright),
                                        bottom: sy + sh,
                                    },
                                    sh,
                                    col,
                                    None,
                                );
                            }
                        }
                    }

                    // Bottom metadata + action pills
                    let meta_y = y + scale(if show_seg { 66 } else { 54 }, dpi);
                    let meta_str = match &task.status {
                        TaskStatus::Failed(err) => truncate_middle(err, 48),
                        TaskStatus::Completed => format!(
                            "{} · 100%",
                            format_bytes(task.total_size.unwrap_or(task.downloaded_bytes))
                        ),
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
                    let actions: Vec<(&str, HitAction)> = match task.status {
                        TaskStatus::Downloading | TaskStatus::Probing | TaskStatus::Queued => vec![
                            (s.btn_cancel, HitAction::Cancel(task.id)),
                            (s.btn_reveal, HitAction::Reveal(task.id)),
                            (s.btn_pause, HitAction::Pause(task.id)),
                        ],
                        TaskStatus::Paused => vec![
                            (s.btn_delete, HitAction::Delete(task.id)),
                            (s.btn_reveal, HitAction::Reveal(task.id)),
                            (s.btn_resume, HitAction::Resume(task.id)),
                        ],
                        TaskStatus::Failed(_) => vec![
                            (s.btn_delete, HitAction::Delete(task.id)),
                            (s.btn_reveal, HitAction::Reveal(task.id)),
                            (s.btn_retry, HitAction::Resume(task.id)),
                        ],
                        TaskStatus::Canceled => vec![
                            (s.btn_delete, HitAction::Delete(task.id)),
                            (s.btn_retry, HitAction::Resume(task.id)),
                        ],
                        TaskStatus::Completed => vec![
                            (s.btn_delete, HitAction::Delete(task.id)),
                            (s.btn_reveal, HitAction::Reveal(task.id)),
                            (s.btn_open, HitAction::Open(task.id)),
                        ],
                    };
                    let mut rx_cur = cright;
                    for (label, act) in actions {
                        let pw = scale(54, dpi);
                        let ph = scale(22, dpi);
                        rx_cur -= pw;
                        let pr = RECT {
                            left: rx_cur,
                            top: meta_y,
                            right: rx_cur + pw,
                            bottom: meta_y + ph,
                        };
                        draw_round_box(mem_dc, pr, scale(6, dpi), pal.pill_bg, Some(pal.border));
                        draw_text_rect(
                            mem_dc,
                            label,
                            pr,
                            f_meta,
                            pal.text,
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        );
                        hits.push(HitZone {
                            rect: pr,
                            action: act,
                        });
                        rx_cur -= scale(6, dpi);
                    }

                    draw_text_rect(
                        mem_dc,
                        &meta_str,
                        RECT {
                            left: cx,
                            top: meta_y,
                            right: (rx_cur - scale(4, dpi)).max(cx + scale(60, dpi)),
                            bottom: meta_y + scale(22, dpi),
                        },
                        f_meta,
                        pal.text_muted,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                }

                y += card_h + gap_y;
            }
        }

        let _ = BitBlt(hdc, 0, 0, width, height, Some(mem_dc), 0, 0, SRCCOPY);
        main_win.hits = hits;
        st.session.scroll_y = scroll_y as f64;
    });

    let _ = DeleteObject(HGDIOBJ(f_brand.0));
    let _ = DeleteObject(HGDIOBJ(f_title.0));
    let _ = DeleteObject(HGDIOBJ(f_body.0));
    let _ = DeleteObject(HGDIOBJ(f_meta.0));
    let _ = DeleteObject(HGDIOBJ(f_badge.0));

    let _ = EndPaint(hwnd, &ps);
}

unsafe fn open_add_modal(parent: HWND, prefill: Option<String>) {
    let (cfg, lang, dark_mode) = APP_STATE.with(|c| {
        let mut b = c.borrow_mut();
        let st = b.as_mut().unwrap();
        if let Some(old) = st.add_hwnd.take() {
            let _ = DestroyWindow(old);
        }
        let cfg = st.manager.config();
        (cfg.clone(), cfg.language, st.dark_mode)
    });
    let s = tr(lang);
    let initial_url = prefill.or_else(|| read_clipboard_text(parent).and_then(|r| extract_http_urls(&r)));

    let hinst = GetModuleHandleW(None).unwrap_or_default();
    let dpi = GetDpiForWindow(parent).max(96);
    let w_px = scale(490, dpi);
    let h_px = scale(330, dpi);
    let title_w = to_wide(s.modal_new_title);

    let Ok(hwnd) = CreateWindowExW(
        Default::default(),
        w!("BoltAddModalClass"),
        PCWSTR(title_w.as_ptr()),
        WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        w_px,
        h_px,
        Some(parent),
        None,
        Some(hinst.into()),
        None,
    ) else {
        return;
    };
    apply_window_theme(hwnd, dark_mode);

    let font = create_ui_font(9, FW_NORMAL.0 as i32, dpi);
    let mk = |class: PCWSTR, text: &str, style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE, x: i32, y: i32, w: i32, h: i32, id: usize| {
        let tw = to_wide(text);
        if let Ok(ch) = CreateWindowExW(
            Default::default(),
            class,
            PCWSTR(tw.as_ptr()),
            WS_CHILD | WS_VISIBLE | style,
            scale(x, dpi),
            scale(y, dpi),
            scale(w, dpi),
            scale(h, dpi),
            Some(hwnd),
            Some(HMENU(id as *mut std::ffi::c_void)),
            Some(hinst.into()),
            None,
        ) {
            SendMessageW(ch, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        }
    };

    mk(w!("STATIC"), s.label_url, Default::default(), 18, 14, 440, 18, 0);
    mk(
        w!("EDIT"),
        initial_url.as_deref().unwrap_or(""),
        WS_BORDER | WS_TABSTOP | WS_VSCROLL | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE((ES_MULTILINE | ES_WANTRETURN) as u32),
        18,
        36,
        440,
        62,
        ID_ADD_URL,
    );

    mk(w!("STATIC"), s.label_save_dir, Default::default(), 18, 108, 440, 18, 0);
    mk(
        w!("EDIT"),
        &cfg.default_dir.to_string_lossy(),
        WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        130,
        352,
        26,
        ID_ADD_DIR,
    );
    mk(
        w!("BUTTON"),
        s.btn_browse,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
        378,
        129,
        80,
        28,
        ID_ADD_BROWSE,
    );

    mk(w!("STATIC"), s.label_filename, Default::default(), 18, 168, 290, 18, 0);
    mk(
        w!("EDIT"),
        "",
        WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        190,
        290,
        26,
        ID_ADD_NAME,
    );

    mk(w!("STATIC"), s.label_threads, Default::default(), 322, 168, 136, 18, 0);
    mk(
        w!("EDIT"),
        &cfg.default_connections.to_string(),
        WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        322,
        190,
        136,
        26,
        ID_ADD_THREADS,
    );

    mk(
        w!("BUTTON"),
        s.btn_close,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
        274,
        242,
        86,
        30,
        ID_ADD_CANCEL,
    );
    mk(
        w!("BUTTON"),
        s.btn_start,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
        368,
        242,
        90,
        30,
        ID_ADD_OK,
    );

    let _ = EnableWindow(parent, false);
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.add_hwnd = Some(hwnd);
            if let Some(old_font) = st.add_font.replace(font) {
                let _ = DeleteObject(HGDIOBJ(old_font.0));
            }
        }
    });
}

unsafe fn open_settings_modal(parent: HWND) {
    let (cfg, lang, dark_mode) = APP_STATE.with(|c| {
        let mut b = c.borrow_mut();
        let st = b.as_mut().unwrap();
        if let Some(old) = st.settings_hwnd.take() {
            let _ = DestroyWindow(old);
        }
        let cfg = st.manager.config();
        (cfg.clone(), cfg.language, st.dark_mode)
    });
    let s = tr(lang);

    let hinst = GetModuleHandleW(None).unwrap_or_default();
    let dpi = GetDpiForWindow(parent).max(96);
    let w_px = scale(480, dpi);
    let h_px = scale(430, dpi);
    let title_w = to_wide(s.modal_settings_title);

    let Ok(hwnd) = CreateWindowExW(
        Default::default(),
        w!("BoltSettingsModalClass"),
        PCWSTR(title_w.as_ptr()),
        WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
        CW_USEDEFAULT,
        CW_USEDEFAULT,
        w_px,
        h_px,
        Some(parent),
        None,
        Some(hinst.into()),
        None,
    ) else {
        return;
    };
    apply_window_theme(hwnd, dark_mode);

    let font = create_ui_font(9, FW_NORMAL.0 as i32, dpi);
    let mk = |class: PCWSTR, text: &str, style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE, x: i32, y: i32, w: i32, h: i32, id: usize| -> Option<HWND> {
        let tw = to_wide(text);
        let ch = CreateWindowExW(
            Default::default(),
            class,
            PCWSTR(tw.as_ptr()),
            WS_CHILD | WS_VISIBLE | style,
            scale(x, dpi),
            scale(y, dpi),
            scale(w, dpi),
            scale(h, dpi),
            Some(hwnd),
            Some(HMENU(id as *mut std::ffi::c_void)),
            Some(hinst.into()),
            None,
        )
        .ok()?;
        SendMessageW(ch, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        Some(ch)
    };

    mk(w!("STATIC"), s.label_save_dir, Default::default(), 18, 14, 430, 18, 0);
    mk(
        w!("EDIT"),
        &cfg.default_dir.to_string_lossy(),
        WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        36,
        342,
        26,
        ID_SET_DIR,
    );
    mk(
        w!("BUTTON"),
        s.btn_browse,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
        368,
        35,
        80,
        28,
        ID_SET_BROWSE,
    );

    mk(w!("STATIC"), s.label_threads, Default::default(), 18, 74, 200, 18, 0);
    mk(
        w!("EDIT"),
        &cfg.default_connections.to_string(),
        WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        96,
        200,
        26,
        ID_SET_THREADS,
    );

    mk(w!("STATIC"), s.label_max_concurrent, Default::default(), 238, 74, 210, 18, 0);
    mk(
        w!("EDIT"),
        &cfg.max_concurrent_tasks.to_string(),
        WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        238,
        96,
        210,
        26,
        ID_SET_CONCURRENT,
    );

    mk(w!("STATIC"), s.label_speed_limit, Default::default(), 18, 134, 430, 18, 0);
    mk(
        w!("EDIT"),
        &(cfg.speed_limit_bps / 1024).to_string(),
        WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        156,
        430,
        26,
        ID_SET_SPEED,
    );

    mk(w!("STATIC"), s.label_proxy, Default::default(), 18, 194, 430, 18, 0);
    mk(
        w!("EDIT"),
        cfg.proxy_url.as_deref().unwrap_or(""),
        WS_BORDER | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        216,
        430,
        26,
        ID_SET_PROXY,
    );

    mk(w!("STATIC"), s.label_theme, Default::default(), 18, 254, 430, 18, 0);
    if let Some(sys_btn) = mk(
        w!("BUTTON"),
        s.theme_system,
        WS_GROUP | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
        18,
        278,
        112,
        22,
        ID_SET_THEME_SYSTEM,
    ) {
        if cfg.theme == ThemeMode::System {
            SendMessageW(sys_btn, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
    }
    if let Some(light_btn) = mk(
        w!("BUTTON"),
        s.theme_light,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
        136,
        278,
        90,
        22,
        ID_SET_THEME_LIGHT,
    ) {
        if cfg.theme == ThemeMode::Light {
            SendMessageW(light_btn, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
    }
    if let Some(dark_btn) = mk(
        w!("BUTTON"),
        s.theme_dark,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
        232,
        278,
        90,
        22,
        ID_SET_THEME_DARK,
    ) {
        if cfg.theme == ThemeMode::Dark {
            SendMessageW(dark_btn, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
    }

    mk(w!("STATIC"), s.label_language, Default::default(), 18, 314, 120, 18, 0);
    if let Some(zh) = mk(
        w!("BUTTON"),
        "简体中文",
        WS_GROUP | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
        18,
        338,
        100,
        22,
        ID_SET_ZH,
    ) {
        if cfg.language == Language::ZhCn {
            SendMessageW(zh, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
    }
    if let Some(en) = mk(
        w!("BUTTON"),
        "English",
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
        126,
        338,
        90,
        22,
        ID_SET_EN,
    ) {
        if cfg.language == Language::EnUs {
            SendMessageW(en, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
    }

    mk(
        w!("BUTTON"),
        s.btn_close,
        WS_GROUP | WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
        270,
        342,
        84,
        30,
        ID_SET_CANCEL,
    );
    mk(
        w!("BUTTON"),
        s.btn_save,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
        362,
        342,
        86,
        30,
        ID_SET_OK,
    );

    let _ = EnableWindow(parent, false);
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.settings_hwnd = Some(hwnd);
            if let Some(old_font) = st.settings_font.replace(font) {
                let _ = DeleteObject(HGDIOBJ(old_font.0));
            }
        }
    });
}

unsafe extern "system" fn tray_host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // Handle Explorer restart broadcast (`TaskbarCreated`) to restore tray icon automatically.
    let is_taskbar_created = APP_STATE.with(|c| {
        c.borrow()
            .as_ref()
            .is_some_and(|st| st.taskbar_created_msg != 0 && msg == st.taskbar_created_msg)
    });
    if is_taskbar_created {
        APP_STATE.with(|c| {
            if let Some(st) = c.borrow_mut().as_mut() {
                let (_, speed) = st.manager.active_summary();
                let tip = format_tray_tip(speed);
                add_or_update_tray_raw(hwnd, &tip, true);
                st.last_tray_tip = tip;
                st.last_tray_update = Some(Instant::now());
            }
        });
        return LRESULT(0);
    }

    match msg {
        WM_APP_REFRESH => {
            let fg_hwnd = APP_STATE.with(|c| {
                let mut borrow = c.borrow_mut();
                let st = borrow.as_mut()?;
                if st.is_main_foreground() {
                    st.refresh_snapshot();
                    let (active, speed) = st
                        .snapshot
                        .as_ref()
                        .map(|s| (s.active_count, s.total_speed_bps))
                        .unwrap_or((0, 0));
                    sync_tray_tooltip(st, speed, active == 0);
                    st.main_hwnd()
                } else {
                    // Hidden or minimized: zero-allocation summary for throttled tray tooltip.
                    let (active, speed) = st.manager.active_summary();
                    sync_tray_tooltip(st, speed, active == 0);
                    None
                }
            });
            if let Some(main_hwnd) = fg_hwnd {
                let _ = InvalidateRect(Some(main_hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let changed = APP_STATE.with(|c| {
                let mut borrow = c.borrow_mut();
                let st = borrow.as_mut()?;
                if st.session.theme == ThemeMode::System {
                    let next_dark = resolve_dark_mode(ThemeMode::System);
                    if next_dark != st.dark_mode {
                        st.dark_mode = next_dark;
                        return Some((st.main_hwnd(), next_dark));
                    }
                }
                None
            });
            if let Some((Some(main_hwnd), dark)) = changed {
                apply_window_theme(main_hwnd, dark);
                let _ = InvalidateRect(Some(main_hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_LBUTTONDBLCLK || ev == WM_LBUTTONUP {
                let _ = ensure_main_window_visible();
            } else if ev == WM_RBUTTONUP {
                let lang = APP_STATE.with(|c| {
                    c.borrow()
                        .as_ref()
                        .map(|s| s.session.language)
                        .unwrap_or(Language::ZhCn)
                });
                let s = tr(lang);
                if let Ok(menu) = CreatePopupMenu() {
                    let w_show = to_wide(s.tray_show);
                    let w_new = to_wide(s.btn_new_download);
                    let w_pause = to_wide(s.btn_pause_all);
                    let w_quit = to_wide(s.tray_quit);
                    let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_SHOW, PCWSTR(w_show.as_ptr()));
                    let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_NEW, PCWSTR(w_new.as_ptr()));
                    let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_PAUSE_ALL, PCWSTR(w_pause.as_ptr()));
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_QUIT, PCWSTR(w_quit.as_ptr()));
                    let mut pt = POINT::default();
                    let _ = GetCursorPos(&mut pt);
                    let _ = SetForegroundWindow(hwnd);
                    let _ = TrackPopupMenu(
                        menu,
                        TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                        pt.x,
                        pt.y,
                        Some(0),
                        hwnd,
                        None,
                    );
                    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
                    let _ = DestroyMenu(menu);
                }
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            match wparam.0 & 0xFFFF {
                TRAY_CMD_SHOW => {
                    let _ = ensure_main_window_visible();
                }
                TRAY_CMD_NEW => {
                    if let Some(main_hwnd) = ensure_main_window_visible() {
                        open_add_modal(main_hwnd, None);
                    }
                }
                TRAY_CMD_PAUSE_ALL => {
                    let fg_hwnd = APP_STATE.with(|c| {
                        let mut borrow = c.borrow_mut();
                        let st = borrow.as_mut()?;
                        st.manager.pause_all();
                        let (active, speed) = st.manager.active_summary();
                        sync_tray_tooltip(st, speed, active == 0);
                        if st.is_main_foreground() {
                            st.refresh_snapshot();
                            st.main_hwnd()
                        } else {
                            None
                        }
                    });
                    if let Some(main_hwnd) = fg_hwnd {
                        let _ = InvalidateRect(Some(main_hwnd), None, false);
                    }
                }
                TRAY_CMD_QUIT => {
                    let to_destroy = APP_STATE.with(|c| {
                        if let Some(st) = c.borrow_mut().as_mut() {
                            st.quitting = true;
                            (st.add_hwnd.take(), st.settings_hwnd.take(), st.main_hwnd())
                        } else {
                            (None, None, None)
                        }
                    });
                    if let Some(h) = to_destroy.0 {
                        let _ = DestroyWindow(h);
                    }
                    if let Some(h) = to_destroy.1 {
                        let _ = DestroyWindow(h);
                    }
                    if let Some(h) = to_destroy.2 {
                        let _ = DestroyWindow(h);
                    }
                    remove_tray(hwnd);
                    let _ = DestroyWindow(hwnd);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            remove_tray(hwnd);
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    if let Some(mut main_win) = st.main_window.take() {
                        main_win.back_buffer.release();
                    }
                    if let Some(font) = st.add_font.take() {
                        let _ = DeleteObject(HGDIOBJ(font.0));
                    }
                    if let Some(font) = st.settings_font.take() {
                        let _ = DeleteObject(HGDIOBJ(font.0));
                    }
                    st.manager.shutdown();
                }
            });
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            paint_main_window(hwnd);
            LRESULT(0)
        }
        WM_SIZE => {
            let size_type = wparam.0 as u32;
            if size_type == SIZE_MINIMIZED {
                // Keep HWND alive for taskbar button, but release offscreen GDI back-buffer
                // and reclaim physical working-set pages immediately.
                APP_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        capture_window_placement(hwnd, &mut st.session);
                        if let Some(main_win) = st.main_window.as_mut() {
                            main_win.is_minimized = true;
                            main_win.back_buffer.release();
                            main_win.hits.clear();
                            main_win.hits.shrink_to_fit();
                        }
                        st.snapshot = None;
                    }
                });
                reclaim_process_memory();
            } else if size_type == SIZE_RESTORED || size_type == SIZE_MAXIMIZED {
                APP_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        if let Some(main_win) = st.main_window.as_mut() {
                            if main_win.is_minimized {
                                main_win.is_minimized = false;
                            }
                        }
                        if st.snapshot.is_none() {
                            st.refresh_snapshot();
                        }
                    }
                });
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let changed = APP_STATE.with(|c| {
                let mut borrow = c.borrow_mut();
                let st = borrow.as_mut()?;
                if st.session.theme == ThemeMode::System {
                    let next_dark = resolve_dark_mode(ThemeMode::System);
                    if next_dark != st.dark_mode {
                        st.dark_mode = next_dark;
                        return Some(next_dark);
                    }
                }
                None
            });
            if let Some(dark) = changed {
                apply_window_theme(hwnd, dark);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as i32;
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    if let Some(main_win) = st.main_window.as_ref() {
                        let cur = st.session.scroll_y.round() as i32;
                        st.session.scroll_y = (cur - delta / 2).clamp(0, main_win.max_scroll_y) as f64;
                    }
                }
            });
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let action = APP_STATE.with(|c| {
                c.borrow()
                    .as_ref()
                    .and_then(|st| st.main_window.as_ref())
                    .and_then(|m| m.hits.iter().find(|h| pt_in_rect(x, y, h.rect)).map(|h| h.action))
            });
            if let Some(act) = action {
                match act {
                    HitAction::NewDownload => open_add_modal(hwnd, None),
                    HitAction::OpenSettings => open_settings_modal(hwnd),
                    other => {
                        APP_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                match other {
                                    HitAction::Tab(t) => {
                                        st.session.filter = t;
                                        st.session.scroll_y = 0.0;
                                    }
                                    HitAction::ToggleTheme => {
                                        let next = st.manager.toggle_theme(st.dark_mode);
                                        st.session.theme = next;
                                        st.dark_mode = resolve_dark_mode(next);
                                        apply_window_theme(hwnd, st.dark_mode);
                                    }
                                    HitAction::PauseAll => st.manager.pause_all(),
                                    HitAction::ResumeAll => st.manager.resume_all(),
                                    HitAction::ClearDone => st.manager.clear_completed(),
                                    HitAction::Pause(id) => {
                                        let _ = st.manager.pause(id);
                                    }
                                    HitAction::Resume(id) => {
                                        let _ = st.manager.resume(id);
                                    }
                                    HitAction::Cancel(id) => {
                                        let _ = st.manager.cancel(id);
                                    }
                                    HitAction::Delete(id) => {
                                        let _ = st.manager.remove(id, false);
                                    }
                                    HitAction::Open(id) => {
                                        if let Some(t) = st.manager.get_task(id) {
                                            open_file(&t.final_path);
                                        }
                                    }
                                    HitAction::Reveal(id) => {
                                        if let Some(t) = st.manager.get_task(id) {
                                            reveal_task_in_folder(&t);
                                        }
                                    }
                                    HitAction::NewDownload | HitAction::OpenSettings => {}
                                }
                                st.refresh_snapshot();
                            }
                        });
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            if ctrl {
                match wparam.0 as u8 as char {
                    'N' => open_add_modal(hwnd, None),
                    'V' => {
                        let clip = read_clipboard_text(hwnd).and_then(|r| extract_http_urls(&r));
                        open_add_modal(hwnd, clip);
                    }
                    'L' => {
                        APP_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                st.manager.toggle_language();
                                st.refresh_snapshot();
                            }
                        });
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    'T' => {
                        APP_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                let next = st.manager.toggle_theme(st.dark_mode);
                                st.session.theme = next;
                                st.dark_mode = resolve_dark_mode(next);
                                apply_window_theme(hwnd, st.dark_mode);
                                st.refresh_snapshot();
                            }
                        });
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            // Hide to system tray by saving placement and destroying the transient main HWND +
            // offscreen GDI back-buffer completely (tray host HWND stays resident).
            let modals = APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    capture_window_placement(hwnd, &mut st.session);
                    if let Some(main_win) = st.main_window.as_mut() {
                        main_win.back_buffer.release();
                        main_win.hits.clear();
                        main_win.hits.shrink_to_fit();
                    }
                    st.snapshot = None;
                    (st.add_hwnd.take(), st.settings_hwnd.take())
                } else {
                    (None, None)
                }
            });
            if let Some(h) = modals.0 {
                let _ = DestroyWindow(h);
            }
            if let Some(h) = modals.1 {
                let _ = DestroyWindow(h);
            }
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let should_reclaim = APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    if let Some(mut main_win) = st.main_window.take() {
                        main_win.back_buffer.release();
                    }
                    st.snapshot = None;
                    !st.quitting
                } else {
                    false
                }
            });
            if should_reclaim {
                reclaim_process_memory();
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn add_modal_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            match id {
                ID_ADD_BROWSE => {
                    if let Some(dir) = pick_folder_windows(hwnd) {
                        if let Ok(ch) = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(
                            Some(hwnd),
                            ID_ADD_DIR as i32,
                        ) {
                            let w = to_wide(&dir.to_string_lossy());
                            let _ = SetWindowTextW(ch, PCWSTR(w.as_ptr()));
                        }
                    }
                    return LRESULT(0);
                }
                ID_ADD_OK => {
                    let url = get_control_text(hwnd, ID_ADD_URL);
                    let dir = get_control_text(hwnd, ID_ADD_DIR);
                    let name = get_control_text(hwnd, ID_ADD_NAME);
                    let threads = get_control_text(hwnd, ID_ADD_THREADS).trim().parse::<usize>().ok();
                    let ok = APP_STATE.with(|c| {
                        if let Some(st) = c.borrow_mut().as_mut() {
                            let save_dir = if dir.trim().is_empty() {
                                None
                            } else {
                                Some(PathBuf::from(dir.trim()))
                            };
                            let fname = if name.trim().is_empty() {
                                None
                            } else {
                                Some(name.trim().to_string())
                            };
                            let res = st.manager.add_batch_urls(&url, save_dir, fname, threads);
                            st.refresh_snapshot();
                            res.iter().any(|r| r.is_ok())
                        } else {
                            false
                        }
                    });
                    if ok {
                        let _ = DestroyWindow(hwnd);
                    }
                    return LRESULT(0);
                }
                ID_ADD_CANCEL => {
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
                _ => {}
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.add_hwnd = None;
                    if let Some(font) = st.add_font.take() {
                        let _ = DeleteObject(HGDIOBJ(font.0));
                    }
                    if let Some(main_hwnd) = st.main_hwnd() {
                        let _ = EnableWindow(main_hwnd, true);
                        let _ = SetForegroundWindow(main_hwnd);
                        let _ = InvalidateRect(Some(main_hwnd), None, false);
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn settings_modal_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            match id {
                ID_SET_BROWSE => {
                    if let Some(dir) = pick_folder_windows(hwnd) {
                        if let Ok(ch) = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(
                            Some(hwnd),
                            ID_SET_DIR as i32,
                        ) {
                            let w = to_wide(&dir.to_string_lossy());
                            let _ = SetWindowTextW(ch, PCWSTR(w.as_ptr()));
                        }
                    }
                    return LRESULT(0);
                }
                ID_SET_OK => {
                    let dir = get_control_text(hwnd, ID_SET_DIR);
                    let threads = get_control_text(hwnd, ID_SET_THREADS).trim().parse::<usize>().ok();
                    let conc = get_control_text(hwnd, ID_SET_CONCURRENT).trim().parse::<usize>().ok();
                    let speed_kb = get_control_text(hwnd, ID_SET_SPEED).trim().parse::<u64>().ok();
                    let proxy = get_control_text(hwnd, ID_SET_PROXY);
                    let is_theme_light = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(
                        Some(hwnd),
                        ID_SET_THEME_LIGHT as i32,
                    )
                    .map(|ch| SendMessageW(ch, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0 == 1)
                    .unwrap_or(false);
                    let is_theme_dark = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(
                        Some(hwnd),
                        ID_SET_THEME_DARK as i32,
                    )
                    .map(|ch| SendMessageW(ch, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0 == 1)
                    .unwrap_or(false);
                    let is_en = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(
                        Some(hwnd),
                        ID_SET_EN as i32,
                    )
                    .map(|ch| SendMessageW(ch, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0 == 1)
                    .unwrap_or(false);

                    APP_STATE.with(|c| {
                        if let Some(st) = c.borrow_mut().as_mut() {
                            let mut cfg = st.manager.config();
                            if !dir.trim().is_empty() {
                                cfg.default_dir = PathBuf::from(dir.trim());
                            }
                            if let Some(t) = threads {
                                cfg.default_connections = t.clamp(1, 32);
                            }
                            if let Some(cc) = conc {
                                cfg.max_concurrent_tasks = cc.clamp(1, 16);
                            }
                            if let Some(kb) = speed_kb {
                                cfg.speed_limit_bps = kb.saturating_mul(1024);
                            }
                            cfg.proxy_url = if proxy.trim().is_empty() {
                                None
                            } else {
                                Some(proxy.trim().to_string())
                            };
                            cfg.theme = if is_theme_light {
                                ThemeMode::Light
                            } else if is_theme_dark {
                                ThemeMode::Dark
                            } else {
                                ThemeMode::System
                            };
                            cfg.language = if is_en { Language::EnUs } else { Language::ZhCn };
                            st.session.theme = cfg.theme;
                            st.session.language = cfg.language;
                            st.dark_mode = resolve_dark_mode(cfg.theme);
                            if let Some(main_hwnd) = st.main_hwnd() {
                                apply_window_theme(main_hwnd, st.dark_mode);
                            }
                            let _ = st.manager.update_config(cfg);
                            st.refresh_snapshot();
                        }
                    });
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
                ID_SET_CANCEL => {
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
                _ => {}
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.settings_hwnd = None;
                    if let Some(font) = st.settings_font.take() {
                        let _ = DeleteObject(HGDIOBJ(font.0));
                    }
                    if let Some(main_hwnd) = st.main_hwnd() {
                        let _ = EnableWindow(main_hwnd, true);
                        let _ = SetForegroundWindow(main_hwnd);
                        let _ = InvalidateRect(Some(main_hwnd), None, false);
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn run(manager: DownloadManager, start_instant: Instant) {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let icon = LoadIconW(None, IDI_APPLICATION).unwrap_or_default();

        // 1. Register persistent 0x0 top-level tool window class for system tray + Explorer broadcasts.
        let tray_cls = WNDCLASSW {
            lpfnWndProc: Some(tray_host_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: w!("BoltDLTrayHost"),
            ..Default::default()
        };
        RegisterClassW(&tray_cls);

        // 2. Register transient main drawing window + modal dialog classes.
        let main_cls = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(main_wnd_proc),
            hInstance: hinst.into(),
            hCursor: cursor,
            hIcon: icon,
            lpszClassName: w!("BoltDLMainWindow"),
            ..Default::default()
        };
        RegisterClassW(&main_cls);

        let add_cls = WNDCLASSW {
            lpfnWndProc: Some(add_modal_proc),
            hInstance: hinst.into(),
            hCursor: cursor,
            hbrBackground: HBRUSH(
                (windows::Win32::Graphics::Gdi::COLOR_BTNFACE.0 + 1) as *mut std::ffi::c_void,
            ),
            lpszClassName: w!("BoltAddModalClass"),
            ..Default::default()
        };
        RegisterClassW(&add_cls);

        let set_cls = WNDCLASSW {
            lpfnWndProc: Some(settings_modal_proc),
            hInstance: hinst.into(),
            hCursor: cursor,
            hbrBackground: HBRUSH(
                (windows::Win32::Graphics::Gdi::COLOR_BTNFACE.0 + 1) as *mut std::ffi::c_void,
            ),
            lpszClassName: w!("BoltSettingsModalClass"),
            ..Default::default()
        };
        RegisterClassW(&set_cls);

        // Never-shown 0x0 top-level tool window (NOT HWND_MESSAGE) so it receives `TaskbarCreated`
        // broadcasts on Explorer restarts while consuming zero GDI bitmap surfaces.
        let tray_hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            w!("BoltDLTrayHost"),
            w!("BoltDLTrayHost"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .expect("Failed to create Win32 tray host window");

        let taskbar_created_msg = RegisterWindowMessageW(w!("TaskbarCreated"));

        let cfg = manager.config();
        let mut session = UiSessionState::from_config(&cfg);
        let dark_mode = resolve_dark_mode(cfg.theme);
        session.startup_ms = start_instant.elapsed().as_secs_f64() * 1000.0;

        APP_STATE.with(|c| {
            *c.borrow_mut() = Some(WinAppState {
                manager: manager.clone(),
                tray_hwnd,
                taskbar_created_msg,
                session,
                dark_mode,
                snapshot: None,
                main_window: None,
                add_hwnd: None,
                add_font: None,
                settings_hwnd: None,
                settings_font: None,
                last_tray_tip: "BoltDL".to_string(),
                last_tray_update: None,
                quitting: false,
            });
        });

        add_or_update_tray_raw(tray_hwnd, "BoltDL", true);
        let _ = ensure_main_window_visible();

        // Zero-polling push updates: post WM_APP_REFRESH to the persistent tray host HWND
        // so destroying/recreating the transient main HWND never disrupts event delivery.
        let tray_hwnd_raw = tray_hwnd.0 as usize;
        let mut rx = manager.subscribe();
        manager.runtime_handle().spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(EngineEvent::SnapshotUpdated)
                    | Ok(EngineEvent::TaskCompleted { .. })
                    | Ok(EngineEvent::TaskFailed { .. })
                    | Ok(EngineEvent::ConfigUpdated)
                    | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        let h = HWND(tray_hwnd_raw as *mut std::ffi::c_void);
                        let _ = PostMessageW(Some(h), WM_APP_REFRESH, WPARAM(0), LPARAM(0));
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        CoUninitialize();
    }
}
