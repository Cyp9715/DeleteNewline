#![windows_subsystem = "windows"]

mod model;
mod platform;
mod protocol;
mod view;

use gpui::*;
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{InputEvent, InputState},
};
use model::Selection;
use protocol::{Group, Profile, Response, Rule, Sender, Settings};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

type Field = Entity<InputState>;
type Cx<'a> = Context<'a, Editor>;

struct Form {
    id: u64,
    name: Field,
    note: Field,
    input: Field,
    output: Field,
    rules: Vec<(Field, Field)>,
    result: String,
    error: Option<String>,
    preview_seq: Option<u64>,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Grid,
    Detail,
    Settings,
}

enum Popup {
    Group { id: String, name: Field },
    Move,
    Context(Point<Pixels>),
}

struct Editor {
    sender: Sender,
    settings: Settings,
    profiles: Vec<Profile>,
    form: Option<Form>,
    selection: Selection,
    page: Page,
    groups: Vec<Group>,
    current_group: Option<String>,
    popup: Option<Popup>,
    grid_scroll: ScrollHandle,
    port: Field,
    recording: bool,
    root: FocusHandle,
    recorder: FocusHandle,
    logo: Arc<Image>,
    seq: u64,
    saving: Option<(u64, u64)>,
    after_save: Option<Page>,
    dirty: bool,
    closing: bool,
    debounce: Option<Task<()>>,
    notice: Option<(String, bool)>,
    clear_notice: Option<Task<()>>,
    // Used when the user changes profiles. The new editor always starts at its top.
    scroll: ScrollHandle,
}

fn field(
    value: &str,
    placeholder: &'static str,
    multiline: bool,
    window: &mut Window,
    cx: &mut Cx,
) -> Field {
    cx.new(|cx| {
        let state = InputState::new(window, cx).placeholder(placeholder);
        let state = if multiline {
            state.multi_line(true).rows(12).soft_wrap(true)
        } else {
            state
        };
        state.default_value(value.to_owned())
    })
}

fn editable(
    value: &str,
    placeholder: &'static str,
    multiline: bool,
    window: &mut Window,
    cx: &mut Cx,
) -> Field {
    let state = field(value, placeholder, multiline, window, cx);
    cx.subscribe_in(&state, window, |this, _, evt, _, cx| {
        if matches!(evt, InputEvent::Change) {
            this.changed(cx);
        }
    })
    .detach();
    state
}

fn rule_fields(rule: &Rule, ko: bool, window: &mut Window, cx: &mut Cx) -> (Field, Field) {
    (
        editable(
            &rule.pattern,
            if ko { "찾을 패턴" } else { "Pattern" },
            false,
            window,
            cx,
        ),
        editable(
            &rule.replacement,
            if ko { "바꿀 내용" } else { "Replacement" },
            false,
            window,
            cx,
        ),
    )
}

impl Editor {
    fn new(
        sender: Sender,
        inbox: async_channel::Receiver<Response>,
        window: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        let root = cx.focus_handle();
        window.focus(&root);
        let recorder = cx.focus_handle();
        let port = field("", "39333", false, window, cx);
        cx.subscribe_in(&port, window, |s, _, e, w, cx| {
            if matches!(e, InputEvent::Blur) {
                s.commit_port(cx);
            }
            if matches!(e, InputEvent::PressEnter { .. }) {
                w.focus(&s.root);
            }
        })
        .detach();
        cx.observe_window_activation(window, |s, w, _| s.record_state(w))
            .detach();
        cx.observe_window_appearance(window, |s, w, cx| {
            if s.settings.theme == "Default" {
                s.apply_theme(w, cx);
            }
        })
        .detach();
        cx.on_blur(&recorder, window, |s, w, cx| s.stop_recording(w, cx))
            .detach();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, app| {
            weak.update(app, |s, cx| s.close(cx)).is_err()
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(message) = inbox.recv().await {
                if cx
                    .update(|w, app| this.update(app, |s, cx| s.receive(message, w, cx)))
                    .is_err()
                {
                    break;
                }
            }
            let _ = cx.update(|_, app| app.quit());
        })
        .detach();
        Self {
            sender,
            settings: Settings::default(),
            profiles: Vec::new(),
            form: None,
            selection: Selection::default(),
            page: Page::Grid,
            groups: Vec::new(),
            current_group: None,
            popup: None,
            grid_scroll: ScrollHandle::new(),
            port,
            recording: false,
            root,
            recorder,
            logo: Arc::new(Image::from_bytes(
                ImageFormat::Png,
                include_bytes!(
                    "../Delete Newline/Assets/Square44x44Logo.altform-unplated_targetsize-256.png"
                )
                .to_vec(),
            )),
            seq: 0,
            saving: None,
            after_save: None,
            dirty: false,
            closing: false,
            debounce: None,
            notice: None,
            clear_notice: None,
            scroll: ScrollHandle::new(),
        }
    }

    fn l(&self, english: &'static str, korean: &'static str) -> &'static str {
        if self.settings.ko { korean } else { english }
    }

    fn send(&self, value: Value) {
        let _ = self.sender.send(value);
    }

    fn apply_theme(&self, w: &mut Window, cx: &mut Cx) {
        let mode = match self.settings.theme.as_str() {
            "Dark" => ThemeMode::Dark,
            "Light" => ThemeMode::Light,
            _ => w.appearance().into(),
        };
        Theme::change(mode, Some(w), cx);
        let theme = Theme::global_mut(cx);
        theme.font_family = "Segoe UI".into();
        theme.font_size = px(14.);
        theme.radius = px(7.);
        view::tune_theme(theme);
    }

    fn message(&mut self, text: impl Into<String>, is_error: bool, cx: &mut Cx) {
        self.notice = Some((text.into(), is_error));
        self.clear_notice = None;
        if !is_error {
            self.clear_notice = Some(cx.spawn(async move |this, cx| {
                Timer::after(Duration::from_secs(3)).await;
                let _ = this.update(cx, |s, cx| {
                    s.notice = None;
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    fn receive(&mut self, event: Response, w: &mut Window, cx: &mut Cx) {
        match event {
            Response::State {
                profiles,
                groups,
                settings,
                focus,
            } => {
                let first = self.settings.port == 0;
                let port_changed = first
                    || settings.port != self.settings.port
                    || settings.mcp != self.settings.mcp;
                let theme_changed = first || settings.theme != self.settings.theme;
                let old_index = self
                    .form
                    .as_ref()
                    .and_then(|f| self.profiles.iter().position(|p| p.id == f.id))
                    .unwrap_or(0);
                self.settings = settings;
                self.groups = groups;
                if self
                    .current_group
                    .as_ref()
                    .is_some_and(|id| !self.groups.iter().any(|g| g.id == *id))
                {
                    self.current_group = None;
                    self.selection = Selection::default();
                    self.grid_scroll.set_offset(point(px(0.), px(0.)));
                }
                if theme_changed {
                    self.apply_theme(w, cx);
                }
                platform::topmost(w, self.settings.top);
                if port_changed {
                    self.reset_port(w, cx);
                }
                let current = self.form.as_ref().map(|f| f.id);
                self.profiles = profiles;
                self.selection.ids.retain(|id| {
                    self.profiles
                        .iter()
                        .any(|p| p.id == *id && p.group == self.current_group)
                });
                if let Some(id) = focus {
                    self.grid_scroll.scroll_to_bottom();
                    self.open(id, w, cx);
                    if let Some(form) = &self.form {
                        let name = form.name.clone();
                        name.update(cx, |s, cx| s.focus(w, cx));
                        w.on_next_frame(move |w, cx| {
                            if name.read(cx).focus_handle(cx).is_focused(w) {
                                w.dispatch_action(Box::new(gpui_component::input::SelectAll), cx);
                            }
                        });
                    }
                } else if self.page == Page::Detail
                    && !self.profiles.iter().any(|p| Some(p.id) == current)
                {
                    if (self.dirty || self.saving.is_some()) && current.is_some() {
                        self.message(self.l("This profile changed externally. Copy your edits or reload.", "다른 곳에서 변경한 프로필입니다. 편집 내용을 복사하거나 새로 고치세요."),true,cx);
                    } else if let Some(p) = self
                        .profiles
                        .get(old_index.min(self.profiles.len().saturating_sub(1)))
                    {
                        self.select_one(p.id, w, cx);
                    } else {
                        self.form = None;
                        self.page = Page::Grid;
                        self.selection = Selection::default();
                    }
                }
            }
            Response::Saved { id, seq } => {
                if self.saving == Some((id, seq)) {
                    self.saving = None;
                    if self.dirty && (self.closing || self.after_save.is_some()) {
                        self.flush(cx);
                    } else if self.closing {
                        self.send(json!({"op":"close"}));
                    } else if let Some(page) = self.after_save.take() {
                        self.navigate(page, w, cx);
                    }
                }
            }
            Response::Preview {
                id,
                seq,
                output,
                error,
            } => {
                if self.seq != seq {
                    return;
                }
                if let Some(form) = &mut self.form
                    && form.id == id
                {
                    form.preview_seq = Some(seq);
                    form.error = error;
                    form.result = output.unwrap_or_default();
                    let display = form.result.replace("\r\n", "\n").replace('\r', "\n");
                    form.output.update(cx, |s, cx| s.set_value(display, w, cx));
                }
            }
            Response::Info { message } => self.message(message, false, cx),
            Response::Error { message, seq } => {
                if seq.is_some() && seq == self.saving.map(|(_, n)| n) {
                    self.saving = None;
                    self.dirty = true;
                    self.closing = false;
                    self.after_save = None;
                }
                self.message(message, true, cx);
            }
            Response::Shutdown => self.close(cx),
            Response::Closed => {
                if self.closing {
                    w.remove_window();
                }
            }
            Response::Activate => platform::activate(w),
        }
        cx.notify();
    }

    fn select_one(&mut self, id: u64, w: &mut Window, cx: &mut Cx) {
        self.selection.single(id);
        self.load_form(id, w, cx);
    }

    fn load_form(&mut self, id: u64, w: &mut Window, cx: &mut Cx) {
        if self.form.as_ref().is_some_and(|f| f.id == id) {
            return;
        }
        let Some(p) = self.profiles.iter().find(|p| p.id == id) else {
            return;
        };
        self.form = Some(Form {
            id,
            name: editable(&p.name, self.l("Profile name", "프로필 이름"), false, w, cx),
            note: editable(&p.note, self.l("Optional", "선택 사항"), false, w, cx),
            input: editable(
                &p.input,
                self.l("Type or paste text", "텍스트를 입력하거나 붙여넣으세요"),
                true,
                w,
                cx,
            ),
            output: field("", "", true, w, cx),
            rules: p
                .rules
                .iter()
                .map(|r| rule_fields(r, self.settings.ko, w, cx))
                .collect(),
            result: String::new(),
            error: None,
            preview_seq: None,
        });
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.seq += 1;
        self.send(json!({"op":"preview","id":id,"seq":self.seq}));
        cx.notify();
    }

    fn visible(&self) -> Vec<u64> {
        self.profiles
            .iter()
            .filter(|p| p.group == self.current_group)
            .map(|p| p.id)
            .collect()
    }

    fn enter_group(&mut self, group: Option<String>, w: &mut Window, cx: &mut Cx) {
        self.current_group = group;
        self.selection = Selection::default();
        self.grid_scroll.set_offset(point(px(0.), px(0.)));
        self.navigate(Page::Grid, w, cx);
    }

    fn choose(&mut self, id: u64, m: Modifiers, w: &mut Window, cx: &mut Cx) {
        self.flush(cx);
        self.page = Page::Grid;
        self.stop_recording(w, cx);
        w.focus(&self.root);
        self.selection
            .select(&self.visible(), id, m.control, m.shift);
        cx.notify();
    }

    fn navigate(&mut self, page: Page, w: &mut Window, cx: &mut Cx) {
        self.flush(cx);
        self.stop_recording(w, cx);
        w.focus(&self.root);
        self.popup = None;
        if self.page == Page::Detail && page != Page::Detail && self.saving.is_some() {
            self.after_save = Some(page);
            return;
        }
        self.page = page;
        if page != Page::Detail && self.saving.is_none() {
            self.form = None;
        }
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn edit_selection(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.selection.ids.len() == 1
            && let Some(id) = self.selection.ids.first().copied()
        {
            self.open(id, w, cx);
        }
    }

    fn open(&mut self, id: u64, w: &mut Window, cx: &mut Cx) {
        self.navigate(Page::Detail, w, cx);
        self.select_one(id, w, cx);
    }

    fn changed(&mut self, cx: &mut Cx) {
        self.seq += 1;
        self.dirty = true;
        self.debounce = Some(cx.spawn(async move |this, cx| {
            Timer::after(Duration::from_millis(200)).await;
            let _ = this.update(cx, |s, cx| s.flush(cx));
        }));
        cx.notify();
    }

    fn flush(&mut self, cx: &mut Cx) {
        if !self.dirty {
            return;
        }
        let Some(f) = &self.form else {
            return;
        };
        let id = f.id;
        let value = |field: &Field| field.read(cx).value().to_string();
        let name = value(&f.name);
        let note = value(&f.note);
        let input = value(&f.input);
        let rules: Vec<_> = f
            .rules
            .iter()
            .map(|(a, b)| Rule {
                pattern: value(a),
                replacement: value(b),
            })
            .collect();
        self.send(json!({"op":"edit", "id":id, "name":name, "note":note, "input":input, "rules":rules, "seq":self.seq}));
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == id) {
            p.name = name;
            p.note = note;
            p.input = input;
            p.rules = rules;
        }
        self.saving = Some((id, self.seq));
        self.dirty = false;
        cx.notify();
    }

    fn close(&mut self, cx: &mut Cx) {
        if self.closing {
            return;
        }
        self.closing = true;
        self.flush(cx);
        if self.saving.is_none() {
            self.send(json!({"op":"close"}));
        }
    }

    fn record_state(&self, window: &Window) {
        self.send(
            json!({"op":"record","active":window.is_window_active(),"recording":self.recording}),
        );
    }

    fn stop_recording(&mut self, w: &Window, cx: &mut Cx) {
        if self.recording {
            self.recording = false;
            self.record_state(w);
            cx.notify();
        }
    }

    fn set_shortcut(&mut self, key: u32, modifiers: u32, w: &mut Window, cx: &mut Cx) {
        self.stop_recording(w, cx);
        self.flush(cx);
        w.focus(&self.root);
        if let Some(f) = &self.form {
            self.send(json!({"op":"shortcut","id":f.id,"key":key,"modifiers":modifiers}));
        }
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let key = event.keystroke.key.as_str();
        let m = event.keystroke.modifiers;
        if self.popup.is_some() {
            if key == "escape" {
                self.popup = None;
                w.focus(&self.root);
                cx.notify();
            } else if key == "enter" {
                self.submit_group(cx);
            } else {
                return;
            }
        } else if self.recording {
            if key == "escape" {
                self.stop_recording(w, cx);
            } else if let Some(vk) = platform::virtual_key(key) {
                // Windows.System.VirtualKeyModifiers differs from Win32 MOD_*.
                let mods = m.control as u32
                    | (m.alt as u32) << 1
                    | (m.shift as u32) << 2
                    | (m.platform as u32) << 3;
                if mods != 0 {
                    self.set_shortcut(vk, mods, w, cx);
                } else {
                    self.message(
                        self.l(
                            "Include Ctrl, Alt, Shift or Win.",
                            "Ctrl, Alt, Shift, Win 중 하나를 함께 누르세요.",
                        ),
                        false,
                        cx,
                    );
                }
            }
        } else if key == "escape" {
            if self.page == Page::Grid {
                if self.selection.ids.is_empty() && self.current_group.is_some() {
                    self.enter_group(None, w, cx);
                } else {
                    self.selection = Selection::default();
                }
            } else {
                self.navigate(Page::Grid, w, cx);
            }
            self.notice = None;
            cx.notify();
        } else if key == "enter"
            && self.root.is_focused(w)
            && self.page == Page::Grid
            && self.selection.ids.len() == 1
        {
            self.edit_selection(w, cx);
        } else if key == "delete"
            && self.root.is_focused(w)
            && self.page == Page::Grid
            && !self.selection.ids.is_empty()
        {
            self.delete(w, cx);
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn delete(&mut self, w: &mut Window, cx: &mut Cx) {
        let mut ids = self.selection.ids.clone();
        if ids.is_empty()
            && let Some(f) = &self.form
        {
            ids.insert(f.id);
        }
        if ids.is_empty() {
            return;
        }
        self.flush(cx);
        let title = if self.settings.ko {
            format!("프로필 {}개를 삭제할까요?", ids.len())
        } else {
            format!("Delete {} profile(s)?", ids.len())
        };
        let answer = w.prompt(
            PromptLevel::Warning,
            &title,
            None,
            &[
                PromptButton::ok(self.l("Delete", "삭제")),
                PromptButton::cancel(self.l("Cancel", "취소")),
            ],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update(cx, |s, _| s.send(json!({"op":"delete","ids":ids})));
            }
        })
        .detach();
    }

    fn commit_port(&mut self, cx: &mut Cx) {
        if self.settings.mcp {
            return;
        }
        let text = self.port.read(cx).value();
        match text.trim().parse::<u16>() {
            Ok(port) if port != 0 => {
                if port != self.settings.port {
                    self.setting("McpPort", json!(port));
                }
            }
            _ => self.message(
                self.l(
                    "Enter a port between 1 and 65535.",
                    "1부터 65535 사이의 포트를 입력하세요.",
                ),
                true,
                cx,
            ),
        }
    }

    fn reset_port(&self, w: &mut Window, cx: &mut Cx) {
        let text = self.settings.port.to_string();
        self.port.update(cx, |s, cx| s.set_value(text, w, cx));
    }

    fn setting(&self, key: &str, value: Value) {
        self.send(json!({"op":"setting","key":key,"value":value}));
    }

    fn pick(&mut self, import: bool, w: &mut Window, cx: &mut Cx) {
        self.flush(cx);
        if import {
            let files = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            });
            cx.spawn_in(w, async move |this, cx| {
                if let Ok(Ok(Some(paths))) = files.await
                    && let Some(path) = paths.first()
                {
                    let Ok(Ok(answer)) = cx.update(|w, app| {
                        this.update(app, |s, cx| {
                            w.prompt(
                                PromptLevel::Warning,
                                s.l("Import?", "가져올까요?"),
                                Some(s.l(
                                    "This can replace profiles and enable the local MCP server.",
                                    "프로필이 교체되거나 로컬 MCP 서버가 켜질 수 있습니다.",
                                )),
                                &[
                                    PromptButton::ok(s.l("Import", "가져오기")),
                                    PromptButton::cancel(s.l("Cancel", "취소")),
                                ],
                                cx,
                            )
                        })
                    }) else {
                        return;
                    };
                    if answer.await == Ok(0) {
                        let _ = this.update(cx, |s, _| s.send(json!({"op":"import","path":path})));
                    }
                }
            })
            .detach();
        } else {
            let dir = std::path::PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default());
            let file = cx.prompt_for_new_path(&dir, Some("DeleteNewline-Settings.json"));
            cx.spawn(async move |this, cx| {
                if let Ok(Ok(Some(mut path))) = file.await {
                    if path.extension().is_none() {
                        path.set_extension("json");
                    }
                    let _ = this.update(cx, |s, _| s.send(json!({"op":"export","path":path})));
                }
            })
            .detach();
        }
    }
}

fn main() {
    let (sender, inbox) = protocol::connect();
    Application::new().run(move |cx| {
        gpui_component::init(cx);
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(920.), px(628.)), cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("Delete Newline 4.0".into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(480.), px(410.))),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            let editor = cx.new(|cx| Editor::new(sender, inbox, window, cx));
            cx.new(|cx| Root::new(editor, window, cx))
        })
        .expect("Cannot create the GPUI window");
        cx.activate(true);
    });
}
