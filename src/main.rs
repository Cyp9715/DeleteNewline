#![windows_subsystem = "windows"]

mod countdown;
mod fluent;
mod icons;
mod model;
mod platform;
mod protocol;
mod view;

use gpui::*;
use gpui_component::{
    Root, Theme, ThemeMode,
    input::{InputEvent, InputState, TextareaState},
};
use model::{CardId, Selection};
use protocol::{Group, Profile, Response, Rule, Sender, Settings};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};

type Field = Entity<InputState>;
type Cx<'a> = Context<'a, Editor>;

struct Form {
    id: u64,
    regex_name: String,
    description: String,
    input: Entity<TextareaState>,
    output: Entity<TextareaState>,
    rules: Vec<(Field, Field)>,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Grid,
    Detail,
    Settings,
}

#[derive(Clone, Copy, PartialEq)]
enum ToastKind {
    Success,
    Warning,
    Error,
    Preview,
    Recovery,
}

enum Visit {
    Group(String, Pixels),
    Profile(u64, Pixels),
    Settings(Pixels),
}

enum DragOrigin {
    Cards(model::CardDrag),
    Rule(usize),
}

enum Popup {
    Metadata {
        target: CardId,
        original: (String, String, Option<String>),
        name: Field,
        description: Entity<TextareaState>,
        group_id: Option<String>,
        choices: Option<ScrollHandle>,
        submitting: bool,
    },
    Confirm {
        heading: String,
        detail: &'static str,
        label: &'static str,
        command: Value,
    },
    Move(ScrollHandle),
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
    input_menu: Option<view::InputMenu>,
    dragging: Option<DragOrigin>,
    grid_scroll: ScrollHandle,
    port: Field,
    recording: Option<platform::ShortcutRecorder>,
    root: FocusHandle,
    recorder: FocusHandle,
    logo: Arc<Image>,
    seq: u64,
    saving: Option<(u64, u64)>,
    after_save: Option<Page>,
    dirty: bool,
    closing: bool,
    debounce: Option<Task<()>>,
    toast: Option<(Entity<view::Toast>, ToastKind)>,
    clear_toast: Option<Task<()>>,
    forward: Vec<Visit>,
    root_offset: Pixels,
    // Used when the user changes profiles. The new editor always starts at its top.
    scroll: ScrollHandle,
}

fn field(value: &str, placeholder: &'static str, window: &mut Window, cx: &mut Cx) -> Field {
    cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(placeholder)
            .default_value(value.to_owned())
    })
}

fn watch_changes<T: EventEmitter<InputEvent> + 'static>(
    state: &Entity<T>,
    window: &mut Window,
    cx: &mut Cx,
) {
    cx.subscribe_in(state, window, |this, _, evt, _, cx| {
        if matches!(evt, InputEvent::Change) {
            this.changed(cx);
        }
    })
    .detach();
}

fn rule_fields(rule: &Rule, window: &mut Window, cx: &mut Cx) -> (Field, Field) {
    let pattern = field(&rule.pattern, "", window, cx);
    let replacement = field(&rule.replacement, "", window, cx);
    watch_changes(&pattern, window, cx);
    watch_changes(&replacement, window, cx);
    (pattern, replacement)
}

impl Editor {
    fn new(
        sender: Sender,
        inbox: async_channel::Receiver<Response>,
        window: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        platform::install_resize_frame(window);
        let root = cx.focus_handle();
        window.focus(&root, cx);
        let recorder = cx.focus_handle();
        let port = field("", "39333", window, cx);
        cx.subscribe_in(&port, window, |s, _, e, w, cx| {
            if matches!(e, InputEvent::Blur) {
                s.commit_port(cx);
            }
            if matches!(e, InputEvent::PressEnter { .. }) {
                w.focus(&s.root, cx);
            }
        })
        .detach();
        cx.observe_window_activation(window, |s, w, cx| {
            if !w.is_window_active() {
                s.input_menu = None;
                cx.stop_active_drag(w);
                if s.recording.is_some() {
                    s.stop_recording(w, cx);
                    return;
                }
            }
            s.record_state(w)
        })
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
        // Match the host's saved preference on the first frame, before the
        // initial settings and profile list arrive over the pipe.
        let editor = Self {
            sender,
            settings: Settings {
                theme: std::env::var("DELETE_NEWLINE_THEME").unwrap_or_else(|_| "Dark".into()),
                ..Default::default()
            },
            profiles: Vec::new(),
            form: None,
            selection: Selection::default(),
            page: Page::Grid,
            groups: Vec::new(),
            current_group: None,
            popup: None,
            input_menu: None,
            dragging: None,
            grid_scroll: ScrollHandle::new(),
            port,
            recording: None,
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
            toast: None,
            clear_toast: None,
            forward: Vec::new(),
            root_offset: px(0.),
            scroll: ScrollHandle::new(),
        };
        editor.apply_theme(window, cx);
        editor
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
        theme.radius = px(6.);
        let dark = theme.mode.is_dark();
        // The input element paints its own text, including placeholders and
        // read-only results. Keep these in sync with the page palette.
        if !dark {
            theme.foreground = rgb(fluent::NEUTRAL_FOREGROUND_1).into();
            theme.muted_foreground = rgb(fluent::NEUTRAL_FOREGROUND_3).into();
        }
        let color = |light, night| Hsla::from(rgb(if dark { night } else { light }));
        theme.background = color(fluent::NEUTRAL_BACKGROUND_2, 0x303030);
        theme.muted = color(fluent::NEUTRAL_BACKGROUND_3, 0x2b2b2b);
        theme.input = color(fluent::NEUTRAL_STROKE_ACCESSIBLE, 0x484848);
        theme.ring = color(fluent::BRAND_BACKGROUND, 0x60cdff);
        theme.scrollbar_thumb = color(fluent::NEUTRAL_FOREGROUND_3, 0x858585);
        theme.scrollbar_thumb_hover = color(fluent::NEUTRAL_FOREGROUND_2, 0xb4b4b4);
    }

    fn dismiss_toast(&mut self, cx: &mut Cx) {
        self.clear_toast = None;
        self.toast = None;
        cx.notify();
    }

    fn notify_user(&mut self, text: impl Into<String>, kind: ToastKind, cx: &mut Cx) {
        let started = std::time::Instant::now();
        let toast = view::Toast::new(text.into(), kind, started, self.settings.ko, cx);
        self.toast = Some((toast.clone(), kind));
        // Redraw only the small notification during its lifetime. Dropping a
        // superseded task also cancels its wakeup and prevents a stale close.
        self.clear_toast = Some(cx.spawn(async move |this, cx| {
            loop {
                let left = countdown::LIFETIME.saturating_sub(started.elapsed());
                if left.is_zero() {
                    break;
                }
                cx.background_executor()
                    .timer(left.min(Duration::from_millis(countdown::STEP_MS.into())))
                    .await;
                toast.update(cx, |_, cx| cx.notify());
            }
            let _ = this.update(cx, |s, cx| {
                if s.toast.as_ref().is_some_and(|(active, _)| *active == toast) {
                    s.toast = None;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    fn focused_selection(&self, w: &Window, cx: &Cx) -> Option<SharedString> {
        if !w.is_window_active() || self.closing {
            return None;
        }
        let line = |field: &Field| {
            field
                .focus_handle(cx)
                .is_focused(w)
                .then(|| field.read(cx).selected_value())
        };
        let area = |field: &Entity<TextareaState>| {
            field
                .focus_handle(cx)
                .is_focused(w)
                .then(|| field.read(cx).selected_value())
        };
        if let Some(popup) = &self.popup {
            return match popup {
                Popup::Metadata {
                    name, description, ..
                } => line(name).or_else(|| area(description)),
                _ => None,
            };
        }
        match self.page {
            Page::Detail => {
                let f = self.form.as_ref()?;
                area(&f.input).or_else(|| area(&f.output)).or_else(|| {
                    f.rules
                        .iter()
                        .find_map(|(a, b)| line(a).or_else(|| line(b)))
                })
            }
            Page::Settings => line(&self.port),
            Page::Grid => None,
        }
    }

    fn receive(&mut self, event: Response, w: &mut Window, cx: &mut Cx) {
        match event {
            Response::Selection { request } => {
                let text = self.focused_selection(w, cx).unwrap_or_default();
                self.send(json!({"op":"selection","request":request,"text":text.as_ref()}));
                return;
            }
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
                let theme_changed = settings.theme != self.settings.theme;
                if first || settings.ko != self.settings.ko {
                    gpui_component::set_locale(if settings.ko { "ko" } else { "en" });
                }
                let topmost_changed = settings.top != self.settings.top;
                self.settings = settings;
                self.groups = groups;
                if self
                    .current_group
                    .as_ref()
                    .is_some_and(|id| !self.groups.iter().any(|g| g.id == *id))
                {
                    self.current_group = None;
                    self.forward.clear();
                    self.selection = Selection::default();
                    self.grid_scroll.set_offset(point(px(0.), px(0.)));
                }
                if theme_changed {
                    self.apply_theme(w, cx);
                }
                if topmost_changed {
                    platform::topmost(w, self.settings.top);
                }
                if port_changed {
                    self.reset_port(w, cx);
                }
                let current = self.form.as_ref().map(|f| f.id);
                self.profiles = profiles;
                self.selection.retain_visible(
                    &self.profiles,
                    &self.groups,
                    self.current_group.as_deref(),
                );
                if self.selection.is_empty() && matches!(self.popup, Some(Popup::Context(_))) {
                    self.popup = None;
                }
                if let Some(id) = focus {
                    self.forward.clear();
                    self.page = Page::Grid;
                    self.selection.single(id);
                    self.grid_scroll.scroll_to_bottom();
                } else if self.page == Page::Detail
                    && let Some(id) = current
                {
                    self.sync_detail(id, w, cx);
                }
                self.sync_metadata(w, cx);
            }
            Response::GroupSaved { group } => {
                if matches!(&self.popup, Some(Popup::Metadata {target:CardId::Group(id), submitting:true, ..}) if *id == group)
                {
                    self.popup = None;
                    w.focus(&self.root, cx);
                }
            }
            Response::Metadata { id } => {
                if let Some(f) = &mut self.form
                    && f.id == id
                    && let Some(p) = self.profiles.iter().find(|p| p.id == id)
                {
                    f.regex_name.clone_from(&p.regex_name);
                    f.description.clone_from(&p.description);
                    if self.current_group != p.group {
                        self.current_group.clone_from(&p.group);
                        self.grid_scroll.set_offset(point(px(0.), px(0.)));
                        self.forward.clear();
                    }
                    self.selection.single(id);
                }
                if matches!(&self.popup, Some(Popup::Metadata {target:CardId::Profile(saved), submitting:true, ..}) if id == *saved)
                {
                    self.popup = None;
                    w.focus(&self.root, cx);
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
                    let changed = form.error != error;
                    form.error.clone_from(&error);
                    let display = output
                        .unwrap_or_default()
                        .replace("\r\n", "\n")
                        .replace('\r', "\n");
                    form.output.update(cx, |s, cx| s.set_value(display, w, cx));
                    if changed && self.page == Page::Detail {
                        if let Some(message) = error {
                            self.notify_user(message, ToastKind::Preview, cx);
                        } else if matches!(self.toast, Some((_, ToastKind::Preview))) {
                            self.dismiss_toast(cx);
                        }
                    }
                }
            }
            Response::Info { message } => self.notify_user(message, ToastKind::Success, cx),
            Response::Error { message, seq } => {
                if seq.is_none()
                    && let Some(Popup::Metadata { submitting, .. }) = &mut self.popup
                {
                    *submitting = false;
                }
                let save_error = seq.is_some() && seq == self.saving.map(|(_, n)| n);
                if save_error {
                    self.saving = None;
                    self.dirty = true;
                    self.closing = false;
                    self.after_save = None;
                }
                self.notify_user(
                    message,
                    if save_error {
                        ToastKind::Recovery
                    } else {
                        ToastKind::Error
                    },
                    cx,
                );
            }
            Response::Invalid => self.notify_user(
                self.l(
                    "Could not read the response from Delete Newline. Reopen the editor.",
                    "Delete Newline의 응답을 읽을 수 없습니다. 편집기를 다시 열어 주세요.",
                ),
                ToastKind::Error,
                cx,
            ),
            Response::Shutdown => self.close(cx),
            Response::Closed => {
                if self.closing {
                    platform::remember_position(w);
                    w.remove_window();
                }
            }
            Response::Activate => platform::activate(w),
        }
        cx.notify();
    }

    fn sync_detail(&mut self, id: u64, w: &mut Window, cx: &mut Cx) {
        let change = model::profile_change(&self.profiles, id);
        if change == model::ProfileChange::Unchanged {
            return;
        }
        self.stop_recording(w, cx);
        self.input_menu = None;
        if self.dragging.take().is_some() {
            cx.stop_active_drag(w);
        }
        if self.dirty || self.saving.is_some() {
            self.debounce = None;
            self.notify_user(
                self.l(
                    "This profile changed externally. Copy your edits or reload.",
                    "다른 곳에서 변경한 프로필입니다. 편집 내용을 복사하거나 새로 고치세요.",
                ),
                ToastKind::Recovery,
                cx,
            );
            return;
        }
        self.forward.clear();
        if matches!(self.toast, Some((_, ToastKind::Preview))) {
            self.dismiss_toast(cx);
        }
        if let model::ProfileChange::Updated(id, group) = change {
            if self.current_group != group {
                self.current_group = group;
                self.grid_scroll.set_offset(point(px(0.), px(0.)));
            }
            self.select_one(id, w, cx);
        } else {
            self.form = None;
            self.page = Page::Grid;
            self.selection = Selection::default();
        }
        if self.popup.is_none() {
            w.focus(&self.root, cx);
        }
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
        let input = cx.new(|cx| {
            TextareaState::new(w, cx)
                .rows(12)
                .soft_wrap(false)
                .default_value(p.input.clone())
        });
        watch_changes(&input, w, cx);
        self.form = Some(Form {
            id,
            regex_name: p.regex_name.clone(),
            description: p.description.clone(),
            input,
            output: cx.new(|cx| TextareaState::new(w, cx).rows(12).soft_wrap(false)),
            rules: p.rules.iter().map(|r| rule_fields(r, w, cx)).collect(),
            error: None,
        });
        if p.failed {
            self.notify_user(
                self.l(
                    "Shortcut unavailable. Choose a different combination.",
                    "등록할 수 없는 단축키입니다. 다른 조합을 선택하세요.",
                ),
                ToastKind::Warning,
                cx,
            );
        }
        self.scroll.set_offset(point(px(0.), px(0.)));
        self.seq += 1;
        self.send(json!({"op":"preview","id":id,"seq":self.seq}));
        cx.notify();
    }

    fn back(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.popup.is_some() {
            self.cancel_popup(w, cx);
        } else if self.page != Page::Grid {
            self.navigate(Page::Grid, w, cx);
        } else if self.current_group.is_some() {
            self.enter_group(None, w, cx);
        }
    }

    // The tree is at most two levels deep (group, then profile or settings).
    // Keep just the destination IDs and offsets, never inactive editor views.
    fn go_forward(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.popup.is_some() || self.page != Page::Grid || self.saving.is_some() {
            return;
        }
        let Some(visit) = self.forward.pop() else {
            return;
        };
        match visit {
            Visit::Group(id, y) if self.groups.iter().any(|g| g.id == id) => {
                let remaining = std::mem::take(&mut self.forward);
                self.enter_group(Some(id), w, cx);
                self.forward = remaining;
                self.grid_scroll.set_offset(point(px(0.), y));
            }
            Visit::Profile(id, y)
                if self
                    .profiles
                    .iter()
                    .any(|p| p.id == id && p.group == self.current_group) =>
            {
                self.open(id, w, cx);
                self.scroll.set_offset(point(px(0.), y));
            }
            Visit::Settings(y) => {
                self.navigate(Page::Settings, w, cx);
                self.scroll.set_offset(point(px(0.), y));
            }
            _ => self.forward.clear(),
        }
    }

    fn enter_group(&mut self, group: Option<String>, w: &mut Window, cx: &mut Cx) {
        if group.is_some() {
            self.root_offset = self.grid_scroll.offset().y;
            self.forward.clear();
        } else if let Some(id) = self.current_group.take() {
            self.forward
                .push(Visit::Group(id, self.grid_scroll.offset().y));
        }
        let offset = if group.is_some() {
            px(0.)
        } else {
            self.root_offset
        };
        self.current_group = group;
        self.selection = Selection::default();
        self.grid_scroll.set_offset(point(px(0.), offset));
        self.navigate(Page::Grid, w, cx);
    }

    fn choose(&mut self, id: CardId, m: Modifiers, w: &mut Window, cx: &mut Cx) {
        self.flush(cx);
        self.page = Page::Grid;
        self.stop_recording(w, cx);
        w.focus(&self.root, cx);
        // A range follows the displayed order, where a collapsed group counts
        // once and an empty group is still selectable. Ordinary clicks need no list.
        let order = if m.shift {
            model::tiles(&self.profiles, &self.groups, self.current_group.as_deref())
                .iter()
                .map(model::Tile::id)
                .collect()
        } else {
            Vec::new()
        };
        self.selection.select(&order, id, m.control, m.shift);
        cx.notify();
    }

    fn navigate(&mut self, page: Page, w: &mut Window, cx: &mut Cx) {
        self.input_menu = None;
        self.flush(cx);
        self.stop_recording(w, cx);
        w.focus(&self.root, cx);
        self.popup = None;
        if self.page == Page::Detail && page != Page::Detail && self.saving.is_some() {
            self.after_save = Some(page);
            return;
        }
        if page != Page::Grid {
            self.forward.clear();
        } else if self.page == Page::Detail {
            if let Some(f) = &self.form {
                self.forward
                    .push(Visit::Profile(f.id, self.scroll.offset().y));
            }
            if matches!(self.toast, Some((_, ToastKind::Preview))) {
                self.dismiss_toast(cx);
            }
        } else if self.page == Page::Settings {
            self.forward.push(Visit::Settings(self.scroll.offset().y));
        }
        self.page = page;
        if page != Page::Detail && self.saving.is_none() {
            self.form = None;
        }
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn open(&mut self, id: u64, w: &mut Window, cx: &mut Cx) {
        self.navigate(Page::Detail, w, cx);
        self.select_one(id, w, cx);
    }

    fn changed(&mut self, cx: &mut Cx) {
        self.seq += 1;
        self.dirty = true;
        self.debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(200))
                .await;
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
        let regex_name = f.regex_name.clone();
        let description = f.description.clone();
        let input = f.input.read(cx).value().to_string();
        let rules: Vec<_> = f
            .rules
            .iter()
            .map(|(a, b)| Rule {
                pattern: value(a),
                replacement: value(b),
            })
            .collect();
        self.send(json!({"op":"edit", "id":id, "name":regex_name, "note":description, "input":input, "rules":rules, "seq":self.seq}));
        if let Some(p) = self.profiles.iter_mut().find(|p| p.id == id) {
            p.regex_name = regex_name;
            p.description = description;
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
            json!({"op":"record","active":window.is_window_active(),"recording":self.recording.is_some()}),
        );
    }

    fn stop_recording(&mut self, w: &Window, cx: &mut Cx) {
        if self.recording.take().is_some() {
            self.record_state(w);
            cx.notify();
        }
    }

    fn cancel_popup(&mut self, w: &mut Window, cx: &mut Cx) {
        self.input_menu = None;
        if matches!(
            self.popup,
            Some(Popup::Metadata {
                submitting: true,
                ..
            })
        ) {
            return;
        }
        self.stop_recording(w, cx);
        if let Some(Popup::Metadata { choices, .. }) = &mut self.popup
            && choices.take().is_some()
        {
            cx.notify();
            return;
        }
        self.popup = None;
        w.focus(&self.root, cx);
        cx.notify();
    }

    fn set_shortcut(&mut self, key: u32, modifiers: u32, w: &mut Window, cx: &mut Cx) {
        self.stop_recording(w, cx);
        w.focus(&self.root, cx);
        // Keep any pending chain edit ahead of the hotkey change on the
        // pipe. Only show the binding that Windows actually accepted.
        self.flush(cx);
        if let Some(f) = &self.form {
            self.send(json!({"op":"shortcut","id":f.id,"key":key,"modifiers":modifiers}));
        }
    }

    fn key(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        if self.input_menu.is_some() {
            return;
        }
        let key = event.keystroke.key.as_str();
        let m = event.keystroke.modifiers;
        if key == "escape" && cx.stop_active_drag(w) {
            // Cancelling a drag keeps the selection and open group intact.
        } else if let Some(recording) = &self.recording {
            if key == "escape" {
                self.stop_recording(w, cx);
            } else if let Some((vk, mods)) = recording.shortcut(&event.keystroke) {
                if mods != 0 {
                    self.set_shortcut(vk, mods, w, cx);
                } else {
                    self.notify_user(
                        self.l(
                            "Include Ctrl, Alt, Shift or Win.",
                            "Ctrl, Alt, Shift, Win 중 하나를 함께 누르세요.",
                        ),
                        ToastKind::Warning,
                        cx,
                    );
                }
            }
        } else if self.popup.is_some() {
            if key == "escape" {
                self.cancel_popup(w, cx);
            } else if key == "enter" {
                // Let the multiline input handle Enter, including during IME composition.
                if let Some(Popup::Metadata { description, .. }) = &self.popup
                    && description.focus_handle(cx).is_focused(w)
                {
                    return;
                }
                self.submit_metadata(w, cx);
            } else {
                return;
            }
        } else if m.alt && !m.control && !m.shift && !m.platform && matches!(key, "left" | "right")
        {
            if key == "left" {
                self.back(w, cx);
            } else {
                self.go_forward(w, cx);
            }
        } else if key == "escape" {
            if self.page == Page::Grid {
                if self.selection.is_empty() && self.current_group.is_some() {
                    self.enter_group(None, w, cx);
                } else {
                    self.selection = Selection::default();
                }
            } else {
                self.navigate(Page::Grid, w, cx);
            }
            self.dismiss_toast(cx);
            cx.notify();
        } else if key == "delete"
            && self.root.is_focused(w)
            && self.page == Page::Grid
            && !self.selection.is_empty()
        {
            self.delete(w, cx);
        } else {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
    }

    fn delete(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.selection.is_empty() {
            return;
        }
        self.flush(cx);
        let ids = self.selection.deletion_ids(&self.profiles);
        let groups = self.selection.groups.clone();
        let count = groups.len();
        let title = match (count, self.settings.ko) {
            (0, true) => format!("프로필 {}개를 삭제할까요?", ids.len()),
            (0, false) => format!("Delete {} profile(s)?", ids.len()),
            (_, true) => format!("그룹 {count}개와 프로필 총 {}개를 삭제할까요?", ids.len()),
            (_, false) => format!(
                "Delete {count} group(s) and {} profile(s) in total?",
                ids.len()
            ),
        };
        let warning = (count > 0).then(|| self.l(
            "This also deletes all profiles and shortcuts in the selected groups. This cannot be undone.",
            "선택한 그룹에 속한 프로필과 단축키도 모두 삭제됩니다. 이 작업은 되돌릴 수 없습니다.",
        ));
        self.popup = Some(Popup::Confirm {
            heading: title,
            detail: warning.unwrap_or_else(|| {
                self.l("This cannot be undone.", "이 작업은 되돌릴 수 없습니다.")
            }),
            label: self.l("Delete", "삭제"),
            command: json!({"op":"delete","ids":ids,"groups":groups}),
        });
        w.focus(&self.root, cx);
        cx.notify();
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
            _ => self.notify_user(
                self.l(
                    "Enter a port between 1 and 65535.",
                    "1부터 65535 사이의 포트를 입력하세요.",
                ),
                ToastKind::Error,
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
                prompt: Some(self.l("Import", "가져오기").into()),
            });
            cx.spawn_in(w, async move |this, cx| {
                if let Ok(Ok(Some(paths))) = files.await
                    && let Some(path) = paths.first()
                {
                    let _ = this.update(cx, |s, cx| {
                        s.popup = Some(Popup::Confirm {
                            heading: s.l("Import settings?", "설정을 가져올까요?").into(),
                            detail: s.l(
                                "This can replace profiles and enable the local MCP server.",
                                "프로필이 교체되거나 로컬 MCP 서버가 켜질 수 있습니다.",
                            ),
                            label: s.l("Import", "가져오기"),
                            command: json!({"op":"import","path":path}),
                        });
                        cx.notify();
                    });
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
    gpui_platform::application()
        .with_assets(icons::Icons)
        .run(move |cx| {
            gpui_component::init(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            let saved = platform::Placement::load();
            let bounds = saved.as_ref().map_or_else(
                || WindowBounds::centered(None, size(px(1060.), px(734.)), cx),
                |p| p.initial_bounds(),
            );
            let display_id = saved.as_ref().and_then(|p| p.display(cx));
            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Delete Newline".into()),
                    ..Default::default()
                }),
                window_bounds: Some(bounds),
                display_id,
                window_min_size: Some(size(px(Editor::MIN_GRID_WIDTH), px(540.))),
                ..Default::default()
            };
            let opening = cx.open_window(options, move |window, cx| {
                if let Some(saved) = &saved {
                    saved.restore(window);
                }
                let editor = cx.new(|cx| Editor::new(sender, inbox, window, cx));
                cx.new(|cx| Root::new(editor, window, cx))
            });
            cx.spawn(async move |cx| {
                // The host reports a failed editor launch to the user.
                opening.await.expect("Could not open the GPUI window");
                cx.update(|cx| cx.activate(true));
            })
            .detach();
        });
}
