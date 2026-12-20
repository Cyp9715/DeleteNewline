//! The message pump owns the HWND and every hotkey registration. Sent
//! messages are reposted so a nested Win32 call cannot re-enter the catalog.
use crate::messages::{Formatted, Text};
use crate::{
    data::{NotificationMode, Profile, Settings},
    keys::Key,
    os::wide,
};
use anyhow::{Context, Result, ensure};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    path::Path,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{
            Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::w,
};
pub const OPEN: u32 = WM_APP + 1;
pub const TRAY: u32 = WM_APP + 2;
pub const WAKE: u32 = WM_APP + 3;
pub const SHELL_READY: u32 = WM_APP + 4;
const RELAY: u32 = WM_APP + 5;
static TASKBAR: AtomicU32 = AtomicU32::new(0);

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if msg >= 0xc000 && msg == TASKBAR.load(Ordering::Relaxed) {
            PostMessageW(hwnd, SHELL_READY, 0, 0);
            return 0;
        }
        if matches!(
            msg,
            WM_CLOSE | WM_ENDSESSION | WM_POWERBROADCAST | OPEN | WM_HOTKEY | WAKE
        ) {
            PostMessageW(hwnd, RELAY, msg as usize, w as isize);
            return (msg == WM_POWERBROADCAST) as isize;
        }
        if msg == TRAY {
            PostMessageW(hwnd, RELAY, TRAY as usize, l);
            return 0;
        }
        DefWindowProcW(hwnd, msg, w, l)
    }
}

struct Instance(HANDLE);
impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

pub enum TrayAction {
    Open,
    Notifications(NotificationMode),
    ToggleMcp,
    Exit,
}

const NOTIFICATION_ITEMS: [(NotificationMode, &str, &str); 3] = [
    (NotificationMode::Off, "Off", "끔"),
    (NotificationMode::Silent, "Silent", "알림만"),
    (NotificationMode::Sound, "With sound", "소리 포함"),
];
const FIRST_NOTIFICATION_ID: usize = 5;

impl TrayAction {
    fn from_id(id: usize) -> Option<Self> {
        match id {
            1 => Some(Self::Open),
            3 => Some(Self::ToggleMcp),
            4 => Some(Self::Exit),
            _ => NOTIFICATION_ITEMS
                .get(id.checked_sub(FIRST_NOTIFICATION_ID)?)
                .map(|item| Self::Notifications(item.0)),
        }
    }
}

struct Popup(HMENU);
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe { DestroyMenu(self.0) };
    }
}
impl Popup {
    fn new() -> Option<Self> {
        let handle = unsafe { CreatePopupMenu() };
        if handle.is_null() {
            None
        } else {
            Some(Self(handle))
        }
    }
    fn append(&self, flags: MENU_ITEM_FLAGS, id: usize, text: &str) -> Option<()> {
        (unsafe { AppendMenuW(self.0, flags, id, wide(text).as_ptr()) } != 0).then_some(())
    }
    fn tray(s: &Settings) -> Option<Self> {
        let menu = Self::new()?;
        menu.append(0, 1, s.l("Open", "열기"))?;
        let notifications = Self::new()?;
        let mode = s.notification_mode();
        for (index, (_, en, ko)) in NOTIFICATION_ITEMS.into_iter().enumerate() {
            notifications.append(0, FIRST_NOTIFICATION_ID + index, s.l(en, ko))?;
        }
        let selected = NOTIFICATION_ITEMS.iter().position(|item| item.0 == mode)?;
        if unsafe {
            CheckMenuRadioItem(
                notifications.0,
                0,
                NOTIFICATION_ITEMS.len() as u32 - 1,
                selected as u32,
                MF_BYPOSITION,
            )
        } == 0
        {
            return None;
        }
        menu.append(
            MF_POPUP,
            notifications.0 as usize,
            s.l("Notifications", "알림"),
        )?;
        // After a successful MF_POPUP append, DestroyMenu on the parent
        // releases the submenu too, including on a later construction error.
        std::mem::forget(notifications);
        let checked = if s.mcp_enabled() { MF_CHECKED } else { 0 };
        menu.append(checked, 3, s.l("MCP server", "MCP 서버"))?;
        menu.append(MF_SEPARATOR, 0, "")?;
        menu.append(0, 4, s.l("Exit", "종료"))?;
        Some(menu)
    }
}

pub struct Window {
    pub hwnd: HWND,
    _instance: Instance,
    icon: HICON,
    active: HashSet<Key>,
    suspended: bool,
}
fn fill(buf: &mut [u16], text: &str) {
    let len = buf.len() - 1;
    for (unit, c) in buf[..len].iter_mut().zip(text.encode_utf16()) {
        *unit = c
    }
    if (0xd800..=0xdbff).contains(&buf[len - 1]) {
        buf[len - 1] = 0
    }
}
impl Window {
    pub fn new(dir: &Path) -> Result<Option<Self>> {
        let hash = format!(
            "{:X}",
            Sha256::digest(dir.to_string_lossy().to_uppercase().as_bytes())
        );
        let title = format!("CypSoft.DeleteNewline.{}", &hash[..16]);
        let name = wide(format!(r"Local\{title}"));
        let title = wide(title);
        unsafe {
            let lock = CreateMutexW(null(), 0, name.as_ptr());
            let exists = GetLastError() == ERROR_ALREADY_EXISTS;
            ensure!(
                !lock.is_null(),
                Text(
                    "Cannot create single-instance lock.",
                    "앱의 중복 실행 여부를 확인할 수 없습니다."
                )
            );
            let instance = Instance(lock);
            if exists {
                for _ in 0..30 {
                    let hwnd = FindWindowW(w!("CypSoft.DeleteNewline.Host"), title.as_ptr());
                    if !hwnd.is_null() {
                        let mut pid = 0;
                        if GetWindowThreadProcessId(hwnd, &mut pid) != 0 {
                            AllowSetForegroundWindow(pid);
                        }
                        PostMessageW(hwnd, OPEN, 0, 0);
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(30));
                }
                return Ok(None);
            }
            let module = GetModuleHandleW(null());
            let class = WNDCLASSW {
                lpfnWndProc: Some(wndproc),
                hInstance: module,
                lpszClassName: w!("CypSoft.DeleteNewline.Host"),
                ..Default::default()
            };
            ensure!(
                RegisterClassW(&class) != 0,
                Text(
                    "Cannot register the tray window.",
                    "트레이 창을 등록할 수 없습니다."
                )
            );
            TASKBAR.store(
                RegisterWindowMessageW(w!("TaskbarCreated")),
                Ordering::Relaxed,
            );
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.lpszClassName,
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            ensure!(
                !hwnd.is_null(),
                Text(
                    "Cannot create the tray window.",
                    "트레이 창을 만들 수 없습니다."
                )
            );
            let icon = LoadIconW(module, std::ptr::without_provenance::<u16>(1));
            Ok(Some(Self {
                hwnd,
                _instance: instance,
                icon,
                active: HashSet::new(),
                suspended: false,
            }))
        }
    }

    pub fn next(&self) -> Result<Option<MSG>> {
        let mut msg = MSG::default();
        unsafe {
            loop {
                match GetMessageW(&mut msg, null_mut(), 0, 0) {
                    -1 => {
                        return Err(std::io::Error::last_os_error()).context(Text(
                            "Windows message loop failed.",
                            "Windows 메시지를 처리할 수 없습니다.",
                        ));
                    }
                    0 => return Ok(None),
                    _ => {}
                }
                if msg.hwnd == self.hwnd {
                    if msg.message == RELAY {
                        msg.message = msg.wParam as u32;
                        if msg.message != TRAY {
                            msg.wParam = msg.lParam as usize;
                        }
                        return Ok(Some(msg));
                    }
                    if matches!(
                        msg.message,
                        WM_HOTKEY
                            | WM_CLOSE
                            | WM_ENDSESSION
                            | WM_POWERBROADCAST
                            | WM_TIMER
                            | TRAY
                            | OPEN
                            | WAKE
                            | SHELL_READY
                    ) {
                        return Ok(Some(msg));
                    }
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            ..Default::default()
        }
    }
    pub fn install_icon(&self) -> bool {
        let mut data = self.data();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = TRAY;
        data.hIcon = self.icon;
        fill(&mut data.szTip, "Delete Newline 4.0");
        unsafe {
            Shell_NotifyIconW(NIM_ADD, &data) != 0 || Shell_NotifyIconW(NIM_MODIFY, &data) != 0
        }
    }
    pub fn menu(&self, s: &Settings) -> Option<TrayAction> {
        let menu = Popup::tray(s)?;
        unsafe {
            let mut p = POINT::default();
            if GetCursorPos(&mut p) == 0 {
                return None;
            }
            SetForegroundWindow(self.hwnd);
            let action = TrackPopupMenu(
                menu.0,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                p.x,
                p.y,
                0,
                self.hwnd,
                null(),
            );
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            TrayAction::from_id(action as usize)
        }
    }
    pub fn recover_later(&self) {
        unsafe {
            SetTimer(self.hwnd, 1, 2000, None);
        }
    }
    pub fn recover(&mut self, s: &Settings) {
        unsafe {
            KillTimer(self.hwnd, 1);
        }
        self.release();
        self.sync(s);
        self.install_icon();
    }
    fn register(&mut self, key: Key) -> bool {
        if self.active.contains(&key) {
            return true;
        }
        if key.allowed()
            && unsafe { RegisterHotKey(self.hwnd, key.id(), key.native_mods(), key.key) != 0 }
        {
            self.active.insert(key);
            true
        } else {
            false
        }
    }
    pub fn reserve(&mut self, key: Key, settings: &Settings) -> Result<()> {
        ensure!(
            self.register(key),
            Formatted(format!(
                "{} · {}",
                key.display(),
                settings.l(
                    "Shortcut unavailable. Choose a different combination.",
                    "등록할 수 없는 단축키입니다. 다른 조합을 선택하세요."
                )
            ))
        );
        Ok(())
    }
    fn release(&mut self) {
        for k in self.active.drain() {
            unsafe {
                UnregisterHotKey(self.hwnd, k.id());
            }
        }
    }
    pub fn suspend(&mut self, s: &Settings, yes: bool) {
        self.suspended = yes;
        self.sync(s);
    }
    pub fn sync(&mut self, s: &Settings) {
        if self.suspended {
            self.release();
            return;
        }
        let wanted = s
            .profiles
            .iter()
            .map(|p| p.hotkey)
            .filter(|k| k.assigned() && k.allowed())
            .collect::<HashSet<_>>();
        self.active.retain(|key| {
            if wanted.contains(key) {
                true
            } else {
                unsafe {
                    UnregisterHotKey(self.hwnd, key.id());
                }
                false
            }
        });
        for key in wanted {
            self.register(key);
        }
    }
    pub fn failed(&self, key: Key) -> bool {
        key.assigned() && (!key.allowed() || !self.suspended && !self.active.contains(&key))
    }
    pub fn lookup(&self, s: &Settings, id: i32) -> Option<Arc<Profile>> {
        s.profiles
            .iter()
            .find(|p| p.hotkey.id() == id && self.active.contains(&p.hotkey))
            .cloned()
    }
}
impl Drop for Window {
    fn drop(&mut self) {
        self.release();
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &self.data());
            DestroyWindow(self.hwnd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_notification_submenu_selects_one_mode_in_either_language() {
        // Inspect the actual HMENUs without displaying or activating a window.
        for (language, labels) in [
            ("ko-KR", ["끔", "알림만", "소리 포함"]),
            ("en-US", ["Off", "Silent", "With sound"]),
        ] {
            let mut s = Settings {
                language: language.into(),
                ..Default::default()
            };
            let modes = [
                NotificationMode::Off,
                NotificationMode::Silent,
                NotificationMode::Sound,
            ];
            for chosen in modes {
                s.set_notification_mode(chosen);
                let menu = Popup::tray(&s).unwrap();
                unsafe {
                    let sub = GetSubMenu(menu.0, 1);
                    assert_eq!(GetMenuItemCount(sub), 3);
                    for (index, mode) in modes.into_iter().enumerate() {
                        let mut label = [0u16; 32];
                        let length = GetMenuStringW(
                            sub,
                            index as u32,
                            label.as_mut_ptr(),
                            label.len() as i32,
                            MF_BYPOSITION,
                        );
                        assert_eq!(
                            String::from_utf16_lossy(&label[..length as usize]),
                            labels[index]
                        );
                        let id = GetMenuItemID(sub, index as i32);
                        assert!(
                            matches!(TrayAction::from_id(id as usize), Some(TrayAction::Notifications(m)) if m == mode)
                        );
                        assert_eq!(
                            GetMenuState(sub, id, MF_BYCOMMAND) & MF_CHECKED != 0,
                            chosen == mode
                        );
                    }
                    drop(menu);
                    assert_eq!(IsMenu(sub), 0);
                }
            }
        }
        assert!(TrayAction::from_id(0).is_none());
    }
}
