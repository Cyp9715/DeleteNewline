use super::*;
use crate::model::{self, ProfileDrag, Tile};

fn keycaps(shortcut: &str, failed: bool, c: Palette) -> Div {
    let mut keys = row().min_w_0().gap(px(4.)).overflow_hidden();
    for name in shortcut.split(" + ") {
        keys = keys.child(
            row()
                .flex_shrink_0()
                .h(px(23.))
                .px(px(7.))
                .justify_center()
                .rounded(px(5.))
                .bg(c.field)
                .border_1()
                .border_color(c.border)
                .child(
                    label(name.to_owned(), if failed { c.danger } else { c.ink })
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM),
                ),
        );
    }
    keys
}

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
        width: f32,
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
        let count = p.rules.iter().filter(|r| !r.pattern.is_empty()).count();
        let count = if self.settings.ko {
            format!("규칙 {count}개")
        } else if count == 1 {
            "1 rule".into()
        } else {
            format!("{count} rules")
        };
        // An unannotated card can still show the first useful part of the rule.
        let fallback = p.rules.iter().find(|r| !r.pattern.is_empty());
        let note = if !p.note.trim().is_empty() {
            hint(p.note.clone(), c)
        } else if let Some(r) = fallback {
            let pattern: String = r.pattern.chars().take(85).collect();
            let replacement: String = r.replacement.chars().take(50).collect();
            hint(format!("{pattern}  →  {replacement:?}"), c).font_family("Consolas")
        } else {
            hint(self.l("No rules yet", "아직 규칙이 없습니다"), c)
        };
        col()
            .id(("profile", id))
            .relative()
            .w(px(width))
            .h(px(122.))
            .flex_shrink_0()
            .p(px(15.))
            .rounded(px(11.))
            .bg(if selected { c.tint } else { c.panel })
            .border_1()
            .border_color(if selected { c.accent } else { c.border })
            .cursor_pointer()
            .hover(move |x| x.border_color(c.accent.opacity(0.72)))
            .child(
                row()
                    .gap_2()
                    .child(title(name).flex_1().min_w_0().truncate())
                    .when(selected, |x| {
                        x.child(icon("\u{e73e}").text_size(px(14.)).text_color(c.accent))
                    }),
            )
            .child(note.mt(px(3.)).truncate())
            .child(flex())
            .child(
                row()
                    .gap_2()
                    .when(p.shortcut.is_empty(), |x| {
                        x.child(hint(self.l("No shortcut", "단축키 없음"), c).truncate())
                    })
                    .when(!p.shortcut.is_empty(), |x| {
                        x.child(keycaps(&p.shortcut, p.failed, c))
                    })
                    .child(flex())
                    .when(p.failed, |x| {
                        x.child(
                            label(self.l("Unavailable", "등록 실패"), c.danger)
                                .text_size(px(12.))
                                .flex_shrink_0(),
                        )
                    })
                    .when(!p.failed, |x| x.child(hint(count, c).flex_shrink_0())),
            )
            .on_click(cx.listener(move |s, e: &ClickEvent, w, cx| {
                cx.stop_propagation();
                let m = e.modifiers();
                if e.click_count() >= 2 && !m.control && !m.shift {
                    s.open(id, w, cx);
                } else {
                    s.choose(id, m, w, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                    if !s.selection.ids.contains(&id) {
                        s.choose(id, Modifiers::default(), w, cx);
                    }
                    s.popup = Some(Popup::Context(e.position));
                    cx.notify();
                }),
            )
            .on_drag(drag, move |_, _, _, cx| {
                cx.new(|_| DragLabel(drag_name.clone()))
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
        width: f32,
        c: Palette,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let open_id = g.id.clone();
        let group = g.id.clone();
        let count = members.len();
        let caption = if count == 0 {
            self.l("Drop profiles here", "여기에 프로필을 놓으세요")
                .to_owned()
        } else {
            members
                .iter()
                .take(2)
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
        let amount = if self.settings.ko {
            format!("프로필 {count}개")
        } else if count == 1 {
            "1 profile".into()
        } else {
            format!("{count} profiles")
        };
        col()
            .id(SharedString::from(format!("folder-{group}")))
            .w(px(width))
            .h(px(122.))
            .flex_shrink_0()
            .p(px(15.))
            .rounded(px(11.))
            .bg(c.panel)
            .border_1()
            .border_color(c.border)
            .cursor_pointer()
            .hover(move |x| x.border_color(c.folder))
            .child(
                row()
                    .gap(px(8.))
                    .child(icon("\u{e8b7}").text_size(px(18.)).text_color(c.folder))
                    .child(title(g.name.clone()).min_w_0().flex_1().truncate()),
            )
            .child(hint(caption, c).mt(px(3.)).truncate())
            .child(flex())
            .child(
                row()
                    .h(px(23.))
                    .justify_between()
                    .child(
                        label(amount, c.folder)
                            .text_size(px(12.))
                            .px(px(8.))
                            .rounded(px(5.))
                            .bg(c.folder_bg),
                    )
                    .child(icon("\u{e76c}").text_size(px(12.)).text_color(c.muted)),
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                s.enter_group(Some(open_id.clone()), w, cx)
            }))
            .drag_over::<ProfileDrag>(move |style, _, _, _| style.bg(c.tint).border_color(c.accent))
            .on_drop(
                cx.listener(move |s, drag: &ProfileDrag, _, cx| {
                    s.drop_into(drag, Some(&group), cx)
                }),
            )
    }

    pub(super) fn grid(&self, available: f32, c: Palette, cx: &mut Cx) -> Div {
        let items = model::tiles(&self.profiles, &self.groups, self.current_group.as_deref());
        let selection = self.selection.drag_selection();
        let width = model::card_width(available);
        let mut cards = div()
            .flex()
            .flex_wrap()
            .items_start()
            .content_start()
            .gap(px(model::CARD_GAP))
            .w(px(available))
            .flex_shrink_0();
        let empty = items.is_empty();
        for item in items {
            cards = cards.child(match item {
                Tile::Single(p) => self.single_tile(p, &selection, width, c, cx),
                Tile::Folder(g, members) => self.folder_tile(g, &members, width, c, cx),
            });
        }
        col().w_full().min_h_0().flex_1().child(
            col()
                .id("grid")
                .w_full()
                .items_center()
                .track_scroll(&self.grid_scroll)
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .pb(px(24.))
                .when(empty, |x| {
                    let group = self.current_group.is_some();
                    x.child(
                        col()
                            .flex_1()
                            .items_center()
                            .justify_center()
                            .gap(px(8.))
                            .pb(px(34.))
                            .child(
                                row()
                                    .size(px(50.))
                                    .rounded(px(12.))
                                    .bg(if group {
                                        c.folder_bg
                                    } else {
                                        rgb(0x26292e).into()
                                    })
                                    .justify_center()
                                    .when(group, |r| {
                                        r.child(
                                            icon("\u{e8b7}")
                                                .text_color(c.folder)
                                                .text_size(px(24.)),
                                        )
                                    })
                                    .when(!group, |r| {
                                        r.child(img(self.logo.clone()).size(px(40.)))
                                    }),
                            )
                            .child(
                                title(if group {
                                    self.l("Empty group", "빈 그룹")
                                } else {
                                    self.l("No profiles yet", "프로필이 없습니다")
                                })
                                .mt(px(6.)),
                            )
                            .child(label(
                                if group {
                                    self.l(
                                        "Drag a profile here from All, or create a new one.",
                                        "전체 목록에서 프로필을 끌어오거나 새로 만드세요.",
                                    )
                                } else {
                                    self.l(
                                        "Create a profile to save your first shortcut.",
                                        "새 프로필을 만들어 단축키를 지정하세요.",
                                    )
                                },
                                c.muted,
                            )),
                    )
                })
                .child(cards)
                .on_click(cx.listener(|s, _, w, cx| {
                    if !s.selection.ids.is_empty() {
                        s.selection = Selection::default();
                        w.focus(&s.root);
                        cx.notify();
                    }
                })),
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
                    .max_h((w.viewport_size().height - px(164.)).clamp(px(80.), px(280.)))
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
                overlay.child(
                    surface
                        .absolute()
                        .left(pos.x.min(size.width - px(190.)).max(px(8.)))
                        .top(pos.y.min(size.height - px(134.)).max(px(8.)))
                        .w(px(178.))
                        .p(px(5.))
                        .gap_1()
                        .when(self.selection.ids.len() == 1, |x| {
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
                        .child(
                            button("move-selected", c)
                                .justify_start()
                                .child(icon("\u{e8b7}"))
                                .child(self.l("Move to group", "그룹 이동"))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.popup = Some(Popup::Move);
                                    cx.notify();
                                })),
                        )
                        .child(
                            button("delete", c)
                                .justify_start()
                                .text_color(c.danger)
                                .child(icon("\u{e74d}"))
                                .child(self.l("Remove", "삭제"))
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
