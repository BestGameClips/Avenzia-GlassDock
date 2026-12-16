use super::*;
use std::sync::{mpsc, Mutex, OnceLock};
use windows::{
    core::{Interface, Result, GUID},
    Win32::{
        Media::Audio::{
            eCapture, eRender, AudioSessionStateActive, IAudioSessionControl2,
            IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        },
        System::Com::{
            CoCreateInstance, StructuredStorage::PropVariantToGUID, CLSCTX_ALL, STGM_READ,
        },
        UI::Shell::PropertiesSystem::PROPERTYKEY,
    },
};
use windows_sys::Win32::Devices::{DeviceAndDriverInstallation::*, Properties::*};

#[derive(Default, Clone)]
pub(super) struct Activity {
    pub voice: Option<Instant>,
    pub battery: Option<(String, u8)>,
}

static CURRENT: Mutex<Activity> = Mutex::new(Activity {
    voice: None,
    battery: None,
});
static REQUEST: OnceLock<Option<mpsc::SyncSender<()>>> = OnceLock::new();

pub(super) fn current() -> Activity {
    CURRENT.lock().unwrap().clone()
}

fn discord(path: &str) -> bool {
    matches!(
        path.rsplit('\\')
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "discord.exe" | "discordcanary.exe" | "discordptb.exe" | "discorddevelopment.exe"
    )
}

unsafe fn voice(devices: &IMMDeviceEnumerator) -> Result<bool> {
    let inputs = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
    for index in 0..inputs.GetCount()? {
        let Ok(device) = inputs.Item(index) else {
            continue;
        };
        let Ok(manager) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
            continue;
        };
        let Ok(sessions) = manager.GetSessionEnumerator() else {
            continue;
        };
        for i in 0..sessions.GetCount()? {
            let Ok(session) = sessions.GetSession(i) else {
                continue;
            };
            if session.GetState().ok() != Some(AudioSessionStateActive) {
                continue;
            }
            let Ok(info) = session.cast::<IAudioSessionControl2>() else {
                continue;
            };
            if info
                .GetProcessId()
                .ok()
                .and_then(|pid| apps::process_path(pid))
                .is_some_and(|path| discord(&path))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

const LEVEL: DEVPROPKEY = DEVPROPKEY {
    fmtid: windows_sys::core::GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};

unsafe fn property(
    set: HDEVINFO,
    device: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
    expected: u32,
    buf: &mut [u8],
) -> Option<usize> {
    let (mut kind, mut size) = (0, 0);
    let ok = SetupDiGetDevicePropertyW(
        set,
        device,
        key,
        &mut kind,
        buf.as_mut_ptr(),
        buf.len() as _,
        &mut size,
        0,
    );
    (ok != 0 && kind == expected && size as usize <= buf.len()).then_some(size as usize)
}

unsafe fn battery(devices: &IMMDeviceEnumerator) -> Option<(String, u8)> {
    // Match the Bluetooth node to an active audio endpoint, excluding mice and keyboards.
    let endpoints = devices
        .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)
        .ok()?;
    let container = PROPERTYKEY {
        fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c),
        pid: 2,
    };
    let mut ids = Vec::new();
    for i in 0..endpoints.GetCount().ok()? {
        let Ok(value) = endpoints
            .Item(i)
            .and_then(|d| d.OpenPropertyStore(STGM_READ))
            .and_then(|s| s.GetValue(&container))
        else {
            continue;
        };
        if let Ok(id) = PropVariantToGUID(&value) {
            if id != GUID::zeroed() {
                ids.push(id);
            }
        }
    }
    if ids.is_empty() {
        return None;
    }
    let set = SetupDiGetClassDevsW(&GUID_DEVCLASS_BLUETOOTH, null(), null_mut(), DIGCF_PRESENT);
    if set == -1 {
        return None;
    }
    let mut device = SP_DEVINFO_DATA {
        cbSize: size_of::<SP_DEVINFO_DATA>() as _,
        ..zeroed()
    };
    let mut result = None;
    let mut index = 0;
    while SetupDiEnumDeviceInfo(set, index, &mut device) != 0 {
        index += 1;
        let mut level = [0u8];
        if property(set, &device, &LEVEL, DEVPROP_TYPE_BYTE, &mut level) != Some(1)
            || level[0] > 100
        {
            continue;
        }
        let mut bytes = [0u8; 16];
        if property(
            set,
            &device,
            &DEVPKEY_Device_ContainerId,
            DEVPROP_TYPE_GUID,
            &mut bytes,
        ) != Some(16)
        {
            continue;
        }
        let id = std::ptr::read_unaligned(bytes.as_ptr().cast::<GUID>());
        if !ids.contains(&id) {
            continue;
        }
        let mut name = [0u8; 512];
        let size = property(
            set,
            &device,
            &DEVPKEY_Device_FriendlyName,
            DEVPROP_TYPE_STRING,
            &mut name,
        )
        .unwrap_or(0);
        let units: Vec<_> = name[..size]
            .chunks_exact(2)
            .map(|p| u16::from_le_bytes([p[0], p[1]]))
            .take_while(|&v| v != 0)
            .collect();
        let title = if units.is_empty() {
            "Audio Bluetooth".into()
        } else {
            String::from_utf16_lossy(&units)
        };
        result = Some((title, level[0]));
        break;
    }
    SetupDiDestroyDeviceInfoList(set);
    result
}

pub(super) fn request() {
    let queue = REQUEST.get_or_init(|| {
        let (sender, receiver) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("Avenzia audio".into())
            .spawn(move || unsafe {
                if CoInitializeEx(null(), COINIT_MULTITHREADED as _) < 0 {
                    return;
                }
                let mut next = Instant::now();
                let mut state = Activity::default();
                while receiver.recv().is_ok() {
                    let devices: Result<IMMDeviceEnumerator> =
                        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
                    if let Ok(devices) = devices {
                        if voice(&devices).unwrap_or(false) {
                            state.voice.get_or_insert_with(Instant::now);
                        } else {
                            state.voice = None
                        }
                        if Instant::now() >= next {
                            state.battery = battery(&devices);
                            next = Instant::now() + Duration::from_secs(30);
                        }
                    } else {
                        state = Activity::default()
                    }
                    *CURRENT.lock().unwrap() = state.clone();
                }
                CoUninitialize();
            })
            .ok()?;
        Some(sender)
    });
    if let Some(sender) = queue {
        let _ = sender.try_send(());
    }
}

#[test]
fn recognizes_discord_clients() {
    assert!(discord(r"C:\Apps\DiscordPTB.exe"));
    assert!(!discord(r"C:\Discord\Update.exe"));
}
