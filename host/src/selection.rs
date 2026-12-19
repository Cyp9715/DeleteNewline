//! Read only the focused control's selection, on a short-lived MTA worker.
//! An unsupported provider can defer to the app's own Copy command. An
//! explicit refusal or a changed selection must never trigger another read.
use crate::clipboard::Outcome;
use windows::Win32::{
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::Accessibility::{
        CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
        IUIAutomationTextRange, UIA_DocumentControlTypeId, UIA_PaneControlTypeId,
        UIA_TextPatternId, UIA_WindowControlTypeId,
    },
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GUI_INMENUMODE, GUI_INMOVESIZE, GUITHREADINFO, GetAncestor, GetForegroundWindow,
    GetGUIThreadInfo, GetWindowThreadProcessId,
};

// Window handles are identity tokens only. We never dereference or own them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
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
        let mut pid = 0;
        unsafe {
            let window = GetForegroundWindow();
            if window.is_null()
                || GetWindowThreadProcessId(window, &mut pid) == 0
                || GetGUIThreadInfo(0, &mut info) == 0
                || info.hwndActive != window
                || info.flags & (GUI_INMENUMODE | GUI_INMOVESIZE) != 0
            {
                return None;
            }
            Some(Self {
                window: window as usize,
                // Some custom-drawn windows route input to the top level.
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

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub struct Selection {
    automation: IUIAutomation2,
    focus: IUIAutomationElement,
    pattern: IUIAutomationTextPattern,
    range: IUIAutomationTextRange,
    // Drop every COM interface on its creating thread before uninitializing COM.
    _apartment: Apartment,
}

impl From<windows::core::Error> for Outcome {
    fn from(_: windows::core::Error) -> Self {
        Self::Unavailable
    }
}

fn single_range(pattern: &IUIAutomationTextPattern) -> Result<IUIAutomationTextRange, Outcome> {
    let ranges = unsafe { pattern.GetSelection()? };
    match unsafe { ranges.Length()? } {
        0 => Err(Outcome::Empty),
        1 => Ok(unsafe { ranges.GetElement(0)? }),
        _ => Err(Outcome::Multiple),
    }
}

fn focused_pattern(
    automation: &IUIAutomation2,
    focus: &IUIAutomationElement,
    target: Target,
) -> Result<IUIAutomationTextPattern, Outcome> {
    // In browsers, keyboard focus may be on a child of the document that
    // implements TextPattern. Never search unrelated controls or other tabs.
    let walker = unsafe { automation.RawViewWalker()? };
    let mut element = focus.clone();
    for depth in 0..8 {
        unsafe {
            if element
                .CurrentIsPassword()
                .map_err(|_| Outcome::Protected)?
                .as_bool()
            {
                return Err(Outcome::Protected);
            }
            let hwnd = element.CurrentNativeWindowHandle()?.0;
            if !hwnd.is_null() && GetAncestor(hwnd, GA_ROOT) as usize != target.window {
                // A custom control may be the top of its own UIA tree. Its
                // parent is then the desktop, not another focus transition.
                return Err(if depth == 0 {
                    Outcome::Cancelled
                } else {
                    Outcome::Unavailable
                });
            }
            if element.CurrentProcessId()? as u32 != target.pid && hwnd.is_null() {
                return Err(Outcome::Unavailable);
            }
            if let Ok(pattern) =
                element.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            {
                return Ok(pattern);
            }
            if element.CurrentControlType()? == UIA_WindowControlTypeId {
                break;
            }
            element = walker.GetParentElement(&element)?;
        }
    }
    Err(Outcome::Unavailable)
}

// Ask for one extra UTF-16 unit to detect truncation. Bound the amount
// requested from an out-of-process provider, including for Select All.
pub(super) const MAX_UNITS: i32 = 32 * 1024 * 1024;
impl Selection {
    pub fn read(target: Target) -> Result<(String, Self), Outcome> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let apartment = Apartment;
            let automation: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            automation.SetConnectionTimeout(800)?;
            automation.SetTransactionTimeout(1000)?;
            // On first use a browser may expose a placeholder pane, or expose
            // the document before its selection. Requery only that provider.
            let mut retries = [40, 100].into_iter();
            let mut document: Option<IUIAutomationElement> = None;
            let (focus, pattern, range, text) = loop {
                if Target::current() != Some(target) {
                    return Err(Outcome::Cancelled);
                }
                let focus = automation.GetFocusedElement()?;
                if let Some(previous) = &document
                    && !automation.CompareElements(previous, &focus)?.as_bool()
                {
                    return Err(Outcome::Cancelled);
                }
                let pattern = match focused_pattern(&automation, &focus, target) {
                    Ok(pattern) => pattern,
                    Err(Outcome::Unavailable)
                        if focus.CurrentControlType()? == UIA_PaneControlTypeId =>
                    {
                        let delay = retries.next().ok_or(Outcome::Unavailable)?;
                        std::thread::sleep(std::time::Duration::from_millis(delay));
                        continue;
                    }
                    Err(reason) => return Err(reason),
                };
                match single_range(&pattern) {
                    Ok(range) => {
                        let text = range.GetText(MAX_UNITS + 1)?;
                        if !text.is_empty() {
                            break (focus, pattern, range, text);
                        }
                    }
                    Err(Outcome::Empty) => {}
                    Err(reason) => return Err(reason),
                }
                // Canvas editors (including presentation software) can expose
                // an empty proxy edit even when their renderer has a selection.
                if focus.CurrentControlType()? != UIA_DocumentControlTypeId
                    || !focus.CurrentNativeWindowHandle()?.0.is_null()
                {
                    return Err(Outcome::Empty);
                }
                document = Some(focus);
                let delay = retries.next().ok_or(Outcome::Empty)?;
                std::thread::sleep(std::time::Duration::from_millis(delay));
            };
            if text.len() > MAX_UNITS as usize {
                return Err(Outcome::TooLarge);
            }
            let text = String::from_utf16(&text).map_err(|_| Outcome::Cancelled)?;
            Ok((
                text,
                Self {
                    automation,
                    focus,
                    pattern,
                    range,
                    _apartment: apartment,
                },
            ))
        }
    }

    pub fn confirm(&self, original: &str) -> Result<(), Outcome> {
        unsafe {
            let current = self.automation.GetFocusedElement()?;
            if !self
                .automation
                .CompareElements(&current, &self.focus)?
                .as_bool()
                || current.CurrentIsPassword()?.as_bool()
            {
                return Err(Outcome::Cancelled);
            }
            let range = single_range(&self.pattern)?;
            if !self.range.Compare(&range)?.as_bool()
                || !range
                    .GetText(MAX_UNITS + 1)?
                    .iter()
                    .copied()
                    .eq(original.encode_utf16())
            {
                return Err(Outcome::Cancelled);
            }
            Ok(())
        }
    }
}
