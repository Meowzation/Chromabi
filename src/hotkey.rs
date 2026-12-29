//! The key that starts and stops a search.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: u8,
}

impl Default for Hotkey {
    fn default() -> Self {
        Self {
            ctrl: true,
            shift: true,
            alt: false,
            key: b'S',
        }
    }
}

const NAMED: [(u8, &str); 6] = [
    (0x2D, "Insert"),
    (0x2E, "Delete"),
    (0x24, "Home"),
    (0x23, "End"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
];

fn key_name(key: u8) -> Option<String> {
    match key {
        b'A'..=b'Z' | b'0'..=b'9' => Some((key as char).to_string()),
        0x60..=0x69 => Some(format!("Num{}", key - 0x60)),
        0x70..=0x7B => Some(format!("F{}", key - 0x6F)),
        _ => NAMED
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, n)| n.to_string()),
    }
}

pub fn keys() -> impl Iterator<Item = u8> {
    (0..=u8::MAX).filter(|k| key_name(*k).is_some())
}

impl Hotkey {
    pub fn parse(s: &str) -> Option<Self> {
        let mut hotkey = Self {
            ctrl: false,
            shift: false,
            alt: false,
            key: 0,
        };
        let mut parts: Vec<&str> = s.split('+').collect();
        let name = parts.pop()?;
        for part in parts {
            match part {
                "Ctrl" => hotkey.ctrl = true,
                "Shift" => hotkey.shift = true,
                "Alt" => hotkey.alt = true,
                _ => return None,
            }
        }
        hotkey.key = keys().find(|k| key_name(*k).as_deref() == Some(name))?;
        Some(hotkey)
    }

    pub fn is_typed(&self) -> bool {
        !self.ctrl && !self.alt && matches!(self.key, b'A'..=b'Z' | b'0'..=b'9' | 0x60..=0x69)
    }

    pub fn to_bits(self) -> u32 {
        self.key as u32
            | (self.ctrl as u32) << 8
            | (self.shift as u32) << 9
            | (self.alt as u32) << 10
    }

    pub fn from_bits(bits: u32) -> Self {
        Self {
            ctrl: bits & 1 << 8 != 0,
            shift: bits & 1 << 9 != 0,
            alt: bits & 1 << 10 != 0,
            key: bits as u8,
        }
    }
}

impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (on, name) in [
            (self.ctrl, "Ctrl+"),
            (self.shift, "Shift+"),
            (self.alt, "Alt+"),
        ] {
            if on {
                f.write_str(name)?;
            }
        }
        f.write_str(&key_name(self.key).unwrap_or_default())
    }
}

impl Serialize for Hotkey {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Hotkey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Ok(Self::parse(&s).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_survives_saving() {
        for key in keys() {
            for mods in 0..8 {
                let h = Hotkey {
                    ctrl: mods & 1 != 0,
                    shift: mods & 2 != 0,
                    alt: mods & 4 != 0,
                    key,
                };
                assert_eq!(Hotkey::parse(&h.to_string()), Some(h));
                assert_eq!(Hotkey::from_bits(h.to_bits()), h);
            }
        }
    }

    #[test]
    fn names_and_fallback() {
        assert_eq!(Hotkey::default().to_string(), "Ctrl+Shift+S");
        assert_eq!(Hotkey::parse("F8").unwrap().key, 0x77);
        for bad in ["", "Ctrl+", "Esc", "Hyper+S", "ctrl+s"] {
            assert_eq!(Hotkey::parse(bad), None, "{bad}");
        }
        let h: Hotkey = serde_json::from_str("\"nonsense\"").unwrap();
        assert_eq!(h, Hotkey::default());
    }

    #[test]
    fn only_plain_characters_are_typed() {
        for (s, typed) in [
            ("Q", true),
            ("Shift+Q", true),
            ("Ctrl+Q", false),
            ("F8", false),
        ] {
            assert_eq!(Hotkey::parse(s).unwrap().is_typed(), typed, "{s}");
        }
    }
}
