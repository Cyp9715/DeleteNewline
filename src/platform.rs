use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, SW_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetWindowPos, ShowWindow,
};

fn hwnd(window: &Window) -> Option<windows_sys::Win32::Foundation::HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as _),
        _ => None,
    }
}

pub fn topmost(window: &Window, enabled: bool) {
    if let Some(h) = hwnd(window) {
        // The handle belongs to this live GPUI window on its UI thread.
        unsafe {
            SetWindowPos(
                h,
                if enabled {
                    HWND_TOPMOST
                } else {
                    HWND_NOTOPMOST
                },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }
}

pub fn activate(window: &Window) {
    if let Some(h) = hwnd(window) {
        unsafe {
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
        }
    }
    window.activate_window();
}

// The recorder is scoped to our focused GPUI window. Use Windows virtual
// keys so that punctuation, function keys and the number pad round-trip.
pub fn virtual_key(key: &str) -> Option<u32> {
    let value = match key.to_ascii_lowercase().as_str() {
        "backspace" => 8,
        "tab" => 9,
        "enter" | "return" => 13,
        "pause" => 19,
        "capslock" => 20,
        "escape" => 27,
        "space" | " " => 32,
        "pageup" => 33,
        "pagedown" => 34,
        "end" => 35,
        "home" => 36,
        "left" => 37,
        "up" => 38,
        "right" => 39,
        "down" => 40,
        "printscreen" => 44,
        "insert" => 45,
        "delete" => 46,
        ";" | ":" => 0xba,
        "+" | "=" => 0xbb,
        "," | "<" => 0xbc,
        "-" | "_" => 0xbd,
        "." | ">" => 0xbe,
        "/" | "?" => 0xbf,
        "\u{60}" | "~" => 0xc0,
        "[" | "{" => 0xdb,
        "\\" | "|" => 0xdc,
        "]" | "}" => 0xdd,
        "'" | "\"" => 0xde,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => {
            s.as_bytes()[0].to_ascii_uppercase() as u32
        }
        s if s.starts_with('f') => {
            111 + s[1..]
                .parse::<u32>()
                .ok()
                .filter(|v| (1..=24).contains(v))?
        }
        s if s.starts_with("numpad") => 96 + s[6..].parse::<u32>().ok().filter(|v| *v <= 9)?,
        _ => return None,
    };
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_shortcut_virtual_keys() {
        assert_eq!(virtual_key("f1"), Some(112));
        assert_eq!(virtual_key("F24"), Some(135));
        assert_eq!(virtual_key("f"), Some(70));
        assert_eq!(virtual_key("1"), Some(49));
        assert_eq!(virtual_key("numpad1"), Some(97));
        assert_eq!(virtual_key(";"), Some(186));
        assert_eq!(virtual_key("f25"), None);
    }
}
