use super::*;
use crate::model;
use gpui::prelude::FluentBuilder;
use gpui_component::{ActiveTheme, input::Input, tooltip::Tooltip};

mod forms;
mod library;

#[derive(Clone, Copy)]
struct Palette {
    bg: Hsla,
    panel: Hsla,
    field: Hsla,
    ink: Hsla,
    muted: Hsla,
    border: Hsla,
    hover: Hsla,
    tint: Hsla,
    accent: Hsla,
    primary: Hsla,
    on_primary: Hsla,
    danger: Hsla,
    folder: Hsla,
    folder_bg: Hsla,
}

impl Palette {
    fn new(cx: &App) -> Self {
        Self::from_mode(cx.theme().mode.is_dark())
    }

    fn from_mode(dark: bool) -> Self {
        let color = |light, night| Hsla::from(rgb(if dark { night } else { light }));
        Self {
            bg: color(0xf6f7f9, 0x17191d),
            panel: color(0xffffff, 0x212429),
            field: color(0xf2f4f6, 0x191c20),
            ink: color(0x1b232c, 0xf2f4f7),
            muted: color(0x5d6876, 0xa8b1be),
            border: color(0xdde2e7, 0x343940),
            hover: color(0xe8ecef, 0x30353c),
            tint: color(0xe0f4ef, 0x183b36),
            accent: color(0x006b59, 0x7be1c6),
            primary: color(0x007460, 0x7be1c6),
            on_primary: color(0xffffff, 0x082b24),
            danger: color(0xb32c3c, 0xff97a1),
            folder: color(0x5849ad, 0xbcb4ff),
            folder_bg: color(0xeeebff, 0x343052),
        }
    }
}

pub(super) fn tune_theme(theme: &mut Theme) {
    let c = Palette::from_mode(theme.mode.is_dark());
    let colors = &mut theme.colors;
    colors.background = c.field;
    colors.foreground = c.ink;
    colors.input = c.border;
    colors.border = c.border;
    colors.muted = c.field;
    colors.muted_foreground = c.muted;
    colors.ring = c.accent;
    colors.primary = c.primary;
    colors.primary_foreground = c.on_primary;
    colors.selection = c.accent.opacity(0.26);
    colors.popover = c.panel;
    colors.popover_foreground = c.ink;
}

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn flex() -> Div {
    div().flex_1().min_w_0()
}
fn icon(glyph: &'static str) -> Div {
    div()
        .flex_shrink_0()
        .font_family("Segoe Fluent Icons")
        .text_size(px(15.))
        .line_height(px(20.))
        .child(glyph)
}
fn label(text: impl Into<SharedString>, c: Hsla) -> Div {
    div()
        .text_size(px(13.))
        .line_height(px(20.))
        .text_color(c)
        .child(text.into())
}
fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(16.))
        .line_height(px(23.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text.into())
}
fn card(c: Palette) -> Div {
    col()
        .flex_shrink_0()
        .gap(px(10.))
        .p(px(16.))
        .rounded(px(11.))
        .bg(c.panel)
        .border_1()
        .border_color(c.border)
}
fn button(id: impl Into<ElementId>, c: Palette) -> Stateful<Div> {
    row()
        .id(id)
        .flex_shrink_0()
        .h(px(34.))
        .justify_center()
        .gap(px(7.))
        .px(px(11.))
        .text_size(px(13.))
        .rounded(px(7.))
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover))
}
fn small(id: impl Into<ElementId>, glyph: &'static str, c: Palette) -> Stateful<Div> {
    button(id, c)
        .px_0()
        .size(px(32.))
        .text_color(c.muted)
        .child(icon(glyph))
}
fn tool(
    id: impl Into<ElementId>,
    glyph: &'static str,
    tip: &'static str,
    c: Palette,
) -> Stateful<Div> {
    small(id, glyph, c).tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
}
fn action(id: impl Into<ElementId>, c: Palette) -> Stateful<Div> {
    button(id, c)
        .bg(c.primary)
        .text_color(c.on_primary)
        .font_weight(FontWeight::SEMIBOLD)
        .hover(move |x| x.bg(c.primary.opacity(0.86)))
}
fn hint(text: impl Into<SharedString>, c: Palette) -> Div {
    label(text, c.muted).text_size(px(12.)).line_height(px(18.))
}

struct DragLabel(String);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = Palette::new(cx);
        card(c)
            .py(px(8.))
            .px(px(14.))
            .max_w(px(290.))
            .shadow_md()
            .border_color(c.accent)
            .child(label(self.0.clone(), c.ink).truncate())
    }
}

impl Editor {
    fn selection_actions(&self, compact: bool, c: Palette, cx: &mut Cx) -> Div {
        let amount = self.selection.ids.len();
        let text = if self.settings.ko {
            format!("{amount}개 선택")
        } else {
            format!("{amount} selected")
        };
        row()
            .flex_shrink_0()
            .gap(px(2.))
            .when(!compact || amount > 1, |x| {
                x.child(label(text, c.muted).mr(px(6.)))
            })
            .when(amount == 1, |x| {
                x.child(
                    tool("edit-selected", "\u{e70f}", self.l("Edit", "편집"), c)
                        .on_click(cx.listener(|s, _, w, cx| s.edit_selection(w, cx))),
                )
            })
            .when(!self.groups.is_empty(), |x| {
                x.child(
                    tool(
                        "move-selected",
                        "\u{e8b7}",
                        self.l("Move to group", "그룹 이동"),
                        c,
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.popup = Some(Popup::Move);
                        cx.notify();
                    })),
                )
            })
            .child(
                tool("remove-selected", "\u{e74d}", self.l("Delete", "삭제"), c)
                    .hover(move |x| x.text_color(c.danger))
                    .on_click(cx.listener(|s, _, w, cx| s.delete(w, cx))),
            )
            .child(
                tool(
                    "clear-selection",
                    "\u{e711}",
                    self.l("Clear selection", "선택 해제"),
                    c,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.selection = Selection::default();
                    cx.notify();
                })),
            )
    }

    fn new_button(&self, compact: bool, c: Palette, cx: &mut Cx) -> Stateful<Div> {
        let text = self.l("New profile", "새 프로필");
        action("add", c)
            .gap(px(6.))
            .px(px(13.))
            .child(icon("\u{e710}").text_size(px(13.)))
            .when(!compact, |x| x.child(text))
            .when(compact, |x| {
                x.px_0()
                    .w(px(34.))
                    .tooltip(move |w, cx| Tooltip::new(text).build(w, cx))
            })
            .on_click(cx.listener(|s, _, _, _| s.send(json!({"op":"new","group":s.current_group}))))
    }

    fn toolbar(&self, width: f32, c: Palette, cx: &mut Cx) -> Div {
        let compact = width < model::COMPACT;
        let selected = !self.selection.ids.is_empty();
        let bar = row()
            .w(px(width))
            .flex_shrink_0()
            .h(px(if compact { 60. } else { 68. }))
            .gap(px(8.));
        if self.page != Page::Grid {
            let back = self.l("Back", "뒤로");
            return bar
                .child(
                    tool("back", "\u{e72b}", back, c)
                        .text_color(c.ink)
                        .on_click(cx.listener(|s, _, w, cx| s.navigate(Page::Grid, w, cx))),
                )
                .child(
                    title(if self.page == Page::Settings {
                        self.l("Settings", "설정")
                    } else {
                        self.l("Edit profile", "프로필 편집")
                    })
                    .text_size(px(18.)),
                )
                .child(flex())
                .when(self.page == Page::Detail, |x| {
                    let pending = self.dirty || self.saving.is_some();
                    x.when(!pending, |x| {
                        x.child(icon("\u{e73e}").text_size(px(13.)).text_color(c.accent))
                    })
                    .child(hint(
                        if pending {
                            self.l("Saving…", "저장 중…")
                        } else {
                            self.l("Saved", "저장됨")
                        },
                        c,
                    ))
                });
        }
        let mut bar = bar;
        if let Some(g) = self.active_group() {
            let group = g.clone();
            let id = g.id.clone();
            bar = bar
                .child(self.group_back_button(c, cx))
                .child(icon("\u{e76c}").text_size(px(10.)).text_color(c.muted))
                .child(title(g.name.clone()).min_w_0().flex_1().truncate())
                .when(!selected, |x| {
                    x.child(
                        tool(
                            "rename-group",
                            "\u{e70f}",
                            self.l("Rename group", "그룹 이름 변경"),
                            c,
                        )
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.group_editor(group.clone(), w, cx)),
                        ),
                    )
                    .child(
                        button("dissolve-group", c)
                            .text_color(c.muted)
                            .child(self.l("Ungroup", "그룹 해제"))
                            .on_click(cx.listener(move |s, _, w, cx| s.remove_group(&id, w, cx))),
                    )
                })
                .when(selected, |x| {
                    x.child(self.selection_actions(compact, c, cx))
                })
                .child(self.new_button(compact, c, cx));
        } else {
            bar = bar
                .child(self.new_button(false, c, cx))
                .when(selected, |x| {
                    x.child(div().w(px(1.)).h(px(18.)).mx(px(4.)).bg(c.border))
                        .child(self.selection_actions(compact, c, cx))
                })
                .child(flex());
        }
        bar.child(
            tool("settings", "\u{e713}", self.l("Settings", "설정"), c)
                .size(px(34.))
                .text_color(c.ink)
                .on_click(cx.listener(|s, _, w, cx| s.navigate(Page::Settings, w, cx))),
        )
    }
}

impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let c = Palette::new(cx);
        let width = model::content_width(
            f32::from(w.viewport_size().width),
            match self.page {
                Page::Grid => 1140.,
                Page::Settings => 720.,
                Page::Detail => 1040.,
            },
        );
        let mut body = col()
            .relative()
            .size_full()
            .items_center()
            .overflow_hidden()
            .font_family("Segoe UI")
            .text_size(px(14.))
            .bg(c.bg)
            .text_color(c.ink)
            .track_focus(&self.root)
            .capture_key_down(cx.listener(Self::key))
            .child(self.toolbar(width, c, cx));
        if let Some((text, error)) = &self.notice {
            body = body.child(
                row()
                    .w(px(width))
                    .mb(px(12.))
                    .px(px(12.))
                    .py_1()
                    .flex_shrink_0()
                    .bg(c.panel)
                    .rounded(px(8.))
                    .border_1()
                    .border_color(c.border)
                    .gap(px(8.))
                    .child(
                        label(text.clone(), if *error { c.danger } else { c.accent })
                            .min_w_0()
                            .flex_1(),
                    )
                    .when(*error, |x| {
                        x.child(
                            button("reload", c)
                                .child(self.l("Reload", "새로 고침"))
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.notice = None;
                                    s.form = None;
                                    s.dirty = false;
                                    s.navigate(Page::Grid, w, cx);
                                    s.send(json!({"op":"reload"}));
                                })),
                        )
                    })
                    .child(
                        tool("dismiss", "\u{e711}", self.l("Dismiss", "닫기"), c).on_click(
                            cx.listener(|s, _, _, cx| {
                                s.notice = None;
                                cx.notify();
                            }),
                        ),
                    ),
            );
        }
        if self.page == Page::Grid {
            body = body.child(self.grid(width, c, cx));
        } else {
            let mut content = col()
                .id("content")
                .w_full()
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .items_center()
                .pb(px(24.));
            if self.page == Page::Settings {
                content = content.child(self.preferences(width, c, cx));
            } else if let Some(f) = &self.form {
                content = content.child(self.details(f, width, c, cx));
            }
            body = body.child(content);
        }
        body.when_some(self.popup.as_ref(), |x, p| {
            x.child(self.popup_view(p, w, c, cx))
        })
    }
}
