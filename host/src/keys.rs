use crate::data::nullable;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct Key {
    #[serde(deserialize_with = "nullable")]
    pub modifiers: u32,
    #[serde(deserialize_with = "nullable")]
    pub key: u32,
}

// VirtualKeyModifiers persisted by the original application (Ctrl=1, Alt=2).
const KEYS: &[(u32, &str)] = &[
    (8, "Backspace"),
    (9, "Tab"),
    (12, "Clear"),
    (13, "Enter"),
    (19, "Pause"),
    (20, "Caps Lock"),
    (21, "Hangul"),
    (25, "Hanja"),
    (27, "Esc"),
    (32, "Space"),
    (33, "Page Up"),
    (34, "Page Down"),
    (35, "End"),
    (36, "Home"),
    (37, "Left Arrow"),
    (38, "Up Arrow"),
    (39, "Right Arrow"),
    (40, "Down Arrow"),
    (41, "Select"),
    (42, "Print"),
    (43, "Execute"),
    (44, "Print Screen"),
    (45, "Insert"),
    (46, "Delete"),
    (47, "Help"),
    (93, "Application"),
    (95, "Sleep"),
    (106, "Multiply"),
    (107, "Add"),
    (108, "Separator"),
    (109, "Subtract"),
    (110, "Decimal"),
    (111, "Divide"),
    (144, "NumberKeyLock"),
    (145, "Scroll Lock"),
    (166, "GoBack"),
    (167, "GoForward"),
    (168, "Refresh"),
    (169, "Stop"),
    (170, "Search"),
    (171, "Favorites"),
    (172, "GoHome"),
    (173, "VolumeMute"),
    (174, "VolumeDown"),
    (175, "VolumeUp"),
    (176, "MediaNextTrack"),
    (177, "MediaPreviousTrack"),
    (178, "MediaStop"),
    (179, "MediaPlayPause"),
    (186, ";"),
    (187, "="),
    (188, ","),
    (189, "-"),
    (190, "."),
    (191, "/"),
    (192, "`"),
    (219, "["),
    (220, "\\"),
    (221, "]"),
    (222, "'"),
];
impl Key {
    pub fn assigned(self) -> bool {
        self.key != 0 && self.modifiers != 0
    }
    pub fn allowed(self) -> bool {
        if !(1..=15).contains(&self.modifiers)
            || !(8..=254).contains(&self.key)
            || matches!(self.key,16..=18|91|92|160..=165)
        {
            return false;
        }
        match self.modifiers {
            1 => !b"CVXZYASOPNFH".contains(&(self.key as u8)),
            8 => self.key != 9 && !b"LRDEIX".contains(&(self.key as u8)),
            2 => !matches!(self.key, 9 | 115),
            _ => true,
        }
    }
    pub fn native_mods(self) -> u32 {
        (self.modifiers & 12) | ((self.modifiers & 1) << 1) | ((self.modifiers & 2) >> 1) | 0x4000
    }
    pub fn id(self) -> i32 {
        ((self.modifiers << 8) | self.key) as i32
    }
    fn key_text(self) -> String {
        match self.key {
            0 => String::new(),
            48..=57 | 65..=90 => (self.key as u8 as char).to_string(),
            96..=105 => format!("Numpad {}", self.key - 96),
            112..=135 => format!("F{}", self.key - 111),
            n => KEYS
                .iter()
                .find(|k| k.0 == n)
                .map(|k| k.1)
                .map(str::to_owned)
                .unwrap_or_else(|| format!("VirtualKey {n}")),
        }
    }
    fn mods(self) -> String {
        ["Ctrl", "Alt", "Shift", "Win"]
            .into_iter()
            .enumerate()
            .filter(|(i, _)| self.modifiers & (1 << i) != 0)
            .map(|(_, s)| s)
            .collect::<Vec<_>>()
            .join(" + ")
    }
    pub fn display(self) -> String {
        if !self.assigned() {
            return String::new();
        }
        format!("{} + {}", self.mods(), self.key_text())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_keeps_desktop_names() {
        for (key, label) in [
            (37, "Left Arrow"),
            (49, "1"),
            (112, "F1"),
            (99, "Numpad 3"),
            (192, "`"),
            (220, "\\"),
            (191, "/"),
            (189, "-"),
            (187, "="),
            (33, "Page Up"),
        ] {
            assert_eq!(
                Key { modifiers: 1, key }.display(),
                format!("Ctrl + {label}")
            );
        }
        assert_eq!(
            Key {
                modifiers: 14,
                key: 49
            }
            .display(),
            "Alt + Shift + Win + 1"
        );
    }
    #[test]
    fn reserved() {
        for (modifiers, key) in [(1, 67), (8, 68), (8, 76), (2, 115), (2, 9)] {
            assert!(!Key { modifiers, key }.allowed())
        }
    }
    #[test]
    fn win_combinations_preserve_modifiers_for_registration() {
        for (modifiers, flags) in [(8, 0x4008), (12, 0x400c), (9, 0x400a)] {
            let key = Key {
                modifiers,
                key: 117,
            };
            assert!(key.allowed());
            assert_eq!(key.native_mods(), flags);
        }
    }

    #[test]
    fn unique_ids() {
        let mut seen = std::collections::HashSet::new();
        for modifiers in 1..=15 {
            for key in 8..=254 {
                assert!(seen.insert(Key { modifiers, key }.id()))
            }
        }
    }
}
