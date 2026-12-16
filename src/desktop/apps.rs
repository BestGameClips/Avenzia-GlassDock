use super::*;
use windows::{
    core::{Interface, PCWSTR},
    Win32::{
        System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ},
        UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH},
    },
};

pub(super) unsafe fn process_path(pid: u32) -> Option<String> {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if process.is_null() {
        return None;
    }
    let mut buffer = [0; 1024];
    let mut length = buffer.len() as u32;
    let found = QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut length);
    CloseHandle(process);
    (found != 0).then(|| String::from_utf16_lossy(&buffer[..length as usize]))
}

pub(super) unsafe fn pin_key(path: &str) -> Option<String> {
    if path.to_ascii_lowercase().ends_with(".exe") {
        return Some(path.to_lowercase());
    }
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
    let persist = link.cast::<IPersistFile>().ok()?;
    persist.Load(PCWSTR(w(path).as_ptr()), STGM_READ).ok()?;
    let mut buffer = [0; 1024];
    link.GetPath(&mut buffer, null_mut(), SLGP_RAWPATH.0 as u32)
        .ok()?;
    let length = buffer.iter().position(|&n| n == 0)?;
    let target = String::from_utf16_lossy(&buffer[..length]);
    if target.starts_with('%') {
        return None;
    }
    let target = target.to_lowercase();
    (valid_pin(&target) && target.ends_with(".exe")).then_some(target)
}

#[derive(Default)]
pub(super) struct Grouping {
    pub pins: Vec<Vec<usize>>,
    pub running: Vec<Vec<usize>>,
}

pub(super) fn group(pins: &[Option<String>], keys: &[Option<String>]) -> Grouping {
    let mut result = Grouping {
        pins: vec![Vec::new(); pins.len()],
        running: Vec::new(),
    };
    for (index, key) in keys.iter().enumerate() {
        if let Some(key) = key {
            if let Some(pin) = pins.iter().position(|p| p.as_ref() == Some(key)) {
                result.pins[pin].push(index);
                continue;
            }
            if let Some(group) = result
                .running
                .iter_mut()
                .find(|g| keys[g[0]].as_ref() == Some(key))
            {
                group.push(index);
                continue;
            }
        }
        result.running.push(vec![index]);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combines_matching_windows_and_keeps_unknown_windows_independent() {
        let pins = [Some("browser.exe".into()), None];
        let windows = [
            Some("browser.exe".into()),
            Some("editor.exe".into()),
            None,
            Some("browser.exe".into()),
            Some("editor.exe".into()),
            None,
        ];
        let groups = group(&pins, &windows);
        assert_eq!(groups.pins, [vec![0, 3], vec![]]);
        assert_eq!(groups.running, [vec![1, 4], vec![2], vec![5]]);
    }
}
