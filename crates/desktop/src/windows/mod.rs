#![allow(unsafe_op_in_unsafe_fn)]

mod canvas;
mod glyph;
mod picker;

use glyph::Glyph;

use canvas::{rgb, Canvas};
use crate::add_download::{Batch, Preview};
use crate::platform::{
    batch_actions, card_layout, empty_text, export_embedded_extension, extension_install_dir,
    extract_http_urls, fit_middle, format_startup_secs, format_task_meta, format_task_right_status,
    has_embedded_extension, localized, open_browser_extensions_page_with_url, open_file, open_url,
    progress_sweep, reveal_in_folder, reveal_task_in_folder, search_hint, DownloadSettings,
    FilterTab, APP_AUTHOR, APP_LICENSE, CHROME_EXTENSIONS_URL, EXTENSION_RELEASE_ZIP_URL,
    GITHUB_RELEASES_URL, GITHUB_REPO_URL,
};
use boltdl_core::{
    format_speed, tr, BridgeHandle, BridgeHooks, CloseDecision, DownloadManager, DownloadRequest,
    DownloadTask, EngineEvent, EngineSnapshot, Language, TaskId, TaskStatus, ThemeMode,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;
use windows::core::{w, PCSTR, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, COLORREF, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM,
    LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, GetDC,
    InvalidateRect, ReleaseDC, ScreenToClient, SelectObject, SetBkColor, SetTextColor,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CALCRECT,
    DT_CENTER, DT_EDITCONTROL, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE,
    DT_VCENTER, DT_WORDBREAK, FF_SWISS, FW_MEDIUM, FW_NORMAL, FW_SEMIBOLD, HBRUSH, HDC, HFONT,
    HGDIOBJ, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
    COPYDATASTRUCT,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_DWORD,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, SetWindowTheme, EM_SETCUEBANNER, EM_SETSEL, ICC_STANDARD_CLASSES,
    INITCOMMONCONTROLSEX, WM_MOUSELEAVE,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL,
    VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, FileOpenDialog, IFileOpenDialog,
    Shell_NotifyIconW, FOS_PICKFOLDERS, HDROP, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GetClientRect, GetCursorPos, GetDlgItem, GetMessageW,
    GetSystemMetrics, GetWindowTextLengthW, GetWindowTextW, IsIconic, IsWindowVisible, KillTimer,
    LoadCursorW, LoadIconW, LoadImageW, MoveWindow, PostMessageW, PostQuitMessage,
    RegisterClassExW, SendMessageW, SetCursor, SetForegroundWindow, SetTimer, SetWindowTextW,
    ShowWindow, TrackPopupMenu, TranslateMessage, SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
    WM_DPICHANGED, WM_GETMINMAXINFO, MINMAXINFO, WM_SETICON, ICON_BIG, ICON_SMALL,
    CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, EN_KILLFOCUS, EN_SETFOCUS,
    ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN, HICON, HMENU, HTCLIENT, IDC_ARROW,
    IDC_HAND, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, MF_SEPARATOR, MF_STRING, MSG,
    SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SW_HIDE, SW_RESTORE, SW_SHOW, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WINDOW_STYLE, WM_APP, WM_CLOSE, WM_COMMAND, WM_COPYDATA,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DROPFILES, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SETFONT, WM_SETTINGCHANGE, WM_SIZE, WM_TIMER, WNDCLASSEXW, WS_CHILD,
    WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE,
};

const WM_APP_REFRESH: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const WM_APP_UPDATE: u32 = WM_APP + 4;
const WM_APP_SHOW: u32 = WM_APP + 3;
const TIMER_ANIM: usize = 1;

const TRAY_ICON_ID: u32 = 1;
// Group icon resource IDs match crates/desktop/build.rs.
const TRAY_ICON_RES_ID: PCWSTR = PCWSTR(2usize as *const u16);
const APP_ICON_RES_ID: PCWSTR = PCWSTR(1usize as *const u16);
const COPYDATA_ADD_URLS: usize = 0x424F_4C54;

const ID_ADD_URL: usize = 1001;
const ID_ADD_DIR: usize = 1002;
const ID_ADD_BROWSE: usize = 1003;
const ID_ADD_NAME: usize = 1004;
const ID_ADD_THREADS: usize = 1005;
const ID_ADD_OK: usize = 1006;
const ID_ADD_CANCEL: usize = 1007;
const ID_ADD_HEADERS: usize = 1008;
const ID_ADVANCED: usize = 1010;
const ID_ADD_TORRENT: usize = 1009;

const ID_SEARCH: usize = 2020;
const ID_SET_TOKEN: usize = 2021;
const ID_SET_CAP: usize = 2022;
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
const ID_SET_CLOSE_MIN: usize = 2014;
const ID_SET_CLOSE_QUIT: usize = 2015;
const ID_SET_BRIDGE_PORT: usize = 2016;
const ID_SET_BRIDGE_TOGGLE: usize = 2017;
const ID_SET_INSTALL_EXT: usize = 2019;
const ID_EXT_PRIMARY: usize = 2020;
const ID_EXT_COPY_PATH: usize = 2021;
const ID_EXT_OPEN_BROWSER: usize = 2022;
const ID_EXT_RELEASES: usize = 2023;

const ID_UPD_URL: usize = 3001;
const ID_UPD_OK: usize = 3002;
const ID_UPD_CANCEL: usize = 3003;

const CMD_TRAY_SHOW: usize = 4001;
const CMD_TRAY_NEW: usize = 4002;
const CMD_TRAY_PAUSE_ALL: usize = 4003;
const CMD_TRAY_RESUME_ALL: usize = 4004;
const CMD_TRAY_QUIT: usize = 4005;

const CMD_CTX_OPEN: usize = 5001;
const CMD_CTX_REVEAL: usize = 5002;
const CMD_CTX_COPY_URL: usize = 5003;
const CMD_CTX_UPDATE_URL: usize = 5004;
const CMD_CTX_OPEN_IN_BROWSER: usize = 5005;
const CMD_CTX_VIEW_ERROR: usize = 5006;
const CMD_CTX_DELETE_RECORD: usize = 5007;
const CMD_CTX_DELETE_FILE: usize = 5008;

const SIDEBAR_W: i32 = 204;
const TOOLBAR_H: i32 = 56;
const CARD_PAD_X: i32 = 18;
const CARD_GAP_Y: i32 = 10;

const CF_UNICODETEXT_ID: u32 = 13;

pub struct SingleInstanceGuard(HANDLE);

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

/// Zero-thread `<0.02 ms` Win32 single-instance mutex + URL handoff via `WM_COPYDATA`.
pub fn acquire_single_instance(initial_urls: &[String]) -> Option<SingleInstanceGuard> {
    unsafe {
        let Ok(handle) = CreateMutexW(None, false, w!("Local\\BoltDL_SingleInstance_v1")) else {
            return Some(SingleInstanceGuard(HANDLE::default()));
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            if let Ok(existing) = FindWindowW(w!("BoltDLMainWindow"), PCWSTR::null()) {
                if !existing.is_invalid() {
                    let _ = PostMessageW(Some(existing), WM_APP_SHOW, WPARAM(0), LPARAM(0));
                    if !initial_urls.is_empty() {
                        let joined = initial_urls.join("\n");
                        let wide = to_wide(&joined);
                        let cds = COPYDATASTRUCT {
                            dwData: COPYDATA_ADD_URLS,
                            cbData: (wide.len() * std::mem::size_of::<u16>()) as u32,
                            lpData: wide.as_ptr() as *mut std::ffi::c_void,
                        };
                        let _ = SendMessageW(
                            existing,
                            WM_COPYDATA,
                            Some(WPARAM(0)),
                            Some(LPARAM(&cds as *const COPYDATASTRUCT as isize)),
                        );
                    }
                }
            }
            let _ = CloseHandle(handle);
            return None;
        }
        Some(SingleInstanceGuard(handle))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveView {
    Tasks,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OverlayKind {
    Add,
    UpdateUrl(TaskId),
    About,
    ExtGuide,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AlertKind {
    Warning,
    Danger,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum AlertAction {
    None,
    DeleteTaskWithFile(TaskId),
    QuitApp,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnKind {
    Primary,
    Secondary,
    Danger,
}

struct AlertOverlay {
    kind: AlertKind,
    title: String,
    body: String,
    confirm_label: String,
    cancel_label: Option<String>,
    confirm_kind: BtnKind,
    default_confirm: bool,
    action: AlertAction,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum HitAction {
    Tab(FilterTab),
    ToggleTheme,
    ToggleSettings,
    OpenAbout,
    OpenGitHub,
    CheckUpdates,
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
    FocusField(usize),
    FormBtn(usize),
    SettingsChoice(usize),
    CloseOverlay,
    AlertConfirm,
    AlertCancel,
}

#[derive(Clone, Copy)]
struct HitZone {
    rect: RECT,
    action: HitAction,
    pointer: bool,
}

#[derive(Clone, Copy)]
struct CardZone {
    rect: RECT,
    id: TaskId,
}

#[derive(Clone, Copy)]
struct SettingsFormState {
    theme: ThemeMode,
    minimize_to_tray: bool,
    language: Language,
    browser_bridge_enabled: bool,
}

struct Palette {
    bg: COLORREF,
    sidebar_bg: COLORREF,
    sidebar_hover: COLORREF,
    card_bg: COLORREF,
    overlay_bg: COLORREF,
    overlay_footer_bg: COLORREF,
    input_bg: COLORREF,
    border: COLORREF,
    border_strong: COLORREF,
    text: COLORREF,
    text_secondary: COLORREF,
    text_muted: COLORREF,
    accent: COLORREF,
    primary: COLORREF,
    accent_hover: COLORREF,
    accent_soft: COLORREF,
    chip_sel_bg: COLORREF,
    chip_sel_border: COLORREF,
    pill_bg: COLORREF,
    pill_hover: COLORREF,
    btn_sec_bg: COLORREF,
    btn_sec_hover: COLORREF,
    danger: COLORREF,
    danger_hover: COLORREF,
    danger_soft: COLORREF,
    warn_soft: COLORREF,
    scrim: COLORREF,
    scrim_alpha: f32,
    shadow_alpha: f32,
    track_bg: COLORREF,
    green: COLORREF,
    bar_green: COLORREF,
    orange: COLORREF,
    bar_orange: COLORREF,
    red: COLORREF,
    seg_active: COLORREF,
    seg_done: COLORREF,
}

impl Palette {
    fn for_theme(dark: bool) -> Self {
        if dark {
            Self {
                bg: rgb(28, 29, 31),
                sidebar_bg: rgb(32, 33, 36),
                sidebar_hover: rgb(44, 46, 52),
                card_bg: rgb(37, 38, 41),
                overlay_bg: rgb(38, 40, 44),
                overlay_footer_bg: rgb(33, 35, 39),
                input_bg: rgb(46, 48, 54),
                border: rgb(56, 58, 65),
                border_strong: rgb(82, 85, 96),
                text: rgb(244, 245, 248),
                text_secondary: rgb(206, 211, 222),
                text_muted: rgb(156, 163, 178),
                accent: rgb(96, 172, 255),
                primary: rgb(37, 123, 255),
                accent_hover: rgb(60, 138, 255),
                accent_soft: rgb(34, 54, 80),
                chip_sel_bg: rgb(40, 56, 78),
                chip_sel_border: rgb(82, 144, 232),
                pill_bg: rgb(45, 47, 52),
                pill_hover: rgb(58, 60, 68),
                btn_sec_bg: rgb(53, 55, 62),
                btn_sec_hover: rgb(66, 69, 78),
                danger: rgb(224, 82, 82),
                danger_hover: rgb(238, 96, 96),
                danger_soft: rgb(68, 36, 40),
                warn_soft: rgb(68, 54, 28),
                scrim: rgb(6, 8, 12),
                scrim_alpha: 0.56,
                shadow_alpha: 0.42,
                track_bg: rgb(54, 56, 62),
                green: rgb(50, 210, 114),
                bar_green: rgb(50, 210, 114),
                orange: rgb(251, 176, 59),
                bar_orange: rgb(251, 176, 59),
                red: rgb(248, 113, 113),
                seg_active: rgb(38, 186, 250),
                seg_done: rgb(32, 128, 245),
            }
        } else {
            Self {
                bg: rgb(246, 247, 249),
                sidebar_bg: rgb(240, 242, 246),
                sidebar_hover: rgb(230, 234, 241),
                card_bg: rgb(255, 255, 255),
                overlay_bg: rgb(255, 255, 255),
                overlay_footer_bg: rgb(247, 248, 251),
                input_bg: rgb(249, 250, 252),
                border: rgb(226, 229, 235),
                border_strong: rgb(198, 204, 214),
                text: rgb(24, 26, 32),
                text_secondary: rgb(74, 82, 96),
                text_muted: rgb(104, 112, 126),
                accent: rgb(15, 111, 255),
                primary: rgb(15, 111, 255),
                accent_hover: rgb(32, 124, 255),
                accent_soft: rgb(228, 240, 255),
                chip_sel_bg: rgb(240, 246, 255),
                chip_sel_border: rgb(146, 190, 248),
                pill_bg: rgb(243, 244, 247),
                pill_hover: rgb(233, 236, 242),
                btn_sec_bg: rgb(255, 255, 255),
                btn_sec_hover: rgb(242, 245, 250),
                danger: rgb(220, 56, 56),
                danger_hover: rgb(198, 42, 42),
                danger_soft: rgb(254, 232, 232),
                warn_soft: rgb(254, 245, 210),
                scrim: rgb(15, 20, 32),
                scrim_alpha: 0.36,
                shadow_alpha: 0.22,
                track_bg: rgb(232, 235, 240),
                green: rgb(24, 155, 82),
                bar_green: rgb(40, 196, 106),
                orange: rgb(206, 119, 6),
                bar_orange: rgb(245, 158, 11),
                red: rgb(229, 57, 53),
                seg_active: rgb(34, 184, 248),
                seg_done: rgb(31, 120, 245),
            }
        }
    }
}

struct EditEntry {
    id: usize,
    hwnd: HWND,
    multiline: bool,
}

struct WinAppState {
    updater: crate::updates::Updater,
    expanded: bool,
    preview: Preview,
    manager: DownloadManager,
    view: ActiveView,
    search: String,
    query: String,
    filter: FilterTab,
    scroll_y: i32,
    max_scroll_y: i32,
    settings_scroll_y: i32,
    settings_max_scroll_y: i32,
    snapshot: EngineSnapshot,
    hits: Vec<HitZone>,
    hovered_hit: Option<usize>,
    tracking_mouse: bool,
    cards: Vec<CardZone>,
    dark_mode: bool,
    startup_ms: f64,
    overlay: Option<OverlayKind>,
    overlay_card_rect: Option<RECT>,
    ext_guide_status: Option<(String, bool)>,
    ext_path_copied: bool,
    alert: Option<AlertOverlay>,
    alert_card_rect: Option<RECT>,
    active_edits: Vec<EditEntry>,
    edit_font: Option<HFONT>,
    focused_edit: Option<usize>,
    settings_form: SettingsFormState,
    edit_light_brush: HBRUSH,
    edit_dark_brush: HBRUSH,
    last_tray_tip: String,
    anim_started: std::time::Instant,
    anim_timer_on: bool,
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

#[inline]
fn scale_f(px: f32, dpi: u32) -> f32 {
    px * (dpi as f32) / 96.0
}

#[inline]
fn hairline_w(dpi: u32) -> f32 {
    (dpi as f32 / 96.0).clamp(1.0, 2.0)
}

fn rect_xywh(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}

fn pt_in_rect(x: i32, y: i32, r: RECT) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

unsafe fn request_mouse_leave(hwnd: HWND) {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    let _ = TrackMouseEvent(&mut tme);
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

/// Enable native dark/light styling for Win32 popup menus (`TrackPopupMenu`) via
/// `uxtheme.dll` ordinals 135 (`SetPreferredAppMode`) & 136 (`FlushMenuThemes`).
unsafe fn apply_uxtheme_menu_mode(dark_mode: bool) {
    let hmod = GetModuleHandleW(w!("uxtheme.dll"))
        .or_else(|_| LoadLibraryW(w!("uxtheme.dll")));
    let Ok(hmod) = hmod else {
        return;
    };
    if let Some(proc_pref) = GetProcAddress(hmod, PCSTR(135usize as *const u8)) {
        let set_preferred: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(proc_pref);
        // 2 = ForceDark, 3 = ForceLight
        let _ = set_preferred(if dark_mode { 2 } else { 3 });
    }
    if let Some(proc_flush) = GetProcAddress(hmod, PCSTR(136usize as *const u8)) {
        let flush_menus: unsafe extern "system" fn() = std::mem::transmute(proc_flush);
        flush_menus();
    }
}

unsafe fn apply_window_theme(hwnd: HWND, dark_mode: bool) {
    apply_uxtheme_menu_mode(dark_mode);
    let dark_val: i32 = if dark_mode { 1 } else { 0 };
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &dark_val as *const i32 as *const std::ffi::c_void,
        std::mem::size_of::<i32>() as u32,
    );
    let corner_pref = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &corner_pref as *const _ as *const std::ffi::c_void,
        std::mem::size_of_val(&corner_pref) as u32,
    );
}

unsafe fn apply_edit_theme(ctrl: HWND, dark_mode: bool) {
    if dark_mode {
        let _ = SetWindowTheme(ctrl, w!("DarkMode_Explorer"), PCWSTR::null());
    } else {
        let _ = SetWindowTheme(ctrl, w!("Explorer"), PCWSTR::null());
    }
}

unsafe fn set_edit_cue_banner(ctrl: HWND, placeholder: &str) {
    let wide = to_wide(placeholder);
    SendMessageW(
        ctrl,
        EM_SETCUEBANNER,
        Some(WPARAM(1)),
        Some(LPARAM(wide.as_ptr() as isize)),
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

fn write_clipboard_text(hwnd: HWND, text: &str) {
    unsafe {
        if OpenClipboard(Some(hwnd)).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let wide = to_wide(text);
        let bytes_len = wide.len() * std::mem::size_of::<u16>();
        if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes_len) {
            let dst = GlobalLock(hmem) as *mut u16;
            if !dst.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
                let _ = GlobalUnlock(hmem);
                let _ = SetClipboardData(CF_UNICODETEXT_ID, Some(HANDLE(hmem.0)));
            }
        }
        let _ = CloseClipboard();
    }
}

fn get_control_text(parent: HWND, id: usize) -> String {
    unsafe {
        let Ok(child) = GetDlgItem(Some(parent), id as i32) else {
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

fn pick_torrent_file_windows(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        let filters = [
            COMDLG_FILTERSPEC {
                pszName: w!("BitTorrent (*.torrent)"),
                pszSpec: w!("*.torrent"),
            },
            COMDLG_FILTERSPEC {
                pszName: w!("All Files (*.*)"),
                pszSpec: w!("*.*"),
            },
        ];
        let _ = dialog.SetFileTypes(&filters);
        let _ = dialog.SetFileTypeIndex(1);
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

fn pick_folder_windows(owner: HWND) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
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

unsafe fn setup_tray_icon(hwnd: HWND, icon: HICON, tip: &str) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_APP_TRAY,
        hIcon: icon,
        ..Default::default()
    };
    write_tray_tip(&mut nid.szTip, tip);
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn update_tray_tooltip(hwnd: HWND, tip: &str) {
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_TIP,
        ..Default::default()
    };
    write_tray_tip(&mut nid.szTip, tip);
    let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        ..Default::default()
    };
    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
}

fn write_tray_tip(buf: &mut [u16; 128], tip: &str) {
    buf.fill(0);
    for (idx, unit) in tip.encode_utf16().take(buf.len() - 1).enumerate() {
        buf[idx] = unit;
    }
}

unsafe fn restore_main_window(hwnd: HWND) {
    if IsIconic(hwnd).into() {
        let _ = ShowWindow(hwnd, SW_RESTORE);
    } else {
        let _ = ShowWindow(hwnd, SW_SHOW);
    }
    let _ = SetForegroundWindow(hwnd);
    let _ = InvalidateRect(Some(hwnd), None, false);
}

unsafe fn create_ui_font(pt: i32, weight: i32, dpi: u32) -> HFONT {
    create_ui_font_f(pt as f32, weight, dpi)
}

unsafe fn create_ui_font_f(pt: f32, weight: i32, dpi: u32) -> HFONT {
    let height = -((pt * dpi as f32) / 72.0).round() as i32;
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
        w!("Segoe UI"),
    )
}

unsafe fn measure_wrapped_text_height(
    hwnd: HWND,
    text: &str,
    width_px: i32,
    font: HFONT,
) -> i32 {
    let hdc = GetDC(Some(hwnd));
    let old_font = SelectObject(hdc, HGDIOBJ(font.0));
    let mut r = RECT {
        left: 0,
        top: 0,
        right: width_px.max(40),
        bottom: 0,
    };
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let h = DrawTextW(
        hdc,
        &mut wide,
        &mut r,
        DT_CALCRECT | DT_WORDBREAK | DT_EDITCONTROL | DT_NOPREFIX,
    );
    SelectObject(hdc, old_font);
    let _ = ReleaseDC(Some(hwnd), hdc);
    h.max(r.bottom - r.top).max(16)
}

// ---------------------------------------------------------------------------
// Deterministic Layouts for Embedded Settings & In-Window Floating Cards
// ---------------------------------------------------------------------------

struct AddCardLayout {
    toggle: RECT,
    summary: RECT,
    card: RECT,
    header_div_y: i32,
    footer_div_y: i32,
    title: RECT,
    close_btn: RECT,
    url_label: RECT,
    url_box: RECT,
    hdr_label: RECT,
    hdr_box: RECT,
    dir_label: RECT,
    dir_box: RECT,
    browse_btn: RECT,
    name_label: RECT,
    name_box: RECT,
    thr_label: RECT,
    thr_box: RECT,
    torrent_btn: RECT,
    cancel_btn: RECT,
    ok_btn: RECT,
}

fn compute_add_layout(
    width: i32,
    height: i32,
    dpi: u32,
    expanded: bool,
    batch: bool,
) -> AddCardLayout {
    let pad = scale(22, dpi);
    let cw = scale(540, dpi).min((width - scale(48, dpi)).max(scale(360, dpi)));
    let ch = scale(if expanded { 470 } else { 352 }, dpi);
    let cx = (width - cw) / 2;
    let cy = ((height - ch) / 2).max(0);
    let card = rect_xywh(cx, cy, cw, ch);

    let header_h = scale(44, dpi);
    let footer_h = scale(54, dpi);
    let header_div_y = cy + header_h;
    let footer_div_y = cy + ch - footer_h;

    let close_sz = scale(28, dpi);
    let close_btn = rect_xywh(
        card.right - pad - close_sz + scale(4, dpi),
        cy + (header_h - close_sz) / 2,
        close_sz,
        close_sz,
    );
    let title = RECT {
        left: cx + pad,
        top: cy,
        right: close_btn.left - scale(8, dpi),
        bottom: header_div_y,
    };

    let inner_x = cx + pad;
    let inner_w = cw - pad * 2;

    let row = |y, h| rect_xywh(inner_x, cy + scale(y, dpi), inner_w, scale(h, dpi));
    let url_label = row(54, 20);
    let torrent_btn = rect_xywh(
        card.right - pad - scale(134, dpi),
        cy + scale(49, dpi),
        scale(134, dpi),
        scale(28, dpi),
    );
    let url_box = row(82, 88);
    let summary = row(173, 20);
    let dir_label = row(200, 18);
    let mut dir_box = row(221, 32);
    dir_box.right -= scale(92, dpi);
    let browse_btn = rect_xywh(
        dir_box.right + scale(8, dpi),
        dir_box.top,
        scale(84, dpi),
        scale(32, dpi),
    );
    let toggle = rect_xywh(
        inner_x,
        cy + scale(260, dpi),
        scale(162, dpi),
        scale(28, dpi),
    );
    let thr_w = scale(128, dpi);
    let name_w = inner_w - thr_w - scale(12, dpi);
    let name_label = rect_xywh(inner_x, cy + scale(291, dpi), name_w, scale(18, dpi));
    let name_box = rect_xywh(inner_x, cy + scale(311, dpi), name_w, scale(30, dpi));
    let tx = if batch {
        inner_x
    } else {
        card.right - pad - thr_w
    };
    let thr_label = rect_xywh(tx, name_label.top, thr_w, scale(18, dpi));
    let thr_box = rect_xywh(tx, name_box.top, thr_w, scale(30, dpi));
    let hdr_label = row(346, 18);
    let hdr_box = row(366, 44);

    let btn_h = scale(32, dpi);
    let btn_y = footer_div_y + (footer_h - btn_h) / 2;
    let ok_w = scale(166, dpi);
    let cancel_w = scale(82, dpi);
    let ok_btn = rect_xywh(card.right - pad - ok_w, btn_y, ok_w, btn_h);
    let cancel_btn = rect_xywh(ok_btn.left - scale(10, dpi) - cancel_w, btn_y, cancel_w, btn_h);

    AddCardLayout {
        toggle,
        summary,
        card,
        header_div_y,
        footer_div_y,
        title,
        close_btn,
        url_label,
        url_box,
        hdr_label,
        hdr_box,
        dir_label,
        dir_box,
        browse_btn,
        name_label,
        name_box,
        thr_label,
        thr_box,
        torrent_btn,
        cancel_btn,
        ok_btn,
    }
}

struct UpdateUrlLayout {
    card: RECT,
    header_div_y: i32,
    footer_div_y: i32,
    title: RECT,
    close_btn: RECT,
    prompt: RECT,
    url_box: RECT,
    cancel_btn: RECT,
    ok_btn: RECT,
}

fn compute_update_url_layout(width: i32, height: i32, dpi: u32) -> UpdateUrlLayout {
    let pad = scale(22, dpi);
    let cw = scale(520, dpi).min((width - scale(48, dpi)).max(scale(320, dpi)));
    let ch = scale(218, dpi);
    let cx = (width - cw) / 2;
    let cy = ((height - ch) / 2).max(scale(16, dpi));
    let card = rect_xywh(cx, cy, cw, ch);

    let header_h = scale(48, dpi);
    let footer_h = scale(56, dpi);
    let header_div_y = cy + header_h;
    let footer_div_y = cy + ch - footer_h;

    let close_sz = scale(28, dpi);
    let close_btn = rect_xywh(
        card.right - pad - close_sz + scale(4, dpi),
        cy + (header_h - close_sz) / 2,
        close_sz,
        close_sz,
    );
    let title = RECT {
        left: cx + pad,
        top: cy,
        right: close_btn.left - scale(8, dpi),
        bottom: header_div_y,
    };

    let inner_x = cx + pad;
    let inner_w = cw - pad * 2;
    let prompt = rect_xywh(inner_x, header_div_y + scale(14, dpi), inner_w, scale(34, dpi));
    let url_box = rect_xywh(inner_x, header_div_y + scale(54, dpi), inner_w, scale(34, dpi));

    let btn_h = scale(32, dpi);
    let btn_y = footer_div_y + (footer_h - btn_h) / 2;
    let ok_w = scale(88, dpi);
    let cancel_w = scale(82, dpi);
    let ok_btn = rect_xywh(card.right - pad - ok_w, btn_y, ok_w, btn_h);
    let cancel_btn = rect_xywh(ok_btn.left - scale(10, dpi) - cancel_w, btn_y, cancel_w, btn_h);

    UpdateUrlLayout {
        card,
        header_div_y,
        footer_div_y,
        title,
        close_btn,
        prompt,
        url_box,
        cancel_btn,
        ok_btn,
    }
}

struct AboutOverlayLayout {
    card: RECT,
    header_div_y: i32,
    footer_div_y: i32,
    title: RECT,
    close_btn: RECT,
    badge: RECT,
    brand: RECT,
    version_pill: RECT,
    tagline: RECT,
    desc: RECT,
    meta_box: RECT,
    github_btn: RECT,
    updates_btn: RECT,
}

fn compute_about_layout(width: i32, height: i32, dpi: u32) -> AboutOverlayLayout {
    let pad = scale(22, dpi);
    let cw = scale(412, dpi).min((width - scale(48, dpi)).max(scale(320, dpi)));
    let ch = scale(366, dpi);
    let cx = (width - cw) / 2;
    let cy = ((height - ch) / 2).max(scale(16, dpi));
    let card = rect_xywh(cx, cy, cw, ch);

    let header_h = scale(48, dpi);
    let footer_h = scale(56, dpi);
    let header_div_y = cy + header_h;
    let footer_div_y = cy + ch - footer_h;

    let close_sz = scale(28, dpi);
    let close_btn = rect_xywh(
        card.right - pad - close_sz + scale(4, dpi),
        cy + (header_h - close_sz) / 2,
        close_sz,
        close_sz,
    );
    let title = RECT {
        left: cx + pad,
        top: cy,
        right: close_btn.left - scale(8, dpi),
        bottom: header_div_y,
    };

    let inner_x = cx + pad;
    let inner_w = cw - pad * 2;

    let badge_sz = scale(56, dpi);
    let badge = rect_xywh(
        cx + (cw - badge_sz) / 2,
        header_div_y + scale(18, dpi),
        badge_sz,
        badge_sz,
    );
    let brand = rect_xywh(inner_x, badge.bottom + scale(8, dpi), inner_w, scale(26, dpi));
    let pill_w = scale(68, dpi);
    let version_pill = rect_xywh(
        cx + (cw - pill_w) / 2,
        brand.bottom + scale(4, dpi),
        pill_w,
        scale(20, dpi),
    );
    let tagline = rect_xywh(
        inner_x,
        version_pill.bottom + scale(10, dpi),
        inner_w,
        scale(22, dpi),
    );
    let desc = rect_xywh(
        inner_x + scale(4, dpi),
        tagline.bottom + scale(4, dpi),
        inner_w - scale(8, dpi),
        scale(48, dpi),
    );
    let meta_box = rect_xywh(
        inner_x,
        desc.bottom + scale(8, dpi),
        inner_w,
        scale(30, dpi),
    );

    let btn_h = scale(32, dpi);
    let btn_y = footer_div_y + (footer_h - btn_h) / 2;
    let gap = scale(12, dpi);
    let half_w = (inner_w - gap) / 2;
    let github_btn = rect_xywh(inner_x, btn_y, half_w, btn_h);
    let updates_btn = rect_xywh(github_btn.right + gap, btn_y, inner_w - half_w - gap, btn_h);

    AboutOverlayLayout {
        card,
        header_div_y,
        footer_div_y,
        title,
        close_btn,
        badge,
        brand,
        version_pill,
        tagline,
        desc,
        meta_box,
        github_btn,
        updates_btn,
    }
}

struct SettingsPageLayout {
    header_title: RECT,
    cancel_btn: RECT,
    save_btn: RECT,
    card1: RECT,
    dir_label: RECT,
    dir_box: RECT,
    browse_btn: RECT,
    thr_label: RECT,
    thr_box: RECT,
    conc_label: RECT,
    conc_box: RECT,
    spd_label: RECT,
    spd_box: RECT,
    prx_label: RECT,
    prx_box: RECT,
    tools_card: RECT,
    token_label: RECT,
    token_box: RECT,
    cap_label: RECT,
    cap_box: RECT,
    bridge_label: RECT,
    bridge_checkbox: RECT,
    bridge_port_label: RECT,
    bridge_port_box: RECT,
    bridge_install_btn: RECT,
    card2: RECT,
    theme_label: RECT,
    theme_chips: [(usize, RECT); 3],
    close_label: RECT,
    close_chips: [(usize, RECT); 2],
    lang_label: RECT,
    lang_chips: [(usize, RECT); 2],
    card3: RECT,
    about_title: RECT,
    about_meta: RECT,
    about_github_btn: RECT,
    about_updates_btn: RECT,
    total_content_h: i32,
}

fn compute_settings_layout(width: i32, dpi: u32, scroll_y: i32) -> SettingsPageLayout {
    let sw = scale(SIDEBAR_W, dpi);
    let th = scale(TOOLBAR_H, dpi);
    let pane_w = (width - sw).max(scale(360, dpi));
    let max_card_w = scale(640, dpi);
    let pad_x = scale(22, dpi);
    let card_w = (pane_w - pad_x * 2).min(max_card_w).max(scale(320, dpi));
    let card_x = sw + (pane_w - card_w) / 2;

    let btn_h = scale(30, dpi);
    let btn_y = (th - btn_h) / 2;
    let save_w = scale(88, dpi);
    let cancel_w = scale(76, dpi);
    let save_btn = rect_xywh(card_x + card_w - save_w, btn_y, save_w, btn_h);
    let cancel_btn = rect_xywh(save_btn.left - scale(8, dpi) - cancel_w, btn_y, cancel_w, btn_h);
    let header_title = RECT {
        left: card_x,
        top: 0,
        right: cancel_btn.left - scale(12, dpi),
        bottom: th,
    };

    let cpad = scale(18, dpi);
    let ix = card_x + cpad;
    let iw = card_w - cpad * 2;
    let gap = scale(10, dpi);

    // Card 1: Download & Network
    let c1_top = th + scale(16, dpi) - scroll_y;
    let mut y = c1_top + scale(46, dpi);

    let dir_label = rect_xywh(ix, y, iw, scale(18, dpi));
    y += scale(22, dpi);
    let browse_w = scale(84, dpi);
    let dir_box = rect_xywh(ix, y, (iw - browse_w - gap).max(80), scale(32, dpi));
    let browse_btn = rect_xywh(dir_box.right + gap, y, browse_w, scale(32, dpi));

    y += scale(44, dpi);
    let half_w = (iw - scale(14, dpi)) / 2;
    let thr_label = rect_xywh(ix, y, half_w, scale(18, dpi));
    let conc_label = rect_xywh(ix + half_w + scale(14, dpi), y, half_w, scale(18, dpi));
    y += scale(22, dpi);
    let thr_box = rect_xywh(ix, y, half_w, scale(32, dpi));
    let conc_box = rect_xywh(ix + half_w + scale(14, dpi), y, half_w, scale(32, dpi));

    y += scale(44, dpi);
    let spd_label = rect_xywh(ix, y, iw, scale(18, dpi));
    y += scale(22, dpi);
    let spd_box = rect_xywh(ix, y, iw, scale(32, dpi));

    y += scale(44, dpi);
    let prx_label = rect_xywh(ix, y, iw, scale(18, dpi));
    y += scale(22, dpi);
    let prx_box = rect_xywh(ix, y, iw, scale(32, dpi));

    let card1 = rect_xywh(
        card_x,
        c1_top,
        card_w,
        prx_box.bottom + scale(18, dpi) - c1_top,
    );
    let tools_top = card1.bottom + scale(14, dpi);
    y = tools_top + scale(46, dpi);
    let token_label = rect_xywh(ix, y, iw, scale(18, dpi));
    let token_box = rect_xywh(ix, y + scale(22, dpi), iw, scale(32, dpi));
    y += scale(66, dpi);
    let cap_label = rect_xywh(ix, y, iw, scale(18, dpi));
    let cap_box = rect_xywh(ix, y + scale(22, dpi), iw, scale(32, dpi));
    y += scale(66, dpi);
    let bridge_label = rect_xywh(ix, y, iw, scale(18, dpi));
    y += scale(22, dpi);
    let row_h = scale(32, dpi);
    let port_lbl_w = scale(56, dpi);
    let port_box_w = scale(86, dpi);
    let install_w = scale(132, dpi).min((iw / 3).max(scale(108, dpi)));
    let fixed_tail = scale(10, dpi) + port_lbl_w + scale(6, dpi) + port_box_w + scale(14, dpi) + install_w;
    let check_w = scale(134, dpi).min((iw - fixed_tail).max(scale(104, dpi)));
    let bridge_checkbox = rect_xywh(ix, y, check_w, row_h);
    let bridge_port_label = rect_xywh(bridge_checkbox.right + scale(10, dpi), y, port_lbl_w, row_h);
    let bridge_port_box = rect_xywh(bridge_port_label.right + scale(6, dpi), y, port_box_w, row_h);
    let install_x = bridge_port_box.right + scale(14, dpi);
    let bridge_install_btn = rect_xywh(
        install_x,
        y,
        install_w.min((ix + iw - install_x).max(scale(96, dpi))),
        row_h,
    );

    let c1_bottom = y + row_h + scale(18, dpi);
    let tools_card = RECT {
        left: card_x,
        top: tools_top,
        right: card_x + card_w,
        bottom: c1_bottom,
    };

    // Card 2: Appearance & Behavior
    let c2_top = c1_bottom + scale(14, dpi);
    let mut y2 = c2_top + scale(46, dpi);

    let theme_label = rect_xywh(ix, y2, iw, scale(18, dpi));
    y2 += scale(22, dpi);
    let chip_h = scale(32, dpi);
    let t_gap = scale(10, dpi);
    let t_w = (iw - t_gap * 2) / 3;
    let theme_chips = [
        (ID_SET_THEME_SYSTEM, rect_xywh(ix, y2, t_w, chip_h)),
        (ID_SET_THEME_LIGHT, rect_xywh(ix + t_w + t_gap, y2, t_w, chip_h)),
        (
            ID_SET_THEME_DARK,
            rect_xywh(ix + (t_w + t_gap) * 2, y2, iw - (t_w + t_gap) * 2, chip_h),
        ),
    ];

    y2 += scale(44, dpi);
    let close_label = rect_xywh(ix, y2, iw, scale(18, dpi));
    y2 += scale(22, dpi);
    let c_w = (iw - t_gap) / 2;
    let close_chips = [
        (ID_SET_CLOSE_MIN, rect_xywh(ix, y2, c_w, chip_h)),
        (ID_SET_CLOSE_QUIT, rect_xywh(ix + c_w + t_gap, y2, iw - c_w - t_gap, chip_h)),
    ];

    y2 += scale(44, dpi);
    let lang_label = rect_xywh(ix, y2, iw, scale(18, dpi));
    y2 += scale(22, dpi);
    let lang_chips = [
        (ID_SET_ZH, rect_xywh(ix, y2, c_w, chip_h)),
        (ID_SET_EN, rect_xywh(ix + c_w + t_gap, y2, iw - c_w - t_gap, chip_h)),
    ];

    let c2_bottom = y2 + chip_h + scale(18, dpi);
    let card2 = RECT {
        left: card_x,
        top: c2_top,
        right: card_x + card_w,
        bottom: c2_bottom,
    };

    // Card 3: About & Updates
    let c3_top = c2_bottom + scale(14, dpi);
    let c3_h = scale(72, dpi);
    let c3_bottom = c3_top + c3_h;
    let card3 = RECT {
        left: card_x,
        top: c3_top,
        right: card_x + card_w,
        bottom: c3_bottom,
    };
    let a_btn_h = scale(30, dpi);
    let a_btn_y = c3_top + (c3_h - a_btn_h) / 2;
    let upd_w = scale(106, dpi);
    let gh_w = scale(96, dpi);
    let about_updates_btn = rect_xywh(ix + iw - upd_w, a_btn_y, upd_w, a_btn_h);
    let about_github_btn = rect_xywh(
        about_updates_btn.left - scale(8, dpi) - gh_w,
        a_btn_y,
        gh_w,
        a_btn_h,
    );
    let about_text_x = ix + scale(34, dpi);
    let about_text_w = (about_github_btn.left - scale(12, dpi) - about_text_x).max(60);
    let about_title = rect_xywh(about_text_x, c3_top + scale(16, dpi), about_text_w, scale(20, dpi));
    let about_meta = rect_xywh(about_text_x, c3_top + scale(38, dpi), about_text_w, scale(18, dpi));

    let total_content_h = (c3_bottom + scroll_y) - th + scale(22, dpi);

    SettingsPageLayout {
        header_title,
        cancel_btn,
        save_btn,
        card1,
        dir_label,
        dir_box,
        browse_btn,
        thr_label,
        thr_box,
        conc_label,
        conc_box,
        spd_label,
        spd_box,
        prx_label,
        prx_box,
        tools_card,
        token_label,
        token_box,
        cap_label,
        cap_box,
        bridge_label,
        bridge_checkbox,
        bridge_port_label,
        bridge_port_box,
        bridge_install_btn,
        card2,
        theme_label,
        theme_chips,
        close_label,
        close_chips,
        lang_label,
        lang_chips,
        card3,
        about_title,
        about_meta,
        about_github_btn,
        about_updates_btn,
        total_content_h,
    }
}

fn edit_inner_rect(box_rect: RECT, multiline: bool, dpi: u32) -> (i32, i32, i32, i32) {
    let pad_x = scale(10, dpi);
    if multiline {
        let pad_y = scale(7, dpi);
        (
            box_rect.left + pad_x,
            box_rect.top + pad_y,
            (box_rect.right - box_rect.left - pad_x * 2).max(20),
            (box_rect.bottom - box_rect.top - pad_y * 2).max(18),
        )
    } else {
        let line_h = scale(20, dpi);
        let box_h = box_rect.bottom - box_rect.top;
        (
            box_rect.left + pad_x,
            box_rect.top + ((box_h - line_h) / 2).max(2),
            (box_rect.right - box_rect.left - pad_x * 2).max(20),
            line_h,
        )
    }
}

// ---------------------------------------------------------------------------
// Active Child EDIT Lifecycle (Borderless, Zero Chunky Scrollbars)
// ---------------------------------------------------------------------------

unsafe fn destroy_active_edits() {
    let (edits, font) = APP_STATE.with(|c| {
        let mut b = c.borrow_mut();
        let Some(st) = b.as_mut() else {
            return (Vec::new(), None);
        };
        st.focused_edit = None;
        let edits: Vec<HWND> = st.active_edits.drain(..).map(|e| e.hwnd).collect();
        let font = st.edit_font.take();
        (edits, font)
    });
    for ed in edits {
        let _ = DestroyWindow(ed);
    }
    if let Some(f) = font {
        let _ = DeleteObject(HGDIOBJ(f.0));
    }
}

unsafe fn set_active_edits_visible(visible: bool) {
    let edits: Vec<HWND> = APP_STATE.with(|c| {
        c.borrow()
            .as_ref()
            .map(|st| st.active_edits.iter().map(|e| e.hwnd).collect())
            .unwrap_or_default()
    });
    let cmd = if visible { SW_SHOW } else { SW_HIDE };
    for ed in edits {
        let _ = ShowWindow(ed, cmd);
    }
}

unsafe fn spawn_child_edit(
    parent: HWND,
    font: HFONT,
    dark_mode: bool,
    dpi: u32,
    box_rect: RECT,
    id: usize,
    text: &str,
    multiline: bool,
    placeholder: Option<&str>,
) -> Option<EditEntry> {
    let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
    let tw = to_wide(text);
    let (ex, ey, ew, eh) = edit_inner_rect(box_rect, multiline, dpi);
    // Deliberately omit WS_VSCROLL so multiline boxes have no chunky classic scrollbar;
    // ES_AUTOVSCROLL still allows full mouse-wheel and keyboard scrolling.
    let style = if multiline {
        WS_CHILD
            | WS_VISIBLE
            | WS_TABSTOP
            | WINDOW_STYLE((ES_MULTILINE | ES_WANTRETURN | ES_AUTOVSCROLL) as u32)
    } else {
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32)
    };
    let style = if id == ID_SET_TOKEN {
        style | WINDOW_STYLE(windows::Win32::UI::WindowsAndMessaging::ES_PASSWORD as u32)
    } else {
        style
    };
    let ch = CreateWindowExW(
        Default::default(),
        w!("EDIT"),
        PCWSTR(tw.as_ptr()),
        style,
        ex,
        ey,
        ew,
        eh,
        Some(parent),
        Some(HMENU(id as *mut std::ffi::c_void)),
        Some(hinst),
        None,
    )
    .ok()?;
    SendMessageW(
        ch,
        WM_SETFONT,
        Some(WPARAM(font.0 as usize)),
        Some(LPARAM(1)),
    );
    apply_edit_theme(ch, dark_mode);
    if !multiline {
        if let Some(ph) = placeholder {
            set_edit_cue_banner(ch, ph);
        }
    }
    Some(EditEntry {
        id,
        hwnd: ch,
        multiline,
    })
}

// Font replacement can dispatch nested window messages. Finish borrowing APP_STATE first.
unsafe fn rescale_edit_font(dpi: u32) {
    let update = APP_STATE.with(|c| {
        let mut state = c.try_borrow_mut().ok()?;
        let st = state.as_mut()?;
        if st.active_edits.is_empty() {
            return None;
        }
        let font = create_ui_font_f(9.5, FW_NORMAL.0 as i32, dpi);
        if font.is_invalid() {
            return None;
        }
        let old = st.edit_font.replace(font);
        let edits: Vec<_> = st.active_edits.iter().map(|e| e.hwnd).collect();
        Some((edits, old, font))
    });
    if let Some((edits, old, font)) = update {
        for edit in edits {
            SendMessageW(edit, WM_SETFONT, Some(WPARAM(font.0 as usize)), Some(LPARAM(1)));
        }
        if let Some(old) = old {
            let _ = DeleteObject(HGDIOBJ(old.0));
        }
    }
}

unsafe fn sync_active_edits_layout(hwnd: HWND) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let width = (rc.right - rc.left).max(1);
    let height = (rc.bottom - rc.top).max(1);
    let dpi = GetDpiForWindow(hwnd).max(96);
    let th = scale(TOOLBAR_H, dpi);

    let plan: Vec<(HWND, RECT, bool, bool)> = APP_STATE.with(|c| {
        let Ok(b) = c.try_borrow() else {
            return Vec::new();
        };
        let Some(st) = b.as_ref() else {
            return Vec::new();
        };
        if st.active_edits.is_empty() {
            return Vec::new();
        }
        let alert_open = st.alert.is_some();
        match st.overlay {
            Some(OverlayKind::Add) => {
                let lay = compute_add_layout(width, height, dpi, st.expanded, st.preview.batch());
                st.active_edits
                    .iter()
                    .filter_map(|e| {
                        let r = match e.id {
                            ID_ADD_URL => lay.url_box,
                            ID_ADD_HEADERS => lay.hdr_box,
                            ID_ADD_DIR => lay.dir_box,
                            ID_ADD_NAME => lay.name_box,
                            ID_ADD_THREADS => lay.thr_box,
                            _ => return None,
                        };
                        Some((e.hwnd, r, e.multiline, !alert_open && st.add_visible(e.id)))
                    })
                    .collect()
            }
            Some(OverlayKind::UpdateUrl(_)) => {
                let lay = compute_update_url_layout(width, height, dpi);
                st.active_edits
                    .iter()
                    .filter_map(|e| {
                        if e.id == ID_UPD_URL {
                            Some((e.hwnd, lay.url_box, e.multiline, !alert_open))
                        } else {
                            None
                        }
                    })
                    .collect()
            }
            Some(OverlayKind::About) | Some(OverlayKind::ExtGuide) => Vec::new(),
            None if st.view == ActiveView::Settings => {
                let lay = compute_settings_layout(width, dpi, st.settings_scroll_y);
                st.active_edits
                    .iter()
                    .filter_map(|e| {
                        let r = match e.id {
                            ID_SET_DIR => lay.dir_box,
                            ID_SET_THREADS => lay.thr_box,
                            ID_SET_CONCURRENT => lay.conc_box,
                            ID_SET_SPEED => lay.spd_box,
                            ID_SET_PROXY => lay.prx_box,
                            ID_SET_TOKEN => lay.token_box,
                            ID_SET_CAP => lay.cap_box,
                            ID_SET_BRIDGE_PORT => lay.bridge_port_box,
                            _ => return None,
                        };
                        let vis = !alert_open && r.top >= th + scale(2, dpi) && r.bottom <= height;
                        Some((e.hwnd, r, e.multiline, vis))
                    })
                    .collect()
            }
            None => st
                .active_edits
                .iter()
                .filter(|e| e.id == ID_SEARCH)
                .map(|e| (e.hwnd, search_rect(dpi), false, !alert_open))
                .collect(),
        }
    });

    for (ed, box_r, multi, vis) in plan {
        let (x, y, w, h) = edit_inner_rect(box_r, multi, dpi);
        let _ = MoveWindow(ed, x, y, w, h, true);
        let _ = ShowWindow(ed, if vis { SW_SHOW } else { SW_HIDE });
    }
}

// ---------------------------------------------------------------------------
// Open / Close Embedded Settings & In-Window Overlays
// ---------------------------------------------------------------------------

fn search_rect(dpi: u32) -> RECT {
    rect_xywh(
        scale(12, dpi),
        scale(76, dpi),
        scale(SIDEBAR_W - 24, dpi),
        scale(30, dpi),
    )
}

unsafe fn open_search(hwnd: HWND) {
    let Some((text, dark, lang)) = APP_STATE.with(|c| {
        let b = c.borrow();
        let st = b.as_ref()?;
        (st.view == ActiveView::Tasks && st.overlay.is_none() && st.active_edits.is_empty())
            .then(|| (st.search.clone(), st.dark_mode, st.snapshot.config.language))
    }) else {
        return;
    };
    let dpi = GetDpiForWindow(hwnd).max(96);
    let font = create_ui_font_f(9.5, FW_NORMAL.0 as i32, dpi);
    let Some(edit) = spawn_child_edit(
        hwnd,
        font,
        dark,
        dpi,
        search_rect(dpi),
        ID_SEARCH,
        &text,
        false,
        Some(search_hint(lang)),
    ) else {
        let _ = DeleteObject(HGDIOBJ(font.0));
        return;
    };
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.active_edits.push(edit);
            st.edit_font = Some(font);
        }
    });
}

unsafe fn open_settings_view(hwnd: HWND) {
    destroy_active_edits();
    let (cfg, dark_mode) = APP_STATE.with(|c| {
        let mut b = c.borrow_mut();
        let st = b.as_mut().unwrap();
        st.overlay = None;
        st.overlay_card_rect = None;
        st.view = ActiveView::Settings;
        st.settings_scroll_y = 0;
        st.hovered_hit = None;
        let cfg = st.manager.config();
        st.settings_form = SettingsFormState {
            theme: cfg.theme,
            minimize_to_tray: cfg.minimize_to_tray,
            language: cfg.language,
            browser_bridge_enabled: cfg.browser_bridge_enabled,
        };
        (cfg, st.dark_mode)
    });

    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let width = (rc.right - rc.left).max(1);
    let dpi = GetDpiForWindow(hwnd).max(96);
    let lay = compute_settings_layout(width, dpi, 0);
    let font = create_ui_font_f(9.5, FW_NORMAL.0 as i32, dpi);

    let mut edits = Vec::new();
    for (id, rect, val, ph) in [
        (ID_SET_DIR, lay.dir_box, cfg.default_dir.to_string_lossy().into_owned(), None),
        (ID_SET_THREADS, lay.thr_box, cfg.default_connections.to_string(), None),
        (ID_SET_CONCURRENT, lay.conc_box, cfg.max_concurrent_tasks.to_string(), None),
        (ID_SET_SPEED, lay.spd_box, (cfg.speed_limit_bps / 1024).to_string(), None),
        (
            ID_SET_PROXY,
            lay.prx_box,
            cfg.proxy_url.unwrap_or_default(),
            Some("http://127.0.0.1:7890 / socks5://127.0.0.1:1080"),
        ),
        (
            ID_SET_TOKEN,
            lay.token_box,
            cfg.hf_token.unwrap_or_default(),
            Some(tr(cfg.language).placeholder_hf_token),
        ),
        (
            ID_SET_CAP,
            lay.cap_box,
            cfg.hf_anon_max_connections.to_string(),
            None,
        ),
        (
            ID_SET_BRIDGE_PORT,
            lay.bridge_port_box,
            cfg.browser_bridge_port.to_string(),
            Some("16789"),
        ),
    ] {
        if let Some(e) = spawn_child_edit(hwnd, font, dark_mode, dpi, rect, id, &val, false, ph) {
            edits.push(e);
        }
    }

    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.active_edits = edits;
            st.edit_font = Some(font);
        }
    });
    sync_active_edits_layout(hwnd);
    let _ = InvalidateRect(Some(hwnd), None, false);
}

unsafe fn close_settings_view(hwnd: HWND) {
    destroy_active_edits();
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.view = ActiveView::Tasks;
            st.hovered_hit = None;
        }
    });
    open_search(hwnd);
    let _ = SetFocus(Some(hwnd));
    let _ = InvalidateRect(Some(hwnd), None, false);
}

impl WinAppState {
    fn add_visible(&self, id: usize) -> bool {
        match id {
            ID_ADD_NAME => self.expanded && !self.preview.batch(),
            ID_ADD_HEADERS | ID_ADD_THREADS => self.expanded,
            _ => true,
        }
    }
}

unsafe fn refresh_add(hwnd: HWND) {
    let url = get_control_text(hwnd, ID_ADD_URL);
    let changed = APP_STATE.with(|c| {
        let mut b = c.borrow_mut();
        let Some(st) = b.as_mut() else { return false };
        let batch = st.preview.batch();
        st.preview = Batch::parse(&url, st.snapshot.config.language).preview;
        st.hovered_hit = None;
        batch != st.preview.batch()
    });
    if changed {
        sync_active_edits_layout(hwnd);
    }
    let _ = InvalidateRect(Some(hwnd), None, false);
}

unsafe fn open_add_overlay(hwnd: HWND, prefill: Option<String>) {
    destroy_active_edits();
    let (cfg, lang, dark_mode) = APP_STATE.with(|c| {
        let mut b = c.borrow_mut();
        let st = b.as_mut().unwrap();
        st.view = ActiveView::Tasks;
        st.overlay = Some(OverlayKind::Add);
        st.expanded = false;
        st.hovered_hit = None;
        let cfg = st.manager.config();
        (cfg.clone(), cfg.language, st.dark_mode)
    });
    let s = tr(lang);
    let initial_url = prefill
        .or_else(|| read_clipboard_text(hwnd).and_then(|r| extract_http_urls(&r)))
        .unwrap_or_default()
        .replace("\r\n", "\n")
        .replace('\n', "\r\n");

    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let width = (rc.right - rc.left).max(1);
    let height = (rc.bottom - rc.top).max(1);
    let dpi = GetDpiForWindow(hwnd).max(96);
    let lay = compute_add_layout(width, height, dpi, false, false);
    let font = create_ui_font_f(9.5, FW_NORMAL.0 as i32, dpi);

    let mut edits = Vec::new();
    let mut first_ed = None;
    if let Some(e) = spawn_child_edit(
        hwnd,
        font,
        dark_mode,
        dpi,
        lay.url_box,
        ID_ADD_URL,
        &initial_url,
        true,
        None,
    ) {
        first_ed = Some(e.hwnd);
        edits.push(e);
    }
    if let Some(e) = spawn_child_edit(hwnd, font, dark_mode, dpi, lay.hdr_box, ID_ADD_HEADERS, "", true, None) {
        edits.push(e);
    }
    if let Some(e) = spawn_child_edit(
        hwnd,
        font,
        dark_mode,
        dpi,
        lay.dir_box,
        ID_ADD_DIR,
        &cfg.default_dir.to_string_lossy(),
        false,
        None,
    ) {
        edits.push(e);
    }
    if let Some(e) = spawn_child_edit(
        hwnd,
        font,
        dark_mode,
        dpi,
        lay.name_box,
        ID_ADD_NAME,
        "",
        false,
        Some(s.placeholder_filename),
    ) {
        edits.push(e);
    }
    if let Some(e) = spawn_child_edit(
        hwnd,
        font,
        dark_mode,
        dpi,
        lay.thr_box,
        ID_ADD_THREADS,
        &cfg.default_connections.to_string(),
        false,
        None,
    ) {
        edits.push(e);
    }

    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.active_edits = edits;
            st.edit_font = Some(font);
            st.focused_edit = Some(ID_ADD_URL);
        }
    });
    refresh_add(hwnd);
    sync_active_edits_layout(hwnd);
    if let Some(ed) = first_ed {
        let _ = SetFocus(Some(ed));
    }
    let _ = InvalidateRect(Some(hwnd), None, false);
}

unsafe fn open_update_url_overlay(hwnd: HWND, task_id: TaskId) {
    let maybe_info = APP_STATE.with(|c| {
        let b = c.borrow();
        let st = b.as_ref()?;
        let task = st.manager.get_task(task_id)?;
        Some((task.url, st.dark_mode))
    });
    let Some((cur_url, dark_mode)) = maybe_info else {
        return;
    };
    let prefill = read_clipboard_text(hwnd)
        .and_then(|r| extract_http_urls(&r))
        .unwrap_or(cur_url);

    destroy_active_edits();
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.view = ActiveView::Tasks;
            st.overlay = Some(OverlayKind::UpdateUrl(task_id));
            st.hovered_hit = None;
        }
    });

    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let width = (rc.right - rc.left).max(1);
    let height = (rc.bottom - rc.top).max(1);
    let dpi = GetDpiForWindow(hwnd).max(96);
    let lay = compute_update_url_layout(width, height, dpi);
    let font = create_ui_font_f(9.5, FW_NORMAL.0 as i32, dpi);

    let first_ed = spawn_child_edit(
        hwnd,
        font,
        dark_mode,
        dpi,
        lay.url_box,
        ID_UPD_URL,
        &prefill,
        false,
        None,
    );
    let ed_hwnd = first_ed.as_ref().map(|e| e.hwnd);
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.active_edits = first_ed.into_iter().collect();
            st.edit_font = Some(font);
            st.focused_edit = Some(ID_UPD_URL);
        }
    });
    if let Some(ed) = ed_hwnd {
        let _ = SetFocus(Some(ed));
    }
    let _ = InvalidateRect(Some(hwnd), None, false);
}

unsafe fn open_about_overlay(hwnd: HWND) {
    set_active_edits_visible(false);
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.overlay = Some(OverlayKind::About);
            st.hovered_hit = None;
        }
    });
    let _ = SetFocus(Some(hwnd));
    let _ = InvalidateRect(Some(hwnd), None, false);
}

unsafe fn open_ext_guide_overlay(hwnd: HWND) {
    set_active_edits_visible(false);
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.manager.mark_ext_guide_seen();
            st.snapshot = st.manager.snapshot();
            let s = tr(st.snapshot.config.language);
            st.overlay = Some(OverlayKind::ExtGuide);
            st.ext_path_copied = false;
            st.ext_guide_status = if has_embedded_extension() {
                match export_embedded_extension() {
                    Ok(dir) => Some((format!("{} {}", s.ext_exported_msg, dir.display()), false)),
                    Err(e) => Some((e, true)),
                }
            } else {
                None
            };
            st.hovered_hit = None;
        }
    });
    let _ = SetFocus(Some(hwnd));
    let _ = InvalidateRect(Some(hwnd), None, false);
}

unsafe fn close_overlay(hwnd: HWND) {
    let was_non_edit = APP_STATE.with(|c| {
        c.borrow()
            .as_ref()
            .is_some_and(|st| matches!(st.overlay, Some(OverlayKind::About | OverlayKind::ExtGuide)))
    });
    if !was_non_edit {
        destroy_active_edits();
    }
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.overlay = None;
            st.overlay_card_rect = None;
            st.hovered_hit = None;
        }
    });
    if was_non_edit {
        sync_active_edits_layout(hwnd);
    } else {
        open_search(hwnd);
    }
    let _ = SetFocus(Some(hwnd));
    let _ = InvalidateRect(Some(hwnd), None, false);
}

unsafe fn open_alert_overlay(hwnd: HWND, alert: AlertOverlay) {
    set_active_edits_visible(false);
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.alert = Some(alert);
            st.hovered_hit = None;
        }
    });
    let _ = SetFocus(Some(hwnd));
    let _ = InvalidateRect(Some(hwnd), None, false);
}

unsafe fn dismiss_alert_overlay(hwnd: HWND, confirmed: bool) {
    let action = APP_STATE.with(|c| {
        let mut b = c.borrow_mut();
        let st = b.as_mut()?;
        st.alert_card_rect = None;
        st.hovered_hit = None;
        let a = st.alert.take()?;
        if confirmed {
            Some(a.action)
        } else {
            None
        }
    });

    if let Some(act) = action {
        match act {
            AlertAction::None => {}
            AlertAction::DeleteTaskWithFile(tid) => {
                APP_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        let _ = st.manager.remove(tid, true);
                        st.snapshot = st.manager.snapshot();
                    }
                });
            }
            AlertAction::QuitApp => {
                let _ = DestroyWindow(hwnd);
                return;
            }
        }
    }

    sync_active_edits_layout(hwnd);
    let _ = InvalidateRect(Some(hwnd), None, false);
}

// ---------------------------------------------------------------------------
// Form Submission & Button Handlers
// ---------------------------------------------------------------------------

unsafe fn handle_form_button(hwnd: HWND, id: usize) {
    match id {
        ID_ADD_TORRENT => {
            if let Some(path) = pick_torrent_file_windows(hwnd) {
                if let Ok(ch) = GetDlgItem(Some(hwnd), ID_ADD_URL as i32) {
                    let w = to_wide(&path.to_string_lossy());
                    let _ = SetWindowTextW(ch, PCWSTR(w.as_ptr()));
                }
            }
        }
        ID_ADD_BROWSE => {
            if let Some(dir) = pick_folder_windows(hwnd) {
                if let Ok(ch) = GetDlgItem(Some(hwnd), ID_ADD_DIR as i32) {
                    let w = to_wide(&dir.to_string_lossy());
                    let _ = SetWindowTextW(ch, PCWSTR(w.as_ptr()));
                }
            }
        }
        ID_ADD_CANCEL => close_overlay(hwnd),
        ID_ADVANCED => {
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.expanded = !st.expanded;
                    st.hovered_hit = None;
                }
            });
            sync_active_edits_layout(hwnd);
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        ID_ADD_OK => {
            let Some((manager, lang)) = APP_STATE.with(|c| {
                c.borrow()
                    .as_ref()
                    .map(|st| (st.manager.clone(), st.snapshot.config.language))
            }) else {
                return;
            };
            let batch = Batch::parse(&get_control_text(hwnd, ID_ADD_URL), lang);
            if batch.preview.valid == 0 {
                return;
            }
            let multiple = batch.preview.batch();
            let threads = get_control_text(hwnd, ID_ADD_THREADS);
            let result = batch.submit(
                lang,
                &get_control_text(hwnd, ID_ADD_DIR),
                &get_control_text(hwnd, ID_ADD_NAME),
                &threads,
                &get_control_text(hwnd, ID_ADD_HEADERS),
                |req| manager.add_download(req).is_ok(),
            );
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.snapshot = manager.snapshot();
                }
            });
            if let Err(err) = result {
                if !matches!(threads.trim().parse::<usize>(), Ok(1..=32)) {
                    APP_STATE.with(|c| {
                        if let Some(st) = c.borrow_mut().as_mut() {
                            st.expanded = true;
                        }
                    });
                } else {
                    if let Ok(ch) = GetDlgItem(Some(hwnd), ID_ADD_URL as i32) {
                        let text = to_wide(&err.remaining.replace('\n', "\r\n"));
                        let _ = SetWindowTextW(ch, PCWSTR(text.as_ptr()));
                    }
                    if multiple {
                        if let Ok(ch) = GetDlgItem(Some(hwnd), ID_ADD_NAME as i32) {
                            let _ = SetWindowTextW(ch, w!(""));
                        }
                    }
                    refresh_add(hwnd);
                }
                let s = tr(lang);
                open_alert_overlay(
                    hwnd,
                    AlertOverlay {
                        kind: AlertKind::Warning,
                        title: s.modal_new_title.into(),
                        body: err.message,
                        confirm_label: s.btn_close.into(),
                        cancel_label: None,
                        confirm_kind: BtnKind::Primary,
                        default_confirm: true,
                        action: AlertAction::None,
                    },
                );
            } else {
                close_overlay(hwnd);
            }
        }
        ID_UPD_CANCEL => close_overlay(hwnd),
        ID_UPD_OK => {
            let raw = get_control_text(hwnd, ID_UPD_URL);
            let ok = APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    if let Some(OverlayKind::UpdateUrl(tid)) = st.overlay {
                        let res = st.manager.update_task_url(tid, &raw).is_ok();
                        st.snapshot = st.manager.snapshot();
                        return res;
                    }
                }
                false
            });
            if ok {
                close_overlay(hwnd);
            }
        }
        ID_SET_BROWSE => {
            if let Some(dir) = pick_folder_windows(hwnd) {
                if let Ok(ch) = GetDlgItem(Some(hwnd), ID_SET_DIR as i32) {
                    let w = to_wide(&dir.to_string_lossy());
                    let _ = SetWindowTextW(ch, PCWSTR(w.as_ptr()));
                }
            }
        }
        ID_SET_CANCEL => close_settings_view(hwnd),
        ID_SET_INSTALL_EXT => open_ext_guide_overlay(hwnd),
        ID_EXT_PRIMARY => {
            if has_embedded_extension() {
                let res = export_embedded_extension();
                if let Ok(ref dir) = res {
                    // Release/avoid holding APP_STATE borrow across ShellExecuteW, which pumps messages.
                    reveal_in_folder(dir);
                }
                APP_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        let s = tr(st.snapshot.config.language);
                        st.ext_guide_status = Some(match res {
                            Ok(dir) => (
                                format!("{} {}", s.ext_exported_msg, dir.display()),
                                false,
                            ),
                            Err(e) => (e, true),
                        });
                    }
                });
            } else {
                APP_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        let s = tr(st.snapshot.config.language);
                        match st
                            .manager
                            .add_download(DownloadRequest::new(EXTENSION_RELEASE_ZIP_URL))
                        {
                            Ok(_) => {
                                st.snapshot = st.manager.snapshot();
                                st.ext_guide_status =
                                    Some((s.ext_download_queued_msg.to_string(), false));
                            }
                            Err(_) => {
                                st.ext_guide_status =
                                    Some((s.ext_download_failed_msg.to_string(), true));
                            }
                        }
                    }
                });
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        ID_EXT_COPY_PATH => {
            let dir = export_embedded_extension().unwrap_or_else(|_| extension_install_dir());
            write_clipboard_text(hwnd, &dir.to_string_lossy());
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    let s = tr(st.snapshot.config.language);
                    st.ext_path_copied = true;
                    st.ext_guide_status = Some((
                        format!("{} {}", s.ext_exported_msg, dir.display()),
                        false,
                    ));
                }
            });
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        ID_EXT_OPEN_BROWSER => {
            let launched = open_browser_extensions_page_with_url();
            let ext_url = launched
                .map(|(_, url)| url)
                .unwrap_or(CHROME_EXTENSIONS_URL);
            // Always copy the extensions URL as well, since Chromium on Windows may ignore
            // external `chrome://` / `edge://` arguments when already running.
            write_clipboard_text(hwnd, ext_url);
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    let lang = st.snapshot.config.language;
                    let s = tr(lang);
                    st.ext_guide_status = Some((
                        match launched {
                            Ok((name, url)) => match lang {
                                Language::ZhCn => format!(
                                    "已唤起 {name} 并复制 {url}（若未自动跳转，请在地址栏 Ctrl+V 回车）。"
                                ),
                                Language::EnUs => format!(
                                    "Launched {name} & copied {url} (paste in the address bar if it didn't jump automatically)."
                                ),
                            },
                            Err(()) => s.ext_copied_fallback_msg.to_string(),
                        },
                        false,
                    ));
                }
            });
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        ID_EXT_RELEASES => open_url(GITHUB_RELEASES_URL),
        ID_SET_OK => {
            let Some((manager, form)) = APP_STATE.with(|c| {
                c.borrow()
                    .as_ref()
                    .map(|st| (st.manager.clone(), st.settings_form))
            }) else {
                return;
            };
            let mut cfg = manager.config();
            let lang = cfg.language;
            let report = |message: &str| {
                let s = tr(lang);
                open_alert_overlay(
                    hwnd,
                    AlertOverlay {
                        kind: AlertKind::Warning,
                        title: s.modal_settings_title.to_string(),
                        body: message.to_string(),
                        confirm_label: s.btn_close.to_string(),
                        cancel_label: None,
                        confirm_kind: BtnKind::Primary,
                        default_confirm: true,
                        action: AlertAction::None,
                    },
                );
            };
            let fields = DownloadSettings {
                dir: &get_control_text(hwnd, ID_SET_DIR),
                threads: &get_control_text(hwnd, ID_SET_THREADS),
                concurrent: &get_control_text(hwnd, ID_SET_CONCURRENT),
                speed: &get_control_text(hwnd, ID_SET_SPEED),
                port: &get_control_text(hwnd, ID_SET_BRIDGE_PORT),
                hf_cap: &get_control_text(hwnd, ID_SET_CAP),
            };
            if let Err(message) = fields.apply(&mut cfg) {
                report(message);
                return;
            }
            let proxy = get_control_text(hwnd, ID_SET_PROXY);
            let token = get_control_text(hwnd, ID_SET_TOKEN);
            cfg.proxy_url = (!proxy.trim().is_empty()).then(|| proxy.trim().to_owned());
            cfg.hf_token = (!token.trim().is_empty()).then(|| token.trim().to_owned());
            cfg.browser_bridge_enabled = form.browser_bridge_enabled;
            cfg.theme = form.theme;
            cfg.minimize_to_tray = form.minimize_to_tray;
            cfg.language = form.language;
            let dark = resolve_dark_mode(cfg.theme);
            if manager.update_config(cfg).is_err() {
                report(localized(
                    lang,
                    "保存失败，请检查代理地址和配置文件权限。",
                    "Cannot save. Check the proxy address and config file permissions.",
                ));
                return;
            }
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.dark_mode = dark;
                    st.snapshot = manager.snapshot();
                }
            });
            apply_window_theme(hwnd, dark);
            close_settings_view(hwnd);
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Drawing Helpers (Buttons, Inputs, Choice Chips, Floating Cards)
// ---------------------------------------------------------------------------

unsafe fn draw_button(
    canvas: &mut Canvas,
    rect: RECT,
    label: &str,
    kind: BtnKind,
    hovered: bool,
    pal: &Palette,
    dpi: u32,
    bw: f32,
    f_normal: HFONT,
    f_medium: HFONT,
) {
    let rad = scale_f(7.5, dpi);
    match kind {
        BtnKind::Primary => {
            canvas.fill_round_rect(
                rect,
                rad,
                if hovered { pal.accent_hover } else { pal.primary },
                None,
            );
            canvas.draw_text(
                label,
                rect,
                f_medium,
                rgb(255, 255, 255),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
        BtnKind::Danger => {
            canvas.fill_round_rect(
                rect,
                rad,
                if hovered { pal.danger_hover } else { pal.danger },
                None,
            );
            canvas.draw_text(
                label,
                rect,
                f_medium,
                rgb(255, 255, 255),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
        BtnKind::Secondary => {
            canvas.fill_round_rect(
                rect,
                rad,
                if hovered { pal.btn_sec_hover } else { pal.btn_sec_bg },
                Some((if hovered { pal.border_strong } else { pal.border }, bw)),
            );
            canvas.draw_text(
                label,
                rect,
                f_normal,
                pal.text,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }
}

unsafe fn draw_input_box(
    canvas: &mut Canvas,
    box_rect: RECT,
    focused: bool,
    pal: &Palette,
    dpi: u32,
    bw: f32,
) {
    let border_col = if focused { pal.accent } else { pal.border };
    let border_w = if focused {
        scale_f(1.5, dpi).max(1.4)
    } else {
        bw
    };
    canvas.fill_round_rect(
        box_rect,
        scale_f(7.5, dpi),
        pal.input_bg,
        Some((border_col, border_w)),
    );
}

unsafe fn draw_choice_chip(
    canvas: &mut Canvas,
    rect: RECT,
    label: &str,
    selected: bool,
    hovered: bool,
    pal: &Palette,
    dpi: u32,
    bw: f32,
    f_normal: HFONT,
    f_medium: HFONT,
) {
    let fill = if selected {
        pal.chip_sel_bg
    } else if hovered {
        pal.btn_sec_hover
    } else {
        pal.input_bg
    };
    let bcol = if selected {
        pal.chip_sel_border
    } else if hovered {
        pal.border_strong
    } else {
        pal.border
    };
    canvas.fill_round_rect(rect, scale_f(7.5, dpi), fill, Some((bcol, bw)));

    let cx = rect.left as f32 + scale_f(15.0, dpi);
    let cy = (rect.top + rect.bottom) as f32 * 0.5;
    let r_outer = scale_f(5.5, dpi);
    if selected {
        canvas.fill_circle(cx, cy, r_outer, pal.accent, None);
        canvas.fill_circle(cx, cy, scale_f(2.2, dpi), rgb(255, 255, 255), None);
    } else {
        canvas.fill_circle(
            cx,
            cy,
            r_outer,
            pal.input_bg,
            Some((pal.border_strong, scale_f(1.2, dpi))),
        );
    }

    canvas.draw_text(
        label,
        RECT {
            left: rect.left + scale(27, dpi),
            top: rect.top,
            right: rect.right - scale(8, dpi),
            bottom: rect.bottom,
        },
        if selected { f_medium } else { f_normal },
        pal.text,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
}

unsafe fn draw_checkbox(
    canvas: &mut Canvas,
    rect: RECT,
    label: &str,
    checked: bool,
    hovered: bool,
    pal: &Palette,
    dpi: u32,
    f_normal: HFONT,
    f_medium: HFONT,
) {
    if hovered {
        canvas.fill_round_rect(rect, scale_f(6.5, dpi), pal.sidebar_hover, None);
    }

    let box_sz = scale(16, dpi);
    let box_x = rect.left + scale(6, dpi);
    let box_y = rect.top + (rect.bottom - rect.top - box_sz) / 2;
    let box_r = rect_xywh(box_x, box_y, box_sz, box_sz);
    let rad = scale_f(4.5, dpi);

    if checked {
        let fill = if hovered { pal.accent_hover } else { pal.primary };
        canvas.fill_round_rect(box_r, rad, fill, None);
        canvas.draw_checkmark(
            (box_r.left + box_r.right) as f32 * 0.5,
            (box_r.top + box_r.bottom) as f32 * 0.5,
            box_sz as f32,
            scale_f(1.8, dpi),
            rgb(255, 255, 255),
        );
    } else {
        let bcol = if hovered { pal.accent } else { pal.border_strong };
        canvas.fill_round_rect(box_r, rad, pal.input_bg, Some((bcol, scale_f(1.25, dpi))));
    }

    canvas.draw_text(
        label,
        RECT {
            left: box_r.right + scale(9, dpi),
            top: rect.top,
            right: rect.right - scale(6, dpi),
            bottom: rect.bottom,
        },
        if checked { f_medium } else { f_normal },
        pal.text,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
}

unsafe fn draw_close_button(
    canvas: &mut Canvas,
    rect: RECT,
    hovered: bool,
    pal: &Palette,
    dpi: u32,
) {
    if hovered {
        canvas.fill_round_rect(rect, scale_f(6.0, dpi), pal.pill_hover, None);
    }
    let cx = (rect.left + rect.right) as f32 * 0.5;
    let cy = (rect.top + rect.bottom) as f32 * 0.5;
    canvas.draw_close_x(
        cx,
        cy,
        scale_f(4.6, dpi),
        scale_f(1.4, dpi),
        if hovered { pal.text } else { pal.text_muted },
    );
}

// ---------------------------------------------------------------------------
// Main Window Paint (Sidebar + Tasks/Settings + Floating Overlays + Alerts)
// ---------------------------------------------------------------------------

// Centre the icon and the localized label as a group, including at fractional DPI.
unsafe fn draw_icon_label(
    canvas: &mut Canvas, rect: RECT, glyph: Glyph, label: &str,
    font: HFONT, color: COLORREF, dpi: u32,
) {
    let size = scale(16, dpi);
    let gap = scale(6, dpi);
    let width = canvas.text_width(label, font);
    let x = rect.left + ((rect.right - rect.left - size - gap - width) / 2).max(0);
    canvas.glyph(glyph, x, (rect.top + rect.bottom - size) / 2, size, color);
    canvas.draw_text(
        label, RECT { left: x + size + gap, ..rect }, font, color,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
}

unsafe fn paint_main_window(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);

    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let width = (rc.right - rc.left).max(1);
    let height = (rc.bottom - rc.top).max(1);
    let dpi = GetDpiForWindow(hwnd).max(96);
    let bw = hairline_w(dpi);
    let div_px = bw.round() as i32;

    let Some(mut canvas) = Canvas::new(hdc, width, height) else {
        let _ = EndPaint(hwnd, &ps);
        return;
    };

    let f_filename = create_ui_font_f(10.5, FW_SEMIBOLD.0 as i32, dpi);
    let f_brand = create_ui_font(14, FW_SEMIBOLD.0 as i32, dpi);
    let f_heading = create_ui_font_f(11.5, FW_SEMIBOLD.0 as i32, dpi);
    let f_title = create_ui_font(10, FW_SEMIBOLD.0 as i32, dpi);
    let f_body = create_ui_font_f(9.5, FW_MEDIUM.0 as i32, dpi);
    let f_meta = create_ui_font(9, FW_NORMAL.0 as i32, dpi);
    let f_badge = create_ui_font(8, FW_SEMIBOLD.0 as i32, dpi);

    APP_STATE.with(|cell| {
        let mut borrow = cell.borrow_mut();
        let Some(st) = borrow.as_mut() else {
            return;
        };
        let pal = Palette::for_theme(st.dark_mode);
        let anim_ms = st.anim_started.elapsed().as_millis();
        let snap = &st.snapshot;
        let lang = snap.config.language;
        let s = tr(lang);
        let hovered_hit = st.hovered_hit;
        let has_modal = st.overlay.is_some() || st.alert.is_some();
        let mut hits = Vec::new();
        let mut cards = Vec::new();

        let sw = scale(SIDEBAR_W, dpi);
        let th = scale(TOOLBAR_H, dpi);

        // Background + Sidebar
        canvas.clear(pal.bg);
        canvas.fill_rect(rect_xywh(0, 0, sw, height), pal.sidebar_bg);
        canvas.fill_rect(rect_xywh(sw - div_px, 0, div_px, height), pal.border);
        canvas.fill_rect(rect_xywh(sw, th - div_px, width - sw, div_px), pal.border);

        let brand_r = rect_xywh(scale(10, dpi), scale(12, dpi), sw - scale(20, dpi), scale(54, dpi));
        let brand_hov = !has_modal && hovered_hit == Some(hits.len());
        if brand_hov {
            canvas.fill_round_rect(brand_r, scale_f(8.0, dpi), pal.sidebar_hover, None);
        }
        if !has_modal {
            hits.push(HitZone {
                rect: brand_r,
                action: HitAction::OpenAbout,
                pointer: true,
            });
        }
        canvas.draw_velocity_bolt(scale_f(16.0, dpi), scale_f(20.0, dpi), scale_f(22.0, dpi));
        canvas.draw_text(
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
        canvas.draw_text(
            &format!(
                "v{} · {}",
                env!("CARGO_PKG_VERSION"),
                format_startup_secs(st.startup_ms)
            ),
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

        let tabs = FilterTab::tabs(&snap.tasks, lang, &st.query);
        let mut ny = scale(78, dpi);
        if st.view == ActiveView::Tasks {
            draw_input_box(
                &mut canvas,
                search_rect(dpi),
                st.focused_edit == Some(ID_SEARCH),
                &pal,
                dpi,
                bw,
            );
            ny = scale(116, dpi);
        }
        for (tab, label, count) in tabs {
            let r = RECT {
                left: scale(12, dpi),
                top: ny,
                right: sw - scale(12, dpi),
                bottom: ny + scale(34, dpi),
            };
            let selected = st.view == ActiveView::Tasks && tab == st.filter;
            let is_hov = !has_modal && hovered_hit == Some(hits.len());
            if selected {
                canvas.fill_round_rect(r, scale_f(8.0, dpi), pal.accent_soft, None);
            } else if is_hov {
                canvas.fill_round_rect(r, scale_f(8.0, dpi), pal.sidebar_hover, None);
            }
            let tc = if selected { pal.accent } else { pal.text };
            canvas.draw_text(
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
            canvas.draw_text(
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
            if !has_modal {
                hits.push(HitZone {
                    rect: r,
                    action: HitAction::Tab(tab),
                    pointer: true,
                });
            }
            ny += scale(36, dpi);
        }

        let footer_y = (height - scale(96, dpi)).max(ny + scale(16, dpi));
        let speed_col = if snap.total_speed_bps > 0 {
            pal.accent
        } else {
            pal.text_muted
        };
        canvas.glyph(Glyph::Download, scale(16, dpi), footer_y + scale(4, dpi), scale(16, dpi), speed_col);
        canvas.draw_text(
            &format_speed(snap.total_speed_bps),
            RECT {
                left: scale(38, dpi),
                top: footer_y,
                right: sw - scale(16, dpi),
                bottom: footer_y + scale(24, dpi),
            },
            f_title,
            speed_col,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        let pill_y = footer_y + scale(36, dpi);
        let pill_h = scale(34, dpi);
        let half_w = (sw - 2 * scale(14, dpi) - scale(8, dpi)) / 2;

        let theme_r = rect_xywh(scale(14, dpi), pill_y, half_w, pill_h);
        let theme_hov = !has_modal && hovered_hit == Some(hits.len());
        canvas.fill_round_rect(
            theme_r,
            scale_f(7.0, dpi),
            if theme_hov { pal.pill_hover } else { pal.pill_bg },
            Some((if theme_hov { pal.border_strong } else { pal.border }, bw)),
        );
        let (icon, theme_label) = match snap.config.theme {
            ThemeMode::System => (Glyph::Monitor, s.theme_auto_short),
            ThemeMode::Light => (Glyph::Sun, s.theme_light),
            ThemeMode::Dark => (Glyph::Moon, s.theme_dark),
        };
        draw_icon_label(&mut canvas, theme_r, icon, theme_label, f_meta,
            if theme_hov { pal.accent } else { pal.text }, dpi);
        if !has_modal {
            hits.push(HitZone {
                rect: theme_r,
                action: HitAction::ToggleTheme,
                pointer: true,
            });
        }

        let set_r = RECT {
            left: theme_r.right + scale(8, dpi),
            top: pill_y,
            right: sw - scale(14, dpi),
            bottom: pill_y + pill_h,
        };
        let in_settings = st.view == ActiveView::Settings;
        let set_hov = !has_modal && hovered_hit == Some(hits.len());
        canvas.fill_round_rect(
            set_r,
            scale_f(7.0, dpi),
            if in_settings {
                pal.accent_soft
            } else if set_hov {
                pal.pill_hover
            } else {
                pal.pill_bg
            },
            Some((
                if in_settings {
                    pal.chip_sel_border
                } else if set_hov {
                    pal.border_strong
                } else {
                    pal.border
                },
                bw,
            )),
        );
        draw_icon_label(&mut canvas, set_r, Glyph::Settings, s.btn_settings, f_meta,
            if in_settings || set_hov { pal.accent } else { pal.text }, dpi);
        if !snap.config.ext_guide_seen {
            let dot_cx = (set_r.right - scale(2, dpi)) as f32;
            let dot_cy = (set_r.top + scale(2, dpi)) as f32;
            canvas.fill_circle(dot_cx, dot_cy, scale_f(5.0, dpi), pal.sidebar_bg, None);
            canvas.fill_circle(dot_cx, dot_cy, scale_f(3.6, dpi), pal.danger, None);
        }
        if !has_modal {
            hits.push(HitZone {
                rect: set_r,
                action: HitAction::ToggleSettings,
                pointer: true,
            });
        }

        // Right Pane: Embedded Settings Page OR Tasks View
        if st.view == ActiveView::Settings {
            let view_h = (height - th).max(1);
            let probe_lay = compute_settings_layout(width, dpi, 0);
            st.settings_max_scroll_y = (probe_lay.total_content_h - view_h).max(0);
            st.settings_scroll_y = st.settings_scroll_y.clamp(0, st.settings_max_scroll_y);
            let lay = compute_settings_layout(width, dpi, st.settings_scroll_y);

            // Body cards first, then top bar on top so scrolling clips cleanly under top bar
            canvas.fill_round_rect(lay.card1, scale_f(11.0, dpi), pal.card_bg, Some((pal.border, bw)));
            canvas.fill_round_rect(lay.card2, scale_f(11.0, dpi), pal.card_bg, Some((pal.border, bw)));
            canvas.fill_round_rect(lay.card3, scale_f(11.0, dpi), pal.card_bg, Some((pal.border, bw)));

            canvas.fill_round_rect(
                lay.tools_card,
                scale_f(11.0, dpi),
                pal.card_bg,
                Some((pal.border, bw)),
            );
            for (card, title) in [
                (
                    lay.card1,
                    localized(lang, "下载与网络", "Downloads & Network"),
                ),
                (
                    lay.tools_card,
                    localized(lang, "模型与扩展", "Models & Extensions"),
                ),
                (
                    lay.card2,
                    localized(lang, "外观与行为", "Appearance & Behavior"),
                ),
            ] {
                canvas.draw_text(
                    title,
                    rect_xywh(
                        lay.dir_label.left,
                        card.top + scale(12, dpi),
                        card.right - lay.dir_label.left,
                        scale(22, dpi),
                    ),
                    f_heading,
                    pal.text,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }
            for (fid, lbl_r, box_r, lbl) in [
                (
                    ID_SET_TOKEN,
                    lay.token_label,
                    lay.token_box,
                    s.label_hf_token,
                ),
                (ID_SET_CAP, lay.cap_label, lay.cap_box, s.label_hf_anon_cap),
                (ID_SET_DIR, lay.dir_label, lay.dir_box, s.label_save_dir),
                (ID_SET_THREADS, lay.thr_label, lay.thr_box, s.label_threads),
                (ID_SET_CONCURRENT, lay.conc_label, lay.conc_box, s.label_max_concurrent),
                (ID_SET_SPEED, lay.spd_label, lay.spd_box, s.label_speed_limit),
                (ID_SET_PROXY, lay.prx_label, lay.prx_box, s.label_proxy),
            ] {
                if box_r.bottom > th {
                    canvas.draw_text(
                        lbl,
                        lbl_r,
                        f_meta,
                        pal.text_secondary,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                    draw_input_box(&mut canvas, box_r, st.focused_edit == Some(fid), &pal, dpi, bw);
                    if !has_modal && box_r.top >= th {
                        hits.push(HitZone {
                            rect: box_r,
                            action: HitAction::FocusField(fid),
                            pointer: false,
                        });
                    }
                }
            }

            if lay.browse_btn.bottom > th {
                let b_hov = !has_modal && hovered_hit == Some(hits.len());
                draw_button(
                    &mut canvas,
                    lay.browse_btn,
                    s.btn_browse,
                    BtnKind::Secondary,
                    b_hov,
                    &pal,
                    dpi,
                    bw,
                    f_meta,
                    f_body,
                );
                if !has_modal && lay.browse_btn.top >= th {
                    hits.push(HitZone {
                        rect: lay.browse_btn,
                        action: HitAction::FormBtn(ID_SET_BROWSE),
                        pointer: true,
                    });
                }
            }

            let form = st.settings_form;
            if lay.bridge_label.bottom > th {
                canvas.draw_text(
                    s.label_browser_ext,
                    lay.bridge_label,
                    f_meta,
                    pal.text_secondary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }
            if lay.bridge_checkbox.bottom > th {
                let hov = !has_modal && hovered_hit == Some(hits.len());
                draw_checkbox(
                    &mut canvas,
                    lay.bridge_checkbox,
                    s.browser_ext_enable,
                    form.browser_bridge_enabled,
                    hov,
                    &pal,
                    dpi,
                    f_meta,
                    f_body,
                );
                if !has_modal && lay.bridge_checkbox.top >= th {
                    hits.push(HitZone {
                        rect: lay.bridge_checkbox,
                        action: HitAction::SettingsChoice(ID_SET_BRIDGE_TOGGLE),
                        pointer: true,
                    });
                }
            }
            if lay.bridge_port_box.bottom > th {
                canvas.draw_text(
                    s.browser_ext_port_label,
                    lay.bridge_port_label,
                    f_meta,
                    pal.text_secondary,
                    DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                );
                draw_input_box(
                    &mut canvas,
                    lay.bridge_port_box,
                    st.focused_edit == Some(ID_SET_BRIDGE_PORT),
                    &pal,
                    dpi,
                    bw,
                );
                if !has_modal && lay.bridge_port_box.top >= th {
                    hits.push(HitZone {
                        rect: lay.bridge_port_box,
                        action: HitAction::FocusField(ID_SET_BRIDGE_PORT),
                        pointer: false,
                    });
                }
            }

            if lay.bridge_install_btn.bottom > th {
                let hov = !has_modal && hovered_hit == Some(hits.len());
                draw_button(
                    &mut canvas,
                    lay.bridge_install_btn,
                    s.btn_install_ext,
                    BtnKind::Primary,
                    hov,
                    &pal,
                    dpi,
                    bw,
                    f_meta,
                    f_body,
                );
                if !snap.config.ext_guide_seen && lay.bridge_install_btn.top - scale(8, dpi) >= th {
                    let badge_txt = match lang {
                        Language::ZhCn => "推荐",
                        Language::EnUs => "NEW",
                    };
                    let badge_w = scale(34, dpi);
                    let badge_h = scale(16, dpi);
                    let badge_r = rect_xywh(
                        lay.bridge_install_btn.right - badge_w + scale(6, dpi),
                        lay.bridge_install_btn.top - scale(7, dpi),
                        badge_w,
                        badge_h,
                    );
                    canvas.fill_round_rect(
                        badge_r,
                        badge_h as f32 * 0.5,
                        pal.danger,
                        Some((pal.card_bg, scale_f(1.5, dpi))),
                    );
                    canvas.draw_text(
                        badge_txt,
                        badge_r,
                        f_badge,
                        rgb(255, 255, 255),
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
                if !has_modal && lay.bridge_install_btn.top >= th {
                    hits.push(HitZone {
                        rect: lay.bridge_install_btn,
                        action: HitAction::FormBtn(ID_SET_INSTALL_EXT),
                        pointer: true,
                    });
                }
            }

            if lay.theme_label.bottom > th {
                canvas.draw_text(s.label_theme, lay.theme_label, f_meta, pal.text_secondary, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            for (cid, r, lbl, sel) in [
                (lay.theme_chips[0].0, lay.theme_chips[0].1, s.theme_system, form.theme == ThemeMode::System),
                (lay.theme_chips[1].0, lay.theme_chips[1].1, s.theme_light, form.theme == ThemeMode::Light),
                (lay.theme_chips[2].0, lay.theme_chips[2].1, s.theme_dark, form.theme == ThemeMode::Dark),
            ] {
                if r.bottom > th {
                    let hov = !has_modal && hovered_hit == Some(hits.len());
                    draw_choice_chip(&mut canvas, r, lbl, sel, hov, &pal, dpi, bw, f_meta, f_body);
                    if !has_modal && r.top >= th {
                        hits.push(HitZone {
                            rect: r,
                            action: HitAction::SettingsChoice(cid),
                            pointer: true,
                        });
                    }
                }
            }

            if lay.close_label.bottom > th {
                canvas.draw_text(s.label_close_action, lay.close_label, f_meta, pal.text_secondary, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            for (cid, r, lbl, sel) in [
                (lay.close_chips[0].0, lay.close_chips[0].1, s.close_minimize, form.minimize_to_tray),
                (lay.close_chips[1].0, lay.close_chips[1].1, s.close_quit, !form.minimize_to_tray),
            ] {
                if r.bottom > th {
                    let hov = !has_modal && hovered_hit == Some(hits.len());
                    draw_choice_chip(&mut canvas, r, lbl, sel, hov, &pal, dpi, bw, f_meta, f_body);
                    if !has_modal && r.top >= th {
                        hits.push(HitZone {
                            rect: r,
                            action: HitAction::SettingsChoice(cid),
                            pointer: true,
                        });
                    }
                }
            }

            if lay.lang_label.bottom > th {
                canvas.draw_text(s.label_language, lay.lang_label, f_meta, pal.text_secondary, DT_LEFT | DT_VCENTER | DT_SINGLELINE);
            }
            for (cid, r, lbl, sel) in [
                (lay.lang_chips[0].0, lay.lang_chips[0].1, "简体中文", form.language == Language::ZhCn),
                (lay.lang_chips[1].0, lay.lang_chips[1].1, "English", form.language == Language::EnUs),
            ] {
                if r.bottom > th {
                    let hov = !has_modal && hovered_hit == Some(hits.len());
                    draw_choice_chip(&mut canvas, r, lbl, sel, hov, &pal, dpi, bw, f_meta, f_body);
                    if !has_modal && r.top >= th {
                        hits.push(HitZone {
                            rect: r,
                            action: HitAction::SettingsChoice(cid),
                            pointer: true,
                        });
                    }
                }
            }

            if lay.card3.bottom > th {
                let bolt_sz = scale_f(24.0, dpi);
                let bolt_x = (lay.card3.left + scale(18, dpi)) as f32;
                let bolt_y = (lay.card3.top + (lay.card3.bottom - lay.card3.top - scale(24, dpi)) / 2) as f32;
                canvas.draw_velocity_bolt(bolt_x, bolt_y, bolt_sz);
                canvas.draw_text(
                    &format!("{} v{}", s.app_name, env!("CARGO_PKG_VERSION")),
                    lay.about_title,
                    f_title,
                    pal.text,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                canvas.draw_text(
                    &format!(
                        "{}: {} · {}: {}",
                        s.about_author_label, APP_AUTHOR, s.about_license_label, APP_LICENSE
                    ),
                    lay.about_meta,
                    f_meta,
                    pal.text_muted,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                let gh_hov = !has_modal && hovered_hit == Some(hits.len());
                draw_button(
                    &mut canvas,
                    lay.about_github_btn,
                    s.btn_github,
                    BtnKind::Secondary,
                    gh_hov,
                    &pal,
                    dpi,
                    bw,
                    f_meta,
                    f_body,
                );
                if !has_modal && lay.about_github_btn.top >= th {
                    hits.push(HitZone {
                        rect: lay.about_github_btn,
                        action: HitAction::OpenGitHub,
                        pointer: true,
                    });
                }
                let upd_hov = !has_modal && hovered_hit == Some(hits.len());
                draw_button(
                    &mut canvas,
                    lay.about_updates_btn,
                    st.updater.label(lang),
                    BtnKind::Primary,
                    upd_hov,
                    &pal,
                    dpi,
                    bw,
                    f_meta,
                    f_body,
                );
                if !has_modal && lay.about_updates_btn.top >= th {
                    hits.push(HitZone {
                        rect: lay.about_updates_btn,
                        action: HitAction::CheckUpdates,
                        pointer: true,
                    });
                }
            }

            // Sticky top bar over scrolled content
            canvas.fill_rect(rect_xywh(sw, 0, width - sw, th - div_px), pal.bg);
            canvas.fill_rect(rect_xywh(sw, th - div_px, width - sw, div_px), pal.border);
            canvas.draw_text(
                s.modal_settings_title,
                lay.header_title,
                f_heading,
                pal.text,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            let cancel_hov = !has_modal && hovered_hit == Some(hits.len());
            draw_button(
                &mut canvas,
                lay.cancel_btn,
                s.btn_close,
                BtnKind::Secondary,
                cancel_hov,
                &pal,
                dpi,
                bw,
                f_meta,
                f_body,
            );
            if !has_modal {
                hits.push(HitZone {
                    rect: lay.cancel_btn,
                    action: HitAction::FormBtn(ID_SET_CANCEL),
                    pointer: true,
                });
            }
            let save_hov = !has_modal && hovered_hit == Some(hits.len());
            draw_button(
                &mut canvas,
                lay.save_btn,
                s.btn_save,
                BtnKind::Primary,
                save_hov,
                &pal,
                dpi,
                bw,
                f_meta,
                f_body,
            );
            if !has_modal {
                hits.push(HitZone {
                    rect: lay.save_btn,
                    action: HitAction::FormBtn(ID_SET_OK),
                    pointer: true,
                });
            }
        } else {
            let tasks: Vec<&DownloadTask> = snap
                .tasks
                .iter()
                .filter(|t| st.filter.matches(t, &st.query))
                .collect();

            if tasks.is_empty() {
                let (title, subtitle) = empty_text(
                    lang,
                    st.filter != FilterTab::All || !st.query.is_empty(),
                    s.empty_subtitle_win,
                );
                let cy = th + (height - th) / 2 - scale(14, dpi);
                canvas.draw_velocity_bolt(
                    (sw + (width - sw - scale(44, dpi)) / 2) as f32,
                    (cy - scale(50, dpi)) as f32,
                    scale_f(44.0, dpi),
                );
                canvas.draw_text(
                    title,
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
                canvas.draw_text(
                    subtitle,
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
                st.max_scroll_y = 0;
                st.scroll_y = 0;
            } else {
                let pad_x = scale(CARD_PAD_X, dpi);
                let gap_y = scale(CARD_GAP_Y, dpi);
                let card_left = sw + pad_x;
                let card_right = (width - pad_x).max(card_left + scale(260, dpi));

                let mut total_content_h = scale(28, dpi);
                for t in &tasks {
                    total_content_h += scale(card_layout(t).height, dpi) + gap_y;
                }
                let view_h = (height - th).max(1);
                st.max_scroll_y = (total_content_h - view_h).max(0);
                st.scroll_y = st.scroll_y.clamp(0, st.max_scroll_y);

                let mut y = th + scale(14, dpi) - st.scroll_y;
                for task in tasks {
                    let layout = card_layout(task);
                    let card_h = scale(layout.height, dpi);

                    if y + card_h >= th && y <= height {
                        let card_r = RECT {
                            left: card_left,
                            top: y,
                            right: card_right,
                            bottom: y + card_h,
                        };
                        canvas.fill_round_rect(
                            card_r,
                            scale_f(12.0, dpi),
                            pal.card_bg,
                            Some((pal.border, bw)),
                        );
                        if !has_modal {
                            cards.push(CardZone {
                                rect: RECT { top: card_r.top.max(th), ..card_r },
                                id: task.id,
                            });
                        }

                        let ext = task.extension_badge();
                        let b_sz = scale(40, dpi);
                        let b_r = rect_xywh(
                            card_left + scale(14, dpi),
                            y + (card_h - b_sz) / 2,
                            b_sz,
                            b_sz,
                        );
                        canvas.fill_round_rect(b_r, scale_f(8.0, dpi), pal.accent_soft, None);
                        canvas.draw_text(
                            &ext,
                            b_r,
                            f_badge,
                            pal.accent,
                            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                        );

                        let cx = card_left + scale(66, dpi);
                        let cright = card_right - scale(16, dpi);
                        let cw = (cright - cx).max(120);

                        let right_s = format_task_right_status(task, lang);
                        let right_col = match &task.status {
                            TaskStatus::Downloading | TaskStatus::Probing => pal.accent,
                            TaskStatus::Queued | TaskStatus::Canceled => pal.text_muted,
                            TaskStatus::Paused => pal.orange,
                            TaskStatus::Completed => pal.green,
                            TaskStatus::Failed(_) => pal.red,
                        };
                        let status_width = (canvas.text_width(&right_s, f_title) + scale(4, dpi))
                            .min(cw / 2);
                        let status_left = cright - status_width;
                        let name_right = status_left - scale(14, dpi);
                        let name = fit_middle(&task.filename, (name_right - cx) as f64, |text| {
                            canvas.text_width(text, f_filename) as f64
                        });
                        let name_rect = RECT {
                            left: cx, top: y + scale(11, dpi),
                            right: name_right, bottom: y + scale(33, dpi),
                        };
                        canvas.draw_text(&name, name_rect, f_filename, pal.text,
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                        canvas.draw_text(&right_s,
                            RECT { left: status_left, right: cright, ..name_rect },
                            f_title, right_col, DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);

                        if layout.progress {
                            let bar_y = y + scale(39, dpi);
                            let bar_h = scale(6, dpi);
                            let track_r = RECT {
                                left: cx,
                                top: bar_y,
                                right: cright,
                                bottom: bar_y + bar_h,
                            };
                            canvas.fill_round_rect(track_r, bar_h as f32 * 0.5, pal.track_bg, None);

                            let ratio = task.progress_ratio();
                            if task.is_indeterminate_progress() {
                                let (offset, length) = progress_sweep(anim_ms, cw as f64);
                                let sx = cx + offset.round() as i32;
                                let seg_w = length.round() as i32;
                                let fr = RECT {
                                    left: sx,
                                    top: bar_y,
                                    right: (sx + seg_w).min(cright),
                                    bottom: bar_y + bar_h,
                                };
                                canvas.fill_round_rect(fr, bar_h as f32 * 0.5, pal.primary, None);
                            } else {
                                let fill_w = ((cw as f64) * ratio) as i32;
                                if fill_w > 0 {
                                    let fill_col = match task.status {
                                        TaskStatus::Completed => pal.bar_green,
                                        TaskStatus::Paused => pal.bar_orange,
                                        TaskStatus::Failed(_) => pal.red,
                                        _ => pal.primary,
                                    };
                                    let fr = RECT {
                                        left: cx,
                                        top: bar_y,
                                        right: cx + fill_w.max(scale(4, dpi)).min(cw),
                                        bottom: bar_y + bar_h,
                                    };
                                    canvas.fill_round_rect(fr, bar_h as f32 * 0.5, fill_col, None);
                                }
                            }

                            if layout.segments {
                                if let Some(total) = task.total_size.filter(|&v| v > 0) {
                                    let sy = bar_y + scale(10, dpi);
                                    let sh = scale(4, dpi);
                                    canvas.fill_round_rect(
                                        RECT {
                                            left: cx,
                                            top: sy,
                                            right: cright,
                                            bottom: sy + sh,
                                        },
                                        sh as f32 * 0.5,
                                        pal.track_bg,
                                        None,
                                    );
                                    for seg in &task.segments {
                                        if seg.downloaded == 0 {
                                            continue;
                                        }
                                        let sx = cx
                                            + ((seg.start as f64 / total as f64) * cw as f64)
                                                as i32;
                                        let sw_px = (((seg.downloaded as f64 / total as f64)
                                            * cw as f64)
                                            as i32)
                                            .max(2);
                                        let col = if seg.active {
                                            pal.seg_active
                                        } else {
                                            pal.seg_done
                                        };
                                        canvas.fill_round_rect(
                                            RECT {
                                                left: sx,
                                                top: sy,
                                                right: (sx + sw_px).min(cright),
                                                bottom: sy + sh,
                                            },
                                            sh as f32 * 0.5,
                                            col,
                                            None,
                                        );
                                    }
                                }
                            }
                        }

                        let meta_y = y + scale(layout.meta_y, dpi);
                        let meta_str = format_task_meta(task, lang, 48);

                        let actions: Vec<(&str, HitAction)> = match task.status {
                            TaskStatus::Downloading | TaskStatus::Probing | TaskStatus::Queued => {
                                vec![
                                    (s.btn_cancel, HitAction::Cancel(task.id)),
                                    (s.btn_reveal, HitAction::Reveal(task.id)),
                                    (s.btn_pause, HitAction::Pause(task.id)),
                                ]
                            }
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
                            let is_primary = matches!(
                                act,
                                HitAction::Pause(_) | HitAction::Resume(_) | HitAction::Open(_)
                            );
                            let pw = scale(54, dpi).max(canvas.text_width(label, f_meta) + scale(14, dpi));
                            let ph = scale(23, dpi);
                            rx_cur -= pw;
                            let pr = rect_xywh(rx_cur, meta_y, pw, ph);
                            let is_hov = !has_modal && hovered_hit == Some(hits.len());
                            let action_color = match act {
                                HitAction::Cancel(_) | HitAction::Delete(_) if is_hov => pal.red,
                                _ if is_primary => pal.text,
                                _ => pal.text_secondary,
                            };
                            let fill = if is_hov {
                                if is_primary { pal.btn_sec_hover } else { pal.pill_hover }
                            } else if is_primary {
                                pal.btn_sec_bg
                            } else {
                                pal.pill_bg
                            };
                            let border = if is_hov || is_primary {
                                pal.border_strong
                            } else {
                                pal.border
                            };
                            canvas.fill_round_rect(
                                pr,
                                scale_f(6.5, dpi),
                                fill,
                                Some((border, bw)),
                            );
                            canvas.draw_text(
                                label,
                                pr,
                                f_meta,
                                action_color,
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            );
                            if !has_modal {
                                hits.push(HitZone {
                                    rect: RECT { top: pr.top.max(th), ..pr },
                                    action: act,
                                    pointer: true,
                                });
                            }
                            rx_cur -= scale(6, dpi);
                        }

                        canvas.draw_text(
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

            // Paint the fixed toolbar last so partially scrolled rows stay behind it.
            canvas.fill_rect(rect_xywh(sw, 0, width - sw, th), pal.card_bg);
            canvas.fill_rect(rect_xywh(sw, th - div_px, width - sw, div_px), pal.border);
            // Tasks Top Toolbar
            let btn_y = scale(13, dpi);
            let btn_h = scale(30, dpi);
            let mut bx = sw + scale(18, dpi);

            let new_r = rect_xywh(bx, btn_y, scale(if lang == Language::EnUs { 136 } else { 108 }, dpi), btn_h);
            let new_hov = !has_modal && hovered_hit == Some(hits.len());
            canvas.fill_round_rect(
                new_r,
                scale_f(8.0, dpi),
                if new_hov { pal.accent_hover } else { pal.primary },
                None,
            );
            draw_icon_label(&mut canvas, new_r, Glyph::Plus, s.btn_new_download, f_body,
                rgb(255, 255, 255), dpi);
            if !has_modal {
                hits.push(HitZone {
                    rect: new_r,
                    action: HitAction::NewDownload,
                    pointer: true,
                });
            }
            bx = new_r.right + scale(10, dpi);

            for ((label, bw_btn, action), enabled) in [
                (s.btn_pause_all, 84, HitAction::PauseAll),
                (s.btn_resume_all, 84, HitAction::ResumeAll),
                (s.btn_clear_done, 92, HitAction::ClearDone),
            ]
            .into_iter()
            .zip(batch_actions(&snap.tasks))
            {
                let r = rect_xywh(bx, btn_y, scale(bw_btn, dpi), btn_h);
                let is_hov = enabled && !has_modal && hovered_hit == Some(hits.len());
                canvas.fill_round_rect(
                    r,
                    scale_f(8.0, dpi),
                    if !enabled {
                        pal.bg
                    } else if is_hov {
                        pal.pill_hover
                    } else {
                        pal.pill_bg
                    },
                    Some((if is_hov { pal.border_strong } else { pal.border }, bw)),
                );
                canvas.draw_text(
                    label,
                    r,
                    f_meta,
                    if enabled { pal.text } else { pal.text_muted },
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                if enabled && !has_modal {
                    hits.push(HitZone {
                        rect: r,
                        action,
                        pointer: true,
                    });
                }
                bx = r.right + scale(8, dpi);
            }
        }

        // In-Window Floating Overlay Card (Add Download / Update URL)
        st.overlay_card_rect = None;
        if let Some(ov) = st.overlay {
            let alert_on_top = st.alert.is_some();
            canvas.dim_rect(rc, pal.scrim, pal.scrim_alpha);
            let card_rad = scale_f(14.0, dpi);

            match ov {
                OverlayKind::Add => {
                    let lay =
                        compute_add_layout(width, height, dpi, st.expanded, st.preview.batch());
                    st.overlay_card_rect = Some(lay.card);
                    canvas.draw_drop_shadow(
                        lay.card,
                        card_rad,
                        scale_f(26.0, dpi),
                        scale_f(8.0, dpi),
                        pal.shadow_alpha,
                    );
                    canvas.fill_round_rect(
                        lay.card,
                        card_rad,
                        pal.overlay_bg,
                        Some((pal.border, bw)),
                    );
                    // Subtle footer tint clipped inside card bottom
                    let f_pad = scale(1, dpi);
                    canvas.fill_round_rect(
                        RECT {
                            left: lay.card.left + f_pad,
                            top: lay.footer_div_y,
                            right: lay.card.right - f_pad,
                            bottom: lay.card.bottom - f_pad,
                        },
                        card_rad - 1.0,
                        pal.overlay_footer_bg,
                        None,
                    );
                    canvas.fill_rect(
                        RECT {
                            left: lay.card.left + f_pad,
                            top: lay.footer_div_y,
                            right: lay.card.right - f_pad,
                            bottom: lay.footer_div_y + scale(12, dpi),
                        },
                        pal.overlay_footer_bg,
                    );
                    canvas.fill_rect(
                        RECT {
                            left: lay.card.left + f_pad,
                            top: lay.header_div_y,
                            right: lay.card.right - f_pad,
                            bottom: lay.header_div_y + div_px,
                        },
                        pal.border,
                    );
                    canvas.fill_rect(
                        RECT {
                            left: lay.card.left + f_pad,
                            top: lay.footer_div_y,
                            right: lay.card.right - f_pad,
                            bottom: lay.footer_div_y + div_px,
                        },
                        pal.border,
                    );

                    canvas.draw_text(
                        s.modal_new_title,
                        lay.title,
                        f_heading,
                        pal.text,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                    let close_hov = !alert_on_top && hovered_hit == Some(hits.len());
                    draw_close_button(&mut canvas, lay.close_btn, close_hov, &pal, dpi);
                    if !alert_on_top {
                        hits.push(HitZone {
                            rect: lay.close_btn,
                            action: HitAction::CloseOverlay,
                            pointer: true,
                        });
                    }

                    for (fid, label, label_rect, r) in [
                        (
                            ID_ADD_URL,
                            localized(lang, "下载链接", "Download links"),
                            lay.url_label,
                            lay.url_box,
                        ),
                        (ID_ADD_DIR, s.label_save_dir, lay.dir_label, lay.dir_box),
                        (ID_ADD_NAME, s.label_filename, lay.name_label, lay.name_box),
                        (ID_ADD_THREADS, s.label_threads, lay.thr_label, lay.thr_box),
                        (ID_ADD_HEADERS, s.label_headers, lay.hdr_label, lay.hdr_box),
                    ] {
                        if !st.add_visible(fid) {
                            continue;
                        }
                        canvas.draw_text(
                            label,
                            label_rect,
                            f_meta,
                            pal.text_secondary,
                            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        );
                        draw_input_box(&mut canvas, r, st.focused_edit == Some(fid), &pal, dpi, bw);
                        if !alert_on_top {
                            hits.push(HitZone {
                                rect: r,
                                action: HitAction::FocusField(fid),
                                pointer: false,
                            });
                        }
                    }
                    canvas.draw_text(
                        &st.preview.hint(lang),
                        lay.summary,
                        f_meta,
                        if st.preview.invalid > 0 {
                            pal.danger
                        } else {
                            pal.text_muted
                        },
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                    let toggle = if st.expanded {
                        localized(lang, "− 高级选项", "− Advanced options")
                    } else {
                        localized(lang, "+ 高级选项", "+ Advanced options")
                    };
                    canvas.draw_text(
                        toggle,
                        lay.toggle,
                        f_body,
                        pal.accent,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                    if !alert_on_top {
                        hits.push(HitZone {
                            rect: lay.toggle,
                            action: HitAction::FormBtn(ID_ADVANCED),
                            pointer: true,
                        });
                    }
                    let start = st.preview.button(lang);
                    for (bid, r, lbl, kind) in [
                        (ID_ADD_BROWSE, lay.browse_btn, s.btn_browse, BtnKind::Secondary),
                        (ID_ADD_TORRENT, lay.torrent_btn, s.btn_open_torrent, BtnKind::Secondary),
                        (ID_ADD_CANCEL, lay.cancel_btn, s.btn_close, BtnKind::Secondary),
                        (ID_ADD_OK, lay.ok_btn, start.as_str(), BtnKind::Primary),
                    ] {
                        if bid == ID_ADD_OK && st.preview.valid == 0 {
                            canvas.fill_round_rect(r, scale_f(8.0, dpi), pal.btn_sec_bg, None);
                            canvas.draw_text(
                                lbl,
                                r,
                                f_body,
                                pal.text_muted,
                                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                            );
                            continue;
                        }
                        let hov = !alert_on_top && hovered_hit == Some(hits.len());
                        draw_button(&mut canvas, r, lbl, kind, hov, &pal, dpi, bw, f_meta, f_body);
                        if !alert_on_top {
                            hits.push(HitZone {
                                rect: r,
                                action: HitAction::FormBtn(bid),
                                pointer: true,
                            });
                        }
                    }
                }
                OverlayKind::UpdateUrl(_) => {
                    let lay = compute_update_url_layout(width, height, dpi);
                    st.overlay_card_rect = Some(lay.card);
                    canvas.draw_drop_shadow(
                        lay.card,
                        card_rad,
                        scale_f(26.0, dpi),
                        scale_f(8.0, dpi),
                        pal.shadow_alpha,
                    );
                    canvas.fill_round_rect(
                        lay.card,
                        card_rad,
                        pal.overlay_bg,
                        Some((pal.border, bw)),
                    );
                    let f_pad = scale(1, dpi);
                    canvas.fill_round_rect(
                        RECT {
                            left: lay.card.left + f_pad,
                            top: lay.footer_div_y,
                            right: lay.card.right - f_pad,
                            bottom: lay.card.bottom - f_pad,
                        },
                        card_rad - 1.0,
                        pal.overlay_footer_bg,
                        None,
                    );
                    canvas.fill_rect(
                        RECT {
                            left: lay.card.left + f_pad,
                            top: lay.footer_div_y,
                            right: lay.card.right - f_pad,
                            bottom: lay.footer_div_y + scale(12, dpi),
                        },
                        pal.overlay_footer_bg,
                    );
                    canvas.fill_rect(
                        RECT {
                            left: lay.card.left + f_pad,
                            top: lay.header_div_y,
                            right: lay.card.right - f_pad,
                            bottom: lay.header_div_y + div_px,
                        },
                        pal.border,
                    );
                    canvas.fill_rect(
                        RECT {
                            left: lay.card.left + f_pad,
                            top: lay.footer_div_y,
                            right: lay.card.right - f_pad,
                            bottom: lay.footer_div_y + div_px,
                        },
                        pal.border,
                    );

                    canvas.draw_text(
                        s.modal_update_url_title,
                        lay.title,
                        f_heading,
                        pal.text,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                    let close_hov = !alert_on_top && hovered_hit == Some(hits.len());
                    draw_close_button(&mut canvas, lay.close_btn, close_hov, &pal, dpi);
                    if !alert_on_top {
                        hits.push(HitZone {
                            rect: lay.close_btn,
                            action: HitAction::CloseOverlay,
                            pointer: true,
                        });
                    }

                    canvas.draw_text(
                        s.modal_update_url_prompt,
                        lay.prompt,
                        f_meta,
                        pal.text_secondary,
                        DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL,
                    );
                    draw_input_box(&mut canvas, lay.url_box, st.focused_edit == Some(ID_UPD_URL), &pal, dpi, bw);
                    if !alert_on_top {
                        hits.push(HitZone {
                            rect: lay.url_box,
                            action: HitAction::FocusField(ID_UPD_URL),
                            pointer: false,
                        });
                    }

                    for (bid, r, lbl, kind) in [
                        (ID_UPD_CANCEL, lay.cancel_btn, s.btn_close, BtnKind::Secondary),
                        (ID_UPD_OK, lay.ok_btn, s.btn_save, BtnKind::Primary),
                    ] {
                        let hov = !alert_on_top && hovered_hit == Some(hits.len());
                        draw_button(&mut canvas, r, lbl, kind, hov, &pal, dpi, bw, f_meta, f_body);
                        if !alert_on_top {
                            hits.push(HitZone {
                                rect: r,
                                action: HitAction::FormBtn(bid),
                                pointer: true,
                            });
                        }
                    }
                }
                OverlayKind::About => {
                    let lay = compute_about_layout(width, height, dpi);
                    st.overlay_card_rect = Some(lay.card);
                    canvas.draw_drop_shadow(
                        lay.card,
                        card_rad,
                        scale_f(26.0, dpi),
                        scale_f(8.0, dpi),
                        pal.shadow_alpha,
                    );
                    canvas.fill_round_rect(
                        lay.card,
                        card_rad,
                        pal.overlay_bg,
                        Some((pal.border, bw)),
                    );
                    let f_pad = scale(1, dpi);
                    canvas.fill_round_rect(
                        RECT {
                            left: lay.card.left + f_pad,
                            top: lay.footer_div_y,
                            right: lay.card.right - f_pad,
                            bottom: lay.card.bottom - f_pad,
                        },
                        card_rad - 1.0,
                        pal.overlay_footer_bg,
                        None,
                    );
                    canvas.fill_rect(
                        RECT {
                            left: lay.card.left + f_pad,
                            top: lay.footer_div_y,
                            right: lay.card.right - f_pad,
                            bottom: lay.footer_div_y + scale(12, dpi),
                        },
                        pal.overlay_footer_bg,
                    );
                    canvas.fill_rect(
                        RECT {
                            left: lay.card.left + f_pad,
                            top: lay.header_div_y,
                            right: lay.card.right - f_pad,
                            bottom: lay.header_div_y + div_px,
                        },
                        pal.border,
                    );
                    canvas.fill_rect(
                        RECT {
                            left: lay.card.left + f_pad,
                            top: lay.footer_div_y,
                            right: lay.card.right - f_pad,
                            bottom: lay.footer_div_y + div_px,
                        },
                        pal.border,
                    );

                    canvas.draw_text(
                        s.modal_about_title,
                        lay.title,
                        f_heading,
                        pal.text,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                    let close_hov = !alert_on_top && hovered_hit == Some(hits.len());
                    draw_close_button(&mut canvas, lay.close_btn, close_hov, &pal, dpi);
                    if !alert_on_top {
                        hits.push(HitZone {
                            rect: lay.close_btn,
                            action: HitAction::CloseOverlay,
                            pointer: true,
                        });
                    }

                    // Centered squircle emblem + Velocity Bolt mark
                    canvas.fill_round_rect(
                        lay.badge,
                        scale_f(14.0, dpi),
                        pal.accent_soft,
                        Some((pal.chip_sel_border, bw)),
                    );
                    let bolt_sz = scale_f(34.0, dpi);
                    canvas.draw_velocity_bolt(
                        lay.badge.left as f32 + ((lay.badge.right - lay.badge.left) as f32 - bolt_sz) / 2.0,
                        lay.badge.top as f32 + ((lay.badge.bottom - lay.badge.top) as f32 - bolt_sz) / 2.0,
                        bolt_sz,
                    );

                    canvas.draw_text(
                        s.app_name,
                        lay.brand,
                        f_brand,
                        pal.text,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                    canvas.fill_round_rect(
                        lay.version_pill,
                        scale_f(10.0, dpi),
                        pal.accent_soft,
                        None,
                    );
                    canvas.draw_text(
                        &format!("v{}", env!("CARGO_PKG_VERSION")),
                        lay.version_pill,
                        f_badge,
                        pal.accent,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                    canvas.draw_text(
                        s.about_tagline,
                        lay.tagline,
                        f_title,
                        pal.text,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                    canvas.draw_text(
                        s.about_desc,
                        lay.desc,
                        f_meta,
                        pal.text_secondary,
                        DT_CENTER | DT_WORDBREAK | DT_EDITCONTROL,
                    );
                    canvas.fill_round_rect(
                        lay.meta_box,
                        scale_f(8.0, dpi),
                        pal.input_bg,
                        Some((pal.border, bw)),
                    );
                    canvas.draw_text(
                        &format!(
                            "{}: {}  ·  {}: {}  ·  Pure Rust",
                            s.about_author_label, APP_AUTHOR, s.about_license_label, APP_LICENSE
                        ),
                        lay.meta_box,
                        f_meta,
                        pal.text_muted,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );

                    for (act, r, lbl, kind) in [
                        (
                            HitAction::OpenGitHub,
                            lay.github_btn,
                            s.btn_github,
                            BtnKind::Secondary,
                        ),
                        (
                            HitAction::CheckUpdates,
                            lay.updates_btn,
                            st.updater.label(lang),
                            BtnKind::Primary,
                        ),
                    ] {
                        let hov = !alert_on_top && hovered_hit == Some(hits.len());
                        draw_button(&mut canvas, r, lbl, kind, hov, &pal, dpi, bw, f_meta, f_body);
                        if !alert_on_top {
                            hits.push(HitZone {
                                rect: r,
                                action: act,
                                pointer: true,
                            });
                        }
                    }
                }
                OverlayKind::ExtGuide => {
                    let cw = scale(544, dpi).min((width - scale(40, dpi)).max(scale(420, dpi)));
                    let ch = scale(378, dpi).min((height - scale(48, dpi)).max(scale(330, dpi)));
                    let cx = (width - cw) / 2;
                    let cy = (height - ch) / 2;
                    let card = rect_xywh(cx, cy, cw, ch);
                    let header_h = scale(48, dpi);
                    let footer_h = scale(52, dpi);
                    let header_div_y = cy + header_h;
                    let footer_div_y = cy + ch - footer_h;
                    let pad = scale(20, dpi);
                    let inner_x = cx + pad;
                    let inner_w = cw - pad * 2;
                    let close_btn = rect_xywh(
                        cx + cw - pad - scale(26, dpi),
                        cy + (header_h - scale(26, dpi)) / 2,
                        scale(26, dpi),
                        scale(26, dpi),
                    );
                    let title_r = RECT {
                        left: inner_x,
                        top: cy,
                        right: close_btn.left - scale(8, dpi),
                        bottom: header_div_y,
                    };

                    st.overlay_card_rect = Some(card);
                    canvas.draw_drop_shadow(
                        card,
                        card_rad,
                        scale_f(26.0, dpi),
                        scale_f(8.0, dpi),
                        pal.shadow_alpha,
                    );
                    canvas.fill_round_rect(card, card_rad, pal.overlay_bg, Some((pal.border, bw)));
                    let f_pad = scale(1, dpi);
                    canvas.fill_round_rect(
                        RECT {
                            left: card.left + f_pad,
                            top: footer_div_y,
                            right: card.right - f_pad,
                            bottom: card.bottom - f_pad,
                        },
                        card_rad - 1.0,
                        pal.overlay_footer_bg,
                        None,
                    );
                    canvas.fill_rect(
                        RECT {
                            left: card.left + f_pad,
                            top: footer_div_y,
                            right: card.right - f_pad,
                            bottom: footer_div_y + scale(12, dpi),
                        },
                        pal.overlay_footer_bg,
                    );
                    canvas.fill_rect(
                        RECT {
                            left: card.left + f_pad,
                            top: header_div_y,
                            right: card.right - f_pad,
                            bottom: header_div_y + div_px,
                        },
                        pal.border,
                    );
                    canvas.fill_rect(
                        RECT {
                            left: card.left + f_pad,
                            top: footer_div_y,
                            right: card.right - f_pad,
                            bottom: footer_div_y + div_px,
                        },
                        pal.border,
                    );

                    canvas.draw_text(
                        s.modal_ext_title,
                        title_r,
                        f_heading,
                        pal.text,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                    let close_hov = !alert_on_top && hovered_hit == Some(hits.len());
                    draw_close_button(&mut canvas, close_btn, close_hov, &pal, dpi);
                    if !alert_on_top {
                        hits.push(HitZone {
                            rect: close_btn,
                            action: HitAction::CloseOverlay,
                            pointer: true,
                        });
                    }

                    let embedded = has_embedded_extension();
                    let badge_r = rect_xywh(inner_x, header_div_y + scale(12, dpi), inner_w, scale(20, dpi));
                    canvas.draw_text(
                        if embedded {
                            s.ext_badge_offline_ready
                        } else {
                            s.ext_badge_online_fallback
                        },
                        badge_r,
                        f_meta,
                        if embedded { pal.accent } else { pal.text_secondary },
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );

                    let step_pad_x = scale(14, dpi);
                    let step_pad_y = scale(11, dpi);
                    let step_h = scale(82, dpi);
                    let step_rad = scale_f(8.5, dpi);
                    let btn_h = scale(30, dpi);
                    let gap = scale(8, dpi);

                    // Step 1: Open browser extensions page & enable Developer Mode
                    let step1_r = rect_xywh(inner_x, badge_r.bottom + scale(10, dpi), inner_w, step_h);
                    canvas.fill_round_rect(step1_r, step_rad, pal.card_bg, Some((pal.border, bw)));
                    let step1_title = match lang {
                        Language::ZhCn => "① 打开浏览器扩展页，并开启右上角「开发者模式」",
                        Language::EnUs => "1. Open your browser's Extensions page and enable Developer Mode",
                    };
                    let step1_txt_r = rect_xywh(
                        step1_r.left + step_pad_x,
                        step1_r.top + step_pad_y,
                        inner_w - step_pad_x * 2,
                        scale(20, dpi),
                    );
                    canvas.draw_text(
                        step1_title,
                        step1_txt_r,
                        f_body,
                        pal.text,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                    let browser_btn_r = rect_xywh(
                        step1_r.left + step_pad_x,
                        step1_txt_r.bottom + scale(8, dpi),
                        scale(152, dpi),
                        btn_h,
                    );
                    let browser_hov = !alert_on_top && hovered_hit == Some(hits.len());
                    draw_button(
                        &mut canvas,
                        browser_btn_r,
                        s.btn_open_ext_page,
                        BtnKind::Secondary,
                        browser_hov,
                        &pal,
                        dpi,
                        bw,
                        f_meta,
                        f_body,
                    );
                    if !alert_on_top {
                        hits.push(HitZone {
                            rect: browser_btn_r,
                            action: HitAction::FormBtn(ID_EXT_OPEN_BROWSER),
                            pointer: true,
                        });
                    }
                    let step1_hint = match lang {
                        Language::ZhCn => "同时复制扩展页地址，可直接 Ctrl+V 粘贴",
                        Language::EnUs => "Also copies the extensions URL for quick paste",
                    };
                    canvas.draw_text(
                        step1_hint,
                        RECT {
                            left: browser_btn_r.right + scale(10, dpi),
                            top: browser_btn_r.top,
                            right: step1_r.right - step_pad_x,
                            bottom: browser_btn_r.bottom,
                        },
                        f_meta,
                        pal.text_muted,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );

                    // Step 2: Open extension folder or copy path & load unpacked
                    let step2_r = rect_xywh(inner_x, step1_r.bottom + scale(10, dpi), inner_w, step_h);
                    canvas.fill_round_rect(step2_r, step_rad, pal.card_bg, Some((pal.border, bw)));
                    let step2_title = match lang {
                        Language::ZhCn => "② 拖入扩展文件夹，或点「加载已解压的扩展程序」粘贴路径",
                        Language::EnUs => "2. Drag the folder onto the page, or Load Unpacked with the path",
                    };
                    let step2_txt_r = rect_xywh(
                        step2_r.left + step_pad_x,
                        step2_r.top + step_pad_y,
                        inner_w - step_pad_x * 2,
                        scale(20, dpi),
                    );
                    canvas.draw_text(
                        step2_title,
                        step2_txt_r,
                        f_body,
                        pal.text,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                    let prim_lbl = if embedded {
                        s.btn_export_open_ext
                    } else {
                        s.btn_download_ext_online
                    };
                    let copy_lbl = if st.ext_path_copied {
                        s.btn_copied_path
                    } else {
                        s.btn_copy_ext_path
                    };
                    let prim_r = rect_xywh(
                        step2_r.left + step_pad_x,
                        step2_txt_r.bottom + scale(8, dpi),
                        scale(152, dpi),
                        btn_h,
                    );
                    let prim_hov = !alert_on_top && hovered_hit == Some(hits.len());
                    draw_button(
                        &mut canvas,
                        prim_r,
                        prim_lbl,
                        BtnKind::Primary,
                        prim_hov,
                        &pal,
                        dpi,
                        bw,
                        f_meta,
                        f_body,
                    );
                    if !alert_on_top {
                        hits.push(HitZone {
                            rect: prim_r,
                            action: HitAction::FormBtn(ID_EXT_PRIMARY),
                            pointer: true,
                        });
                    }
                    if embedded {
                        let copy_r = rect_xywh(prim_r.right + gap, prim_r.top, scale(98, dpi), btn_h);
                        let copy_hov = !alert_on_top && hovered_hit == Some(hits.len());
                        draw_button(
                            &mut canvas,
                            copy_r,
                            copy_lbl,
                            BtnKind::Secondary,
                            copy_hov,
                            &pal,
                            dpi,
                            bw,
                            f_meta,
                            f_body,
                        );
                        if !alert_on_top {
                            hits.push(HitZone {
                                rect: copy_r,
                                action: HitAction::FormBtn(ID_EXT_COPY_PATH),
                                pointer: true,
                            });
                        }
                    }

                    // Status / exported path feedback area (generous 2-line height so full path never clips)
                    if let Some((ref msg, is_err)) = st.ext_guide_status {
                        let status_r = RECT {
                            left: inner_x,
                            top: step2_r.bottom + scale(10, dpi),
                            right: inner_x + inner_w,
                            bottom: footer_div_y - scale(8, dpi),
                        };
                        canvas.draw_text(
                            msg,
                            status_r,
                            f_meta,
                            if is_err { pal.danger } else { pal.accent },
                            DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL,
                        );
                    }

                    // Footer: Release Page on left, Close on right
                    let foot_btn_y = footer_div_y + (footer_h - btn_h) / 2;
                    let rel_r = rect_xywh(inner_x, foot_btn_y, scale(108, dpi), btn_h);
                    let rel_hov = !alert_on_top && hovered_hit == Some(hits.len());
                    draw_button(
                        &mut canvas,
                        rel_r,
                        s.btn_open_releases,
                        BtnKind::Secondary,
                        rel_hov,
                        &pal,
                        dpi,
                        bw,
                        f_meta,
                        f_body,
                    );
                    if !alert_on_top {
                        hits.push(HitZone {
                            rect: rel_r,
                            action: HitAction::FormBtn(ID_EXT_RELEASES),
                            pointer: true,
                        });
                    }
                    let done_lbl = match lang {
                        Language::ZhCn => "关闭",
                        Language::EnUs => "Close",
                    };
                    let done_w = scale(78, dpi);
                    let done_r = rect_xywh(inner_x + inner_w - done_w, foot_btn_y, done_w, btn_h);
                    let done_hov = !alert_on_top && hovered_hit == Some(hits.len());
                    draw_button(
                        &mut canvas,
                        done_r,
                        done_lbl,
                        BtnKind::Secondary,
                        done_hov,
                        &pal,
                        dpi,
                        bw,
                        f_meta,
                        f_body,
                    );
                    if !alert_on_top {
                        hits.push(HitZone {
                            rect: done_r,
                            action: HitAction::CloseOverlay,
                            pointer: true,
                        });
                    }
                }
            }
        }

        // Topmost Alert / Confirmation Floating Card
        st.alert_card_rect = None;
        if let Some(ref alert) = st.alert {
            // Add subtle extra scrim if stacked over an overlay, or full scrim over main UI
            canvas.dim_rect(
                rc,
                pal.scrim,
                if st.overlay.is_some() { 0.28 } else { pal.scrim_alpha },
            );

            let pad = scale(22, dpi);
            let cw = scale(420, dpi).min((width - scale(48, dpi)).max(scale(300, dpi)));
            let icon_d = scale(36, dpi);
            let text_w = cw - pad * 2 - icon_d - scale(14, dpi);
            let title_h = measure_wrapped_text_height(hwnd, &alert.title, text_w, f_title);
            let body_h = measure_wrapped_text_height(hwnd, &alert.body, text_w, f_meta)
                .min(scale(220, dpi));
            let content_h = (pad + title_h + scale(8, dpi) + body_h).max(pad + icon_d) + scale(20, dpi);
            let footer_h = scale(56, dpi);
            let ch = content_h + footer_h;
            let cx = (width - cw) / 2;
            let cy = ((height - ch) / 2).max(scale(16, dpi));
            let card = rect_xywh(cx, cy, cw, ch);
            st.alert_card_rect = Some(card);

            let card_rad = scale_f(14.0, dpi);
            canvas.draw_drop_shadow(
                card,
                card_rad,
                scale_f(28.0, dpi),
                scale_f(10.0, dpi),
                pal.shadow_alpha,
            );
            canvas.fill_round_rect(card, card_rad, pal.overlay_bg, Some((pal.border, bw)));

            let footer_y = cy + content_h;
            let f_pad = scale(1, dpi);
            canvas.fill_round_rect(
                RECT {
                    left: card.left + f_pad,
                    top: footer_y,
                    right: card.right - f_pad,
                    bottom: card.bottom - f_pad,
                },
                card_rad - 1.0,
                pal.overlay_footer_bg,
                None,
            );
            canvas.fill_rect(
                RECT {
                    left: card.left + f_pad,
                    top: footer_y,
                    right: card.right - f_pad,
                    bottom: footer_y + scale(12, dpi),
                },
                pal.overlay_footer_bg,
            );
            canvas.fill_rect(
                RECT {
                    left: card.left + f_pad,
                    top: footer_y,
                    right: card.right - f_pad,
                    bottom: footer_y + div_px,
                },
                pal.border,
            );

            let (badge_bg, glyph_col) = match alert.kind {
                AlertKind::Warning => (pal.warn_soft, pal.orange),
                AlertKind::Danger => (pal.danger_soft, pal.danger),
            };
            let icx = (cx + pad) as f32 + icon_d as f32 * 0.5;
            let icy = (cy + pad) as f32 + icon_d as f32 * 0.5;
            canvas.fill_circle(icx, icy, icon_d as f32 * 0.5, badge_bg, None);
            canvas.draw_text(
                "!",
                rect_xywh(cx + pad, cy + pad, icon_d, icon_d),
                f_brand,
                glyph_col,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );

            let tx = cx + pad + icon_d + scale(14, dpi);
            canvas.draw_text(
                &alert.title,
                RECT {
                    left: tx,
                    top: cy + pad,
                    right: card.right - pad,
                    bottom: cy + pad + title_h + scale(2, dpi),
                },
                f_title,
                pal.text,
                DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL,
            );
            canvas.draw_text(
                &alert.body,
                RECT {
                    left: tx,
                    top: cy + pad + title_h + scale(8, dpi),
                    right: card.right - pad,
                    bottom: footer_y - scale(14, dpi),
                },
                f_meta,
                pal.text_muted,
                DT_LEFT | DT_WORDBREAK | DT_EDITCONTROL,
            );

            let btn_h = scale(32, dpi);
            let btn_y = footer_y + (footer_h - btn_h) / 2;
            let btn_w = scale(90, dpi);
            let ok_r = rect_xywh(card.right - pad - btn_w, btn_y, btn_w, btn_h);

            if let Some(ref cancel_lbl) = alert.cancel_label {
                let cancel_r = rect_xywh(ok_r.left - scale(10, dpi) - btn_w, btn_y, btn_w, btn_h);
                let c_hov = hovered_hit == Some(hits.len());
                draw_button(
                    &mut canvas,
                    cancel_r,
                    cancel_lbl,
                    BtnKind::Secondary,
                    c_hov,
                    &pal,
                    dpi,
                    bw,
                    f_meta,
                    f_body,
                );
                hits.push(HitZone {
                    rect: cancel_r,
                    action: HitAction::AlertCancel,
                    pointer: true,
                });
            }

            let ok_hov = hovered_hit == Some(hits.len());
            draw_button(
                &mut canvas,
                ok_r,
                &alert.confirm_label,
                alert.confirm_kind,
                ok_hov,
                &pal,
                dpi,
                bw,
                f_meta,
                f_body,
            );
            hits.push(HitZone {
                rect: ok_r,
                action: HitAction::AlertConfirm,
                pointer: true,
            });
        }

        st.hits = hits;
        st.cards = cards;
    });

    canvas.blit_to(hdc);
    let _ = DeleteObject(HGDIOBJ(f_filename.0));
    let _ = DeleteObject(HGDIOBJ(f_brand.0));
    let _ = DeleteObject(HGDIOBJ(f_heading.0));
    let _ = DeleteObject(HGDIOBJ(f_title.0));
    let _ = DeleteObject(HGDIOBJ(f_body.0));
    let _ = DeleteObject(HGDIOBJ(f_meta.0));
    let _ = DeleteObject(HGDIOBJ(f_badge.0));

    let _ = EndPaint(hwnd, &ps);
}

// ---------------------------------------------------------------------------
// Menus & Quit Confirmation
// ---------------------------------------------------------------------------

unsafe fn show_tray_popup_menu(hwnd: HWND) {
    let lang = APP_STATE.with(|c| {
        c.borrow()
            .as_ref()
            .map(|st| st.snapshot.config.language)
            .unwrap_or(Language::ZhCn)
    });
    let s = tr(lang);
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };

    let add_item = |id: usize, text: &str| {
        let w = to_wide(text);
        let _ = AppendMenuW(menu, MF_STRING, id, PCWSTR(w.as_ptr()));
    };
    add_item(CMD_TRAY_SHOW, s.tray_show);
    add_item(CMD_TRAY_NEW, s.btn_new_download);
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    add_item(CMD_TRAY_PAUSE_ALL, s.btn_pause_all);
    add_item(CMD_TRAY_RESUME_ALL, s.btn_resume_all);
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    add_item(CMD_TRAY_QUIT, s.tray_quit);

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        Some(0),
        hwnd,
        None,
    )
    .0 as usize;
    let _ = DestroyMenu(menu);

    match cmd {
        CMD_TRAY_SHOW => restore_main_window(hwnd),
        CMD_TRAY_NEW => {
            restore_main_window(hwnd);
            open_add_overlay(hwnd, None);
        }
        CMD_TRAY_PAUSE_ALL => {
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.manager.pause_all();
                    st.snapshot = st.manager.snapshot();
                }
            });
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        CMD_TRAY_RESUME_ALL => {
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.manager.resume_all();
                    st.snapshot = st.manager.snapshot();
                }
            });
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        CMD_TRAY_QUIT => request_app_quit(hwnd),
        _ => {}
    }
}

unsafe fn show_card_context_menu(hwnd: HWND, task_id: TaskId) {
    let maybe_info = APP_STATE.with(|c| {
        let b = c.borrow();
        let st = b.as_ref()?;
        let task = st.manager.get_task(task_id)?;
        Some((task, st.snapshot.config.language))
    });
    let Some((task, lang)) = maybe_info else {
        return;
    };
    let s = tr(lang);
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };

    let add_item = |id: usize, text: &str| {
        let w = to_wide(text);
        let _ = AppendMenuW(menu, MF_STRING, id, PCWSTR(w.as_ptr()));
    };

    if matches!(task.status, TaskStatus::Completed) {
        add_item(CMD_CTX_OPEN, s.btn_open);
    }
    add_item(CMD_CTX_REVEAL, s.btn_reveal);
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    add_item(CMD_CTX_COPY_URL, s.btn_copy_url);
    if !matches!(task.status, TaskStatus::Completed) && !task.is_torrent() {
        add_item(CMD_CTX_UPDATE_URL, s.menu_update_url);
    }
    if task.is_media() || (matches!(task.status, TaskStatus::Failed(_)) && !task.is_torrent()) {
        add_item(CMD_CTX_OPEN_IN_BROWSER, s.menu_open_in_browser);
    }
    if matches!(task.status, TaskStatus::Failed(_)) {
        add_item(CMD_CTX_VIEW_ERROR, s.menu_view_error);
    }
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    add_item(CMD_CTX_DELETE_RECORD, s.menu_delete_record);
    if matches!(task.status, TaskStatus::Completed) && task.final_path.exists() {
        add_item(CMD_CTX_DELETE_FILE, s.menu_delete_with_file);
    }

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        Some(0),
        hwnd,
        None,
    )
    .0 as usize;
    let _ = DestroyMenu(menu);

    match cmd {
        CMD_CTX_OPEN => open_file(&task.final_path),
        CMD_CTX_REVEAL => reveal_task_in_folder(&task),
        CMD_CTX_COPY_URL => write_clipboard_text(hwnd, &task.url),
        CMD_CTX_UPDATE_URL => open_update_url_overlay(hwnd, task_id),
        CMD_CTX_OPEN_IN_BROWSER => {
            if task.url.starts_with("http://") || task.url.starts_with("https://") {
                open_url(&task.url);
            }
        }
        CMD_CTX_VIEW_ERROR => {
            if let TaskStatus::Failed(ref err) = task.status {
                open_alert_overlay(
                    hwnd,
                    AlertOverlay {
                        kind: AlertKind::Warning,
                        title: task.filename.clone(),
                        body: format!("{err}\n\nURL: {}", task.url),
                        confirm_label: s.btn_close.to_string(),
                        cancel_label: None,
                        confirm_kind: BtnKind::Primary,
                        default_confirm: true,
                        action: AlertAction::None,
                    },
                );
            }
        }
        CMD_CTX_DELETE_RECORD => {
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    let _ = st.manager.remove(task_id, false);
                    st.snapshot = st.manager.snapshot();
                }
            });
            let _ = InvalidateRect(Some(hwnd), None, false);
        }
        CMD_CTX_DELETE_FILE => {
            open_alert_overlay(
                hwnd,
                AlertOverlay {
                    kind: AlertKind::Danger,
                    title: s.confirm_delete_file_title.to_string(),
                    body: s.confirm_delete_file_msg.to_string(),
                    confirm_label: s.btn_delete.to_string(),
                    cancel_label: Some(s.btn_cancel.to_string()),
                    confirm_kind: BtnKind::Danger,
                    default_confirm: false,
                    action: AlertAction::DeleteTaskWithFile(task_id),
                },
            );
        }
        _ => {}
    }
}

unsafe fn request_app_quit(hwnd: HWND) {
    let active_and_lang = APP_STATE.with(|c| {
        c.borrow()
            .as_ref()
            .map(|st| (st.manager.has_active_tasks(), st.snapshot.config.language))
    });
    if let Some((true, lang)) = active_and_lang {
        let s = tr(lang);
        restore_main_window(hwnd);
        open_alert_overlay(
            hwnd,
            AlertOverlay {
                kind: AlertKind::Warning,
                title: s.confirm_quit_title.to_string(),
                body: s.confirm_quit_message.to_string(),
                confirm_label: s.btn_quit_confirm.to_string(),
                cancel_label: Some(s.btn_cancel.to_string()),
                confirm_kind: BtnKind::Danger,
                default_confirm: false,
                action: AlertAction::QuitApp,
            },
        );
        return;
    }
    let _ = DestroyWindow(hwnd);
}

// ---------------------------------------------------------------------------
// Single Unified Main Window Procedure
// ---------------------------------------------------------------------------

unsafe extern "system" fn main_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            let themed = APP_STATE.with(|c| {
                let Ok(b) = c.try_borrow() else {
                    return None;
                };
                let st = b.as_ref()?;
                let pal = Palette::for_theme(st.dark_mode);
                let brush = if st.dark_mode {
                    st.edit_dark_brush
                } else {
                    st.edit_light_brush
                };
                Some((pal.input_bg, pal.text, brush))
            });
            if let Some((bg_col, text_col, brush)) = themed {
                let hdc = HDC(wparam.0 as *mut std::ffi::c_void);
                SetTextColor(hdc, text_col);
                SetBkColor(hdc, bg_col);
                return LRESULT(brush.0 as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            if id == ID_ADD_URL && code == windows::Win32::UI::WindowsAndMessaging::EN_CHANGE {
                refresh_add(hwnd);
                return LRESULT(0);
            }
            if id == ID_SEARCH && code == windows::Win32::UI::WindowsAndMessaging::EN_CHANGE {
                let search = get_control_text(hwnd, ID_SEARCH);
                APP_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        st.query = search.trim().to_lowercase();
                        st.search = search;
                        st.scroll_y = 0;
                        st.hovered_hit = None;
                    }
                });
                let _ = InvalidateRect(Some(hwnd), None, false);
                return LRESULT(0);
            }
            if code == EN_SETFOCUS || code == EN_KILLFOCUS {
                let changed = APP_STATE.with(|c| {
                    let Ok(mut b) = c.try_borrow_mut() else {
                        return false;
                    };
                    let Some(st) = b.as_mut() else {
                        return false;
                    };
                    let next = if code == EN_SETFOCUS {
                        Some(id)
                    } else if st.focused_edit == Some(id) {
                        None
                    } else {
                        st.focused_edit
                    };
                    if next != st.focused_edit {
                        st.focused_edit = next;
                        true
                    } else {
                        false
                    }
                });
                if changed {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_PAINT => {
            paint_main_window(hwnd);
            LRESULT(0)
        }
        WM_GETMINMAXINFO if lparam.0 != 0 => {
            let dpi = GetDpiForWindow(hwnd).max(96);
            let limits = &mut *(lparam.0 as *mut MINMAXINFO);
            // Leave room for the fixed sidebar, toolbar and 446-DIP add dialog.
            limits.ptMinTrackSize.x = scale(744, dpi);
            limits.ptMinTrackSize.y = scale(522, dpi);
            LRESULT(0)
        }
        WM_DPICHANGED if lparam.0 != 0 => {
            let dpi = (wparam.0 as u32 & 0xffff).max(96);
            let rect = *(lparam.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, rect.left, rect.top,
                rect.right - rect.left, rect.bottom - rect.top, SWP_NOZORDER | SWP_NOACTIVATE);
            rescale_edit_font(dpi);
            sync_active_edits_layout(hwnd);
            refresh_window_icons(hwnd, dpi);
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_SIZE => {
            sync_active_edits_layout(hwnd);
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (need_track, changed) = APP_STATE.with(|c| {
                let Ok(mut b) = c.try_borrow_mut() else {
                    return (false, false);
                };
                let Some(st) = b.as_mut() else {
                    return (false, false);
                };
                let need_track = !st.tracking_mouse;
                if need_track {
                    st.tracking_mouse = true;
                }
                let next_hov = st
                    .hits
                    .iter()
                    .position(|h| h.pointer && pt_in_rect(x, y, h.rect));
                let changed = next_hov != st.hovered_hit;
                if changed {
                    st.hovered_hit = next_hov;
                }
                (need_track, changed)
            });
            if need_track {
                request_mouse_leave(hwnd);
            }
            if changed {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let changed = APP_STATE.with(|c| {
                let Ok(mut b) = c.try_borrow_mut() else {
                    return false;
                };
                let Some(st) = b.as_mut() else {
                    return false;
                };
                st.tracking_mouse = false;
                st.hovered_hit.take().is_some()
            });
            if changed {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() && ScreenToClient(hwnd, &mut pt).into() {
                    let over_ptr = APP_STATE.with(|c| {
                        c.try_borrow()
                            .ok()
                            .and_then(|b| {
                                b.as_ref().map(|st| {
                                    st.hits
                                        .iter()
                                        .any(|h| h.pointer && pt_in_rect(pt.x, pt.y, h.rect))
                                })
                            })
                            .unwrap_or(false)
                    });
                    if over_ptr {
                        if let Ok(hand) = LoadCursorW(None, IDC_HAND) {
                            SetCursor(Some(hand));
                            return LRESULT(1);
                        }
                    }
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_SETTINGCHANGE => {
            let changed = APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    if st.snapshot.config.theme == ThemeMode::System {
                        let next_dark = resolve_dark_mode(ThemeMode::System);
                        if next_dark != st.dark_mode {
                            st.dark_mode = next_dark;
                            return Some(next_dark);
                        }
                    }
                }
                None
            });
            if let Some(dark) = changed {
                apply_window_theme(hwnd, dark);
                let edits: Vec<HWND> = APP_STATE.with(|c| {
                    c.borrow()
                        .as_ref()
                        .map(|st| st.active_edits.iter().map(|e| e.hwnd).collect())
                        .unwrap_or_default()
                });
                for ed in edits {
                    apply_edit_theme(ed, dark);
                }
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_APP_SHOW => {
            restore_main_window(hwnd);
            LRESULT(0)
        }
        WM_DROPFILES => {
            let hdrop = HDROP(wparam.0 as *mut std::ffi::c_void);
            let count = DragQueryFileW(hdrop, u32::MAX, None);
            let mut dropped_torrents = Vec::new();
            for idx in 0..count {
                let len = DragQueryFileW(hdrop, idx, None);
                if len > 0 {
                    let mut buf = vec![0u16; (len + 1) as usize];
                    let copied = DragQueryFileW(hdrop, idx, Some(&mut buf));
                    if copied > 0 {
                        let path_str = String::from_utf16_lossy(&buf[..copied as usize]);
                        if path_str.to_ascii_lowercase().ends_with(".torrent") {
                            dropped_torrents.push(path_str);
                        }
                    }
                }
            }
            DragFinish(hdrop);
            if !dropped_torrents.is_empty() {
                let joined = dropped_torrents.join("\n");
                APP_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        let _ = st.manager.add_batch_urls(&joined, None, None, None);
                        st.snapshot = st.manager.snapshot();
                    }
                });
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            if lparam.0 != 0 {
                let cds = &*(lparam.0 as *const COPYDATASTRUCT);
                if cds.dwData == COPYDATA_ADD_URLS && !cds.lpData.is_null() && cds.cbData >= 2 {
                    let u16_len = (cds.cbData as usize) / 2;
                    let slice = std::slice::from_raw_parts(cds.lpData as *const u16, u16_len);
                    let raw = String::from_utf16_lossy(slice)
                        .trim_end_matches('\0')
                        .to_string();
                    APP_STATE.with(|c| {
                        if let Some(st) = c.borrow_mut().as_mut() {
                            let _ = st.manager.add_batch_urls(&raw, None, None, None);
                            st.snapshot = st.manager.snapshot();
                        }
                    });
                    restore_main_window(hwnd);
                }
            }
            LRESULT(1)
        }
        WM_APP_UPDATE => {
            use windows::Win32::UI::WindowsAndMessaging::{
                MessageBoxW, IDYES, MB_ICONINFORMATION, MB_OK, MB_YESNO,
            };
            let info = APP_STATE.with(|c| {
                c.borrow()
                    .as_ref()
                    .map(|st| (st.manager.clone(), st.updater.clone()))
            });
            if let Some((manager, updater)) = info {
                updater.drain(&manager, |message, ask| {
                    let title = to_wide(localized(
                        manager.config().language,
                        "BoltDL 软件更新",
                        "BoltDL Update",
                    ));
                    let text = to_wide(message);
                    let buttons = if ask { MB_YESNO } else { MB_OK };
                    MessageBoxW(
                        Some(hwnd),
                        PCWSTR(text.as_ptr()),
                        PCWSTR(title.as_ptr()),
                        buttons | MB_ICONINFORMATION,
                    ) == IDYES
                });
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_APP_REFRESH => {
            let manager = APP_STATE.with(|c| c.borrow().as_ref().map(|st| st.manager.clone()));
            if let Some(manager) = manager {
                crate::picker::drain(&manager, |request, zh| picker::show(hwnd, request, zh));
            }
            let (new_tip, need_anim, was_anim) = APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.snapshot = st.manager.snapshot();
                    let need = st
                        .snapshot
                        .tasks
                        .iter()
                        .any(|t| t.is_indeterminate_progress());
                    let was = st.anim_timer_on;
                    let tip = if st.snapshot.active_count > 0 {
                        format!("BoltDL · ↓ {}", format_speed(st.snapshot.total_speed_bps))
                    } else {
                        "BoltDL".to_string()
                    };
                    let changed_tip = if tip != st.last_tray_tip {
                        st.last_tray_tip = tip.clone();
                        Some(tip)
                    } else {
                        None
                    };
                    return (changed_tip, need, was);
                }
                (None, false, false)
            });
            let visible = IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool();
            let want_timer = need_anim && visible;
            if want_timer && !was_anim {
                let _ = SetTimer(Some(hwnd), TIMER_ANIM, 60, None);
                APP_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        st.anim_timer_on = true;
                    }
                });
            } else if !want_timer && was_anim {
                let _ = KillTimer(Some(hwnd), TIMER_ANIM);
                APP_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        st.anim_timer_on = false;
                    }
                });
            }
            if let Some(tip) = new_tip {
                update_tray_tooltip(hwnd, &tip);
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_ANIM {
                let visible = IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool();
                let need_anim = APP_STATE.with(|c| {
                    c.borrow()
                        .as_ref()
                        .is_some_and(|st| st.snapshot.tasks.iter().any(|t| t.is_indeterminate_progress()))
                });
                if !visible || !need_anim {
                    let _ = KillTimer(Some(hwnd), TIMER_ANIM);
                    APP_STATE.with(|c| {
                        if let Some(st) = c.borrow_mut().as_mut() {
                            st.anim_timer_on = false;
                        }
                    });
                } else {
                    let _ = InvalidateRect(Some(hwnd), None, false);
                }
            }
            LRESULT(0)
        }
        WM_APP_TRAY => {
            let mouse_msg = (lparam.0 & 0xFFFF) as u32;
            match mouse_msg {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => restore_main_window(hwnd),
                WM_RBUTTONUP => show_tray_popup_menu(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as i32;
            let scrolled_settings = APP_STATE.with(|c| {
                let mut b = c.borrow_mut();
                let Some(st) = b.as_mut() else {
                    return false;
                };
                if st.alert.is_some() || st.overlay.is_some() {
                    return false;
                }
                match st.view {
                    ActiveView::Tasks => {
                        st.scroll_y = (st.scroll_y - delta / 2).clamp(0, st.max_scroll_y);
                        false
                    }
                    ActiveView::Settings => {
                        let next = (st.settings_scroll_y - delta / 2)
                            .clamp(0, st.settings_max_scroll_y);
                        let changed = next != st.settings_scroll_y;
                        st.settings_scroll_y = next;
                        changed
                    }
                }
            });
            if scrolled_settings {
                sync_active_edits_layout(hwnd);
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let maybe_task = APP_STATE.with(|c| {
                let b = c.borrow();
                let st = b.as_ref()?;
                if st.alert.is_some() || st.overlay.is_some() || st.view != ActiveView::Tasks {
                    return None;
                }
                if st.hits.iter().any(|h| pt_in_rect(x, y, h.rect)) {
                    return None;
                }
                let card_id = st
                    .cards
                    .iter()
                    .find(|card| pt_in_rect(x, y, card.rect))
                    .map(|card| card.id)?;
                st.manager.get_task(card_id)
            });
            if let Some(task) = maybe_task {
                if matches!(task.status, TaskStatus::Completed) {
                    open_file(&task.final_path);
                } else {
                    reveal_task_in_folder(&task);
                }
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let card_id = APP_STATE.with(|c| {
                c.borrow().as_ref().and_then(|st| {
                    if st.alert.is_some() || st.overlay.is_some() || st.view != ActiveView::Tasks {
                        return None;
                    }
                    st.cards
                        .iter()
                        .find(|card| pt_in_rect(x, y, card.rect))
                        .map(|card| card.id)
                })
            });
            if let Some(id) = card_id {
                show_card_context_menu(hwnd, id);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (action, scrim_click) = APP_STATE.with(|c| {
                let b = c.borrow();
                let Some(st) = b.as_ref() else {
                    return (None, 0u8);
                };
                if let Some(h) = st.hits.iter().find(|h| pt_in_rect(x, y, h.rect)) {
                    return (Some(h.action), 0u8);
                }
                if let Some(ar) = st.alert_card_rect {
                    if !pt_in_rect(x, y, ar) {
                        return (None, 1u8); // clicked scrim outside alert
                    }
                } else if let Some(or) = st.overlay_card_rect {
                    if !pt_in_rect(x, y, or) {
                        return (None, 2u8); // clicked scrim outside overlay
                    }
                }
                (None, 0u8)
            });

            if let Some(act) = action {
                match act {
                    HitAction::AlertConfirm => dismiss_alert_overlay(hwnd, true),
                    HitAction::AlertCancel => dismiss_alert_overlay(hwnd, false),
                    HitAction::CloseOverlay => close_overlay(hwnd),
                    HitAction::NewDownload => open_add_overlay(hwnd, None),
                    HitAction::OpenAbout => open_about_overlay(hwnd),
                    HitAction::OpenGitHub => open_url(GITHUB_REPO_URL),
                    HitAction::CheckUpdates => {
                        APP_STATE.with(|c| {
                            if let Some(st) = c.borrow().as_ref() {
                                st.updater.check(&st.manager, true);
                            }
                        });
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    HitAction::ToggleSettings => {
                        let currently_settings = APP_STATE.with(|c| {
                            c.borrow()
                                .as_ref()
                                .is_some_and(|st| st.view == ActiveView::Settings)
                        });
                        if currently_settings {
                            close_settings_view(hwnd);
                        } else {
                            open_settings_view(hwnd);
                        }
                    }
                    HitAction::FocusField(fid) => {
                        if let Ok(ed) = GetDlgItem(Some(hwnd), fid as i32) {
                            let _ = SetFocus(Some(ed));
                        }
                    }
                    HitAction::FormBtn(bid) => handle_form_button(hwnd, bid),
                    HitAction::SettingsChoice(cid) => {
                        APP_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                match cid {
                                    ID_SET_THEME_SYSTEM => st.settings_form.theme = ThemeMode::System,
                                    ID_SET_THEME_LIGHT => st.settings_form.theme = ThemeMode::Light,
                                    ID_SET_THEME_DARK => st.settings_form.theme = ThemeMode::Dark,
                                    ID_SET_CLOSE_MIN => st.settings_form.minimize_to_tray = true,
                                    ID_SET_CLOSE_QUIT => st.settings_form.minimize_to_tray = false,
                                    ID_SET_ZH => st.settings_form.language = Language::ZhCn,
                                    ID_SET_EN => st.settings_form.language = Language::EnUs,
                                    ID_SET_BRIDGE_TOGGLE => {
                                        st.settings_form.browser_bridge_enabled =
                                            !st.settings_form.browser_bridge_enabled;
                                    }
                                    _ => {}
                                }
                            }
                        });
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    HitAction::Tab(t) => {
                        let leaving_settings = APP_STATE.with(|c| {
                            c.borrow()
                                .as_ref()
                                .is_some_and(|st| st.view == ActiveView::Settings)
                        });
                        if leaving_settings {
                            close_settings_view(hwnd);
                        }
                        APP_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                st.view = ActiveView::Tasks;
                                st.filter = t;
                                st.scroll_y = 0;
                                st.hovered_hit = None;
                            }
                        });
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    HitAction::Open(id) => {
                        // Drop APP_STATE borrow before ShellExecuteW so reentrant WM_APP_REFRESH cannot panic.
                        let path = APP_STATE.with(|c| {
                            c.borrow()
                                .as_ref()
                                .and_then(|st| st.manager.get_task(id))
                                .map(|t| t.final_path)
                        });
                        if let Some(path) = path {
                            open_file(&path);
                        }
                    }
                    HitAction::Reveal(id) => {
                        let task = APP_STATE.with(|c| {
                            c.borrow()
                                .as_ref()
                                .and_then(|st| st.manager.get_task(id))
                        });
                        if let Some(task) = task {
                            reveal_task_in_folder(&task);
                        }
                    }
                    other => {
                        let theme_changed = APP_STATE.with(|c| {
                            let mut changed_dark = None;
                            if let Some(st) = c.borrow_mut().as_mut() {
                                match other {
                                    HitAction::ToggleTheme => {
                                        let next = st.manager.toggle_theme(st.dark_mode);
                                        st.dark_mode = resolve_dark_mode(next);
                                        if st.view == ActiveView::Settings {
                                            st.settings_form.theme = next;
                                        }
                                        changed_dark = Some(st.dark_mode);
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
                                    _ => {}
                                }
                                st.snapshot = st.manager.snapshot();
                            }
                            changed_dark
                        });
                        if let Some(dark) = theme_changed {
                            apply_window_theme(hwnd, dark);
                            let edits: Vec<HWND> = APP_STATE.with(|c| {
                                c.borrow()
                                    .as_ref()
                                    .map(|st| st.active_edits.iter().map(|e| e.hwnd).collect())
                                    .unwrap_or_default()
                            });
                            for ed in edits {
                                apply_edit_theme(ed, dark);
                            }
                        }
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                }
            } else if scrim_click == 1 {
                dismiss_alert_overlay(hwnd, false);
            } else if scrim_click == 2 {
                close_overlay(hwnd);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let has_modal = APP_STATE.with(|c| {
                c.borrow()
                    .as_ref()
                    .is_some_and(|st| st.alert.is_some() || st.overlay.is_some())
            });
            let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
            if ctrl && !has_modal {
                match wparam.0 as u8 as char {
                    'N' => open_add_overlay(hwnd, None),
                    'V' => {
                        let clip = read_clipboard_text(hwnd).and_then(|r| extract_http_urls(&r));
                        open_add_overlay(hwnd, clip);
                    }
                    'L' => {
                        APP_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                st.manager.toggle_language();
                                st.snapshot = st.manager.snapshot();
                            }
                        });
                        if let Ok(search) = GetDlgItem(Some(hwnd), ID_SEARCH as i32) {
                            let lang = APP_STATE
                                .with(|c| c.borrow().as_ref().unwrap().snapshot.config.language);
                            set_edit_cue_banner(search, search_hint(lang));
                        }
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    'T' => {
                        let next_dark = APP_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                let next = st.manager.toggle_theme(st.dark_mode);
                                st.dark_mode = resolve_dark_mode(next);
                                st.snapshot = st.manager.snapshot();
                                Some(st.dark_mode)
                            } else {
                                None
                            }
                        });
                        if let Some(dark) = next_dark {
                            apply_window_theme(hwnd, dark);
                        }
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    _ => {}
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let decision =
                APP_STATE.with(|c| c.borrow().as_ref().map(|st| st.manager.close_decision()));
            match decision {
                Some(CloseDecision::Minimize) => {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                _ => request_app_quit(hwnd),
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(Some(hwnd), TIMER_ANIM);
            remove_tray_icon(hwnd);
            destroy_active_edits();
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().take() {
                    st.manager.shutdown();
                }
            });
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// Intercepts Esc / Tab / Enter / Ctrl+A cleanly for embedded Settings & in-window Overlays.
unsafe fn handle_form_key_event(main_hwnd: HWND, msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN {
        return false;
    }
    let vk = msg.wParam.0 as u16;
    let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
    let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;

    if let Ok(search) = GetDlgItem(Some(main_hwnd), ID_SEARCH as i32) {
        if ctrl && vk == b'F' as u16 && IsWindowVisible(search).as_bool() {
            let _ = SetFocus(Some(search));
            SendMessageW(search, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            return true;
        }
        if vk == VK_ESCAPE.0 && GetFocus() == search {
            let _ = SetWindowTextW(search, w!(""));
            let _ = SetFocus(Some(main_hwnd));
            return true;
        }
    }
    if ctrl && vk == b'A' as u16 {
        let focused = GetFocus();
        let is_our_edit = APP_STATE.with(|c| {
            c.borrow()
                .as_ref()
                .is_some_and(|st| st.active_edits.iter().any(|e| e.hwnd == focused))
        });
        if is_our_edit {
            SendMessageW(focused, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            return true;
        }
    }

    if vk == VK_ESCAPE.0 {
        let state_flag = APP_STATE.with(|c| {
            let b = c.borrow();
            let Some(st) = b.as_ref() else { return 0u8 };
            if st.alert.is_some() {
                1
            } else if st.overlay.is_some() {
                2
            } else if st.view == ActiveView::Settings {
                3
            } else {
                0
            }
        });
        match state_flag {
            1 => {
                dismiss_alert_overlay(main_hwnd, false);
                return true;
            }
            2 => {
                close_overlay(main_hwnd);
                return true;
            }
            3 => {
                close_settings_view(main_hwnd);
                return true;
            }
            _ => {}
        }
    }

    if vk == VK_TAB.0 {
        let focused = GetFocus();
        let next_ed = APP_STATE.with(|c| {
            let b = c.borrow();
            let st = b.as_ref()?;
            if st.alert.is_some()
                || matches!(st.overlay, Some(OverlayKind::About | OverlayKind::ExtGuide))
                || st.active_edits.is_empty()
            {
                return None;
            }
            let edits: Vec<_> = st
                .active_edits
                .iter()
                .filter(|e| !matches!(st.overlay, Some(OverlayKind::Add)) || st.add_visible(e.id))
                .collect();
            let len = edits.len();
            if len == 0 {
                return None;
            }
            let cur = edits.iter().position(|e| e.hwnd == focused);
            let idx = match cur {
                Some(i) if shift => (i + len - 1) % len,
                Some(i) => (i + 1) % len,
                None => 0,
            };
            Some(edits[idx].hwnd)
        });
        if let Some(ed) = next_ed {
            let _ = SetFocus(Some(ed));
            return true;
        }
    }

    if vk == VK_RETURN.0 {
        let focused = GetFocus();
        let action = APP_STATE.with(|c| {
            let b = c.borrow();
            let st = b.as_ref()?;
            if let Some(ref a) = st.alert {
                return Some((1u8, if a.default_confirm { 1usize } else { 0usize }));
            }
            if st
                .active_edits
                .iter()
                .any(|e| e.hwnd == focused && e.multiline)
            {
                return None; // let Enter insert newline inside multiline URL/Headers edit
            }
            match st.overlay {
                Some(OverlayKind::Add) => Some((2u8, ID_ADD_OK)),
                Some(OverlayKind::UpdateUrl(_)) => Some((2u8, ID_UPD_OK)),
                Some(OverlayKind::About) | Some(OverlayKind::ExtGuide) => None,
                None if st.view == ActiveView::Settings => Some((2u8, ID_SET_OK)),
                None => None,
            }
        });
        match action {
            Some((1, ok)) => {
                dismiss_alert_overlay(main_hwnd, ok == 1);
                return true;
            }
            Some((2, btn_id)) => {
                handle_form_button(main_hwnd, btn_id);
                return true;
            }
            _ => {}
        }
    }

    false
}

unsafe fn refresh_window_icons(hwnd: HWND, dpi: u32) {
    let hinstance = GetModuleHandleW(None).unwrap_or_default().into();
    for (kind, x, y) in [(ICON_SMALL, SM_CXSMICON, SM_CYSMICON), (ICON_BIG, SM_CXICON, SM_CYICON)] {
        let icon = load_app_icon(hinstance, GetSystemMetricsForDpi(x, dpi), GetSystemMetricsForDpi(y, dpi));
        SendMessageW(hwnd, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(icon.0 as isize)));
    }
}

unsafe fn load_app_icon(hinst: HINSTANCE, cx: i32, cy: i32) -> HICON {
    if let Ok(handle) = LoadImageW(
        Some(hinst),
        APP_ICON_RES_ID,
        IMAGE_ICON,
        cx,
        cy,
        LR_DEFAULTSIZE | LR_SHARED,
    ) {
        return HICON(handle.0);
    }
    LoadIconW(Some(hinst), APP_ICON_RES_ID)
        .or_else(|_| LoadIconW(None, IDI_APPLICATION))
        .unwrap_or_default()
}

/// Registers `boltdl://` under HKCU (no admin required) pointing to the currently running `BoltDL.exe`.
/// Ensures even standalone portable `BoltDL.exe` can be woken by the browser extension after first launch.
unsafe fn register_boltdl_url_scheme() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let exe_str = exe.to_string_lossy();
    let set_sz = |subkey: &str, value_name: Option<&str>, data: &str| {
        let sub_w = to_wide(subkey);
        let mut hkey = HKEY::default();
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
        .is_ok()
        {
            let data_w = to_wide(data);
            let bytes = std::slice::from_raw_parts(
                data_w.as_ptr() as *const u8,
                data_w.len() * std::mem::size_of::<u16>(),
            );
            if let Some(vn) = value_name {
                let vn_w = to_wide(vn);
                let _ = RegSetValueExW(hkey, PCWSTR(vn_w.as_ptr()), None, REG_SZ, Some(bytes));
            } else {
                let _ = RegSetValueExW(hkey, PCWSTR::null(), None, REG_SZ, Some(bytes));
            }
            let _ = RegCloseKey(hkey);
        }
    };

    set_sz(r"Software\Classes\boltdl", None, "URL:BoltDL Protocol");
    set_sz(r"Software\Classes\boltdl", Some("URL Protocol"), "");
    set_sz(
        r"Software\Classes\boltdl\DefaultIcon",
        None,
        &format!("\"{exe_str}\",0"),
    );
    set_sz(
        r"Software\Classes\boltdl\shell\open\command",
        None,
        &format!("\"{exe_str}\" \"%1\""),
    );
}

pub fn run(manager: DownloadManager, start_instant: Instant) {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        };
        let _ = InitCommonControlsEx(&icc);

        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let hinstance: HINSTANCE = hinst.into();
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let icon_big = load_app_icon(
            hinstance,
            GetSystemMetrics(SM_CXICON),
            GetSystemMetrics(SM_CYICON),
        );
        let icon_small = load_app_icon(
            hinstance,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
        );

        let main_cls = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            lpfnWndProc: Some(main_wnd_proc),
            hInstance: hinstance,
            hCursor: cursor,
            hIcon: icon_big,
            hIconSm: icon_small,
            lpszClassName: w!("BoltDLMainWindow"),
            ..Default::default()
        };
        RegisterClassExW(&main_cls);

        let sys_dpi = GetDpiForSystem().max(96);
        let init_w = scale(940, sys_dpi);
        let init_h = scale(620, sys_dpi);
        let hwnd = CreateWindowExW(
            Default::default(),
            w!("BoltDLMainWindow"),
            w!("BoltDL"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            init_w,
            init_h,
            None,
            None,
            Some(hinstance),
            None,
        )
        .expect("Failed to create Win32 main window");

        refresh_window_icons(hwnd, GetDpiForWindow(hwnd).max(96));
        let snap = manager.snapshot();
        let dark_mode = resolve_dark_mode(snap.config.theme);
        apply_window_theme(hwnd, dark_mode);
        DragAcceptFiles(hwnd, true);
        let tray = LoadImageW(
            Some(hinstance), TRAY_ICON_RES_ID, IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_SHARED,
        ).map(|h| HICON(h.0)).unwrap_or(icon_small);
        setup_tray_icon(hwnd, tray, "BoltDL");

        let light_pal = Palette::for_theme(false);
        let dark_pal = Palette::for_theme(true);
        let edit_light_brush = CreateSolidBrush(light_pal.input_bg);
        let edit_dark_brush = CreateSolidBrush(dark_pal.input_bg);
        let startup_ms = start_instant.elapsed().as_secs_f64() * 1000.0;
        let init_form = SettingsFormState {
            theme: snap.config.theme,
            minimize_to_tray: snap.config.minimize_to_tray,
            language: snap.config.language,
            browser_bridge_enabled: snap.config.browser_bridge_enabled,
        };
        let hwnd_raw = hwnd.0 as usize;
        let updater = crate::updates::Updater::new(move || {
            let h = HWND(hwnd_raw as *mut std::ffi::c_void);
            let _ = PostMessageW(Some(h), WM_APP_UPDATE, WPARAM(0), LPARAM(0));
        });
        updater.check(&manager, false);
        APP_STATE.with(|c| {
            *c.borrow_mut() = Some(WinAppState {
                updater,
                expanded: false,
                preview: Preview::default(),
                manager: manager.clone(),
                view: ActiveView::Tasks,
                search: String::new(),
                query: String::new(),
                filter: FilterTab::All,
                scroll_y: 0,
                max_scroll_y: 0,
                settings_scroll_y: 0,
                settings_max_scroll_y: 0,
                snapshot: snap,
                hits: Vec::new(),
                hovered_hit: None,
                tracking_mouse: false,
                cards: Vec::new(),
                dark_mode,
                startup_ms,
                overlay: None,
                overlay_card_rect: None,
                ext_guide_status: None,
                ext_path_copied: false,
                alert: None,
                alert_card_rect: None,
                active_edits: Vec::new(),
                edit_font: None,
                focused_edit: None,
                settings_form: init_form,
                edit_light_brush,
                edit_dark_brush,
                last_tray_tip: "BoltDL".to_string(),
                anim_started: std::time::Instant::now(),
                anim_timer_on: false,
            });
        });

        open_search(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        manager
            .runtime_handle()
            .spawn_blocking(|| register_boltdl_url_scheme());

        let bridge = BridgeHandle::start(
            manager.clone(),
            BridgeHooks {
                show_window: Some(Arc::new(move || {
                    let h = HWND(hwnd_raw as *mut std::ffi::c_void);
                    let _ = PostMessageW(Some(h), WM_APP_SHOW, WPARAM(0), LPARAM(0));
                })),
                reveal_path: Some(Arc::new(|path| {
                    reveal_in_folder(&path);
                })),
                open_path: Some(Arc::new(|path| {
                    open_file(&path);
                })),
            },
        );
        let mut rx = manager.subscribe();
        manager.runtime_handle().spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(EngineEvent::SnapshotUpdated)
                    | Ok(EngineEvent::TaskCompleted { .. })
                    | Ok(EngineEvent::TaskFailed { .. })
                    | Ok(EngineEvent::ConfigUpdated)
                    | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                        let h = HWND(hwnd_raw as *mut std::ffi::c_void);
                        let _ = PostMessageW(Some(h), WM_APP_REFRESH, WPARAM(0), LPARAM(0));
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });

        let _ = PostMessageW(Some(hwnd), WM_APP_REFRESH, WPARAM(0), LPARAM(0));
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            if handle_form_key_event(hwnd, &msg) {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        bridge.stop();
        let _ = DeleteObject(HGDIOBJ(edit_light_brush.0));
        let _ = DeleteObject(HGDIOBJ(edit_dark_brush.0));
        CoUninitialize();
    }
}
