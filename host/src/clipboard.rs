//! One hotkey, one profile, one source. Only the host message thread can
//! publish a result. There is no persistent clipboard listener.
mod fallback;
use crate::{
    data::Profile,
    desktop::{Bus, Event},
    editor_process::Editor,
    engine,
    latest::Latest,
    messages::Text,
    selection::{Selection, Target},
};
use serde_json::json;
use std::{
    borrow::Cow,
    ptr::null_mut,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{DataExchange::*, Memory::*},
    UI::WindowsAndMessaging::{KillTimer, SetTimer},
};

const UNICODE: u32 = 13;
pub const RETRY: usize = 2;
// Upper bounds on stale work and lock contention, never used to identify input.
const DEADLINE: Duration = Duration::from_secs(5);
const RETRY_MS: u32 = 25;
const MAX_RETRIES: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Changed,
    Unchanged,
    Failed,
    Empty,
    Unavailable,
    Protected,
    Multiple,
    TooLarge,
    Busy,
    Cancelled,
    TimedOut,
    WriteFailed,
}
impl Outcome {
    pub fn title(self, ko: bool) -> &'static str {
        let (en, kr) = match self {
            Self::Changed => ("Text Modified", "텍스트 수정됨"),
            Self::Unchanged => ("Text Not Modified", "텍스트 변경되지 않음"),
            Self::Failed => ("Text transformation failed", "텍스트 변환 실패"),
            Self::Empty => ("Select some text first", "먼저 텍스트를 선택하세요"),
            Self::Unavailable => (
                "Cannot read this selection",
                "이 앱에서 선택한 텍스트를 읽을 수 없습니다",
            ),
            Self::Protected => ("Protected field", "보호된 입력란은 변환할 수 없습니다"),
            Self::Multiple => ("Select a single range", "한 구간만 선택하세요"),
            Self::TooLarge => ("Selection too large", "선택한 텍스트가 너무 큽니다"),
            Self::Busy => ("Clipboard is busy", "다른 앱이 클립보드를 사용 중입니다"),
            Self::Cancelled => (
                "Selection or clipboard changed",
                "선택 영역 또는 클립보드가 변경되었습니다",
            ),
            Self::TimedOut => (
                "Selection timed out",
                "선택 영역 처리 시간이 초과되었습니다",
            ),
            Self::WriteFailed => ("Could not copy the result", "결과를 복사하지 못했습니다"),
        };
        if ko { kr } else { en }
    }

    pub fn detail(self, profile: &Profile, ko: bool) -> Cow<'static, str> {
        // Match the WinUI 3.2.7 system notifications, including unnamed profiles.
        match self {
            Self::Changed => {
                let name = &profile.regex_name;
                let key = profile.hotkey.display();
                match (ko, name.trim().is_empty()) {
                    (true, false) => format!("단축키 '{name}' ({key})가 활성화되었습니다."),
                    (true, true) => format!("단축키 '{key}'가 활성화되었습니다."),
                    (false, false) => format!("Hotkey '{name}' ({key}) has been activated."),
                    (false, true) => format!("Hotkey '{key}' has been activated."),
                }
                .into()
            }
            Self::Unchanged => Text(
                "No matching rules found for the copied text. The text is copied to the clipboard unchanged.",
                "복사된 텍스트에 대해 일치하는 규칙을 찾지 못했습니다. 텍스트가 클립보드에 그대로 복사됩니다.",
            )
            .get(ko)
            .into(),
            Self::Failed => Text(
                "A rule is invalid or took too long. Your copied text has been kept unchanged.",
                "규칙이 올바르지 않거나 처리 시간이 초과되었습니다. 복사한 원문은 그대로 유지됩니다.",
            )
            .get(ko)
            .into(),
            _ => format!("{}  ·  {}", profile.regex_name, profile.hotkey.display()).into(),
        }
    }
}

fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

struct Open;
impl Open {
    fn acquire(owner: HWND) -> Option<Self> {
        if unsafe { OpenClipboard(owner) } == 0 {
            return None;
        }
        Some(Self)
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

// An unlocked, uniquely owned, movable Win32 memory block. No pointers into
// the block escape the allocating thread. On success Windows takes ownership.
struct Allocation(HGLOBAL);
unsafe impl Send for Allocation {}
impl Allocation {
    fn text(s: &str) -> Result<Self, Outcome> {
        if s.contains('\0') {
            return Err(Outcome::WriteFailed);
        }
        let bytes = (s.encode_utf16().count() + 1)
            .checked_mul(2)
            .ok_or(Outcome::TooLarge)?;
        unsafe {
            let handle = GlobalAlloc(GMEM_MOVEABLE, bytes);
            if handle.is_null() {
                return Err(Outcome::WriteFailed);
            }
            let memory = Self(handle);
            let data = GlobalLock(handle).cast::<u16>();
            if data.is_null() {
                return Err(Outcome::WriteFailed);
            }
            for (i, c) in s.encode_utf16().chain([0]).enumerate() {
                data.add(i).write(c);
            }
            GlobalUnlock(handle);
            Ok(memory)
        }
    }
    fn publish(&mut self, _lock: &Open) -> Result<(), Outcome> {
        unsafe {
            if EmptyClipboard() == 0 {
                return Err(Outcome::WriteFailed);
            }
            if SetClipboardData(UNICODE, self.0).is_null() {
                return Err(Outcome::WriteFailed);
            }
            self.0 = null_mut();
        }
        Ok(())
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

#[derive(Clone, Copy)]
struct Guard {
    id: u64,
    target: Target,
    version: u32,
    started: Instant,
}
impl Guard {
    fn check(&self, target: Option<Target>, version: u32, now: Instant) -> Result<(), Outcome> {
        if target != Some(self.target) || version != self.version {
            Err(Outcome::Cancelled)
        } else if now.duration_since(self.started) >= DEADLINE {
            Err(Outcome::TimedOut)
        } else {
            Ok(())
        }
    }
    fn validate(&self) -> Result<(), Outcome> {
        self.check(Target::current(), sequence(), Instant::now())
    }
}

// Recheck after taking the lock. Another process can copy between the first
// check and OpenClipboard, including when retrying a busy clipboard.
fn commit<Lock>(
    mut validate: impl FnMut() -> Result<(), Outcome>,
    acquire: impl FnOnce() -> Option<Lock>,
    publish: impl FnOnce(&Lock) -> Result<(), Outcome>,
) -> Result<(), Outcome> {
    validate()?;
    let lock = acquire().ok_or(Outcome::Busy)?;
    validate()?;
    publish(&lock)
}

struct Request {
    guard: Guard,
    profile: Arc<Profile>,
}
struct Job {
    request: Request,
    editor_text: Option<String>,
}
struct Output {
    // The source app has already supplied all formats on an unchanged copy.
    text: Option<Allocation>,
    status: Outcome,
}
pub struct Completion {
    request: Request,
    result: Result<Output, Outcome>,
}

fn prepare(
    original: String,
    profile: &Profile,
    already_copied: bool,
    confirm: impl FnOnce(&str) -> Result<(), Outcome>,
) -> Result<Output, Outcome> {
    if original.is_empty() {
        return Err(Outcome::Empty);
    }
    let output =
        engine::transform(original.clone(), profile.rules()).map_err(|_| Outcome::Failed)?;
    let status = if output == original {
        Outcome::Unchanged
    } else {
        Outcome::Changed
    };
    // Allocate before touching the clipboard. Failed rules, invalid strings
    // and allocation errors must not erase existing clipboard contents.
    let text = if already_copied && status == Outcome::Unchanged {
        None
    } else {
        Some(Allocation::text(&output)?)
    };
    confirm(&original)?;
    Ok(Output { text, status })
}

impl Job {
    fn run(self, generation: &AtomicU64) -> Completion {
        let mut req = self.request;
        let result = req.guard.validate().and_then(|()| {
            if let Some(text) = self.editor_text {
                return prepare(text, &req.profile, false, |_| Ok(()));
            }
            match Selection::read(req.guard.target) {
                Ok((original, selection)) => {
                    req.guard.validate()?;
                    prepare(original, &req.profile, false, |text| {
                        req.guard.validate()?;
                        selection.confirm(text)
                    })
                }
                // Only the initial read can request Copy. Never retry a failed
                // confirmation, protected control or multiple selection.
                Err(reason @ (Outcome::Unavailable | Outcome::Empty)) => {
                    let text =
                        fallback::copy(&mut req.guard, req.profile.hotkey, generation, reason)?;
                    prepare(text, &req.profile, true, |_| req.guard.validate())
                }
                Err(error) => Err(error),
            }
        });
        Completion {
            request: req,
            result,
        }
    }
}

pub struct Clipboard {
    owner: HWND,
    generation: Arc<AtomicU64>,
    worker: Latest<Job>,
    editor: Option<Request>,
    retry: Option<Completion>,
    attempts: u8,
}
type Notice = (Arc<Profile>, Outcome);
impl Clipboard {
    pub fn new(owner: HWND) -> Self {
        Self {
            owner,
            generation: Arc::default(),
            worker: Latest::new(),
            editor: None,
            retry: None,
            attempts: 0,
        }
    }
    fn current(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    pub fn clear(&mut self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.editor = None;
        if self.retry.take().is_some() {
            unsafe {
                KillTimer(self.owner, RETRY);
            }
        }
        self.attempts = 0;
    }
    pub fn copy(
        &mut self,
        profile: Arc<Profile>,
        editor: Option<&Editor>,
        bus: Bus,
    ) -> Option<Notice> {
        self.clear();
        let version = sequence();
        let Some(target) = Target::current() else {
            return Some((profile, Outcome::Unavailable));
        };
        let id = self.current();
        let guard = Guard {
            id,
            target,
            version,
            started: Instant::now(),
        };
        let request = Request { guard, profile };
        if let Some(editor) = editor.filter(|editor| editor.pid() == target.pid) {
            self.editor = Some(request);
            editor.send(json!({"kind":"selection","request":id}));
            None
        } else {
            self.submit(
                Job {
                    request,
                    editor_text: None,
                },
                bus,
            )
        }
    }
    pub fn editor_selection(&mut self, id: u64, text: String, bus: Bus) -> Option<Notice> {
        let request = self.take_editor_request(id)?;
        self.submit(
            Job {
                request,
                editor_text: Some(text),
            },
            bus,
        )
    }
    fn take_editor_request(&mut self, id: u64) -> Option<Request> {
        if self.editor.as_ref()?.guard.id != id {
            return None;
        }
        self.editor.take()
    }
    fn submit(&mut self, job: Job, bus: Bus) -> Option<Notice> {
        let generation = self.generation.clone();
        let profile = job.request.profile.clone();
        let submitted = self.worker.submit(job, move |job| {
            let id = job.request.guard.id;
            if id != generation.load(Ordering::Acquire) {
                return;
            }
            let result = job.run(&generation);
            if id == generation.load(Ordering::Acquire) {
                let _ = bus.post(Event::Clipboard(result));
            }
        });
        submitted.err().map(|_| (profile, Outcome::Unavailable))
    }
    pub fn retry(&mut self) -> Option<Notice> {
        let done = self.retry.take()?;
        unsafe {
            KillTimer(self.owner, RETRY);
        }
        self.complete(done)
    }
    pub fn complete(&mut self, mut done: Completion) -> Option<Notice> {
        // The same thread handles new hotkeys and publication. No request can
        // supersede this one between the last check and the write.
        let guard = done.request.guard;
        if self.current() != guard.id {
            return None;
        }
        let status = match &mut done.result {
            Err(error) => *error,
            Ok(Output { text: None, status }) => guard.validate().err().unwrap_or(*status),
            Ok(Output {
                text: Some(text),
                status,
            }) => match commit(
                || guard.validate(),
                || Open::acquire(self.owner),
                |lock| text.publish(lock),
            ) {
                Ok(()) => *status,
                Err(Outcome::Busy)
                    if self.attempts < MAX_RETRIES
                        && unsafe { SetTimer(self.owner, RETRY, RETRY_MS, None) } != 0 =>
                {
                    self.attempts += 1;
                    self.retry = Some(done);
                    return None;
                }
                Err(error) => error,
            },
        };
        Some((done.request.profile, status))
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests;
