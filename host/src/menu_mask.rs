//! A registered hotkey may consume the main key's down event, leaving the
//! foreground application with what looks like a tap of Alt or Win.
use crate::keys::Key;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_ALT,
    MOD_WIN, SendInput, VK_LWIN, VK_MENU, VK_RWIN,
};

// Same undocumented virtual key as PowerToys Keyboard Manager. It is outside
// the range of assignable Delete Newline keys (8..=254).
// https://github.com/microsoft/PowerToys/blob/main/doc/devdocs/modules/keyboardmanager/keyboardmanager.md#dummy-key-events
const MASK_KEY: u16 = 0xff;

pub fn suppress(key: Key) {
    mask_if_held(
        key,
        |vk| unsafe { GetAsyncKeyState(i32::from(vk)) < 0 },
        |events| unsafe {
            SendInput(
                events.len() as u32,
                events.as_ptr(),
                size_of::<INPUT>() as i32,
            )
        },
    );
}

fn mask_if_held(key: Key, down: impl Fn(u16) -> bool, mut send: impl FnMut(&[INPUT]) -> u32) {
    let mods = key.native_mods();
    let alt = mods & MOD_ALT != 0 && down(VK_MENU);
    let win = mods & MOD_WIN != 0 && (down(VK_LWIN) || down(VK_RWIN));
    if !alt && !win {
        return;
    }
    let event = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: MASK_KEY,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let pair = [event(0), event(KEYEVENTF_KEYUP)];
    // Best effort. If only the down event was inserted, release just that
    // dummy key. A blocked injection must never cancel the transformation.
    if send(&pair) == 1 {
        send(&pair[1..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(modifiers: u32) -> Key {
        Key {
            modifiers,
            key: 112,
        }
    }

    #[test]
    fn only_a_held_modifier_in_the_registered_combination_is_masked() {
        for mods in 1..=15 {
            for held in [
                vec![],
                vec![VK_MENU],
                vec![VK_LWIN],
                vec![VK_RWIN],
                vec![VK_MENU, VK_LWIN],
            ] {
                let mut calls = 0;
                mask_if_held(
                    key(mods),
                    |vk| held.contains(&vk),
                    |events| {
                        calls += 1;
                        assert_eq!(events.len(), 2);
                        for (event, flags) in events.iter().zip([0, KEYEVENTF_KEYUP]) {
                            assert_eq!(event.r#type, INPUT_KEYBOARD);
                            let input = unsafe { event.Anonymous.ki };
                            assert_eq!((input.wVk, input.dwFlags), (0xff, flags));
                        }
                        2
                    },
                );
                // Saved VirtualKeyModifiers use Alt=2, Win=8.
                let expected = mods & 2 != 0 && held.contains(&VK_MENU)
                    || mods & 8 != 0 && (held.contains(&VK_LWIN) || held.contains(&VK_RWIN));
                assert_eq!(calls, i32::from(expected));
            }
        }
        assert!(
            !Key {
                modifiers: 2,
                key: MASK_KEY.into()
            }
            .allowed()
        );
    }

    #[test]
    fn blocked_input_is_skipped_and_a_partial_send_only_releases_the_dummy() {
        for sent in [0, 1] {
            let mut calls = 0;
            mask_if_held(
                key(2),
                |_| true,
                |events| {
                    calls += 1;
                    if calls == 2 {
                        assert_eq!(events.len(), 1);
                        let input = unsafe { events[0].Anonymous.ki };
                        assert_eq!((input.wVk, input.dwFlags), (0xff, KEYEVENTF_KEYUP));
                    }
                    sent
                },
            );
            assert_eq!(calls, 1 + sent);
        }
    }
}
