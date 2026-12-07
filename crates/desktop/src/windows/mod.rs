#![allow(unsafe_op_in_unsafe_fn)]

use crate::platform::{
    extract_http_urls, format_task_meta, format_task_right_status, open_file,
    reveal_task_in_folder, truncate_middle, FilterTab,
};
use boltdl_core::{
    format_speed, parse_header_lines, theme_button_label, tr, CloseDecision, DownloadManager,
    DownloadTask, EngineEvent, EngineSnapshot, Language, TaskId, TaskStatus, ThemeMode,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Instant;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, COLORREF, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM,
    LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetStockObject,
    InvalidateRect, Polygon, RoundRect, ScreenToClient, SelectObject, SetBkColor, SetBkMode,
    SetTextColor, CLEARTYPE_QUALITY,
    CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FF_SWISS, FW_MEDIUM, FW_NORMAL, FW_SEMIBOLD,
    HBRUSH, HDC, HFONT, HGDIOBJ, HPEN, NULL_PEN, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID,
    SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
    COPYDATASTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::{
    InitCommonControlsEx, SetWindowTheme, EM_SETCUEBANNER, ICC_STANDARD_CLASSES,
    INITCOMMONCONTROLSEX,
};
use windows::Win32::UI::HiDpi::{
    GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetKeyState, VK_CONTROL};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    DragAcceptFiles, DragFinish, DragQueryFileW, FileOpenDialog, IFileOpenDialog,
    Shell_NotifyIconW, FOS_PICKFOLDERS, HDROP, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GetClientRect, GetCursorPos, GetMessageW, GetSystemMetrics,
    GetWindowRect, GetWindowTextLengthW, GetWindowTextW, IsDialogMessageW, IsIconic, LoadCursorW,
    LoadIconW, LoadImageW, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassExW,
    SendMessageW, SetCursor, SetForegroundWindow, SetWindowTextW, ShowWindow, TrackPopupMenu,
    TranslateMessage, BM_GETCHECK, BM_SETCHECK, BS_AUTORADIOBUTTON, BS_DEFPUSHBUTTON,
    BS_PUSHBUTTON, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, ES_AUTOHSCROLL, ES_MULTILINE,
    ES_WANTRETURN, HICON, HMENU, HTCLIENT, IDC_ARROW, IDC_HAND, IDCANCEL, IDI_APPLICATION, IDOK,
    IDYES, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, MB_DEFBUTTON2, MB_ICONQUESTION, MB_ICONWARNING,
    MB_OK, MB_YESNO, MF_SEPARATOR, MF_STRING, MSG, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON,
    SW_HIDE, SW_RESTORE, SW_SHOW, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE,
    WM_COMMAND, WM_COPYDATA, WM_CTLCOLORBTN, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY,
    WM_DROPFILES, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_MOUSEWHEEL,
    WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_SETFONT, WM_SETTINGCHANGE, WM_SIZE, WNDCLASSEXW,
    WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_EX_CLIENTEDGE, WS_EX_DLGMODALFRAME, WS_GROUP,
    WS_OVERLAPPEDWINDOW, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const WM_APP_REFRESH: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const WM_APP_SHOW: u32 = WM_APP + 3;

const TRAY_ICON_ID: u32 = 1;
/// Embedded `.ico` resource ID matching `set_icon_with_id(..., "1")` in `crates/desktop/build.rs`.
const APP_ICON_RES_ID: PCWSTR = PCWSTR(1usize as *const u16);
const COPYDATA_ADD_URLS: usize = 0x424F_4C54;

const CMD_IDOK: usize = IDOK.0 as usize;
const CMD_IDCANCEL: usize = IDCANCEL.0 as usize;

const ID_ADD_URL: usize = 1001;
const ID_ADD_DIR: usize = 1002;
const ID_ADD_BROWSE: usize = 1003;
const ID_ADD_NAME: usize = 1004;
const ID_ADD_THREADS: usize = 1005;
const ID_ADD_OK: usize = 1006;
const ID_ADD_CANCEL: usize = 1007;
const ID_ADD_HEADERS: usize = 1008;
const ID_ADD_TORRENT: usize = 1009;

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
const CMD_CTX_VIEW_ERROR: usize = 5006;
const CMD_CTX_DELETE_RECORD: usize = 5007;
const CMD_CTX_DELETE_FILE: usize = 5008;

const SIDEBAR_W: i32 = 204;
const TOOLBAR_H: i32 = 56;
const CARD_PAD_X: i32 = 18;
const CARD_GAP_Y: i32 = 10;
const CARD_H_ACTIVE: i32 = 106;
const CARD_H_COMPACT: i32 = 86;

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

#[derive(Clone, Copy)]
struct CardZone {
    rect: RECT,
    id: TaskId,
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

struct WinAppState {
    manager: DownloadManager,
    hwnd: HWND,
    app_icon: HICON,
    filter: FilterTab,
    scroll_y: i32,
    max_scroll_y: i32,
    snapshot: EngineSnapshot,
    hits: Vec<HitZone>,
    cards: Vec<CardZone>,
    dark_mode: bool,
    startup_ms: f64,
    add_hwnd: Option<HWND>,
    add_font: Option<HFONT>,
    settings_hwnd: Option<HWND>,
    settings_font: Option<HFONT>,
    update_url_hwnd: Option<HWND>,
    update_url_font: Option<HFONT>,
    update_url_task_id: Option<TaskId>,
    modal_light_bg: HBRUSH,
    modal_light_edit: HBRUSH,
    modal_dark_bg: HBRUSH,
    modal_dark_edit: HBRUSH,
    last_tray_tip: String,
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
    let corner_pref = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &corner_pref as *const _ as *const std::ffi::c_void,
        std::mem::size_of_val(&corner_pref) as u32,
    );
}

unsafe fn center_modal_on_parent(parent: HWND, w_px: i32, h_px: i32) -> (i32, i32) {
    let mut pr = RECT::default();
    if GetWindowRect(parent, &mut pr).is_ok() {
        let px = pr.left + ((pr.right - pr.left) - w_px) / 2;
        let py = pr.top + ((pr.bottom - pr.top) - h_px) / 2;
        (px.max(24), py.max(24))
    } else {
        (CW_USEDEFAULT, CW_USEDEFAULT)
    }
}

unsafe fn apply_control_theme(ctrl: HWND, dark_mode: bool, is_radio: bool) {
    if is_radio {
        if dark_mode {
            // Clear Explorer visual styles on dark-mode radio buttons so WM_CTLCOLORSTATIC
            // renders crisp light text over the dark modal background.
            let _ = SetWindowTheme(ctrl, w!(""), w!(""));
        } else {
            let _ = SetWindowTheme(ctrl, w!("Explorer"), PCWSTR::null());
        }
    } else if dark_mode {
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

unsafe fn handle_modal_theme_msg(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    _lparam: LPARAM,
) -> Option<LRESULT> {
    let (bg_col, edit_col, text_col, bg_brush, edit_brush) = APP_STATE.with(|c| {
        let b = c.borrow();
        let st = b.as_ref()?;
        if st.dark_mode {
            Some((
                rgb(30, 32, 38),
                rgb(40, 43, 52),
                rgb(244, 244, 246),
                st.modal_dark_bg,
                st.modal_dark_edit,
            ))
        } else {
            Some((
                rgb(246, 248, 251),
                rgb(255, 255, 255),
                rgb(24, 26, 32),
                st.modal_light_bg,
                st.modal_light_edit,
            ))
        }
    })?;

    match msg {
        WM_ERASEBKGND => {
            let hdc = HDC(wparam.0 as *mut std::ffi::c_void);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            let _ = FillRect(hdc, &rc, bg_brush);
            Some(LRESULT(1))
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut std::ffi::c_void);
            SetTextColor(hdc, text_col);
            SetBkColor(hdc, bg_col);
            Some(LRESULT(bg_brush.0 as isize))
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut std::ffi::c_void);
            SetTextColor(hdc, text_col);
            SetBkColor(hdc, edit_col);
            Some(LRESULT(edit_brush.0 as isize))
        }
        _ => None,
    }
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
        let Ok(child) =
            windows::Win32::UI::WindowsAndMessaging::GetDlgItem(Some(parent), id as i32)
        else {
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

unsafe fn paint_main_window(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);

    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let width = (rc.right - rc.left).max(1);
    let height = (rc.bottom - rc.top).max(1);
    let dpi = GetDpiForWindow(hwnd).max(96);

    let mem_dc = CreateCompatibleDC(Some(hdc));
    let mem_bmp = CreateCompatibleBitmap(hdc, width, height);
    let old_bmp = SelectObject(mem_dc, HGDIOBJ(mem_bmp.0));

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
        let pal = Palette::for_theme(st.dark_mode);
        let snap = &st.snapshot;
        let lang = snap.config.language;
        let s = tr(lang);
        let mut hits = Vec::new();
        let mut cards = Vec::new();

        let sw = scale(SIDEBAR_W, dpi);
        let th = scale(TOOLBAR_H, dpi);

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
            &format!("v{} · {:.0}ms", env!("CARGO_PKG_VERSION"), st.startup_ms),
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
            let selected = tab == st.filter;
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

        let tasks: Vec<&DownloadTask> = snap
            .tasks
            .iter()
            .filter(|t| st.filter.matches(t))
            .collect();

        if tasks.is_empty() {
            let cy = th + (height - th) / 2 - scale(14, dpi);
            draw_velocity_bolt(
                mem_dc,
                sw + (width - sw - scale(44, dpi)) / 2,
                cy - scale(50, dpi),
                scale(44, dpi),
            );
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
            st.max_scroll_y = 0;
            st.scroll_y = 0;
        } else {
            let pad_x = scale(CARD_PAD_X, dpi);
            let gap_y = scale(CARD_GAP_Y, dpi);
            let card_left = sw + pad_x;
            let card_right = (width - pad_x).max(card_left + scale(260, dpi));

            let mut total_content_h = scale(28, dpi);
            for t in &tasks {
                let seg = t.segments.len() > 1
                    && matches!(t.status, TaskStatus::Downloading | TaskStatus::Paused);
                total_content_h +=
                    scale(if seg { CARD_H_ACTIVE } else { CARD_H_COMPACT }, dpi) + gap_y;
            }
            let view_h = (height - th).max(1);
            st.max_scroll_y = (total_content_h - view_h).max(0);
            st.scroll_y = st.scroll_y.clamp(0, st.max_scroll_y);

            let mut y = th + scale(14, dpi) - st.scroll_y;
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
                    cards.push(CardZone {
                        rect: card_r,
                        id: task.id,
                    });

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

                    let right_s = format_task_right_status(task, lang);
                    let right_col = match &task.status {
                        TaskStatus::Downloading | TaskStatus::Probing => pal.accent,
                        TaskStatus::Queued | TaskStatus::Canceled => pal.text_muted,
                        TaskStatus::Paused => pal.orange,
                        TaskStatus::Completed => pal.green,
                        TaskStatus::Failed(_) => pal.red,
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
                                let sw_px =
                                    (((seg.downloaded as f64 / total as f64) * cw as f64) as i32)
                                        .max(2);
                                let col = if seg.active {
                                    pal.seg_active
                                } else {
                                    pal.seg_done
                                };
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

                    let meta_y = y + scale(if show_seg { 66 } else { 54 }, dpi);
                    let meta_str = format_task_meta(task, lang, 48);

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

        st.hits = hits;
        st.cards = cards;
    });

    let _ = BitBlt(hdc, 0, 0, width, height, Some(mem_dc), 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    let _ = DeleteObject(HGDIOBJ(mem_bmp.0));
    let _ = DeleteDC(mem_dc);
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
    let initial_url =
        prefill.or_else(|| read_clipboard_text(parent).and_then(|r| extract_http_urls(&r)));

    let hinst = GetModuleHandleW(None).unwrap_or_default();
    let dpi = GetDpiForWindow(parent).max(96);
    let w_px = scale(500, dpi);
    let h_px = scale(410, dpi);
    let (mx, my) = center_modal_on_parent(parent, w_px, h_px);
    let title_w = to_wide(s.modal_new_title);

    let Ok(hwnd) = CreateWindowExW(
        WS_EX_DLGMODALFRAME,
        w!("BoltAddModalClass"),
        PCWSTR(title_w.as_ptr()),
        WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
        mx,
        my,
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
    let mk = |class: PCWSTR,
              ex_style: windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE,
              text: &str,
              style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE,
              x: i32,
              y: i32,
              w: i32,
              h: i32,
              id: usize,
              theme_ctrl: bool|
     -> Option<HWND> {
        let tw = to_wide(text);
        let ch = CreateWindowExW(
            ex_style,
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
        SendMessageW(
            ch,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
        if theme_ctrl {
            apply_control_theme(ch, dark_mode, false);
        }
        Some(ch)
    };

    mk(w!("STATIC"), Default::default(), s.label_url, Default::default(), 18, 14, 450, 18, 0, false);
    mk(
        w!("EDIT"),
        WS_EX_CLIENTEDGE,
        initial_url.as_deref().unwrap_or(""),
        WS_TABSTOP
            | WS_VSCROLL
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                (ES_MULTILINE | ES_WANTRETURN) as u32,
            ),
        18,
        36,
        450,
        58,
        ID_ADD_URL,
        true,
    );

    mk(
        w!("STATIC"),
        Default::default(),
        s.label_headers,
        Default::default(),
        18,
        102,
        450,
        18,
        0,
        false,
    );
    mk(
        w!("EDIT"),
        WS_EX_CLIENTEDGE,
        "",
        WS_TABSTOP
            | WS_VSCROLL
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                (ES_MULTILINE | ES_WANTRETURN) as u32,
            ),
        18,
        124,
        450,
        48,
        ID_ADD_HEADERS,
        true,
    );

    mk(
        w!("STATIC"),
        Default::default(),
        s.label_save_dir,
        Default::default(),
        18,
        182,
        450,
        18,
        0,
        false,
    );
    mk(
        w!("EDIT"),
        WS_EX_CLIENTEDGE,
        &cfg.default_dir.to_string_lossy(),
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        204,
        362,
        26,
        ID_ADD_DIR,
        true,
    );
    mk(
        w!("BUTTON"),
        Default::default(),
        s.btn_browse,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
        388,
        203,
        80,
        28,
        ID_ADD_BROWSE,
        true,
    );

    mk(
        w!("STATIC"),
        Default::default(),
        s.label_filename,
        Default::default(),
        18,
        242,
        300,
        18,
        0,
        false,
    );
    if let Some(name_ed) = mk(
        w!("EDIT"),
        WS_EX_CLIENTEDGE,
        "",
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        264,
        300,
        26,
        ID_ADD_NAME,
        true,
    ) {
        set_edit_cue_banner(name_ed, s.placeholder_filename);
    }

    mk(
        w!("STATIC"),
        Default::default(),
        s.label_threads,
        Default::default(),
        332,
        242,
        136,
        18,
        0,
        false,
    );
    mk(
        w!("EDIT"),
        WS_EX_CLIENTEDGE,
        &cfg.default_connections.to_string(),
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        332,
        264,
        136,
        26,
        ID_ADD_THREADS,
        true,
    );

    mk(
        w!("BUTTON"),
        Default::default(),
        s.btn_open_torrent,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
        18,
        316,
        120,
        30,
        ID_ADD_TORRENT,
        true,
    );
    mk(
        w!("BUTTON"),
        Default::default(),
        s.btn_close,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
        284,
        316,
        86,
        30,
        ID_ADD_CANCEL,
        true,
    );
    mk(
        w!("BUTTON"),
        Default::default(),
        s.btn_start,
        WS_TABSTOP
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
        378,
        316,
        90,
        30,
        ID_ADD_OK,
        true,
    );

    let _ = EnableWindow(parent, false);
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.add_hwnd = Some(hwnd);
            st.add_font = Some(font);
        }
    });
}

unsafe fn open_update_url_modal(parent: HWND, task_id: TaskId) {
    let maybe_info = APP_STATE.with(|c| {
        let mut b = c.borrow_mut();
        let st = b.as_mut()?;
        if let Some(old) = st.update_url_hwnd.take() {
            let _ = DestroyWindow(old);
        }
        let task = st.manager.get_task(task_id)?;
        Some((task.url, st.manager.config().language, st.dark_mode))
    });
    let Some((cur_url, lang, dark_mode)) = maybe_info else {
        return;
    };
    let s = tr(lang);
    let prefill = read_clipboard_text(parent)
        .and_then(|r| extract_http_urls(&r))
        .unwrap_or(cur_url);

    let hinst = GetModuleHandleW(None).unwrap_or_default();
    let dpi = GetDpiForWindow(parent).max(96);
    let w_px = scale(480, dpi);
    let h_px = scale(196, dpi);
    let (mx, my) = center_modal_on_parent(parent, w_px, h_px);
    let title_w = to_wide(s.modal_update_url_title);

    let Ok(hwnd) = CreateWindowExW(
        WS_EX_DLGMODALFRAME,
        w!("BoltUpdateUrlModalClass"),
        PCWSTR(title_w.as_ptr()),
        WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
        mx,
        my,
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
    let mk = |class: PCWSTR,
              ex_style: windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE,
              text: &str,
              style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE,
              x: i32,
              y: i32,
              w: i32,
              h: i32,
              id: usize,
              theme_ctrl: bool| {
        let tw = to_wide(text);
        if let Ok(ch) = CreateWindowExW(
            ex_style,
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
            SendMessageW(
                ch,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
            if theme_ctrl {
                apply_control_theme(ch, dark_mode, false);
            }
        }
    };

    mk(
        w!("STATIC"),
        Default::default(),
        s.modal_update_url_prompt,
        Default::default(),
        18,
        16,
        430,
        20,
        0,
        false,
    );
    mk(
        w!("EDIT"),
        WS_EX_CLIENTEDGE,
        &prefill,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        42,
        430,
        28,
        ID_UPD_URL,
        true,
    );
    mk(
        w!("BUTTON"),
        Default::default(),
        s.btn_close,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
        268,
        92,
        86,
        30,
        ID_UPD_CANCEL,
        true,
    );
    mk(
        w!("BUTTON"),
        Default::default(),
        s.btn_save,
        WS_TABSTOP
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
        362,
        92,
        86,
        30,
        ID_UPD_OK,
        true,
    );

    let _ = EnableWindow(parent, false);
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.update_url_hwnd = Some(hwnd);
            st.update_url_font = Some(font);
            st.update_url_task_id = Some(task_id);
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
    let h_px = scale(490, dpi);
    let (mx, my) = center_modal_on_parent(parent, w_px, h_px);
    let title_w = to_wide(s.modal_settings_title);

    let Ok(hwnd) = CreateWindowExW(
        WS_EX_DLGMODALFRAME,
        w!("BoltSettingsModalClass"),
        PCWSTR(title_w.as_ptr()),
        WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
        mx,
        my,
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
    let mk = |class: PCWSTR,
              ex_style: windows::Win32::UI::WindowsAndMessaging::WINDOW_EX_STYLE,
              text: &str,
              style: windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE,
              x: i32,
              y: i32,
              w: i32,
              h: i32,
              id: usize,
              theme_mode: u8|
     -> Option<HWND> {
        let tw = to_wide(text);
        let ch = CreateWindowExW(
            ex_style,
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
        SendMessageW(
            ch,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
        match theme_mode {
            1 => apply_control_theme(ch, dark_mode, false),
            2 => apply_control_theme(ch, dark_mode, true),
            _ => {}
        }
        Some(ch)
    };

    mk(
        w!("STATIC"),
        Default::default(),
        s.label_save_dir,
        Default::default(),
        18,
        14,
        430,
        18,
        0,
        0,
    );
    mk(
        w!("EDIT"),
        WS_EX_CLIENTEDGE,
        &cfg.default_dir.to_string_lossy(),
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        36,
        342,
        26,
        ID_SET_DIR,
        1,
    );
    mk(
        w!("BUTTON"),
        Default::default(),
        s.btn_browse,
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
        368,
        35,
        80,
        28,
        ID_SET_BROWSE,
        1,
    );

    mk(
        w!("STATIC"),
        Default::default(),
        s.label_threads,
        Default::default(),
        18,
        74,
        200,
        18,
        0,
        0,
    );
    mk(
        w!("EDIT"),
        WS_EX_CLIENTEDGE,
        &cfg.default_connections.to_string(),
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        96,
        200,
        26,
        ID_SET_THREADS,
        1,
    );

    mk(
        w!("STATIC"),
        Default::default(),
        s.label_max_concurrent,
        Default::default(),
        238,
        74,
        210,
        18,
        0,
        0,
    );
    mk(
        w!("EDIT"),
        WS_EX_CLIENTEDGE,
        &cfg.max_concurrent_tasks.to_string(),
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        238,
        96,
        210,
        26,
        ID_SET_CONCURRENT,
        1,
    );

    mk(
        w!("STATIC"),
        Default::default(),
        s.label_speed_limit,
        Default::default(),
        18,
        134,
        430,
        18,
        0,
        0,
    );
    mk(
        w!("EDIT"),
        WS_EX_CLIENTEDGE,
        &(cfg.speed_limit_bps / 1024).to_string(),
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        156,
        430,
        26,
        ID_SET_SPEED,
        1,
    );

    mk(
        w!("STATIC"),
        Default::default(),
        s.label_proxy,
        Default::default(),
        18,
        194,
        430,
        18,
        0,
        0,
    );
    if let Some(proxy_ed) = mk(
        w!("EDIT"),
        WS_EX_CLIENTEDGE,
        cfg.proxy_url.as_deref().unwrap_or(""),
        WS_TABSTOP | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(ES_AUTOHSCROLL as u32),
        18,
        216,
        430,
        26,
        ID_SET_PROXY,
        1,
    ) {
        set_edit_cue_banner(proxy_ed, "http://127.0.0.1:7890 / socks5://127.0.0.1:1080");
    }

    mk(
        w!("STATIC"),
        Default::default(),
        s.label_theme,
        Default::default(),
        18,
        254,
        430,
        18,
        0,
        0,
    );
    if let Some(sys_btn) = mk(
        w!("BUTTON"),
        Default::default(),
        s.theme_system,
        WS_GROUP
            | WS_TABSTOP
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
        18,
        278,
        112,
        22,
        ID_SET_THEME_SYSTEM,
        2,
    ) {
        if cfg.theme == ThemeMode::System {
            SendMessageW(sys_btn, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
    }
    if let Some(light_btn) = mk(
        w!("BUTTON"),
        Default::default(),
        s.theme_light,
        WS_TABSTOP
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
        136,
        278,
        90,
        22,
        ID_SET_THEME_LIGHT,
        2,
    ) {
        if cfg.theme == ThemeMode::Light {
            SendMessageW(light_btn, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
    }
    if let Some(dark_btn) = mk(
        w!("BUTTON"),
        Default::default(),
        s.theme_dark,
        WS_TABSTOP
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
        232,
        278,
        90,
        22,
        ID_SET_THEME_DARK,
        2,
    ) {
        if cfg.theme == ThemeMode::Dark {
            SendMessageW(dark_btn, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
    }

    mk(
        w!("STATIC"),
        Default::default(),
        s.label_close_action,
        Default::default(),
        18,
        314,
        430,
        18,
        0,
        0,
    );
    if let Some(c_min) = mk(
        w!("BUTTON"),
        Default::default(),
        s.close_minimize,
        WS_GROUP
            | WS_TABSTOP
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
        18,
        338,
        196,
        22,
        ID_SET_CLOSE_MIN,
        2,
    ) {
        if cfg.minimize_to_tray {
            SendMessageW(c_min, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
    }
    if let Some(c_quit) = mk(
        w!("BUTTON"),
        Default::default(),
        s.close_quit,
        WS_TABSTOP
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
        220,
        338,
        140,
        22,
        ID_SET_CLOSE_QUIT,
        2,
    ) {
        if !cfg.minimize_to_tray {
            SendMessageW(c_quit, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
    }

    mk(
        w!("STATIC"),
        Default::default(),
        s.label_language,
        Default::default(),
        18,
        372,
        120,
        18,
        0,
        0,
    );
    if let Some(zh) = mk(
        w!("BUTTON"),
        Default::default(),
        "简体中文",
        WS_GROUP
            | WS_TABSTOP
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
        18,
        396,
        100,
        22,
        ID_SET_ZH,
        2,
    ) {
        if cfg.language == Language::ZhCn {
            SendMessageW(zh, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
    }
    if let Some(en) = mk(
        w!("BUTTON"),
        Default::default(),
        "English",
        WS_TABSTOP
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_AUTORADIOBUTTON as u32),
        126,
        396,
        90,
        22,
        ID_SET_EN,
        2,
    ) {
        if cfg.language == Language::EnUs {
            SendMessageW(en, BM_SETCHECK, Some(WPARAM(1)), Some(LPARAM(0)));
        }
    }

    mk(
        w!("BUTTON"),
        Default::default(),
        s.btn_close,
        WS_GROUP
            | WS_TABSTOP
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_PUSHBUTTON as u32),
        270,
        400,
        84,
        30,
        ID_SET_CANCEL,
        1,
    );
    mk(
        w!("BUTTON"),
        Default::default(),
        s.btn_save,
        WS_TABSTOP
            | windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(BS_DEFPUSHBUTTON as u32),
        362,
        400,
        86,
        30,
        ID_SET_OK,
        1,
    );

    let _ = EnableWindow(parent, false);
    APP_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.settings_hwnd = Some(hwnd);
            st.settings_font = Some(font);
        }
    });
}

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
            open_add_modal(hwnd, None);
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
        CMD_CTX_UPDATE_URL => open_update_url_modal(hwnd, task_id),
        CMD_CTX_VIEW_ERROR => {
            if let TaskStatus::Failed(ref err) = task.status {
                let title_w = to_wide(&task.filename);
                let body_w = to_wide(&format!("{err}\n\nURL: {}", task.url));
                let _ = MessageBoxW(
                    Some(hwnd),
                    PCWSTR(body_w.as_ptr()),
                    PCWSTR(title_w.as_ptr()),
                    MB_OK | MB_ICONWARNING,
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
            let title_w = to_wide(s.confirm_delete_file_title);
            let msg_w = to_wide(s.confirm_delete_file_msg);
            let res = MessageBoxW(
                Some(hwnd),
                PCWSTR(msg_w.as_ptr()),
                PCWSTR(title_w.as_ptr()),
                MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
            );
            if res == IDYES {
                APP_STATE.with(|c| {
                    if let Some(st) = c.borrow_mut().as_mut() {
                        let _ = st.manager.remove(task_id, true);
                        st.snapshot = st.manager.snapshot();
                    }
                });
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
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
        let msg_w = to_wide(s.confirm_quit_message);
        let title_w = to_wide(s.confirm_quit_title);
        let res = MessageBoxW(
            Some(hwnd),
            PCWSTR(msg_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        );
        if res != IDYES {
            return;
        }
    }
    let _ = DestroyWindow(hwnd);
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
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() && ScreenToClient(hwnd, &mut pt).into() {
                    let over_hit = APP_STATE.with(|c| {
                        c.borrow()
                            .as_ref()
                            .is_some_and(|st| st.hits.iter().any(|h| pt_in_rect(pt.x, pt.y, h.rect)))
                    });
                    if over_hit {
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
        WM_APP_REFRESH => {
            let new_tip = APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.snapshot = st.manager.snapshot();
                    let tip = if st.snapshot.active_count > 0 {
                        format!("BoltDL · ↓ {}", format_speed(st.snapshot.total_speed_bps))
                    } else {
                        "BoltDL".to_string()
                    };
                    if tip != st.last_tray_tip {
                        st.last_tray_tip = tip.clone();
                        return Some(tip);
                    }
                }
                None
            });
            if let Some(tip) = new_tip {
                update_tray_tooltip(hwnd, &tip);
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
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
            APP_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    st.scroll_y = (st.scroll_y - delta / 2).clamp(0, st.max_scroll_y);
                }
            });
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let maybe_task = APP_STATE.with(|c| {
                let b = c.borrow();
                let st = b.as_ref()?;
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
            let action = APP_STATE.with(|c| {
                c.borrow().as_ref().and_then(|st| {
                    st.hits
                        .iter()
                        .find(|h| pt_in_rect(x, y, h.rect))
                        .map(|h| h.action)
                })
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
                                        st.filter = t;
                                        st.scroll_y = 0;
                                    }
                                    HitAction::ToggleTheme => {
                                        let next = st.manager.toggle_theme(st.dark_mode);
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
                                st.snapshot = st.manager.snapshot();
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
                                st.snapshot = st.manager.snapshot();
                            }
                        });
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    'T' => {
                        APP_STATE.with(|c| {
                            if let Some(st) = c.borrow_mut().as_mut() {
                                let next = st.manager.toggle_theme(st.dark_mode);
                                st.dark_mode = resolve_dark_mode(next);
                                apply_window_theme(hwnd, st.dark_mode);
                                st.snapshot = st.manager.snapshot();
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
            let decision = APP_STATE.with(|c| c.borrow().as_ref().map(|st| st.manager.close_decision()));
            match decision {
                Some(CloseDecision::Minimize) => {
                    // Truly hide to System Tray (zero taskbar clutter, click tray icon to restore).
                    let _ = ShowWindow(hwnd, SW_HIDE);
                }
                _ => request_app_quit(hwnd),
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            remove_tray_icon(hwnd);
            APP_STATE.with(|c| {
                if let Some(mut st) = c.borrow_mut().take() {
                    if let Some(f) = st.add_font.take() {
                        let _ = DeleteObject(HGDIOBJ(f.0));
                    }
                    if let Some(f) = st.settings_font.take() {
                        let _ = DeleteObject(HGDIOBJ(f.0));
                    }
                    if let Some(f) = st.update_url_font.take() {
                        let _ = DeleteObject(HGDIOBJ(f.0));
                    }
                    let _ = st.app_icon;
                    st.manager.shutdown();
                }
            });
            PostQuitMessage(0);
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
    if let Some(res) = handle_modal_theme_msg(hwnd, msg, wparam, lparam) {
        return res;
    }
    match msg {
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            match id {
                ID_ADD_TORRENT => {
                    if let Some(path) = pick_torrent_file_windows(hwnd) {
                        if let Ok(ch) = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(
                            Some(hwnd),
                            ID_ADD_URL as i32,
                        ) {
                            let w = to_wide(&path.to_string_lossy());
                            let _ = SetWindowTextW(ch, PCWSTR(w.as_ptr()));
                        }
                    }
                    return LRESULT(0);
                }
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
                ID_ADD_OK | CMD_IDOK => {
                    let url = get_control_text(hwnd, ID_ADD_URL);
                    let headers_raw = get_control_text(hwnd, ID_ADD_HEADERS);
                    let dir = get_control_text(hwnd, ID_ADD_DIR);
                    let name = get_control_text(hwnd, ID_ADD_NAME);
                    let threads = get_control_text(hwnd, ID_ADD_THREADS)
                        .trim()
                        .parse::<usize>()
                        .ok();
                    let extra_headers = parse_header_lines(&headers_raw);
                    let (ok, lang) = APP_STATE.with(|c| {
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
                            let res = st.manager.add_batch_with_headers(
                                &url,
                                &extra_headers,
                                save_dir,
                                fname,
                                threads,
                            );
                            st.snapshot = st.manager.snapshot();
                            (
                                res.iter().any(|r| r.is_ok()),
                                st.snapshot.config.language,
                            )
                        } else {
                            (false, Language::ZhCn)
                        }
                    });
                    if ok {
                        let _ = DestroyWindow(hwnd);
                    } else {
                        let s = tr(lang);
                        let msg_w = to_wide(s.msg_invalid_url);
                        let title_w = to_wide(s.app_name);
                        let _ = MessageBoxW(
                            Some(hwnd),
                            PCWSTR(msg_w.as_ptr()),
                            PCWSTR(title_w.as_ptr()),
                            MB_OK | MB_ICONWARNING,
                        );
                    }
                    return LRESULT(0);
                }
                ID_ADD_CANCEL | CMD_IDCANCEL => {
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
                    if let Some(f) = st.add_font.take() {
                        let _ = DeleteObject(HGDIOBJ(f.0));
                    }
                    let _ = EnableWindow(st.hwnd, true);
                    let _ = SetForegroundWindow(st.hwnd);
                    let _ = InvalidateRect(Some(st.hwnd), None, false);
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn update_url_modal_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if let Some(res) = handle_modal_theme_msg(hwnd, msg, wparam, lparam) {
        return res;
    }
    match msg {
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            match id {
                ID_UPD_OK | CMD_IDOK => {
                    let raw = get_control_text(hwnd, ID_UPD_URL);
                    let ok = APP_STATE.with(|c| {
                        if let Some(st) = c.borrow_mut().as_mut() {
                            if let Some(tid) = st.update_url_task_id {
                                let res = st.manager.update_task_url(tid, &raw).is_ok();
                                st.snapshot = st.manager.snapshot();
                                return res;
                            }
                        }
                        false
                    });
                    if ok {
                        let _ = DestroyWindow(hwnd);
                    }
                    return LRESULT(0);
                }
                ID_UPD_CANCEL | CMD_IDCANCEL => {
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
                    st.update_url_hwnd = None;
                    st.update_url_task_id = None;
                    if let Some(f) = st.update_url_font.take() {
                        let _ = DeleteObject(HGDIOBJ(f.0));
                    }
                    let _ = EnableWindow(st.hwnd, true);
                    let _ = SetForegroundWindow(st.hwnd);
                    let _ = InvalidateRect(Some(st.hwnd), None, false);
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
    if let Some(res) = handle_modal_theme_msg(hwnd, msg, wparam, lparam) {
        return res;
    }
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
                ID_SET_OK | CMD_IDOK => {
                    let dir = get_control_text(hwnd, ID_SET_DIR);
                    let threads = get_control_text(hwnd, ID_SET_THREADS)
                        .trim()
                        .parse::<usize>()
                        .ok();
                    let conc = get_control_text(hwnd, ID_SET_CONCURRENT)
                        .trim()
                        .parse::<usize>()
                        .ok();
                    let speed_kb = get_control_text(hwnd, ID_SET_SPEED)
                        .trim()
                        .parse::<u64>()
                        .ok();
                    let proxy = get_control_text(hwnd, ID_SET_PROXY);
                    let is_theme_light = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(
                        Some(hwnd),
                        ID_SET_THEME_LIGHT as i32,
                    )
                    .map(|ch| {
                        SendMessageW(ch, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0 == 1
                    })
                    .unwrap_or(false);
                    let is_theme_dark = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(
                        Some(hwnd),
                        ID_SET_THEME_DARK as i32,
                    )
                    .map(|ch| {
                        SendMessageW(ch, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0 == 1
                    })
                    .unwrap_or(false);
                    let is_close_min = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(
                        Some(hwnd),
                        ID_SET_CLOSE_MIN as i32,
                    )
                    .map(|ch| {
                        SendMessageW(ch, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0 == 1
                    })
                    .unwrap_or(true);
                    let is_en = windows::Win32::UI::WindowsAndMessaging::GetDlgItem(
                        Some(hwnd),
                        ID_SET_EN as i32,
                    )
                    .map(|ch| {
                        SendMessageW(ch, BM_GETCHECK, Some(WPARAM(0)), Some(LPARAM(0))).0 == 1
                    })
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
                            cfg.minimize_to_tray = is_close_min;
                            cfg.language = if is_en { Language::EnUs } else { Language::ZhCn };
                            st.dark_mode = resolve_dark_mode(cfg.theme);
                            apply_window_theme(st.hwnd, st.dark_mode);
                            let _ = st.manager.update_config(cfg);
                            st.snapshot = st.manager.snapshot();
                        }
                    });
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
                ID_SET_CANCEL | CMD_IDCANCEL => {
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
                    if let Some(f) = st.settings_font.take() {
                        let _ = DeleteObject(HGDIOBJ(f.0));
                    }
                    let _ = EnableWindow(st.hwnd, true);
                    let _ = SetForegroundWindow(st.hwnd);
                    let _ = InvalidateRect(Some(st.hwnd), None, false);
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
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

        let bg_btnface = HBRUSH(
            (windows::Win32::Graphics::Gdi::COLOR_BTNFACE.0 + 1) as *mut std::ffi::c_void,
        );
        for (cls_name, proc_fn) in [
            (
                w!("BoltAddModalClass"),
                add_modal_proc as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
            ),
            (w!("BoltSettingsModalClass"), settings_modal_proc),
            (w!("BoltUpdateUrlModalClass"), update_url_modal_proc),
        ] {
            let cls = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc_fn),
                hInstance: hinstance,
                hCursor: cursor,
                hIcon: icon_big,
                hIconSm: icon_small,
                hbrBackground: bg_btnface,
                lpszClassName: cls_name,
                ..Default::default()
            };
            RegisterClassExW(&cls);
        }

        let hwnd = CreateWindowExW(
            Default::default(),
            w!("BoltDLMainWindow"),
            w!("BoltDL"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            920,
            600,
            None,
            None,
            Some(hinstance),
            None,
        )
        .expect("Failed to create Win32 main window");

        let snap = manager.snapshot();
        let dark_mode = resolve_dark_mode(snap.config.theme);
        apply_window_theme(hwnd, dark_mode);
        DragAcceptFiles(hwnd, true);
        setup_tray_icon(hwnd, icon_small, "BoltDL");

        let modal_light_bg = CreateSolidBrush(rgb(246, 248, 251));
        let modal_light_edit = CreateSolidBrush(rgb(255, 255, 255));
        let modal_dark_bg = CreateSolidBrush(rgb(30, 32, 38));
        let modal_dark_edit = CreateSolidBrush(rgb(40, 43, 52));
        let startup_ms = start_instant.elapsed().as_secs_f64() * 1000.0;
        APP_STATE.with(|c| {
            *c.borrow_mut() = Some(WinAppState {
                manager: manager.clone(),
                hwnd,
                app_icon: icon_small,
                filter: FilterTab::All,
                scroll_y: 0,
                max_scroll_y: 0,
                snapshot: snap,
                hits: Vec::new(),
                cards: Vec::new(),
                dark_mode,
                startup_ms,
                add_hwnd: None,
                add_font: None,
                settings_hwnd: None,
                settings_font: None,
                update_url_hwnd: None,
                update_url_font: None,
                update_url_task_id: None,
                modal_light_bg,
                modal_light_edit,
                modal_dark_bg,
                modal_dark_edit,
                last_tray_tip: "BoltDL".to_string(),
            });
        });

        let _ = ShowWindow(hwnd, SW_SHOW);

        let hwnd_raw = hwnd.0 as usize;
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

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).into() {
            let active_modal = APP_STATE.with(|c| {
                c.borrow()
                    .as_ref()
                    .and_then(|st| st.add_hwnd.or(st.settings_hwnd).or(st.update_url_hwnd))
            });
            if let Some(modal) = active_modal {
                if IsDialogMessageW(modal, &msg).as_bool() {
                    continue;
                }
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = DeleteObject(HGDIOBJ(modal_light_bg.0));
        let _ = DeleteObject(HGDIOBJ(modal_light_edit.0));
        let _ = DeleteObject(HGDIOBJ(modal_dark_bg.0));
        let _ = DeleteObject(HGDIOBJ(modal_dark_edit.0));
        CoUninitialize();
    }
}
