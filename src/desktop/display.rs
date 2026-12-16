use super::*;

pub(super) struct Screen {
    pub bounds: RECT,
    pub work: RECT,
    pub dpi: u32,
    pub handle: HMONITOR,
}

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _: HDC,
    _: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let list = &mut *(data as *mut Vec<(bool, Screen)>);
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..zeroed()
    };
    if GetMonitorInfoW(monitor, &mut info) != 0 {
        let (mut dpi, mut vertical) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut vertical);
        list.push((
            info.dwFlags & MONITORINFOF_PRIMARY != 0,
            Screen {
                bounds: info.rcMonitor,
                work: info.rcWork,
                dpi,
                handle: monitor,
            },
        ));
    }
    1
}

pub(super) unsafe fn screens() -> Vec<Screen> {
    let mut list = Vec::<(bool, Screen)>::new();
    EnumDisplayMonitors(
        null_mut(),
        null(),
        Some(collect_monitor),
        &mut list as *mut _ as _,
    );
    list.sort_by_key(|(primary, screen)| (!primary, screen.bounds.left, screen.bounds.top));
    if list.is_empty() {
        let bounds = RECT {
            left: 0,
            top: 0,
            right: GetSystemMetrics(SM_CXSCREEN).max(1),
            bottom: GetSystemMetrics(SM_CYSCREEN).max(1),
        };
        return vec![Screen {
            bounds,
            work: bounds,
            dpi: 96,
            handle: null_mut(),
        }];
    }
    list.into_iter().map(|(_, screen)| screen).collect()
}

pub(super) unsafe fn fullscreen(monitor: HMONITOR) -> bool {
    let h = GetForegroundWindow();
    if h.is_null()
        || h == GetShellWindow()
        || h == GetDesktopWindow()
        || monitor.is_null()
        || MonitorFromWindow(h, MONITOR_DEFAULTTONULL) != monitor
        || IsZoomed(h) != 0
    {
        return false;
    }
    let mut class = [0; 64];
    let length = GetClassNameW(h, class.as_mut_ptr(), class.len() as i32);
    if matches!(
        String::from_utf16_lossy(&class[..length as usize]).as_str(),
        "Progman" | "WorkerW" | "Shell_TrayWnd"
    ) {
        return false;
    }
    let mut bounds = zeroed();
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..zeroed()
    };
    GetMonitorInfoW(monitor, &mut info) != 0
        && GetWindowRect(h, &mut bounds) != 0
        && bounds.left <= info.rcMonitor.left
        && bounds.top <= info.rcMonitor.top
        && bounds.right >= info.rcMonitor.right
        && bounds.bottom >= info.rcMonitor.bottom
}
