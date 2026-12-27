use std::sync::Mutex;
use std::time::{Duration, Instant};

use bridge_protocol::BoundedString;
use bridge_protocol::input::{LayoutTag, LockState};
use windows_sys::Win32::Foundation::{LPARAM, RECT};
use windows_sys::Win32::Globalization::LCIDToLocaleName;
use windows_sys::Win32::Graphics::Gdi::{
    DISPLAY_DEVICEW, EnumDisplayDevicesW, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR,
    MONITORINFO, MONITORINFOEXW,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_BINARY, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, GetKeyboardLayout, VK_CAPITAL, VK_NUMLOCK, VK_SCROLL,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::{LocalScreen, ScreenInfo};

const CACHE_FOR: Duration = Duration::from_secs(2);
const EDD_GET_DEVICE_INTERFACE_NAME: u32 = 1;
const EDID_HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];

/// Parses physical `(width_mm, height_mm)` from a 128+ byte VESA EDID block.
/// Prefers Detailed Timing Descriptor #1 (millimetre precision) and falls back to
/// Basic Display Parameters bytes 21..22 (centimetres).
pub(crate) fn parse_edid_size_mm(edid: &[u8]) -> Option<(f64, f64)> {
    if edid.len() < 128 || edid[..8] != EDID_HEADER {
        return None;
    }
    let pixel_clock = u16::from_le_bytes([edid[54], edid[55]]);
    if pixel_clock != 0 {
        let w_mm = u16::from(edid[66]) | (u16::from(edid[68] >> 4) << 8);
        let h_mm = u16::from(edid[67]) | (u16::from(edid[68] & 0x0F) << 8);
        if (50..=5000).contains(&w_mm) && (50..=5000).contains(&h_mm) {
            return Some((f64::from(w_mm), f64::from(h_mm)));
        }
    }
    let w_cm = edid[21];
    let h_cm = edid[22];
    if w_cm >= 5 && h_cm >= 5 {
        return Some((f64::from(w_cm) * 10.0, f64::from(h_cm) * 10.0));
    }
    None
}

/// Extracts `(model, instance)` from a Windows display device interface string such as
/// `\\?\DISPLAY#DELA15B#5&1234abcd&0&UID4356#{guid}`.
pub(crate) fn parse_display_interface_id(device_id: &str) -> Option<(&str, &str)> {
    let mut parts = device_id.split('#');
    let head = parts.next()?;
    if !head.ends_with("DISPLAY") {
        return None;
    }
    let model = parts.next().filter(|s| !s.is_empty())?;
    let instance = parts.next().filter(|s| !s.is_empty())?;
    Some((model, instance))
}

fn wide_nul(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn utf16_z(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    String::from_utf16_lossy(&slice[..end])
}

fn read_edid_for_device(sz_device: &[u16; 32]) -> Option<(f64, f64)> {
    let mut dev = DISPLAY_DEVICEW {
        cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
        ..Default::default()
    };
    // SAFETY: `sz_device` is NUL-terminated and `dev.cb` is set to struct size.
    if unsafe {
        EnumDisplayDevicesW(
            sz_device.as_ptr(),
            0,
            &mut dev,
            EDD_GET_DEVICE_INTERFACE_NAME,
        )
    } == 0
    {
        return None;
    }
    let iface = utf16_z(&dev.DeviceID);
    let (model, instance) = parse_display_interface_id(&iface)?;
    let subkey =
        format!(r"SYSTEM\CurrentControlSet\Enum\DISPLAY\{model}\{instance}\Device Parameters");
    let subkey_w = wide_nul(&subkey);
    let value_w = wide_nul("EDID");

    let mut hkey: HKEY = std::ptr::null_mut();
    // SAFETY: NUL-terminated UTF-16 registry subkey; `hkey` closed below on success.
    if unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            subkey_w.as_ptr(),
            0,
            KEY_READ,
            &mut hkey,
        )
    } != 0
        || hkey.is_null()
    {
        return None;
    }
    struct KeyGuard(HKEY);
    impl Drop for KeyGuard {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` came from `RegOpenKeyExW`.
                unsafe { RegCloseKey(self.0) };
            }
        }
    }
    let _guard = KeyGuard(hkey);

    let mut reg_type = 0u32;
    let mut buf = [0u8; 256];
    let mut len = buf.len() as u32;
    // SAFETY: `hkey` is open, `value_w` is NUL-terminated, `buf` holds `len` bytes.
    let rc = unsafe {
        RegQueryValueExW(
            hkey,
            value_w.as_ptr(),
            std::ptr::null(),
            &mut reg_type,
            buf.as_mut_ptr(),
            &mut len,
        )
    };
    if rc != 0 || reg_type != REG_BINARY {
        return None;
    }
    parse_edid_size_mm(&buf[..(len as usize).min(buf.len())])
}

/// Monitors in physical pixels; cached briefly because injection asks for them often.
#[derive(Default)]
pub struct WinScreens {
    cache: Mutex<Option<(Instant, Vec<LocalScreen>)>>,
}

struct RawMonitor {
    rect: RECT,
    dpi: u32,
    size_mm: Option<(f64, f64)>,
}

unsafe extern "system" fn collect(
    monitor: HMONITOR,
    _hdc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> i32 {
    // SAFETY: `data` is the `&mut Vec<RawMonitor>` passed by `enumerate` and outlives the call.
    let out = unsafe { &mut *(data as *mut Vec<RawMonitor>) };
    let mut info = MONITORINFOEXW {
        monitorInfo: MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32,
            ..unsafe { std::mem::zeroed() }
        },
        ..Default::default()
    };
    // SAFETY: `MONITORINFOEXW` starts with `MONITORINFO` and `cbSize == size_of::<MONITORINFOEXW>()`.
    if unsafe { GetMonitorInfoW(monitor, &raw mut info.monitorInfo) } != 0 {
        let (mut dx, mut dy) = (96u32, 96u32);
        // SAFETY: out-pointers to locals.
        let ok = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) } == 0;
        out.push(RawMonitor {
            rect: info.monitorInfo.rcMonitor,
            dpi: if ok { dx } else { 96 },
            size_mm: read_edid_for_device(&info.szDevice),
        });
    }
    1
}

fn enumerate() -> Vec<LocalScreen> {
    let mut raw: Vec<RawMonitor> = Vec::new();
    // SAFETY: the callback only writes into `raw`, which lives across the call.
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(collect),
            &raw mut raw as LPARAM,
        );
    }
    raw.sort_by_key(|m| (m.rect.left, m.rect.top));
    raw.into_iter()
        .enumerate()
        .map(|(i, m)| {
            let px_w = (m.rect.right - m.rect.left).max(1) as u32;
            let px_h = (m.rect.bottom - m.rect.top).max(1) as u32;
            let size_mm = m
                .size_mm
                .map(|(w, h)| bridge_core::orient_size_mm(w, h, px_w, px_h));
            LocalScreen {
                id: i as u32,
                px_w,
                px_h,
                origin_x: m.rect.left,
                origin_y: m.rect.top,
                scale_permille: m.dpi * 1000 / 96,
                size_mm,
            }
        })
        .collect()
}

impl WinScreens {
    pub(crate) fn cached(&self) -> Vec<LocalScreen> {
        let mut cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((at, s)) = cache.as_ref()
            && at.elapsed() < CACHE_FOR
        {
            return s.clone();
        }
        let fresh = enumerate();
        *cache = Some((Instant::now(), fresh.clone()));
        fresh
    }
}

impl ScreenInfo for WinScreens {
    fn screens(&self) -> Vec<LocalScreen> {
        let fresh = enumerate();
        *self.cache.lock().unwrap_or_else(|p| p.into_inner()) =
            Some((Instant::now(), fresh.clone()));
        fresh
    }

    fn layout_tag(&self) -> Option<LayoutTag> {
        // SAFETY: plain Win32 queries about the foreground window.
        let langid = unsafe {
            let hwnd = GetForegroundWindow();
            let tid = GetWindowThreadProcessId(hwnd, std::ptr::null_mut());
            (GetKeyboardLayout(tid) as usize & 0xFFFF) as u32
        };
        let mut buf = [0u16; 85];
        // SAFETY: buffer and its length are passed together.
        let n = unsafe { LCIDToLocaleName(langid, buf.as_mut_ptr(), buf.len() as i32, 0) };
        let lang = if n > 1 {
            String::from_utf16_lossy(&buf[..n as usize - 1])
        } else {
            String::new()
        };
        Some(LayoutTag {
            lang: BoundedString::truncating(&lang),
            id: BoundedString::truncating(&format!("{langid:08X}")),
        })
    }

    fn locks(&self) -> LockState {
        // SAFETY: GetKeyState has no preconditions.
        let on = |vk: u16| unsafe { GetKeyState(i32::from(vk)) } & 1 == 1;
        LockState {
            caps: on(VK_CAPITAL),
            num: on(VK_NUMLOCK),
            scroll: on(VK_SCROLL),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_edid_dtd_and_cm_fallback() {
        let mut edid = [0u8; 128];
        edid[..8].copy_from_slice(&EDID_HEADER);
        edid[21] = 60;
        edid[22] = 34;
        // Without detailed timing pixel clock, falls back to cm -> mm.
        assert_eq!(parse_edid_size_mm(&edid), Some((600.0, 340.0)));

        // DTD #1 with exact 597 mm x 336 mm (0x255 x 0x150).
        edid[54] = 0x02;
        edid[55] = 0x3A;
        edid[66] = 0x55;
        edid[67] = 0x50;
        edid[68] = (0x2 << 4) | 0x1;
        assert_eq!(parse_edid_size_mm(&edid), Some((597.0, 336.0)));

        assert_eq!(parse_edid_size_mm(&[0u8; 128]), None);
        assert_eq!(parse_edid_size_mm(&edid[..64]), None);
        assert_eq!(
            parse_display_interface_id(r"\\?\DISPLAY#DELA15B#5&1234&0&UID4356#{guid}"),
            Some(("DELA15B", "5&1234&0&UID4356"))
        );
    }
}
