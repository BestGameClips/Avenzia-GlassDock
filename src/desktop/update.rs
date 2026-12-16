use super::*;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Networking::WinHttp::*;
static BUSY: AtomicBool = AtomicBool::new(false);
struct Handle(*mut c_void);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn handle(p: *mut c_void) -> Option<Handle> {
    if p.is_null() {
        None
    } else {
        Some(Handle(p))
    }
}
unsafe fn latest() -> Option<[u32; 3]> {
    let session = handle(WinHttpOpen(
        w("AvenziaGlassDock").as_ptr(),
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        null(),
        null(),
        0,
    ))?;
    WinHttpSetTimeouts(session.0, 4000, 4000, 4000, 6000);
    let host = handle(WinHttpConnect(session.0, w("github.com").as_ptr(), 443, 0))?;
    let req = handle(WinHttpOpenRequest(
        host.0,
        w("GET").as_ptr(),
        w("/BestGameClips/Avenzia-GlassDock/releases/latest/download/version.txt").as_ptr(),
        null(),
        null(),
        null(),
        WINHTTP_FLAG_SECURE,
    ))?;
    if WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) == 0
        || WinHttpReceiveResponse(req.0, null_mut()) == 0
    {
        return None;
    }
    let mut buf = [0u8; 64];
    let mut len = 0;
    while len < buf.len() {
        let mut n = 0;
        if WinHttpReadData(
            req.0,
            buf[len..].as_mut_ptr() as _,
            (buf.len() - len) as _,
            &mut n,
        ) == 0
        {
            return None;
        }
        if n == 0 {
            break;
        }
        len += n as usize;
    }
    if len == buf.len() {
        return None;
    }
    version(std::str::from_utf8(&buf[..len]).ok()?)
}
pub(super) fn check(automatic: bool) {
    if BUSY.swap(true, Ordering::Relaxed) {
        return;
    }
    std::thread::spawn(move || unsafe {
        let current = version(env!("CARGO_PKG_VERSION")).unwrap();
        let title = w("Avenzia GlassDock");
        match latest() {
            Some(v) if v > current => {
                let note = format!(
                    "Version {}.{}.{} disponible. Ouvrir la page de téléchargement GitHub ?",
                    v[0], v[1], v[2]
                );
                if MessageBoxW(
                    null_mut(),
                    w(&note).as_ptr(),
                    title.as_ptr(),
                    MB_YESNO | MB_ICONINFORMATION | MB_SETFOREGROUND,
                ) == IDYES
                {
                    open("https://github.com/BestGameClips/Avenzia-GlassDock/releases/latest");
                }
            }
            result if !automatic => {
                MessageBoxW(
                    null_mut(),
                    w(if result.is_some() {
                        "Le dock est à jour."
                    } else {
                        "Vérification indisponible. Réessaie plus tard."
                    })
                    .as_ptr(),
                    title.as_ptr(),
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            _ => {}
        }
        BUSY.store(false, Ordering::Relaxed);
    });
}
