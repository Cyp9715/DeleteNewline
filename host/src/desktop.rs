//! The native message thread is the only settings writer. Agent reads
//! retain immutable snapshots while the editor and hotkeys keep responding.
use crate::{
    agent,
    clipboard::{self, Clipboard, Outcome},
    data::{NotificationMode, Profile, Settings},
    editor,
    editor_process::Editor,
    keys::Key,
    mcp::Server,
    messages::{self, Text},
    os,
    toast::Notice,
    window::{self, TrayAction, Window},
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        mpsc::{self, Receiver, SyncSender},
    },
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

pub enum Event {
    Editor(u64, Value),
    Closed(u64, bool),
    Clipboard(clipboard::Completion),
    Rpc {
        generation: u64,
        name: String,
        args: Value,
        reply: SyncSender<Result<Value>>,
        deadline: Instant,
    },
}
#[derive(Clone)]
pub struct Bus {
    hwnd: usize,
    tx: SyncSender<Event>,
}
impl Bus {
    pub fn post(&self, event: Event) -> Result<()> {
        self.tx
            .send(event)
            .map_err(|_| anyhow::anyhow!("Host stopped"))?;
        ensure!(
            unsafe { PostMessageW(self.hwnd as HWND, window::WAKE, 0, 0) } != 0,
            "Host stopped"
        );
        Ok(())
    }
}
struct Host {
    file: PathBuf,
    settings: Arc<Settings>,
    published: Arc<RwLock<Arc<Settings>>>,
    bus: Bus,
    inbox: Receiver<Event>,
    server: Option<Server>,
    generation: u64,
    editor: Option<Editor>,
    epoch: u64,
    exiting: bool,
    clipboard: Clipboard,
    window: Window,
}
impl Host {
    fn start_server(&self, port: u16, generation: u64) -> Result<Server> {
        let published = self.published.clone();
        let bus = self.bus.clone();
        Server::start(port, move |name, args| {
            let snapshot = published.read().unwrap().clone();
            ensure!(
                snapshot.mcp_enabled() && snapshot.port == port,
                "MCP is disabled."
            );
            if agent::read_only(name) {
                return agent::read(&snapshot, name, args);
            }
            let (reply, rx) = mpsc::sync_channel(1);
            let timeout = Duration::from_secs(10);
            bus.post(Event::Rpc {
                generation,
                name: name.into(),
                args: args.clone(),
                reply,
                deadline: Instant::now() + timeout,
            })?;
            rx.recv_timeout(timeout)
                .context("The settings writer did not respond.")?
        })
        .context(messages::ServerPort(port))
    }
    fn commit(&mut self, mut next: Settings, strict: Option<Key>) -> Result<()> {
        next.validate()?;
        let new_server =
            if next.mcp_enabled() && self.server.as_ref().map(Server::port) != Some(next.port) {
                Some(self.start_server(next.port, self.generation + 1)?)
            } else {
                None
            };
        let startup = next.startup != self.settings.startup;
        if let Some(key) = strict {
            self.window.reserve(key, &next)?;
        }
        let changed = (|| -> Result<()> {
            if startup {
                os::set_startup(next.startup).context(Text(
                    "Could not change the startup setting. Check Startup apps in Windows Settings.",
                    "시작 설정을 변경할 수 없습니다. Windows 설정에서 시작 앱을 확인하세요.",
                ))?;
            }
            next.save(&self.file).context(messages::SAVE)
        })();
        if let Err(e) = changed {
            self.window.sync(&self.settings);
            if startup {
                os::set_startup(self.settings.startup)
                    .context(Text("Could not restore the startup setting. Check Startup apps in Windows Settings.", "시작 설정을 복원할 수 없습니다. Windows 설정에서 시작 앱을 확인하세요."))?;
            }
            return Err(e);
        }
        if !next.mcp_enabled() || new_server.is_some() {
            self.generation += 1;
            self.server = new_server;
        }
        next.revision = uuid::Uuid::new_v4();
        self.settings = Arc::new(next);
        *self.published.write().unwrap() = self.settings.clone();
        self.window.sync(&self.settings);
        Ok(())
    }
    fn shortcut_result(&self, notice: Option<(Arc<Profile>, Outcome)>) {
        let mode = self.settings.notification_mode();
        if mode != NotificationMode::Off
            && !self.exiting
            && let Some((p, outcome)) = notice
        {
            // Delivery is best effort. The transformation has already finished.
            let ko = self.settings.ko();
            let _ = Notice::Shortcut {
                title: outcome.title(ko),
                detail: &outcome.detail(&p, ko),
            }
            .show(mode);
        }
    }
    fn send(&self, value: Value) {
        if let Some(e) = &self.editor {
            e.send(value)
        }
    }
    fn state(&self, focus: Option<u64>) {
        if let Some(e) = &self.editor {
            e.send_state(&self.settings, focus, |k| self.window.failed(k));
        }
    }
    fn show(&mut self, explicit: bool) -> Result<()> {
        if self.editor.is_none() {
            self.epoch += 1;
            self.editor = Some(
                Editor::open(
                    self.bus.clone(),
                    self.epoch,
                    &self.file.with_file_name("Window.json"),
                    &self.settings.theme,
                )
                .context(Text(
                    "Could not open the editor. Check the installation and try again.",
                    "편집기를 열 수 없습니다. 설치 상태를 확인한 후 다시 시도하세요.",
                ))?,
            );
            self.state(None);
        }
        if explicit && let Some(editor) = &self.editor {
            editor.activate();
        }
        Ok(())
    }
    fn preview(&self, a: &Value) -> Result<()> {
        let id = agent::number(a, "id")?;
        let seq = agent::number(a, "seq")?;
        let profile = self.settings.profiles[self.settings.index(id)?].clone();
        if let Some(e) = &self.editor {
            e.preview(seq, profile, self.settings.ko())
                .context(messages::PREVIEW)?;
        }
        Ok(())
    }
    fn handle(&mut self, a: &mut Value) -> Result<()> {
        let op = agent::string(a, "op")?;
        let mut focus = None;
        match op {
            "selection" => {
                let id = agent::number(a, "request")?;
                let Value::String(text) = a["text"].take() else {
                    return Ok(());
                };
                let notice = self.clipboard.editor_selection(id, text, self.bus.clone());
                self.shortcut_result(notice);
                return Ok(());
            }
            "close" => {
                self.send(json!({"kind":"closed"}));
                return Ok(());
            }
            "record" => {
                let suspended = a["active"] == true && a["recording"] == true;
                let failed = self
                    .settings
                    .profiles
                    .iter()
                    .any(|p| self.window.failed(p.hotkey));
                self.window.suspend(&self.settings, suspended);
                if suspended
                    || (!failed
                        && !self
                            .settings
                            .profiles
                            .iter()
                            .any(|p| self.window.failed(p.hotkey)))
                {
                    return Ok(());
                }
            }
            "preview" => return self.preview(a),
            "export" => {
                self.settings.save(Path::new(agent::string(a, "path")?))?;
                self.send(json!({"kind":"info","message":self.settings.l("Settings exported.","설정을 내보냈습니다.")}));
                return Ok(());
            }
            "reload" => {}
            _ => {
                let mut next = (*self.settings).clone();
                let edit = editor::change(&mut next, op, a)?;
                self.commit(next, edit.strict)?;
                focus = edit.focus;
                if op == "edit" {
                    self.send(json!({"kind":"saved","id":a["id"],"seq":a["seq"]}));
                    return self.preview(a);
                }
                if op == "import" {
                    self.send(json!({"kind":"info","message":self.settings.l("Settings imported.","설정을 가져왔습니다.")}));
                }
            }
        }
        self.state(focus);
        if op == "metadata" {
            self.send(json!({"kind":"metadata","id":a["id"]}));
        } else if op == "group" {
            self.send(json!({"kind":"groupsaved","group":a["group"]}));
        }
        Ok(())
    }
    fn change_tool(
        &mut self,
        generation: u64,
        name: &str,
        args: &Value,
        deadline: Instant,
    ) -> Result<Value> {
        ensure!(
            self.generation == generation
                && self.server.is_some()
                && !self.exiting
                && Instant::now() < deadline,
            "Request expired."
        );
        let mut next = (*self.settings).clone();
        let mut response = agent::change(&mut next, name, args)?;
        self.commit(next, None)?;
        self.state(None);
        response["revision"] = json!(self.settings.revision);
        Ok(response)
    }
    fn event(&mut self, event: Event) {
        match event {
            Event::Editor(epoch, mut a) if epoch == self.epoch => {
                if let Err(e) = self.handle(&mut a) {
                    let seq = if a["op"] == "edit" {
                        a["seq"].as_u64()
                    } else {
                        None
                    };
                    let fallback = messages::command(a["op"].as_str().unwrap_or_default());
                    let message = messages::display(&e, self.settings.ko(), fallback);
                    self.send(json!({"kind":"error","message":message,"seq":seq}));
                    if seq.is_none() {
                        self.state(None);
                    }
                    self.exiting = false;
                }
            }
            Event::Closed(epoch, ok) if epoch == self.epoch => {
                self.editor = None;
                self.window.suspend(&self.settings, false);
                if !ok && !self.exiting {
                    let _ = Notice::App(self.settings.l(
                        "The editor closed unexpectedly. Reopen it from the tray.",
                        "편집기가 예기치 않게 닫혔습니다. 트레이에서 다시 열어 주세요.",
                    ))
                    .show(self.settings.notification_mode());
                }
            }
            Event::Rpc {
                generation,
                name,
                args,
                reply,
                deadline,
            } => {
                let response = self.change_tool(generation, &name, &args, deadline);
                let _ = reply.send(response);
            }
            Event::Clipboard(done) => {
                let notice = self.clipboard.complete(done);
                self.shortcut_result(notice);
            }
            _ => {}
        }
    }
    fn exit(&mut self) {
        self.exiting = true;
        self.clipboard.clear();
        self.send(json!({"kind":"shutdown"}));
    }
    fn tray_setting(&mut self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        let mut next = (*self.settings).clone();
        change(&mut next);
        self.commit(next, None)?;
        self.state(None);
        Ok(())
    }
    fn message(&mut self, msg: MSG) -> Result<()> {
        match msg.message {
            window::WAKE => {
                if let Ok(event) = self.inbox.try_recv() {
                    self.event(event)
                }
            }
            window::OPEN => self.show(true)?,
            WM_ENDSESSION if msg.wParam != 0 => {
                self.editor = None;
                self.exit();
            }
            WM_CLOSE => self.exit(),
            WM_HOTKEY if !self.exiting => {
                if let Some(p) = self.window.lookup(&self.settings, msg.wParam as i32) {
                    // Mask Alt/Win before the worker waits for key release.
                    crate::menu_mask::suppress(p.hotkey);
                    let notice = self
                        .clipboard
                        .copy(p, self.editor.as_ref(), self.bus.clone());
                    self.shortcut_result(notice);
                }
            }
            WM_TIMER if msg.wParam == clipboard::RETRY => {
                let notice = self.clipboard.retry();
                self.shortcut_result(notice);
            }
            WM_POWERBROADCAST => {
                self.clipboard.clear();
                if matches!(
                    msg.wParam as u32,
                    PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND
                ) {
                    self.window.recover_later();
                }
            }
            WM_TIMER if msg.wParam == 1 => {
                self.clipboard.clear();
                self.window.recover(&self.settings);
                self.state(None);
            }
            window::SHELL_READY => {
                self.window.install_icon();
            }
            window::TRAY if msg.lParam as u32 == WM_LBUTTONDBLCLK => self.show(true)?,
            window::TRAY if msg.lParam as u32 == WM_RBUTTONUP => {
                match self.window.menu(&self.settings) {
                    Some(TrayAction::Open) => self.show(true)?,
                    Some(TrayAction::Notifications(mode)) => {
                        self.tray_setting(|s| s.set_notification_mode(mode))?;
                    }
                    Some(TrayAction::ToggleMcp) => {
                        self.tray_setting(|s| s.set_mcp(!s.mcp_enabled()))?
                    }
                    Some(TrayAction::Exit) => self.exit(),
                    None => {}
                }
            }
            _ => {}
        }
        Ok(())
    }
}
fn open_on_launch(settings: &Settings, explicit: bool, tray_available: bool) -> bool {
    // A Start menu launch always opens the editor. Never leave the user
    // with a hidden host if Explorer could not create the tray icon.
    explicit || !settings.start_on_tray || !tray_available
}

pub fn run(dir: &Path, show: bool) -> Result<()> {
    let Some(window) = Window::new(dir)? else {
        return Ok(());
    };
    let file = dir.join("Settings.json");
    let (mut settings, dirty) = Settings::load(&file, true)?;
    settings.startup = os::startup().unwrap_or(false);
    if dirty {
        settings.save(&file).context(messages::SAVE)?;
    }
    // A failed skill refresh must not block hotkeys or the editor.
    let _ = crate::skills::maintain(dir);
    let (tx, inbox) = mpsc::sync_channel(128);
    let bus = Bus {
        hwnd: window.hwnd as usize,
        tx,
    };
    settings.revision = uuid::Uuid::new_v4();
    let settings = Arc::new(settings);
    let published = Arc::new(RwLock::new(settings.clone()));
    let clipboard = Clipboard::new(window.hwnd);
    let mut host = Host {
        window,
        file,
        settings,
        published,
        bus,
        inbox,
        server: None,
        generation: 1,
        editor: None,
        epoch: 0,
        exiting: false,
        clipboard,
    };
    host.window.sync(&host.settings);
    let icon = host.window.install_icon();
    if host.settings.mcp_enabled() {
        match host.start_server(host.settings.port, host.generation) {
            Ok(server) => host.server = Some(server),
            Err(e) => {
                Arc::make_mut(&mut host.settings).mcp_unavailable = true;
                *host.published.write().unwrap() = host.settings.clone();
                let error = messages::display(&e, host.settings.ko(), messages::REQUEST);
                let retry = host.settings.l(
                    "MCP will retry on next launch.",
                    "다음 실행 시 MCP 연결을 다시 시도합니다.",
                );
                let _ = Notice::App(&format!("{error} {retry}"))
                    .show(host.settings.notification_mode());
            }
        }
    }
    if open_on_launch(&host.settings, show, icon) {
        host.show(show)?;
    }
    if host
        .settings
        .profiles
        .iter()
        .any(|p| host.window.failed(p.hotkey))
    {
        let _ = Notice::App(host.settings.l(
            "Some shortcuts could not be registered.",
            "일부 단축키를 등록할 수 없습니다.",
        ))
        .show(host.settings.notification_mode());
    }
    while let Some(msg) = host.window.next()? {
        if let Err(e) = host.message(msg) {
            let _ = Notice::App(&messages::display(
                &e,
                host.settings.ko(),
                messages::REQUEST,
            ))
            .show(host.settings.notification_mode());
        }
        if host.exiting && host.editor.is_none() {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launch_respects_tray_preference_unless_opened_explicitly_or_tray_is_unavailable() {
        let mut settings = Settings::default();
        assert!(open_on_launch(&settings, false, true));
        settings.start_on_tray = true;
        assert!(!open_on_launch(&settings, false, true));
        assert!(open_on_launch(&settings, true, true));
        assert!(open_on_launch(&settings, false, false));
    }
}
