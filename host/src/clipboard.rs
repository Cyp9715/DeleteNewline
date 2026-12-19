//! Only WM_HOTKEY starts a copy. Old jobs stop when either the user's
//! clipboard sequence or the most recent hotkey generation has changed.
use crate::{data::Profile, engine, latest::Latest};
use std::{
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{DataExchange::*, Memory::*, SystemInformation::GetTickCount},
    UI::{
        Input::KeyboardAndMouse::*,
        WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId},
    },
};

const UNICODE: u32 = 13;
const WAIT: Duration = Duration::from_secs(2);
fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}
fn copy_batch(time: u32) -> [INPUT; 12] {
    let keyboard = |vk: u16, up: bool| {
        let extended = matches!(vk, VK_RCONTROL | VK_RMENU | VK_LWIN | VK_RWIN);
        let flags =
            if up { KEYEVENTF_KEYUP } else { 0 } | if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    time,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        }
    };
    [
        keyboard(VK_LCONTROL, true),
        keyboard(VK_RCONTROL, true),
        keyboard(VK_LSHIFT, true),
        keyboard(VK_RSHIFT, true),
        keyboard(VK_LMENU, true),
        keyboard(VK_RMENU, true),
        keyboard(VK_LWIN, true),
        keyboard(VK_RWIN, true),
        keyboard(VK_LCONTROL, false),
        keyboard(VK_C, false),
        keyboard(VK_C, true),
        keyboard(VK_LCONTROL, true),
    ]
}
fn send_copy(time: u32) -> bool {
    let batch = copy_batch(time);
    unsafe {
        let sent = SendInput(
            batch.len() as u32,
            batch.as_ptr(),
            size_of::<INPUT>() as i32,
        );
        if sent == batch.len() as u32 {
            return true;
        }
        if sent > 0 {
            SendInput(8, batch.as_ptr(), size_of::<INPUT>() as i32);
        }
        false
    }
}
struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}
struct Allocation(HGLOBAL);
impl Allocation {
    fn text(s: &str) -> Option<Self> {
        if s.contains('\0') {
            return None;
        }
        let bytes = (s.encode_utf16().count() + 1).checked_mul(2)?;
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if handle.is_null() {
                return None;
            }
            let memory = Self(handle);
            let data = GlobalLock(handle).cast::<u16>();
            if data.is_null() {
                return None;
            }
            for (i, c) in s.encode_utf16().chain([0]).enumerate() {
                data.add(i).write(c);
            }
            GlobalUnlock(handle);
            Some(memory)
        }
    }
    fn publish(&mut self) -> bool {
        if unsafe { SetClipboardData(UNICODE, self.0) }.is_null() {
            return false;
        }
        self.0 = null_mut();
        true
    }
}
impl Drop for Allocation {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                GlobalFree(self.0);
            }
        }
    }
}
impl Open {
    fn read(&self) -> Option<String> {
        unsafe {
            let handle = GetClipboardData(UNICODE);
            if handle.is_null() {
                return None;
            }
            let len = GlobalSize(handle) / 2;
            if len == 0 || len > isize::MAX as usize / 2 {
                return None;
            }
            let data = GlobalLock(handle).cast::<u16>();
            if data.is_null() {
                return None;
            }
            let units = std::slice::from_raw_parts(data, len);
            let text = units
                .iter()
                .position(|&c| c == 0)
                .and_then(|n| String::from_utf16(&units[..n]).ok());
            GlobalUnlock(handle);
            text
        }
    }
}

fn verified_snapshot(
    initial: u32,
    mut read: impl FnMut() -> Option<String>,
    mut version: impl FnMut() -> u32,
) -> Option<(String, u32)> {
    let text = read()?;
    let rendered = version();
    // A delayed renderer may advance the sequence during GetClipboardData.
    // Accept its result only after a second identical and stable read.
    if rendered != initial && (read()? != text || version() != rendered) {
        return None;
    }
    Some((text, rendered))
}

struct Job {
    owner: usize,
    profile: Arc<Profile>,
    initial: u32,
    epoch: u64,
    generation: Arc<AtomicU64>,
}
impl Job {
    fn valid(&self, version: u32) -> bool {
        self.epoch == self.generation.load(Ordering::Acquire) && sequence() == version
    }
    fn open(&self, version: u32) -> Option<Open> {
        for attempt in 0..6 {
            if !self.valid(version) {
                return None;
            }
            if unsafe { OpenClipboard(self.owner as HWND) } != 0 {
                let guard = Open;
                return self.valid(version).then_some(guard);
            }
            if attempt < 5 {
                thread::sleep(Duration::from_millis(150));
            }
        }
        None
    }
    fn snapshot(&self) -> Option<(String, u32)> {
        let guard = self.open(self.initial)?;
        let (text, rendered) = verified_snapshot(self.initial, || guard.read(), sequence)?;
        self.valid(rendered).then_some((text, rendered))
    }
    fn run(&self) -> Option<Outcome> {
        let (original, version) = self.snapshot()?;
        let output = engine::transform(original.clone(), self.profile.rules());
        if !self.valid(version) {
            return None;
        }
        let Ok(output) = output else {
            return Some(Outcome::Failed);
        };
        if output == original {
            return Some(Outcome::Unchanged);
        }
        let Some(mut data) = Allocation::text(&output) else {
            return Some(Outcome::Failed);
        };
        let _lock = self.open(version)?;
        if !self.valid(version) {
            return None;
        }
        if unsafe { EmptyClipboard() } == 0 {
            return Some(Outcome::Failed);
        }
        if data.publish() {
            return Some(Outcome::Changed);
        }
        // Retry with the original text if Windows refused ownership.
        if let Some(mut old) = Allocation::text(&original) {
            old.publish();
        }
        Some(Outcome::Failed)
    }
}
pub enum Outcome {
    Changed,
    Unchanged,
    Failed,
}
fn process(window: HWND) -> Option<u32> {
    let mut pid = 0;
    if window.is_null() || unsafe { GetWindowThreadProcessId(window, &mut pid) } == 0 {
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

// Ctrl+C can succeed as keyboard input without ever producing a copy. A
// sequence change alone cannot distinguish a subsequent manual copy, even
// in the very same window. Check the input stamp only while awaiting data.
struct Pending {
    started: Instant,
    before: u32,
    source: HWND,
    pid: u32,
    sent_at: u32,
    input_after_send: u32,
    profile: Arc<Profile>,
}
impl Pending {
    fn accepts(
        &self,
        now: Instant,
        seq: u32,
        foreground: HWND,
        owner: Option<u32>,
        input: Option<u32>,
    ) -> bool {
        now.duration_since(self.started) < WAIT
            && seq != self.before
            && foreground == self.source
            // Apps can use a hidden clipboard window in their own process.
            && owner == Some(self.pid)
            && input.is_some_and(|t| t == self.input_after_send || t == self.sent_at)
    }
}
pub struct Clipboard {
    generation: Arc<AtomicU64>,
    pending: Option<Pending>,
    worker: Latest<Job>,
}
impl Clipboard {
    pub fn new() -> Self {
        Self {
            generation: Arc::default(),
            pending: None,
            worker: Latest::new(),
        }
    }
    pub fn clear(&mut self) {
        self.pending = None;
        self.generation.fetch_add(1, Ordering::AcqRel);
    }
    pub fn copy(&mut self, profile: Arc<Profile>) {
        self.clear();
        let source = unsafe { GetForegroundWindow() };
        let Some(pid) = process(source) else { return };
        let started = Instant::now();
        let before = sequence();
        // SendInput can return before Windows processes the batch. Use a
        // single real tick for all its events so a late update from our
        // own Ctrl+C isn't mistaken for a new user action.
        let sent_at = unsafe { GetTickCount() }.max(1);
        if send_copy(sent_at)
            && let Some(input_after_send) = last_input()
        {
            self.pending = Some(Pending {
                started,
                before,
                source,
                pid,
                sent_at,
                input_after_send,
                profile,
            });
        }
    }
    pub fn changed(
        &mut self,
        hwnd: HWND,
        notify: impl Fn(Arc<Profile>, Outcome) + Send + 'static,
    ) -> std::io::Result<()> {
        let Some(p) = self.pending.as_ref() else {
            return Ok(());
        };
        let initial = sequence();
        if initial == p.before {
            return Ok(());
        }
        let p = self.pending.take().unwrap();
        if !p.accepts(
            Instant::now(),
            initial,
            unsafe { GetForegroundWindow() },
            process(unsafe { GetClipboardOwner() }),
            last_input(),
        ) {
            return Ok(());
        }
        let job = Job {
            owner: hwnd as usize,
            profile: p.profile,
            initial,
            epoch: self.generation.load(Ordering::Acquire),
            generation: self.generation.clone(),
        };
        self.worker.submit(job, move |job| {
            if let Some(result) = job.run() {
                notify(job.profile, result)
            }
        })
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        self.clear();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_delayed_render_must_be_stable() {
        let check = |texts: &[&str], versions: &[u32]| {
            let mut reads = texts.iter();
            let mut seq = versions.iter();
            verified_snapshot(
                1,
                || reads.next().map(|s| s.to_string()),
                || *seq.next().unwrap(),
            )
        };
        assert_eq!(check(&[""], &[1]), Some((String::new(), 1)));
        assert_eq!(check(&["a", "a"], &[2, 2]), Some(("a".into(), 2)));
        assert_eq!(check(&["a", "b"], &[2]), None);
        assert_eq!(check(&["a", "a"], &[2, 3]), None);
        assert_eq!(check(&[], &[]), None);
    }
    #[test]
    fn ignores_unrelated_copies() {
        let now = Instant::now();
        let p = Pending {
            started: now,
            before: 7,
            source: std::ptr::without_provenance_mut(1),
            pid: 12,
            sent_at: 300,
            input_after_send: 284,
            profile: Arc::new(Profile::new("test")),
        };
        let owner = Some(p.pid);
        let stamp = Some(p.input_after_send);
        assert!(!p.accepts(now, 7, p.source, owner, stamp));
        assert!(p.accepts(now, 8, p.source, owner, stamp));
        assert!(!p.accepts(now + WAIT, 8, p.source, owner, stamp));
        let later = now + Duration::from_millis(300);
        // No selection, then the user copies something else in the same app.
        assert!(!p.accepts(later, 8, p.source, owner, Some(600)));
        // A slow application is fine if nothing else happened in the meantime.
        assert!(p.accepts(later, 8, p.source, owner, stamp));
        assert!(p.accepts(later, 8, p.source, owner, Some(p.sent_at)));
        assert!(!p.accepts(later, 8, null_mut(), owner, stamp));
        assert!(!p.accepts(later, 8, p.source, Some(42), stamp));
        assert!(!p.accepts(later, 8, p.source, None, stamp));
        assert!(!p.accepts(later, 8, p.source, owner, None));
        assert!(!p.accepts(later, 8, p.source, owner, Some(0)));
    }
    #[test]
    fn copy_input_sequence_without_injection() {
        let b = copy_batch(125);
        unsafe {
            assert!(b.iter().all(|event| event.Anonymous.ki.time == 125));
            for key in &b[..8] {
                assert_ne!(key.Anonymous.ki.dwFlags & KEYEVENTF_KEYUP, 0)
            }
            assert_eq!(b[8].Anonymous.ki.wVk, VK_LCONTROL);
            assert_eq!(b[9].Anonymous.ki.wVk, VK_C);
            assert_eq!(b[10].Anonymous.ki.dwFlags, KEYEVENTF_KEYUP);
            assert_eq!(b[11].Anonymous.ki.wVk, VK_LCONTROL);
        }
    }
}
