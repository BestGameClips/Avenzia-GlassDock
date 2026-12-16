mod activity;
mod apps;
mod dashboard;
mod display;
mod glass;
mod lens;
mod panels;
mod update;

const RESTORE_TASKBAR: u32 = WM_APP + 21;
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
    pid: u32,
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
        let mut pid = 0;
        GetWindowThreadProcessId(h, &mut pid);
        tasks.push(Task {
            h,
            pid,
            title: String::from_utf16_lossy(&buf[..n as usize]),
        });
    }
    1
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
    pin_keys: Vec<Option<String>>,
    process_keys: std::collections::HashMap<u32, Option<String>>,
    groups: apps::Grouping,
    hover: i32,
    zoom: i32,
    clock: String,
    date: String,
    live: String,
    next_media: Instant,
    next_activity: Instant,
    badge: String,
    composed: bool,
    screen: display::Screen,
    display_count: usize,
    deadline: Option<Instant>,
    stopwatch: Option<Instant>,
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
    unsafe fn add_pin(&mut self, path: String) {
        if self.s.pins.len() < 24
            && valid_pin(&path)
            && !self
                .s
                .pins
                .iter()
                .any(|pin| pin.eq_ignore_ascii_case(&path))
        {
            self.pins.push(icon(&path));
            self.pin_keys.push(apps::pin_key(&path));
            self.s.pins.push(path);
            self.group();
            self.save();
            self.layout();
            self.redraw();
        }
    }
    unsafe fn load_icons(&mut self) {
        self.pins = self.s.pins.iter().map(|p| icon(p)).collect();
        self.pin_keys = self.s.pins.iter().map(|p| apps::pin_key(p)).collect();
        self.group();
    }
    fn group(&mut self) {
        let keys: Vec<_> = self
            .tasks
            .iter()
            .map(|task| self.process_keys.get(&task.pid).cloned().flatten())
            .collect();
        self.groups = apps::group(&self.pin_keys, &keys);
    }
    fn count(&self) -> i32 {
        4 + (self.groups.running.len() + self.pins.len())
            .min(capacity(self.rect_width(), self.cell)) as i32
    }
    fn rect_width(&self) -> i32 {
        self.screen.bounds.right - self.screen.bounds.left
    }
    fn live_width(&self) -> i32 {
        self.cell * 3 / 2
    }
    fn gap(&self) -> i32 {
        (self.cell / 7).max(4)
    }
    fn content_width(&self) -> i32 {
        (self.count() - 1) * self.cell + self.live_width() + self.gap()
    }
    fn live_left(&self) -> i32 {
        (self.rect[2] - self.content_width()) / 2
    }
    fn left(&self) -> i32 {
        self.live_left() + self.live_width() + self.gap()
    }
    fn cell_x(&self, i: i32) -> i32 {
        self.left() + (if i >= self.count() - 2 { i - 1 } else { i }) * self.cell
    }
    unsafe fn refresh_screens(&mut self, next: bool) {
        let mut screens = display::screens();
        self.display_count = screens.len();
        if next {
            self.s.display = ((usize::from(self.s.display) + 1) % screens.len()).min(255) as u8;
        }
        let index = usize::from(self.s.display);
        self.screen = screens.swap_remove(if index < screens.len() { index } else { 0 });
    }
    unsafe fn layout(&mut self) {
        let scale = self.screen.dpi.clamp(96, 288) as i32;
        let sw = self.rect_width();
        let bounds = if self.s.native {
            self.screen.work
        } else {
            self.screen.bounds
        };
        self.cell = ((if self.s.small { 44 } else { 55 }) * scale / 96).min((sw / 6).max(1));
        let width = if self.s.wide {
            sw
        } else {
            (self.content_width() + 14).min(sw)
        };
        let height = self.cell + (self.cell / 3).max(8);
        let y = match (self.s.top, self.hidden) {
            (true, true) => bounds.top - height + 3,
            (true, false) => bounds.top + 8,
            (false, true) => bounds.bottom - 3,
            _ => bounds.bottom - height - 8,
        };
        let rect = [self.screen.bounds.left + (sw - width) / 2, y, width, height];
        if self.rect != rect {
            let resized = self.rect[2..] != rect[2..];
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
            if resized {
                let r = if self.s.wide {
                    CreateRoundRectRgn(0, 0, width + 1, height + 1, height * 2 / 3, height * 2 / 3)
                } else {
                    let x = self.live_left() + self.live_width();
                    let main = self.left() - self.gap() / 4;
                    let capsule =
                        CreateRoundRectRgn(0, 0, x + 1, height + 1, height * 2 / 3, height * 2 / 3);
                    let strip = CreateRoundRectRgn(
                        main,
                        0,
                        width + 1,
                        height + 1,
                        height * 2 / 3,
                        height * 2 / 3,
                    );
                    CombineRgn(capsule, capsule, strip, RGN_OR);
                    DeleteObject(strip);
                    capsule
                };
                if SetWindowRgn(self.h, r, 1) == 0 {
                    DeleteObject(r);
                }
            }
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
        let game = display::fullscreen(self.screen.handle) && !self.menu;
        if self.game != game {
            self.preview = None;
            self.game = game;
            if game {
                dashboard::hide();
                panels::hide();
            }
            ShowWindow(self.h, if game { SW_HIDE } else { SW_SHOWNOACTIVATE });
        }
        let mut now = zeroed();
        GetLocalTime(&mut now);
        let label = format!("{:02}:{:02}", now.wHour, now.wMinute);
        let date = format!("{:02}/{:02}", now.wDay, now.wMonth);
        let now_instant = Instant::now();
        if !self.smoke && !self.hidden && !game && now_instant >= self.next_media {
            if env::var_os("AVENZIA_MOCK_SHELL").is_none() {
                dashboard::request_media();
            }
            self.next_media = now_instant + Duration::from_secs(8);
        }
        let mut live = dashboard::media_title().unwrap_or_else(|| "Musique".into());
        if let Some(t) = self.deadline {
            let remaining = t.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.deadline = None;
                MessageBeep(0x40);
            } else {
                let sec = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
                live = format!("{:02}:{:02}", sec / 60, sec % 60);
            }
        }
        let mut badge = String::new();
        if !self.s.private && !game && !self.smoke {
            if now_instant >= self.next_activity {
                activity::request();
                self.next_activity = now_instant + Duration::from_secs(3);
            }
            let state = activity::current();
            if state.voice.is_some() {
                badge = "Discord".into();
            } else if let Some((_, level)) = state.battery {
                badge = format!("{level} %");
            }
        }
        if self.badge != badge {
            self.badge = badge;
            self.redraw();
        }
        if self.clock != label || self.date != date || self.live != live {
            self.clock = label;
            self.date = date;
            self.live = live;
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
                    if let Some(i) = self.tasks.iter().position(|o| o.h == t.h && o.pid == t.pid) {
                        std::mem::replace(&mut old[i], Icon(null_mut()))
                    } else {
                        task_icon(t.h)
                    }
                })
                .collect();
            self.preview = None;
            self.process_keys
                .retain(|pid, _| list.iter().any(|t| t.pid == *pid));
            for t in &list {
                self.process_keys
                    .entry(t.pid)
                    .or_insert_with(|| apps::process_path(t.pid).map(|p| p.to_lowercase()));
            }
            self.tasks = list;
            self.group();
            self.redraw();
        }
        self.hidden = self.s.auto && self.hover < 0 && !dashboard::visible() && !panels::visible();
        self.layout();
        if self.refracts() {
            self.redraw();
        }
    }
    fn refracts(&self) -> bool {
        !self.s.opaque && !self.s.flat && !self.hidden && !self.game
    }
    unsafe fn paint(&self) {
        use glass::{area, fill, font, label, rounded, surface, Palette};
        let mut ps = zeroed();
        let dc = BeginPaint(self.h, &mut ps);
        let [_, _, width, height] = self.rect;
        let buffer = CreateCompatibleDC(dc);
        let bitmap = CreateCompatibleBitmap(dc, width, height);
        if buffer.is_null() || bitmap.is_null() {
            if !buffer.is_null() {
                DeleteDC(buffer);
            }
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            EndPaint(self.h, &ps);
            return;
        }
        let previous = SelectObject(buffer, bitmap);
        let p = Palette::new(self.s.light);
        let c = self.cell;
        let middle = height / 2;
        let radius = height * 2 / 3;
        let live = self.count() - 3;
        let lx = self.live_left();
        let main = self.left() - self.gap() / 4;
        let text = font(c * 24 / 100, 600, "Segoe UI");
        let small = font(c / 5, 400, "Segoe UI");
        let symbol = font(c * 34 / 100, 600, "Segoe UI Symbol");
        let centered = DT_CENTER | DT_VCENTER | DT_SINGLELINE;
        fill(
            buffer,
            area(0, 0, width, height),
            if self.composed { 0 } else { p.base },
        );
        if self.s.wide {
            surface(
                buffer,
                area(0, 0, width, height),
                radius,
                self.s.light,
                self.composed,
            );
            rounded(
                buffer,
                area(lx, c / 6, self.live_width(), height - c / 3),
                radius,
                p.tile,
                None,
            );
        } else {
            surface(
                buffer,
                area(0, 0, lx + self.live_width(), height),
                radius,
                self.s.light,
                self.composed,
            );
            surface(
                buffer,
                area(main, 0, width - main, height),
                radius,
                self.s.light,
                self.composed,
            );
        }
        if self.refracts() {
            if self.s.wide {
                lens::draw(buffer, self, &[area(0, 0, width, height)]);
            } else {
                lens::draw(
                    buffer,
                    self,
                    &[
                        area(0, 0, lx + self.live_width(), height),
                        area(main, 0, width - main, height),
                    ],
                );
            }
        }
        let dial = c * 42 / 100;
        rounded(
            buffer,
            area(lx + c / 7, middle - dial / 2, dial, dial),
            dial / 2,
            if self.hover == live {
                p.selected
            } else {
                p.tile
            },
            None,
        );
        label(
            buffer,
            area(lx + c / 7, middle - dial / 2, dial, dial),
            if self.deadline.is_some() {
                "◷"
            } else {
                "♫"
            },
            symbol,
            p.accent,
            centered,
        );
        label(
            buffer,
            area(
                lx + c * 63 / 100,
                if self.badge.is_empty() { 0 } else { -c / 8 },
                c * 82 / 100,
                height,
            ),
            &self.live,
            small,
            p.text,
            DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );

        if !self.badge.is_empty() {
            label(
                buffer,
                area(lx + c * 63 / 100, c / 8, c * 82 / 100, height),
                &self.badge,
                small,
                p.accent,
                DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }
        for i in (0..self.count()).filter(|&i| i != live) {
            let x = self.cell_x(i);
            let cx = x + c / 2;
            let over = i == self.hover;
            if over {
                rounded(
                    buffer,
                    area(x + c / 11, c / 7, c * 9 / 11, height - c * 2 / 7),
                    c / 3,
                    p.selected,
                    None,
                );
            }
            if i == 0 {
                let step = (c / 8).max(2);
                for dx in -1..=1 {
                    for dy in -1..=1 {
                        fill(
                            buffer,
                            area(
                                cx + dx * step - 1,
                                middle + dy * step - 1,
                                (step - 2).max(2),
                                (step - 2).max(2),
                            ),
                            p.accent,
                        );
                    }
                }
            } else if i == self.count() - 2 {
                for (offset, knob) in [(-c / 9, -c / 9), (c / 9, c / 10)] {
                    fill(
                        buffer,
                        area(cx - c / 5, middle + offset, c * 2 / 5, 2),
                        p.muted,
                    );
                    rounded(
                        buffer,
                        area(cx + knob - 3, middle + offset - 3, 7, 7),
                        7,
                        p.accent,
                        None,
                    );
                }
            } else if i == self.count() - 1 {
                label(
                    buffer,
                    area(x, middle - c / 3, c, c / 3),
                    &self.clock,
                    text,
                    p.text,
                    centered,
                );
                label(
                    buffer,
                    area(x, middle, c, c / 3),
                    &self.date,
                    small,
                    p.muted,
                    centered,
                );
            } else {
                let distance = if self.hover > 0 && self.hover < live {
                    (self.hover - i).abs()
                } else {
                    3
                };
                let growth = c * self.zoom * (3 - distance).max(0) / 100;
                let size = c * 62 / 100 + growth;
                let j = (i - 1) as usize;
                let members = self.members(i);
                let img = if j < self.pins.len() {
                    self.pins[j].0
                } else {
                    self.icons[members[0]].0
                };
                let active = (!members.is_empty())
                    .then(|| members.iter().any(|&k| self.tasks[k].h == self.last));
                if let Some(active) = active {
                    let dot = if active { c / 5 } else { (c / 13).max(3) };
                    rounded(
                        buffer,
                        area(cx - dot / 2, height - c / 7, dot, (c / 18).max(3)),
                        5,
                        if active { p.accent } else { p.muted },
                        None,
                    );
                }
                if img.is_null() {
                    label(buffer, area(x, 0, c, height), "◇", symbol, p.text, centered);
                } else {
                    DrawIconEx(
                        buffer,
                        cx - size / 2,
                        middle - size / 2 - growth / 3,
                        img,
                        size,
                        size,
                        0,
                        null_mut(),
                        DI_NORMAL,
                    );
                }
            }
        }
        for f in [text, small, symbol] {
            DeleteObject(f);
        }
        BitBlt(dc, 0, 0, width, height, buffer, 0, 0, SRCCOPY);
        SelectObject(buffer, previous);
        DeleteObject(bitmap);
        DeleteDC(buffer);
        EndPaint(self.h, &ps);
    }
    fn hit(&self, l: LPARAM) -> i32 {
        let x = l as i16 as i32;
        let y = (l >> 16) as i16 as i32;
        if y < 0 || y >= self.rect[3] {
            return -1;
        }
        if x >= 0 && x < self.live_left() + self.live_width() {
            return self.count() - 3;
        }
        let slot = (x - self.left()).max(0) / self.cell;
        if x < self.left() || slot >= self.count() - 1 {
            -1
        } else if slot >= self.count() - 3 {
            slot + 1
        } else {
            slot
        }
    }
    fn pin(&self, i: i32) -> bool {
        i > 0 && i < self.count() - 3 && i as usize <= self.pins.len()
    }
    fn members(&self, i: i32) -> &[usize] {
        if i <= 0 || i >= self.count() - 3 {
            return &[];
        }
        let j = i as usize - 1;
        if j < self.pins.len() {
            &self.groups.pins[j]
        } else {
            &self.groups.running[j - self.pins.len()]
        }
    }
    fn task(&self, i: i32) -> Option<HWND> {
        let members = self.members(i);
        members
            .iter()
            .find(|&&j| self.tasks[j].h == self.last)
            .or_else(|| members.first())
            .map(|&j| self.tasks[j].h)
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
            dashboard::show(self, dashboard::Page::Live)
        } else if i == self.count() - 1 {
            panels::panel(self, true)
        } else if i >= self.count() - 2 {
            dashboard::show(self, dashboard::Page::Control)
        } else if self.members(i).len() > 1 {
            self.window_menu(i);
        } else if let Some(h) = self.task(i) {
            self.activate(h);
        } else if self.pin(i) {
            open(&self.s.pins[i as usize - 1]);
        }
    }
    unsafe fn window_menu(&mut self, i: i32) {
        let members = self.members(i);
        let menu = CreatePopupMenu();
        for (index, &j) in members.iter().enumerate() {
            let item = CreatePopupMenu();
            AppendMenuW(item, MF_STRING, index * 2 + 1, w("Afficher").as_ptr());
            AppendMenuW(item, MF_STRING, index * 2 + 2, w("Fermer").as_ptr());
            AppendMenuW(
                menu,
                MF_POPUP,
                item as _,
                w(&self.tasks[j].title.replace('&', "&&")).as_ptr(),
            );
        }
        self.menu = true;
        self.preview = None;
        SetForegroundWindow(self.h);
        let mut point = zeroed();
        GetCursorPos(&mut point);
        let choice = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            point.x,
            point.y,
            0,
            self.h,
            null(),
        );
        DestroyMenu(menu);
        self.menu = false;
        self.hover = -1;
        self.redraw();
        if choice > 0 {
            let h = self.tasks[self.members(i)[(choice as usize - 1) / 2]].h;
            if choice % 2 == 1 {
                self.activate(h);
            } else {
                PostMessageW(h, WM_CLOSE, 0, 0);
            }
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
            add(48, "Lancer une nouvelle instance", false);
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
                (47, "Ouvrir les réglages", false),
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
            47 => dashboard::show(self, dashboard::Page::Settings),
            48 if self.pin(i) => open(&self.s.pins[i as usize - 1]),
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
            8 => &mut s.still,
            216 => &mut s.flat,
            217 => &mut s.private,
            _ => return,
        };
        *f = !*f;
        if id == 216 && s.opaque {
            s.flat = false;
        }
        if id == 216 && !s.flat {
            s.opaque = false;
        }
        if id == 217 {
            self.badge.clear();
            self.next_activity = Instant::now();
        }
        if !self.hot {
            self.s.native = true
        }
        self.hidden = false;
        self.sync();
        self.composed = glass::backdrop(self.h, !self.s.opaque, self.s.light);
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
            RESTORE_TASKBAR if !self.s.native => self.setting(1),
            RESTORE_TASKBAR => {}
            WM_HOTKEY if a == 2 => {
                self.hidden = false;
                if self.game {
                    self.game = false;
                    ShowWindow(h, SW_SHOWNOACTIVATE);
                }
                self.layout();
                panels::panel(self, false);
            }
            dashboard::ACTION => self.dashboard_action(a),
            WM_DWMCOMPOSITIONCHANGED => {
                self.composed = glass::backdrop(h, !self.s.opaque, self.s.light);
                self.redraw();
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
                self.refresh_screens(false);
                self.composed = glass::backdrop(h, !self.s.opaque, self.s.light);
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
                self.zoom = 0;
                KillTimer(h, 2);
                self.redraw();
            }
            WM_LBUTTONDOWN => {
                self.drag = self.hit(b);
                SetCapture(h);
            }
            WM_LBUTTONUP => {
                let i = self.hit(b);
                let j = self.drag;
                ReleaseCapture();
                self.drag = -1;
                if i == j {
                    self.click(i)
                } else if self.pin(i) && self.pin(j) {
                    self.s.pins.swap(i as usize - 1, j as usize - 1);
                    self.pins.swap(i as usize - 1, j as usize - 1);
                    self.pin_keys.swap(i as usize - 1, j as usize - 1);
                    self.group();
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
                    if DragQueryFileW(drop, j, null_mut(), 0) >= buf.len() as u32 {
                        continue;
                    }
                    let len = DragQueryFileW(drop, j, buf.as_mut_ptr(), buf.len() as u32);
                    let path = String::from_utf16_lossy(&buf[..len as usize]);
                    self.add_pin(path);
                }
                DragFinish(drop);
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
    let result = DOCK.with(|slot| slot.try_borrow_mut().ok()?.as_mut()?.message(msg, a, b));
    if msg == WM_HOTKEY && a == 1 && result.is_none() {
        bars(true);
        EndMenu();
        PostMessageW(h, RESTORE_TASKBAR, 0, 0);
        return 0;
    }
    result.unwrap_or_else(|| DefWindowProcW(h, msg, a, b))
}
fn enable_smoke_diagnostics() {
    if env::var_os("AVENZIA_MOCK_SHELL").is_none() {
        return;
    }
    if let Some(path) = env::var_os("AVENZIA_SMOKE_PANIC") {
        std::panic::set_hook(Box::new(move |info| {
            let _ = fs::write(
                &path,
                format!("{info}\n{:?}", std::backtrace::Backtrace::force_capture()),
            );
        }));
    }
}

pub unsafe fn run() {
    enable_smoke_diagnostics();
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
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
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
            welcomed: true,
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
    let mock = env::var_os("AVENZIA_MOCK_SHELL").is_some();
    if mock {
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
    let onboarding = !s.welcomed && !smoke && !mock;
    let composed = glass::backdrop(h, !s.opaque, s.light);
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
        pin_keys: vec![],
        process_keys: Default::default(),
        groups: apps::Grouping::default(),
        hover: -1,
        zoom: 0,
        clock: String::new(),
        date: String::new(),
        live: "Musique".into(),
        next_media: Instant::now(),
        next_activity: Instant::now(),
        badge: String::new(),
        composed,
        screen: display::screens().remove(0),
        display_count: 1,
        deadline: None,
        stopwatch: None,
        hidden: false,
        game: false,
        cell: 60,
        rect: [0; 4],
        menu: false,
        drag: -1,
        last: null_mut(),
    };
    dock.refresh_screens(false);
    dock.load_icons();
    dock.layout();
    DOCK.with(|s| *s.borrow_mut() = Some(dock));
    DragAcceptFiles(h, 1);
    ShowWindow(h, SW_SHOWNOACTIVATE);
    if SetTimer(h, 1, 1000, None) == 0 {
        return;
    }
    PostMessageW(h, WM_TIMER, 1, 0);
    if onboarding {
        PostMessageW(h, dashboard::ACTION, dashboard::OPEN_WELCOME, 0);
    }
    let mut m = zeroed();
    while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
        if dashboard::key(&m) || panels::key(&m) {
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
