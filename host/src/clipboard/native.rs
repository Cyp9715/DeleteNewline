//! One bounded Ctrl+C request. No hooks, idle polling or clipboard subscription.
use super::{Guard, Open, Outcome, UNICODE, sequence};
use crate::keys::Key;
use std::{
    ptr::null_mut,
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::{HWND, POINT},
    System::{DataExchange::*, Memory::*, SystemInformation::GetTickCount},
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

const RELEASE_LIMIT: Duration = Duration::from_millis(1200);
const COPY_LIMIT: Duration = Duration::from_millis(900);
const POLL: Duration = Duration::from_millis(8);
const MAX_UNITS: usize = 32 * 1024 * 1024;

// Handles are identity tokens only. Never dereference or own them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Target {
    pub window: usize,
    pub focus: usize,
    pub pid: u32,
}

impl Target {
    pub fn current() -> Option<Self> {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        unsafe {
            let window = GetForegroundWindow();
            let pid = process(window)?;
            if GetGUIThreadInfo(0, &mut info) == 0
                || info.hwndActive != window
                || info.flags & (GUI_INMENUMODE | GUI_INMOVESIZE) != 0
            {
                return None;
            }
            Some(Self {
                window: window as usize,
                // Custom-drawn windows can route input to the top level.
                focus: if info.hwndFocus.is_null() {
                    window
                } else {
                    info.hwndFocus
                } as usize,
                pid,
            })
        }
    }
}

fn window_class(hwnd: HWND) -> Result<String, Outcome> {
    let mut name = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) };
    if n == 0 {
        return Err(Outcome::Cancelled);
    }
    Ok(String::from_utf16_lossy(&name[..n as usize]))
}

fn check_control(class: &str, style: i32) -> Result<(), Outcome> {
    // Ctrl+C is a break signal in a console without a selection.
    if matches!(
        class,
        "ConsoleWindowClass" | "CASCADIA_HOSTING_WINDOW_CLASS" | "PuTTY" | "mintty"
    ) {
        return Err(Outcome::Unavailable);
    }
    if style & ES_PASSWORD != 0
        && (class.eq_ignore_ascii_case("edit")
            || class.to_ascii_lowercase().starts_with("richedit"))
    {
        return Err(Outcome::Protected);
    }
    Ok(())
}

fn process(hwnd: HWND) -> Option<u32> {
    let mut pid = 0;
    if hwnd.is_null() || unsafe { GetWindowThreadProcessId(hwnd, &mut pid) } == 0 {
        return None;
    }
    Some(pid)
}

fn last_input() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    (unsafe { GetLastInputInfo(&mut info) } != 0).then_some(info.dwTime)
}

// GetLastInputInfo includes pointer motion. Only excuse a changed tick if
// Windows has a matching movement record, not simply because little time
// elapsed. The cursor may already have advanced by the time we query it.
fn mouse_motion(stamp: u32) -> bool {
    let mut pos = POINT::default();
    if unsafe { GetPhysicalCursorPos(&mut pos) } == 0 {
        return false;
    }
    // Display coordinates in the mouse history are unsigned 16-bit values,
    // including on monitors to the left of the primary display.
    let point = MOUSEMOVEPOINT {
        x: pos.x & 0xffff,
        y: pos.y & 0xffff,
        ..Default::default()
    };
    let mut history = [MOUSEMOVEPOINT::default(); 16];
    let n = unsafe {
        GetMouseMovePointsEx(
            size_of::<MOUSEMOVEPOINT>() as u32,
            &point,
            history.as_mut_ptr(),
            history.len() as i32,
            GMMP_USE_DISPLAY_POINTS,
        )
    };
    n > 0 && history[..n as usize].iter().any(|p| p.time == stamp)
}

fn send_copy(time: u32, mut send: impl FnMut(&[INPUT]) -> u32) -> Result<(), Outcome> {
    let key = |vk, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                dwFlags: flags,
                time,
                ..Default::default()
            },
        },
    };
    let batch = [
        key(VK_LCONTROL, 0),
        key(VK_C, 0),
        key(VK_C, KEYEVENTF_KEYUP),
        key(VK_LCONTROL, KEYEVENTF_KEYUP),
    ];
    match send(&batch) {
        4 => return Ok(()),
        // Release only keys this batch pressed, never the user's modifiers.
        1 | 3 => {
            send(&batch[3..]);
        }
        2 => {
            send(&batch[2..]);
        }
        _ => {}
    }
    Err(Outcome::Unavailable)
}

fn decode(units: &[u16]) -> Result<String, Outcome> {
    let n = units
        .iter()
        .position(|&v| v == 0)
        .ok_or(Outcome::Unavailable)?;
    String::from_utf16(&units[..n]).map_err(|_| Outcome::Unavailable)
}

fn read_text(_lock: &Open) -> Result<String, Outcome> {
    unsafe {
        if IsClipboardFormatAvailable(UNICODE) == 0 {
            return Err(Outcome::Unavailable);
        }
        let handle = GetClipboardData(UNICODE);
        if handle.is_null() {
            return Err(Outcome::Unavailable);
        }
        let count = GlobalSize(handle) / size_of::<u16>();
        if count > MAX_UNITS + 1 {
            return Err(Outcome::TooLarge);
        }
        let data = GlobalLock(handle).cast::<u16>();
        if data.is_null() {
            return Err(Outcome::Unavailable);
        }
        let result = decode(std::slice::from_raw_parts(data, count));
        GlobalUnlock(handle);
        result
    }
}

fn snapshot(
    mut version: impl FnMut() -> u32,
    mut read: impl FnMut() -> Result<String, Outcome>,
) -> Result<(String, u32), Outcome> {
    let initial = version();
    let text = read()?;
    let rendered = version();
    // Office and browsers can render data on demand. Verify that a new
    // sequence during GetClipboardData really represents the same text.
    if initial != rendered && (read()? != text || rendered != version()) {
        return Err(Outcome::Cancelled);
    }
    Ok((text, rendered))
}

struct Pending {
    sent: u32,
    after_send: u32,
    started: Instant,
    focus_pid: u32,
}
impl Pending {
    fn same_input(&self, last: Option<u32>, motion: impl FnOnce(u32) -> bool) -> bool {
        last.is_some_and(|stamp| stamp == self.sent || stamp == self.after_send || motion(stamp))
    }

    fn check_source(
        &self,
        now: Instant,
        owner: Option<u32>,
        target: Target,
    ) -> Result<(), Outcome> {
        if now.duration_since(self.started) >= COPY_LIMIT
            || !(owner == Some(target.pid) || owner == Some(self.focus_pid))
        {
            return Err(Outcome::Cancelled);
        }
        Ok(())
    }

    fn verify_input(&self) -> Result<(), Outcome> {
        // Check while waiting, too. A later mouse move must not make an
        // intervening Ctrl+C or a new selection eligible again.
        if copy_keys_active() || !self.same_input(last_input(), mouse_motion) {
            return Err(Outcome::Cancelled);
        }
        Ok(())
    }
}

fn copy_keys_active() -> bool {
    // A complete second shortcut may fall within the same Windows tick.
    // A reported key transition can veto a copy. Keep checking the input
    // timestamp, focus, owner and sequence independently.
    let mut active = false;
    for key in [VK_CONTROL, VK_C, VK_INSERT, VK_LBUTTON, VK_RBUTTON] {
        let state = unsafe { GetAsyncKeyState(i32::from(key)) };
        active |= state < 0 || state & 1 != 0;
    }
    active
}

pub(super) fn copy(guard: &mut Guard, key: Key, generation: &AtomicU64) -> Result<String, Outcome> {
    let target = guard.target;
    let check = |hwnd: usize| {
        let hwnd = hwnd as HWND;
        check_control(&window_class(hwnd)?, unsafe {
            GetWindowLongW(hwnd, GWL_STYLE)
        })
    };
    check(target.window)?;
    if target.focus != target.window {
        check(target.focus)?;
    }
    let focus_pid = process(target.focus as HWND).ok_or(Outcome::Cancelled)?;
    let id = guard.id;
    let current = || {
        if generation.load(Ordering::Acquire) != id || Target::current() != Some(target) {
            return Err(Outcome::Cancelled);
        }
        Ok(())
    };
    // Waiting is local to this worker. In particular, Alt+F1 must not
    // become Ctrl+Alt+C or release Alt while the user is still holding it.
    let held = [
        VK_MENU,
        VK_CONTROL,
        VK_SHIFT,
        VK_LWIN,
        VK_RWIN,
        VK_C,
        key.key as u16,
    ];
    let keys_held = || {
        held.iter()
            .any(|vk| unsafe { GetAsyncKeyState(i32::from(*vk)) < 0 })
    };
    while keys_held() {
        current()?;
        guard.validate()?;
        if guard.started.elapsed() >= RELEASE_LIMIT {
            return Err(Outcome::TimedOut);
        }
        thread::sleep(POLL);
    }
    current()?;
    guard.validate()?;
    if guard.started.elapsed() >= RELEASE_LIMIT {
        return Err(Outcome::TimedOut);
    }
    let started = Instant::now();
    let sent = unsafe { GetTickCount() }.max(1);
    send_copy(sent, |batch| unsafe {
        SendInput(
            batch.len() as u32,
            batch.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    })?;
    // Establish a baseline after our own key batch.
    let _ = copy_keys_active();
    // Windows can record the input on the next tick, or finish processing
    // the batch after SendInput returns. Never widen this to a time range.
    let pending = Pending {
        sent,
        after_send: last_input().ok_or(Outcome::Cancelled)?,
        started,
        focus_pid,
    };
    loop {
        current()?;
        if pending.started.elapsed() >= COPY_LIMIT {
            return Err(Outcome::Unavailable);
        }
        pending.verify_input()?;
        // Ownership is only meaningful once the writer has closed the
        // clipboard. A renderer may have a hidden window in the focus PID.
        if sequence() != guard.version
            && let Some(lock) = Open::acquire(null_mut())
        {
            let owner = unsafe { GetClipboardOwner() };
            pending.check_source(Instant::now(), process(owner), target)?;
            let (text, version) = snapshot(sequence, || read_text(&lock))?;
            drop(lock);
            pending.verify_input()?;
            current()?;
            // Only this copy is eligible. A later clipboard write wins,
            // even if the same window copies identical text.
            guard.version = version;
            guard.validate()?;
            return Ok(text);
        }
        thread::sleep(POLL);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_is_scoped_to_one_input_and_its_source() {
        let target = Target {
            window: 10,
            focus: 11,
            pid: 12,
        };
        let now = Instant::now();
        let pending = Pending {
            sent: 100,
            after_send: 115,
            started: now,
            focus_pid: 13,
        };
        for stamp in [100, 115] {
            assert!(pending.same_input(Some(stamp), |_| false));
        }
        for source in [12, 13] {
            assert_eq!(pending.check_source(now, Some(source), target), Ok(()));
        }
        // A later Ctrl+C in the same app, an unrelated owner and a late
        // notification must all leave the new clipboard alone.
        for stamp in [Some(116), Some(107), None] {
            assert!(!pending.same_input(stamp, |_| false));
        }
        assert!(pending.same_input(Some(131), |stamp| stamp == 131));
        assert!(!pending.same_input(Some(132), |stamp| stamp == 131));
        assert!(!pending.same_input(None, |_| true));
        for (source, at) in [(Some(14), now), (None, now), (Some(12), now + COPY_LIMIT)] {
            assert_eq!(
                pending.check_source(at, source, target),
                Err(Outcome::Cancelled)
            );
        }
    }

    #[test]
    fn only_stable_delayed_rendering_can_advance_the_version() {
        for (versions, reads, expected) in [
            ([9, 9, 9], ["a", "unused"], Ok(("a".to_owned(), 9))),
            ([9, 10, 10], ["a", "a"], Ok(("a".to_owned(), 10))),
            ([9, 10, 10], ["a", "b"], Err(Outcome::Cancelled)),
            ([9, 10, 11], ["a", "a"], Err(Outcome::Cancelled)),
        ] {
            let mut versions = versions.into_iter();
            let mut reads = reads.into_iter();
            assert_eq!(
                snapshot(
                    || versions.next().unwrap(),
                    || Ok(reads.next().unwrap().to_owned())
                ),
                expected
            );
        }
        let utf16: Vec<_> = "가😀\0padding".encode_utf16().collect();
        assert_eq!(decode(&utf16).unwrap(), "가😀");
        for bad in [&[][..], &[1], &[0xd800, 0]] {
            assert_eq!(decode(bad), Err(Outcome::Unavailable));
        }
    }

    #[test]
    fn protected_controls_and_console_interrupts_are_excluded() {
        for class in ["Edit", "RICHEDIT50W", "RichEditD2DPT"] {
            assert_eq!(check_control(class, ES_PASSWORD), Err(Outcome::Protected));
            assert!(check_control(class, 0).is_ok());
        }
        for class in [
            "ConsoleWindowClass",
            "CASCADIA_HOSTING_WINDOW_CLASS",
            "PuTTY",
            "mintty",
        ] {
            assert_eq!(check_control(class, 0), Err(Outcome::Unavailable));
        }
        for class in [
            "Chrome_RenderWidgetHostHWND",
            "MozillaWindowClass",
            "OpusApp",
        ] {
            assert!(check_control(class, 0).is_ok());
        }
    }

    #[test]
    fn copy_never_releases_user_modifiers_or_retries_a_blocked_batch() {
        for sent in 0..=4 {
            let mut events = Vec::new();
            let result = send_copy(99, |batch| {
                let count = if events.is_empty() { sent } else { batch.len() };
                for input in &batch[..count] {
                    let k = unsafe { input.Anonymous.ki };
                    assert_eq!(k.time, 99);
                    events.push((k.wVk, k.dwFlags));
                }
                count as u32
            });
            assert_eq!(result.is_ok(), sent == 4);
            let mut expected = vec![];
            if sent > 0 {
                expected.push((VK_LCONTROL, 0));
                if sent >= 2 {
                    expected.extend([(VK_C, 0), (VK_C, KEYEVENTF_KEYUP)]);
                }
                expected.push((VK_LCONTROL, KEYEVENTF_KEYUP));
            }
            assert_eq!(events, expected);
        }
    }
}
