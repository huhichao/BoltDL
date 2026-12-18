#![allow(unsafe_op_in_unsafe_fn)]

use super::{
    apply_edit_theme, apply_window_theme, create_ui_font_f, draw_button, draw_checkbox,
    draw_choice_chip, draw_input_box, edit_inner_rect, get_control_text, load_app_icon,
    pick_folder_windows, pt_in_rect, rect_xywh, refresh_window_icons, resolve_dark_mode, scale,
    scale_f, spawn_child_edit, to_wide, BtnKind, EditEntry, Palette, SettingsFormState,
    ID_SET_BRIDGE_PORT, ID_SET_BRIDGE_TOGGLE, ID_SET_BROWSE, ID_SET_CANCEL, ID_SET_CAP,
    ID_SET_CLOSE_MIN, ID_SET_CLOSE_QUIT, ID_SET_CONCURRENT, ID_SET_DIR, ID_SET_EN,
    ID_SET_INSTALL_EXT, ID_SET_OK, ID_SET_PROXY, ID_SET_SPEED, ID_SET_THEME_DARK,
    ID_SET_THEME_LIGHT, ID_SET_THEME_SYSTEM, ID_SET_THREADS, ID_SET_TOKEN, ID_SET_ZH,
};
use super::canvas::{rgb, Canvas};
use crate::platform::{localized, DownloadSettings};
use boltdl_core::{tr, DownloadManager, Language, ThemeMode};
use std::cell::RefCell;
use std::sync::Once;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, GetMonitorInfoW, InvalidateRect,
    MonitorFromWindow, ScreenToClient, SetBkColor, SetTextColor, HBRUSH, HDC, HFONT, HGDIOBJ,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_RIGHT, DT_SINGLELINE, DT_VCENTER, FW_BOLD, FW_MEDIUM, FW_NORMAL, FW_SEMIBOLD,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{EM_SETSEL, WM_MOUSELEAVE};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL,
    VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetCursorPos, GetDlgItem,
    GetSystemMetrics, GetWindowRect, LoadCursorW, MessageBoxW, MoveWindow, RegisterClassExW,
    SendMessageW, SetCursor, SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow,
    CS_HREDRAW, CS_VREDRAW, EN_KILLFOCUS, EN_SETFOCUS, HTCLIENT, IDC_ARROW, IDC_HAND,
    MB_ICONWARNING, MB_OK, MSG, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SWP_NOACTIVATE,
    SWP_NOZORDER, SW_HIDE, SW_RESTORE, SW_SHOW, WINDOW_EX_STYLE, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_SETFONT, WM_SIZE, WNDCLASSEXW,
    WS_CAPTION, WS_CLIPCHILDREN, WS_OVERLAPPED, WS_SYSMENU,
};

const POPUP_CLASS: PCWSTR = w!("BoltDLSettingsWindow");
const POPUP_W: i32 = 540;
const POPUP_H: i32 = 456;
const ID_SET_ABOUT: usize = 2023;
const TAB_DOWNLOADS: usize = 0;
const TAB_TOOLS: usize = 1;
const TAB_GENERAL: usize = 2;

static REGISTER_CLASS: Once = Once::new();

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsAction {
    Tab(usize),
    FocusField(usize),
    Choice(usize),
    Button(usize),
}

#[derive(Clone, Copy)]
struct SettingsHit {
    rect: RECT,
    action: SettingsAction,
    pointer: bool,
}

struct SettingsPopupLayout {
    tab_track: RECT,
    tabs: [RECT; 3],
    card: RECT,
    footer_div_y: i32,
    footer_rect: RECT,
    about_btn: RECT,
    cancel_btn: RECT,
    ok_btn: RECT,

    // Tab 0: Downloads & Network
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

    // Tab 1: Tools & Extensions
    token_label: RECT,
    token_box: RECT,
    cap_label: RECT,
    cap_box: RECT,
    cap_hint: RECT,
    tools_div_y: i32,
    bridge_label: RECT,
    bridge_checkbox: RECT,
    bridge_port_label: RECT,
    bridge_port_box: RECT,
    bridge_install_btn: RECT,

    // Tab 2: Appearance & Behavior
    theme_label: RECT,
    theme_chips: [(usize, RECT); 3],
    close_label: RECT,
    close_chips: [(usize, RECT); 2],
    lang_label: RECT,
    lang_chips: [(usize, RECT); 2],
    appearance_note: RECT,
}

fn compute_layout(width: i32, height: i32, dpi: u32) -> SettingsPopupLayout {
    let pad = scale(18, dpi);
    let inner_pad = scale(20, dpi);
    let cw = (width - pad * 2).max(scale(320, dpi));

    let tab_track = rect_xywh(pad, scale(12, dpi), cw, scale(34, dpi));
    let seg_pad = scale(3, dpi);
    let seg_w = (tab_track.right - tab_track.left - seg_pad * 2) / 3;
    let seg_h = (tab_track.bottom - tab_track.top) - seg_pad * 2;
    let seg_y = tab_track.top + seg_pad;
    let tabs = [
        rect_xywh(tab_track.left + seg_pad, seg_y, seg_w, seg_h),
        rect_xywh(tab_track.left + seg_pad + seg_w, seg_y, seg_w, seg_h),
        rect_xywh(
            tab_track.left + seg_pad + seg_w * 2,
            seg_y,
            tab_track.right - seg_pad - (tab_track.left + seg_pad + seg_w * 2),
            seg_h,
        ),
    ];

    let footer_h = scale(58, dpi);
    let footer_div_y = height - footer_h;
    let footer_rect = RECT {
        left: 0,
        top: footer_div_y,
        right: width,
        bottom: height,
    };

    let card_top = tab_track.bottom + scale(12, dpi);
    let card_bottom = (footer_div_y - scale(14, dpi)).max(card_top + scale(200, dpi));
    let card = RECT {
        left: pad,
        top: card_top,
        right: pad + cw,
        bottom: card_bottom,
    };

    let ix = card.left + inner_pad;
    let iw = (card.right - card.left - inner_pad * 2).max(scale(200, dpi));
    let lbl_h = scale(18, dpi);
    let box_h = scale(32, dpi);
    let row_gap = scale(14, dpi);

    // Tab 0
    let mut y0 = card.top + scale(18, dpi);
    let dir_label = rect_xywh(ix, y0, iw, lbl_h);
    y0 += lbl_h + scale(4, dpi);
    let browse_w = scale(84, dpi);
    let dir_box = rect_xywh(ix, y0, iw - browse_w - scale(8, dpi), box_h);
    let browse_btn = rect_xywh(dir_box.right + scale(8, dpi), y0, browse_w, box_h);
    y0 += box_h + row_gap;

    let half_w = (iw - scale(14, dpi)) / 2;
    let thr_label = rect_xywh(ix, y0, half_w, lbl_h);
    let conc_label = rect_xywh(ix + half_w + scale(14, dpi), y0, iw - half_w - scale(14, dpi), lbl_h);
    y0 += lbl_h + scale(4, dpi);
    let thr_box = rect_xywh(ix, y0, half_w, box_h);
    let conc_box = rect_xywh(
        ix + half_w + scale(14, dpi),
        y0,
        iw - half_w - scale(14, dpi),
        box_h,
    );
    y0 += box_h + row_gap;

    let spd_label = rect_xywh(ix, y0, iw, lbl_h);
    y0 += lbl_h + scale(4, dpi);
    let spd_box = rect_xywh(ix, y0, iw, box_h);
    y0 += box_h + row_gap;

    let prx_label = rect_xywh(ix, y0, iw, lbl_h);
    y0 += lbl_h + scale(4, dpi);
    let prx_box = rect_xywh(ix, y0, iw, box_h);

    // Tab 1
    let mut y1 = card.top + scale(18, dpi);
    let token_label = rect_xywh(ix, y1, iw, lbl_h);
    y1 += lbl_h + scale(4, dpi);
    let token_box = rect_xywh(ix, y1, iw, box_h);
    y1 += box_h + row_gap;

    let cap_label = rect_xywh(ix, y1, iw, lbl_h);
    y1 += lbl_h + scale(4, dpi);
    let cap_w = scale(140, dpi);
    let cap_box = rect_xywh(ix, y1, cap_w, box_h);
    let cap_hint = RECT {
        left: cap_box.right + scale(12, dpi),
        top: y1,
        right: ix + iw,
        bottom: y1 + box_h,
    };
    y1 += box_h + scale(18, dpi);

    let tools_div_y = y1;
    y1 += scale(14, dpi);

    let bridge_label = rect_xywh(ix, y1, iw, lbl_h);
    y1 += lbl_h + scale(8, dpi);
    let port_box_w = scale(86, dpi);
    let port_lbl_w = scale(52, dpi);
    let bridge_port_box = rect_xywh(ix + iw - port_box_w, y1, port_box_w, box_h);
    let bridge_port_label = rect_xywh(
        bridge_port_box.left - scale(8, dpi) - port_lbl_w,
        y1,
        port_lbl_w,
        box_h,
    );
    let bridge_checkbox = RECT {
        left: ix,
        top: y1,
        right: (bridge_port_label.left - scale(10, dpi)).max(ix + scale(140, dpi)),
        bottom: y1 + box_h,
    };
    y1 += box_h + scale(18, dpi);
    let bridge_install_btn = rect_xywh(ix, y1, scale(172, dpi), scale(34, dpi));

    // Tab 2
    let mut y2 = card.top + scale(20, dpi);
    let chip_h = scale(36, dpi);
    let chip_gap = scale(10, dpi);

    let theme_label = rect_xywh(ix, y2, iw, lbl_h);
    y2 += lbl_h + scale(6, dpi);
    let t_w = (iw - chip_gap * 2) / 3;
    let theme_chips = [
        (ID_SET_THEME_SYSTEM, rect_xywh(ix, y2, t_w, chip_h)),
        (ID_SET_THEME_LIGHT, rect_xywh(ix + t_w + chip_gap, y2, t_w, chip_h)),
        (
            ID_SET_THEME_DARK,
            rect_xywh(ix + (t_w + chip_gap) * 2, y2, iw - (t_w + chip_gap) * 2, chip_h),
        ),
    ];
    y2 += chip_h + scale(18, dpi);

    let close_label = rect_xywh(ix, y2, iw, lbl_h);
    y2 += lbl_h + scale(6, dpi);
    let c_w = (iw - chip_gap) / 2;
    let close_chips = [
        (ID_SET_CLOSE_MIN, rect_xywh(ix, y2, c_w, chip_h)),
        (ID_SET_CLOSE_QUIT, rect_xywh(ix + c_w + chip_gap, y2, iw - c_w - chip_gap, chip_h)),
    ];
    y2 += chip_h + scale(18, dpi);

    let lang_label = rect_xywh(ix, y2, iw, lbl_h);
    y2 += lbl_h + scale(6, dpi);
    let lang_chips = [
        (ID_SET_ZH, rect_xywh(ix, y2, c_w, chip_h)),
        (ID_SET_EN, rect_xywh(ix + c_w + chip_gap, y2, iw - c_w - chip_gap, chip_h)),
    ];
    y2 += chip_h + scale(18, dpi);
    let appearance_note = rect_xywh(ix, y2, iw, scale(20, dpi));

    // Footer buttons
    let btn_h = scale(32, dpi);
    let btn_y = footer_div_y + (footer_h - btn_h) / 2;
    let about_btn = rect_xywh(pad, btn_y, scale(158, dpi), btn_h);
    let ok_w = scale(96, dpi);
    let cancel_w = scale(82, dpi);
    let ok_btn = rect_xywh(width - pad - ok_w, btn_y, ok_w, btn_h);
    let cancel_btn = rect_xywh(ok_btn.left - scale(10, dpi) - cancel_w, btn_y, cancel_w, btn_h);

    SettingsPopupLayout {
        tab_track,
        tabs,
        card,
        footer_div_y,
        footer_rect,
        about_btn,
        cancel_btn,
        ok_btn,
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
        token_label,
        token_box,
        cap_label,
        cap_box,
        cap_hint,
        tools_div_y,
        bridge_label,
        bridge_checkbox,
        bridge_port_label,
        bridge_port_box,
        bridge_install_btn,
        theme_label,
        theme_chips,
        close_label,
        close_chips,
        lang_label,
        lang_chips,
        appearance_note,
    }
}

struct SettingsWinState {
    hwnd: HWND,
    owner: HWND,
    manager: DownloadManager,
    tab: usize,
    form: SettingsFormState,
    dark_mode: bool,
    ext_guide_seen: bool,
    edits: Vec<EditEntry>,
    edit_font: Option<HFONT>,
    edit_light_brush: HBRUSH,
    edit_dark_brush: HBRUSH,
    focused_edit: Option<usize>,
    hits: Vec<SettingsHit>,
    hovered_hit: Option<usize>,
    tracking_mouse: bool,
}

impl SettingsWinState {
    fn edit_visible(&self, id: usize) -> bool {
        match self.tab {
            TAB_DOWNLOADS => matches!(
                id,
                ID_SET_DIR | ID_SET_THREADS | ID_SET_CONCURRENT | ID_SET_SPEED | ID_SET_PROXY
            ),
            TAB_TOOLS => matches!(id, ID_SET_TOKEN | ID_SET_CAP | ID_SET_BRIDGE_PORT),
            _ => false,
        }
    }
}

thread_local! {
    static SETTINGS_STATE: RefCell<Option<SettingsWinState>> = const { RefCell::new(None) };
}

fn ensure_class_registered() {
    REGISTER_CLASS.call_once(|| unsafe {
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
        let cls = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinstance,
            hCursor: cursor,
            hIcon: icon_big,
            hIconSm: icon_small,
            lpszClassName: POPUP_CLASS,
            ..Default::default()
        };
        RegisterClassExW(&cls);
    });
}

pub(super) fn is_open() -> bool {
    SETTINGS_STATE.with(|c| c.borrow().is_some())
}

pub(super) unsafe fn owns_hwnd(target: HWND) -> bool {
    SETTINGS_STATE.with(|c| {
        c.borrow().as_ref().is_some_and(|st| {
            st.hwnd == target || st.edits.iter().any(|e| e.hwnd == target)
        })
    })
}

pub(super) unsafe fn close() {
    let hwnd = SETTINGS_STATE.with(|c| c.borrow().as_ref().map(|st| st.hwnd));
    if let Some(hwnd) = hwnd {
        let _ = DestroyWindow(hwnd);
    }
}

pub(super) unsafe fn sync_theme(dark_mode: bool, theme: ThemeMode) {
    let hwnd = SETTINGS_STATE.with(|c| {
        let mut b = c.borrow_mut();
        let Some(st) = b.as_mut() else {
            return None;
        };
        st.dark_mode = dark_mode;
        st.form.theme = theme;
        for e in &st.edits {
            apply_edit_theme(e.hwnd, dark_mode);
        }
        Some(st.hwnd)
    });
    if let Some(hwnd) = hwnd {
        apply_window_theme(hwnd, dark_mode);
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

pub(super) unsafe fn open(owner: HWND, manager: DownloadManager, dark_mode: bool) {
    if let Some(existing) = SETTINGS_STATE.with(|c| c.borrow().as_ref().map(|st| st.hwnd)) {
        let _ = ShowWindow(existing, SW_RESTORE);
        let _ = SetForegroundWindow(existing);
        return;
    }

    ensure_class_registered();

    let cfg = manager.config();
    let s = tr(cfg.language);
    let dpi = GetDpiForWindow(owner).max(96);
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let ex_style = WINDOW_EX_STYLE(0);

    let mut wr = RECT {
        left: 0,
        top: 0,
        right: scale(POPUP_W, dpi),
        bottom: scale(POPUP_H, dpi),
    };
    let _ = AdjustWindowRectExForDpi(&mut wr, style, false, ex_style, dpi);
    let win_w = wr.right - wr.left;
    let win_h = wr.bottom - wr.top;

    let mut owner_r = RECT::default();
    let _ = GetWindowRect(owner, &mut owner_r);
    let mut x = owner_r.left + ((owner_r.right - owner_r.left) - win_w) / 2;
    let mut y = owner_r.top + ((owner_r.bottom - owner_r.top) - win_h) / 2;

    let mon = MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST);
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(mon, &mut mi).into() {
        let work = mi.rcWork;
        x = x.clamp(work.left, (work.right - win_w).max(work.left));
        y = y.clamp(work.top, (work.bottom - win_h).max(work.top));
    }

    let title_w = to_wide(s.modal_settings_title);
    let hinst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
    let Ok(hwnd) = CreateWindowExW(
        ex_style,
        POPUP_CLASS,
        PCWSTR(title_w.as_ptr()),
        style,
        x,
        y,
        win_w,
        win_h,
        Some(owner),
        None,
        Some(hinst),
        None,
    ) else {
        return;
    };

    apply_window_theme(hwnd, dark_mode);
    refresh_window_icons(hwnd, dpi);

    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let lay = compute_layout((rc.right - rc.left).max(1), (rc.bottom - rc.top).max(1), dpi);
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
            Some(s.placeholder_hf_token),
        ),
        (ID_SET_CAP, lay.cap_box, cfg.hf_anon_max_connections.to_string(), None),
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

    let light_pal = Palette::for_theme(false);
    let dark_pal = Palette::for_theme(true);
    let edit_light_brush = CreateSolidBrush(light_pal.input_bg);
    let edit_dark_brush = CreateSolidBrush(dark_pal.input_bg);

    let form = SettingsFormState {
        theme: cfg.theme,
        minimize_to_tray: cfg.minimize_to_tray,
        language: cfg.language,
        browser_bridge_enabled: cfg.browser_bridge_enabled,
    };

    SETTINGS_STATE.with(|c| {
        *c.borrow_mut() = Some(SettingsWinState {
            hwnd,
            owner,
            manager,
            tab: TAB_DOWNLOADS,
            form,
            dark_mode,
            ext_guide_seen: cfg.ext_guide_seen,
            edits,
            edit_font: Some(font),
            edit_light_brush,
            edit_dark_brush,
            focused_edit: None,
            hits: Vec::new(),
            hovered_hit: None,
            tracking_mouse: false,
        });
    });

    sync_edits_layout(hwnd);
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    let _ = InvalidateRect(Some(hwnd), None, false);
    let _ = InvalidateRect(Some(owner), None, false);
}

unsafe fn sync_edits_layout(hwnd: HWND) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let width = (rc.right - rc.left).max(1);
    let height = (rc.bottom - rc.top).max(1);
    let dpi = GetDpiForWindow(hwnd).max(96);
    let lay = compute_layout(width, height, dpi);

    let updates: Vec<(HWND, RECT, bool)> = SETTINGS_STATE.with(|c| {
        let b = c.borrow();
        let Some(st) = b.as_ref() else {
            return Vec::new();
        };
        st.edits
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
                Some((e.hwnd, r, st.edit_visible(e.id)))
            })
            .collect()
    });

    for (ctrl, r, visible) in updates {
        let (x, y, w, h) = edit_inner_rect(r, false, dpi);
        let _ = MoveWindow(ctrl, x, y, w, h, true);
        let _ = ShowWindow(ctrl, if visible { SW_SHOW } else { SW_HIDE });
    }
}

unsafe fn switch_tab(hwnd: HWND, tab: usize) {
    let changed = SETTINGS_STATE.with(|c| {
        let mut b = c.borrow_mut();
        let Some(st) = b.as_mut() else {
            return false;
        };
        if st.tab == tab {
            return false;
        }
        st.tab = tab;
        st.hovered_hit = None;
        st.focused_edit = None;
        true
    });
    if changed {
        sync_edits_layout(hwnd);
        let _ = SetFocus(Some(hwnd));
        let _ = InvalidateRect(Some(hwnd), None, false);
    }
}

unsafe fn handle_save(hwnd: HWND) {
    let Some((owner, manager, form)) = SETTINGS_STATE.with(|c| {
        c.borrow()
            .as_ref()
            .map(|st| (st.owner, st.manager.clone(), st.form))
    }) else {
        return;
    };

    let mut cfg = manager.config();
    let ui_lang = form.language;
    let dir = get_control_text(hwnd, ID_SET_DIR);
    let threads = get_control_text(hwnd, ID_SET_THREADS);
    let concurrent = get_control_text(hwnd, ID_SET_CONCURRENT);
    let speed = get_control_text(hwnd, ID_SET_SPEED);
    let port = get_control_text(hwnd, ID_SET_BRIDGE_PORT);
    let hf_cap = get_control_text(hwnd, ID_SET_CAP);

    let fields = DownloadSettings {
        dir: &dir,
        threads: &threads,
        concurrent: &concurrent,
        speed: &speed,
        port: &port,
        hf_cap: &hf_cap,
    };

    cfg.language = ui_lang;
    if let Err(message) = fields.apply(&mut cfg) {
        let invalid_field = if dir.trim().is_empty() {
            (TAB_DOWNLOADS, ID_SET_DIR)
        } else if !matches!(threads.trim().parse::<usize>(), Ok(1..=32)) {
            (TAB_DOWNLOADS, ID_SET_THREADS)
        } else if !matches!(concurrent.trim().parse::<usize>(), Ok(1..=16)) {
            (TAB_DOWNLOADS, ID_SET_CONCURRENT)
        } else if speed
            .trim()
            .parse::<u64>()
            .ok()
            .and_then(|v| v.checked_mul(1024))
            .is_none()
        {
            (TAB_DOWNLOADS, ID_SET_SPEED)
        } else if !matches!(port.trim().parse::<u16>(), Ok(1024..=u16::MAX)) {
            (TAB_TOOLS, ID_SET_BRIDGE_PORT)
        } else {
            (TAB_TOOLS, ID_SET_CAP)
        };
        switch_tab(hwnd, invalid_field.0);
        if let Ok(ed) = GetDlgItem(Some(hwnd), invalid_field.1 as i32) {
            let _ = SetFocus(Some(ed));
        }
        let title_w = to_wide(tr(ui_lang).modal_settings_title);
        let msg_w = to_wide(message);
        MessageBoxW(
            Some(hwnd),
            PCWSTR(msg_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK | MB_ICONWARNING,
        );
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
        let title_w = to_wide(tr(ui_lang).modal_settings_title);
        let msg_w = to_wide(localized(
            ui_lang,
            "保存失败，请检查代理地址和配置文件权限。",
            "Cannot save. Check the proxy address and config file permissions.",
        ));
        MessageBoxW(
            Some(hwnd),
            PCWSTR(msg_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK | MB_ICONWARNING,
        );
        return;
    }

    super::on_settings_saved(owner, dark);
    let _ = DestroyWindow(hwnd);
}

pub(super) unsafe fn handle_key_event(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN || !owns_hwnd(msg.hwnd) {
        return false;
    }
    let Some(hwnd) = SETTINGS_STATE.with(|c| c.borrow().as_ref().map(|st| st.hwnd)) else {
        return false;
    };
    let vk = msg.wParam.0 as u16;
    let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
    let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;

    if ctrl && vk == b'A' as u16 {
        let focused = GetFocus();
        let is_edit = SETTINGS_STATE.with(|c| {
            c.borrow()
                .as_ref()
                .is_some_and(|st| st.edits.iter().any(|e| e.hwnd == focused))
        });
        if is_edit {
            SendMessageW(focused, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            return true;
        }
    }

    if vk == VK_ESCAPE.0 {
        let _ = DestroyWindow(hwnd);
        return true;
    }

    if vk == VK_RETURN.0 {
        handle_save(hwnd);
        return true;
    }

    if vk == VK_TAB.0 {
        let focused = GetFocus();
        let next = SETTINGS_STATE.with(|c| {
            let b = c.borrow();
            let st = b.as_ref()?;
            let visible: Vec<_> = st
                .edits
                .iter()
                .filter(|e| st.edit_visible(e.id))
                .collect();
            if visible.is_empty() {
                return None;
            }
            let cur = visible.iter().position(|e| e.hwnd == focused);
            let idx = match cur {
                Some(i) if shift => (i + visible.len() - 1) % visible.len(),
                Some(i) => (i + 1) % visible.len(),
                None => 0,
            };
            Some(visible[idx].hwnd)
        });
        if let Some(ed) = next {
            let _ = SetFocus(Some(ed));
            return true;
        }
    }

    false
}

unsafe fn paint_settings(hwnd: HWND, hdc: HDC) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let width = (rc.right - rc.left).max(1);
    let height = (rc.bottom - rc.top).max(1);
    let dpi = GetDpiForWindow(hwnd).max(96);

    let Some(mut canvas) = Canvas::new(hdc, width, height) else {
        return;
    };

    let Some((tab, form, dark_mode, ext_guide_seen, focused_edit, hovered_hit)) =
        SETTINGS_STATE.with(|c| {
            c.borrow().as_ref().map(|st| {
                (
                    st.tab,
                    st.form,
                    st.dark_mode,
                    st.ext_guide_seen,
                    st.focused_edit,
                    st.hovered_hit,
                )
            })
        })
    else {
        return;
    };

    let lang = form.language;
    let s = tr(lang);
    let pal = Palette::for_theme(dark_mode);
    let bw = scale_f(1.0, dpi);
    let lay = compute_layout(width, height, dpi);

    let f_tab = create_ui_font_f(9.2, FW_SEMIBOLD.0 as i32, dpi);
    let f_tab_inactive = create_ui_font_f(9.2, FW_MEDIUM.0 as i32, dpi);
    let f_body = create_ui_font_f(9.2, FW_MEDIUM.0 as i32, dpi);
    let f_meta = create_ui_font_f(8.6, FW_NORMAL.0 as i32, dpi);
    let f_badge = create_ui_font_f(7.5, FW_BOLD.0 as i32, dpi);

    let mut hits: Vec<SettingsHit> = Vec::with_capacity(24);

    // Background
    canvas.fill_rect(rc, pal.bg);

    // Top Segmented Tab Control
    canvas.fill_round_rect(
        lay.tab_track,
        scale_f(9.0, dpi),
        pal.pill_bg,
        Some((pal.border, bw)),
    );
    let tab_labels = [
        localized(lang, "下载与网络", "Downloads & Network"),
        localized(lang, "工具与扩展", "Tools & Extensions"),
        localized(lang, "外观与行为", "Appearance & Behavior"),
    ];
    for (idx, (rect, label)) in lay.tabs.into_iter().zip(tab_labels).enumerate() {
        let active = tab == idx;
        let hov = !active && hovered_hit == Some(hits.len());
        if active {
            canvas.fill_round_rect(
                rect,
                scale_f(7.0, dpi),
                pal.card_bg,
                Some((pal.border_strong, bw)),
            );
        } else if hov {
            canvas.fill_round_rect(rect, scale_f(7.0, dpi), pal.pill_hover, None);
        }
        canvas.draw_text(
            label,
            rect,
            if active { f_tab } else { f_tab_inactive },
            if active {
                pal.text
            } else if hov {
                pal.text
            } else {
                pal.text_secondary
            },
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        hits.push(SettingsHit {
            rect,
            action: SettingsAction::Tab(idx),
            pointer: true,
        });
    }

    // Main Content Card
    canvas.fill_round_rect(
        lay.card,
        scale_f(12.0, dpi),
        pal.card_bg,
        Some((pal.border, bw)),
    );

    match tab {
        TAB_DOWNLOADS => {
            for (fid, lbl_r, box_r, lbl) in [
                (ID_SET_DIR, lay.dir_label, lay.dir_box, s.label_save_dir),
                (ID_SET_THREADS, lay.thr_label, lay.thr_box, s.label_threads),
                (ID_SET_CONCURRENT, lay.conc_label, lay.conc_box, s.label_max_concurrent),
                (ID_SET_SPEED, lay.spd_label, lay.spd_box, s.label_speed_limit),
                (ID_SET_PROXY, lay.prx_label, lay.prx_box, s.label_proxy),
            ] {
                canvas.draw_text(
                    lbl,
                    lbl_r,
                    f_meta,
                    pal.text_secondary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                draw_input_box(&mut canvas, box_r, focused_edit == Some(fid), &pal, dpi, bw);
                hits.push(SettingsHit {
                    rect: box_r,
                    action: SettingsAction::FocusField(fid),
                    pointer: false,
                });
            }
            let b_hov = hovered_hit == Some(hits.len());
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
            hits.push(SettingsHit {
                rect: lay.browse_btn,
                action: SettingsAction::Button(ID_SET_BROWSE),
                pointer: true,
            });
        }
        TAB_TOOLS => {
            for (fid, lbl_r, box_r, lbl) in [
                (ID_SET_TOKEN, lay.token_label, lay.token_box, s.label_hf_token),
                (ID_SET_CAP, lay.cap_label, lay.cap_box, s.label_hf_anon_cap),
            ] {
                canvas.draw_text(
                    lbl,
                    lbl_r,
                    f_meta,
                    pal.text_secondary,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                draw_input_box(&mut canvas, box_r, focused_edit == Some(fid), &pal, dpi, bw);
                hits.push(SettingsHit {
                    rect: box_r,
                    action: SettingsAction::FocusField(fid),
                    pointer: false,
                });
            }
            canvas.draw_text(
                localized(lang, "0 = 不限制（无 Token 时生效）", "0 = unlimited (without token)"),
                lay.cap_hint,
                f_meta,
                pal.text_muted,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );

            canvas.fill_rect(
                RECT {
                    left: lay.token_box.left,
                    top: lay.tools_div_y,
                    right: lay.token_box.right,
                    bottom: lay.tools_div_y + scale(1, dpi).max(1),
                },
                pal.border,
            );

            canvas.draw_text(
                s.label_browser_ext,
                lay.bridge_label,
                f_meta,
                pal.text_secondary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );

            let cb_hov = hovered_hit == Some(hits.len());
            draw_checkbox(
                &mut canvas,
                lay.bridge_checkbox,
                s.browser_ext_enable,
                form.browser_bridge_enabled,
                cb_hov,
                &pal,
                dpi,
                f_meta,
                f_body,
            );
            hits.push(SettingsHit {
                rect: lay.bridge_checkbox,
                action: SettingsAction::Choice(ID_SET_BRIDGE_TOGGLE),
                pointer: true,
            });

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
                focused_edit == Some(ID_SET_BRIDGE_PORT),
                &pal,
                dpi,
                bw,
            );
            hits.push(SettingsHit {
                rect: lay.bridge_port_box,
                action: SettingsAction::FocusField(ID_SET_BRIDGE_PORT),
                pointer: false,
            });

            let ext_hov = hovered_hit == Some(hits.len());
            draw_button(
                &mut canvas,
                lay.bridge_install_btn,
                s.btn_install_ext,
                BtnKind::Primary,
                ext_hov,
                &pal,
                dpi,
                bw,
                f_meta,
                f_body,
            );
            if !ext_guide_seen {
                let badge_txt = match lang {
                    Language::ZhCn => "推荐",
                    Language::EnUs => "NEW",
                };
                let badge_w = scale(34, dpi);
                let badge_h = scale(16, dpi);
                let badge_r = rect_xywh(
                    lay.bridge_install_btn.right - badge_w + scale(10, dpi),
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
            hits.push(SettingsHit {
                rect: lay.bridge_install_btn,
                action: SettingsAction::Button(ID_SET_INSTALL_EXT),
                pointer: true,
            });
        }
        TAB_GENERAL | _ => {
            canvas.draw_text(
                s.label_theme,
                lay.theme_label,
                f_meta,
                pal.text_secondary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            for (cid, r, lbl, sel) in [
                (
                    lay.theme_chips[0].0,
                    lay.theme_chips[0].1,
                    s.theme_system,
                    form.theme == ThemeMode::System,
                ),
                (
                    lay.theme_chips[1].0,
                    lay.theme_chips[1].1,
                    s.theme_light,
                    form.theme == ThemeMode::Light,
                ),
                (
                    lay.theme_chips[2].0,
                    lay.theme_chips[2].1,
                    s.theme_dark,
                    form.theme == ThemeMode::Dark,
                ),
            ] {
                let hov = hovered_hit == Some(hits.len());
                draw_choice_chip(&mut canvas, r, lbl, sel, hov, &pal, dpi, bw, f_meta, f_body);
                hits.push(SettingsHit {
                    rect: r,
                    action: SettingsAction::Choice(cid),
                    pointer: true,
                });
            }

            canvas.draw_text(
                s.label_close_action,
                lay.close_label,
                f_meta,
                pal.text_secondary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            for (cid, r, lbl, sel) in [
                (
                    lay.close_chips[0].0,
                    lay.close_chips[0].1,
                    s.close_minimize,
                    form.minimize_to_tray,
                ),
                (
                    lay.close_chips[1].0,
                    lay.close_chips[1].1,
                    s.close_quit,
                    !form.minimize_to_tray,
                ),
            ] {
                let hov = hovered_hit == Some(hits.len());
                draw_choice_chip(&mut canvas, r, lbl, sel, hov, &pal, dpi, bw, f_meta, f_body);
                hits.push(SettingsHit {
                    rect: r,
                    action: SettingsAction::Choice(cid),
                    pointer: true,
                });
            }

            canvas.draw_text(
                s.label_language,
                lay.lang_label,
                f_meta,
                pal.text_secondary,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            for (cid, r, lbl, sel) in [
                (
                    lay.lang_chips[0].0,
                    lay.lang_chips[0].1,
                    "简体中文",
                    form.language == Language::ZhCn,
                ),
                (
                    lay.lang_chips[1].0,
                    lay.lang_chips[1].1,
                    "English",
                    form.language == Language::EnUs,
                ),
            ] {
                let hov = hovered_hit == Some(hits.len());
                draw_choice_chip(&mut canvas, r, lbl, sel, hov, &pal, dpi, bw, f_meta, f_body);
                hits.push(SettingsHit {
                    rect: r,
                    action: SettingsAction::Choice(cid),
                    pointer: true,
                });
            }

            canvas.draw_text(
                localized(
                    lang,
                    "点击「保存」后应用到主窗口。",
                    "Click Save to apply changes to the main window.",
                ),
                lay.appearance_note,
                f_meta,
                pal.text_muted,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
        }
    }

    // Bottom Footer Bar
    let div_px = scale(1, dpi).max(1);
    canvas.fill_rect(lay.footer_rect, pal.overlay_footer_bg);
    canvas.fill_rect(
        RECT {
            left: 0,
            top: lay.footer_div_y,
            right: width,
            bottom: lay.footer_div_y + div_px,
        },
        pal.border,
    );

    let about_label = format!("{} · v{}", s.btn_about, env!("CARGO_PKG_VERSION"));
    let about_hov = hovered_hit == Some(hits.len());
    draw_button(
        &mut canvas,
        lay.about_btn,
        &about_label,
        BtnKind::Secondary,
        about_hov,
        &pal,
        dpi,
        bw,
        f_meta,
        f_body,
    );
    hits.push(SettingsHit {
        rect: lay.about_btn,
        action: SettingsAction::Button(ID_SET_ABOUT),
        pointer: true,
    });

    let cancel_hov = hovered_hit == Some(hits.len());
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
    hits.push(SettingsHit {
        rect: lay.cancel_btn,
        action: SettingsAction::Button(ID_SET_CANCEL),
        pointer: true,
    });

    let ok_hov = hovered_hit == Some(hits.len());
    draw_button(
        &mut canvas,
        lay.ok_btn,
        s.btn_save,
        BtnKind::Primary,
        ok_hov,
        &pal,
        dpi,
        bw,
        f_meta,
        f_body,
    );
    hits.push(SettingsHit {
        rect: lay.ok_btn,
        action: SettingsAction::Button(ID_SET_OK),
        pointer: true,
    });

    canvas.blit_to(hdc);

    for f in [f_tab, f_tab_inactive, f_body, f_meta, f_badge] {
        let _ = DeleteObject(HGDIOBJ(f.0));
    }

    SETTINGS_STATE.with(|c| {
        if let Some(st) = c.borrow_mut().as_mut() {
            st.hits = hits;
        }
    });
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_settings(hwnd, hdc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_SIZE => {
            sync_edits_layout(hwnd);
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let dpi = (wparam.0 & 0xFFFF) as u32;
            let suggested = *(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                suggested.left,
                suggested.top,
                suggested.right - suggested.left,
                suggested.bottom - suggested.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            refresh_window_icons(hwnd, dpi.max(96));
            let new_font = create_ui_font_f(9.5, FW_NORMAL.0 as i32, dpi.max(96));
            SETTINGS_STATE.with(|c| {
                if let Some(st) = c.borrow_mut().as_mut() {
                    if let Some(old) = st.edit_font.replace(new_font) {
                        let _ = DeleteObject(HGDIOBJ(old.0));
                    }
                    for e in &st.edits {
                        SendMessageW(
                            e.hwnd,
                            WM_SETFONT,
                            Some(WPARAM(new_font.0 as usize)),
                            Some(LPARAM(1)),
                        );
                    }
                }
            });
            sync_edits_layout(hwnd);
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            let info = SETTINGS_STATE.with(|c| {
                c.try_borrow().ok().and_then(|b| {
                    b.as_ref().map(|st| {
                        let pal = Palette::for_theme(st.dark_mode);
                        let brush = if st.dark_mode {
                            st.edit_dark_brush
                        } else {
                            st.edit_light_brush
                        };
                        (pal.text, pal.input_bg, brush)
                    })
                })
            });
            if let Some((text_col, bg_col, brush)) = info {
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
            if code == EN_SETFOCUS || code == EN_KILLFOCUS {
                let changed = SETTINGS_STATE.with(|c| {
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
                    if st.focused_edit != next {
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
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let (need_track, changed) = SETTINGS_STATE.with(|c| {
                let Ok(mut b) = c.try_borrow_mut() else {
                    return (false, false);
                };
                let Some(st) = b.as_mut() else {
                    return (false, false);
                };
                let need = !st.tracking_mouse;
                st.tracking_mouse = true;
                let next = st.hits.iter().position(|h| pt_in_rect(x, y, h.rect));
                let ch = st.hovered_hit != next;
                st.hovered_hit = next;
                (need, ch)
            });
            if need_track {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                let _ = TrackMouseEvent(&mut tme);
            }
            if changed {
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let changed = SETTINGS_STATE.with(|c| {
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
                    let over_ptr = SETTINGS_STATE.with(|c| {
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
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let action = SETTINGS_STATE.with(|c| {
                c.borrow().as_ref().and_then(|st| {
                    st.hits
                        .iter()
                        .find(|h| pt_in_rect(x, y, h.rect))
                        .map(|h| h.action)
                })
            });
            if let Some(act) = action {
                match act {
                    SettingsAction::Tab(idx) => switch_tab(hwnd, idx),
                    SettingsAction::FocusField(fid) => {
                        if let Ok(ed) = GetDlgItem(Some(hwnd), fid as i32) {
                            let _ = SetFocus(Some(ed));
                        }
                    }
                    SettingsAction::Choice(cid) => {
                        let (theme_changed, lang_changed) = SETTINGS_STATE.with(|c| {
                            let mut b = c.borrow_mut();
                            let Some(st) = b.as_mut() else {
                                return (None, None);
                            };
                            let prev_dark = st.dark_mode;
                            let prev_lang = st.form.language;
                            match cid {
                                ID_SET_THEME_SYSTEM => st.form.theme = ThemeMode::System,
                                ID_SET_THEME_LIGHT => st.form.theme = ThemeMode::Light,
                                ID_SET_THEME_DARK => st.form.theme = ThemeMode::Dark,
                                ID_SET_CLOSE_MIN => st.form.minimize_to_tray = true,
                                ID_SET_CLOSE_QUIT => st.form.minimize_to_tray = false,
                                ID_SET_ZH => st.form.language = Language::ZhCn,
                                ID_SET_EN => st.form.language = Language::EnUs,
                                ID_SET_BRIDGE_TOGGLE => {
                                    st.form.browser_bridge_enabled = !st.form.browser_bridge_enabled
                                }
                                TAB_GENERAL | _ => {}
                            }
                            let new_dark = resolve_dark_mode(st.form.theme);
                            let dark_upd = if new_dark != prev_dark {
                                st.dark_mode = new_dark;
                                for e in &st.edits {
                                    apply_edit_theme(e.hwnd, new_dark);
                                }
                                Some(new_dark)
                            } else {
                                None
                            };
                            let lang_upd = (st.form.language != prev_lang)
                                .then_some(st.form.language);
                            (dark_upd, lang_upd)
                        });
                        if let Some(dark) = theme_changed {
                            apply_window_theme(hwnd, dark);
                        }
                        if let Some(lang) = lang_changed {
                            let title_w = to_wide(tr(lang).modal_settings_title);
                            let _ = SetWindowTextW(hwnd, PCWSTR(title_w.as_ptr()));
                        }
                        let _ = InvalidateRect(Some(hwnd), None, false);
                    }
                    SettingsAction::Button(bid) => match bid {
                        ID_SET_BROWSE => {
                            if let Some(dir) = pick_folder_windows(hwnd) {
                                if let Ok(ch) = GetDlgItem(Some(hwnd), ID_SET_DIR as i32) {
                                    let w = to_wide(&dir.to_string_lossy());
                                    let _ = SetWindowTextW(ch, PCWSTR(w.as_ptr()));
                                }
                            }
                        }
                        ID_SET_CANCEL => {
                            let _ = DestroyWindow(hwnd);
                        }
                        ID_SET_OK => handle_save(hwnd),
                        ID_SET_INSTALL_EXT => {
                            let owner = SETTINGS_STATE
                                .with(|c| c.borrow().as_ref().map(|st| st.owner));
                            let _ = DestroyWindow(hwnd);
                            if let Some(owner) = owner {
                                super::open_ext_guide_overlay(owner);
                                let _ = SetForegroundWindow(owner);
                            }
                        }
                        ID_SET_ABOUT => {
                            let owner = SETTINGS_STATE
                                .with(|c| c.borrow().as_ref().map(|st| st.owner));
                            let _ = DestroyWindow(hwnd);
                            if let Some(owner) = owner {
                                super::open_about_overlay(owner);
                                let _ = SetForegroundWindow(owner);
                            }
                        }
                        TAB_GENERAL | _ => {}
                    },
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let cleanup = SETTINGS_STATE.with(|c| c.borrow_mut().take());
            if let Some(st) = cleanup {
                if let Some(font) = st.edit_font {
                    let _ = DeleteObject(HGDIOBJ(font.0));
                }
                let _ = DeleteObject(HGDIOBJ(st.edit_light_brush.0));
                let _ = DeleteObject(HGDIOBJ(st.edit_dark_brush.0));
                let _ = InvalidateRect(Some(st.owner), None, false);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
