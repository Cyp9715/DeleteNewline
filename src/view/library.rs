use super::*;
use crate::model::{self, CardDrag, DropAction, Tile};
use std::{cell::Cell, rc::Rc};

const TILE_WIDTH: f32 = 320.;
const GAP: f32 = 8.;
const GRID_INSET: f32 = 18.;
const BUTTON_SIZE: f32 = 42.;
const TILE_RADIUS: f32 = 5.;
const INSERT_WIDTH: Pixels = px(4.);
const FADE_FRACTION: f32 = 0.55;

// Only the topmost drop area sets the insertion for this frame.
#[derive(Clone)]
struct DropPreview {
    drag: CardDrag,
    insertion: Rc<Cell<Option<Insertion>>>,
}

struct Insertion {
    line: Bounds<Pixels>,
    fade: Bounds<Pixels>,
    angle: f32,
}

impl Insertion {
    // Two edges can mean the same insertion, even on different rows. Keep
    // the line against the hovered edge and fade inward on that card only.
    fn new(card: Bounds<Pixels>, after: bool) -> Self {
        let length = card.size.width * FADE_FRACTION;
        let (line_x, fade_x, angle) = if after {
            (card.right(), card.right() - length, 270.)
        } else {
            (card.left() - INSERT_WIDTH, card.left(), 90.)
        };
        Self {
            line: Bounds::new(
                point(line_x, card.top()),
                size(INSERT_WIDTH, card.size.height),
            ),
            fade: Bounds::new(point(fade_x, card.top()), size(length, card.size.height)),
            angle,
        }
    }

    fn paint(self, color: Hsla, w: &mut Window) {
        let gradient = linear_gradient(
            self.angle,
            linear_color_stop(color.opacity(0.36), 0.),
            linear_color_stop(color.opacity(0.), 1.),
        );
        w.paint_quad(fill(self.fade, gradient));
        w.paint_quad(fill(self.line, color).corner_radii(INSERT_WIDTH * 0.5));
    }
}

fn grid_button(id: &'static str, path: &'static str, size: f32) -> Stateful<Div> {
    row()
        .id(id)
        .absolute()
        .bottom(px(GRID_INSET))
        .occlude()
        .size(px(BUTTON_SIZE))
        .rounded_full()
        .justify_center()
        .cursor_pointer()
        .bg(rgb(fluent::ORANGE_TINT_10))
        .shadow_sm()
        .hover(|x| x.bg(rgb(fluent::ORANGE_TINT_20)))
        .active(|x| x.bg(rgb(fluent::ORANGE_PRIMARY)))
        .child(
            svg()
                .path(path)
                .size(px(size))
                .text_color(rgb(fluent::NEUTRAL_FOREGROUND_1)),
        )
}

impl Editor {
    // GPUI adds the Windows frame outside this two-column client area.
    pub(crate) const MIN_GRID_WIDTH: f32 = 2. * TILE_WIDTH + GAP + 2. * GRID_INSET;

    pub(super) fn active_group(&self) -> Option<&Group> {
        let id = self.current_group.as_ref()?;
        self.groups.iter().find(|g| g.id == *id)
    }

    // Refresh untouched fields if another client edited this item. A draft
    // stays available to copy, with its old token so it cannot overwrite a save.
    pub(crate) fn sync_metadata(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(Popup::Metadata {
            target,
            original,
            name,
            description,
            group_id,
            submitting: false,
            ..
        }) = &self.popup
        else {
            return;
        };
        let replacement = match target {
            CardId::Group(id) => match self.groups.iter().find(|g| g.id == *id) {
                Some(g) if g.name == original.0 && g.description == original.1 => return,
                Some(_) => Some(target.clone()),
                None => None,
            },
            CardId::Profile(id) => match model::profile_change(&self.profiles, *id) {
                model::ProfileChange::Unchanged => return,
                model::ProfileChange::Updated(id, _) => Some(CardId::Profile(id)),
                model::ProfileChange::Removed => None,
            },
        };
        if name.read(cx).value().as_ref() != original.0
            || description.read(cx).value().as_ref() != original.1
            || *group_id != original.2
        {
            self.notify_user(
                self.l(
                    "This item changed. Copy your draft and reopen it.",
                    "항목이 변경되었습니다. 작성 중인 내용을 복사하고 다시 열어 주세요.",
                ),
                ToastKind::Warning,
                cx,
            );
            return;
        }
        self.input_menu = None;
        self.popup = None;
        w.focus(&self.root, cx);
        if let Some(next) = replacement {
            self.edit_metadata(next, w, cx);
        }
    }

    pub(super) fn edit_metadata(&mut self, target: CardId, w: &mut Window, cx: &mut Cx) {
        self.stop_recording(w, cx);
        let (name, description) = match &target {
            CardId::Group(id) => {
                let Some(group) = self.groups.iter().find(|g| g.id == *id) else {
                    return;
                };
                (&group.name, &group.description)
            }
            CardId::Profile(id) => {
                let Some(form) = self.form.as_ref().filter(|f| f.id == *id) else {
                    return;
                };
                (&form.regex_name, &form.description)
            }
        };
        // These are drafts. Cancelling the dialog leaves the live form untouched.
        let original = (name.clone(), description.clone());
        let name = field(name, "", w, cx);
        let placeholder = self.l("Optional", "선택 사항");
        let description = cx.new(|cx| {
            TextareaState::new(w, cx)
                .auto_grow(3, 6)
                .soft_wrap(true)
                .placeholder(placeholder)
                .default_value(description.clone())
        });
        name.update(cx, |s, cx| s.focus(w, cx));
        let group_id = match &target {
            CardId::Profile(id) => self
                .profiles
                .iter()
                .find(|p| p.id == *id)
                .and_then(|p| p.group.clone()),
            CardId::Group(_) => None,
        };
        self.popup = Some(Popup::Metadata {
            original: (original.0, original.1, group_id.clone()),
            group_id,
            choices: None,
            submitting: false,
            target,
            name,
            description,
        });
        cx.notify();
    }

    pub(crate) fn submit_metadata(&mut self, w: &mut Window, cx: &mut Cx) {
        self.stop_recording(w, cx);
        let Some(Popup::Metadata {
            original,
            group_id,
            choices: None,
            submitting: false,
            target,
            name,
            description,
        }) = &self.popup
        else {
            return;
        };
        let name = name.read(cx).value().trim().to_string();
        let description = description.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.notify_user(
                self.l("Enter a name.", "이름을 입력하세요."),
                ToastKind::Warning,
                cx,
            );
            return;
        }
        let command = match target {
            CardId::Group(id) => {
                let folded = name.to_lowercase();
                if self
                    .groups
                    .iter()
                    .any(|g| g.id != *id && g.name.trim().to_lowercase() == folded)
                {
                    self.notify_user(
                        self.l(
                            "This group name is already in use.",
                            "이미 사용 중인 그룹 이름입니다.",
                        ),
                        ToastKind::Warning,
                        cx,
                    );
                    return;
                }
                json!({"op":"group","group":id,"name":name,"description":description,
                    "original":{"name":original.0, "description":original.1}})
            }
            CardId::Profile(id) => {
                let command = json!({"op":"metadata","id":id,"name":name,"note":description,"group":group_id});
                self.flush(cx);
                command
            }
        };
        if let Some(Popup::Metadata { submitting, .. }) = &mut self.popup {
            *submitting = true;
        }
        self.send(command);
        cx.notify();
    }

    pub(super) fn remove_group(&mut self, id: &str, w: &mut Window, cx: &mut Cx) {
        self.popup = Some(Popup::Confirm {
            heading: self.l("Ungroup profiles?", "그룹을 해제할까요?").into(),
            detail: self.l(
                "Keep all profiles, rules and shortcuts.",
                "프로필과 규칙, 단축키는 그대로 유지됩니다.",
            ),
            label: self.l("Ungroup", "그룹 해제"),
            command: json!({"op":"ungroup","group":id}),
        });
        w.focus(&self.root, cx);
        cx.notify();
    }

    fn assign(&mut self, id: Option<String>, w: &mut Window, cx: &mut Cx) {
        if let Some(Popup::Metadata {
            group_id, choices, ..
        }) = &mut self.popup
        {
            *group_id = id;
            *choices = None;
            w.focus(&self.root, cx);
            cx.notify();
            return;
        }
        self.flush(cx);
        self.send(json!({"op":"assign","ids":self.selection.ids,"group":id}));
        self.navigate(Page::Grid, w, cx);
    }

    fn drop_into(&mut self, drag: &CardDrag, group: Option<&str>, cx: &mut Cx) {
        if self.current_group.as_deref() == group {
            return;
        }
        if let Some(ids) = drag.profiles() {
            self.send(json!({"op":"assign","ids":ids,"group":group}));
            self.selection = Selection::default();
            cx.notify();
        }
    }

    pub(super) fn group_back_button(&self, c: Palette, cx: &mut Cx) -> Stateful<Div> {
        button("group-back", c)
            .gap(px(6.))
            .child(icon("\u{e72b}"))
            .child(self.l("All", "전체"))
            .on_click(cx.listener(|s, _, w, cx| s.enter_group(None, w, cx)))
            .drag_over::<CardDrag>(move |x, _, _, _| x.bg(c.drag.opacity(0.20)).text_color(c.drag))
            .on_drop(cx.listener(|s, drag: &CardDrag, w, cx| {
                s.drop_into(drag, None, cx);
                s.enter_group(None, w, cx);
            }))
    }

    fn drop_card(&mut self, drag: &CardDrag, target: &CardId, action: DropAction, cx: &mut Cx) {
        match action {
            DropAction::Join => match target {
                CardId::Group(id) => self.drop_into(drag, Some(id), cx),
                CardId::Profile(id) => {
                    if let Some(mut ids) = drag.profiles() {
                        ids.push(*id);
                        self.send(json!({"op":"combine","ids":ids}));
                        self.selection = Selection::default();
                        cx.notify();
                    }
                }
            },
            DropAction::Insert { after } => {
                if let Some(group) = &self.current_group {
                    if let CardId::Profile(id) = target
                        && let Some(ids) = drag.profiles()
                        && let Some(order) =
                            model::reorder(&self.profiles, Some(group), &ids, *id, after)
                    {
                        self.send(json!({"op":"reorder","ids":order}));
                    }
                } else {
                    self.send(
                        json!({"op":"arrange","cards":drag.cards(),"target":target,"after":after}),
                    );
                }
            }
        }
    }

    // One hit area per card extends halfway through the gap. The preview
    // and mouse-up use the same measured bounds even after a resize.
    fn drop_area(
        &self,
        target: CardId,
        index: usize,
        layout: &ScrollHandle,
        preview: Option<DropPreview>,
        c: Palette,
        cx: &mut Cx,
    ) -> Div {
        let inside = self.current_group.is_some();
        let layout = layout.clone();
        let action = move |drag: &CardDrag, id: &CardId, w: &Window| {
            let bounds = layout.bounds_for_item(index)?;
            let mouse = w.mouse_position() - bounds.origin;
            let zone = model::DropZone::at(
                mouse.x.into(),
                mouse.y.into(),
                bounds.size.width.into(),
                bounds.size.height.into(),
            );
            drag.action(id, index, inside, zone)
        };
        let area = div().absolute().inset(px(-GAP / 2.));
        let area = if let Some(preview) = preview {
            let hover = target.clone();
            let indicator = action.clone();
            // Adjacent hit areas share their boundary. Use GPUI's topmost
            // hit for both the preview and the drop, including in row gaps.
            area.block_mouse_except_scroll().child(
                canvas(
                    |bounds, w, _| {
                        bounds
                            .contains(&w.mouse_position())
                            .then(|| w.insert_hitbox(bounds, HitboxBehavior::Normal))
                    },
                    move |bounds, hit, w, _| {
                        if !hit.is_some_and(|hit| hit.is_hovered(w)) {
                            return;
                        }
                        let Some(action) = indicator(&preview.drag, &hover, w) else {
                            return;
                        };
                        let card = bounds.inset(px(GAP / 2.));
                        match action {
                            DropAction::Join => w.paint_quad(
                                outline(card, c.drag, BorderStyle::Solid)
                                    .background(c.drag.opacity(0.22))
                                    .corner_radii(px(TILE_RADIUS))
                                    .border_widths(px(2.)),
                            ),
                            DropAction::Insert { after } => {
                                preview.insertion.set(Some(Insertion::new(card, after)));
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
        } else {
            area
        };
        area.on_drop(cx.listener(move |s, drag: &CardDrag, w, cx| {
            if let Some(action) = action(drag, &target, w) {
                s.drop_card(drag, &target, action, cx);
            }
        }))
    }

    fn single_tile(&self, p: &Profile, c: Palette, cx: &mut Cx) -> Stateful<Div> {
        let id = p.id;
        let selected = self.selection.ids.contains(&id);
        let name = if p.regex_name.is_empty() {
            self.l("Untitled", "이름 없음").to_owned()
        } else {
            p.regex_name.clone()
        };
        col()
            .id(("profile", id))
            .relative()
            .gap(px(2.))
            .w(px(TILE_WIDTH))
            .h(px(92.))
            .flex_shrink_0()
            .px(px(if selected { 11. } else { 12. }))
            .py(px(if selected { 7. } else { 8. }))
            .bg(c.panel)
            .rounded(px(TILE_RADIUS))
            .border_color(if selected { c.accent } else { c.border })
            .border(px(if selected { 2. } else { 1. }))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .child(
                row()
                    .items_start()
                    .min_w_0()
                    .gap(px(8.))
                    .child(
                        flex()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(16.))
                            .child(name),
                    )
                    .child(
                        label(
                            p.shortcut.clone(),
                            if p.failed {
                                c.shortcut_failed
                            } else {
                                c.shortcut
                            },
                        )
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD),
                    ),
            )
            .when(!p.description.trim().is_empty(), |x| {
                x.child(
                    col()
                        .min_h_0()
                        .flex_1()
                        .justify_center()
                        .overflow_hidden()
                        .child(
                            div()
                                .text_size(px(11.))
                                .line_height(px(16.))
                                .whitespace_normal()
                                .line_clamp(3)
                                .text_ellipsis()
                                .child(p.description.clone()),
                        ),
                )
            })
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                cx.stop_propagation();
                let m = e.modifiers();
                if e.click_count() >= 2 && !m.control && !m.shift {
                    s.open(id, w, cx);
                } else {
                    s.choose(CardId::Profile(id), m, w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    if !s.selection.ids.contains(&id) {
                        s.choose(CardId::Profile(id), Modifiers::default(), w, cx);
                    }
                    s.popup = Some(Popup::Context(e.position));
                    cx.notify();
                }),
            )
    }

    fn folder_tile(
        &self,
        g: &Group,
        members: &[&Profile],
        c: Palette,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let selected = self.selection.groups.contains(&g.id);
        let context_id = g.id.clone();
        let open_id = g.id.clone();
        let group = g.id.clone();
        let count = members.len();
        let caption = if count == 0 {
            self.l("Drop profiles here", "여기에 프로필을 놓으세요")
                .to_owned()
        } else {
            members
                .iter()
                .take(3)
                .map(|p| {
                    if p.regex_name.is_empty() {
                        self.l("Untitled", "이름 없음")
                    } else {
                        p.regex_name.as_str()
                    }
                })
                .collect::<Vec<_>>()
                .join("  ·  ")
        };
        let mut preview = div()
            .flex()
            .flex_wrap()
            .size(px(50.))
            .gap(px(4.))
            .flex_shrink_0();
        for i in 0..4 {
            let occupied = i < count;
            let glyph = if i == 3 && count > 4 {
                format!("+{}", count - 3)
            } else {
                members
                    .get(i)
                    .and_then(|p| p.regex_name.chars().next())
                    .unwrap_or(' ')
                    .to_string()
            };
            preview = preview.child(
                row()
                    .justify_center()
                    .size(px(23.))
                    .rounded(px(4.))
                    .bg(if occupied { c.tint } else { c.bg })
                    .text_color(c.accent)
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .overflow_hidden()
                    .child(glyph),
            );
        }
        row()
            .id(SharedString::from(format!("folder-{group}")))
            .w(px(TILE_WIDTH))
            .h(px(92.))
            .flex_shrink_0()
            .p(px(if selected { 12. } else { 13. }))
            .gap(px(13.))
            .rounded(px(TILE_RADIUS))
            .bg(c.panel)
            .border_color(if selected { c.accent } else { c.border })
            .border(px(if selected { 2. } else { 1. }))
            .cursor_pointer()
            .hover(move |x| x.bg(c.hover))
            .child(preview)
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap(px(6.))
                    .child(
                        row()
                            .gap_2()
                            .child(
                                flex()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(16.))
                                    .child(g.name.clone()),
                            )
                            .child(
                                label(count.to_string(), c.accent)
                                    .px_2()
                                    .rounded_full()
                                    .bg(c.tint),
                            ),
                    )
                    .child(label(caption, c.muted).text_size(px(12.)).truncate()),
            )
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                cx.stop_propagation();
                let m = e.modifiers();
                if e.click_count() >= 2 && !m.control && !m.shift {
                    s.enter_group(Some(open_id.clone()), w, cx);
                } else {
                    s.choose(CardId::Group(open_id.clone()), m, w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    if !s.selection.groups.contains(&context_id) {
                        s.choose(
                            CardId::Group(context_id.clone()),
                            Modifiers::default(),
                            w,
                            cx,
                        );
                    }
                    s.popup = Some(Popup::Context(e.position));
                    cx.notify();
                }),
            )
    }

    pub(super) fn grid(&self, c: Palette, cx: &mut Cx) -> Div {
        let items = self.visible_cards();
        let filtered = self.filter.active();
        let selection = if filtered {
            None
        } else {
            self.selection.drag_selection()
        };
        let layout = ScrollHandle::new();
        let mut moving_count = 0;
        let preview = match &self.dragging {
            Some(DragOrigin::Cards(drag)) => Some(DropPreview {
                drag: drag.clone(),
                insertion: Rc::default(),
            }),
            _ => None,
        };
        let mut cards = div()
            .id("cards")
            .track_scroll(&layout)
            .flex()
            .flex_wrap()
            .items_start()
            .content_start()
            .gap(px(GAP))
            .w_full()
            .flex_shrink_0();
        let empty = items.is_empty();
        for (index, item) in items.into_iter().enumerate() {
            let id = item.id();
            let card = match item {
                Tile::Single(p) => self.single_tile(p, c, cx),
                Tile::Folder(g, members) => self.folder_tile(g, &members, c, cx),
            };
            // Only the unfiltered layout has unambiguous drop positions.
            if filtered {
                cards = cards.child(card);
                continue;
            }
            let drag = CardDrag::new(id.clone(), index, &selection);
            let scroll = self.grid_scroll.clone();
            let editor = cx.entity().downgrade();
            let moving = preview
                .as_ref()
                .is_some_and(|p| p.drag.cards().binary_search(&id).is_ok());
            let folder = matches!(id, CardId::Group(_));
            let card = card
                .relative()
                .when(moving, |x| {
                    x.when(folder, |x| x.p(px(12.)))
                        .when(!folder, |x| x.px(px(11.)).py(px(7.)))
                        .border_2()
                        .border_dashed()
                        .border_color(c.drag)
                        .bg(c.drag.opacity(0.07))
                })
                .on_drag(drag, move |drag, _, _, cx| {
                    let _ = editor.update(cx, |s, cx| {
                        s.dragging = Some(DragOrigin::Cards(drag.clone()));
                        cx.notify();
                    });
                    cx.new(|_| DragScroll::new(scroll.clone()))
                });
            // The hit area is a sibling so the tile's content mask cannot
            // crop the drop indicator at the inside edge of its border.
            cards = cards.child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .child(card)
                    .child(self.drop_area(id, index, &layout, preview.clone(), c, cx)),
            );
            moving_count += usize::from(moving);
        }
        // An MCP refresh can remove a card while the pointer is down.
        if let Some(preview) = preview.filter(|p| moving_count == p.drag.cards().len()) {
            cards = cards.child(
                canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        if let Some(insertion) = preview.insertion.take() {
                            insertion.paint(c.drag, w);
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        }
        let settings_tip = self.l("Settings", "설정");
        let add_tip = self.l("Add profile", "프로필 추가");
        col()
            .relative()
            .min_h_0()
            .flex_1()
            .child(
                col()
                    .id("grid")
                    .track_scroll(&self.grid_scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(GRID_INSET))
                    // Let the last row scroll clear of the floating buttons
                    // without reserving a footer or changing the grid width.
                    .pb(px(GRID_INSET + BUTTON_SIZE + GAP))
                    .when(self.current_group.is_none(), |x| x.pt(px(GRID_INSET)))
                    .on_click(cx.listener(|s, _, w, cx| {
                        if s.search.is_some() || !s.selection.is_empty() {
                            s.selection = Selection::default();
                            w.focus(&s.root, cx);
                            cx.notify();
                        }
                    }))
                    .when(empty && filtered, |x| {
                        x.child(row().justify_center().pt(px(85.)).child(label(
                            self.l("No matching cards", "검색 결과가 없습니다"),
                            c.muted,
                        )))
                    })
                    .when(empty && !filtered, |x| {
                        x.child(
                            col()
                                .items_center()
                                .pt(px(85.))
                                .gap(px(12.))
                                .child(
                                    row()
                                        .size(px(52.))
                                        .rounded(px(12.))
                                        .bg(rgb(0x303030))
                                        .justify_center()
                                        .child(img(self.logo.clone()).size(px(42.))),
                                )
                                .child(title(self.l("No profiles yet", "프로필이 없습니다")))
                                .child(label(
                                    self.l(
                                        "Use + to add a shortcut profile.",
                                        "오른쪽 아래 + 버튼으로 단축키를 추가하세요.",
                                    ),
                                    c.muted,
                                )),
                        )
                    })
                    .child(cards),
            )
            .child(scrollbar("grid-scrollbar", &self.grid_scroll, true))
            .when_some(self.search.as_ref(), |x, search| {
                x.child(
                    div()
                        .id("card-search")
                        .absolute()
                        .bottom(px(24.))
                        .left(relative(0.5))
                        .ml(px(-130.))
                        .w(px(260.))
                        .occlude()
                        .rounded(px(5.))
                        .bg(c.panel)
                        .shadow_sm()
                        .child(text_field(
                            search,
                            false,
                            cx,
                            Input::new(search)
                                .prefix(icon("\u{e721}").text_color(c.muted))
                                .suffix(
                                    small("close-search", "\u{e711}", c).size(px(22.)).on_click(
                                        cx.listener(|s, _, w, cx| {
                                            if s.search.is_some() {
                                                s.toggle_search(w, cx);
                                            }
                                        }),
                                    ),
                                ),
                        )),
                )
            })
            // Let drops through to the last row under the floating controls.
            .when(!cx.has_active_drag(), |x| {
                x.child(
                    grid_button("settings", icons::SETTINGS, 22.)
                        .left(px(GRID_INSET))
                        .tooltip(move |w, cx| Tooltip::new(settings_tip).build(w, cx))
                        .on_click(cx.listener(|s, _, w, cx| s.navigate(Page::Settings, w, cx))),
                )
                .child(
                    grid_button("add", icons::ADD, 24.)
                        .right(px(GRID_INSET))
                        .tooltip(move |w, cx| Tooltip::new(add_tip).build(w, cx))
                        .on_click(cx.listener(|s, _, _, _| {
                            s.send(json!({"op":"new","group":s.current_group}))
                        })),
                )
            })
    }

    pub(super) fn popup_view(
        &self,
        popup: &Popup,
        w: &Window,
        c: Palette,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let context = matches!(popup, Popup::Context(_));
        // GPUI excludes the underlying hitbox from mouse capture for each
        // occluding layer. Back should close the popup over either surface.
        let overlay = row()
            .id("overlay")
            .absolute()
            .inset_0()
            .occlude()
            .capture_any_mouse_down(cx.listener(Self::mouse_navigation))
            .justify_center()
            .when(!context, |x| x.bg(black().opacity(0.38)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|s, _, w, cx| s.cancel_popup(w, cx)),
            );
        let surface = card(c)
            .id("popup")
            .w(px(360.))
            .gap(px(14.))
            .shadow_lg()
            .occlude()
            .capture_any_mouse_down(cx.listener(Self::mouse_navigation))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        match popup {
            Popup::Confirm {
                heading,
                detail,
                label: accept,
                command,
            } => {
                let destructive = command["op"] == "delete";
                overlay.child(
                    surface
                        .w(px(420.))
                        .p(px(20.))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(17.))
                                .child(heading.clone()),
                        )
                        .child(label(*detail, c.muted).whitespace_normal())
                        .child(
                            row()
                                .justify_end()
                                .gap_2()
                                .child(
                                    button("cancel", c)
                                        .child(self.l("Cancel", "취소"))
                                        .on_click(cx.listener(|s, _, w, cx| s.cancel_popup(w, cx))),
                                )
                                .child(
                                    action("confirm", c)
                                        .when(destructive, |x| {
                                            x.bg(rgb(fluent::STATUS_DANGER_BACKGROUND_3))
                                                .text_color(white())
                                                .hover(|s| {
                                                    s.bg(rgb(
                                                        fluent::STATUS_DANGER_BACKGROUND_3_HOVER,
                                                    ))
                                                })
                                        })
                                        .child(*accept)
                                        .on_click(cx.listener(|s, _, w, cx| {
                                            if let Some(Popup::Confirm { command, .. }) =
                                                s.popup.take()
                                            {
                                                s.send(command);
                                            }
                                            w.focus(&s.root, cx);
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
            }
            Popup::Metadata {
                group_id,
                choices: None,
                target,
                name,
                description,
                ..
            } => {
                let group = matches!(target, CardId::Group(_));
                let name_label = if group {
                    self.l("Group name", "그룹 이름")
                } else {
                    self.l("Regex name", "정규식 이름")
                };
                let field_label = |text: &'static str| label(text, c.ink);
                let current = self
                    .groups
                    .iter()
                    .find(|g| Some(&g.id) == group_id.as_ref())
                    .map_or_else(|| self.l("Ungrouped", "미분류"), |g| g.name.as_str());
                overlay.child(
                    surface
                        .w(px(420.))
                        .p(px(20.))
                        .child(
                            col()
                                .gap_1()
                                .child(field_label(name_label))
                                .child(text_field(name, false, cx, Input::new(name))),
                        )
                        .child(
                            col()
                                .gap_1()
                                .child(field_label(self.l("Description", "설명")))
                                .child(text_field(
                                    description,
                                    false,
                                    cx,
                                    Textarea::new(description),
                                )),
                        )
                        .when(!group, |x| {
                            x.child(
                                col()
                                    .gap_1()
                                    .child(field_label(self.l("Group", "그룹")))
                                    .child(
                                        button("assign", c)
                                            .justify_start()
                                            .w_full()
                                            .min_w_0()
                                            .bg(c.bg)
                                            .border_1()
                                            .border_color(c.control_border)
                                            .child(icon("\u{e8b7}"))
                                            .child(flex().truncate().child(current.to_owned()))
                                            .child(icon("\u{e70d}").text_size(px(11.)))
                                            .on_click(cx.listener(|s, _, w, cx| {
                                                if let Some(Popup::Metadata { choices, .. }) =
                                                    &mut s.popup
                                                {
                                                    *choices = Some(ScrollHandle::new());
                                                }
                                                w.focus(&s.root, cx);
                                                cx.notify();
                                            })),
                                    ),
                            )
                        })
                        .child(
                            row()
                                .justify_end()
                                .gap_2()
                                .child(
                                    button("cancel", c)
                                        .child(self.l("Cancel", "취소"))
                                        .on_click(cx.listener(|s, _, w, cx| s.cancel_popup(w, cx))),
                                )
                                .child(
                                    action("save", c).child(self.l("Save", "저장")).on_click(
                                        cx.listener(|s, _, w, cx| s.submit_metadata(w, cx)),
                                    ),
                                ),
                        ),
                )
            }
            Popup::Move(scroll)
            | Popup::Metadata {
                choices: Some(scroll),
                ..
            } => {
                let mut list = col()
                    .id("choices")
                    .max_h(px(280.))
                    .overflow_y_scroll()
                    .track_scroll(scroll)
                    .pr(px(18.))
                    .gap_1()
                    .child(
                        button("none", c)
                            .justify_start()
                            .child(self.l("Ungrouped", "미분류"))
                            .on_click(cx.listener(|s, _, w, cx| s.assign(None, w, cx))),
                    );
                for (i, g) in self.groups.iter().enumerate() {
                    let id = g.id.clone();
                    list = list.child(
                        button(("assign", i), c)
                            .justify_start()
                            .child(icon("\u{e8b7}"))
                            .child(div().truncate().child(g.name.clone()))
                            .on_click(
                                cx.listener(move |s, _, w, cx| s.assign(Some(id.clone()), w, cx)),
                            ),
                    );
                }
                overlay.child(
                    surface
                        .child(title(self.l("Move to group", "그룹 이동")))
                        .child(col().relative().child(list).child(scrollbar(
                            "choices-scrollbar",
                            scroll,
                            false,
                        )))
                        .child(
                            button("cancel", c)
                                .child(self.l("Cancel", "취소"))
                                .on_click(cx.listener(|s, _, w, cx| s.cancel_popup(w, cx))),
                        ),
                )
            }
            Popup::Context(pos) => {
                let size = w.viewport_size();
                let profiles_only = self.selection.groups.is_empty();
                let one_group = (self.selection.len() == 1)
                    .then(|| self.selection.groups.first().cloned())
                    .flatten();
                let can_move_out = profiles_only && self.current_group.is_some();
                let can_edit = profiles_only && self.selection.ids.len() == 1;
                let rows = 1
                    + usize::from(can_edit)
                    + usize::from(can_move_out)
                    + usize::from(profiles_only)
                    + 2 * usize::from(one_group.is_some());
                let delete = if one_group.is_some() {
                    self.l("Delete group", "그룹 삭제")
                } else if profiles_only {
                    self.l("Delete", "삭제")
                } else {
                    self.l("Delete selection", "선택 항목 삭제")
                };
                overlay.child(
                    surface
                        .absolute()
                        .left(pos.x.min(size.width - px(190.)))
                        .top(pos.y.min(size.height - px(16. + 36. * rows as f32)))
                        .w(px(178.))
                        .p(px(5.))
                        .gap_1()
                        .when(can_edit, |x| {
                            x.child(
                                button("edit", c)
                                    .justify_start()
                                    .child(icon("\u{e70f}"))
                                    .child(self.l("Edit", "편집"))
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        if let Some(id) = s.selection.ids.first().copied() {
                                            s.open(id, w, cx);
                                        }
                                    })),
                            )
                        })
                        .when_some(one_group, |x, id| {
                            let edit_id = id.clone();
                            x.child(
                                button("edit-group", c)
                                    .justify_start()
                                    .child(icon("\u{e70f}"))
                                    .child(self.l("Edit group", "그룹 편집"))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.edit_metadata(CardId::Group(edit_id.clone()), w, cx);
                                    })),
                            )
                            .child(
                                button("ungroup", c)
                                    .justify_start()
                                    .child(icon("\u{e8a7}"))
                                    .child(self.l("Ungroup", "그룹 해제"))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.popup = None;
                                        s.remove_group(&id, w, cx);
                                        cx.notify();
                                    })),
                            )
                        })
                        .when(can_move_out, |x| {
                            x.child(
                                button("remove-from-group", c)
                                    .justify_start()
                                    .child(icon("\u{e8a7}"))
                                    .child(self.l("Remove from group", "그룹에서 꺼내기"))
                                    .on_click(cx.listener(|s, _, w, cx| s.assign(None, w, cx))),
                            )
                        })
                        .when(profiles_only, |x| {
                            x.child(
                                button("move-selected", c)
                                    .justify_start()
                                    .child(icon("\u{e8b7}"))
                                    .child(self.l("Move to group", "그룹 이동"))
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.popup = Some(Popup::Move(ScrollHandle::new()));
                                        cx.notify();
                                    })),
                            )
                        })
                        .child(
                            button("delete", c)
                                .justify_start()
                                .text_color(c.danger)
                                .child(icon("\u{e74d}"))
                                .child(delete)
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.popup = None;
                                    s.delete(w, cx);
                                    cx.notify();
                                })),
                        ),
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Bounds, FADE_FRACTION, GAP, GRID_INSET, Insertion, Pixels, TILE_WIDTH, point, px, size,
    };

    fn card(col: usize, row: usize) -> Bounds<Pixels> {
        Bounds::new(
            point(
                px(GRID_INSET + (TILE_WIDTH + GAP) * col as f32),
                px(GRID_INSET + (92. + GAP) * row as f32),
            ),
            size(px(TILE_WIDTH), px(92.)),
        )
    }

    #[test]
    fn the_same_gap_highlights_only_the_hovered_card() {
        let a = card(0, 0);
        let b = card(1, 0);
        let right = Insertion::new(a, true);
        let left = Insertion::new(b, false);
        assert_eq!(right.line.left(), a.right());
        assert_eq!(left.line.right(), b.left());
        assert!(right.line.right() <= left.line.left());
        assert_eq!(right.fade.right(), right.line.left());
        assert_eq!(left.fade.left(), left.line.right());
        assert_eq!(right.angle, 270.);
        assert_eq!(left.angle, 90.);
        for marker in [left, right] {
            assert_eq!(marker.fade.size.width, px(TILE_WIDTH * FADE_FRACTION));
            assert_eq!(marker.line.size.height, a.size.height);
            assert_eq!(marker.fade.size.height, a.size.height);
        }
    }

    #[test]
    fn wrapped_insertions_stay_on_the_hovered_row() {
        for columns in [2, 3, 5] {
            let last = card(columns - 1, 0);
            let next = card(0, 1);
            let end = Insertion::new(last, true);
            let start = Insertion::new(next, false);
            assert_eq!(end.line.top(), last.top());
            assert_eq!(end.fade.top(), last.top());
            assert_eq!(start.line.top(), next.top());
            assert_eq!(start.fade.top(), next.top());
            assert!(end.line.right() < last.right() + px(GRID_INSET - 8.));
            assert!(start.line.left() > px(0.));
        }
    }

    #[test]
    fn both_edges_preserve_reorder_for_every_selection_in_a_six_card_group() {
        use crate::{
            model::{CardDrag, CardId, DropAction, DropZone, reorder},
            protocol::Profile,
        };

        let profiles = [8, 12, 4, 1, 9, 2].map(|id| Profile {
            id,
            group: Some("group".into()),
            ..Default::default()
        });
        for mask in 1usize..1 << profiles.len() {
            let moving: Vec<_> = profiles
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, p)| p.id)
                .collect();
            let mut cards: Vec<_> = moving.iter().copied().map(CardId::Profile).collect();
            cards.sort();
            let drag = CardDrag::new(
                CardId::Profile(moving[0]),
                mask.trailing_zeros() as usize,
                &Some(cards.into()),
            );
            for (index, target) in profiles.iter().enumerate() {
                if moving.contains(&target.id) {
                    continue;
                }
                for (x, expected_after) in [(1., false), (TILE_WIDTH - 1., true)] {
                    let zone = DropZone::at(x, 45., TILE_WIDTH, 92.);
                    let Some(DropAction::Insert { after }) =
                        drag.action(&CardId::Profile(target.id), index, true, zone)
                    else {
                        panic!("expected insertion at the hovered edge");
                    };
                    assert_eq!(after, expected_after);
                    let order = reorder(&profiles, Some("group"), &moving, target.id, after)
                        .unwrap_or_else(|| profiles.iter().map(|p| p.id).collect());
                    let anchor = order.iter().position(|id| *id == target.id).unwrap();
                    let start = if after {
                        anchor + 1
                    } else {
                        anchor - moving.len()
                    };
                    assert_eq!(order[start..start + moving.len()], moving);
                }
            }
        }
    }
}
