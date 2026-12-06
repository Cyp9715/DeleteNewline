use crate::data::nullable;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash, Debug)]
#[serde(rename_all = "PascalCase", default)]
pub struct Key {
    #[serde(deserialize_with = "nullable")]
    pub modifiers: u32,
    #[serde(deserialize_with = "nullable")]
    pub key: u32,
}

// VirtualKeyModifiers persisted by the original application (Ctrl=1, Alt=2).
const KEYS: &[(u32, &str, &str, &str)] = &[
    (8, "Backspace", "Backspace", "back"),
    (9, "Tab", "Tab", ""),
    (12, "Clear", "Clear", ""),
    (13, "Enter", "Enter", "return"),
    (19, "Pause", "Pause", ""),
    (20, "CapsLock", "Caps Lock", "capitallock"),
    (21, "Hangul", "Hangul", "kana"),
    (25, "Hanja", "Hanja", "kanji"),
    (27, "Escape", "Esc", "esc"),
    (32, "Space", "Space", "spacebar"),
    (33, "PageUp", "Page Up", "pgup"),
    (34, "PageDown", "Page Down", "pgdn"),
    (35, "End", "End", ""),
    (36, "Home", "Home", ""),
    (37, "LeftArrow", "Left Arrow", "left arrowleft"),
    (38, "UpArrow", "Up Arrow", "up arrowup"),
    (39, "RightArrow", "Right Arrow", "right arrowright"),
    (40, "DownArrow", "Down Arrow", "down arrowdown"),
    (41, "Select", "Select", ""),
    (42, "Print", "Print", ""),
    (43, "Execute", "Execute", ""),
    (44, "PrintScreen", "Print Screen", "snapshot prtsc prtscr"),
    (45, "Insert", "Insert", "ins"),
    (46, "Delete", "Delete", "del"),
    (47, "Help", "Help", ""),
    (93, "Application", "Application", "apps"),
    (95, "Sleep", "Sleep", ""),
    (106, "Multiply", "Multiply", "multiply *"),
    (107, "Add", "Add", ""),
    (108, "Separator", "Separator", ""),
    (109, "Subtract", "Subtract", ""),
    (110, "Decimal", "Decimal", ""),
    (111, "Divide", "Divide", ""),
    (144, "NumberKeyLock", "NumberKeyLock", "numlock"),
    (145, "ScrollLock", "Scroll Lock", "scroll"),
    (166, "GoBack", "GoBack", "browserback"),
    (167, "GoForward", "GoForward", "browserforward"),
    (168, "Refresh", "Refresh", ""),
    (169, "Stop", "Stop", ""),
    (170, "Search", "Search", ""),
    (171, "Favorites", "Favorites", ""),
    (172, "GoHome", "GoHome", ""),
    (173, "VolumeMute", "VolumeMute", ""),
    (174, "VolumeDown", "VolumeDown", ""),
    (175, "VolumeUp", "VolumeUp", ""),
    (176, "MediaNextTrack", "MediaNextTrack", ""),
    (177, "MediaPreviousTrack", "MediaPreviousTrack", ""),
    (178, "MediaStop", "MediaStop", ""),
    (179, "MediaPlayPause", "MediaPlayPause", ""),
    (186, "Semicolon", ";", "semi oem1 ; :"),
    (187, "Equals", "=", "equal plus oemplus = +"),
    (188, "Comma", ",", "oemcomma , <"),
    (189, "Minus", "-", "hyphen dash oemminus - _"),
    (190, "Period", ".", "dot oemperiod . >"),
    (191, "Slash", "/", "forwardslash oem2 / ?"),
    (192, "Backtick", "`", "grave graveaccent tilde oem3 ` ~"),
    (
        219,
        "LeftBracket",
        "[",
        "openbracket openingbracket lbracket oem4 [ {",
    ),
    (220, "Backslash", "\\", "oem5 \\ |"),
    (
        221,
        "RightBracket",
        "]",
        "closebracket closingbracket rbracket oem6 ] }",
    ),
    (
        222,
        "Quote",
        "'",
        "apostrophe singlequote doublequote oem7 ' \"",
    ),
];
fn key_code(value: &str) -> Result<u32> {
    let v = value.trim().split(" (").next().unwrap_or("").trim();
    let compact = if v == "-" || v == "_" {
        v.to_string()
    } else {
        v.replace([' ', '-', '_'], "").to_ascii_lowercase()
    };
    let s = compact.as_str();
    if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() {
        return Ok(s.as_bytes()[0].to_ascii_uppercase() as u32);
    }
    if s == "none" {
        return Ok(0);
    }
    if let Ok(code) = s.strip_prefix("virtualkey").unwrap_or(s).parse::<u32>() {
        return Ok(if code <= 9 { 48 + code } else { code });
    }
    for (prefix, base, min, max) in [
        ("f", 111, 1, 24),
        ("number", 48, 0, 9),
        ("numpad", 96, 0, 9),
        ("numberpad", 96, 0, 9),
    ] {
        if let Some(n) = s
            .strip_prefix(prefix)
            .and_then(|x| x.parse::<u32>().ok())
            .filter(|n| (min..=max).contains(n))
        {
            return Ok(base + n);
        }
    }
    KEYS.iter()
        .find(|(_, name, _, aliases)| {
            name.eq_ignore_ascii_case(s) || aliases.split_whitespace().any(|a| a == s)
        })
        .map(|k| k.0)
        .context("Unsupported shortcut key")
}
fn modifier(t: &str) -> Result<u32> {
    Ok(match t.trim().to_ascii_lowercase().as_str() {
        "" | "none" => 0,
        "ctrl" | "control" => 1,
        "alt" | "menu" => 2,
        "shift" => 4,
        "windows" | "win" | "meta" => 8,
        _ => bail!("Unknown modifier {t}"),
    })
}
fn modifiers(v: &Value) -> Result<u32> {
    match v {
        Value::Null => Ok(0),
        Value::Number(n) => Ok(n.as_u64().context("Invalid modifiers")?.try_into()?),
        Value::String(s) => s
            .split(['+', ',', '|', ' '])
            .try_fold(0, |a, t| Ok(a | modifier(t)?)),
        Value::Array(a) => a.iter().try_fold(0, |n, v| Ok(n | modifiers(v)?)),
        _ => bail!("Invalid modifiers"),
    }
}
impl Key {
    pub fn parse(v: &Value) -> Result<Self> {
        if let Some(s) = v.as_str() {
            let s = s.trim();
            ensure!(!s.is_empty(), "Missing shortcut");
            let (mods, key) = if let Some(m) = s.strip_suffix("++") {
                (m, "+")
            } else if let Some(m) = s.strip_suffix("+|") {
                (m, "|")
            } else if let Some(pair) = s.rsplit_once(['+', '|']) {
                pair
            } else if let Some(pair) = s.rsplit_once(',') {
                pair
            } else {
                s.rsplit_once(' ').unwrap_or(("", s))
            };
            return Ok(Self {
                modifiers: modifiers(&Value::String(mods.into()))?,
                key: key_code(key)?,
            });
        }
        let k = v.get("key").context("hotkey.key is required")?;
        let code = if let Some(s) = k.as_str() {
            key_code(s)?
        } else {
            let n = u32::try_from(k.as_u64().context("Invalid key")?)?;
            if n <= 9 { 48 + n } else { n }
        };
        Ok(Self {
            modifiers: modifiers(&v["modifiers"])?,
            key: code,
        })
    }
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
    fn key_text(self, display: bool) -> String {
        match self.key {
            0 => String::new(),
            48..=57 => format!("{}{}", if display { "" } else { "Number" }, self.key - 48),
            65..=90 => (self.key as u8 as char).to_string(),
            96..=105 => format!(
                "{}{}",
                if display { "Numpad " } else { "NumberPad" },
                self.key - 96
            ),
            112..=135 => format!("F{}", self.key - 111),
            n => KEYS
                .iter()
                .find(|k| k.0 == n)
                .map(|k| if display { k.2 } else { k.1 })
                .map(str::to_owned)
                .unwrap_or_else(|| format!("VirtualKey{}{}", if display { " " } else { "" }, n)),
        }
    }
    fn mods(self, display: bool) -> String {
        let names = if display {
            ["Ctrl", "Alt", "Shift", "Win"]
        } else {
            ["Control", "Menu", "Shift", "Windows"]
        };
        names
            .into_iter()
            .enumerate()
            .filter(|(i, _)| self.modifiers & (1 << i) != 0)
            .map(|(_, s)| s)
            .collect::<Vec<_>>()
            .join(if display { " + " } else { ", " })
    }
    pub fn display(self) -> String {
        if !self.assigned() {
            return String::new();
        }
        format!("{} + {}", self.mods(true), self.key_text(true))
    }
    pub fn dto(self) -> Value {
        json!({"key":self.key_text(false),"keyValue":self.key,"modifiers":if self.modifiers==0{"None".into()}else{self.mods(false)},"modifiersValue":self.modifiers,"display":self.display()})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aliases() {
        for (s, n) in [
            ("Ctrl+Left Arrow", 37),
            ("Ctrl+Number1", 49),
            ("Alt+F1", 112),
            ("Ctrl+Numpad 3", 99),
            ("Ctrl+`", 192),
            ("Ctrl+|", 220),
            ("Alt+/", 191),
            ("Ctrl+Minus", 189),
            ("Ctrl++", 187),
            ("Ctrl+Page Up", 33),
        ] {
            let key = Key::parse(&json!(s)).unwrap();
            assert_eq!(key.key, n);
            assert_eq!(Key::parse(&json!(key.display())).unwrap(), key);
        }
        assert_eq!(
            Key::parse(&json!({"modifiers":["Alt","Shift"],"key":1}))
                .unwrap()
                .display(),
            "Alt + Shift + 1"
        );
    }
    #[test]
    fn reserved() {
        for k in ["Ctrl+C", "Win+L", "Alt+F4", "Alt+Tab"] {
            assert!(!Key::parse(&json!(k)).unwrap().allowed())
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
