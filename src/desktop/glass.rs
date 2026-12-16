use super::*;
use windows_sys::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows_sys::Win32::UI::Controls::MARGINS;

pub(super) fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

pub(super) struct Palette {
    pub text: u32,
    pub muted: u32,
    pub tile: u32,
    pub selected: u32,
    pub accent: u32,
    pub base: u32,
}

impl Palette {
    pub fn new(light: bool) -> Self {
        if light {
            Self {
                text: rgb(29, 34, 50),
                muted: rgb(66, 75, 96),
                tile: rgb(227, 233, 245),
                selected: rgb(193, 214, 247),
                accent: rgb(45, 98, 197),
                base: rgb(240, 244, 251),
            }
        } else {
            Self {
                text: rgb(250, 250, 255),
                muted: rgb(190, 202, 220),
                tile: rgb(39, 49, 69),
                selected: rgb(55, 75, 107),
                accent: rgb(148, 193, 255),
                base: rgb(24, 30, 43),
            }
        }
    }
}

pub(super) unsafe fn backdrop(h: HWND, enabled: bool, light: bool) -> bool {
    let contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..zeroed()
    };
    let mut contrast = contrast;
    let high_contrast = SystemParametersInfoW(
        SPI_GETHIGHCONTRAST,
        contrast.cbSize,
        &mut contrast as *mut _ as _,
        0,
    ) != 0
        && contrast.dwFlags & HCF_HIGHCONTRASTON != 0;
    let dark = i32::from(!light);
    let kind = if enabled && !high_contrast {
        DWMSBT_TRANSIENTWINDOW
    } else {
        DWMSBT_NONE
    };
    let applied = DwmSetWindowAttribute(
        h,
        DWMWA_SYSTEMBACKDROP_TYPE as u32,
        &kind as *const _ as _,
        4,
    ) >= 0;
    DwmSetWindowAttribute(
        h,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        &dark as *const _ as _,
        4,
    );
    let full = applied && kind == DWMSBT_TRANSIENTWINDOW;
    let amount = if full { -1 } else { 0 };
    let margins = MARGINS {
        cxLeftWidth: amount,
        cxRightWidth: amount,
        cyTopHeight: amount,
        cyBottomHeight: amount,
    };
    let extended = DwmExtendFrameIntoClientArea(h, &margins) >= 0;
    if full && !extended {
        let none = DWMSBT_NONE;
        DwmSetWindowAttribute(
            h,
            DWMWA_SYSTEMBACKDROP_TYPE as u32,
            &none as *const _ as _,
            4,
        );
    }
    full && extended
}

pub(super) unsafe fn fill(dc: HDC, area: RECT, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &area, brush);
    DeleteObject(brush);
}

pub(super) fn area(x: i32, y: i32, width: i32, height: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}

pub(super) unsafe fn rounded(dc: HDC, r: RECT, radius: i32, fill: u32, border: Option<u32>) {
    let brush = CreateSolidBrush(fill);
    let pen = border.map(|color| CreatePen(PS_SOLID, 1, color));
    let old_brush = SelectObject(dc, brush);
    let old_pen = SelectObject(dc, pen.unwrap_or_else(|| GetStockObject(NULL_PEN)));
    RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
    if let Some(pen) = pen {
        DeleteObject(pen);
    }
    DeleteObject(brush);
}

pub(super) unsafe fn surface(dc: HDC, r: RECT, radius: i32, light: bool, composed: bool) {
    let palette = Palette::new(light);
    let border = if light {
        rgb(228, 237, 252)
    } else {
        rgb(113, 134, 168)
    };
    rounded(
        dc,
        r,
        radius,
        if composed { 0 } else { palette.base },
        Some(border),
    );
    if !composed {
        let start = if light {
            rgb(252, 254, 255)
        } else {
            rgb(56, 68, 89)
        };
        let end = if light {
            rgb(214, 225, 241)
        } else {
            rgb(21, 28, 43)
        };
        let corner = (radius - 2).max(1);
        let clip = CreateRoundRectRgn(
            r.left + 1,
            r.top + 1,
            r.right - 1,
            r.bottom - 1,
            corner,
            corner,
        );
        let saved = SaveDC(dc);
        if !clip.is_null() && saved != 0 {
            ExtSelectClipRgn(dc, clip, RGN_AND);
            let vertex = |x, y, color: u32| TRIVERTEX {
                x,
                y,
                Red: ((color & 0xff) << 8) as u16,
                Green: (color & 0xff00) as u16,
                Blue: ((color >> 8) & 0xff00) as u16,
                Alpha: 0,
            };
            let vertices = [vertex(r.left, r.top, start), vertex(r.right, r.bottom, end)];
            let mesh = GRADIENT_RECT {
                UpperLeft: 0,
                LowerRight: 1,
            };
            GdiGradientFill(
                dc,
                vertices.as_ptr(),
                2,
                &mesh as *const _ as _,
                1,
                GRADIENT_FILL_RECT_V,
            );
        }
        if saved != 0 {
            RestoreDC(dc, saved);
        }
        if !clip.is_null() {
            DeleteObject(clip);
        }
    }
    let inset = r.left + radius / 2;
    let width = r.right - inset - radius / 2;
    if width > 1 {
        let highlight = if light {
            rgb(251, 253, 255)
        } else {
            rgb(144, 164, 196)
        };
        fill(dc, area(inset, r.top + 1, width, 1), highlight);
        let lower_rim = if light {
            rgb(194, 212, 236)
        } else {
            rgb(65, 81, 110)
        };
        fill(dc, area(inset, r.bottom - 2, width, 1), lower_rim);
    }
}

pub(super) unsafe fn font(size: i32, weight: i32, face: &str) -> HFONT {
    CreateFontW(
        -size.max(8),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        1,
        0,
        0,
        4,
        0,
        w(face).as_ptr(),
    )
}

pub(super) unsafe fn label(
    dc: HDC,
    mut rect: RECT,
    value: &str,
    font: HFONT,
    color: u32,
    flags: u32,
) {
    let old = SelectObject(dc, font);
    SetBkMode(dc, TRANSPARENT as _);
    SetTextColor(dc, color);
    DrawTextW(dc, w(value).as_ptr(), -1, &mut rect, flags | DT_NOPREFIX);
    SelectObject(dc, old);
}
