mod panels;
mod update;
use super::*;
use std::{
    cell::RefCell,
    env, fs,
    mem::{size_of, zeroed},
    path::PathBuf,
    process::{Child, Command},
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{Com::*, LibraryLoader::*, Power::*, SystemInformation::*, Threading::*},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
};
fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn config() -> PathBuf {
    PathBuf::from(env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("AvenziaGlassDock")
        .join("settings.txt")
}
unsafe fn open(path: &str) {
    ShellExecuteW(
        null_mut(),
        w("open").as_ptr(),
        w(path).as_ptr(),
        null(),
        null(),
        SW_SHOWNORMAL,
    );
}
unsafe fn bars(show: bool) {
    let testing = env::var_os("AVENZIA_MOCK_SHELL").is_some();
    let caption = w("AvenziaMockTray");
    let classes = if testing {
        ["Static", "AvenziaMockSecondary"]
    } else {
        ["Shell_TrayWnd", "Shell_SecondaryTrayWnd"]
    };
    for class in classes {
        let mut h = null_mut();
        let name = w(class);
        loop {
            h = FindWindowExW(
                null_mut(),
                h,
                name.as_ptr(),
                if testing { caption.as_ptr() } else { null() },
            );
            if h.is_null() {
                break;
            }
            if (IsWindowVisible(h) != 0) != show {
                ShowWindowAsync(h, if show { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }
}
// The helper never hides a window. An event proves that it opened the parent
// process handle before the main process can hide Explorer's taskbars.
unsafe fn watch(pid: u32) {
    let parent = OpenProcess(0x00100000, 0, pid);
    if parent.is_null() {
        bars(true);
        return;
    }
    let event = OpenEventW(
        EVENT_MODIFY_STATE,
        0,
        w(&format!("Local\\AD-ready-{pid}")).as_ptr(),
    );
    if !event.is_null() {
        SetEvent(event);
        CloseHandle(event);
    }
    WaitForSingleObject(parent, INFINITE);
    bars(true);
    CloseHandle(parent);
}
unsafe fn guard() -> Option<Child> {
    let pid = std::process::id();
    let exe = env::current_exe().ok()?;
    let event = CreateEventW(null(), 1, 0, w(&format!("Local\\AD-ready-{pid}")).as_ptr());
    if event.is_null() {
        return None;
    }
    let child = Command::new(exe)
        .args(["--watch", &pid.to_string()])
        .spawn()
        .ok();
    let ready = child.is_some() && WaitForSingleObject(event, 3000) == WAIT_OBJECT_0;
    CloseHandle(event);
    if ready {
        child
    } else {
        None
    }
}
#[derive(Clone, PartialEq)]
struct Task {
    h: HWND,
    title: String,
}
unsafe extern "system" fn collect(h: HWND, data: LPARAM) -> BOOL {
    if IsWindowVisible(h) == 0
        || !GetWindow(h, GW_OWNER).is_null()
        || GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW != 0
        || h == GetShellWindow()
    {
        return 1;
    }
    let mut cloaked = 0u32;
    DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as _, 4);
    if cloaked != 0 {
        return 1;
    }
    let mut buf = [0; 256];
    let n = GetWindowTextW(h, buf.as_mut_ptr(), 256);
    if n > 0 {
        let tasks = &mut *(data as *mut Vec<Task>);
        tasks.push(Task {
            h,
            title: String::from_utf16_lossy(&buf[..n as usize]),
        });
    }
    1
}
unsafe fn fullscreen() -> bool {
    let h = GetForegroundWindow();
    if h.is_null() || h == GetShellWindow() || h == GetDesktopWindow() {
        return false;
    }
    let mut r = zeroed();
    let mut c = [0; 64];
    let n = GetClassNameW(h, c.as_mut_ptr(), 64);
    if matches!(
        String::from_utf16_lossy(&c[..n as usize]).as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd"
    ) {
        return false;
    }
    GetWindowRect(h, &mut r) != 0
        && r.left <= 0
        && r.top <= 0
        && r.right >= GetSystemMetrics(SM_CXSCREEN)
        && r.bottom >= GetSystemMetrics(SM_CYSCREEN)
        && IsZoomed(h) == 0
}
struct Icon(HICON);
impl Drop for Icon {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                DestroyIcon(self.0);
            }
        }
    }
}
unsafe fn icon(path: &str) -> Icon {
    let mut i: SHFILEINFOW = zeroed();
    SHGetFileInfoW(
        w(path).as_ptr(),
        0,
        &mut i,
        size_of::<SHFILEINFOW>() as _,
        SHGFI_ICON,
    );
    Icon(i.hIcon)
}
unsafe fn task_icon(h: HWND) -> Icon {
    let mut raw = GetClassLongPtrW(h, GCLP_HICON);
    if raw == 0 {
        SendMessageTimeoutW(
            h,
            WM_GETICON,
            ICON_BIG as _,
            0,
            SMTO_ABORTIFHUNG,
            12,
            &mut raw,
        );
    }
    if raw == 0 {
        raw = GetClassLongPtrW(h, GCLP_HICONSM)
    }
    Icon(if raw == 0 {
        null_mut()
    } else {
        CopyIcon(raw as _)
    })
}
thread_local! {static DOCK:RefCell<Option<Dock>>=const{RefCell::new(None)};}
struct Dock {
    preview: Option<panels::Preview>,
    h: HWND,
    s: Settings,
    helper: Option<Child>,
    hot: bool,
    smoke: bool,
    tasks: Vec<Task>,
    icons: Vec<Icon>,
    pins: Vec<Icon>,
    hover: i32,
    zoom: i32,
    clock: String,
    deadline: Option<Instant>,
    hidden: bool,
    game: bool,
    cell: i32,
    rect: [i32; 4],
    menu: bool,
    drag: i32,
    last: HWND,
}
impl Dock {
    unsafe fn save(&self) {
        if self.smoke {
            return;
        }
        let p = config();
        let tmp = p.with_extension("tmp");
        if fs::create_dir_all(p.parent().unwrap()).is_ok()
            && fs::write(&tmp, self.s.encode()).is_ok()
        {
            let _ = fs::rename(tmp, p);
        }
    }
    unsafe fn sync(&mut self) {
        let alive = self
            .helper
            .as_mut()
            .is_some_and(|p| matches!(p.try_wait(), Ok(None)));
        if !alive && !self.s.native {
            self.s.native = true;
        }
        if !self.smoke {
            bars(!can_hide(self.s.native, alive, self.hot, false));
        }
    }
    unsafe fn load_icons(&mut self) {
        self.pins = self.s.pins.iter().map(|p| icon(p)).collect();
    }
    fn count(&self) -> i32 {
        4 + ((self.tasks.len() + self.pins.len()).min(capacity(self.rect_width(), self.cell)))
            as i32
    }
    fn rect_width(&self) -> i32 {
        unsafe { GetSystemMetrics(SM_CXSCREEN) }
    }
    fn left(&self) -> i32 {
        (self.rect[2] - self.count() * self.cell) / 2
    }
    unsafe fn layout(&mut self) {
        let scale = GetDpiForWindow(self.h).clamp(96, 288) as i32;
        let sw = self.rect_width();
        let sh = GetSystemMetrics(SM_CYSCREEN);
        self.cell = ((if self.s.small { 46 } else { 60 }) * scale / 96).min((sw / 5).max(24));
        let width = if self.s.wide {
            sw
        } else {
            (self.count() * self.cell + 16).min(sw)
        };
        let height = self.cell + 12;
        let mut work: RECT = zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut _ as _, 0);
        let (top, bottom) = if self.s.native && work.bottom > 0 {
            (work.top, work.bottom)
        } else {
            (0, sh)
        };
        let y = match (self.s.top, self.hidden) {
            (true, true) => top - height + 3,
            (true, false) => top + 7,
            (false, true) => bottom - 3,
            _ => bottom - height - 7,
        };
        let rect = [(sw - width) / 2, y, width, height];
        if self.rect != rect {
            self.rect = rect;
            SetWindowPos(
                self.h,
                HWND_TOPMOST,
                rect[0],
                y,
                width,
                height,
                SWP_NOACTIVATE,
            );
            let r = CreateRoundRectRgn(0, 0, width + 1, height + 1, height / 2, height / 2);
            if SetWindowRgn(self.h, r, 1) == 0 {
                DeleteObject(r);
            }
            SetLayeredWindowAttributes(self.h, 0, if self.s.opaque { 255 } else { 229 }, LWA_ALPHA);
            self.redraw();
        }
    }
    unsafe fn redraw(&self) {
        InvalidateRect(self.h, null(), 0);
    }
    unsafe fn tick(&mut self) {
        self.sync();
        let fg = GetForegroundWindow();
        if fg != self.h && fg != self.last {
            self.redraw();
            self.last = fg
        }
        let game = fullscreen() && !self.menu;
        if self.game != game {
            self.preview = None;
            self.game = game;
            ShowWindow(self.h, if game { SW_HIDE } else { SW_SHOWNOACTIVATE });
        }
        let mut now = zeroed();
        GetLocalTime(&mut now);
        let mut label = format!("{:02}:{:02}", now.wHour, now.wMinute);
        if let Some(t) = self.deadline {
            let sec = t.saturating_duration_since(Instant::now()).as_secs();
            if Instant::now() >= t {
                self.deadline = None;
                MessageBeep(0x40);
                label = "Fini !".into()
            } else {
                label = format!("{:02}:{:02}", sec / 60, sec % 60);
            }
        }
        if self.clock != label {
            self.clock = label;
            self.redraw();
        }
        if game || self.menu || self.drag >= 0 {
            return;
        }
        let mut list = Vec::<Task>::new();
        EnumWindows(Some(collect), &mut list as *mut _ as _);
        list.sort_by_key(|t| t.h as usize);
        if list != self.tasks {
            let mut old = std::mem::take(&mut self.icons);
            self.icons = list
                .iter()
                .map(|t| {
                    if let Some(i) = self.tasks.iter().position(|o| o.h == t.h) {
                        std::mem::replace(&mut old[i], Icon(null_mut()))
                    } else {
                        task_icon(t.h)
                    }
                })
                .collect();
            self.preview = None;
            self.tasks = list;
            self.redraw();
        }
        self.hidden = self.s.auto && self.hover < 0;
        self.layout();
    }
    unsafe fn paint(&self) {
        let mut ps = zeroed();
        let dc = BeginPaint(self.h, &mut ps);
        let [_, _, width, height] = self.rect;
        let d = CreateCompatibleDC(dc);
        let bmp = CreateCompatibleBitmap(dc, width, height);
        let prev = SelectObject(d, bmp);
        let bg = if self.s.light { 0xf8f2ed } else { 0x261d17 };
        let fg = if self.s.light { 0x322319 } else { 0xfffaf7 };
        let highlight = if self.s.light { 0xffddbe } else { 0x564135 };
        let accent = if self.s.light { 0xd16019 } else { 0xffce73 };
        let fill = |x, y, a, b, color| {
            let brush = CreateSolidBrush(color);
            FillRect(
                d,
                &RECT {
                    left: x,
                    top: y,
                    right: a,
                    bottom: b,
                },
                brush,
            );
            DeleteObject(brush);
        };
        fill(0, 0, width, height, bg);
        fill(0, 0, width, 2, highlight);
        SetBkMode(d, TRANSPARENT as _);
        SetTextColor(d, fg);
        let c = self.cell;
        let font = CreateFontW(
            -c / 4,
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            1,
            0,
            0,
            5,
            0,
            w("Segoe UI").as_ptr(),
        );
        let original = SelectObject(d, font);
        for i in 0..self.count() {
            let x = self.left() + i * c;
            let over = i == self.hover;
            let cy = height / 2;
            if over {
                let brush = CreateSolidBrush(highlight);
                let old = SelectObject(d, brush);
                let pen = SelectObject(d, GetStockObject(NULL_PEN));
                RoundRect(d, x + 2, 6, x + c - 2, height - 6, 20, 20);
                SelectObject(d, old);
                SelectObject(d, pen);
                DeleteObject(brush);
            }
            let size = c * 58 / 100 + if over { self.zoom * c / 50 } else { 0 };
            let cx = x + c / 2;
            let mut text = String::new();
            if i == 0 {
                let a = c / 6;
                for dx in [-a - 2, 2] {
                    for dy in [-a - 2, 2] {
                        fill(cx + dx, cy + dy, cx + dx + a, cy + dy + a, accent);
                    }
                }
            } else if i == self.count() - 3 {
                text = "▶ Ⅱ".into()
            } else if i == self.count() - 2 {
                text = "☰".into()
            } else if i == self.count() - 1 {
                text = self.clock.clone()
            } else {
                let j = (i - 1) as usize;
                let img = if j < self.pins.len() {
                    self.pins[j].0
                } else {
                    let k = j - self.pins.len();
                    let len = if self.tasks[k].h == self.last {
                        c / 3
                    } else {
                        6
                    };
                    fill(cx - len / 2, height - 8, cx + len / 2, height - 5, accent);
                    self.icons[k].0
                };
                if !img.is_null() {
                    DrawIconEx(
                        d,
                        cx - size / 2,
                        cy - size / 2,
                        img,
                        size,
                        size,
                        0,
                        null_mut(),
                        DI_NORMAL,
                    );
                } else {
                    text = "◇".into()
                }
            }
            if !text.is_empty() {
                let mut r = RECT {
                    left: x,
                    top: 0,
                    right: x + c,
                    bottom: height,
                };
                DrawTextW(
                    d,
                    w(&text).as_ptr(),
                    -1,
                    &mut r,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }
        SelectObject(d, original);
        DeleteObject(font);
        BitBlt(dc, 0, 0, width, height, d, 0, 0, SRCCOPY);
        SelectObject(d, prev);
        DeleteObject(bmp);
        DeleteDC(d);
        EndPaint(self.h, &ps);
    }
    fn hit(&self, l: LPARAM) -> i32 {
        let x = l as i16 as i32 - self.left();
        let y = (l >> 16) as i16 as i32;
        if x < 0 || x >= self.count() * self.cell || y < 0 || y >= self.rect[3] {
            -1
        } else {
            x / self.cell
        }
    }
    fn pin(&self, i: i32) -> bool {
        i > 0 && i < self.count() - 3 && i as usize <= self.pins.len()
    }
    fn task(&self, i: i32) -> Option<HWND> {
        if i <= self.pins.len() as i32 || i >= self.count() - 3 {
            return None;
        }
        self.tasks
            .get(i as usize - 1 - self.pins.len())
            .map(|t| t.h)
    }
    unsafe fn activate(&self, h: HWND) {
        if IsWindow(h) == 0 {
            return;
        }
        if self.last == h && IsIconic(h) == 0 {
            ShowWindowAsync(h, SW_MINIMIZE);
        } else {
            if IsIconic(h) != 0 {
                ShowWindowAsync(h, SW_RESTORE);
            }
            SetForegroundWindow(h);
        }
    }
    unsafe fn media(&self, cmd: i32) {
        PostMessageW(self.h, WM_APPCOMMAND, self.h as _, (cmd as isize) << 16);
    }
    unsafe fn click(&mut self, i: i32) {
        if i < 0 {
            return;
        }
        if i == 0 {
            panels::panel(self, false)
        } else if i == self.count() - 3 {
            self.media(14)
        } else if i == self.count() - 1 {
            panels::panel(self, true)
        } else if i >= self.count() - 2 {
            self.popup(i)
        } else if self.pin(i) {
            open(&self.s.pins[i as usize - 1])
        } else if let Some(h) = self.task(i) {
            self.activate(h)
        }
    }
    unsafe fn popup(&mut self, i: i32) {
        self.preview = None;
        self.menu = true;
        let m = CreatePopupMenu();
        let add = |id: usize, label: &str, flag: bool| {
            AppendMenuW(
                m,
                if flag { MF_CHECKED } else { MF_STRING },
                id,
                w(label).as_ptr(),
            );
        };
        let sep = || {
            AppendMenuW(m, MF_SEPARATOR, 0, null());
        };
        if self.pin(i) {
            add(30, "Désépingler", false);
            sep();
        }
        if let Some(h) = self.task(i) {
            add(
                31,
                &self
                    .tasks
                    .iter()
                    .find(|t| t.h == h)
                    .unwrap()
                    .title
                    .replace('&', "&&"),
                false,
            );
            add(32, "Fermer cette fenêtre", false);
            sep();
        }
        let mut time = zeroed();
        GetLocalTime(&mut time);
        let mut battery = zeroed();
        GetSystemPowerStatus(&mut battery);
        let power = if battery.BatteryLifePercent <= 100 {
            format!("   ·   {} %", battery.BatteryLifePercent)
        } else {
            String::new()
        };
        add(
            10,
            &format!(
                "{:02}/{:02}/{}   ·   {}{}",
                time.wDay, time.wMonth, time.wYear, self.clock, power
            ),
            false,
        );
        add(11, "Toutes les applications", false);
        add(12, "Rechercher dans Windows", false);
        let sub = |label: &str, items: &[(usize, &str, bool)]| {
            let menu = CreatePopupMenu();
            for &(id, name, on) in items {
                AppendMenuW(
                    menu,
                    if on { MF_CHECKED } else { MF_STRING },
                    id,
                    w(name).as_ptr(),
                );
            }
            AppendMenuW(m, MF_POPUP, menu as _, w(label).as_ptr());
        };
        let mut windows = Vec::new();
        for (j, t) in self.tasks.iter().enumerate() {
            windows.push((100 + j, t.title.replace('&', "&&"), t.h == self.last));
        }
        if !windows.is_empty() {
            sub(
                "Fenêtres",
                &windows
                    .iter()
                    .map(|(id, s, on)| (*id, s.as_str(), *on))
                    .collect::<Vec<_>>(),
            );
        }
        sub(
            "Centre de contrôle",
            &[
                (13, "Wi-Fi", false),
                (14, "Bluetooth", false),
                (15, "Son et sorties", false),
                (16, "Mélangeur de volume", false),
                (17, "Écran et luminosité", false),
                (18, "Alimentation", false),
                (19, "Notifications", false),
                (29, "Gestionnaire des tâches", false),
            ],
        );
        sub(
            "Musique et volume",
            &[
                (20, "Précédent", false),
                (21, "Lecture / pause", false),
                (22, "Suivant", false),
                (23, "Muet", false),
                (24, "Volume −", false),
                (25, "Volume +", false),
            ],
        );
        sub(
            "Minuteur",
            &[
                (40, "1 minute", false),
                (41, "5 minutes", false),
                (42, "15 minutes", false),
                (43, "25 minutes", false),
                (44, "Annuler", false),
            ],
        );
        sep();
        sub(
            "Paramètres",
            &[
                (1, "Afficher la barre Windows    Ctrl+Alt+T", self.s.native),
                (2, "Thème clair", self.s.light),
                (3, "Fond opaque", self.s.opaque),
                (4, "Compact", self.s.small),
                (5, "Masquage automatique", self.s.auto),
                (6, "En haut", self.s.top),
                (7, "Pleine largeur", self.s.wide),
                (8, "Réduire les animations", self.s.still),
                (9, "Démarrage Windows", false),
                (
                    45,
                    "Vérifier GitHub au lancement",
                    config().with_extension("updates").exists(),
                ),
            ],
        );
        add(46, "Vérifier les mises à jour", false);
        add(26, "Mises à jour sur GitHub", false);
        add(27, "Aide et dépannage", false);
        add(28, "Quitter et restaurer Windows", false);
        let mut p = zeroed();
        GetCursorPos(&mut p);
        SetForegroundWindow(self.h);
        let id = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            self.h,
            null(),
        ) as usize;
        DestroyMenu(m);
        self.menu = false;
        self.preview = None;
        self.hover = -1;
        self.redraw();
        match id {
            1..=8 => self.setting(id),
            45 => {
                let path = config().with_extension("updates");
                if path.exists() {
                    let _ = fs::remove_file(path);
                } else {
                    self.save();
                    let _ = fs::write(path, "on");
                }
            }
            46 => update::check(false),
            9..=19 => open(
                [
                    "ms-settings:startupapps",
                    "timedate.cpl",
                    "shell:AppsFolder",
                    "search-ms:",
                    "ms-settings:network-wifi",
                    "ms-settings:bluetooth",
                    "ms-settings:sound",
                    "ms-settings:apps-volume",
                    "ms-settings:display",
                    "ms-settings:powersleep",
                    "ms-settings:notifications",
                ][id - 9],
            ),
            20..=25 => self.media([12, 14, 11, 8, 9, 10][id - 20]),
            26 => open("https://github.com/BestGameClips/Avenzia-GlassDock/releases/latest"),
            27 => open("https://github.com/BestGameClips/Avenzia-GlassDock#dépannage"),
            28 => {
                PostMessageW(self.h, WM_CLOSE, 0, 0);
            }
            29 => open("taskmgr.exe"),
            30 => {
                self.s.pins.remove(i as usize - 1);
                self.load_icons();
                self.save();
                self.layout();
            }
            31 => {
                if let Some(h) = self.task(i) {
                    self.activate(h)
                }
            }
            32 => {
                if let Some(h) = self.task(i) {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
            }
            40..=43 => {
                self.deadline =
                    Some(Instant::now() + Duration::from_secs([60, 300, 900, 1500][id - 40]))
            }
            44 => self.deadline = None,
            100.. => {
                if let Some(t) = self.tasks.get(id - 100) {
                    self.activate(t.h)
                }
            }
            _ => {}
        }
    }
    unsafe fn setting(&mut self, id: usize) {
        let s = &mut self.s;
        let f = match id {
            1 => &mut s.native,
            2 => &mut s.light,
            3 => &mut s.opaque,
            4 => &mut s.small,
            5 => &mut s.auto,
            6 => &mut s.top,
            7 => &mut s.wide,
            _ => &mut s.still,
        };
        *f = !*f;
        if !self.hot {
            self.s.native = true
        }
        self.hidden = false;
        self.sync();
        self.rect = [0; 4];
        self.layout();
        self.save();
        self.redraw();
    }
    unsafe fn message(&mut self, msg: u32, a: usize, b: isize) -> Option<isize> {
        let h = self.h;
        match msg {
            WM_PAINT => self.paint(),
            WM_ERASEBKGND => return Some(1),
            WM_TIMER if a == 3 => {
                KillTimer(h, 3);
                if !self.game && self.drag < 0 {
                    self.preview = panels::preview(self);
                }
            }
            WM_TIMER if a == 2 => {
                self.zoom = (self.zoom + 1).min(8);
                self.redraw();
                if self.zoom == 8 {
                    KillTimer(h, 2);
                }
            }
            WM_TIMER => self.tick(),
            WM_HOTKEY if a == 1 => self.setting(1),
            WM_HOTKEY if a == 2 => self.popup(-1),
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
                self.rect = [0; 4];
                self.layout();
            }
            WM_MOUSEMOVE => {
                if self.hidden {
                    self.hidden = false;
                    self.layout();
                }
                let i = self.hit(b);
                if self.hover != i {
                    self.preview = None;
                    KillTimer(h, 3);
                    if self.task(i).is_some() {
                        SetTimer(h, 3, 420, None);
                    }
                    self.hover = i;
                    self.zoom = 0;
                    if !self.s.still {
                        SetTimer(h, 2, 16, None);
                    }
                    self.redraw();
                    let mut tr = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                        dwFlags: TME_LEAVE,
                        hwndTrack: h,
                        dwHoverTime: 0,
                    };
                    TrackMouseEvent(&mut tr);
                }
            }
            0x02a3 => {
                self.preview = None;
                self.hover = -1;
                self.redraw();
            }
            WM_LBUTTONDOWN => {
                self.drag = self.hit(b);
                SetCapture(h);
            }
            WM_LBUTTONUP => {
                ReleaseCapture();
                let i = self.hit(b);
                let j = self.drag;
                self.drag = -1;
                if i == j {
                    self.click(i)
                } else if self.pin(i) && self.pin(j) {
                    self.s.pins.swap(i as usize - 1, j as usize - 1);
                    self.pins.swap(i as usize - 1, j as usize - 1);
                    self.save();
                    self.redraw();
                }
            }
            WM_CAPTURECHANGED => self.drag = -1,
            WM_RBUTTONUP => self.popup(self.hit(b)),
            WM_MOUSEWHEEL => self.media(if (a >> 16) as i16 > 0 { 10 } else { 9 }),
            WM_DROPFILES => {
                let drop = a as HDROP;
                let n = DragQueryFileW(drop, u32::MAX, null_mut(), 0);
                for j in 0..n.min(24) {
                    let mut buf = [0; 4096];
                    let len = DragQueryFileW(drop, j, buf.as_mut_ptr(), 4096);
                    let path = String::from_utf16_lossy(&buf[..len as usize]);
                    if valid_pin(&path) && self.s.pins.len() < 24 && !self.s.pins.contains(&path) {
                        self.s.pins.push(path);
                    }
                }
                DragFinish(drop);
                self.load_icons();
                self.save();
                self.layout();
                self.redraw();
            }
            WM_CLOSE => {
                PostQuitMessage(0);
            }
            _ => return None,
        }
        Some(0)
    }
}
unsafe extern "system" fn proc(h: HWND, msg: u32, a: usize, b: isize) -> isize {
    if msg == WM_HOTKEY && a == 1 {
        bars(true);
    }
    DOCK.with(|slot| slot.try_borrow_mut().ok()?.as_mut()?.message(msg, a, b))
        .unwrap_or_else(|| DefWindowProcW(h, msg, a, b))
}
pub unsafe fn run() {
    let args: Vec<_> = env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--watch") => {
            if let Some(pid) = args.get(2).and_then(|s| s.parse().ok()) {
                watch(pid)
            }
            return;
        }
        Some("--restore") => {
            bars(true);
            let h = FindWindowW(w("AvenziaGlassDockWindow").as_ptr(), null());
            if !h.is_null() {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
            return;
        }
        _ => {}
    }
    let smoke = args.iter().any(|a| a == "--smoke");
    let mutex = CreateMutexW(null(), 0, w("Local\\AvenziaGlassDock").as_ptr());
    if mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
        return;
    }
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    CoInitializeEx(null(), COINIT_APARTMENTTHREADED as _);
    let class = w("AvenziaGlassDockWindow");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: GetModuleHandleW(null()),
        lpszClassName: class.as_ptr(),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..zeroed()
    };
    if RegisterClassW(&wc) == 0 {
        return;
    }
    let h = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class.as_ptr(),
        w("Avenzia GlassDock").as_ptr(),
        WS_POPUP,
        0,
        0,
        1,
        1,
        null_mut(),
        null_mut(),
        wc.hInstance,
        null(),
    );
    if h.is_null() {
        return;
    }
    let hot = RegisterHotKey(h, 1, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 84) != 0;
    RegisterHotKey(h, 2, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 68);
    let mut s = match fs::read_to_string(config()) {
        Ok(v) => Settings::parse(&v).unwrap_or(Settings {
            native: true,
            ..Default::default()
        }),
        Err(_) => Settings {
            pins: vec![
                r"C:\Windows\explorer.exe".into(),
                r"C:\Windows\System32\notepad.exe".into(),
                r"C:\Windows\System32\calc.exe".into(),
            ],
            ..Default::default()
        },
    };
    if env::var_os("AVENZIA_MOCK_SHELL").is_some() {
        s.native = false;
    }
    if !hot || smoke {
        s.native = true;
    }
    if !smoke
        && env::var_os("AVENZIA_MOCK_SHELL").is_none()
        && config().with_extension("updates").exists()
    {
        update::check(true);
    }
    let helper = if smoke { None } else { guard() };
    let mut dock = Dock {
        preview: None,
        h,
        s,
        helper,
        hot,
        smoke,
        tasks: vec![],
        icons: vec![],
        pins: vec![],
        hover: -1,
        zoom: 0,
        clock: String::new(),
        deadline: None,
        hidden: false,
        game: false,
        cell: 60,
        rect: [0; 4],
        menu: false,
        drag: -1,
        last: null_mut(),
    };
    dock.load_icons();
    dock.layout();
    DOCK.with(|s| *s.borrow_mut() = Some(dock));
    DragAcceptFiles(h, 1);
    ShowWindow(h, SW_SHOWNOACTIVATE);
    if SetTimer(h, 1, 1000, None) == 0 {
        return;
    }
    PostMessageW(h, WM_TIMER, 1, 0);
    let mut m = zeroed();
    while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
        if panels::key(&m) {
            continue;
        }
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    if !smoke {
        bars(true);
    }
    DOCK.with(|s| *s.borrow_mut() = None);
    DestroyWindow(h);
    CloseHandle(mutex);
    CoUninitialize();
}
