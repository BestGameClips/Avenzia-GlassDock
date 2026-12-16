use super::*;

// Snell's law for a rounded glass edge viewed along the surface normal.
// Return the displacement in units of glass thickness.
fn displacement(slope: f32) -> f32 {
    let incidence = slope.clamp(0., 1.).asin();
    (incidence - (slope.clamp(0., 1.) / 1.49).asin()).tan()
}

fn tint(pixel: u32, light: bool, shine: f32) -> u32 {
    let tone = if light {
        [219., 233., 251.]
    } else {
        [24., 34., 55.]
    };
    let mut result = 0;
    for (channel, base) in tone.iter().enumerate() {
        let shift = 16 - channel * 8;
        let sample = ((pixel >> shift) & 255) as f32;
        let value = sample * 0.52 + base * 0.48;
        result |= ((value + (255. - value) * shine) as u32) << shift;
    }
    result
}

pub(super) unsafe fn draw(dc: HDC, d: &Dock, rects: &[RECT]) {
    let [x, y, width, height] = d.rect;
    let bounds = d.screen.bounds;
    if d.hidden
        || d.game
        || width < 8
        || height < 12
        || y <= bounds.top
        || y + height >= bounds.bottom
    {
        return;
    }
    let depth = (height / 5).min(48);
    let mut info: BITMAPINFO = zeroed();
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: size_of::<BITMAPINFOHEADER>() as _,
        biWidth: width,
        biHeight: -2 * depth,
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..zeroed()
    };
    let screen = GetDC(null_mut());
    if screen.is_null() {
        return;
    }
    let temp = CreateCompatibleDC(screen);
    let mut bits = null_mut();
    let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
    if !temp.is_null() && !bitmap.is_null() && !bits.is_null() {
        let old = SelectObject(temp, bitmap);
        for bottom in [false, true] {
            let available = if bottom {
                bounds.bottom - y - height
            } else {
                y - bounds.top
            };
            let rows = available.min(depth);
            let origin = if bottom { y + height } else { y - rows };
            if BitBlt(temp, 0, 0, width, rows, screen, x, origin, SRCCOPY) == 0 {
                continue;
            }
            GdiFlush();
            let pixels =
                std::slice::from_raw_parts_mut(bits.cast::<u32>(), (width * depth * 2) as usize);
            let (source, output) = pixels.split_at_mut((width * depth) as usize);
            for r in rects {
                if r.left < 0 || r.right > width || r.right - r.left < 4 {
                    continue;
                }
                let radius = (height / 3).min((r.right - r.left) / 2) as f32;
                for line in 0..depth {
                    let dy = radius - line as f32 - 0.5;
                    let arc = radius - (radius * radius - dy * dy).max(0.).sqrt();
                    let left = r.left + arc.ceil() as i32 + 1;
                    let right = r.right - arc.ceil() as i32 - 1;
                    if left >= right {
                        continue;
                    }
                    let slope = 1. - line as f32 / depth as f32;
                    let bend = displacement(slope);
                    let offset = ((rows - 1) as f32 * bend / 1.11).round() as i32;
                    let sy = if bottom { offset } else { rows - 1 - offset }.clamp(0, rows - 1);
                    let shine = if bottom { 0.25 } else { 0.52 } * slope.powi(6);
                    for col in left..right {
                        let normal = ((col as f32 - (r.right as f32 - radius)).max(0.)
                            + (col as f32 - (r.left as f32 + radius)).min(0.))
                            / radius.max(1.);
                        let sx = (col + (normal * bend * depth as f32).round() as i32)
                            .clamp(0, width - 1);
                        let sample = source[(sy * width + sx) as usize];
                        output[(line * width + col) as usize] = tint(sample, d.s.light, shine);
                    }
                    let target = if bottom { height - 1 - line } else { line };
                    GdiAlphaBlend(
                        dc,
                        left,
                        target,
                        right - left,
                        1,
                        temp,
                        left,
                        depth + line,
                        right - left,
                        1,
                        BLENDFUNCTION {
                            BlendOp: AC_SRC_OVER as u8,
                            BlendFlags: 0,
                            SourceConstantAlpha: (255. * slope.sqrt()) as u8,
                            AlphaFormat: 0,
                        },
                    );
                }
            }
            GdiFlush();
        }
        SelectObject(temp, old);
    }
    if !bitmap.is_null() {
        DeleteObject(bitmap);
    }
    if !temp.is_null() {
        DeleteDC(temp);
    }
    ReleaseDC(null_mut(), screen);
}

#[test]
fn edge_bends_more_than_center() {
    assert_eq!(displacement(0.), 0.);
    assert!(displacement(1.) > 1.);
    for n in 1..=100 {
        assert!(displacement(n as f32 / 100.) > displacement((n - 1) as f32 / 100.));
    }
}
