use super::*;
use crate::model::{self, CardDrag, DropAction, Tile};

const TILE_WIDTH: f32 = 320.;
const GAP: f32 = 8.;
const GRID_INSET: f32 = 18.;
const ADD_SIZE: f32 = 48.;
const TILE_RADIUS: f32 = 5.;

impl Editor {
    // GPUI adds the Windows frame outside this two-column client area.
    pub(crate) const MIN_GRID_WIDTH: f32 = 2. * TILE_WIDTH + GAP + 2. * GRID_INSET;

    pub(super) fn active_group(&self) -> Option<&Group> {
        let id = self.current_group.as_ref()?;
        self.groups.iter().find(|g| g.id == *id)
    }

    pub(super) fn edit_metadata(&mut self, target: CardId, w: &mut Window, cx: &mut Cx) {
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
        let name = field(name, "", false, w, cx);
        let description = field(description, self.l("Optional", "선택 사항"), false, w, cx);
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
            shortcut: None,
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
            shortcut,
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
        match target {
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
                self.send(json!({"op":"group","group":id,"name":name,"description":description}));
            }
            CardId::Profile(id) => {
                let command = json!({"op":"metadata","id":id,"name":name,"note":description,"group":group_id,
                    "key":shortcut.as_ref().map(|v|v.0),"modifiers":shortcut.as_ref().map(|v|v.1)});
                self.flush(cx);
                if let Some(Popup::Metadata { submitting, .. }) = &mut self.popup {
                    *submitting = true;
                }
                self.send(command);
                cx.notify();
                return;
            }
        }
        self.popup = None;
        w.focus(&self.root);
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
        w.focus(&self.root);
        cx.notify();
    }

    fn assign(&mut self, id: Option<String>, w: &mut Window, cx: &mut Cx) {
        if let Some(Popup::Metadata {
            group_id, choices, ..
        }) = &mut self.popup
        {
            *group_id = id;
            *choices = None;
            w.focus(&self.root);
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
        // Hit testing includes half the gap. Paint on the measured outer
        // card, even in the first frame after the pointer enters the gap.
        let area = if let Some(DragOrigin::Cards(drag)) = &self.dragging {
            let drag = drag.clone();
            let hover = target.clone();
            let indicator = action.clone();
            area.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        if !bounds.contains(&w.mouse_position()) {
                            return;
                        }
                        let Some(action) = indicator(&drag, &hover, w) else {
                            return;
                        };
                        let rect = bounds.inset(px(GAP / 2.));
                        let mut mark = outline(rect, c.drag, BorderStyle::Solid)
                            .background(c.drag.opacity(0.13))
                            .corner_radii(px(TILE_RADIUS))
                            .border_widths(px(2.));
                        match action {
                            DropAction::Join => mark = mark.background(c.drag.opacity(0.22)),
                            DropAction::Insert { after: false } => mark.border_widths.left = px(4.),
                            DropAction::Insert { after: true } => mark.border_widths.right = px(4.),
                        }
                        w.paint_quad(mark);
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
                            rgb(if p.failed { 0xff0000 } else { 0x808080 }).into(),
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
            .tooltip({
                let title = SharedString::from(if p.description.trim().is_empty() {
                    p.regex_name.clone()
                } else {
                    format!("{}\n{}", p.regex_name, p.description)
                });
                move |w, cx| Tooltip::new(title.clone()).build(w, cx)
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
            .when(!g.description.trim().is_empty(), |x| {
                let description = SharedString::from(g.description.clone());
                x.tooltip(move |w, cx| Tooltip::new(description.clone()).build(w, cx))
            })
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
        let items = model::tiles(&self.profiles, &self.groups, self.current_group.as_deref());
        let selection = self.selection.drag_selection();
        let layout = ScrollHandle::new();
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
            let drag = CardDrag::new(id.clone(), index, &selection);
            let count = drag.cards().len();
            let (card, name) = match item {
                Tile::Single(p) => (self.single_tile(p, c, cx), &p.regex_name),
                Tile::Folder(g, members) => (self.folder_tile(g, &members, c, cx), &g.name),
            };
            let caption = if count == 1 {
                if name.is_empty() {
                    self.l("Untitled", "이름 없음").to_owned()
                } else {
                    name.clone()
                }
            } else if self.settings.ko {
                format!("{count}개 항목")
            } else {
                format!("{count} items")
            };
            let scroll = self.grid_scroll.clone();
            let editor = cx.entity().downgrade();
            let moving = matches!(&self.dragging, Some(DragOrigin::Cards(d)) if d.cards().binary_search(&id).is_ok());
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
                    cx.new(|_| DragLabel::new(caption.clone(), Some(scroll.clone())))
                });
            // The hit area is a sibling so the tile's content mask cannot
            // crop the drop indicator at the inside edge of its border.
            cards = cards.child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .child(card)
                    .child(self.drop_area(id, index, &layout, c, cx)),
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
                    .pb(px(GRID_INSET + ADD_SIZE + GAP))
                    .when(self.current_group.is_none(), |x| x.pt(px(GRID_INSET)))
                    .on_click(cx.listener(|s, _, w, cx| {
                        if !s.selection.is_empty() {
                            s.selection = Selection::default();
                            w.focus(&s.root);
                            cx.notify();
                        }
                    }))
                    .when(empty, |x| {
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
            // Let drops through to the last row under the floating controls.
            .when(!cx.has_active_drag(), |x| {
                x.child(
                    action("settings", c)
                        .absolute()
                        .left(px(GRID_INSET))
                        .bottom(px(GRID_INSET))
                        .occlude()
                        .px_0()
                        .size(px(ADD_SIZE))
                        .rounded_full()
                        .shadow_md()
                        .child(icon("\u{e713}").text_size(px(18.)))
                        .tooltip(move |w, cx| Tooltip::new(settings_tip).build(w, cx))
                        .on_click(cx.listener(|s, _, w, cx| s.navigate(Page::Settings, w, cx))),
                )
                .child(
                    action("add", c)
                        .absolute()
                        .bottom(px(GRID_INSET))
                        .right(px(GRID_INSET))
                        .occlude()
                        .px_0()
                        .size(px(ADD_SIZE))
                        .rounded_full()
                        .shadow_md()
                        .tooltip(move |w, cx| Tooltip::new(add_tip).build(w, cx))
                        .child(icon("\u{e710}").text_size(px(20.)))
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
        let overlay = row()
            .id("overlay")
            .absolute()
            .inset_0()
            .occlude()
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
                                            x.bg(rgb(0xb42332))
                                                .text_color(white())
                                                .hover(|s| s.bg(rgb(0xc12b3a)))
                                        })
                                        .child(*accept)
                                        .on_click(cx.listener(|s, _, w, cx| {
                                            if let Some(Popup::Confirm { command, .. }) =
                                                s.popup.take()
                                            {
                                                s.send(command);
                                            }
                                            w.focus(&s.root);
                                            cx.notify();
                                        })),
                                ),
                        ),
                )
            }
            Popup::Metadata {
                shortcut,
                group_id,
                choices: None,
                target,
                name,
                description,
                ..
            } => {
                let group = matches!(target, CardId::Group(_));
                let caption = if group {
                    self.l("Edit group", "그룹 편집")
                } else {
                    self.l("Edit regex", "정규식 편집")
                };
                let name_label = if group {
                    self.l("Group name", "그룹 이름")
                } else {
                    self.l("Regex name", "정규식 이름")
                };
                let profile = match target {
                    CardId::Profile(id) => self.profiles.iter().find(|p| p.id == *id),
                    CardId::Group(_) => None,
                };
                let key = shortcut
                    .as_ref()
                    .map(|v| v.2.as_str())
                    .unwrap_or_else(|| profile.map_or("", |p| p.shortcut.as_str()));
                let failed = shortcut.is_none() && profile.is_some_and(|p| p.failed);
                let key_label = if self.recording {
                    self.l("Press a shortcut…", "단축키를 누르세요…")
                } else if key.is_empty() {
                    self.l("Click to set a shortcut", "클릭하여 단축키 지정")
                } else {
                    key
                };
                let current = self
                    .groups
                    .iter()
                    .find(|g| Some(&g.id) == group_id.as_ref())
                    .map_or_else(|| self.l("Ungrouped", "미분류"), |g| g.name.as_str());
                overlay.child(
                    surface
                        .w(px(420.))
                        .p(px(20.))
                        .child(title(caption))
                        .child(
                            col()
                                .gap_1()
                                .child(label(name_label, c.ink))
                                .child(Input::new(name)),
                        )
                        .child(
                            col()
                                .gap_1()
                                .child(label(self.l("Description", "설명"), c.ink))
                                .child(Input::new(description)),
                        )
                        .when(!group, |x| {
                            x.child(
                                row()
                                    .gap_2()
                                    .child(label(self.l("Shortcut", "단축키"), c.ink).w(px(72.)))
                                    .child(
                                        button("record", c)
                                            .track_focus(&self.recorder)
                                            .min_w_0()
                                            .flex_1()
                                            .bg(c.bg)
                                            .border_1()
                                            .border_color(if self.recording {
                                                c.accent
                                            } else {
                                                c.border
                                            })
                                            .text_color(if self.recording {
                                                c.accent
                                            } else if failed {
                                                c.danger
                                            } else {
                                                c.ink
                                            })
                                            .child(div().truncate().child(key_label.to_owned()))
                                            .on_click(cx.listener(|s, _, w, cx| {
                                                s.recording = !s.recording;
                                                if s.recording {
                                                    w.focus(&s.recorder);
                                                } else {
                                                    w.focus(&s.root);
                                                }
                                                s.record_state(w);
                                                cx.notify();
                                            })),
                                    )
                                    .when(!key.is_empty(), |x| {
                                        x.child(small("clear-key", "\u{e711}", c).on_click(
                                            cx.listener(|s, _, w, cx| {
                                                s.set_shortcut(0, 0, "", w, cx)
                                            }),
                                        ))
                                    }),
                            )
                            .child(
                                row()
                                    .gap_2()
                                    .child(label(self.l("Group", "그룹"), c.ink).w(px(72.)))
                                    .child(
                                        button("assign", c)
                                            .justify_start()
                                            .flex_1()
                                            .min_w_0()
                                            .bg(c.bg)
                                            .border_1()
                                            .border_color(c.border)
                                            .child(icon("\u{e8b7}"))
                                            .child(flex().truncate().child(current.to_owned()))
                                            .child(icon("\u{e70d}").text_size(px(11.)))
                                            .on_click(cx.listener(|s, _, w, cx| {
                                                s.stop_recording(w, cx);
                                                if let Some(Popup::Metadata { choices, .. }) =
                                                    &mut s.popup
                                                {
                                                    *choices = Some(ScrollHandle::new());
                                                }
                                                w.focus(&s.root);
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
