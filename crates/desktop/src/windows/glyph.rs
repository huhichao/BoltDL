// Geometry is in logical pixels around the centre of a 16 × 16 box.
// Render at the destination DPI so the strokes don't depend on font fallback.
#[derive(Clone, Copy)]
pub(super) enum Glyph {
    Sun,
    Moon,
    Monitor,
    Settings,
    Download,
    Plus,
}

fn segment(x: f32, y: f32, a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (u, v) = (x - a.0, y - a.1);
    let t = ((u * dx + v * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
    (u - t * dx).hypot(v - t * dy)
}

impl Glyph {
    // Distance to the stroke centreline. Mirroring the angular sector gives
    // identical rounded teeth and rays without storing a polygon for each DPI.
    fn distance(self, x: f32, y: f32) -> f32 {
        match self {
            Self::Sun => {
                let (u, v) = (x.abs().max(y.abs()), x.abs().min(y.abs()));
                (x.hypot(y) - 3.1)
                    .abs()
                    .min(segment(u, v, (5.6, 0.), (6.9, 0.)))
                    .min(segment(u, v, (3.96, 3.96), (4.88, 4.88)))
            }
            Self::Moon => {
                let outer = (x - 0.35).hypot(y + 0.35) - 6.45;
                let inner = (x - 3.).hypot(y + 3.) - 5.5;
                outer.max(-inner).abs()
            }
            Self::Monitor => {
                let u = x.abs() - 5.1;
                let v = (y + 1.5).abs() - 3.;
                let frame = u.max(0.).hypot(v.max(0.)) + u.max(v).min(0.) - 1.5;
                frame
                    .abs()
                    .min(segment(x, y, (0., 3.), (0., 6.)))
                    .min(segment(x, y, (-3., 6.), (3., 6.)))
            }
            Self::Settings => {
                let r = x.hypot(y);
                let angle = x.abs().atan2(y.abs());
                let step = std::f32::consts::FRAC_PI_3;
                let (sin, cos) = (angle - (angle / step).round() * step).abs().sin_cos();
                let (u, v) = (r * cos, r * sin);
                (r - 2.1)
                    .abs()
                    .min(segment(u, v, (6.65, 0.), (6.65, 1.1)))
                    .min(segment(u, v, (6.65, 1.1), (5.1, 1.7)))
                    .min(segment(u, v, (5.1, 1.7), (4.42, 2.55)))
            }
            Self::Download => segment(x, y, (0., -6.), (0., 3.))
                .min(segment(x.abs(), y, (0., 3.), (3.7, -0.7)))
                .min(segment(x, y, (-5., 6.), (5., 6.))),
            Self::Plus => {
                segment(x, y, (-5., 0.), (5., 0.)).min(segment(x, y, (0., -5.), (0., 5.)))
            }
        }
    }

    pub(super) fn coverage(self, x: i32, y: i32, size: i32) -> f32 {
        let scale = size as f32 / 16.;
        let logical = |n: i32| (n as f32 + 0.5) / scale - 8.;
        (0.5 + (0.75 - self.distance(logical(x), logical(y))) * scale).clamp(0., 1.)
    }
}

#[cfg(test)]
mod tests {
    use super::Glyph::*;

    #[test]
    fn glyphs_keep_their_weight_at_fractional_scale() {
        for icon in [Sun, Moon, Monitor, Settings, Download, Plus] {
            let mut reference = None;
            for size in [16, 20, 24, 28, 32, 48] {
                let mut ink = 0.;
                for y in 0..size {
                    for x in 0..size {
                        let alpha = icon.coverage(x, y, size);
                        assert!((0.0..=1.0).contains(&alpha));
                        ink += alpha;
                    }
                }
                let area = ink / (size * size) as f32;
                assert!((0.08..0.42).contains(&area));
                assert!((area - *reference.get_or_insert(area)).abs() < 0.035);
            }
        }
    }

    #[test]
    fn windows_resources_include_native_dpi_sizes() {
        let app = include_bytes!("../../../../assets/logo/dist/desktop/boltdl.ico");
        let tray = include_bytes!("../../../../assets/logo/dist/desktop/boltdl-tray.ico");
        for ico in [app.as_slice(), tray.as_slice()] {
            assert_eq!(&ico[..4], &[0, 0, 1, 0]);
            let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
            let entries = &ico[6..6 + 16 * count];
            for size in [16, 20, 24, 28, 32, 40, 48, 64] {
                let frame = entries
                    .chunks_exact(16)
                    .find(|frame| frame[0] == size && frame[1] == size)
                    .expect("missing icon size");
                let offset = u32::from_le_bytes(frame[12..16].try_into().unwrap()) as usize;
                assert_eq!(&ico[offset..offset + 8], b"\x89PNG\r\n\x1a\n");
                for axis in [16, 20] {
                    assert_eq!(
                        &ico[offset + axis..offset + axis + 4],
                        &(size as u32).to_be_bytes()
                    );
                }
            }
        }
    }
}
