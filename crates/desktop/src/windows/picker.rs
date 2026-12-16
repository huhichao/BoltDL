use super::{scale, to_wide};
use boltdl_core::engine::TorrentPicker;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*};
use windows::core::{PCWSTR, w};

#[repr(C, align(4))]
struct Template {
    dialog: DLGTEMPLATE,
    // No menu, default dialog class, empty title.
    strings: [u16; 3],
}

struct Choice<'a> {
    request: &'a TorrentPicker,
    zh: bool,
    selected: Vec<i32>,
}

pub(super) fn show(owner: HWND, request: &TorrentPicker, zh: bool) -> Vec<usize> {
    let template = Template {
        dialog: DLGTEMPLATE {
            style: (WS_POPUP | WS_CAPTION | WS_SYSMENU).0 | DS_CENTER as u32,
            cx: 320,
            cy: 190,
            ..Default::default()
        },
        strings: [0; 3],
    };
    let mut state = Choice {
        request,
        zh,
        selected: Vec::new(),
    };
    // DialogBox is synchronous. The template and state outlive the dialog.
    let result = unsafe {
        DialogBoxIndirectParamW(
            None,
            &template.dialog,
            Some(owner),
            Some(dialog),
            LPARAM(std::ptr::addr_of_mut!(state) as isize),
        )
    };
    if result != 1 {
        return Vec::new();
    }
    state.selected.into_iter().map(|i| i as usize).collect()
}

unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    match msg {
        WM_INITDIALOG => {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp.0);
            let state = &*(lp.0 as *const Choice);
            let title = if state.zh {
                "选择要下载的文件"
            } else {
                "Select files to download"
            };
            let title = to_wide(&format!("{title} — {}", state.request.name));
            let _ = SetWindowTextW(hwnd, PCWSTR(title.as_ptr()));
            let mut rect = RECT::default();
            let _ = GetClientRect(hwnd, &mut rect);
            let dpi = GetDpiForWindow(hwnd).max(96);
            let margin = scale(10, dpi);
            let bw = scale(100, dpi);
            let bh = scale(30, dpi);
            let y = rect.bottom - margin - bh;
            let Ok(list) = CreateWindowExW(
                WS_EX_CLIENTEDGE,
                w!("LISTBOX"),
                None,
                WS_CHILD
                    | WS_VISIBLE
                    | WS_VSCROLL
                    | WS_HSCROLL
                    | WS_TABSTOP
                    | WINDOW_STYLE(LBS_MULTIPLESEL as u32),
                margin,
                margin,
                rect.right - 2 * margin,
                y - 2 * margin,
                Some(hwnd),
                Some(HMENU(10 as _)),
                None,
                None,
            ) else {
                let _ = EndDialog(hwnd, 0);
                return 1;
            };
            let mut extent = 0;
            for (i, file) in state.request.files.iter().enumerate() {
                let label = to_wide(&crate::picker::label(file));
                extent = extent.max(label.len() * scale(16, dpi) as usize);
                if SendMessageW(
                    list,
                    LB_ADDSTRING,
                    None,
                    Some(LPARAM(label.as_ptr() as isize)),
                )
                .0 != i as isize
                {
                    let _ = EndDialog(hwnd, 0);
                    return 1;
                }
            }
            SendMessageW(list, LB_SETHORIZONTALEXTENT, Some(WPARAM(extent)), None);
            if let Some(indices) = &state.request.initial {
                for &i in indices {
                    SendMessageW(list, LB_SETSEL, Some(WPARAM(1)), Some(LPARAM(i as isize)));
                }
            } else {
                SendMessageW(list, LB_SETSEL, Some(WPARAM(1)), Some(LPARAM(-1)));
            }
            let labels = if state.zh {
                [w!("下载"), w!("暂停"), w!("全选"), w!("全不选")]
            } else {
                [w!("Download"), w!("Pause"), w!("All"), w!("None")]
            };
            for (i, label) in labels.into_iter().enumerate() {
                let x = if i < 2 {
                    rect.right - (2 - i as i32) * (bw + margin)
                } else {
                    margin + (i as i32 - 2) * (bw + margin)
                };
                let _ = CreateWindowExW(
                    Default::default(),
                    w!("BUTTON"),
                    label,
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP,
                    x,
                    y,
                    bw,
                    bh,
                    Some(hwnd),
                    Some(HMENU((i + 1) as _)),
                    None,
                    None,
                );
            }
            1
        }
        WM_COMMAND => {
            let id = wp.0 & 0xffff;
            let Ok(list) = GetDlgItem(Some(hwnd), 10) else {
                return 0;
            };
            match id {
                1 => {
                    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut Choice;
                    if ptr.is_null() {
                        return 0;
                    }
                    let len = (*ptr).request.files.len();
                    let mut selected = vec![0i32; len];
                    let n = SendMessageW(
                        list,
                        LB_GETSELITEMS,
                        Some(WPARAM(len)),
                        Some(LPARAM(selected.as_mut_ptr() as isize)),
                    )
                    .0;
                    selected.truncate(n.max(0) as usize);
                    (*ptr).selected = selected;
                    let _ = EndDialog(hwnd, 1);
                }
                2 => {
                    let _ = EndDialog(hwnd, 0);
                }
                3 | 4 => {
                    SendMessageW(
                        list,
                        LB_SETSEL,
                        Some(WPARAM(usize::from(id == 3))),
                        Some(LPARAM(-1)),
                    );
                }
                _ => return 0,
            }
            1
        }
        _ => 0,
    }
}
