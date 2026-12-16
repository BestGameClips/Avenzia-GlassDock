use super::*;
use windows_sys::Win32::UI::Controls::*;

pub(super) struct Preview(HWND, isize);
impl Drop for Preview {
    fn drop(&mut self) {
        unsafe {
            DwmUnregisterThumbnail(self.1);
            DestroyWindow(self.0);
        }
    }
}
pub(super) unsafe fn preview(d: &Dock) -> Option<Preview> {
    let src = d.task(d.hover)?;
    let h = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        w("Static").as_ptr(),
        null(),
        WS_POPUP,
        0,
        0,
        1,
        1,
        d.h,
        null_mut(),
        GetModuleHandleW(null()),
        null(),
    );
    if h.is_null() {
        return None;
    }
    let mut id = 0;
    if DwmRegisterThumbnail(h, src, &mut id) < 0 {
        DestroyWindow(h);
        return None;
    }
    let view = Preview(h, id);
    let mut s = zeroed();
    if DwmQueryThumbnailSourceSize(id, &mut s) < 0 || s.cx <= 0 || s.cy <= 0 {
        return None;
    }
    let scale = (d.cell as f64 * 4.8 / s.cx as f64)
        .min(d.cell as f64 * 3.0 / s.cy as f64)
        .min(1.0);
    let width = (scale * s.cx as f64) as i32;
    let height = (scale * s.cy as f64) as i32;
    let x = (d.rect[0] + d.left() + d.hover * d.cell + d.cell / 2 - width / 2).clamp(
        d.screen.bounds.left,
        (d.screen.bounds.right - width).max(d.screen.bounds.left),
    );
    let y = if d.s.top {
        d.rect[1] + d.rect[3] + 8
    } else {
        d.rect[1] - height - 8
    };
    let p = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
        rcDestination: RECT {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        },
        opacity: 255,
        fVisible: 1,
        ..zeroed()
    };
    SetWindowPos(h, HWND_TOPMOST, x, y, width, height, SWP_NOACTIVATE);
    if DwmUpdateThumbnailProperties(id, &p) < 0 {
        return None;
    }
    ShowWindow(h, SW_SHOWNOACTIVATE);
    Some(view)
}

#[derive(Default)]
struct Search {
    apps: Vec<(String, String)>,
    results: Vec<usize>,
    icons: std::collections::HashMap<usize, Icon>,
    light: bool,
    brush: HBRUSH,
    composed: bool,
}
thread_local! { static SEARCH:RefCell<Search>=RefCell::new(Search::default()); }
fn shortcuts(dir: PathBuf, depth: u8, out: &mut Vec<(String, String)>) {
    if depth > 7 || out.len() >= 3000 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten().take(3000) {
        let path = entry.path();
        if let Ok(kind) = entry.file_type() {
            if kind.is_dir() {
                shortcuts(path, depth + 1, out)
            } else if kind.is_file()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
            {
                let name = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let p = path.to_string_lossy().into_owned();
                if valid_pin(&p) {
                    out.push((name, p));
                }
            }
        }
        if out.len() >= 3000 {
            break;
        }
    }
}
unsafe fn refresh(h: HWND) {
    let input = GetDlgItem(h, 1);
    let list = GetDlgItem(h, 2);
    if input.is_null() || list.is_null() {
        return;
    }
    let mut buffer = [0; 200];
    let length = GetWindowTextW(input, buffer.as_mut_ptr(), buffer.len() as i32);
    let query = String::from_utf16_lossy(&buffer[..length as usize]).to_lowercase();
    let labels = SEARCH.with(|cell| {
        let mut s = cell.borrow_mut();
        if let Some(apps) = INDEX.lock().unwrap().take() {
            s.apps = apps;
            s.icons.clear();
        }
        s.results = s
            .apps
            .iter()
            .enumerate()
            .filter(|(_, app)| app.0.to_lowercase().contains(&query))
            .take(100)
            .map(|(index, _)| index)
            .collect();
        s.results
            .iter()
            .map(|&index| w(&s.apps[index].0))
            .collect::<Vec<_>>()
    });
    // Win32 sends paint and notification messages back to this window while updating the list.
    SendMessageW(list, WM_SETREDRAW, 0, 0);
    SendMessageW(list, LB_RESETCONTENT, 0, 0);
    for title in labels {
        SendMessageW(list, LB_ADDSTRING, 0, title.as_ptr() as _);
    }
    SendMessageW(list, LB_SETCURSEL, 0, 0);
    SendMessageW(list, WM_SETREDRAW, 1, 0);
    InvalidateRect(list, null(), 1);
}

unsafe fn selected_app(h: HWND) -> Option<String> {
    let list = GetDlgItem(h, 2);
    let selection = SendMessageW(list, LB_GETCURSEL, 0, 0) as usize;
    SEARCH.with(|cell| {
        let s = cell.try_borrow().ok()?;
        s.results
            .get(selection)
            .map(|&index| s.apps[index].1.clone())
    })
}

unsafe fn launch(h: HWND) {
    if let Some(path) = selected_app(h) {
        ShowWindow(h, SW_HIDE);
        open(&path);
    }
}
unsafe fn item(item: &DRAWITEMSTRUCT) {
    if item.CtlID != 2 {
        return;
    }
    SEARCH.with(|cell| {
        let Ok(mut s) = cell.try_borrow_mut() else {
            return;
        };
        let p = glass::Palette::new(s.light);
        let rc = item.rcItem;
        glass::fill(item.hDC, rc, p.base);
        let Some(&app) = s.results.get(item.itemID as usize) else {
            return;
        };
        let focused = item.itemState & ODS_SELECTED as u32 != 0;
        let width = rc.right - rc.left;
        let height = rc.bottom - rc.top;
        let size = height * 45 / 100;
        let center = rc.left + width / 2;
        let font = glass::font(height / 6, 500, "Segoe UI");
        if focused {
            glass::rounded(
                item.hDC,
                glass::area(rc.left + 3, rc.top + 2, width - 6, height - 4),
                height / 3,
                p.selected,
                Some(p.accent),
            );
        }
        if !s.icons.contains_key(&app) {
            if s.icons.len() >= 120 {
                s.icons.clear();
            }
            let image = icon(&s.apps[app].1);
            s.icons.insert(app, image);
        }
        let image = s.icons[&app].0;
        if !image.is_null() {
            DrawIconEx(
                item.hDC,
                center - size / 2,
                rc.top + height / 9,
                image,
                size,
                size,
                0,
                null_mut(),
                DI_NORMAL,
            );
        }
        glass::label(
            item.hDC,
            glass::area(
                rc.left + 5,
                rc.top + height * 62 / 100,
                width - 10,
                height / 3,
            ),
            &s.apps[app].0,
            font,
            p.text,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        DeleteObject(font);
    });
}

unsafe fn app_menu(h: HWND, mut p: POINT) {
    let list = GetDlgItem(h, 2);
    if p.x == -1 && p.y == -1 {
        let mut r = zeroed();
        GetWindowRect(list, &mut r);
        p = POINT {
            x: r.left + 20,
            y: r.top + 20,
        };
    } else {
        let mut local = p;
        ScreenToClient(list, &mut local);
        let xy = (local.x as u16 as usize) | ((local.y as u16 as usize) << 16);
        let candidate = SendMessageW(list, LB_ITEMFROMPOINT, 0, xy as _);
        if candidate >> 16 != 0 {
            return;
        }
        SendMessageW(list, LB_SETCURSEL, candidate as u16 as _, 0);
    }
    let Some(path) = selected_app(h) else {
        return;
    };
    let m = CreatePopupMenu();
    AppendMenuW(m, MF_STRING, 1, w("Épingler au dock").as_ptr());
    AppendMenuW(
        m,
        MF_STRING,
        2,
        w("Ouvrir l’emplacement du raccourci").as_ptr(),
    );
    let action = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, 0, h, null());
    DestroyMenu(m);
    match action {
        1 => {
            DOCK.with(|slot| {
                if let Ok(mut d) = slot.try_borrow_mut() {
                    if let Some(d) = d.as_mut() {
                        d.add_pin(path);
                    }
                }
            });
        }
        2 => {
            if let Some(parent) = PathBuf::from(path).parent() {
                open(&parent.to_string_lossy());
            }
        }
        _ => {}
    }
}

unsafe extern "system" fn panel_proc(h: HWND, msg: u32, a: usize, b: isize) -> isize {
    match msg {
        WM_ERASEBKGND if !GetDlgItem(h, 1).is_null() => 1,
        WM_PAINT if !GetDlgItem(h, 1).is_null() => {
            let appearance =
                SEARCH.with(|cell| cell.try_borrow().ok().map(|s| (s.light, s.composed)));
            if let Some((light, composed)) = appearance {
                let mut ps = zeroed();
                let dc = BeginPaint(h, &mut ps);
                let mut r = zeroed();
                GetClientRect(h, &mut r);
                glass::surface(dc, r, (r.right / 18).clamp(16, 48), light, composed);
                EndPaint(h, &ps);
            } else {
                return DefWindowProcW(h, msg, a, b);
            }
            0
        }
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => SEARCH.with(|cell| {
            let Ok(s) = cell.try_borrow() else {
                return DefWindowProcW(h, msg, a, b);
            };
            if s.brush.is_null() {
                return DefWindowProcW(h, msg, a, b);
            }
            let p = glass::Palette::new(s.light);
            SetTextColor(a as HDC, p.text);
            SetBkColor(a as HDC, p.tile);
            s.brush as isize
        }),
        WM_CLOSE => {
            ShowWindow(h, SW_HIDE);
            0
        }
        WM_ACTIVATE if a as u16 == 0 => {
            ShowWindow(h, SW_HIDE);
            0
        }
        WM_CONTEXTMENU if a as HWND == GetDlgItem(h, 2) => {
            app_menu(
                h,
                POINT {
                    x: b as i16 as i32,
                    y: (b >> 16) as i16 as i32,
                },
            );
            0
        }
        WM_MEASUREITEM if a == 2 => {
            (*(b as *mut MEASUREITEMSTRUCT)).itemHeight = 71;
            1
        }
        WM_DRAWITEM if a == 2 => {
            item(&*(b as *const DRAWITEMSTRUCT));
            1
        }
        WM_COMMAND => {
            match (a as u16, (a >> 16) as u32) {
                (1, EN_CHANGE) => refresh(h),
                (2, LBN_DBLCLK) => launch(h),
                _ => {}
            }
            0
        }
        WM_APP => {
            refresh(h);
            0
        }
        _ => DefWindowProcW(h, msg, a, b),
    }
}
pub(super) unsafe fn key(m: &MSG) -> bool {
    if m.message != WM_KEYDOWN {
        return false;
    }
    let h = GetParent(m.hwnd);
    let input = GetDlgItem(h, 1);
    let list = GetDlgItem(h, 2);
    if h != FindWindowW(w("AvenziaSearch").as_ptr(), null()) {
        return false;
    }
    if input.is_null() || !(m.hwnd == input || m.hwnd == list) {
        return false;
    }
    match m.wParam as u16 {
        VK_RETURN => launch(h),
        VK_ESCAPE => {
            ShowWindow(h, SW_HIDE);
        }
        VK_DOWN | VK_UP if m.hwnd == input => {
            SetFocus(list);
            SendMessageW(list, WM_KEYDOWN, m.wParam, m.lParam);
        }
        _ => return false,
    }
    true
}
pub(super) unsafe fn panel(d: &Dock, calendar: bool) {
    let inst = GetModuleHandleW(null());
    let name = w(if calendar {
        "AvenziaDate"
    } else {
        "AvenziaSearch"
    });
    let mut h = FindWindowW(name.as_ptr(), null());
    let bounds = d.screen.bounds;
    let scale = (d.screen.dpi as i32 * 60 / 96)
        .min((bounds.right - bounds.left) / 8)
        .min((bounds.bottom - bounds.top) / 8)
        .max(26);
    let mut width = scale * 8;
    let mut height = scale * 6;
    if h.is_null() {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(panel_proc),
            hInstance: inst,
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            ..zeroed()
        };
        RegisterClassW(&wc);
        h = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            name.as_ptr(),
            w("Avenzia GlassDock").as_ptr(),
            WS_POPUP,
            0,
            0,
            width,
            height,
            d.h,
            null_mut(),
            inst,
            null(),
        );
        if h.is_null() {
            return;
        }
        if calendar {
            InitCommonControlsEx(&INITCOMMONCONTROLSEX {
                dwSize: size_of::<INITCOMMONCONTROLSEX>() as _,
                dwICC: ICC_DATE_CLASSES,
            });
            let cal = CreateWindowExW(
                0,
                MONTHCAL_CLASSW,
                null(),
                WS_CHILD | WS_VISIBLE,
                0,
                0,
                width,
                height,
                h,
                null_mut(),
                inst,
                null(),
            );
            if cal.is_null() {
                DestroyWindow(h);
                open("timedate.cpl");
                return;
            }
            let mut r: RECT = zeroed();
            if SendMessageW(cal, MCM_GETMINREQRECT, 0, &mut r as *mut _ as _) != 0 {
                width = r.right + 6;
                height = r.bottom + 6;
                MoveWindow(cal, 2, 2, r.right, r.bottom, 1);
            }
        } else {
            let input = CreateWindowExW(
                0,
                w("Edit").as_ptr(),
                null(),
                WS_CHILD | WS_VISIBLE | ES_AUTOHSCROLL as u32,
                10,
                10,
                width - 22,
                scale / 2,
                h,
                1 as _,
                inst,
                null(),
            );
            let list = CreateWindowExW(
                0,
                w("ListBox").as_ptr(),
                null(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_HSCROLL
                    | LBS_MULTICOLUMN as u32
                    | LBS_OWNERDRAWFIXED as u32
                    | LBS_HASSTRINGS as u32
                    | LBS_NOTIFY as u32
                    | LBS_NOINTEGRALHEIGHT as u32,
                10,
                20 + scale / 2,
                width - 22,
                height - 32 - scale / 2,
                h,
                2 as _,
                inst,
                null(),
            );
            for control in [input, list] {
                SendMessageW(
                    control,
                    WM_SETFONT,
                    GetStockObject(DEFAULT_GUI_FONT) as _,
                    1,
                );
            }
            SendMessageW(
                input,
                EM_SETCUEBANNER,
                1,
                w("Rechercher une application…").as_ptr() as _,
            );
            SEARCH.with(|s| {
                *s.borrow_mut() = Search {
                    light: d.s.light,
                    ..Default::default()
                }
            });
            let handle = h as usize;
            std::thread::spawn(move || {
                let mut apps = Vec::new();
                for base in ["APPDATA", "ProgramData"] {
                    if let Some(root) = env::var_os(base) {
                        shortcuts(
                            PathBuf::from(root).join(r"Microsoft\Windows\Start Menu\Programs"),
                            0,
                            &mut apps,
                        );
                    }
                }
                apps.sort_by_cached_key(|a| a.0.to_lowercase());
                *INDEX.lock().unwrap() = Some(apps);
                PostMessageW(handle as HWND, WM_APP, 0, 0);
            });
        }
    } else if calendar {
        let mut r = zeroed();
        GetWindowRect(h, &mut r);
        width = r.right - r.left;
        height = r.bottom - r.top;
    }
    let r = CreateRoundRectRgn(0, 0, width + 1, height + 1, scale / 2, scale / 2);
    if SetWindowRgn(h, r, 1) == 0 {
        DeleteObject(r);
    }
    if !calendar {
        let composed = glass::backdrop(h, !d.s.opaque, d.s.light);
        SEARCH.with(|cell| {
            let mut s = cell.borrow_mut();
            if s.brush.is_null() || s.light != d.s.light {
                if !s.brush.is_null() {
                    DeleteObject(s.brush);
                }
                s.brush = CreateSolidBrush(glass::Palette::new(d.s.light).tile);
            }
            s.light = d.s.light;
            s.composed = composed;
        });
        InvalidateRect(h, null(), 0);
        let input = GetDlgItem(h, 1);
        let list = GetDlgItem(h, 2);
        MoveWindow(input, 10, 10, width - 20, scale / 2, 1);
        MoveWindow(
            list,
            10,
            19 + scale / 2,
            width - 20,
            height - 32 - scale / 2,
            1,
        );
        SendMessageW(list, LB_SETCOLUMNWIDTH, ((width - 22) / 5).max(28) as _, 0);
        SendMessageW(list, LB_SETITEMHEIGHT, 0, (scale * 6 / 5) as _);
    }
    let y = if d.s.top {
        d.rect[1] + d.rect[3] + 6
    } else {
        d.rect[1] - height - 6
    };
    let x = if calendar {
        d.rect[0] + d.rect[2] - width
    } else {
        d.rect[0] + d.left()
    };
    SetWindowPos(
        h,
        HWND_TOPMOST,
        x.clamp(
            d.screen.bounds.left,
            (d.screen.bounds.right - width).max(d.screen.bounds.left),
        ),
        y.clamp(
            d.screen.bounds.top,
            (d.screen.bounds.bottom - height).max(d.screen.bounds.top),
        ),
        width,
        height,
        SWP_SHOWWINDOW,
    );
    SetForegroundWindow(h);
    if calendar {
        let child = GetWindow(h, GW_CHILD);
        if !child.is_null() {
            let p = glass::Palette::new(d.s.light);
            let blank = w("");
            SetWindowTheme(child, blank.as_ptr(), blank.as_ptr());
            for (slot, color) in [
                (MCSC_BACKGROUND, p.base),
                (MCSC_MONTHBK, p.base),
                (MCSC_TEXT, p.text),
                (MCSC_TITLEBK, p.tile),
                (MCSC_TITLETEXT, p.text),
                (MCSC_TRAILINGTEXT, p.muted),
            ] {
                SendMessageW(child, MCM_SETCOLOR, slot as _, color as _);
            }
        }
    } else {
        let input = GetDlgItem(h, 1);
        SetWindowTextW(input, w("").as_ptr());
        SetFocus(input);
        refresh(h);
    }
}
static INDEX: std::sync::Mutex<Option<Vec<(String, String)>>> = std::sync::Mutex::new(None);

pub(super) unsafe fn hide() {
    for name in ["AvenziaDate", "AvenziaSearch"] {
        let h = FindWindowW(w(name).as_ptr(), null());
        if !h.is_null() {
            ShowWindow(h, SW_HIDE);
        }
    }
}

pub(super) unsafe fn visible() -> bool {
    ["AvenziaDate", "AvenziaSearch"].iter().any(|name| {
        let h = FindWindowW(w(name).as_ptr(), null());
        !h.is_null() && IsWindowVisible(h) != 0
    })
}
