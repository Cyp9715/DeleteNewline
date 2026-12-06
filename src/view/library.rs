use super::*;

#[derive(Clone)]
struct ProfileDrag(u64);

impl Editor {
    pub(super) fn group_editor(&mut self, group: Option<Group>, w: &mut Window, cx: &mut Cx) {
        let name = field(
            group.as_ref().map(|g| g.name.as_str()).unwrap_or(""),
            self.l("Group name", "그룹 이름"),
            false,
            w,
            cx,
        );
        name.update(cx, |s, cx| s.focus(w, cx));
        self.popup = Some(Popup::Group {
            id: group.map(|g| g.id),
            name,
        });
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

    fn remove_group(&mut self, id: &str, w: &mut Window, cx: &mut Cx) {
        let id = id.to_owned();
        let answer = w.prompt(
            PromptLevel::Warning,
            self.l("Delete this group?", "이 그룹을 삭제할까요?"),
            Some(self.l(
                "Its profiles keep their shortcuts and move to Ungrouped.",
                "프로필과 단축키는 유지되고 미분류로 이동합니다.",
            )),
            &[
                PromptButton::ok(self.l("Delete group", "그룹 삭제")),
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

    fn filter_row(&self, c: Palette, cx: &mut Cx) -> Div {
        let mut tabs = row()
            .id("tabs")
            .flex_1()
            .min_w_0()
            .overflow_x_scroll()
            .gap(px(6.))
            .pb(px(3.));
        let choices = std::iter::once((Filter::All, self.l("All", "전체").to_owned()))
            .chain(std::iter::once((
                Filter::Unassigned,
                self.l("Ungrouped", "미분류").to_owned(),
            )))
            .chain(
                self.groups
                    .iter()
                    .map(|g| (Filter::Named(g.id.clone()), g.name.clone())),
            );
        for (i, (filter, name)) in choices.enumerate() {
            tabs = tabs.child(
                button(("group-filter", i), c)
                    .h(px(31.))
                    .max_w(px(220.))
                    .when(self.filter == filter, |x| {
                        x.bg(c.tint)
                            .text_color(c.accent)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .when(matches!(filter, Filter::Named(_)), |x| {
                        x.child(icon("\u{e8b7}").text_size(px(13.)))
                    })
                    .child(div().truncate().child(name))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.filter = filter.clone();
                        s.selection = Selection::default();
                        s.grid_scroll.set_offset(point(px(0.), px(0.)));
                        w.focus(&s.root);
                        cx.notify();
                    })),
            );
        }
        let active = self
            .groups
            .iter()
            .find(|g| self.filter == Filter::Named(g.id.clone()))
            .cloned();
        row()
            .px(px(18.))
            .pb(px(6.))
            .gap_1()
            .flex_shrink_0()
            .child(tabs)
            .when_some(active, |x, g| {
                let id = g.id.clone();
                x.child(small("rename-group", "\u{e70f}", c).on_click(
                    cx.listener(move |s, _, w, cx| s.group_editor(Some(g.clone()), w, cx)),
                ))
                .child(
                    small("delete-group", "\u{e74d}", c)
                        .on_click(cx.listener(move |s, _, w, cx| s.remove_group(&id, w, cx))),
                )
            })
    }

    pub(super) fn grid(&self, w: &Window, c: Palette, cx: &mut Cx) -> Div {
        let visible = self.visible(cx);
        let allow_drag = self.filter == Filter::All
            && (!self.show_search || self.search.read(cx).value().trim().is_empty());
        let available = f32::from(w.viewport_size().width) - if self.expanded { 240. } else { 94. };
        let columns = (available / 304.).floor().max(1.);
        let width = (available / columns - 9.).clamp(235., 410.);
        let mut cards = div()
            .flex()
            .flex_wrap()
            .items_start()
            .content_start()
            .gap(px(8.))
            .w_full()
            .flex_shrink_0();
        let visible_set: std::collections::HashSet<_> = visible.iter().copied().collect();
        for p in self.profiles.iter().filter(|p| visible_set.contains(&p.id)) {
            let id = p.id;
            let selected = self.selection.ids.contains(&id);
            let name = if p.name.is_empty() {
                self.l("Untitled", "이름 없음").to_string()
            } else {
                p.name.clone()
            };
            let group = self
                .groups
                .iter()
                .find(|g| Some(&g.id) == p.group.as_ref())
                .map(|g| g.name.clone());
            let drag_name = name.clone();
            cards = cards.child(
                col()
                    .id(("profile", id))
                    .gap(px(5.))
                    .w(px(width))
                    .h(px(96.))
                    .flex_shrink_0()
                    .p(px(12.))
                    .bg(c.panel)
                    .rounded(px(5.))
                    .border_color(if selected { c.accent } else { c.border })
                    .border(px(if selected { 2. } else { 1. }))
                    .cursor_pointer()
                    .hover(move |x| x.bg(c.hover))
                    .child(
                        row()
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
                    .when_some(group, |x, name| {
                        x.child(
                            row()
                                .gap(px(5.))
                                .text_color(c.accent)
                                .text_size(px(11.))
                                .child(icon("\u{e8b7}").text_size(px(11.)))
                                .child(div().truncate().child(name)),
                        )
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |s, e: &MouseDownEvent, w, cx| {
                            if e.click_count >= 2 && !e.modifiers.control && !e.modifiers.shift {
                                s.open(id, w, cx);
                            } else {
                                s.choose(id, e.modifiers, w, cx);
                            }
                        }),
                    )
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
                    .when(allow_drag, |x| {
                        x.on_drag(ProfileDrag(id), move |_, _, _, cx| {
                            cx.new(|_| DragLabel(drag_name.clone()))
                        })
                        .drag_over::<ProfileDrag>(move |style, _, _, _| {
                            style.bg(c.tint).border_color(c.accent)
                        })
                        .on_drop(cx.listener(
                            move |s, drag: &ProfileDrag, _, _| {
                                let mut ids: Vec<_> = s.profiles.iter().map(|p| p.id).collect();
                                if let (Some(a), Some(b)) = (
                                    ids.iter().position(|i| *i == drag.0),
                                    ids.iter().position(|i| *i == id),
                                ) && a != b
                                {
                                    ids.remove(a);
                                    ids.insert(b, drag.0);
                                    s.send(json!({"op":"reorder","ids":ids}));
                                }
                            },
                        ))
                    }),
            );
        }
        let no_results = visible.is_empty();
        let mut grid = col()
            .relative()
            .min_h_0()
            .flex_1()
            .when(!self.groups.is_empty(), |x| x.child(self.filter_row(c, cx)))
            .child(
                col()
                    .id("grid")
                    .track_scroll(&self.grid_scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(px(18.))
                    .pt(px(4.))
                    .pb(px(98.))
                    .when(no_results, |x| {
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
                                .child(title(if self.show_search {
                                    self.l("No matching profiles", "검색 결과가 없습니다")
                                } else {
                                    self.l("No profiles yet", "프로필이 없습니다")
                                }))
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
            .child(
                div().absolute().bottom(px(24.)).right(px(24.)).child(
                    action("add", c)
                        .size(px(56.))
                        .rounded_full()
                        .shadow_md()
                        .child(icon("\u{e710}").text_size(px(20.)))
                        .on_click(cx.listener(|s, _, _, _| {
                            let group = if let Filter::Named(id) = &s.filter {
                                Some(id)
                            } else {
                                None
                            };
                            s.send(json!({"op":"new","group":group}));
                        })),
                ),
            );
        if self.show_search {
            grid = grid.child(
                row()
                    .absolute()
                    .bottom(px(24.))
                    .left_0()
                    .right_0()
                    .justify_center()
                    .child(
                        row()
                            .w(px(283.))
                            .px(px(5.))
                            .py(px(4.))
                            .gap_1()
                            .rounded(px(7.))
                            .bg(c.panel)
                            .shadow_lg()
                            .child(flex().child(Input::new(&self.search).prefix(icon("\u{e721}"))))
                            .child(small("close-search", "\u{e711}", c).on_click(cx.listener(
                                |s, _, w, cx| {
                                    s.show_search = false;
                                    w.focus(&s.root);
                                    cx.notify();
                                },
                            ))),
                    ),
            );
        }
        grid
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
            Popup::Group { id, name } => overlay.child(
                surface
                    .child(title(if id.is_some() {
                        self.l("Rename group", "그룹 이름 변경")
                    } else {
                        self.l("New group", "그룹 추가")
                    }))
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
                overlay.child(
                    surface
                        .absolute()
                        .left(pos.x.min(size.width - px(190.)))
                        .top(pos.y.min(size.height - px(134.)))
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
