use super::*;
use gpui::prelude::FluentBuilder;
use gpui_component::{
    ActiveTheme,
    input::{Input, Textarea},
    tooltip::Tooltip,
};

mod forms;
mod input_menu;
pub(crate) use input_menu::InputMenu;
use input_menu::text_field;
mod library;
mod scrollbar;
use scrollbar::scrollbar;

// The native caption and the editor share the same background and text.
pub(super) fn surface_colors(dark: bool) -> (u32, u32) {
    if dark {
        (0x282828, 0xf7f7f7)
    } else {
        (fluent::NEUTRAL_BACKGROUND_4, fluent::NEUTRAL_FOREGROUND_1)
    }
}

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
    primary_hover: Hsla,
    shortcut: Hsla,
    shortcut_failed: Hsla,
    control_border: Hsla,
    danger: Hsla,
    good: Hsla,
    replacement: Hsla,
    drag: Hsla,
}

impl Palette {
    fn new(cx: &App) -> Self {
        Self::for_mode(cx.theme().mode.is_dark())
    }

    fn for_mode(dark: bool) -> Self {
        let color = |light, night| Hsla::from(rgb(if dark { night } else { light }));
        let (bg, ink) = surface_colors(dark);
        let primary = color(fluent::BRAND_BACKGROUND, 0x60cdff);
        Self {
            bg: rgb(bg).into(),
            on_primary: color(fluent::NEUTRAL_BACKGROUND_1, 0x202020),
            panel: color(fluent::NEUTRAL_BACKGROUND_1, 0x1f1f1f),
            ink: rgb(ink).into(),
            muted: color(fluent::NEUTRAL_FOREGROUND_2, 0xb4b4b4),
            border: color(fluent::NEUTRAL_STROKE_1, 0x363636),
            hover: color(fluent::NEUTRAL_BACKGROUND_3_HOVER, 0x383838),
            tint: color(fluent::BRAND_BACKGROUND_2, 0x163e51),
            accent: color(fluent::BRAND_FOREGROUND_2, 0x60cdff),
            primary,
            primary_hover: if dark {
                primary.opacity(0.85)
            } else {
                rgb(fluent::BRAND_BACKGROUND_HOVER).into()
            },
            shortcut: color(fluent::NEUTRAL_FOREGROUND_3, 0x808080),
            shortcut_failed: color(fluent::STATUS_DANGER_FOREGROUND_1, 0xff0000),
            control_border: color(fluent::NEUTRAL_STROKE_ACCESSIBLE, 0x363636),
            danger: color(fluent::STATUS_DANGER_FOREGROUND_1, 0xff99a4),
            good: color(fluent::STATUS_SUCCESS_FOREGROUND_1, 0x6fd0a7),
            replacement: color(fluent::PEACH_FOREGROUND_2, 0xffaa40),
            drag: color(fluent::ORANGE_PRIMARY, 0xff9b42),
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
        .hover(move |x| x.bg(c.primary_hover))
}
fn hint(text: &'static str, c: Palette) -> Div {
    label(text, c.muted).text_size(px(12.)).line_height(px(18.))
}

// The source and destination outlines provide the drag feedback. Keep the
// pointer clear while still driving edge scrolling from the drag view.
struct DragScroll {
    scroll: ScrollHandle,
    last: std::time::Instant,
}

impl DragScroll {
    fn new(scroll: ScrollHandle) -> Self {
        Self {
            scroll,
            last: std::time::Instant::now(),
        }
    }
}

impl Render for DragScroll {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let cursor = w.mouse_position();
        // Only an active drag can schedule another frame. Stop immediately at
        // a scroll limit or when the pointer leaves the edge of the grid.
        let bounds = self.scroll.bounds();
        let now = std::time::Instant::now();
        let dt = now.duration_since(self.last).as_secs_f32().min(0.04);
        self.last = now;
        if bounds.contains(&cursor) {
            let speed =
                model::edge_speed((cursor.y - bounds.top()).into(), bounds.size.height.into());
            let mut offset = self.scroll.offset();
            let y = (offset.y + px(dt * speed)).clamp(-self.scroll.max_offset().y, px(0.));
            if y != offset.y {
                offset.y = y;
                self.scroll.set_offset(offset);
                w.request_animation_frame();
            }
        }
        Empty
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
        let bar = row().flex_shrink_0().gap(px(10.)).px(px(22.));
        let back = small("back", "\u{e72b}", c).on_click(cx.listener(|s, _, w, cx| s.back(w, cx)));
        let Some((target, name)) = target else {
            return bar.h(px(64.)).child(back).child(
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
        bar.h(px(48.))
            .child(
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
                    .text_size(px(19.))
                    .child(heading),
            )
            .child(
                side().justify_end().child(
                    small("edit-name", "\u{e70f}", c)
                        .when(!cx.has_active_drag(), |x| {
                            x.tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                        })
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.edit_metadata(target.clone(), w, cx)),
                        ),
                ),
            )
    }
}

pub(super) struct Toast {
    pub(super) text: String,
    kind: ToastKind,
    started: std::time::Instant,
    ko: bool,
    owner: WeakEntity<Editor>,
}
impl Toast {
    pub(super) fn new(
        text: String,
        kind: ToastKind,
        started: std::time::Instant,
        ko: bool,
        cx: &mut Cx,
    ) -> Entity<Self> {
        let owner = cx.weak_entity();
        cx.new(|_| Self {
            text,
            kind,
            started,
            ko,
            owner,
        })
    }
}

fn countdown_ring(remaining: f32, color: Hsla) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, w, _| {
            let center = bounds.center();
            let mut path = PathBuilder::stroke(px(1.8));
            if bounds.contains(&w.mouse_position()) {
                for x in [-5., 5.] {
                    path.move_to(center + point(px(x), px(-5.)));
                    path.line_to(center + point(px(-x), px(5.)));
                }
            } else {
                let mut track = PathBuilder::stroke(px(1.8));
                for (i, (x, y)) in countdown::ring(1.).enumerate() {
                    let pos = center + point(px(x * 9.), px(y * 9.));
                    if i == 0 {
                        track.move_to(pos)
                    } else {
                        track.line_to(pos)
                    }
                }
                if let Ok(p) = track.build() {
                    w.paint_path(p, color.opacity(0.20));
                }
                if remaining <= 0. {
                    return;
                }
                for (i, (x, y)) in countdown::ring(remaining).enumerate() {
                    let pos = center + point(px(x * 9.), px(y * 9.));
                    if i == 0 {
                        path.move_to(pos)
                    } else {
                        path.line_to(pos)
                    }
                }
            }
            if let Ok(p) = path.build() {
                w.paint_path(p, color);
            }
        },
    )
    .size(px(30.))
}

impl Render for Toast {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = Palette::new(cx);
        let kind = self.kind;
        let frame = countdown::frame(self.started.elapsed());
        let (glyph, color) = match kind {
            ToastKind::Success => ("\u{e73e}", c.good),
            ToastKind::Warning => (
                "\u{e7ba}",
                if cx.theme().mode.is_dark() {
                    rgb(0xffc76a)
                } else {
                    rgb(fluent::STATUS_WARNING_FOREGROUND_1)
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
            .bottom(px(16.))
            .justify_center()
            .opacity(frame.opacity)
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
                        rgb(fluent::NEUTRAL_STROKE_1)
                    })
                    .bg(if cx.theme().mode.is_dark() {
                        rgb(0x343434)
                    } else {
                        rgb(fluent::NEUTRAL_BACKGROUND_1)
                    })
                    .shadow_lg()
                    .child(
                        icon(glyph)
                            .text_color(color)
                            .text_size(px(17.))
                            .flex_shrink_0(),
                    )
                    .child(
                        label(self.text.clone(), c.ink)
                            .min_w_0()
                            .flex_grow(1.)
                            .whitespace_normal()
                            .line_clamp(5)
                            .text_ellipsis(),
                    )
                    .when(kind == ToastKind::Recovery, |x| {
                        x.child(
                            button("reload", c)
                                .text_color(c.accent)
                                .child(if self.ko { "새로 고침" } else { "Reload" })
                                .on_click(cx.listener(|t, _, w, cx| {
                                    let _ = t.owner.update(cx, |s, cx| {
                                        s.dismiss_toast(cx);
                                        s.form = None;
                                        s.dirty = false;
                                        s.navigate(Page::Grid, w, cx);
                                        s.send(json!({"op":"reload"}));
                                    });
                                })),
                        )
                    })
                    .child(
                        button("dismiss", c)
                            .size(px(30.))
                            .px_0()
                            .rounded_full()
                            .child(countdown_ring(frame.remaining, c.muted))
                            .on_click(cx.listener(|t, _, _, cx| {
                                let _ = t.owner.update(cx, |s, cx| s.dismiss_toast(cx));
                            })),
                    ),
            )
    }
}

impl Editor {
    fn mouse_navigation(&mut self, e: &MouseDownEvent, w: &mut Window, cx: &mut Cx) {
        if let MouseButton::Navigate(direction) = e.button {
            if !cx.has_active_drag() {
                match direction {
                    NavigationDirection::Back => self.back(w, cx),
                    NavigationDirection::Forward => self.go_forward(w, cx),
                }
            }
            cx.stop_propagation();
        }
    }
}

impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let c = Palette::new(cx);
        if !cx.has_active_drag() {
            self.dragging = None;
        }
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
            .capture_any_mouse_down(cx.listener(Self::mouse_navigation))
            .child(body)
            .when_some(self.popup.as_ref(), |x, p| {
                x.child(self.popup_view(p, w, c, cx))
            })
            .when_some(self.input_menu.as_ref(), |x, menu| x.child(menu.view()))
            .when_some(self.toast.as_ref(), |x, (toast, _)| x.child(toast.clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::{Hsla, Palette, fluent, rgb};

    fn contrast(a: Hsla, b: Hsla) -> f32 {
        let luminance = |color: Hsla| {
            let channel = |v: f32| {
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            let color = color.to_rgb();
            0.2126 * channel(color.r) + 0.7152 * channel(color.g) + 0.0722 * channel(color.b)
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn light_controls_and_labels_keep_readable_contrast() {
        let c = Palette::for_mode(false);
        for bg in [c.panel, c.hover, c.bg] {
            for fg in [c.ink, c.muted, c.shortcut, c.shortcut_failed] {
                assert!(contrast(fg, bg) >= 4.5);
            }
        }
        assert!(contrast(c.control_border, c.panel) >= 3.);
        assert!(contrast(c.accent, c.tint) >= 4.5);
        for bg in [c.primary, c.primary_hover] {
            assert!(contrast(c.on_primary, bg) >= 4.5);
        }
        for bg in [
            fluent::ORANGE_PRIMARY,
            fluent::ORANGE_TINT_10,
            fluent::ORANGE_TINT_20,
        ] {
            assert!(contrast(c.ink, rgb(bg).into()) >= 4.5);
        }
    }
}
