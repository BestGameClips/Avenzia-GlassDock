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
    let x = (d.rect[0] + d.left() + d.hover * d.cell + d.cell / 2 - width / 2)
        .clamp(0, (d.rect_width() - width).max(0));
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
    input: HWND,
    list: HWND,
    apps: Vec<(String, String)>,
    results: Vec<usize>,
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
unsafe fn refresh() {
    SEARCH.with(|cell| {
        let Ok(mut s) = cell.try_borrow_mut() else {
            return;
        };
        if s.input.is_null() || s.list.is_null() {
            return;
        }
        if let Some(apps) = INDEX.lock().unwrap().take() {
            s.apps = apps;
        }
        let mut b = [0; 200];
        let n = GetWindowTextW(s.input, b.as_mut_ptr(), 200);
        let q = String::from_utf16_lossy(&b[..n as usize]).to_lowercase();
        s.results = s
            .apps
            .iter()
            .enumerate()
            .filter(|(_, a)| a.0.to_lowercase().contains(&q))
            .take(100)
            .map(|(i, _)| i)
            .collect();
        SendMessageW(s.list, WM_SETREDRAW, 0, 0);
        SendMessageW(s.list, LB_RESETCONTENT, 0, 0);
        for &j in &s.results {
            SendMessageW(s.list, LB_ADDSTRING, 0, w(&s.apps[j].0).as_ptr() as _);
        }
        SendMessageW(s.list, LB_SETCURSEL, 0, 0);
        SendMessageW(s.list, WM_SETREDRAW, 1, 0);
        InvalidateRect(s.list, null(), 1);
    });
}
unsafe fn launch(h: HWND) {
    let path = SEARCH.with(|cell| {
        let s = cell.try_borrow().ok()?;
        let i = SendMessageW(s.list, LB_GETCURSEL, 0, 0) as usize;
        Some(s.apps[*s.results.get(i)?].1.clone())
    });
    if let Some(path) = path {
        ShowWindow(h, SW_HIDE);
        open(&path);
    }
}
unsafe extern "system" fn panel_proc(h: HWND, msg: u32, a: usize, b: isize) -> isize {
    match msg {
        WM_CLOSE => {
            ShowWindow(h, SW_HIDE);
            0
        }
        WM_ACTIVATE if a as u16 == 0 => {
            ShowWindow(h, SW_HIDE);
            0
        }
        WM_COMMAND => {
            match (a as u16, (a >> 16) as u32) {
                (1, EN_CHANGE) => refresh(),
                (2, LBN_DBLCLK) => launch(h),
                _ => {}
            }
            0
        }
        WM_APP => {
            refresh();
            0
        }
        _ => DefWindowProcW(h, msg, a, b),
    }
}
pub(super) unsafe fn key(m: &MSG) -> bool {
    if m.message != WM_KEYDOWN {
        return false;
    }
    let Ok((input, list)) = SEARCH.try_with(|c| {
        let s = c.borrow();
        (s.input, s.list)
    }) else {
        return false;
    };
    if input.is_null() || !(m.hwnd == input || m.hwnd == list) {
        return false;
    }
    let h = GetParent(input);
    match m.wParam as u16 {
        VK_RETURN => launch(h),
        VK_ESCAPE => {
            ShowWindow(h, SW_HIDE);
        }
        VK_DOWN | VK_UP if m.hwnd == input => {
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
    let scale = d.cell.max(58);
    let mut width = scale * 7;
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
            WS_POPUP | WS_BORDER,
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
                WS_EX_CLIENTEDGE,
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
                    | WS_VSCROLL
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
                    input,
                    list,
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
    } else {
        let mut r = zeroed();
        GetWindowRect(h, &mut r);
        width = r.right - r.left;
        height = r.bottom - r.top;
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
        x.clamp(0, (d.rect_width() - width).max(0)),
        y.max(0),
        width,
        height,
        SWP_SHOWWINDOW,
    );
    SetForegroundWindow(h);
    if !calendar {
        let input = SEARCH.with(|s| s.borrow().input);
        SetWindowTextW(input, w("").as_ptr());
        SetFocus(input);
        refresh();
    }
}
static INDEX: std::sync::Mutex<Option<Vec<(String, String)>>> = std::sync::Mutex::new(None);
