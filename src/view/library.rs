use super::*;
use crate::model::{self, ProfileDrag, Tile};

const TILE_WIDTH: f32 = 320.;

impl Editor {
    pub(super) fn active_group(&self) -> Option<&Group> {
        let id = self.current_group.as_ref()?;
        self.groups.iter().find(|g| g.id == *id)
    }

    pub(super) fn group_editor(&mut self, group: Group, w: &mut Window, cx: &mut Cx) {
        let name = field(&group.name, self.l("Group name", "그룹 이름"), false, w, cx);
        name.update(cx, |s, cx| s.focus(w, cx));
        self.popup = Some(Popup::Group { id: group.id, name });
        cx.notify();
    }

    pub(crate) fn submit_group(&mut self, cx: &mut Cx) {
        if let Some(Popup::Group { id, name }) = &self.popup {
            let text = name.read(cx).value();
            if text.trim().is_empty() {
                return;
            }
            self.send(json!({"op":"group","group":id,"name":text.trim()}));
            self.popup = None;
            cx.notify();
        }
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

    fn drop_into(&mut self, drag: &ProfileDrag, group: Option<&str>, cx: &mut Cx) {
        if self.current_group.as_deref() == group {
            return;
        }
        self.send(json!({"op":"assign","ids":drag.ids(),"group":group}));
        self.selection = Selection::default();
        cx.notify();
    }

    pub(super) fn group_back_button(&self, c: Palette, cx: &mut Cx) -> Stateful<Div> {
        button("group-back", c)
            .gap(px(6.))
            .child(icon("\u{e72b}"))
            .child(self.l("All", "전체"))
            .on_click(cx.listener(|s, _, w, cx| s.enter_group(None, w, cx)))
            .drag_over::<ProfileDrag>(move |x, _, _, _| x.bg(c.tint).text_color(c.accent))
            .on_drop(cx.listener(|s, drag: &ProfileDrag, w, cx| {
                s.drop_into(drag, None, cx);
                s.enter_group(None, w, cx);
            }))
    }

    fn reorder_drop(&self, drag: &ProfileDrag, target: u64, after: bool) {
        if let Some(ids) = model::reorder(
            &self.profiles,
            self.current_group.as_deref(),
            drag.ids(),
            target,
            after,
        ) {
            self.send(json!({"op":"reorder","ids":ids}));
        }
    }

    fn order_edge(&self, id: u64, after: bool, c: Palette, cx: &mut Cx) -> Stateful<Div> {
        // Child drop targets receive the mouse-up before the card's center.
        div()
            .id((if after { "after" } else { "before" }, id))
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(21.))
            .when(after, |x| x.right_0())
            .when(!after, |x| x.left_0())
            .drag_over::<ProfileDrag>(move |x, _, _, _| {
                let x = x.bg(c.accent.opacity(0.15)).border_color(c.accent);
                if after {
                    x.border_r_4()
                } else {
                    x.border_l_4()
                }
            })
            .on_drop(
                cx.listener(move |s, drag: &ProfileDrag, _, _| s.reorder_drop(drag, id, after)),
            )
    }

    fn single_tile(
        &self,
        p: &Profile,
        selection: &Option<Arc<[u64]>>,
        c: Palette,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let id = p.id;
        let selected = self.selection.ids.contains(&id);
        let name = if p.name.is_empty() {
            self.l("Untitled", "이름 없음").to_owned()
        } else {
            p.name.clone()
        };
        let drag = ProfileDrag::new(id, selection);
        let ids = drag.ids();
        let drag_name = if ids.len() == 1 {
            name.clone()
        } else if self.settings.ko {
            format!("프로필 {}개", ids.len())
        } else {
            format!("{} profiles", ids.len())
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
            .child(label(p.note.clone(), c.muted).text_size(px(12.)).truncate())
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
            // A mixed selection cannot be dragged into another folder. Never
            // move only the profiles while leaving selected groups behind.
            .when(!selected || self.selection.groups.is_empty(), |x| {
                x.on_drag(drag, move |_, _, _, cx| {
                    cx.new(|_| DragLabel(drag_name.clone()))
                })
            })
            .drag_over::<ProfileDrag>(move |x, drag, _, _| {
                if drag.ids().binary_search(&id).is_ok() {
                    x
                } else {
                    x.bg(c.tint).border_color(c.accent)
                }
            })
            .on_drop(cx.listener(move |s, drag: &ProfileDrag, _, cx| {
                if drag.ids().binary_search(&id).is_ok() {
                    return;
                }
                if s.current_group.is_some() {
                    let position = |i| s.profiles.iter().position(|p| p.id == i);
                    s.reorder_drop(drag, id, position(drag.source) < position(id));
                } else {
                    let mut ids = drag.ids().to_vec();
                    ids.push(id);
                    s.send(json!({"op":"combine","ids":ids}));
                    s.selection = Selection::default();
                    cx.notify();
                }
            }))
            .child(self.order_edge(id, false, c, cx))
            .child(self.order_edge(id, true, c, cx))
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
                    if p.name.is_empty() {
                        self.l("Untitled", "이름 없음")
                    } else {
                        p.name.as_str()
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
                    .and_then(|p| p.name.chars().next())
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
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                cx.stop_propagation();
                let m = e.modifiers();
                if m.control || m.shift {
                    s.choose(CardId::Group(open_id.clone()), m, w, cx);
                } else {
                    s.enter_group(Some(open_id.clone()), w, cx);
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
            .drag_over::<ProfileDrag>(move |style, _, _, _| style.bg(c.tint).border_color(c.accent))
            .on_drop(
                cx.listener(move |s, drag: &ProfileDrag, _, cx| {
                    s.drop_into(drag, Some(&group), cx)
                }),
            )
    }

    pub(super) fn grid(&self, c: Palette, cx: &mut Cx) -> Div {
        let items = model::tiles(&self.profiles, &self.groups, self.current_group.as_deref());
        let selection = self.selection.drag_selection();
        let mut cards = div()
            .flex()
            .flex_wrap()
            .items_start()
            .content_start()
            .gap(px(8.))
            .w_full()
            .flex_shrink_0();
        let empty = items.is_empty();
        for item in items {
            cards = cards.child(match item {
                Tile::Single(p) => self.single_tile(p, &selection, c, cx),
                Tile::Folder(g, items) => self.folder_tile(g, &items, c, cx),
            });
        }
        let grouped = self.current_group.is_some();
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
                    .px(px(18.))
                    .pb(px(98.))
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
            .when(!empty && grouped, |x| {
                x.child(
                    row()
                        .id("move-out")
                        .absolute()
                        .bottom(px(26.))
                        .left(px(18.))
                        .h(px(44.))
                        .px(px(16.))
                        .gap(px(8.))
                        .rounded(px(6.))
                        .text_color(c.muted)
                        .bg(c.panel)
                        .border_1()
                        .border_color(c.border)
                        .text_size(px(13.))
                        .child(icon("\u{e8a7}"))
                        .child(self.l("Drop here to move out", "여기에 놓아 그룹에서 꺼내기"))
                        .drag_over::<ProfileDrag>(move |x, _, _, _| {
                            x.bg(c.tint).text_color(c.accent).border_color(c.accent)
                        })
                        .on_drop(
                            cx.listener(|s, drag: &ProfileDrag, _, cx| s.drop_into(drag, None, cx)),
                        ),
                )
            })
            .child(
                row()
                    .absolute()
                    .bottom(px(24.))
                    .right(px(24.))
                    .gap(px(12.))
                    .when(!self.selection.is_empty(), |x| {
                        let count = self.selection.len();
                        let caption = if self.settings.ko {
                            format!("{count}개 선택")
                        } else {
                            format!("{count} selected")
                        };
                        let tip = self.l("Delete selection", "선택 항목 삭제");
                        x.child(
                            row()
                                .occlude()
                                .bg(c.panel)
                                .rounded(px(5.))
                                .border_1()
                                .border_color(c.border)
                                .h(px(40.))
                                .pl(px(12.))
                                .pr(px(4.))
                                .gap(px(8.))
                                .child(label(caption, c.ink))
                                .child(
                                    small("remove-selected", "\u{e74d}", c)
                                        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                                        .on_click(cx.listener(|s, _, w, cx| s.delete(w, cx))),
                                ),
                        )
                    })
                    .child({
                        let tip = self.l("Settings", "설정");
                        small("settings", "\u{e713}", c)
                            .occlude()
                            .size(px(40.))
                            .bg(c.panel)
                            .border_1()
                            .border_color(c.border)
                            .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
                            .on_click(cx.listener(|s, _, w, cx| s.navigate(Page::Settings, w, cx)))
                    })
                    .child(
                        action("add", c)
                            .occlude()
                            .size(px(56.))
                            .rounded_full()
                            .shadow_md()
                            .child(icon("\u{e710}").text_size(px(20.)))
                            .on_click(cx.listener(|s, _, _, _| {
                                s.send(json!({"op":"new","group":s.current_group}))
                            })),
                    ),
            )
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
            Popup::Group { name, .. } => overlay.child(
                surface
                    .child(title(self.l("Rename group", "그룹 이름 변경")))
                    .child(Input::new(name))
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
                                action("save", c)
                                    .child(self.l("Save", "저장"))
                                    .on_click(cx.listener(|s, _, _, cx| s.submit_group(cx))),
                            ),
                    ),
            ),
            Popup::Move => {
                let mut list = col()
                    .id("choices")
                    .max_h(px(280.))
                    .overflow_y_scroll()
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
                        .child(list)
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
                let delete = if one_group.is_some() {
                    self.l("Delete group", "그룹 삭제")
                } else if profiles_only {
                    self.l("Remove", "삭제")
                } else {
                    self.l("Delete selection", "선택 항목 삭제")
                };
                overlay.child(
                    surface
                        .absolute()
                        .left(pos.x.min(size.width - px(190.)))
                        .top(pos.y.min(size.height - px(134.)))
                        .w(px(178.))
                        .p(px(5.))
                        .gap_1()
                        .when(profiles_only && self.selection.ids.len() == 1, |x| {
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
                            x.child(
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
                        .when(profiles_only, |x| {
                            x.child(
                                button("move-selected", c)
                                    .justify_start()
                                    .child(icon("\u{e8b7}"))
                                    .child(self.l("Move to group", "그룹 이동"))
                                    .on_click(cx.listener(|s, _, _, cx| {
                                        s.popup = Some(Popup::Move);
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
