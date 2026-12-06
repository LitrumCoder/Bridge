use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bridge_protocol::input::{HidUsage, LayoutTag, LockState, MouseButton};
use x11rb::CURRENT_TIME;
use x11rb::connection::Connection;
use x11rb::protocol::xproto::{
    BUTTON_PRESS_EVENT, BUTTON_RELEASE_EVENT, ConnectionExt as _, KEY_PRESS_EVENT,
    KEY_RELEASE_EVENT, MOTION_NOTIFY_EVENT,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;

use super::{X11Screens, connect};
use crate::keymap::hid_to_evdev;
use crate::{InputInjector, PlatformError, ScreenInfo};

const MAX_SCRATCH_KEYS: usize = 8;
const SCRATCH_COOLDOWN: Duration = Duration::from_millis(15);

/// Converts a Unicode character to its X11 keysym.
pub(crate) fn char_to_keysym(ch: char) -> u32 {
    match ch {
        '\n' | '\r' => 0xFF0D,
        '\t' => 0xFF09,
        c if ('\u{20}'..='\u{7E}').contains(&c) || ('\u{A0}'..='\u{FF}').contains(&c) => {
            u32::from(c)
        }
        c => 0x0100_0000 | (c as u32),
    }
}

#[derive(Clone, Copy)]
struct ScratchSlot {
    keycode: u8,
    keysym: u32,
    used_at: Instant,
}

#[derive(Default)]
struct ScratchKeys {
    probed: bool,
    slots: Vec<ScratchSlot>,
}

impl ScratchKeys {
    fn ensure_probed(&mut self, conn: &RustConnection) -> Result<(), PlatformError> {
        if self.probed {
            return Ok(());
        }
        let setup = conn.setup();
        let min_kc = setup.min_keycode;
        let max_kc = setup.max_keycode;
        let count = max_kc.saturating_sub(min_kc).saturating_add(1);
        let reply = conn
            .get_keyboard_mapping(min_kc, count)
            .map_err(os)?
            .reply()
            .map_err(os)?;
        let syms_per_kc = usize::from(reply.keysyms_per_keycode);
        self.probed = true;
        if syms_per_kc == 0 {
            return Ok(());
        }
        let stale = Instant::now() - Duration::from_secs(1);
        for kc in (min_kc..=max_kc).rev() {
            let idx = usize::from(kc - min_kc) * syms_per_kc;
            let Some(row) = reply.keysyms.get(idx..idx + syms_per_kc) else {
                continue;
            };
            if row.iter().all(|&s| s == 0) {
                self.slots.push(ScratchSlot {
                    keycode: kc,
                    keysym: 0,
                    used_at: stale,
                });
                if self.slots.len() >= MAX_SCRATCH_KEYS {
                    break;
                }
            }
        }
        Ok(())
    }
}

pub struct X11Injector {
    conn: Arc<RustConnection>,
    root: u32,
    screens: Arc<X11Screens>,
    /// Hi-res wheel remainder per axis: X11 scrolls in whole notches (120 units).
    wheel: Mutex<(i32, i32)>,
    scratch: Mutex<ScratchKeys>,
}

fn os(e: impl std::fmt::Display) -> PlatformError {
    PlatformError::Os(e.to_string())
}

impl X11Injector {
    pub fn new(screens: Arc<X11Screens>) -> Result<Self, PlatformError> {
        let (conn, root) = connect()?;
        Ok(Self {
            conn,
            root,
            screens,
            wheel: Mutex::new((0, 0)),
            scratch: Mutex::new(ScratchKeys::default()),
        })
    }

    fn fake(&self, kind: u8, detail: u8, x: i16, y: i16) -> Result<(), PlatformError> {
        self.conn
            .xtest_fake_input(kind, detail, CURRENT_TIME, self.root, x, y, 0)
            .map_err(os)?;
        Ok(())
    }

    fn flush(&self) -> Result<(), PlatformError> {
        self.conn.flush().map_err(os)
    }

    fn click(&self, button: u8) -> Result<(), PlatformError> {
        self.fake(BUTTON_PRESS_EVENT, button, 0, 0)?;
        self.fake(BUTTON_RELEASE_EVENT, button, 0, 0)
    }
}

impl InputInjector for X11Injector {
    fn move_abs(&self, screen: u32, x: i32, y: i32) -> Result<(), PlatformError> {
        let screens = self.screens.screens();
        let s = screens
            .iter()
            .find(|s| s.id == screen)
            .ok_or_else(|| os(format!("no screen {screen}")))?;
        let vx = s.origin_x + x.clamp(0, s.px_w as i32 - 1);
        let vy = s.origin_y + y.clamp(0, s.px_h as i32 - 1);
        // detail 0: absolute coordinates on `root`.
        self.fake(MOTION_NOTIFY_EVENT, 0, vx as i16, vy as i16)?;
        self.flush()
    }

    fn move_rel(&self, dx: i32, dy: i32) -> Result<(), PlatformError> {
        self.fake(MOTION_NOTIFY_EVENT, 1, dx as i16, dy as i16)?;
        self.flush()
    }

    fn key(&self, usage: HidUsage, down: bool) -> Result<(), PlatformError> {
        let evdev = hid_to_evdev(usage).ok_or_else(|| {
            PlatformError::Unsupported(format!("key {:#04x} has no evdev code", usage.0))
        })?;
        let keycode = u8::try_from(evdev + 8).map_err(os)?;
        self.fake(
            if down {
                KEY_PRESS_EVENT
            } else {
                KEY_RELEASE_EVENT
            },
            keycode,
            0,
            0,
        )?;
        self.flush()
    }

    fn button(&self, button: MouseButton, down: bool) -> Result<(), PlatformError> {
        let detail = match button {
            MouseButton::Left => 1,
            MouseButton::Middle => 2,
            MouseButton::Right => 3,
            MouseButton::Back => 8,
            MouseButton::Forward => 9,
        };
        self.fake(
            if down {
                BUTTON_PRESS_EVENT
            } else {
                BUTTON_RELEASE_EVENT
            },
            detail,
            0,
            0,
        )?;
        self.flush()
    }

    fn wheel(&self, dx: i32, dy: i32) -> Result<(), PlatformError> {
        let (mut rx, mut ry) = *self.wheel.lock().unwrap_or_else(|p| p.into_inner());
        rx += dx;
        ry += dy;
        while ry >= 120 {
            self.click(4)?;
            ry -= 120;
        }
        while ry <= -120 {
            self.click(5)?;
            ry += 120;
        }
        while rx >= 120 {
            self.click(7)?;
            rx -= 120;
        }
        while rx <= -120 {
            self.click(6)?;
            rx += 120;
        }
        *self.wheel.lock().unwrap_or_else(|p| p.into_inner()) = (rx, ry);
        self.flush()
    }

    fn text(&self, text: &str) -> Result<(), PlatformError> {
        for ch in text.chars() {
            match ch {
                '\n' | '\r' => {
                    self.key(HidUsage::ENTER, true)?;
                    self.key(HidUsage::ENTER, false)?;
                }
                '\t' => {
                    self.key(HidUsage::TAB, true)?;
                    self.key(HidUsage::TAB, false)?;
                }
                c => self.type_keysym(char_to_keysym(c))?,
            }
        }
        Ok(())
    }

    fn set_layout(&self, tag: &LayoutTag) -> Result<(), PlatformError> {
        // TODO(M4b+): switch the XKB group that matches `tag.lang`.
        Err(PlatformError::Unsupported(format!(
            "layout switching on X11 ({})",
            tag.lang
        )))
    }

    fn set_locks(&self, locks: LockState) -> Result<(), PlatformError> {
        let current = self.screens.locks();
        for (want, have, key) in [
            (locks.caps, current.caps, HidUsage::CAPS_LOCK),
            (locks.num, current.num, HidUsage::NUM_LOCK),
        ] {
            if want != have {
                self.key(key, true)?;
                self.key(key, false)?;
            }
        }
        Ok(())
    }
}

impl X11Injector {
    fn type_keysym(&self, keysym: u32) -> Result<(), PlatformError> {
        let mut scratch = self.scratch.lock().unwrap_or_else(|p| p.into_inner());
        scratch.ensure_probed(&self.conn)?;
        if !scratch.slots.is_empty() {
            let (idx, needs_remap, wait_for) =
                if let Some(i) = scratch.slots.iter().position(|s| s.keysym == keysym) {
                    (i, false, Duration::ZERO)
                } else {
                    let i = scratch
                        .slots
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, s)| s.used_at)
                        .map_or(0, |(i, _)| i);
                    let elapsed = scratch.slots[i].used_at.elapsed();
                    let wait = SCRATCH_COOLDOWN.saturating_sub(elapsed);
                    (i, true, wait)
                };
            if !wait_for.is_zero() {
                std::thread::sleep(wait_for);
            }
            let kc = scratch.slots[idx].keycode;
            if needs_remap {
                self.conn
                    .change_keyboard_mapping(1, kc, 1, &[keysym])
                    .map_err(os)?;
                // Wait for the X server to publish MappingNotify before injecting KeyPress.
                let _ = self
                    .conn
                    .get_input_focus()
                    .map_err(os)?
                    .reply()
                    .map_err(os)?;
                scratch.slots[idx].keysym = keysym;
            }
            scratch.slots[idx].used_at = Instant::now();
            drop(scratch);
            self.fake(KEY_PRESS_EVENT, kc, 0, 0)?;
            self.fake(KEY_RELEASE_EVENT, kc, 0, 0)?;
            return self.flush();
        }
        drop(scratch);
        self.type_existing_keysym(keysym)
    }

    fn type_existing_keysym(&self, keysym: u32) -> Result<(), PlatformError> {
        let setup = self.conn.setup();
        let min_kc = setup.min_keycode;
        let count = setup.max_keycode.saturating_sub(min_kc).saturating_add(1);
        let reply = self
            .conn
            .get_keyboard_mapping(min_kc, count)
            .map_err(os)?
            .reply()
            .map_err(os)?;
        let syms_per_kc = usize::from(reply.keysyms_per_keycode);
        if syms_per_kc == 0 {
            return Err(PlatformError::Unsupported(
                "X11 keyboard mapping is empty".into(),
            ));
        }
        for i in 0..usize::from(count) {
            let row = &reply.keysyms[i * syms_per_kc..(i + 1) * syms_per_kc];
            if row.first() == Some(&keysym) {
                let kc = min_kc + i as u8;
                self.fake(KEY_PRESS_EVENT, kc, 0, 0)?;
                self.fake(KEY_RELEASE_EVENT, kc, 0, 0)?;
                return self.flush();
            }
            if row.get(1) == Some(&keysym) {
                let kc = min_kc + i as u8;
                self.key(HidUsage::LEFT_SHIFT, true)?;
                self.fake(KEY_PRESS_EVENT, kc, 0, 0)?;
                self.fake(KEY_RELEASE_EVENT, kc, 0, 0)?;
                return self.key(HidUsage::LEFT_SHIFT, false);
            }
        }
        Err(PlatformError::Unsupported(format!(
            "no free X11 keycodes and keysym {keysym:#x} is not mapped"
        )))
    }
}

impl Drop for X11Injector {
    fn drop(&mut self) {
        let scratch = self.scratch.lock().unwrap_or_else(|p| p.into_inner());
        let mut changed = false;
        for slot in &scratch.slots {
            if slot.keysym != 0
                && self
                    .conn
                    .change_keyboard_mapping(1, slot.keycode, 1, &[0])
                    .is_ok()
            {
                changed = true;
            }
        }
        if changed {
            let _ = self.conn.flush();
            if let Ok(c) = self.conn.get_input_focus() {
                let _ = c.reply();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chars_map_to_x11_keysyms() {
        assert_eq!(char_to_keysym('a'), 0x61);
        assert_eq!(char_to_keysym('~'), 0x7E);
        assert_eq!(char_to_keysym('\u{00E9}'), 0x00E9);
        assert_eq!(char_to_keysym('п'), 0x0100_043F);
        assert_eq!(char_to_keysym('😀'), 0x0101_F600);
        assert_eq!(char_to_keysym('\n'), 0xFF0D);
        assert_eq!(char_to_keysym('\t'), 0xFF09);
    }
}
