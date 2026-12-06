use super::*;
use gpui::prelude::FluentBuilder;
use gpui_component::{ActiveTheme, input::Input, tooltip::Tooltip};

mod forms;
mod library;
mod scrollbar;
use scrollbar::scrollbar;

#[derive(Clone, Copy)]
struct Palette {
    bg: Hsla,
    on_primary: Hsla,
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
            on_primary: color(0xeef1f5, 0x202020),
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
        .text_color(c.on_primary)
        .font_weight(FontWeight::SEMIBOLD)
        .hover(move |x| x.bg(c.primary.opacity(0.85)))
}
fn hint(text: &'static str, c: Palette) -> Div {
    label(text, c.muted).text_size(px(12.)).line_height(px(18.))
}

struct DragLabel {
    text: String,
    scroll: Option<(ScrollHandle, std::time::Instant)>,
}

impl DragLabel {
    fn new(text: String, scroll: Option<ScrollHandle>) -> Self {
        Self {
            text,
            scroll: scroll.map(|handle| (handle, std::time::Instant::now())),
        }
    }
}

impl Render for DragLabel {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = Palette::new(cx);
        let cursor = w.mouse_position();
        // Only an active drag can schedule another frame. Stop immediately at
        // a scroll limit or when the pointer leaves the edge of the grid.
        if let Some((handle, last)) = &mut self.scroll {
            let bounds = handle.bounds();
            let now = std::time::Instant::now();
            let dt = now.duration_since(*last).as_secs_f32().min(0.04);
            *last = now;
            if bounds.contains(&cursor) {
                let speed =
                    model::edge_speed((cursor.y - bounds.top()).into(), bounds.size.height.into());
                let mut offset = handle.offset();
                let y = (offset.y + px(dt * speed)).clamp(-handle.max_offset().height, px(0.));
                if y != offset.y {
                    offset.y = y;
                    handle.set_offset(offset);
                    w.request_animation_frame();
                }
            }
        }
        anchored()
            .position(cursor)
            .offset(point(px(12.), px(16.)))
            .child(
                card(c)
                    .p_2()
                    .max_w(px(290.))
                    .shadow_md()
                    .child(label(self.text.clone(), c.ink).truncate()),
            )
    }
}

impl Editor {
    fn header(&self, c: Palette, cx: &mut Cx) -> Div {
        let target = match self.page {
            Page::Grid => self
                .active_group()
                .map(|g| (CardId::Group(g.id.clone()), g.name.clone())),
            Page::Detail => self
                .form
                .as_ref()
                .map(|f| (CardId::Profile(f.id), f.regex_name.clone())),
            Page::Settings => None,
        };
        let bar = row().flex_shrink_0().gap(px(10.)).px(px(22.)).h(px(64.));
        let back = small("back", "\u{e72b}", c).on_click(cx.listener(|s, _, w, cx| s.back(w, cx)));
        let Some((target, name)) = target else {
            return bar.child(back).child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(25.))
                    .child(self.l("Settings", "설정")),
            );
        };
        let side = || row().w(px(144.)).flex_shrink_0().gap(px(10.));
        let heading = if name.is_empty() {
            self.l("Untitled", "이름 없음").to_owned()
        } else {
            name
        };
        let group = self.page == Page::Grid;
        let tip = if group {
            self.l("Edit group", "그룹 편집")
        } else {
            self.l("Edit regex", "정규식 편집")
        };
        let ungroup = if let CardId::Group(id) = &target {
            Some(id.clone())
        } else {
            None
        };
        bar.child(
            side()
                .when(group, |x| x.child(self.group_back_button(c, cx)))
                .when(!group, |x| x.child(back)),
        )
        .child(
            flex()
                .font_weight(FontWeight::SEMIBOLD)
                .text_center()
                .line_clamp(1)
                .text_ellipsis()
                .text_size(px(25.))
                .child(heading),
        )
        .child(
            side()
                .justify_end()
                .child(
                    small("edit-name", "\u{e70f}", c)
                        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.edit_metadata(target.clone(), w, cx)),
                        ),
                )
                .when_some(ungroup, |x, id| {
                    x.child(
                        button("dissolve-group", c)
                            .child(self.l("Ungroup", "그룹 해제"))
                            .on_click(cx.listener(move |s, _, w, cx| s.remove_group(&id, w, cx))),
                    )
                }),
        )
    }

    fn toast_view(&self, text: &str, kind: ToastKind, c: Palette, cx: &mut Cx) -> Div {
        let (glyph, color) = match kind {
            ToastKind::Success => ("\u{e73e}", c.good),
            ToastKind::Warning => (
                "\u{e7ba}",
                if cx.theme().mode.is_dark() {
                    rgb(0xffc76a)
                } else {
                    rgb(0x915300)
                }
                .into(),
            ),
            ToastKind::Error | ToastKind::Recovery | ToastKind::Preview => ("\u{ea39}", c.danger),
        };
        // Only the toast intercepts input. The surrounding row is an overlay
        // with no bearing on layout, keyboard focus or the page's scroll range.
        row()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(25.))
            .justify_center()
            .child(
                row()
                    .id("toast")
                    .occlude()
                    .max_w(px(510.))
                    .min_w(px(230.))
                    .gap(px(10.))
                    .pl(px(15.))
                    .pr(px(7.))
                    .py(px(9.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(if cx.theme().mode.is_dark() {
                        rgb(0x515151)
                    } else {
                        rgb(0xd7dee7)
                    })
                    .bg(if cx.theme().mode.is_dark() {
                        rgb(0x343434)
                    } else {
                        rgb(0xffffff)
                    })
                    .shadow_lg()
                    .child(
                        icon(glyph)
                            .text_color(color)
                            .text_size(px(17.))
                            .flex_shrink_0(),
                    )
                    .child(
                        label(text.to_owned(), c.ink)
                            .min_w_0()
                            .flex_grow()
                            .whitespace_normal()
                            .line_clamp(5)
                            .text_ellipsis(),
                    )
                    .when(kind == ToastKind::Recovery, |x| {
                        x.child(
                            button("reload", c)
                                .text_color(c.accent)
                                .child(self.l("Reload", "새로 고침"))
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.dismiss_toast(cx);
                                    s.form = None;
                                    s.dirty = false;
                                    s.navigate(Page::Grid, w, cx);
                                    s.send(json!({"op":"reload"}));
                                })),
                        )
                    })
                    .child(
                        small("dismiss", "\u{e711}", c)
                            .text_color(c.muted)
                            .on_click(cx.listener(|s, _, _, cx| s.dismiss_toast(cx))),
                    ),
            )
    }
}

impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let c = Palette::new(cx);
        let mut body = col().relative().h_full().flex_1().min_w_0().bg(c.bg).when(
            self.page != Page::Grid || self.current_group.is_some(),
            |x| x.child(self.header(c, cx)),
        );
        if self.page == Page::Grid {
            body = body.child(self.grid(c, cx));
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
            body = body.child(
                col()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(content)
                    .child(scrollbar("content-scrollbar", &self.scroll, true)),
            );
        }
        row()
            .relative()
            .size_full()
            .overflow_hidden()
            .font_family("Segoe UI")
            .text_size(px(14.))
            .bg(c.bg)
            .text_color(c.ink)
            .track_focus(&self.root)
            .capture_key_down(cx.listener(Self::key))
            .capture_any_mouse_down(cx.listener(|s, e: &MouseDownEvent, w, cx| {
                if let MouseButton::Navigate(direction) = e.button {
                    if !cx.has_active_drag() {
                        match direction {
                            NavigationDirection::Back => s.back(w, cx),
                            NavigationDirection::Forward => s.go_forward(w, cx),
                        }
                    }
                    cx.stop_propagation();
                }
            }))
            .child(body)
            .when_some(self.popup.as_ref(), |x, p| {
                x.child(self.popup_view(p, w, c, cx))
            })
            .when_some(self.toast.as_ref(), |x, (text, kind)| {
                x.child(self.toast_view(text, *kind, c, cx))
            })
    }
}
