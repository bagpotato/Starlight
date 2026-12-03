//! Reserved shortcuts captured by the host (contract §3 `shell.keys`).
//!
//! Built in: `Ctrl+K`, `Ctrl+E`, `Ctrl+T`, `Ctrl+W`, `Ctrl+1..9`, and `Esc` only in
//! focus mode. The UI may add its own (remapped) shortcuts with
//! `shell.setReservedKeys` (see [`parse_combo`]).

/// Modifier state at the time of a key press.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Mods {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

/// A key + modifiers registered by the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Combo {
    pub vk: u32,
    pub mods: Mods,
}

const VK_ESCAPE: u32 = 0x1B;
const VK_F1: u32 = 0x70;
const VK_OEM_PLUS: u32 = 0xBB;
const VK_OEM_MINUS: u32 = 0xBD;
const VK_ADD: u32 = 0x6B;
const VK_SUBTRACT: u32 = 0x6D;
const VK_NUMPAD0: u32 = 0x60;

/// Numpad keys count as their main-keyboard twins (`Ctrl+Numpad+` = `Ctrl+Plus`).
fn canonical_vk(vk: u32) -> u32 {
    match vk {
        VK_ADD => VK_OEM_PLUS,
        VK_SUBTRACT => VK_OEM_MINUS,
        n if (VK_NUMPAD0..VK_NUMPAD0 + 10).contains(&n) => u32::from(b'0') + (n - VK_NUMPAD0),
        n => n,
    }
}

/// Maximum number of UI-registered combos.
pub const MAX_CUSTOM_COMBOS: usize = 32;

/// Returns the combo name if `vk` (+ modifiers) is reserved: a built-in one, or
/// one of `custom` (named canonically, `Ctrl+Shift+Alt+Key`).
pub fn reserved_combo(vk: u32, mods: Mods, focus_mode: bool, custom: &[Combo]) -> Option<String> {
    let vk = canonical_vk(vk);
    if vk == VK_ESCAPE && !mods.ctrl && !mods.alt && !mods.shift {
        return focus_mode.then(|| "Esc".to_owned());
    }
    if let Some(c) = custom.iter().find(|c| c.vk == vk && c.mods == mods) {
        return Some(combo_name(*c));
    }
    if !mods.ctrl || mods.alt || mods.shift {
        return None;
    }
    let c = char::from_u32(vk)?;
    match c {
        'K' | 'E' | 'T' | 'W' | '1'..='9' => Some(format!("Ctrl+{c}")),
        _ => None,
    }
}

/// Canonical name: modifiers in the order Ctrl, Shift, Alt, then the key.
pub fn combo_name(c: Combo) -> String {
    let mut s = String::new();
    for (on, name) in [(c.mods.ctrl, "Ctrl+"), (c.mods.shift, "Shift+"), (c.mods.alt, "Alt+")] {
        if on {
            s.push_str(name);
        }
    }
    if c.vk == VK_OEM_PLUS {
        s.push_str("Plus");
    } else if c.vk == VK_OEM_MINUS {
        s.push_str("Minus");
    } else if (VK_F1..VK_F1 + 24).contains(&c.vk) {
        s.push_str(&format!("F{}", c.vk - VK_F1 + 1));
    } else if let Some(ch) = char::from_u32(c.vk) {
        s.push(ch);
    }
    s
}

/// Parses `Ctrl+Shift+P`, `Alt+3`, `Ctrl+F5`, `F6` (case-insensitive). Letters,
/// digits and F1..F24 only; letters/digits need Ctrl or Alt (plain typing is never
/// stolen from pages). Combos the system or the host own (`Alt+F4`, `Alt+Tab`-like,
/// `Esc`) are rejected.
pub fn parse_combo(s: &str) -> Option<Combo> {
    let parts: Vec<&str> = s.split('+').map(str::trim).collect();
    let (key, mods_part) = parts.split_last()?;
    let mut mods = Mods::default();
    for m in mods_part {
        let flag = match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => &mut mods.ctrl,
            "shift" => &mut mods.shift,
            "alt" => &mut mods.alt,
            _ => return None,
        };
        if std::mem::replace(flag, true) {
            return None; // repeated modifier
        }
    }
    let k = key.to_ascii_uppercase();
    let vk = if matches!(k.as_str(), "PLUS" | "=" | "MINUS" | "-") {
        // Zoom keys (`Ctrl+Plus`, `Ctrl+Minus`) need a modifier like letters do.
        if !mods.ctrl && !mods.alt {
            return None;
        }
        if matches!(k.as_str(), "PLUS" | "=") { VK_OEM_PLUS } else { VK_OEM_MINUS }
    } else if k.len() == 1 && k.as_bytes()[0].is_ascii_alphanumeric() {
        if !mods.ctrl && !mods.alt {
            return None;
        }
        u32::from(k.as_bytes()[0])
    } else {
        let n = k.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n))?;
        VK_F1 + n - 1
    };
    // Alt+F4 closes the window; never let a page-facing shortcut swallow it.
    (!(vk == VK_F1 + 3 && mods.alt)).then_some(Combo { vk, mods })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: Mods = Mods { ctrl: true, shift: false, alt: false };

    #[test]
    fn combos() {
        assert_eq!(reserved_combo(b'K' as u32, CTRL, false, &[]).as_deref(), Some("Ctrl+K"));
        assert_eq!(reserved_combo(b'7' as u32, CTRL, false, &[]).as_deref(), Some("Ctrl+7"));
        assert_eq!(reserved_combo(b'0' as u32, CTRL, false, &[]), None);
        assert_eq!(reserved_combo(b'C' as u32, CTRL, false, &[]), None);
        assert_eq!(reserved_combo(b'K' as u32, Mods::default(), false, &[]), None);
        assert_eq!(reserved_combo(b'K' as u32, Mods { shift: true, ..CTRL }, false, &[]), None);
        assert_eq!(reserved_combo(VK_ESCAPE, Mods::default(), false, &[]), None);
        assert_eq!(reserved_combo(VK_ESCAPE, Mods::default(), true, &[]).as_deref(), Some("Esc"));
    }

    #[test]
    fn custom_combos() {
        let p = parse_combo("ctrl+shift+p").unwrap();
        assert_eq!(combo_name(p), "Ctrl+Shift+P");
        let f = parse_combo("F6").unwrap();
        assert_eq!(combo_name(f), "F6");
        assert_eq!(combo_name(parse_combo("Alt+Ctrl+3").unwrap()), "Ctrl+Alt+3");
        let custom = [p, f];
        let cs = Mods { ctrl: true, shift: true, alt: false };
        assert_eq!(reserved_combo(b'P' as u32, cs, false, &custom).as_deref(), Some("Ctrl+Shift+P"));
        assert_eq!(reserved_combo(0x75, Mods::default(), false, &custom).as_deref(), Some("F6"));
        assert_eq!(reserved_combo(b'P' as u32, CTRL, false, &custom), None);
        // Zoom keys: named Plus/Minus, numpad equivalents match.
        let plus = parse_combo("Ctrl+Plus").unwrap();
        let minus = parse_combo("ctrl+minus").unwrap();
        let zero = parse_combo("Ctrl+0").unwrap();
        assert_eq!(combo_name(plus), "Ctrl+Plus");
        assert_eq!(combo_name(minus), "Ctrl+Minus");
        assert_eq!(parse_combo("Ctrl+="), Some(plus));
        let zoom = [plus, minus, zero];
        assert_eq!(reserved_combo(VK_OEM_PLUS, CTRL, false, &zoom).as_deref(), Some("Ctrl+Plus"));
        assert_eq!(reserved_combo(VK_ADD, CTRL, false, &zoom).as_deref(), Some("Ctrl+Plus"));
        assert_eq!(reserved_combo(VK_SUBTRACT, CTRL, false, &zoom).as_deref(), Some("Ctrl+Minus"));
        assert_eq!(reserved_combo(VK_NUMPAD0, CTRL, false, &zoom).as_deref(), Some("Ctrl+0"));
        assert_eq!(reserved_combo(VK_OEM_PLUS, Mods::default(), false, &zoom), None, "plain + types");
        let find = [parse_combo("Ctrl+F").unwrap(), parse_combo("Ctrl+P").unwrap(), parse_combo("F12").unwrap()];
        assert_eq!(reserved_combo(b'F' as u32, CTRL, false, &find).as_deref(), Some("Ctrl+F"));
        assert_eq!(reserved_combo(0x7B, Mods::default(), false, &find).as_deref(), Some("F12"));
        for bad in ["Plus", "Minus", "Shift+Plus","P", "Shift+P", "Ctrl+", "", "Ctrl+Ctrl+P", "Win+P", "Ctrl+Esc", "Alt+F4", "F25", "Ctrl+PP", "Ctrl+ñ"] {
            assert_eq!(parse_combo(bad), None, "{bad:?}");
        }
    }
}
