use super::*;
use crate::model::{self, CardDrag, DropAction, Tile};

const TILE_WIDTH: f32 = 320.;
const GAP: f32 = 8.;
const GRID_INSET: f32 = 18.;
const ADD_SIZE: f32 = 56.;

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
        self.popup = Some(Popup::Metadata {
            target,
            name,
            description,
        });
        cx.notify();
    }

    pub(crate) fn submit_metadata(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(Popup::Metadata {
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
                if let Some(f) = self.form.as_mut().filter(|f| f.id == *id)
                    && (f.regex_name != name || f.description != description)
                {
                    f.regex_name = name;
                    f.description = description;
                    self.seq += 1;
                    self.dirty = true;
                    self.flush(cx);
                }
            }
        }
        self.popup = None;
        w.focus(&self.root);
        cx.notify();
    }

    pub(super) fn remove_group(&mut self, id: &str, w: &mut Window, cx: &mut Cx) {
        let id = id.to_owned();
        let answer = w.prompt(
            PromptLevel::Warning,
            self.l("Ungroup profiles?", "그룹을 해제할까요?"),
            Some(self.l(
                "Keep all profiles, rules and shortcuts.",
                "프로필과 규칙, 단축키는 그대로 유지됩니다.",
            )),
            &[
                PromptButton::ok(self.l("Ungroup", "그룹 해제")),
                PromptButton::cancel(self.l("Cancel", "취소")),
            ],
            cx,
        );
        cx.spawn(async move |this, cx| {
            if answer.await == Ok(0) {
                let _ = this.update(cx, |s, _| s.send(json!({"op":"ungroup","group":id})));
            }
        })
        .detach();
    }

    fn assign(&mut self, id: Option<String>, w: &mut Window, cx: &mut Cx) {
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
            .drag_over::<CardDrag>(move |x, _, _, _| x.bg(c.tint).text_color(c.accent))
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
        let indicator = action.clone();
        let hover = target.clone();
        let selected = match &target {
            CardId::Group(g) => self.selection.groups.contains(g),
            CardId::Profile(id) => self.selection.ids.contains(id),
        };
        let inset = px(-GAP / 2. - if selected { 2. } else { 1. });
        div()
            .absolute()
            .inset(inset)
            .drag_over::<CardDrag>(move |style, drag, w, _| match indicator(drag, &hover, w) {
                Some(DropAction::Join) => style
                    .rounded(px(8.))
                    .bg(c.accent.opacity(0.14))
                    .border_2()
                    .border_color(c.accent),
                Some(DropAction::Insert { after: false }) => {
                    style.border_l_4().border_color(c.accent)
                }
                Some(DropAction::Insert { after: true }) => {
                    style.border_r_4().border_color(c.accent)
                }
                None => style,
            })
            .on_drop(cx.listener(move |s, drag: &CardDrag, w, cx| {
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
            .gap(px(7.))
            .w(px(TILE_WIDTH))
            .h(px(96.))
            .flex_shrink_0()
            .p(px(13.))
            .bg(c.panel)
            .rounded(px(6.))
            .border_color(if selected { c.accent } else { c.border })
            .border(px(if selected { 2. } else { 1. }))
            .cursor_pointer()
            .hover(move |s| s.bg(c.hover))
            .child(
                row()
                    .min_w_0()
                    .gap_2()
                    .child(
                        flex()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(16.))
                            .child(name),
                    )
                    .child(
                        label(p.shortcut.clone(), if p.failed { c.danger } else { c.ink })
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD),
                    ),
            )
            .justify_center()
            .when(!p.description.trim().is_empty(), |x| {
                let description = SharedString::from(p.description.clone());
                x.tooltip(move |w, cx| Tooltip::new(description.clone()).build(w, cx))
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
            .h(px(96.))
            .flex_shrink_0()
            .p(px(13.))
            .gap(px(13.))
            .rounded(px(6.))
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
            cards = cards.child(
                card.relative()
                    .on_drag(drag, move |_, _, _, cx| {
                        cx.new(|_| DragLabel::new(caption.clone(), Some(scroll.clone())))
                    })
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
                    row()
                        .id("settings")
                        .absolute()
                        .left(px(GRID_INSET))
                        .bottom(px(GRID_INSET))
                        .occlude()
                        .size(px(40.))
                        .justify_center()
                        .cursor_pointer()
                        .text_color(c.muted)
                        .hover(move |x| x.text_color(c.accent))
                        .child(icon("\u{e713}"))
                        .tooltip(move |w, cx| Tooltip::new(settings_tip).build(w, cx))
                        .on_click(cx.listener(|s, _, w, cx| s.navigate(Page::Settings, w, cx))),
                )
                .child(
                    action("add", c)
                        .absolute()
                        .bottom(px(GRID_INSET))
                        .right(px(GRID_INSET))
                        .occlude()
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
                cx.listener(|s, _, w, cx| {
                    s.popup = None;
                    w.focus(&s.root);
                    cx.notify();
                }),
            );
        let surface = card(c)
            .id("popup")
            .w(px(360.))
            .gap(px(14.))
            .shadow_lg()
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        match popup {
            Popup::Metadata {
                target,
                name,
                description,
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
                        .child(
                            row()
                                .justify_end()
                                .gap_2()
                                .child(
                                    button("cancel", c)
                                        .child(self.l("Cancel", "취소"))
                                        .on_click(cx.listener(|s, _, w, cx| {
                                            s.popup = None;
                                            w.focus(&s.root);
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    action("save", c).child(self.l("Save", "저장")).on_click(
                                        cx.listener(|s, _, w, cx| s.submit_metadata(w, cx)),
                                    ),
                                ),
                        ),
                )
            }
            Popup::Move(scroll) => {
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
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.popup = None;
                                    cx.notify();
                                })),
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
