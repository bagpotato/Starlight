//! GDK key values -> Win32 virtual-key codes, so the platform-neutral shortcut
//! logic of [`crate::keys`] (written against VK codes) works unchanged on Linux.
//!
//! The caller passes the *unshifted* keyval of the physical key (level 0), so
//! `Ctrl+Shift+1` is `'1'` and not `'!'`.

/// X11/GDK keysyms used here (see `gdk/gdkkeysyms.h`).
mod sym {
    pub const ESCAPE: u32 = 0xff1b;
    pub const F1: u32 = 0xffbe;
    pub const F24: u32 = 0xffd5;
    pub const KP_0: u32 = 0xffb0;
    pub const KP_9: u32 = 0xffb9;
    pub const KP_ADD: u32 = 0xffab;
    pub const KP_SUBTRACT: u32 = 0xffad;
    pub const PLUS: u32 = 0x2b;
    pub const EQUAL: u32 = 0x3d;
    pub const MINUS: u32 = 0x2d;
}

const VK_ESCAPE: u32 = 0x1B;
const VK_F1: u32 = 0x70;
const VK_NUMPAD0: u32 = 0x60;
const VK_ADD: u32 = 0x6B;
const VK_SUBTRACT: u32 = 0x6D;
const VK_OEM_PLUS: u32 = 0xBB;
const VK_OEM_MINUS: u32 = 0xBD;

/// VK code of a GDK keyval, for the keys shortcuts can use (letters, digits,
/// F1..F24, plus/minus, numpad digits/plus/minus, Esc). `None` for anything else.
pub fn vk_from_keyval(keyval: u32) -> Option<u32> {
    Some(match keyval {
        k @ 0x61..=0x7a => k - 0x20, // a..z -> 'A'..'Z'
        k @ (0x41..=0x5a | 0x30..=0x39) => k,
        sym::ESCAPE => VK_ESCAPE,
        k @ sym::F1..=sym::F24 => VK_F1 + (k - sym::F1),
        k @ sym::KP_0..=sym::KP_9 => VK_NUMPAD0 + (k - sym::KP_0),
        sym::KP_ADD => VK_ADD,
        sym::KP_SUBTRACT => VK_SUBTRACT,
        sym::PLUS | sym::EQUAL => VK_OEM_PLUS,
        sym::MINUS => VK_OEM_MINUS,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::{Mods, reserved_combo};

    #[test]
    fn mapping() {
        assert_eq!(vk_from_keyval(u32::from(b'k')), Some(u32::from(b'K')));
        assert_eq!(vk_from_keyval(u32::from(b'K')), Some(u32::from(b'K')));
        assert_eq!(vk_from_keyval(u32::from(b'7')), Some(u32::from(b'7')));
        assert_eq!(vk_from_keyval(sym::ESCAPE), Some(VK_ESCAPE));
        assert_eq!(vk_from_keyval(sym::F1 + 4), Some(VK_F1 + 4));
        assert_eq!(vk_from_keyval(sym::KP_0 + 3), Some(VK_NUMPAD0 + 3));
        assert_eq!(vk_from_keyval(sym::EQUAL), Some(VK_OEM_PLUS));
        assert_eq!(vk_from_keyval(0xff0d), None); // Return
        assert_eq!(vk_from_keyval(0x20), None); // space
    }

    #[test]
    fn shortcuts_work_through_the_mapping() {
        let ctrl = Mods { ctrl: true, ..Default::default() };
        let vk = |k: u32| vk_from_keyval(k).unwrap();
        assert_eq!(reserved_combo(vk(u32::from(b't')), ctrl, false, &[]).as_deref(), Some("Ctrl+T"));
        assert_eq!(reserved_combo(vk(sym::KP_0 + 2), ctrl, false, &[]).as_deref(), Some("Ctrl+2"));
        assert_eq!(reserved_combo(vk(sym::ESCAPE), Mods::default(), true, &[]).as_deref(), Some("Esc"));
        assert_eq!(reserved_combo(vk(sym::ESCAPE), Mods::default(), false, &[]), None);
    }
}
