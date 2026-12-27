//! Windows implementation of [`DeviceController`]:
//! - Battery via `GetSystemPowerStatus`
//! - Volume/mute via WASAPI `IAudioEndpointVolume` (graceful `Unsupported` fallback in headless CI)
//! - Media keys via `SendInput`
//! - Lock (`LockWorkStation`), sleep (`SetSuspendState`), display off (`WM_SYSCOMMAND`/`SC_MONITORPOWER`)
//! - Strict `http://`/`https://` URL opening via `ShellExecuteW` (never `cmd.exe`)
//! - LAN MAC discovery via `GetAdaptersAddresses`

use std::ptr::{null, null_mut};

use bridge_protocol::fleet::{ControlCapabilities, MediaAction};
use windows::Win32::Foundation::{RPC_E_CHANGED_MODE, S_FALSE, S_OK};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
    IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_TUNNEL,
    IP_ADAPTER_ADDRESSES_LH,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::Networking::WinSock::AF_UNSPEC;
use windows_sys::Win32::System::Power::{
    GetSystemPowerStatus, SYSTEM_POWER_STATUS, SetSuspendState,
};
use windows_sys::Win32::System::Shutdown::LockWorkStation;
use windows_sys::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_READOBJECTS, GetUserObjectInformationW, OpenInputDesktop, UOI_NAME,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput,
    VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK, VK_MEDIA_STOP,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BROADCAST, PostMessageW, SC_MONITORPOWER, SW_SHOWNORMAL, WM_SYSCOMMAND,
};

use super::INJECTED_MARK;
use crate::device_control::{
    ControlError, DeviceController, LocalTelemetry, MAX_REPORTED_MACS, is_virtual_windows_adapter,
    validate_open_url,
};

#[derive(Default)]
pub struct WinDeviceController;

impl WinDeviceController {
    pub fn new() -> Self {
        Self
    }
}

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init() -> Result<Self, ControlError> {
        // SAFETY: standard per-thread COM initialisation.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(ControlError::Unsupported(format!(
                "COM init failed: {hr:?}"
            )))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: balanced with successful `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

fn with_audio_endpoint<T>(
    f: impl FnOnce(&IAudioEndpointVolume) -> Result<T, ControlError>,
) -> Result<T, ControlError> {
    let _com = ComGuard::init()?;
    // SAFETY: COM is initialised on this thread and all arguments are documented constants.
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|e| ControlError::Unsupported(format!("audio enumerator unavailable: {e}")))?;
    // SAFETY: `enumerator` is a valid COM interface pointer.
    let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
        .map_err(|e| ControlError::Unsupported(format!("default audio output unavailable: {e}")))?;
    // SAFETY: `device` is a valid COM interface pointer.
    let endpoint: IAudioEndpointVolume =
        unsafe { device.Activate(CLSCTX_ALL, None) }.map_err(|e| {
            ControlError::Unsupported(format!("audio endpoint volume unavailable: {e}"))
        })?;
    f(&endpoint)
}

fn read_power() -> (Option<u8>, bool) {
    let mut status = SYSTEM_POWER_STATUS {
        ACLineStatus: 0,
        BatteryFlag: 0,
        BatteryLifePercent: 255,
        SystemStatusFlag: 0,
        BatteryLifeTime: 0,
        BatteryFullLifeTime: 0,
    };
    // SAFETY: valid out-pointer to a local `SYSTEM_POWER_STATUS`.
    if unsafe { GetSystemPowerStatus(&mut status) } == 0 {
        return (None, false);
    }
    let no_battery = (status.BatteryFlag & 128) != 0 || status.BatteryLifePercent == 255;
    if no_battery {
        return (None, false);
    }
    let pct = status.BatteryLifePercent.min(100);
    let charging = status.ACLineStatus == 1 || (status.BatteryFlag & 8) != 0;
    (Some(pct), charging)
}

fn read_audio() -> Option<(u8, bool)> {
    with_audio_endpoint(|ep| {
        // SAFETY: `ep` is a valid `IAudioEndpointVolume` COM object.
        let level = unsafe { ep.GetMasterVolumeLevelScalar() }
            .map_err(|e| ControlError::Unsupported(format!("volume read failed: {e}")))?;
        // SAFETY: `ep` is a valid `IAudioEndpointVolume` COM object.
        let muted = unsafe { ep.GetMute() }
            .map_err(|e| ControlError::Unsupported(format!("mute read failed: {e}")))?;
        let pct = (level * 100.0).round().clamp(0.0, 100.0) as u8;
        Ok((pct, muted.as_bool()))
    })
    .ok()
}

fn read_screen_locked() -> Option<bool> {
    // SAFETY: `OpenInputDesktop` has no preconditions; non-null handle is closed below.
    let hdesk = unsafe { OpenInputDesktop(0, 0, DESKTOP_READOBJECTS) };
    if hdesk.is_null() {
        return None;
    }
    let mut buf = [0u16; 128];
    let mut needed = 0u32;
    // SAFETY: `hdesk` is valid and `buf` holds `buf.len() * 2` bytes.
    let ok = unsafe {
        GetUserObjectInformationW(
            hdesk,
            UOI_NAME,
            buf.as_mut_ptr().cast(),
            (buf.len() * std::mem::size_of::<u16>()) as u32,
            &mut needed,
        )
    };
    // SAFETY: `hdesk` is closed exactly once.
    unsafe { CloseDesktop(hdesk) };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let name = String::from_utf16_lossy(&buf[..len]);
    match name.as_str() {
        "Default" => Some(false),
        "Winlogon" => Some(true),
        _ => None,
    }
}

fn read_wide(ptr: *const u16) -> String {
    if ptr.is_null() {
        return String::new();
    }
    let mut len = 0usize;
    // SAFETY: `ptr` is a NUL-terminated UTF-16 string returned by Win32; bounded defensively.
    unsafe {
        while len < 512 && *ptr.add(len) != 0 {
            len += 1;
        }
        String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len))
    }
}

fn read_lan_adapters() -> (Vec<[u8; 6]>, Option<String>) {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    let mut buf: Vec<u64>;
    loop {
        buf = vec![0u64; (size as usize).div_ceil(8)];
        // SAFETY: `buf` is 8-byte aligned and at least `size` bytes long.
        let rc = unsafe {
            GetAdaptersAddresses(
                u32::from(AF_UNSPEC),
                flags,
                null(),
                buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>(),
                &mut size,
            )
        };
        if rc == ERROR_SUCCESS {
            break;
        }
        if rc == ERROR_BUFFER_OVERFLOW && size <= 4 * 1024 * 1024 {
            continue;
        }
        return (Vec::new(), None);
    }

    let mut macs = Vec::new();
    let mut active_name = None;
    let mut cur = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
    while !cur.is_null() {
        // SAFETY: linked list nodes live inside `buf`.
        let adapter = unsafe { &*cur };
        cur = adapter.Next;

        if adapter.IfType == IF_TYPE_SOFTWARE_LOOPBACK || adapter.IfType == IF_TYPE_TUNNEL {
            continue;
        }
        if adapter.IfType != IF_TYPE_ETHERNET_CSMACD && adapter.IfType != IF_TYPE_IEEE80211 {
            continue;
        }
        if adapter.OperStatus != IfOperStatusUp {
            continue;
        }
        let desc = read_wide(adapter.Description);
        let friendly = read_wide(adapter.FriendlyName);
        if is_virtual_windows_adapter(&desc) || is_virtual_windows_adapter(&friendly) {
            continue;
        }
        if active_name.is_none() && !friendly.is_empty() {
            active_name = Some(friendly);
        }
        if adapter.PhysicalAddressLength == 6 {
            let mut mac = [0u8; 6];
            mac.copy_from_slice(&adapter.PhysicalAddress[..6]);
            if mac != [0; 6] && mac != [0xff; 6] && !macs.contains(&mac) {
                macs.push(mac);
                if macs.len() >= MAX_REPORTED_MACS {
                    break;
                }
            }
        }
    }
    (macs, active_name)
}

fn send_media_vk(vk: u16) -> Result<(), ControlError> {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_EXTENDEDKEY,
                    time: 0,
                    dwExtraInfo: INJECTED_MARK,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: INJECTED_MARK,
                },
            },
        },
    ];
    // SAFETY: `inputs` is a valid 2-element slice of initialized `INPUT` structs.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<INPUT>() as i32,
        )
    };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        Err(ControlError::Os(
            "SendInput blocked while sending media key".into(),
        ))
    }
}

impl DeviceController for WinDeviceController {
    fn capabilities(&self) -> ControlCapabilities {
        let (battery, _) = read_power();
        let has_audio = read_audio().is_some();
        ControlCapabilities {
            volume: has_audio,
            media: true,
            lock_screen: true,
            sleep: true,
            display_off: true,
            open_url: true,
            ping: true,
            battery: battery.is_some(),
            wake_on_lan: true,
        }
    }

    fn collect_telemetry(&self) -> LocalTelemetry {
        let (battery_percent, battery_charging) = read_power();
        let audio = read_audio();
        let (volume, muted) = match audio {
            Some((v, m)) => (Some(v), m),
            None => (None, false),
        };
        let screen_locked = read_screen_locked();
        let (lan_macs, active_network) = read_lan_adapters();
        let active_network = active_network.or_else(|| {
            crate::windows::current_network().map(|n| format!("{}/{}", n.subnet, n.prefix_len))
        });
        let capabilities = ControlCapabilities {
            volume: audio.is_some(),
            media: true,
            lock_screen: true,
            sleep: true,
            display_off: true,
            open_url: true,
            ping: true,
            battery: battery_percent.is_some(),
            wake_on_lan: !lan_macs.is_empty(),
        };
        LocalTelemetry {
            battery_percent,
            battery_charging,
            volume,
            muted,
            screen_locked,
            active_network,
            lan_macs,
            capabilities,
        }
    }

    fn set_volume(&self, percent: u8) -> Result<(), ControlError> {
        if percent > 100 {
            return Err(ControlError::InvalidArgument(
                "volume must be <= 100".into(),
            ));
        }
        let scalar = f32::from(percent) / 100.0;
        with_audio_endpoint(|ep| {
            // SAFETY: `ep` is a valid `IAudioEndpointVolume` COM object.
            unsafe { ep.SetMasterVolumeLevelScalar(scalar, null()) }
                .map_err(|e| ControlError::Os(format!("SetMasterVolumeLevelScalar failed: {e}")))
        })
    }

    fn set_mute(&self, muted: bool) -> Result<(), ControlError> {
        with_audio_endpoint(|ep| {
            // SAFETY: `ep` is a valid `IAudioEndpointVolume` COM object.
            unsafe { ep.SetMute(muted, null()) }
                .map_err(|e| ControlError::Os(format!("SetMute failed: {e}")))
        })
    }

    fn media_action(&self, action: MediaAction) -> Result<(), ControlError> {
        let vk = match action {
            MediaAction::PlayPause => VK_MEDIA_PLAY_PAUSE,
            MediaAction::Next => VK_MEDIA_NEXT_TRACK,
            MediaAction::Prev => VK_MEDIA_PREV_TRACK,
            MediaAction::Stop => VK_MEDIA_STOP,
        };
        send_media_vk(vk)
    }

    fn lock_screen(&self) -> Result<(), ControlError> {
        // SAFETY: `LockWorkStation` takes no arguments.
        if unsafe { LockWorkStation() } != 0 {
            Ok(())
        } else {
            Err(ControlError::Os("LockWorkStation failed".into()))
        }
    }

    fn sleep(&self) -> Result<(), ControlError> {
        // SAFETY: `SetSuspendState(hibernate=false, force=false, disable_wake=false)`.
        if unsafe { SetSuspendState(false, false, false) } {
            Ok(())
        } else {
            Err(ControlError::Os("SetSuspendState failed".into()))
        }
    }

    fn display_off(&self) -> Result<(), ControlError> {
        // SAFETY: broadcasting `WM_SYSCOMMAND` / `SC_MONITORPOWER` with lParam=2 turns displays off.
        if unsafe { PostMessageW(HWND_BROADCAST, WM_SYSCOMMAND, SC_MONITORPOWER as usize, 2) } != 0
        {
            Ok(())
        } else {
            Err(ControlError::Os(
                "PostMessageW(SC_MONITORPOWER) failed".into(),
            ))
        }
    }

    fn open_url(&self, url: &str) -> Result<(), ControlError> {
        validate_open_url(url)?;
        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `verb` and `target` are NUL-terminated UTF-16 strings; `url` is strictly
        // validated to be `http://` or `https://` without control/whitespace characters.
        let rc = unsafe {
            ShellExecuteW(
                null_mut(),
                verb.as_ptr(),
                target.as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            )
        };
        if (rc as isize) > 32 {
            Ok(())
        } else {
            Err(ControlError::Os(format!(
                "ShellExecuteW failed with code {}",
                rc as isize
            )))
        }
    }
}
