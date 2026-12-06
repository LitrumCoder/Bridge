//! macOS keyboard layout discovery/switching (Carbon Text Input Sources) and
//! hardware Caps Lock control via IOKit HID.

use std::ffi::c_void;
use std::ptr::NonNull;

use bridge_protocol::BoundedString;
use bridge_protocol::input::LayoutTag;
use objc2_core_foundation::{
    CFArray, CFBoolean, CFDictionary, CFIndex, CFRetained, CFString, CFType,
};

use super::main_thread::{app_loop_active, run_sync_on_main};
use crate::PlatformError;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    static kTISPropertyInputSourceCategory: Option<&'static CFString>;
    static kTISCategoryKeyboardInputSource: Option<&'static CFString>;
    static kTISPropertyInputSourceIsSelectCapable: Option<&'static CFString>;
    static kTISPropertyInputSourceIsEnabled: Option<&'static CFString>;
    static kTISPropertyInputSourceID: Option<&'static CFString>;
    static kTISPropertyInputSourceLanguages: Option<&'static CFString>;

    fn TISCopyCurrentKeyboardInputSource() -> *mut c_void;
    fn TISGetInputSourceProperty(source: *const c_void, property_key: &CFString) -> *const c_void;
    fn TISCreateInputSourceList(
        properties: Option<&CFDictionary>,
        include_all_installed: u8,
    ) -> *mut CFArray;
    fn TISSelectInputSource(source: *const c_void) -> i32;
}

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    fn IOServiceMatching(name: *const libc::c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(main_port: u32, matching: *mut c_void) -> u32;
    fn IOServiceOpen(service: u32, owning_task: u32, connect_type: u32, connect: *mut u32) -> i32;
    fn IOServiceClose(connect: u32) -> i32;
    fn IOObjectRelease(object: u32) -> i32;
    fn IOHIDSetModifierLockState(handle: u32, selector: i32, state: bool) -> i32;
}

const IO_HID_PARAM_CONNECT_TYPE: u32 = 1;
const IO_HID_CAPS_LOCK_STATE: i32 = 1;

unsafe fn property_string(source: *const c_void, key: Option<&CFString>) -> Option<String> {
    let key = key?;
    // SAFETY: caller guarantees `source` is a valid `TISInputSourceRef`.
    let raw = unsafe { TISGetInputSourceProperty(source, key) };
    let ptr = NonNull::new(raw.cast_mut())?;
    // SAFETY: Carbon documents `kTISPropertyInputSourceID` as `CFStringRef`.
    let cf: &CFString = unsafe { ptr.cast::<CFString>().as_ref() };
    Some(cf.to_string())
}

unsafe fn property_first_lang(source: *const c_void) -> Option<String> {
    // SAFETY: `kTISPropertyInputSourceLanguages` is a `CFArrayRef` of `CFStringRef`.
    let key = unsafe { kTISPropertyInputSourceLanguages }?;
    // SAFETY: caller guarantees `source` is a valid `TISInputSourceRef`.
    let raw = unsafe { TISGetInputSourceProperty(source, key) };
    let ptr = NonNull::new(raw.cast_mut())?;
    // SAFETY: documented return type for `kTISPropertyInputSourceLanguages`.
    let arr: &CFArray = unsafe { ptr.cast::<CFArray>().as_ref() };
    if arr.count() <= 0 {
        return None;
    }
    // SAFETY: index 0 is within bounds (`count > 0`).
    let first = unsafe { arr.value_at_index(0) };
    let first_ptr = NonNull::new(first.cast_mut())?;
    // SAFETY: array elements are `CFStringRef`.
    let s: &CFString = unsafe { first_ptr.cast::<CFString>().as_ref() };
    Some(s.to_string())
}

unsafe fn source_tag(source: *const c_void) -> Option<LayoutTag> {
    // SAFETY: caller guarantees `source` is a valid `TISInputSourceRef`.
    let id = unsafe { property_string(source, kTISPropertyInputSourceID) }?;
    // SAFETY: caller guarantees `source` is a valid `TISInputSourceRef`.
    let lang = unsafe { property_first_lang(source) }.unwrap_or_default();
    Some(LayoutTag {
        lang: BoundedString::truncating(&lang),
        id: BoundedString::truncating(&id),
    })
}

fn current_layout_raw() -> Option<LayoutTag> {
    // SAFETY: Carbon `TISCopyCurrentKeyboardInputSource` has no preconditions; returns owned CFTypeRef.
    let ptr = unsafe { TISCopyCurrentKeyboardInputSource() };
    let nn = NonNull::new(ptr.cast::<CFType>())?;
    // SAFETY: Create/Copy rule transfers ownership of one retain count.
    let owned = unsafe { CFRetained::from_raw(nn) };
    // SAFETY: `owned` is a valid retained `TISInputSourceRef`.
    unsafe { source_tag(CFRetained::as_ptr(&owned).as_ptr().cast()) }
}

pub(crate) fn current_layout() -> Option<LayoutTag> {
    if app_loop_active() {
        run_sync_on_main(|_| current_layout_raw()).ok().flatten()
    } else {
        current_layout_raw()
    }
}

fn select_layout_raw(tag: &LayoutTag) -> Result<(), PlatformError> {
    // SAFETY: static Carbon key constants are initialized by HIToolbox.
    let (Some(cat_key), Some(cat_val), Some(sel_key), Some(en_key)) = (unsafe {
        (
            kTISPropertyInputSourceCategory,
            kTISCategoryKeyboardInputSource,
            kTISPropertyInputSourceIsSelectCapable,
            kTISPropertyInputSourceIsEnabled,
        )
    }) else {
        return Err(PlatformError::Os(
            "Carbon Text Input Source property keys unavailable".into(),
        ));
    };

    let bool_true = CFBoolean::new(true);
    let keys: [&CFType; 3] = [
        unsafe { NonNull::from(cat_key).cast::<CFType>().as_ref() },
        unsafe { NonNull::from(sel_key).cast::<CFType>().as_ref() },
        unsafe { NonNull::from(en_key).cast::<CFType>().as_ref() },
    ];
    let vals: [&CFType; 3] = [
        unsafe { NonNull::from(cat_val).cast::<CFType>().as_ref() },
        unsafe { NonNull::from(bool_true).cast::<CFType>().as_ref() },
        unsafe { NonNull::from(bool_true).cast::<CFType>().as_ref() },
    ];
    let filter = CFDictionary::<CFType, CFType>::from_slices(&keys, &vals);

    // SAFETY: `filter` is a valid `CFDictionary`; returned `CFArray` is owned by caller.
    let list_ptr = unsafe { TISCreateInputSourceList(Some(filter.as_ref()), 0) };
    let Some(list_nn) = NonNull::new(list_ptr) else {
        return Err(PlatformError::Os(
            "TISCreateInputSourceList returned null".into(),
        ));
    };
    // SAFETY: `TISCreateInputSourceList` follows Create rule.
    let list = unsafe { CFRetained::from_raw(list_nn) };

    let count: CFIndex = list.count();
    let want_id = tag.id.as_str();
    let want_lang = tag.lang.as_str();
    let mut lang_match: Option<*const c_void> = None;

    for i in 0..count {
        // SAFETY: `i` is within `0..count`.
        let src = unsafe { list.value_at_index(i) };
        if src.is_null() {
            continue;
        }
        // SAFETY: elements in `TISCreateInputSourceList` are valid `TISInputSourceRef`s while `list` lives.
        let Some(cand) = (unsafe { source_tag(src) }) else {
            continue;
        };
        if !want_id.is_empty() && cand.id.as_str() == want_id {
            let status = unsafe { TISSelectInputSource(src) };
            return if status == 0 {
                Ok(())
            } else {
                Err(PlatformError::Os(format!(
                    "TISSelectInputSource({want_id}) failed with OSStatus {status}"
                )))
            };
        }
        if lang_match.is_none() && lang_matches(want_lang, cand.lang.as_str()) {
            lang_match = Some(src);
        }
    }

    if let Some(src) = lang_match {
        // SAFETY: `src` points inside `list`, which stays alive for this call.
        let status = unsafe { TISSelectInputSource(src) };
        return if status == 0 {
            Ok(())
        } else {
            Err(PlatformError::Os(format!(
                "TISSelectInputSource({want_lang}) failed with OSStatus {status}"
            )))
        };
    }

    Err(PlatformError::Unsupported(format!(
        "keyboard layout {} ({}) is not installed on macOS",
        tag.id, tag.lang
    )))
}

pub(crate) fn select_layout(tag: &LayoutTag) -> Result<(), PlatformError> {
    if app_loop_active() {
        let owned = tag.clone();
        run_sync_on_main(move |_| select_layout_raw(&owned))?
    } else {
        select_layout_raw(tag)
    }
}

/// Matches BCP-47 tags case-insensitively (`"en-US"` matches `"en"`, `"en-GB"`, `"en"`).
pub(crate) fn lang_matches(want: &str, candidate: &str) -> bool {
    let norm = |s: &str| {
        s.trim()
            .split(['-', '_'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    let w = norm(want);
    let c = norm(candidate);
    !w.is_empty() && w == c
}

/// Sets Caps Lock directly through the `IOHIDSystem` user client (`IOHIDSetModifierLockState`).
pub(crate) fn set_caps_lock(on: bool) -> Result<(), PlatformError> {
    // SAFETY: C string literal is NUL-terminated; `IOServiceGetMatchingService` consumes `matching`.
    let service = unsafe {
        let matching = IOServiceMatching(c"IOHIDSystem".as_ptr());
        if matching.is_null() {
            return Err(PlatformError::Os(
                "IOServiceMatching(IOHIDSystem) failed".into(),
            ));
        }
        IOServiceGetMatchingService(0, matching)
    };
    if service == 0 {
        return Err(PlatformError::Os("IOHIDSystem service not found".into()));
    }

    struct IoObject(u32);
    impl Drop for IoObject {
        fn drop(&mut self) {
            if self.0 != 0 {
                // SAFETY: `self.0` is an owned Mach port from IOKit.
                unsafe { IOObjectRelease(self.0) };
            }
        }
    }
    let _service_guard = IoObject(service);

    let mut connect: u32 = 0;
    // SAFETY: `service` is valid and `connect` is initialized by `IOServiceOpen`.
    #[allow(deprecated)]
    let open_kr = unsafe {
        IOServiceOpen(
            service,
            libc::mach_task_self(),
            IO_HID_PARAM_CONNECT_TYPE,
            &mut connect,
        )
    };
    if open_kr != 0 || connect == 0 {
        return Err(PlatformError::Os(format!(
            "IOServiceOpen(IOHIDSystem) failed: {open_kr:#x}"
        )));
    }
    struct IoConnect(u32);
    impl Drop for IoConnect {
        fn drop(&mut self) {
            if self.0 != 0 {
                // SAFETY: `self.0` was opened by `IOServiceOpen`.
                unsafe { IOServiceClose(self.0) };
            }
        }
    }
    let _connect_guard = IoConnect(connect);

    // SAFETY: `connect` is an active IOHIDSystem user client.
    let kr = unsafe { IOHIDSetModifierLockState(connect, IO_HID_CAPS_LOCK_STATE, on) };
    if kr == 0 {
        Ok(())
    } else {
        Err(PlatformError::Os(format!(
            "IOHIDSetModifierLockState failed: {kr:#x}"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::lang_matches;

    #[test]
    fn bcp47_primary_language_matches_across_platforms() {
        assert!(lang_matches("en-US", "en"));
        assert!(lang_matches("RU_ru", "ru"));
        assert!(lang_matches("uk-UA", "uk-UA"));
        assert!(!lang_matches("en-US", "de-DE"));
        assert!(!lang_matches("", "en"));
    }
}
