//! Transient, non-activating tray notifications. Only the notification owns
//! a timer and GDI surface. No editor, renderer or helper thread is needed.
use crate::{countdown, fluent};
use std::{
    cell::{Cell, RefCell},
    ptr::{null, null_mut},
    rc::Rc,
    time::Instant,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::{LibraryLoader::GetModuleHandleW, Registry::*},
        UI::{HiDpi::*, WindowsAndMessaging::*},
    },
    core::w,
};

thread_local! {
    static ACTIVE: RefCell<Option<Rc<Toast>>> = const { RefCell::new(None) };
}

struct Toast {
    hwnd: HWND,
    start: Instant,
    width: i32,
    height: i32,
    dpi: u32,
    dark: bool,
    hover: Cell<bool>,
    dc: HDC,
    bitmap: HBITMAP,
    old_bitmap: HGDIOBJ,
}

impl Drop for Toast {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old_bitmap);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

fn is_dark(theme: &str) -> bool {
    if theme != "Default" {
        return theme != "Light";
    }
    let mut light = 0u32;
    let mut size = 4;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut light as *mut u32).cast(),
            &mut size,
        );
    }
    light == 0
}

fn scale(dpi: u32, n: i32) -> i32 {
    (n * dpi as i32 + 48) / 96
}

fn toast_font(dpi: u32, font_size: i32, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -scale(dpi, font_size),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.into(),
            0,
            0,
            CLEARTYPE_QUALITY.into(),
            0,
            w!("Segoe UI"),
        )
    }
}

// Measure once at the target DPI. Longer localized warnings can wrap
// without making short hotkey confirmations any taller.
fn toast_height(dc: HDC, dpi: u32, width: i32, detail: &str) -> i32 {
    let text: Vec<_> = detail.encode_utf16().take(1024).collect();
    let mut bounds = RECT {
        right: width - scale(dpi, 29) - scale(dpi, 52),
        ..Default::default()
    };
    unsafe {
        let font = toast_font(dpi, 13, 400);
        let old = SelectObject(dc, font);
        DrawTextW(
            dc,
            text.as_ptr(),
            text.len() as i32,
            &mut bounds,
            DT_CALCRECT | DT_NOPREFIX | DT_WORDBREAK,
        );
        SelectObject(dc, old);
        DeleteObject(font);
    }
    (scale(dpi, 46) + bounds.bottom).clamp(scale(dpi, 68), scale(dpi, 134))
}

impl Toast {
    // GDI COLORREF stores sRGB in BGR byte order.
    fn color(&self, light: u32, dark: u32) -> u32 {
        let rgb = if self.dark { dark } else { light };
        rgb.swap_bytes() >> 8
    }

    fn px(&self, n: i32) -> i32 {
        scale(self.dpi, n)
    }
    fn control(&self) -> RECT {
        let x = self.width - self.px(28);
        let y = self.height / 2;
        let r = self.px(16);
        RECT {
            left: x - r,
            top: y - r,
            right: x + r,
            bottom: y + r,
        }
    }
    fn contains(&self, p: POINT) -> bool {
        let r = self.control();
        p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
    }
    // Draw text once. Timer ticks only redraw the small indicator.
    fn cache(&self, title: &str, detail: &str) {
        let dc = self.dc;
        let rect = RECT {
            right: self.width,
            bottom: self.height,
            ..Default::default()
        };
        unsafe {
            let brush = CreateSolidBrush(self.color(fluent::NEUTRAL_BACKGROUND_1, 0x343434));
            FillRect(dc, &rect, brush);
            DeleteObject(brush);
            let edge = CreateSolidBrush(self.color(fluent::NEUTRAL_STROKE_1, 0x515151));
            FrameRect(dc, &rect, edge);
            DeleteObject(edge);
            SetBkMode(dc, TRANSPARENT as i32);
            // Use the app's Fluent accent for the small status mark.
            let accent = CreateSolidBrush(self.color(fluent::BRAND_BACKGROUND, 0x60cdff));
            FillRect(
                dc,
                &RECT {
                    left: self.px(14),
                    top: self.px(17),
                    right: self.px(17),
                    bottom: self.height - self.px(17),
                },
                accent,
            );
            DeleteObject(accent);
            for (value, top, font_size, weight, ink) in [
                (
                    title,
                    10,
                    14,
                    600,
                    self.color(fluent::NEUTRAL_FOREGROUND_1, 0xf7f7f7),
                ),
                (
                    detail,
                    33,
                    13,
                    400,
                    self.color(fluent::NEUTRAL_FOREGROUND_2, 0xd0d0d0),
                ),
            ] {
                let font = toast_font(self.dpi, font_size, weight);
                let previous = SelectObject(dc, font);
                SetTextColor(dc, ink);
                let text: Vec<_> = value.encode_utf16().take(1024).collect();
                let wrap = top == 33 && self.height > self.px(68);
                let mut line = RECT {
                    left: self.px(29),
                    top: self.px(top),
                    right: self.width - self.px(52),
                    bottom: if wrap {
                        self.height - self.px(10)
                    } else {
                        self.px(top + 22)
                    },
                };
                DrawTextW(
                    dc,
                    text.as_ptr(),
                    text.len() as i32,
                    &mut line,
                    DT_NOPREFIX
                        | DT_END_ELLIPSIS
                        | if wrap {
                            DT_WORDBREAK
                        } else {
                            DT_SINGLELINE | DT_VCENTER
                        },
                );
                SelectObject(dc, previous);
                DeleteObject(font);
            }
        }
    }
    fn paint(&self) {
        let mut ps = PAINTSTRUCT::default();
        unsafe {
            let dc = BeginPaint(self.hwnd, &mut ps);
            if !dc.is_null() {
                let r = ps.rcPaint;
                BitBlt(
                    dc,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    self.dc,
                    r.left,
                    r.top,
                    SRCCOPY,
                );
                let x = self.width - self.px(28);
                let y = self.height / 2;
                let stroke = |color, points: &[POINT]| {
                    let pen = CreatePen(PS_SOLID, self.px(2), color);
                    let prev = SelectObject(dc, pen);
                    Polyline(dc, points.as_ptr(), points.len() as i32);
                    SelectObject(dc, prev);
                    DeleteObject(pen);
                };
                let ink = self.color(fluent::NEUTRAL_FOREGROUND_2, 0xc4c4c4);
                if self.hover.get() {
                    let d = self.px(5);
                    for dx in [-d, d] {
                        stroke(
                            ink,
                            &[
                                POINT {
                                    x: x - dx,
                                    y: y - d,
                                },
                                POINT {
                                    x: x + dx,
                                    y: y + d,
                                },
                            ],
                        );
                    }
                } else {
                    let radius = self.px(9) as f32;
                    for (fraction, color) in [
                        (1., self.color(fluent::NEUTRAL_STROKE_1, 0x525252)),
                        (countdown::frame(self.start.elapsed()).remaining, ink),
                    ] {
                        let mut pts = [POINT::default(); 65];
                        let mut n = 0;
                        for (a, b) in countdown::ring(fraction) {
                            pts[n] = POINT {
                                x: x + (a * radius).round() as i32,
                                y: y + (b * radius).round() as i32,
                            };
                            n += 1;
                        }
                        stroke(color, &pts[..n]);
                    }
                }
            }
            EndPaint(self.hwnd, &ps);
        }
    }
    fn tick(&self) {
        let elapsed = self.start.elapsed();
        unsafe {
            if elapsed >= countdown::LIFETIME {
                DestroyWindow(self.hwnd);
                return;
            }
            let f = countdown::frame(elapsed);
            if f.opacity < 1. {
                SetLayeredWindowAttributes(
                    self.hwnd,
                    0,
                    (255. * f.opacity).round() as u8,
                    LWA_ALPHA,
                );
            }
            let mut pt = POINT::default();
            let hover = GetCursorPos(&mut pt) != 0
                && ScreenToClient(self.hwnd, &mut pt) != 0
                && self.contains(pt);
            if !self.hover.replace(hover) || !hover {
                InvalidateRect(self.hwnd, &self.control(), 0);
            }
        }
    }
}

fn active() -> Option<Rc<Toast>> {
    ACTIVE.with_borrow(Clone::clone)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // Do not hold a RefCell borrow across calls into Windows: painting and
    // destruction can synchronously re-enter this window procedure.
    unsafe {
        if let Some(t) = active().filter(|t| t.hwnd == hwnd) {
            match msg {
                WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
                WM_ERASEBKGND => return 1,
                WM_TIMER => {
                    t.tick();
                    return 0;
                }
                WM_PAINT => {
                    t.paint();
                    return 0;
                }
                WM_LBUTTONUP => {
                    if t.contains(POINT {
                        x: lp as i16 as i32,
                        y: (lp >> 16) as i16 as i32,
                    }) {
                        DestroyWindow(hwnd);
                    }
                    return 0;
                }
                WM_NCDESTROY => {
                    KillTimer(hwnd, 1);
                    ACTIVE.set(None);
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, wp, lp)
    }
}

pub fn show(title: &str, info: &str, theme: &str) {
    unsafe {
        if let Some(old) = active() {
            DestroyWindow(old.hwnd);
        }
        let module = GetModuleHandleW(null());
        let class = w!("CypSoft.DeleteNewline.Toast");
        RegisterClassW(&WNDCLASSW {
            hInstance: module,
            lpszClassName: class,
            lpfnWndProc: Some(proc),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        });
        let prev = SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let fg = GetForegroundWindow();
        let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
        let mut info_monitor = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info_monitor);
        let work = info_monitor.rcWork;
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class,
            w!("Delete Newline"),
            WS_POPUP,
            work.left,
            work.top,
            1,
            1,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if !prev.is_null() {
            SetThreadDpiAwarenessContext(prev);
        }
        if hwnd.is_null() {
            return;
        }
        let dpi = GetDpiForWindow(hwnd).max(96);
        let width = scale(dpi, 396);
        let margin = scale(dpi, 16);
        let screen = GetDC(hwnd);
        let height = toast_height(screen, dpi, width, info);
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        ReleaseDC(hwnd, screen);
        if dc.is_null() || bitmap.is_null() {
            DeleteDC(dc);
            DeleteObject(bitmap);
            DestroyWindow(hwnd);
            return;
        }
        let old_bitmap = SelectObject(dc, bitmap);
        let toast = Rc::new(Toast {
            hwnd,
            start: Instant::now(),
            width,
            height,
            dpi,
            dark: is_dark(theme),
            hover: Cell::new(false),
            dc,
            bitmap,
            old_bitmap,
        });
        toast.cache(title, info);
        ACTIVE.set(Some(toast));
        let radius = scale(dpi, 18);
        let rgn = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
        if SetWindowRgn(hwnd, rgn, 0) == 0 {
            DeleteObject(rgn);
        }
        SetLayeredWindowAttributes(hwnd, 0, 255, LWA_ALPHA);
        if SetTimer(hwnd, 1, countdown::STEP_MS, None) == 0 {
            DestroyWindow(hwnd);
            return;
        }
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            work.right - width - margin,
            work.bottom - height - margin,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

pub fn startup_error(error: &str) {
    show("Delete Newline", error, "Default");
    let mut msg = MSG::default();
    unsafe {
        while active().is_some() && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
