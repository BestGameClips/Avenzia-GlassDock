use super::*;
use glass::{area, font, label, rounded, surface, Palette};
use std::sync::{mpsc, Mutex, OnceLock};
use windows::{
    core::Interface,
    Media::Control::GlobalSystemMediaTransportControlsSessionManager,
    Win32::Media::Audio::{
        eMultimedia, eRender, AudioSessionStateExpired, Endpoints::IAudioEndpointVolume,
        IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
        ISimpleAudioVolume, MMDeviceEnumerator,
    },
};
use windows_sys::Win32::System::Shutdown::LockWorkStation;
use windows_sys::Win32::UI::Controls::*;

const TBM_GETPOS: u32 = WM_USER;

pub(super) const ACTION: u32 = WM_APP + 20;
pub(super) const OPEN_WELCOME: usize = 200;
const OPEN_SETTINGS: usize = 201;
const OPEN_CONTROL: usize = 202;
const WELCOME_DONE: usize = 203;
const NEXT_DISPLAY: usize = 204;
const STOPWATCH: usize = 205;
const CLOSE: usize = 206;
const VOLUME: usize = 207;
const MUTE: usize = 208;
const LOCK: usize = 209;
const NIGHT: usize = 210;
const RELOAD_MIXER: usize = 211;
const WINDOWS_MIXER: usize = 212;
const SHUTDOWN: usize = 213;
const RESTART: usize = 214;
const POWER_SETTINGS: usize = 215;
const FIRST_MIX_CHANNEL: usize = 300;
const OPEN_LIVE: usize = 218;
const PANEL: &str = "AvenziaGlassPanel";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Page {
    Control,
    Live,
    Mixer,
    Power,
    Settings,
    Welcome,
}

#[derive(Clone)]
struct View {
    page: Page,
    width: i32,
    height: i32,
    dpi: i32,
    light: bool,
    composed: bool,
    owner: HWND,
    dock: HWND,
    last_time: Option<(u64, u64, u64)>,
    cpu: Option<u64>,
    elapsed: Option<Instant>,
    timer: Option<Instant>,
    private: bool,
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
    static MIXER: RefCell<Vec<Channel>> = const { RefCell::new(Vec::new()) };
}

struct Channel {
    name: String,
    volume: ISimpleAudioVolume,
}
static MEDIA_QUEUE: OnceLock<Option<mpsc::SyncSender<()>>> = OnceLock::new();
static MEDIA: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

fn view() -> Option<View> {
    VIEW.with(|cell| cell.try_borrow().ok()?.clone())
}

fn px(dpi: i32, value: i32) -> i32 {
    (value * dpi + 48) / 96
}

unsafe fn panel() -> HWND {
    FindWindowW(w(PANEL).as_ptr(), null())
}

pub(super) unsafe fn visible() -> bool {
    let h = panel();
    !h.is_null() && IsWindowVisible(h) != 0
}

pub(super) unsafe fn hide() {
    let h = panel();
    if !h.is_null() {
        KillTimer(h, 1);
        ShowWindow(h, SW_HIDE);
        MIXER.with(|channels| channels.borrow_mut().clear());
    }
}

pub(super) fn media_title() -> Option<String> {
    let media = MEDIA.lock().unwrap();
    (!media.0.is_empty()).then(|| media.0.clone())
}

pub(super) fn request_media() {
    let sender = MEDIA_QUEUE.get_or_init(|| {
        let (sender, receiver) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("Avenzia médias".into())
            .spawn(move || {
                use windows::Win32::System::WinRT::{
                    RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED,
                };
                if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
                    return;
                }
                let mut manager = None;
                while receiver.recv().is_ok() {
                    let properties = (|| {
                        if manager.is_none() {
                            manager = Some(
                                GlobalSystemMediaTransportControlsSessionManager::RequestAsync()?
                                    .get()?,
                            );
                        }
                        manager
                            .as_ref()
                            .unwrap()
                            .GetCurrentSession()?
                            .TryGetMediaPropertiesAsync()?
                            .get()
                    })();
                    let data = properties
                        .map(|metadata| {
                            (
                                metadata.Title().unwrap_or_default().to_string_lossy(),
                                metadata.Artist().unwrap_or_default().to_string_lossy(),
                            )
                        })
                        .unwrap_or_default();
                    *MEDIA.lock().unwrap() = data;
                }
                unsafe {
                    RoUninitialize();
                }
            })
            .ok()?;
        Some(sender)
    });
    if let Some(sender) = sender {
        let _ = sender.try_send(());
    }
}

unsafe fn output_device() -> windows::core::Result<IMMDevice> {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    devices.GetDefaultAudioEndpoint(eRender, eMultimedia)
}

unsafe fn audio() -> windows::core::Result<IAudioEndpointVolume> {
    output_device()?.Activate(windows::Win32::System::Com::CLSCTX_ALL, None)
}

unsafe fn channels() -> windows::core::Result<Vec<Channel>> {
    let source: IAudioSessionManager2 =
        output_device()?.Activate(windows::Win32::System::Com::CLSCTX_ALL, None)?;
    let sessions = source.GetSessionEnumerator()?;
    let count = sessions.GetCount()?;
    let mut list = Vec::new();
    for index in 0..count.min(50) {
        let entry = sessions.GetSession(index);
        let Ok(session) = entry else {
            continue;
        };
        if session.GetState().ok() == Some(AudioSessionStateExpired) {
            continue;
        }
        let (Ok(control), Ok(volume)) = (
            session.cast::<IAudioSessionControl2>(),
            session.cast::<ISimpleAudioVolume>(),
        ) else {
            continue;
        };
        let pid = control.GetProcessId().unwrap_or_default();
        let name = if control.IsSystemSoundsSession().0 == 0 {
            "Sons système".into()
        } else {
            apps::process_path(pid)
                .and_then(|path| {
                    PathBuf::from(path)
                        .file_stem()
                        .map(|name| name.to_string_lossy().into_owned())
                })
                .unwrap_or_else(|| format!("Application {pid}"))
        };
        list.push(Channel { name, volume });
        if list.len() == 5 {
            break;
        }
    }
    Ok(list)
}

unsafe fn volume_slider(h: HWND, id: usize, x: i32, y: i32, width: i32, height: i32) -> HWND {
    CreateWindowExW(
        0,
        TRACKBAR_CLASSW,
        w("Volume").as_ptr(),
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | TBS_NOTICKS as u32,
        x,
        y,
        width,
        height,
        h,
        id as _,
        GetModuleHandleW(null()),
        null(),
    )
}

unsafe fn refresh(h: HWND, read_media: bool) {
    let Some(v) = view() else {
        return;
    };
    if v.page == Page::Control {
        let slider = GetDlgItem(h, VOLUME as _);
        if GetCapture() != slider {
            if let Ok(endpoint) = audio() {
                if let Ok(volume) = endpoint.GetMasterVolumeLevelScalar() {
                    EnableWindow(slider, 1);
                    SendMessageW(slider, TBM_SETPOS, 1, (volume * 100.0).round() as _);
                }
            } else {
                EnableWindow(slider, 0);
            }
        }
        let (mut idle, mut kernel, mut user) = (zeroed(), zeroed(), zeroed());
        if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
            let ticks =
                |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
            let current = (ticks(idle), ticks(kernel), ticks(user));
            VIEW.with(|cell| {
                if let Some(v) = cell.borrow_mut().as_mut() {
                    if let Some(previous) = v.last_time.replace(current) {
                        let total = current.1.saturating_sub(previous.1)
                            + current.2.saturating_sub(previous.2);
                        if total > 0 {
                            v.cpu = Some(
                                100 - (100 * current.0.saturating_sub(previous.0) / total).min(100),
                            );
                        }
                    }
                }
            });
        }
    }
    if v.page == Page::Live {
        if read_media {
            request_media();
        }
        // Keep the panel's timer and stopwatch in sync with the dock.
        DOCK.with(|slot| {
            if let Ok(d) = slot.try_borrow() {
                if let Some(d) = d.as_ref() {
                    VIEW.with(|cell| {
                        if let Some(v) = cell.borrow_mut().as_mut() {
                            v.timer = d.deadline;
                            v.elapsed = d.stopwatch;
                        }
                    });
                }
            }
        });
    }
    InvalidateRect(h, null(), 0);
}

fn duration_text(duration: Duration) -> String {
    let sec = duration.as_secs();
    format!("{:02}:{:02}:{:02}", sec / 3600, sec / 60 % 60, sec % 60)
}

unsafe fn paint(h: HWND, v: &View) {
    let p = Palette::new(v.light);
    let at = |x, y, width, height| {
        area(
            px(v.dpi, x),
            px(v.dpi, y),
            px(v.dpi, width),
            px(v.dpi, height),
        )
    };
    let large = font(px(v.dpi, 24), 650, "Segoe UI");
    let regular = font(px(v.dpi, 13), 450, "Segoe UI");
    let mut ps = zeroed();
    let dc = BeginPaint(h, &mut ps);
    surface(
        dc,
        area(0, 0, v.width, v.height),
        px(v.dpi, 36),
        v.light,
        v.composed,
    );
    let row = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS;
    let heading = match v.page {
        Page::Control => "Centre de contrôle",
        Page::Live => "En direct",
        Page::Mixer => "Volume par application",
        Page::Power => "Alimentation",
        Page::Settings => "Réglages du dock",
        Page::Welcome => "Bienvenue dans Avenzia",
    };
    label(dc, at(21, 14, 255, 35), heading, large, p.text, row);
    match v.page {
        Page::Control => {
            label(
                dc,
                at(22, 126, 181, 24),
                "Volume de la sortie active",
                regular,
                p.text,
                row,
            );
            let mut power = zeroed();
            let battery =
                if GetSystemPowerStatus(&mut power) != 0 && power.BatteryLifePercent <= 100 {
                    format!("Batterie {} %", power.BatteryLifePercent)
                } else {
                    String::from("Alimentation secteur")
                };
            let mut memory = MEMORYSTATUSEX {
                dwLength: size_of::<MEMORYSTATUSEX>() as u32,
                ..zeroed()
            };
            let ram = if GlobalMemoryStatusEx(&mut memory) != 0 {
                format!("RAM {} %", memory.dwMemoryLoad)
            } else {
                "RAM —".into()
            };
            let cpu = v
                .cpu
                .map_or_else(|| "CPU —".into(), |n| format!("CPU {n} %"));
            label(
                dc,
                at(22, 246, 303, 28),
                &format!("{cpu}   ·   {ram}   ·   {battery}"),
                regular,
                p.muted,
                row,
            );
        }
        Page::Live => {
            let (title, artist) = MEDIA.lock().unwrap().clone();
            let title = if title.is_empty() {
                "Aucune lecture détectée"
            } else {
                &title
            };
            rounded(dc, at(17, 58, 310, 63), px(v.dpi, 23), p.tile, None);
            label(dc, at(30, 65, 285, 23), title, regular, p.text, row);
            label(dc, at(30, 90, 285, 21), &artist, regular, p.muted, row);
            let now = Instant::now();
            let timer = v
                .timer
                .filter(|&t| t > now)
                .map(|t| format!("Minuteur {}", duration_text(t - now)))
                .unwrap_or_else(|| "Minuteur prêt".into());
            let chrono = v
                .elapsed
                .map(|t| {
                    format!(
                        "Chronomètre {}",
                        duration_text(now.saturating_duration_since(t))
                    )
                })
                .unwrap_or_else(|| "Chronomètre prêt".into());
            label(dc, at(20, 183, 160, 25), &timer, regular, p.text, row);
            label(dc, at(20, 211, 304, 25), &chrono, regular, p.muted, row);
            if v.private {
                label(
                    dc,
                    at(20, 350, 304, 26),
                    "Suivi audio désactivé",
                    regular,
                    p.muted,
                    row,
                );
            } else {
                let state = activity::current();
                let voice = state
                    .voice
                    .map(|since| {
                        format!("Discord · Micro actif  {}", duration_text(since.elapsed()))
                    })
                    .unwrap_or_else(|| "Discord · Micro non détecté".into());
                label(dc, at(20, 344, 305, 26), &voice, regular, p.text, row);
                let battery = state
                    .battery
                    .map(|(name, level)| format!("{level} %  ·  {name}"))
                    .unwrap_or_else(|| "Audio Bluetooth · Batterie indisponible".into());
                label(dc, at(20, 371, 305, 26), &battery, regular, p.muted, row);
            }
        }
        Page::Mixer => {
            MIXER.with(|channels| {
                let channels = channels.borrow();
                if channels.is_empty() {
                    label(
                        dc,
                        at(21, 72, 299, 40),
                        "Aucune session audio disponible.",
                        regular,
                        p.muted,
                        row,
                    );
                }
                for (index, channel) in channels.iter().enumerate() {
                    label(
                        dc,
                        at(21, 68 + index as i32 * 46, 132, 28),
                        &channel.name,
                        regular,
                        p.text,
                        row,
                    );
                }
            });
        }
        Page::Settings => {
            label(
                dc,
                at(21, 52, 300, 23),
                "Les changements s’appliquent en direct.",
                regular,
                p.muted,
                row,
            );
        }
        Page::Power => {}
        Page::Welcome => {
            for (y, line) in [
                (62, "Glissez une application sur le dock pour l’épingler."),
                (91, "Ctrl + Alt + D ouvre les applications."),
                (120, "Ctrl + Alt + T réaffiche la barre Windows."),
                (149, "Les réglages permettent de la garder visible."),
            ] {
                label(dc, at(21, y, 303, 23), line, regular, p.text, row);
            }
        }
    }
    EndPaint(h, &ps);
    DeleteObject(large);
    DeleteObject(regular);
}

unsafe extern "system" fn wnd_proc(h: HWND, msg: u32, a: usize, b: isize) -> isize {
    match msg {
        WM_PAINT => {
            if let Some(v) = view() {
                paint(h, &v);
            }
        }
        WM_ERASEBKGND => return 1,
        WM_ACTIVATE if a as u16 == 0 => {
            if view().is_some_and(|v| v.page != Page::Welcome) {
                hide();
            }
        }
        WM_CLOSE => {
            if let Some(v) = view() {
                if v.page == Page::Welcome {
                    PostMessageW(v.dock, ACTION, WELCOME_DONE, 0);
                }
            }
            hide();
        }
        WM_COMMAND if b != 0 && (a >> 16) as u16 as u32 == BN_CLICKED => {
            if let Some(v) = view() {
                PostMessageW(v.dock, ACTION, a as u16 as usize, 0);
            }
        }
        WM_DRAWITEM if b != 0 => {
            if let Some(v) = view() {
                let item = &*(b as *const DRAWITEMSTRUCT);
                let mut title = [0; 128];
                let length = GetWindowTextW(item.hwndItem, title.as_mut_ptr(), title.len() as i32);
                let p = Palette::new(v.light);
                let pressed = item.itemState & ODS_SELECTED as u32 != 0;
                let focus = item.itemState & ODS_FOCUS as u32 != 0;
                let f = font(px(v.dpi, 13), 600, "Segoe UI");
                glass::fill(item.hDC, item.rcItem, if v.composed { 0 } else { p.base });
                rounded(
                    item.hDC,
                    item.rcItem,
                    px(v.dpi, 16),
                    if pressed || focus { p.selected } else { p.tile },
                    focus.then_some(p.accent),
                );
                label(
                    item.hDC,
                    item.rcItem,
                    &String::from_utf16_lossy(&title[..length as usize]),
                    f,
                    p.text,
                    DT_CENTER | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS,
                );
                DeleteObject(f);
                return 1;
            }
        }
        WM_HSCROLL if b != 0 => {
            let slider = b as HWND;
            let id = GetDlgCtrlID(slider) as usize;
            let position = SendMessageW(slider, TBM_GETPOS, 0, 0) as f32 / 100.0;
            if id == VOLUME {
                if let Ok(endpoint) = audio() {
                    let _ = endpoint.SetMasterVolumeLevelScalar(position, null());
                }
            } else if let Some(index) = id.checked_sub(FIRST_MIX_CHANNEL) {
                MIXER.with(|channels| {
                    if let Some(channel) = channels.borrow().get(index) {
                        let _ = channel.volume.SetMasterVolume(position, null());
                    }
                });
            }
        }
        WM_TIMER => refresh(h, true),
        _ => return DefWindowProcW(h, msg, a, b),
    }
    0
}

pub(super) unsafe fn key(msg: &MSG) -> bool {
    let Some(v) = view() else {
        return false;
    };
    if IsWindowVisible(v.owner) == 0 || (msg.hwnd != v.owner && IsChild(v.owner, msg.hwnd) == 0) {
        return false;
    }
    if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
        SendMessageW(v.owner, WM_CLOSE, 0, 0);
        return true;
    }
    IsDialogMessageW(v.owner, msg) != 0
}

pub(super) unsafe fn show(d: &Dock, page: Page) {
    let mut h = panel();
    let inst = GetModuleHandleW(null());
    if h.is_null() {
        let name = w(PANEL);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: inst,
            lpszClassName: name.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..zeroed()
        };
        RegisterClassW(&wc);
        h = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_CONTROLPARENT,
            name.as_ptr(),
            w("Avenzia · Panneau").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            d.h,
            null_mut(),
            inst,
            null(),
        );
        if h.is_null() {
            return;
        }
    }
    let old_focus = GetFocus();
    let old_id = if IsChild(h, old_focus) != 0 {
        GetDlgCtrlID(old_focus)
    } else {
        0
    };
    loop {
        let child = GetWindow(h, GW_CHILD);
        if child.is_null() {
            break;
        }
        DestroyWindow(child);
    }
    let bounds = d.screen.bounds;
    let units = match page {
        Page::Control => 326,
        Page::Live => 455,
        Page::Mixer => 361,
        Page::Power => 181,
        Page::Settings => 363,
        Page::Welcome => 253,
    };
    let dpi = (d.screen.dpi as i32)
        .min((bounds.right - bounds.left) * 96 / 348)
        .min((bounds.bottom - bounds.top) * 96 / units)
        .max(1);
    let scale = |n| px(dpi, n);
    let (width, height) = (scale(344), scale(units));
    let composed = glass::backdrop(h, !d.s.opaque, d.s.light);
    VIEW.with(|cell| {
        *cell.borrow_mut() = Some(View {
            page,
            width,
            height,
            dpi,
            light: d.s.light,
            composed,
            owner: h,
            dock: d.h,
            last_time: None,
            cpu: None,
            elapsed: d.stopwatch,
            timer: d.deadline,
            private: d.s.private,
        })
    });
    let region = CreateRoundRectRgn(0, 0, width + 1, height + 1, scale(36), scale(36));
    if SetWindowRgn(h, region, 1) == 0 {
        DeleteObject(region);
    }
    let button = |id, title: &str, x, y, width| {
        CreateWindowExW(
            0,
            w("Button").as_ptr(),
            w(title).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_OWNERDRAW as u32,
            scale(x),
            scale(y),
            scale(width),
            scale(35),
            h,
            id as _,
            inst,
            null(),
        )
    };
    MIXER.with(|list| list.borrow_mut().clear());
    if matches!(page, Page::Control | Page::Mixer) {
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES,
        });
    }
    button(CLOSE, "×", 288, 18, 38);
    match page {
        Page::Control => {
            button(13, "Wi-Fi", 17, 68, 96);
            button(14, "Bluetooth", 124, 68, 96);
            button(NIGHT, "Mode nuit", 231, 68, 96);
            button(MUTE, "Muet", 249, 146, 78);
            let slider = volume_slider(h, VOLUME, scale(18), scale(151), scale(213), scale(27));
            SendMessageW(slider, TBM_SETRANGEMAX, 0, 100);
            button(15, "Sortie audio", 17, 197, 96);
            button(16, "Mélangeur", 124, 197, 96);
            button(17, "Luminosité", 231, 197, 96);
            button(LOCK, "Verrouiller", 17, 278, 96);
            button(18, "Alimentation", 124, 278, 96);
            button(OPEN_SETTINGS, "Réglages", 231, 278, 96);
        }
        Page::Live => {
            button(20, "Précédent", 17, 134, 96);
            button(21, "Lecture / pause", 124, 134, 96);
            button(22, "Suivant", 231, 134, 96);
            button(40, "1 min", 17, 245, 70);
            button(41, "5 min", 96, 245, 70);
            button(42, "15 min", 176, 245, 70);
            button(44, "Annuler", 255, 245, 72);
            button(
                STOPWATCH,
                if d.stopwatch.is_some() {
                    "Réinitialiser le chronomètre"
                } else {
                    "Démarrer le chronomètre"
                },
                17,
                297,
                310,
            );
            button(14, "Bluetooth", 17, 403, 145);
            button(OPEN_SETTINGS, "Réglages", 172, 403, 155);
            request_media();
        }
        Page::Mixer => {
            let channels = channels().unwrap_or_default();
            for (index, channel) in channels.iter().enumerate() {
                let slider = volume_slider(
                    h,
                    FIRST_MIX_CHANNEL + index,
                    scale(157),
                    scale(68 + index as i32 * 46),
                    scale(164),
                    scale(28),
                );
                SendMessageW(slider, TBM_SETRANGEMAX, 0, 100);
                if let Ok(value) = channel.volume.GetMasterVolume() {
                    SendMessageW(slider, TBM_SETPOS, 1, (value * 100.0).round() as _);
                }
            }
            MIXER.with(|list| *list.borrow_mut() = channels);
            button(OPEN_CONTROL, "Retour", 17, 310, 81);
            button(RELOAD_MIXER, "Actualiser", 108, 310, 100);
            button(WINDOWS_MIXER, "Windows", 218, 310, 109);
        }
        Page::Power => {
            button(LOCK, "Verrouiller", 17, 68, 96);
            button(RESTART, "Redémarrer", 124, 68, 96);
            button(SHUTDOWN, "Arrêter", 231, 68, 96);
            button(OPEN_CONTROL, "Retour", 17, 119, 96);
            button(POWER_SETTINGS, "Réglages d’alimentation", 124, 119, 203);
        }
        Page::Settings => {
            let mut options = String::new();
            for (row, (id, name, checked)) in [
                (1, "Barre Windows", d.s.native),
                (2, "Thème clair", d.s.light),
                (3, "Fond opaque", d.s.opaque),
                (4, "Dock compact", d.s.small),
                (5, "Masquage auto", d.s.auto),
                (6, "Dock en haut", d.s.top),
                (7, "Pleine largeur", d.s.wide),
                (8, "Animations réduites", d.s.still),
            ]
            .into_iter()
            .enumerate()
            {
                options.clear();
                options.push_str(if checked { "✓  " } else { "○  " });
                options.push_str(name);
                button(
                    id,
                    &options,
                    17 + (row as i32 % 2) * 156,
                    81 + (row as i32 / 2) * 45,
                    154,
                );
            }
            let display = usize::from(d.s.display);
            let current = if display < d.display_count {
                display + 1
            } else {
                1
            };
            button(
                NEXT_DISPLAY,
                &format!("Écran {current}/{} · Suivant", d.display_count),
                17,
                264,
                196,
            );
            button(OPEN_CONTROL, "Commandes", 224, 264, 103);
            button(
                216,
                if d.s.flat || d.s.opaque {
                    "Activer le verre"
                } else {
                    "✓  Réfraction"
                },
                17,
                310,
                154,
            );
            button(
                217,
                if d.s.private {
                    "Activer le suivi audio"
                } else {
                    "✓  Suivi audio"
                },
                173,
                310,
                154,
            );
        }
        Page::Welcome => {
            button(WELCOME_DONE, "Commencer", 17, 195, 141);
            button(OPEN_SETTINGS, "Ouvrir les réglages", 170, 195, 157);
        }
    }
    let x = if page == Page::Live {
        d.rect[0]
    } else {
        d.rect[0] + d.rect[2] - width
    };
    let y = if d.s.top {
        d.rect[1] + d.rect[3] + scale(9)
    } else {
        d.rect[1] - height - scale(9)
    };
    SetWindowPos(
        h,
        HWND_TOPMOST,
        x.clamp(bounds.left, (bounds.right - width).max(bounds.left)),
        y.clamp(bounds.top, (bounds.bottom - height).max(bounds.top)),
        width,
        height,
        SWP_SHOWWINDOW,
    );
    SetForegroundWindow(h);
    let focus = GetDlgItem(h, old_id);
    SetFocus(if focus.is_null() {
        GetDlgItem(h, CLOSE as i32)
    } else {
        focus
    });
    KillTimer(h, 1);
    if matches!(page, Page::Control | Page::Live) {
        SetTimer(h, 1, 1300, None);
    }
    refresh(h, false);
}

impl Dock {
    pub(super) unsafe fn dashboard_action(&mut self, action: usize) {
        let page = view().map(|v| v.page);
        match action {
            OPEN_WELCOME => show(self, Page::Welcome),
            OPEN_SETTINGS => {
                if page == Some(Page::Welcome) {
                    self.s.welcomed = true;
                    self.save();
                }
                show(self, Page::Settings);
            }
            OPEN_CONTROL => show(self, Page::Control),
            OPEN_LIVE => show(self, Page::Live),
            WELCOME_DONE | CLOSE => {
                if page == Some(Page::Welcome) {
                    self.s.welcomed = true;
                    self.save();
                }
                hide();
            }
            NEXT_DISPLAY => {
                self.refresh_screens(true);
                self.layout();
                self.save();
                show(self, Page::Settings);
            }
            1..=8 | 216 | 217 => {
                self.setting(action);
                show(self, Page::Settings);
            }
            16 | RELOAD_MIXER => show(self, Page::Mixer),
            WINDOWS_MIXER => {
                hide();
                open("ms-settings:apps-volume");
            }
            18 => show(self, Page::Power),
            SHUTDOWN | RESTART => {
                let (argument, prompt) = if action == RESTART {
                    ("/r", "Redémarrer ce PC maintenant ?")
                } else {
                    ("/s", "Arrêter ce PC maintenant ?")
                };
                if MessageBoxW(
                    self.h,
                    w(prompt).as_ptr(),
                    w("Avenzia · Alimentation").as_ptr(),
                    MB_ICONQUESTION | MB_YESNO | MB_DEFBUTTON2,
                ) == IDYES
                {
                    if let Some(windows) = env::var_os("WINDIR") {
                        let exe = PathBuf::from(windows).join(r"System32\shutdown.exe");
                        let mut command = Command::new(exe);
                        use std::os::windows::process::CommandExt;
                        command
                            .creation_flags(CREATE_NO_WINDOW)
                            .args([argument, "/t", "0"]);
                        if command.spawn().is_err() {
                            MessageBoxW(
                                self.h,
                                w("Windows n’a pas pu lancer cette action.").as_ptr(),
                                w("Avenzia · Alimentation").as_ptr(),
                                MB_OK | MB_ICONERROR,
                            );
                        }
                    }
                }
            }
            POWER_SETTINGS => {
                hide();
                open("ms-settings:powersleep");
            }
            13..=15 | 17 | NIGHT | LOCK => {
                hide();
                match action {
                    LOCK => {
                        LockWorkStation();
                    }
                    NIGHT => open("ms-settings:nightlight"),
                    _ => open(
                        [
                            "ms-availablenetworks:",
                            "ms-settings:bluetooth",
                            "ms-settings:sound",
                            "ms-settings:apps-volume",
                            "ms-settings:display",
                            "ms-settings:powersleep",
                        ][action - 13],
                    ),
                }
            }
            20..=22 => self.media([12, 14, 11][action - 20]),
            MUTE => {
                if let Ok(endpoint) = audio() {
                    if let Ok(muted) = endpoint.GetMute() {
                        let _ = endpoint.SetMute(!muted.as_bool(), null());
                    }
                }
            }
            40..=42 => {
                self.deadline =
                    Some(Instant::now() + Duration::from_secs([60, 300, 900][action - 40]));
                self.tick();
            }
            44 => {
                self.deadline = None;
                self.tick();
            }
            STOPWATCH => {
                self.stopwatch = if self.stopwatch.is_none() {
                    Some(Instant::now())
                } else {
                    None
                };
                show(self, Page::Live);
            }
            _ => {}
        }
    }
}
