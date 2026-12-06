use super::*;
use gpui::prelude::FluentBuilder;
use gpui_component::{ActiveTheme, input::Input};

mod forms;
mod library;

#[derive(Clone, Copy)]
struct Palette {
    bg: Hsla,
    sidebar: Hsla,
    panel: Hsla,
    ink: Hsla,
    muted: Hsla,
    border: Hsla,
    hover: Hsla,
    tint: Hsla,
    accent: Hsla,
    primary: Hsla,
    danger: Hsla,
    good: Hsla,
    replacement: Hsla,
}

impl Palette {
    fn new(cx: &App) -> Self {
        let dark = cx.theme().mode.is_dark();
        let color = |light, night| Hsla::from(rgb(if dark { night } else { light }));
        Self {
            bg: color(0xf5f7fa, 0x282828),
            sidebar: color(0xeef1f5, 0x202020),
            panel: color(0xffffff, 0x1f1f1f),
            ink: color(0x181c23, 0xf7f7f7),
            muted: color(0x576171, 0xb4b4b4),
            border: color(0xd7dee7, 0x363636),
            hover: color(0xe6eaf1, 0x383838),
            tint: color(0xd9edff, 0x163e51),
            accent: color(0x005da6, 0x60cdff),
            primary: color(0x0067c0, 0x60cdff),
            danger: color(0xb32c3c, 0xff99a4),
            good: color(0x177757, 0x6fd0a7),
            replacement: color(0x9a4700, 0xffaa40),
        }
    }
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
fn title(text: &'static str) -> Div {
    div()
        .text_size(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}
fn card(c: Palette) -> Div {
    col()
        .flex_shrink_0()
        .gap(px(7.))
        .p(px(15.))
        .rounded(px(5.))
        .bg(c.panel)
        .border_1()
        .border_color(c.border)
}
fn button(id: impl Into<ElementId>, c: Palette) -> Stateful<Div> {
    row()
        .id(id)
        .flex_shrink_0()
        .h(px(32.))
        .justify_center()
        .gap(px(7.))
        .px(px(11.))
        .text_size(px(13.))
        .rounded(px(5.))
        .cursor_pointer()
        .hover(move |s| s.bg(c.hover))
}
fn small(id: impl Into<ElementId>, glyph: &'static str, c: Palette) -> Stateful<Div> {
    button(id, c)
        .px_0()
        .w(px(30.))
        .h(px(30.))
        .text_color(c.muted)
        .child(icon(glyph))
}
fn action(id: impl Into<ElementId>, c: Palette) -> Stateful<Div> {
    button(id, c)
        .bg(c.primary)
        .text_color(c.sidebar)
        .font_weight(FontWeight::SEMIBOLD)
        .hover(move |x| x.bg(c.primary.opacity(0.85)))
}
fn hint(text: &'static str, c: Palette) -> Div {
    label(text, c.muted).text_size(px(12.)).line_height(px(18.))
}

struct DragLabel(String);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = Palette::new(cx);
        card(c)
            .p_2()
            .max_w(px(290.))
            .shadow_md()
            .child(label(self.0.clone(), c.ink).truncate())
    }
}

impl Editor {
    fn nav(&self, c: Palette, cx: &mut Cx) -> Div {
        let mut nav = col()
            .h_full()
            .flex_shrink_0()
            .px(px(4.))
            .pb(px(6.))
            .w(px(if self.expanded { 195. } else { 48. }))
            .gap(px(5.))
            .child(
                button("menu", c)
                    .w(px(40.))
                    .h(px(40.))
                    .px_0()
                    .child(icon("\u{e700}").text_size(px(17.)))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.expanded = !s.expanded;
                        cx.notify();
                    })),
            );
        for (page, id, glyph, caption) in [
            (
                Page::Grid,
                "library",
                "\u{f683}",
                self.l("Regular expressions", "정규표현식"),
            ),
            (
                Page::Settings,
                "settings",
                "\u{e713}",
                self.l("Settings", "설정"),
            ),
        ] {
            let active = if page == Page::Settings {
                self.page == page
            } else {
                self.page != Page::Settings
            };
            if page == Page::Settings {
                nav = nav.child(flex());
            }
            nav = nav.child(
                button(id, c)
                    .relative()
                    .h(px(40.))
                    .px_0()
                    .gap(px(10.))
                    .justify_start()
                    .when(active, |x| {
                        x.bg(c.hover).child(
                            div()
                                .absolute()
                                .left_0()
                                .h(px(17.))
                                .w(px(3.))
                                .bg(c.accent)
                                .rounded_full(),
                        )
                    })
                    .child(
                        row()
                            .w(px(40.))
                            .justify_center()
                            .child(icon(glyph).text_size(px(17.))),
                    )
                    .when(self.expanded, |x| x.child(caption))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if page == Page::Grid {
                            s.enter_group(None, w, cx);
                        } else {
                            s.navigate(page, w, cx);
                        }
                    })),
            );
        }
        nav
    }

    fn header(&self, c: Palette, cx: &mut Cx) -> Div {
        let heading: String = match self.page {
            Page::Grid => self
                .active_group()
                .map(|g| g.name.clone())
                .unwrap_or_else(|| self.l("Regular expressions", "정규표현식").into()),
            Page::Detail => self
                .form
                .as_ref()
                .map(|f| f.name.read(cx).value().to_string())
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| self.l("Edit shortcut", "단축키 편집").to_owned()),
            Page::Settings => self.l("Settings", "설정").into(),
        };
        let saving = self.dirty || self.saving.is_some();
        row()
            .flex_shrink_0()
            .gap(px(10.))
            .px(px(22.))
            .h(px(64.))
            .when(
                self.page == Page::Grid && self.current_group.is_some(),
                |x| x.child(self.group_back_button(c, cx)),
            )
            .when(self.page != Page::Grid, |x| {
                x.child(
                    small("back", "\u{e72b}", c)
                        .on_click(cx.listener(|s, _, w, cx| s.navigate(Page::Grid, w, cx))),
                )
            })
            .child(
                flex()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(25.))
                    .child(heading),
            )
            .when(self.page == Page::Grid, |x| {
                x.when_some(self.active_group().cloned(), |x, g| {
                    let id = g.id.clone();
                    x.child(
                        small("rename-group", "\u{e70f}", c).on_click(
                            cx.listener(move |s, _, w, cx| s.group_editor(g.clone(), w, cx)),
                        ),
                    )
                    .child(
                        button("dissolve-group", c)
                            .child(self.l("Ungroup", "그룹 해제"))
                            .on_click(cx.listener(move |s, _, w, cx| s.remove_group(&id, w, cx))),
                    )
                })
                .when(!self.selection.ids.is_empty(), |x| {
                    x.child(label(
                        if self.settings.ko {
                            format!("{}개 선택", self.selection.ids.len())
                        } else {
                            format!("{} selected", self.selection.ids.len())
                        },
                        c.muted,
                    ))
                    .child(
                        small("remove-selected", "\u{e74d}", c)
                            .on_click(cx.listener(|s, _, w, cx| s.delete(w, cx))),
                    )
                })
            })
            .when(self.page == Page::Detail, |x| {
                x.when(!saving, |x| x.child(icon("\u{e73e}").text_color(c.good)))
                    .child(label(
                        if saving {
                            self.l("Saving…", "저장 중…")
                        } else {
                            self.l("Saved", "저장됨")
                        },
                        c.muted,
                    ))
            })
    }
}

impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let c = Palette::new(cx);
        let mut body = col()
            .relative()
            .h_full()
            .flex_1()
            .min_w_0()
            .bg(c.bg)
            .rounded_tl(px(8.))
            .border_l_1()
            .border_t_1()
            .border_color(c.border)
            .child(self.header(c, cx));
        if let Some((text, error)) = &self.notice {
            body = body.child(
                row()
                    .mx(px(20.))
                    .mb(px(10.))
                    .px(px(12.))
                    .py_1()
                    .flex_shrink_0()
                    .bg(c.panel)
                    .rounded(px(5.))
                    .gap(px(8.))
                    .child(label(text.clone(), if *error { c.danger } else { c.good }).flex_1())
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
                        small("dismiss", "\u{e711}", c).on_click(cx.listener(|s, _, _, cx| {
                            s.notice = None;
                            cx.notify();
                        })),
                    ),
            );
        }
        if self.page == Page::Grid {
            body = body.child(self.grid(w, c, cx));
        } else {
            let mut content = col()
                .id("content")
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .track_scroll(&self.scroll)
                .items_center()
                .px(px(20.))
                .pb(px(28.));
            if self.page == Page::Settings {
                content = content.child(self.preferences(w, c, cx));
            } else if let Some(f) = &self.form {
                content = content.child(self.details(f, c, cx));
            }
            body = body.child(content);
        }
        row()
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family("Segoe UI")
            .text_size(px(14.))
            .bg(c.sidebar)
            .text_color(c.ink)
            .track_focus(&self.root)
            .capture_key_down(cx.listener(Self::key))
            .child(self.nav(c, cx))
            .child(body)
            .when_some(self.popup.as_ref(), |x, p| {
                x.child(self.popup_view(p, w, c, cx))
            })
    }
}
