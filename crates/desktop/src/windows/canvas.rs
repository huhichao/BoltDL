#![allow(unsafe_op_in_unsafe_fn)]

use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, DrawTextW, GdiFlush,
    SelectObject, SetBkMode, SetTextColor, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    DRAW_TEXT_FORMAT, DT_NOPREFIX, HBITMAP, HDC, HFONT, HGDIOBJ, SRCCOPY, TRANSPARENT,
};

#[inline]
pub(crate) fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
}

#[inline]
pub(crate) fn unpack_rgb(c: COLORREF) -> (u8, u8, u8) {
    let v = c.0;
    ((v & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, ((v >> 16) & 0xFF) as u8)
}

#[inline]
fn pack_bgra(r: u8, g: u8, b: u8) -> u32 {
    ((r as u32) << 16) | ((g as u32) << 8) | (b as u32) | 0xFF00_0000
}

#[inline]
fn unpack_bgra(px: u32) -> (u8, u8, u8) {
    (((px >> 16) & 0xFF) as u8, ((px >> 8) & 0xFF) as u8, (px & 0xFF) as u8)
}

#[inline]
fn blend_over(dst: u32, sr: u8, sg: u8, sb: u8, alpha: f32) -> u32 {
    if alpha <= 0.001 {
        return dst;
    }
    if alpha >= 0.999 {
        return pack_bgra(sr, sg, sb);
    }
    let (dr, dg, db) = unpack_bgra(dst);
    let inv = 1.0 - alpha;
    let r = (sr as f32 * alpha + dr as f32 * inv + 0.5) as u8;
    let g = (sg as f32 * alpha + dg as f32 * inv + 0.5) as u8;
    let b = (sb as f32 * alpha + db as f32 * inv + 0.5) as u8;
    pack_bgra(r, g, b)
}

#[inline]
fn blend_fill_and_border(
    dst: u32,
    fr: u8,
    fg: u8,
    fb: u8,
    br: u8,
    bg: u8,
    bb: u8,
    w_fill: f32,
    w_border: f32,
) -> u32 {
    let w_bg = (1.0 - w_fill - w_border).max(0.0);
    if w_bg <= 0.001 && w_border <= 0.001 {
        return pack_bgra(fr, fg, fb);
    }
    if w_bg <= 0.001 && w_fill <= 0.001 {
        return pack_bgra(br, bg, bb);
    }
    let (dr, dg, db) = unpack_bgra(dst);
    let r = (fr as f32 * w_fill + br as f32 * w_border + dr as f32 * w_bg + 0.5)
        .clamp(0.0, 255.0) as u8;
    let g = (fg as f32 * w_fill + bg as f32 * w_border + dg as f32 * w_bg + 0.5)
        .clamp(0.0, 255.0) as u8;
    let b = (fb as f32 * w_fill + bb as f32 * w_border + db as f32 * w_bg + 0.5)
        .clamp(0.0, 255.0) as u8;
    pack_bgra(r, g, b)
}

/// Signed distance to an axis-aligned rounded rectangle centered at `(cx, cy)`
/// with half-extents `(hx, hy)` and corner radius `rad`. Negative inside.
#[inline]
fn sdf_round_rect(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, rad: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - rad);
    let qy = (py - cy).abs() - (hy - rad);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - rad
}

#[inline]
fn point_in_poly(x: f32, y: f32, pts: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let n = pts.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = pts[i];
        let (xj, yj) = pts[j];
        let intersect = ((yi > y) != (yj > y))
            && (x < (xj - xi) * (y - yi) / (yj - yi) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Top-down 32-bit BGRA DIBSection offscreen canvas combining zero-DLL analytic SDF
/// anti-aliased vector graphics with native GDI ClearType text rendering.
pub(crate) struct Canvas {
    mem_dc: HDC,
    bmp: HBITMAP,
    old_bmp: HGDIOBJ,
    bits: *mut u32,
    width: i32,
    height: i32,
    gdi_dirty: bool,
}

impl Canvas {
    pub(crate) unsafe fn new(target_hdc: HDC, width: i32, height: i32) -> Option<Self> {
        let w = width.max(1);
        let h = height.max(1);
        let mem_dc = CreateCompatibleDC(Some(target_hdc));
        if mem_dc.is_invalid() {
            return None;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut raw_bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(bmp) = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut raw_bits, None, 0)
        else {
            let _ = DeleteDC(mem_dc);
            return None;
        };
        if bmp.is_invalid() || raw_bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(bmp.0));
            let _ = DeleteDC(mem_dc);
            return None;
        }

        let old_bmp = SelectObject(mem_dc, HGDIOBJ(bmp.0));
        Some(Self {
            mem_dc,
            bmp,
            old_bmp,
            bits: raw_bits as *mut u32,
            width: w,
            height: h,
            gdi_dirty: false,
        })
    }

    #[inline]
    unsafe fn sync_for_cpu(&mut self) {
        if self.gdi_dirty {
            let _ = GdiFlush();
            self.gdi_dirty = false;
        }
    }

    #[inline]
    fn pixels_mut(&mut self) -> &mut [u32] {
        unsafe {
            self.sync_for_cpu();
            std::slice::from_raw_parts_mut(self.bits, (self.width as usize) * (self.height as usize))
        }
    }

    pub(crate) fn clear(&mut self, color: COLORREF) {
        let (r, g, b) = unpack_rgb(color);
        let px = pack_bgra(r, g, b);
        self.pixels_mut().fill(px);
    }

    pub(crate) fn fill_rect(&mut self, rect: RECT, color: COLORREF) {
        let x0 = rect.left.max(0).min(self.width);
        let y0 = rect.top.max(0).min(self.height);
        let x1 = rect.right.max(0).min(self.width);
        let y1 = rect.bottom.max(0).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let (r, g, b) = unpack_rgb(color);
        let px = pack_bgra(r, g, b);
        let stride = self.width as usize;
        let buf = self.pixels_mut();
        for y in y0..y1 {
            let row = (y as usize) * stride;
            buf[row + x0 as usize..row + x1 as usize].fill(px);
        }
    }

    /// Semi-transparent tinted scrim overlay over `rect`.
    pub(crate) fn dim_rect(&mut self, rect: RECT, color: COLORREF, alpha: f32) {
        let a = alpha.clamp(0.0, 1.0);
        if a <= 0.001 {
            return;
        }
        let x0 = rect.left.max(0).min(self.width);
        let y0 = rect.top.max(0).min(self.height);
        let x1 = rect.right.max(0).min(self.width);
        let y1 = rect.bottom.max(0).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let (sr, sg, sb) = unpack_rgb(color);
        let ai = (a * 256.0).round() as u32;
        let inv = 256 - ai;
        let sr_a = sr as u32 * ai;
        let sg_a = sg as u32 * ai;
        let sb_a = sb as u32 * ai;
        let stride = self.width as usize;
        let buf = self.pixels_mut();
        for y in y0..y1 {
            let row = (y as usize) * stride;
            for px in &mut buf[row + x0 as usize..row + x1 as usize] {
                let v = *px;
                let dr = (v >> 16) & 0xFF;
                let dg = (v >> 8) & 0xFF;
                let db = v & 0xFF;
                let r = (sr_a + dr * inv + 128) >> 8;
                let g = (sg_a + dg * inv + 128) >> 8;
                let b = (sb_a + db * inv + 128) >> 8;
                *px = (r << 16) | (g << 8) | b | 0xFF00_0000;
            }
        }
    }

    /// Soft analytic SDF drop shadow behind a rounded card (skips the opaque card interior).
    pub(crate) fn draw_drop_shadow(
        &mut self,
        rect: RECT,
        radius: f32,
        spread: f32,
        offset_y: f32,
        max_alpha: f32,
    ) {
        if spread <= 0.5 || max_alpha <= 0.001 {
            return;
        }
        let pad = spread.ceil() as i32 + 1;
        let oy = offset_y.round() as i32;
        let x0 = (rect.left - pad).max(0).min(self.width);
        let y0 = (rect.top + oy - pad).max(0).min(self.height);
        let x1 = (rect.right + pad).max(0).min(self.width);
        let y1 = (rect.bottom + oy + pad).max(0).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let rw = (rect.right - rect.left) as f32;
        let rh = (rect.bottom - rect.top) as f32;
        let cx = (rect.left + rect.right) as f32 * 0.5;
        let cy = (rect.top + rect.bottom) as f32 * 0.5 + offset_y;
        let hx = rw * 0.5;
        let hy = rh * 0.5;
        let rad = radius.max(0.0).min(hx).min(hy);

        // Skip pixels strictly covered by the card itself (before offset_y)
        let skip_y0 = (rect.top + rad.ceil() as i32).max(y0).min(y1);
        let skip_y1 = (rect.bottom - rad.ceil() as i32).max(skip_y0).min(y1);
        let skip_x0 = (rect.left + 1).max(x0).min(x1);
        let skip_x1 = (rect.right - 1).max(skip_x0).min(x1);

        let inv_spread = 1.0 / spread;
        let stride = self.width as usize;
        let buf = self.pixels_mut();

        for y in y0..y1 {
            let row = (y as usize) * stride;
            let py = y as f32 + 0.5;
            let skip_mid = y >= skip_y0 && y < skip_y1 && skip_x0 < skip_x1;
            let ranges = if skip_mid {
                [(x0, skip_x0), (skip_x1, x1)]
            } else {
                [(x0, x1), (0, 0)]
            };
            for (rx0, rx1) in ranges {
                for x in rx0..rx1 {
                    let d = sdf_round_rect(x as f32 + 0.5, py, cx, cy, hx, hy, rad);
                    if d >= spread {
                        continue;
                    }
                    let t = (1.0 - d.max(0.0) * inv_spread).clamp(0.0, 1.0);
                    let a = max_alpha * t * t * t;
                    if a > 0.002 {
                        buf[row + x as usize] = blend_over(buf[row + x as usize], 0, 0, 0, a);
                    }
                }
            }
        }
    }

    /// Crisp anti-aliased `×` icon using distance to two diagonal segments.
    pub(crate) fn draw_close_x(
        &mut self,
        cx: f32,
        cy: f32,
        half: f32,
        thickness: f32,
        color: COLORREF,
    ) {
        let half_t = (thickness * 0.5).max(0.5);
        let pad = (half + half_t + 1.5).ceil() as i32;
        let x0 = (cx.floor() as i32 - pad).max(0).min(self.width);
        let y0 = (cy.floor() as i32 - pad).max(0).min(self.height);
        let x1 = (cx.ceil() as i32 + pad).max(0).min(self.width);
        let y1 = (cy.ceil() as i32 + pad).max(0).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let seg_dist = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
            let abx = bx - ax;
            let aby = by - ay;
            let apx = px - ax;
            let apy = py - ay;
            let t = ((apx * abx + apy * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
            let dx = apx - abx * t;
            let dy = apy - aby * t;
            (dx * dx + dy * dy).sqrt()
        };
        let (r, g, b) = unpack_rgb(color);
        let stride = self.width as usize;
        let buf = self.pixels_mut();
        for y in y0..y1 {
            let row = (y as usize) * stride;
            let py = y as f32 + 0.5;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let d1 = seg_dist(px, py, cx - half, cy - half, cx + half, cy + half);
                let d2 = seg_dist(px, py, cx + half, cy - half, cx - half, cy + half);
                let d = d1.min(d2) - half_t;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    buf[row + x as usize] = blend_over(buf[row + x as usize], r, g, b, cov);
                }
            }
        }
    }

    /// Crisp anti-aliased checkmark `✓` centered at `(cx, cy)` inside a box of `size`.
    pub(crate) fn draw_checkmark(
        &mut self,
        cx: f32,
        cy: f32,
        size: f32,
        thickness: f32,
        color: COLORREF,
    ) {
        let half_t = (thickness * 0.5).max(0.5);
        let pad = (size * 0.5 + half_t + 1.5).ceil() as i32;
        let x0 = (cx.floor() as i32 - pad).max(0).min(self.width);
        let y0 = (cy.floor() as i32 - pad).max(0).min(self.height);
        let x1 = (cx.ceil() as i32 + pad).max(0).min(self.width);
        let y1 = (cy.ceil() as i32 + pad).max(0).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let ax = cx - 0.27 * size;
        let ay = cy + 0.02 * size;
        let bx = cx - 0.06 * size;
        let by = cy + 0.23 * size;
        let dx_c = cx + 0.28 * size;
        let dy_c = cy - 0.20 * size;
        let seg_dist = |px: f32, py: f32, x_a: f32, y_a: f32, x_b: f32, y_b: f32| -> f32 {
            let abx = x_b - x_a;
            let aby = y_b - y_a;
            let apx = px - x_a;
            let apy = py - y_a;
            let t = ((apx * abx + apy * aby) / (abx * abx + aby * aby)).clamp(0.0, 1.0);
            let rx = apx - abx * t;
            let ry = apy - aby * t;
            (rx * rx + ry * ry).sqrt()
        };
        let (r, g, b) = unpack_rgb(color);
        let stride = self.width as usize;
        let buf = self.pixels_mut();
        for y in y0..y1 {
            let row = (y as usize) * stride;
            let py = y as f32 + 0.5;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let d1 = seg_dist(px, py, ax, ay, bx, by);
                let d2 = seg_dist(px, py, bx, by, dx_c, dy_c);
                let d = d1.min(d2) - half_t;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                if cov > 0.0 {
                    buf[row + x as usize] = blend_over(buf[row + x as usize], r, g, b, cov);
                }
            }
        }
    }

    /// Analytic SDF anti-aliased rounded rectangle with optional crisp border.
    pub(crate) fn fill_round_rect(
        &mut self,
        rect: RECT,
        radius: f32,
        fill: COLORREF,
        border: Option<(COLORREF, f32)>,
    ) {
        let rw = (rect.right - rect.left) as f32;
        let rh = (rect.bottom - rect.top) as f32;
        if rw <= 0.0 || rh <= 0.0 {
            return;
        }

        let x0 = (rect.left - 1).max(0).min(self.width);
        let y0 = (rect.top - 1).max(0).min(self.height);
        let x1 = (rect.right + 1).max(0).min(self.width);
        let y1 = (rect.bottom + 1).max(0).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let cx = (rect.left + rect.right) as f32 * 0.5;
        let cy = (rect.top + rect.bottom) as f32 * 0.5;
        let hx = rw * 0.5;
        let hy = rh * 0.5;
        let rad = radius.max(0.0).min(hx).min(hy);

        let (fr, fg, fb) = unpack_rgb(fill);
        let fill_px = pack_bgra(fr, fg, fb);
        let stride = self.width as usize;
        let buf = self.pixels_mut();

        match border {
            None => {
                // Fast interior span bounds where coverage is guaranteed 1.0
                let inner_y0 = (rect.top + rad.ceil() as i32 + 1).max(y0).min(y1);
                let inner_y1 = (rect.bottom - rad.ceil() as i32 - 1).max(inner_y0).min(y1);
                let inner_x0 = (rect.left + 1).max(x0).min(x1);
                let inner_x1 = (rect.right - 1).max(inner_x0).min(x1);

                for y in y0..y1 {
                    let row = (y as usize) * stride;
                    let py = y as f32 + 0.5;
                    if y >= inner_y0 && y < inner_y1 {
                        // Left edge
                        for x in x0..inner_x0 {
                            let d = sdf_round_rect(x as f32 + 0.5, py, cx, cy, hx, hy, rad);
                            let cov = (0.5 - d).clamp(0.0, 1.0);
                            if cov > 0.0 {
                                buf[row + x as usize] = blend_over(buf[row + x as usize], fr, fg, fb, cov);
                            }
                        }
                        // Solid interior span
                        if inner_x0 < inner_x1 {
                            buf[row + inner_x0 as usize..row + inner_x1 as usize].fill(fill_px);
                        }
                        // Right edge
                        for x in inner_x1..x1 {
                            let d = sdf_round_rect(x as f32 + 0.5, py, cx, cy, hx, hy, rad);
                            let cov = (0.5 - d).clamp(0.0, 1.0);
                            if cov > 0.0 {
                                buf[row + x as usize] = blend_over(buf[row + x as usize], fr, fg, fb, cov);
                            }
                        }
                    } else {
                        for x in x0..x1 {
                            let d = sdf_round_rect(x as f32 + 0.5, py, cx, cy, hx, hy, rad);
                            let cov = (0.5 - d).clamp(0.0, 1.0);
                            if cov > 0.0 {
                                buf[row + x as usize] = blend_over(buf[row + x as usize], fr, fg, fb, cov);
                            }
                        }
                    }
                }
            }
            Some((bcol, bw_raw)) => {
                let bw = bw_raw.max(0.5);
                let (br, bg, bb) = unpack_rgb(bcol);
                let inset_y = (rad.max(bw) + 1.5).ceil() as i32;
                let inset_x = (bw + 1.5).ceil() as i32;
                let inner_y0 = (rect.top + inset_y).max(y0).min(y1);
                let inner_y1 = (rect.bottom - inset_y).max(inner_y0).min(y1);
                let inner_x0 = (rect.left + inset_x).max(x0).min(x1);
                let inner_x1 = (rect.right - inset_x).max(inner_x0).min(x1);

                for y in y0..y1 {
                    let row = (y as usize) * stride;
                    let py = y as f32 + 0.5;
                    if y >= inner_y0 && y < inner_y1 {
                        for x in x0..inner_x0 {
                            let d = sdf_round_rect(x as f32 + 0.5, py, cx, cy, hx, hy, rad);
                            let cov_out = (0.5 - d).clamp(0.0, 1.0);
                            if cov_out > 0.0 {
                                let cov_in = (0.5 - (d + bw)).clamp(0.0, cov_out);
                                buf[row + x as usize] = blend_fill_and_border(
                                    buf[row + x as usize],
                                    fr, fg, fb, br, bg, bb,
                                    cov_in,
                                    cov_out - cov_in,
                                );
                            }
                        }
                        if inner_x0 < inner_x1 {
                            buf[row + inner_x0 as usize..row + inner_x1 as usize].fill(fill_px);
                        }
                        for x in inner_x1..x1 {
                            let d = sdf_round_rect(x as f32 + 0.5, py, cx, cy, hx, hy, rad);
                            let cov_out = (0.5 - d).clamp(0.0, 1.0);
                            if cov_out > 0.0 {
                                let cov_in = (0.5 - (d + bw)).clamp(0.0, cov_out);
                                buf[row + x as usize] = blend_fill_and_border(
                                    buf[row + x as usize],
                                    fr, fg, fb, br, bg, bb,
                                    cov_in,
                                    cov_out - cov_in,
                                );
                            }
                        }
                    } else {
                        for x in x0..x1 {
                            let d = sdf_round_rect(x as f32 + 0.5, py, cx, cy, hx, hy, rad);
                            let cov_out = (0.5 - d).clamp(0.0, 1.0);
                            if cov_out > 0.0 {
                                let cov_in = (0.5 - (d + bw)).clamp(0.0, cov_out);
                                buf[row + x as usize] = blend_fill_and_border(
                                    buf[row + x as usize],
                                    fr, fg, fb, br, bg, bb,
                                    cov_in,
                                    cov_out - cov_in,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    /// Analytic SDF anti-aliased circle with optional border.
    pub(crate) fn fill_circle(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        fill: COLORREF,
        border: Option<(COLORREF, f32)>,
    ) {
        if radius <= 0.0 {
            return;
        }
        let x0 = (cx - radius - 1.5).floor() as i32;
        let y0 = (cy - radius - 1.5).floor() as i32;
        let x1 = (cx + radius + 1.5).ceil() as i32;
        let y1 = (cy + radius + 1.5).ceil() as i32;
        let x0 = x0.max(0).min(self.width);
        let y0 = y0.max(0).min(self.height);
        let x1 = x1.max(0).min(self.width);
        let y1 = y1.max(0).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let (fr, fg, fb) = unpack_rgb(fill);
        let stride = self.width as usize;
        let buf = self.pixels_mut();

        match border {
            None => {
                for y in y0..y1 {
                    let row = (y as usize) * stride;
                    let dy = y as f32 + 0.5 - cy;
                    for x in x0..x1 {
                        let dx = x as f32 + 0.5 - cx;
                        let d = (dx * dx + dy * dy).sqrt() - radius;
                        let cov = (0.5 - d).clamp(0.0, 1.0);
                        if cov > 0.0 {
                            buf[row + x as usize] = blend_over(buf[row + x as usize], fr, fg, fb, cov);
                        }
                    }
                }
            }
            Some((bcol, bw_raw)) => {
                let bw = bw_raw.max(0.5);
                let (br, bg, bb) = unpack_rgb(bcol);
                for y in y0..y1 {
                    let row = (y as usize) * stride;
                    let dy = y as f32 + 0.5 - cy;
                    for x in x0..x1 {
                        let dx = x as f32 + 0.5 - cx;
                        let d = (dx * dx + dy * dy).sqrt() - radius;
                        let cov_out = (0.5 - d).clamp(0.0, 1.0);
                        if cov_out > 0.0 {
                            let cov_in = (0.5 - (d + bw)).clamp(0.0, cov_out);
                            buf[row + x as usize] = blend_fill_and_border(
                                buf[row + x as usize],
                                fr, fg, fb, br, bg, bb,
                                cov_in,
                                cov_out - cov_in,
                            );
                        }
                    }
                }
            }
        }
    }

    /// 4x4 stratified supersampled polygon rasterizer for crisp diagonal edges.
    pub(crate) fn fill_polygon_aa(&mut self, pts: &[(f32, f32)], color: COLORREF) {
        if pts.len() < 3 {
            return;
        }
        let mut min_x = f32::INFINITY;
        let mut min_y = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        let mut max_y = f32::NEG_INFINITY;
        for &(x, y) in pts {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
        let x0 = (min_x.floor() as i32 - 1).max(0).min(self.width);
        let y0 = (min_y.floor() as i32 - 1).max(0).min(self.height);
        let x1 = (max_x.ceil() as i32 + 1).max(0).min(self.width);
        let y1 = (max_y.ceil() as i32 + 1).max(0).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let (r, g, b) = unpack_rgb(color);
        let stride = self.width as usize;
        let buf = self.pixels_mut();
        const SUBS: [f32; 4] = [0.125, 0.375, 0.625, 0.875];

        for y in y0..y1 {
            let row = (y as usize) * stride;
            let yf = y as f32;
            for x in x0..x1 {
                let xf = x as f32;
                let mut hits = 0u32;
                for &sy in &SUBS {
                    let py = yf + sy;
                    for &sx in &SUBS {
                        if point_in_poly(xf + sx, py, pts) {
                            hits += 1;
                        }
                    }
                }
                if hits > 0 {
                    let alpha = hits as f32 / 16.0;
                    buf[row + x as usize] = blend_over(buf[row + x as usize], r, g, b, alpha);
                }
            }
        }
    }

    pub(crate) fn draw_velocity_bolt(&mut self, ox: f32, oy: f32, size: f32) {
        let s = size / 256.0;
        let pt = |x: f32, y: f32| (ox + x * s, oy + y * s);
        let top_pts = [
            pt(143.4, 20.0),
            pt(195.4, 20.0),
            pt(172.3, 60.0),
            pt(120.3, 60.0),
        ];
        self.fill_polygon_aa(&top_pts, rgb(34, 199, 255));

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
        self.fill_polygon_aa(&body_pts, rgb(15, 111, 255));
    }

    pub(crate) fn glyph(&mut self, glyph: super::glyph::Glyph, left: i32, top: i32, size: i32, color: COLORREF) {
        let (r, g, b) = unpack_rgb(color);
        let (width, height) = (self.width, self.height);
        let pixels = self.pixels_mut();
        for y in top.max(0)..(top + size).min(height) {
            for x in left.max(0)..(left + size).min(width) {
                let coverage = glyph.coverage(x - left, y - top, size);
                let pixel = &mut pixels[y as usize * width as usize + x as usize];
                *pixel = blend_over(*pixel, r, g, b, coverage);
            }
        }
    }

    pub(crate) unsafe fn text_width(&self, text: &str, font: HFONT) -> i32 {
        use windows::Win32::{Foundation::SIZE, Graphics::Gdi::GetTextExtentPoint32W};
        let old = SelectObject(self.mem_dc, HGDIOBJ(font.0));
        let mut size = SIZE::default();
        let wide: Vec<_> = text.encode_utf16().collect();
        let _ = GetTextExtentPoint32W(self.mem_dc, &wide, &mut size);
        SelectObject(self.mem_dc, old);
        size.cx
    }

    pub(crate) unsafe fn draw_text(
        &mut self,
        text: &str,
        mut rect: RECT,
        font: HFONT,
        color: COLORREF,
        flags: DRAW_TEXT_FORMAT,
    ) {
        let old_font = SelectObject(self.mem_dc, HGDIOBJ(font.0));
        SetTextColor(self.mem_dc, color);
        SetBkMode(self.mem_dc, TRANSPARENT);
        let mut wide: Vec<u16> = text.encode_utf16().collect();
        let _ = DrawTextW(self.mem_dc, &mut wide, &mut rect, flags | DT_NOPREFIX);
        SelectObject(self.mem_dc, old_font);
        self.gdi_dirty = true;
    }

    pub(crate) unsafe fn blit_to(&self, target_hdc: HDC) {
        let _ = BitBlt(
            target_hdc,
            0,
            0,
            self.width,
            self.height,
            Some(self.mem_dc),
            0,
            0,
            SRCCOPY,
        );
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem_dc, self.old_bmp);
            let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdf_round_rect_inside_and_outside() {
        // 100x40 box centered at (50, 20), half-extents (50, 20), radius 8
        assert!(sdf_round_rect(50.0, 20.0, 50.0, 20.0, 50.0, 20.0, 8.0) < -10.0);
        // Corner pixel at (0.5, 0.5) should be strictly outside radius-8 corner
        assert!(sdf_round_rect(0.5, 0.5, 50.0, 20.0, 50.0, 20.0, 8.0) > 1.0);
        // Top midpoint (50, 0) lies exactly on the boundary
        assert!(sdf_round_rect(50.0, 0.0, 50.0, 20.0, 50.0, 20.0, 8.0).abs() < 1e-4);
    }

    #[test]
    fn blend_fill_and_border_preserves_opaque_colors() {
        let dst = pack_bgra(250, 250, 250);
        assert_eq!(
            blend_fill_and_border(dst, 18, 118, 246, 200, 200, 200, 1.0, 0.0),
            pack_bgra(18, 118, 246)
        );
        assert_eq!(
            blend_fill_and_border(dst, 18, 118, 246, 200, 200, 200, 0.0, 1.0),
            pack_bgra(200, 200, 200)
        );
    }
}
