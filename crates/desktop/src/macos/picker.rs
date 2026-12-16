use super::{
    CGPoint, CGRect, CGSize, MainThreadMarker, NSAlert, NSAlertFirstButtonReturn,
    NSButton, NSControlStateValueOn, NSScrollView, NSView, ns_str,
};

pub(super) fn show(
    mtm: MainThreadMarker,
    request: &boltdl_core::engine::TorrentPicker,
    zh: bool,
) -> Vec<usize> {
    // Limit the number of AppKit views even for torrents with thousands of entries.
    const PAGE: usize = 128;
    let count = request.files.len();
    let mut selected = vec![request.initial.is_none(); count];
    if let Some(initial) = &request.initial {
        for &i in initial {
            if let Some(value) = selected.get_mut(i) {
                *value = true;
            }
        }
    }
    let mut page = 0;
    loop {
        let start = page * PAGE;
        let end = (start + PAGE).min(count);
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&ns_str(if zh {
            "选择要下载的文件"
        } else {
            "Select files to download"
        }));
        alert.setInformativeText(&ns_str(&format!(
            "{}  ({}–{} / {})",
            request.name,
            start + 1,
            end,
            count
        )));
        alert.addButtonWithTitle(&ns_str(if zh { "下载" } else { "Download" }));
        alert.addButtonWithTitle(&ns_str(if zh { "暂停" } else { "Pause" }));

        alert.addButtonWithTitle(&ns_str(if zh { "全选" } else { "All" }));
        alert.addButtonWithTitle(&ns_str(if zh { "全不选" } else { "None" }));
        if count > PAGE {
            alert
                .addButtonWithTitle(&ns_str(if zh { "上一页" } else { "Previous" }))
                .setEnabled(start > 0);
            alert
                .addButtonWithTitle(&ns_str(if zh { "下一页" } else { "Next" }))
                .setEnabled(end < count);
        }
        let height = (end - start) as f64 * 24.0;
        let scroll = NSScrollView::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(0., 0.), CGSize::new(500., height.min(320.))),
        );
        scroll.setHasVerticalScroller(true);
        scroll.setHasHorizontalScroller(true);
        scroll.setAutohidesScrollers(true);
        let view = NSView::initWithFrame(
            mtm.alloc(),
            CGRect::new(CGPoint::new(0., 0.), CGSize::new(500., height)),
        );
        let mut width = 500.0_f64;
        let mut boxes = Vec::new();
        for (i, file) in request.files[start..end].iter().enumerate() {
            let title = ns_str(&crate::picker::label(file));
            let checkbox =
                unsafe { NSButton::checkboxWithTitle_target_action(&title, None, None, mtm) };
            checkbox.sizeToFit();
            width = width.max(checkbox.frame().size.width + 12.);
            checkbox.setFrameOrigin(CGPoint::new(4., height - (i + 1) as f64 * 24. + 2.));
            if selected[start + i] {
                checkbox.setState(NSControlStateValueOn);
            }
            view.addSubview(&checkbox);
            boxes.push(checkbox);
        }
        view.setFrameSize(CGSize::new(width, height));
        scroll.setDocumentView(Some(&view));
        view.scrollPoint(CGPoint::new(0., height - scroll.contentSize().height));
        alert.setAccessoryView(Some(&scroll));
        let action = alert.runModal() - NSAlertFirstButtonReturn;
        for (value, button) in selected[start..end].iter_mut().zip(boxes) {
            *value = button.state() == NSControlStateValueOn;
        }
        match action {
            0 => {
                return selected
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &v)| v.then_some(i))
                    .collect();
            }
            2 => selected.fill(true),
            3 => selected.fill(false),
            4 if start > 0 => page -= 1,
            5 if end < count => page += 1,
            _ => return Vec::new(),
        }
    }
}
