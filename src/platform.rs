use gpui::{App, Bounds, DisplayId, Window, WindowBounds, point, px, size};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowPlacement, SW_SHOWMAXIMIZED, SW_SHOWNORMAL, SetWindowPlacement, WINDOWPLACEMENT,
    WPF_RESTORETOMAXIMIZED,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
    Graphics::Gdi::ScreenToClient,
    UI::{
        HiDpi::GetDpiForWindow,
        Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT},
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            CallNextHookEx, DefWindowProcW, GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetWindowLongW,
            GetWindowThreadProcessId, HHOOK, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTCLIENT,
            HTLEFT, HTRIGHT, HTSIZEFIRST, HTSIZELAST, HWND_NOTOPMOST, HWND_TOPMOST, IsIconic, MSG,
            PM_REMOVE, SW_RESTORE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow,
            SetWindowPos, SetWindowsHookExW, ShowWindow, UnhookWindowsHookEx, WH_GETMESSAGE,
            WM_KEYDOWN, WM_NCDESTROY, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN,
            WM_NCLBUTTONUP, WM_SYSKEYDOWN, WS_EX_TOPMOST, WS_MAXIMIZE, WS_MINIMIZE, WS_THICKFRAME,
        },
    },
};

fn hwnd(window: &Window) -> Option<HWND> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as _),
        _ => None,
    }
}

fn colorref(rgb: u32) -> u32 {
    // GPUI uses 0xRRGGBB, Win32 COLORREF uses 0x00BBGGRR.
    let [_, r, g, b] = rgb.to_be_bytes();
    u32::from_le_bytes([r, g, b, 0])
}

pub fn titlebar(window: &Window, dark: bool) {
    use windows_sys::Win32::Graphics::Dwm::{
        DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute,
    };
    let Some(h) = hwnd(window) else { return };
    let (bg, ink) = crate::view::surface_colors(dark);
    for (attribute, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(dark)),
        (DWMWA_CAPTION_COLOR, colorref(bg)),
        (DWMWA_TEXT_COLOR, colorref(ink)),
    ] {
        // SAFETY: the editor HWND is live. DWM reads a four-byte BOOL or
        // COLORREF synchronously. Unsupported attributes keep native defaults.
        unsafe {
            DwmSetWindowAttribute(
                h,
                attribute as u32,
                std::ptr::from_ref(&value).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
}

// The tray host releases GPUI when the editor closes. Keep placement local
// to this installation/data directory and out of exported regex settings.
#[derive(serde::Serialize, serde::Deserialize)]
pub struct Placement {
    normal: [i32; 4],
    client: [f32; 4],
    maximized: bool,
    dpi: u32,
}

fn position_file() -> Option<std::path::PathBuf> {
    std::env::var_os("DELETE_NEWLINE_WINDOW_FILE").map(Into::into)
}

fn placement(h: HWND) -> Option<WINDOWPLACEMENT> {
    let mut p = WINDOWPLACEMENT {
        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
        ..Default::default()
    };
    (unsafe { GetWindowPlacement(h, &mut p) } != 0).then_some(p)
}

pub fn remember_position(window: &Window) {
    let (Some(h), Some(path)) = (hwnd(window), position_file()) else {
        return;
    };
    let Some(p) = placement(h) else { return };
    // rcNormalPosition is in workspace coordinates, including when maximized
    // or minimized. Feeding screen coordinates back would cause a slow drift.
    let r = p.rcNormalPosition;
    let b = window.window_bounds().get_bounds();
    let saved = Placement {
        normal: [r.left, r.top, r.right, r.bottom],
        client: [
            b.origin.x.into(),
            b.origin.y.into(),
            b.size.width.into(),
            b.size.height.into(),
        ],
        maximized: p.showCmd == SW_SHOWMAXIMIZED as u32
            || (unsafe { IsIconic(h) } != 0 && p.flags & WPF_RESTORETOMAXIMIZED != 0),
        dpi: unsafe { GetDpiForWindow(h) },
    };
    if let Ok(bytes) = serde_json::to_vec(&saved) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
}

impl Placement {
    pub fn load() -> Option<Self> {
        let path = position_file()?;
        if std::fs::metadata(&path).ok()?.len() > 2048 {
            return None;
        }
        let value: Self = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        let [x, y, r, b] = value.normal;
        let [left, top, w, h] = value.client;
        ((200..=65536).contains(&r.checked_sub(x)?)
            && (160..=65536).contains(&b.checked_sub(y)?)
            && (200.0..=65536.0).contains(&w)
            && (160.0..=65536.0).contains(&h)
            && left.abs() <= 100000.
            && top.abs() <= 100000.
            && x.unsigned_abs() <= 100000
            && y.unsigned_abs() <= 100000)
            .then_some(value)
    }

    pub fn initial_bounds(&self) -> WindowBounds {
        let [x, y, w, h] = self.client;
        let b = Bounds::new(
            point(px(x), px(y)),
            size(px(w.max(crate::Editor::MIN_GRID_WIDTH)), px(h.max(540.))),
        );
        if self.maximized {
            WindowBounds::Maximized(b)
        } else {
            WindowBounds::Windowed(b)
        }
    }

    pub fn display(&self, cx: &App) -> Option<DisplayId> {
        let center = self.initial_bounds().get_bounds().center();
        cx.displays()
            .into_iter()
            .find(|d| d.bounds().contains(&center))
            .map(|d| d.id())
    }

    pub fn restore(&self, window: &Window) {
        let Some(h) = hwnd(window) else { return };
        // GPUI handles scaling if the display DPI changed. For unchanged DPI
        // restore the exact native rectangle, even at fractional scale factors.
        if unsafe { GetDpiForWindow(h) } != self.dpi {
            return;
        }
        let Some(mut p) = placement(h) else {
            return;
        };
        let [left, top, right, bottom] = self.normal;
        let rect = RECT {
            left,
            top,
            right,
            bottom,
        };
        use windows_sys::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect};
        if unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONULL) }.is_null() {
            return;
        }
        p.rcNormalPosition = rect;
        p.showCmd = if self.maximized {
            SW_SHOWMAXIMIZED
        } else {
            SW_SHOWNORMAL
        } as u32;
        unsafe {
            SetWindowPlacement(h, &p);
        }
    }
}

// GPUI paints one editor window per UI thread. Copy only the last painted
// rectangle here; Win32 can re-enter during layout, so never borrow a view.
thread_local! {
    static EDGE_THUMB: std::cell::Cell<Option<(HWND, RECT)>> = const { std::cell::Cell::new(None) };
}

pub fn track_thumb(window: &Window, bounds: Option<gpui::Bounds<gpui::Pixels>>) {
    let scale = window.scale_factor();
    let physical = |p: gpui::Pixels| (f32::from(p) * scale).round() as i32;
    EDGE_THUMB.set(bounds.and_then(|b| {
        Some((
            hwnd(window)?,
            RECT {
                left: physical(b.left()),
                right: physical(b.right()),
                top: physical(b.top()),
                bottom: physical(b.bottom()),
            },
        ))
    }));
}

fn over_thumb(h: HWND, p: POINT) -> bool {
    EDGE_THUMB.get().is_some_and(|(owner, r)| {
        owner == h && p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
    })
}

// The visible sides and bottom of a standard DWM frame can be just one or
// two physical pixels wide. Keep the native title bar and extend these three
// resize targets a short distance into the client area, in logical pixels.
fn resize_target(native: u32, point: POINT, client: RECT, dpi: u32) -> u32 {
    let grip = ((6 * dpi + 48) / 96) as i32;
    let left = point.x < grip;
    let right = point.x >= client.right - grip;
    let bottom = point.y >= client.bottom - grip;
    match (left, right, bottom) {
        (true, _, true) => HTBOTTOMLEFT,
        (_, true, true) => HTBOTTOMRIGHT,
        (_, _, true) => HTBOTTOM,
        (true, _, _) => HTLEFT,
        (_, true, _) => HTRIGHT,
        _ => native,
    }
}

fn screen_point(lparam: LPARAM) -> POINT {
    // Coordinates on a monitor left of or above the primary display are signed.
    POINT {
        x: lparam as i16 as i32,
        y: (lparam >> 16) as i16 as i32,
    }
}

unsafe extern "system" fn resize_frame(
    h: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: installed only on this thread's editor HWND. No Rust pointer
    // survives a call into the native move/size loop, which can re-enter us.
    unsafe {
        match msg {
            WM_NCHITTEST => {
                let native = DefSubclassProc(h, msg, wp, lp);
                if !matches!(native as u32, HTCLIENT | HTLEFT | HTRIGHT | HTBOTTOM) {
                    return native;
                }
                let style = GetWindowLongW(h, GWL_STYLE) as u32;
                if style & (WS_THICKFRAME | WS_MAXIMIZE | WS_MINIMIZE) != WS_THICKFRAME {
                    return native;
                }
                let mut point = screen_point(lp);
                let mut client = RECT::default();
                if ScreenToClient(h, &mut point) == 0 || GetClientRect(h, &mut client) == 0 {
                    return native;
                }
                if native as u32 == HTCLIENT && over_thumb(h, point) {
                    return native;
                }
                return resize_target(native as u32, point, client, GetDpiForWindow(h)) as LRESULT;
            }
            WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_NCLBUTTONUP
                if (HTSIZEFIRST..=HTSIZELAST).contains(&(wp as u32)) =>
            {
                // GPUI also forwards non-client presses to the cards. Give
                // Windows exclusive ownership of the native resize gesture.
                return DefWindowProcW(h, msg, wp, lp);
            }
            WM_NCDESTROY => {
                EDGE_THUMB.set(None);
                RemoveWindowSubclass(h, Some(resize_frame), id);
            }
            _ => {}
        }
        DefSubclassProc(h, msg, wp, lp)
    }
}

pub fn install_resize_frame(window: &Window) {
    if let Some(h) = hwnd(window) {
        // If subclassing is unavailable, the native frame remains usable.
        unsafe {
            SetWindowSubclass(h, Some(resize_frame), 1, 0);
        }
    }
}

fn set_topmost(h: HWND, enabled: bool) {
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

pub fn topmost(window: &Window, enabled: bool) {
    if let Some(h) = hwnd(window) {
        set_topmost(h, enabled);
    }
}

pub fn activate(window: &Window) {
    if let Some(h) = hwnd(window) {
        unsafe {
            if IsIconic(h) != 0 {
                ShowWindow(h, SW_RESTORE);
            }
            // Only an explicit Open reaches this path. Windows may restore
            // the editor behind another window and deny keyboard focus.
            // In that case raise it to the front of the normal window band
            // without injecting input or changing an existing topmost flag.
            if SetForegroundWindow(h) == 0
                && GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST == 0
            {
                set_topmost(h, true);
                set_topmost(h, false);
            }
        }
    }
}

// GPUI converts Shift+1 to "!" (without Shift) and both number rows to
// the same digit. Keep the original VK of just these ambiguous keys until
// the focused recorder handles that message. No global keyboard hook.
thread_local! {
    static RECORD_WINDOW: std::cell::Cell<HWND> = const { std::cell::Cell::new(std::ptr::null_mut()) };
    static SYMBOL_KEY: std::cell::Cell<Option<u32>> = const { std::cell::Cell::new(None) };
}

fn symbol_key(vk: u32) -> Option<u32> {
    matches!(vk, 0x30..=0x39 | 0x60..=0x6f | 0xba..=0xc0 | 0xdb..=0xdf | 0xe2).then_some(vk)
}

unsafe extern "system" fn record_symbol(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: WH_GETMESSAGE supplies a live MSG for the duration of the call.
    // Do not change or consume it. GPUI remains responsible for key dispatch.
    unsafe {
        if code >= 0 && w == PM_REMOVE as usize {
            let msg = &*(l as *const MSG);
            if msg.hwnd == RECORD_WINDOW.get() && matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN)
            {
                SYMBOL_KEY.set(symbol_key(msg.wParam as u32));
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, w, l)
    }
}

pub struct ShortcutRecorder(HHOOK);

impl ShortcutRecorder {
    pub fn new(window: &Window) -> Self {
        // GPUI handles key-down before dispatching to the window procedure.
        // Observe only this editor thread and only while recording.
        let mut hook = std::ptr::null_mut();
        if let Some(h) = hwnd(window) {
            let tid = unsafe { GetWindowThreadProcessId(h, std::ptr::null_mut()) };
            if tid != 0 {
                RECORD_WINDOW.set(h);
                hook = unsafe {
                    SetWindowsHookExW(
                        WH_GETMESSAGE,
                        Some(record_symbol),
                        std::ptr::null_mut(),
                        tid,
                    )
                };
            }
        }
        Self(hook)
    }

    pub fn shortcut(&self, key: &gpui::Keystroke) -> Option<(u32, u32)> {
        let vk = SYMBOL_KEY.take().or_else(|| virtual_key(&key.key))?;
        let m = key.modifiers;
        let shift = m.shift || unsafe { GetKeyState(VK_SHIFT.into()) < 0 };
        // Persist Windows.System.VirtualKeyModifiers, not Win32 MOD_*.
        let mods =
            m.control as u32 | (m.alt as u32) << 1 | (shift as u32) << 2 | (m.platform as u32) << 3;
        Some((vk, mods))
    }
}

impl Drop for ShortcutRecorder {
    fn drop(&mut self) {
        RECORD_WINDOW.set(std::ptr::null_mut());
        SYMBOL_KEY.set(None);
        if !self.0.is_null() {
            unsafe {
                UnhookWindowsHookEx(self.0);
            }
        }
    }
}

fn virtual_key(key: &str) -> Option<u32> {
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
    fn native_caption_colors_follow_the_editor_and_use_win32_channel_order() {
        assert_eq!(colorref(0x123456), 0x563412);
        let (bg, ink) = crate::view::surface_colors(false);
        assert!(bg > ink);
        let (bg, ink) = crate::view::surface_colors(true);
        assert!(bg < ink);
    }

    #[test]
    fn thumb_owns_only_its_pixels_on_the_matching_window() {
        let h = std::ptr::dangling_mut();
        EDGE_THUMB.set(Some((
            h,
            RECT {
                left: 1014,
                top: 9,
                right: 1026,
                bottom: 300,
            },
        )));
        assert!(over_thumb(h, POINT { x: 1025, y: 299 }));
        assert!(!over_thumb(h, POINT { x: 1025, y: 300 }));
        assert!(!over_thumb(h, POINT { x: 1026, y: 120 }));
        assert!(!over_thumb(std::ptr::null_mut(), POINT { x: 1025, y: 120 }));
        EDGE_THUMB.set(None);
    }

    #[test]
    fn resize_grip_scales_without_covering_the_title_bar_or_controls() {
        for (dpi, grip) in [(96, 6), (120, 8), (144, 9), (168, 11), (192, 12)] {
            let w = 684 * dpi as i32 / 96;
            let h = 540 * dpi as i32 / 96;
            let bounds = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            let hit = |x, y| resize_target(HTCLIENT, POINT { x, y }, bounds, dpi);
            assert_eq!(hit(grip - 1, h / 2), HTLEFT);
            assert_eq!(hit(w - grip, h / 2), HTRIGHT);
            assert_eq!(hit(w / 2, h - grip), HTBOTTOM);
            assert_eq!(hit(grip - 1, h - grip), HTBOTTOMLEFT);
            assert_eq!(hit(w - grip, h - grip), HTBOTTOMRIGHT);
            assert_eq!(hit(grip, h - grip - 1), HTCLIENT);
            assert_eq!(hit(w - grip - 1, h - grip - 1), HTCLIENT);
            assert_eq!(hit(w / 2, 0), HTCLIENT); // below the native caption
            assert_eq!(hit(18, h - 18), HTCLIENT);
            assert_eq!(hit(w - 18, h - 18), HTCLIENT);
        }
    }

    #[test]
    fn native_and_extended_bottom_corner_targets_meet() {
        let client = RECT {
            left: 0,
            top: 0,
            right: 1026,
            bottom: 810,
        };
        for (native, x, y, expected) in [
            (HTLEFT, -1, 805, HTBOTTOMLEFT),
            (HTRIGHT, 1026, 805, HTBOTTOMRIGHT),
            (HTBOTTOM, 2, 810, HTBOTTOMLEFT),
            (HTBOTTOM, 1025, 810, HTBOTTOMRIGHT),
            (HTBOTTOM, 500, 810, HTBOTTOM),
        ] {
            assert_eq!(resize_target(native, POINT { x, y }, client, 144), expected);
        }
    }

    #[test]
    fn hit_test_points_preserve_negative_monitor_coordinates() {
        for (x, y) in [(-1280i16, -240i16), (-3, 400), (1500, -1), (0, 0)] {
            let packed = ((y as u16 as u32) << 16) | x as u16 as u32;
            let point = screen_point(packed as LPARAM);
            assert_eq!((point.x, point.y), (i32::from(x), i32::from(y)));
        }
    }

    #[test]
    fn only_ambiguous_symbols_use_the_native_virtual_key() {
        assert_eq!(symbol_key(0x31), Some(0x31));
        assert_eq!(symbol_key(0x61), Some(0x61));
        assert_eq!(symbol_key(0xbd), Some(0xbd));
        for key in [0x41, 0x5b, 0x5c, 0x75, 0x10] {
            assert_eq!(symbol_key(key), None);
        }
    }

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
