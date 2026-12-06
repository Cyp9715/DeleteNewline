use super::*;

struct RuleDrag(usize);

fn named(caption: &'static str, control: impl IntoElement, c: Palette) -> Div {
    col()
        .min_w_0()
        .gap(px(5.))
        .child(hint(caption, c))
        .child(control)
}

fn section(c: Palette, caption: &'static str) -> Div {
    row().h(px(32.)).gap(px(8.)).justify_between().child(
        label(caption, c.ink)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(px(14.)),
    )
}

impl Editor {
    fn shortcut_control(&self, p: Option<&Profile>, c: Palette, cx: &mut Cx) -> Div {
        let shortcut = p.map(|p| p.shortcut.as_str()).unwrap_or_default();
        let failed = p.is_some_and(|p| p.failed);
        let caption = if self.recording {
            self.l("Press a shortcut…", "단축키를 누르세요…")
        } else if shortcut.is_empty() {
            self.l("Set shortcut", "단축키 지정")
        } else {
            shortcut
        };
        row()
            .min_w_0()
            .gap(px(4.))
            .child(
                button("record", c)
                    .track_focus(&self.recorder)
                    .min_w_0()
                    .flex_1()
                    .bg(c.field)
                    .border_1()
                    .border_color(if failed {
                        c.danger
                    } else if self.recording {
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
                    .child(icon("\u{e765}").text_size(px(14.)))
                    .child(div().min_w_0().truncate().child(caption.to_owned()))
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
            .when(!shortcut.is_empty(), |x| {
                x.child(
                    tool(
                        "clear-key",
                        "\u{e711}",
                        self.l("Clear shortcut", "단축키 지우기"),
                        c,
                    )
                    .on_click(cx.listener(|s, _, w, cx| s.set_shortcut(0, 0, w, cx))),
                )
            })
    }

    fn profile_fields(&self, f: &Form, compact: bool, c: Palette, cx: &mut Cx) -> Div {
        let p = self.profiles.iter().find(|p| p.id == f.id);
        let group = p
            .and_then(|p| self.groups.iter().find(|g| Some(&g.id) == p.group.as_ref()))
            .map(|g| g.name.as_str())
            .unwrap_or_else(|| self.l("Ungrouped", "미분류"));
        let key = self.shortcut_control(p, c, cx);
        let right = if compact { 184. } else { 248. };
        let name = named(self.l("Name", "이름"), Input::new(&f.name), c).flex_1();
        let desc = named(self.l("Description", "설명"), Input::new(&f.note), c).flex_1();
        let shortcut = named(self.l("Shortcut", "단축키"), key, c)
            .flex_shrink_0()
            .w(px(right));
        let group_button = button("assign", c)
            .justify_start()
            .bg(c.field)
            .border_1()
            .border_color(c.border)
            .child(icon("\u{e8b7}").text_color(c.folder))
            .child(flex().truncate().child(group.to_owned()))
            .child(icon("\u{e70d}").text_size(px(11.)))
            .on_click(cx.listener(|s, _, _, cx| {
                s.popup = Some(Popup::Move);
                cx.notify();
            }));
        card(c)
            .gap(px(10.))
            .child(row().gap(px(14.)).child(name).child(shortcut))
            .child(
                row()
                    .gap(px(14.))
                    .child(desc)
                    .when(!self.groups.is_empty(), |x| {
                        x.child(
                            named(self.l("Group", "그룹"), group_button, c)
                                .flex_shrink_0()
                                .w(px(right)),
                        )
                    }),
            )
            .when(p.is_some_and(|p| p.failed), |x| {
                x.child(label(
                    self.l(
                        "Shortcut unavailable. Choose another combination.",
                        "사용할 수 없는 단축키입니다. 다른 조합을 선택하세요.",
                    ),
                    c.danger,
                ))
            })
    }

    fn rule_list(&self, f: &Form, c: Palette, cx: &mut Cx) -> Div {
        let mut rules = card(c).pt(px(10.)).gap(px(9.)).child(
            section(c, self.l("Rules", "변환 규칙")).child(
                button("add-rule", c)
                    .h(px(30.))
                    .text_color(c.accent)
                    .px(px(7.))
                    .child(icon("\u{e710}").text_size(px(12.)))
                    .child(self.l("Add rule", "규칙 추가"))
                    .on_click(cx.listener(|s, _, w, cx| {
                        let rule = rule_fields(&Rule::default(), s.settings.ko, w, cx);
                        if let Some(f) = s.form.as_mut() {
                            rule.0.update(cx, |state, cx| state.focus(w, cx));
                            f.rules.push(rule);
                            s.changed(cx);
                        }
                    })),
            ),
        );
        if f.rules.is_empty() {
            return rules.child(hint(
                self.l(
                    "Add a rule to start transforming text.",
                    "규칙을 추가하면 입력한 텍스트를 변환할 수 있습니다.",
                ),
                c,
            ));
        }
        let rule = self.l("Rule", "규칙");
        let reorder = self.l("Drag to reorder", "끌어서 순서 변경");
        let remove = self.l("Remove rule", "규칙 삭제");
        for (i, (pattern, replacement)) in f.rules.iter().enumerate() {
            rules = rules.child(
                row()
                    .id(("rule", i))
                    .gap(px(8.))
                    .rounded(px(6.))
                    .child(
                        row()
                            .id(("handle", i))
                            .flex_shrink_0()
                            .gap(px(5.))
                            .h(px(32.))
                            .text_color(c.muted)
                            .cursor_pointer()
                            .tooltip(move |w, cx| Tooltip::new(reorder).build(w, cx))
                            .child(icon("\u{e700}").text_size(px(12.)))
                            .child(hint((i + 1).to_string(), c).min_w(px(12.)))
                            .on_drag(RuleDrag(i), move |_, _, _, cx| {
                                cx.new(|_| DragLabel(format!("{rule} {}", i + 1)))
                            }),
                    )
                    .child(flex().child(Input::new(pattern).font_family("Consolas")))
                    .child(icon("\u{e72a}").text_color(c.muted).text_size(px(13.)))
                    .child(flex().child(Input::new(replacement).font_family("Consolas")))
                    .child(
                        tool(("remove", i), "\u{e711}", remove, c)
                            .hover(move |x| x.text_color(c.danger))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(f) = s.form.as_mut()
                                    && i < f.rules.len()
                                {
                                    f.rules.remove(i);
                                    s.changed(cx);
                                }
                            })),
                    )
                    .drag_over::<RuleDrag>(move |style, _, _, _| style.bg(c.tint))
                    .on_drop(cx.listener(move |s, drag: &RuleDrag, _, cx| {
                        if let Some(f) = s.form.as_mut()
                            && drag.0 < f.rules.len()
                            && i < f.rules.len()
                            && drag.0 != i
                        {
                            let rule = f.rules.remove(drag.0);
                            f.rules.insert(i, rule);
                            s.changed(cx);
                        }
                    })),
            );
        }
        rules
    }

    fn samples(&self, f: &Form, compact: bool, c: Palette, cx: &mut Cx) -> Div {
        let ready = f.preview_seq == Some(self.seq)
            && f.error.is_none()
            && !self.dirty
            && self.saving.is_none();
        let height = if compact { 152. } else { 178. };
        let copy = button("copy", c)
            .h(px(30.))
            .px(px(7.))
            .text_color(c.accent)
            .child(icon("\u{e8c8}").text_size(px(13.)))
            .child(self.l("Copy", "복사"))
            .when(!ready, |x| x.opacity(0.42).cursor_default())
            .when(ready, |x| {
                x.on_click(cx.listener(|s, _, _, cx| {
                    if let Some(f) = &s.form
                        && f.preview_seq == Some(s.seq)
                        && f.error.is_none()
                    {
                        cx.write_to_clipboard(ClipboardItem::new_string(f.result.clone()));
                        s.message(s.l("Output copied.", "결과를 복사했습니다."), false, cx);
                    }
                }))
            });
        let pane = || {
            col()
                .gap(px(7.))
                .min_w_0()
                .when(compact, |x| x.w_full().flex_shrink_0())
                .when(!compact, |x| x.flex_1())
        };
        let input = pane()
            .child(section(c, self.l("Sample input", "테스트 입력")))
            .child(Input::new(&f.input).h(px(height)));
        let output = pane()
            .child(section(c, self.l("Result", "결과")).child(copy))
            .child(Input::new(&f.output).h(px(height)).disabled(true));
        card(c)
            .pt(px(10.))
            .when_some(
                f.error.as_ref().filter(|_| f.preview_seq == Some(self.seq)),
                |x, e| x.child(label(e.clone(), c.danger).whitespace_normal()),
            )
            .child(
                div()
                    .flex()
                    .gap(px(14.))
                    .items_start()
                    .when(compact, |x| x.flex_col())
                    .when(!compact, |x| x.flex_row())
                    .child(input)
                    .child(output),
            )
    }

    pub(super) fn details(&self, f: &Form, width: f32, c: Palette, cx: &mut Cx) -> Div {
        let compact = width < model::COMPACT;
        col()
            .w(px(width))
            .flex_shrink_0()
            .gap(px(12.))
            .child(self.profile_fields(f, compact, c, cx))
            .child(self.rule_list(f, c, cx))
            .child(self.samples(f, compact, c, cx))
    }

    fn switch(&self, key: &'static str, on: bool, c: Palette, cx: &mut Cx) -> Stateful<Div> {
        row()
            .id(key)
            .w(px(40.))
            .h(px(21.))
            .px(px(4.))
            .rounded_full()
            .flex_shrink_0()
            .border_1()
            .border_color(if on { c.primary } else { c.muted })
            .when(on, |x| x.justify_end().bg(c.primary))
            .cursor_pointer()
            .child(
                div()
                    .size(px(13.))
                    .rounded_full()
                    .bg(if on { c.panel } else { c.muted }),
            )
            .on_click(cx.listener(move |s, _, w, cx| {
                if key == "McpEnabled" && !on {
                    let text = s.port.read(cx).value();
                    if text.trim().parse::<u16>().unwrap_or(0) == 0 {
                        s.commit_port(cx);
                        return;
                    }
                    s.commit_port(cx);
                }
                w.focus(&s.root);
                s.setting(key, json!(!on));
            }))
    }

    fn pref(
        &self,
        glyph: &'static str,
        name: &'static str,
        right: impl IntoElement,
        c: Palette,
    ) -> Div {
        row()
            .gap(px(12.))
            .min_h(px(52.))
            .child(icon(glyph).text_color(c.muted))
            .child(flex().child(name))
            .child(right)
    }

    fn options(
        &self,
        key: &'static str,
        options: &[(&'static str, &'static str)],
        current: &str,
        c: Palette,
        cx: &mut Cx,
    ) -> Div {
        let mut group = row()
            .gap(px(2.))
            .rounded(px(8.))
            .bg(c.field)
            .p(px(3.))
            .flex_shrink_0();
        for &(value, caption) in options {
            group = group.child(
                button(value, c)
                    .px(px(10.))
                    .h(px(27.))
                    .rounded(px(6.))
                    .child(caption)
                    .text_color(c.muted)
                    .when(value == current, |x| {
                        x.bg(c.tint)
                            .text_color(c.accent)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .on_click(cx.listener(move |s, _, _, _| s.setting(key, json!(value)))),
            );
        }
        group
    }

    fn mcp(&self, width: f32, c: Palette, cx: &mut Cx) -> Div {
        let o = &self.settings;
        let url = format!("http://127.0.0.1:{}/mcp", o.port);
        let narrow = width < model::COMPACT;
        let toggle = self.switch("McpEnabled", o.mcp, c, cx);
        let heading = row()
            .gap(px(12.))
            .child(icon("\u{e839}").text_color(c.muted))
            .child(self.l("MCP server", "MCP 서버"));
        // The port is already present in the active URL. Only an editable
        // port field is rendered when off, always with room for five digits.
        let address = if o.mcp {
            row()
                .gap(px(8.))
                .min_w_0()
                .child(label(url.clone(), c.ink).font_family("Consolas").truncate())
                .child(
                    tool("url", "\u{e8c8}", self.l("Copy address", "주소 복사"), c)
                        .text_color(c.accent)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                            s.message(s.l("Address copied.", "주소를 복사했습니다."), false, cx);
                        })),
                )
        } else {
            row()
                .gap(px(10.))
                .flex_shrink_0()
                .child(label(self.l("Port", "포트"), c.muted))
                .child(
                    div()
                        .flex_shrink_0()
                        .w(px(104.))
                        .child(Input::new(&self.port).font_family("Consolas")),
                )
        };
        let details = if narrow {
            col()
                .gap(px(6.))
                .child(row().justify_between().child(heading).child(toggle))
                .child(address.ml(px(27.)))
        } else {
            row()
                .gap(px(16.))
                .child(heading)
                .child(flex())
                .child(address)
                .child(toggle)
        };
        card(c).py(px(12.)).child(details)
    }

    pub(super) fn preferences(&self, width: f32, c: Palette, cx: &mut Cx) -> Div {
        let o = &self.settings;
        let group = || card(c).py_0().gap_0();
        let divider = || div().flex_shrink_0().h(px(1.)).ml(px(27.)).bg(c.border);
        let theme = self.options(
            "Theme",
            &[
                ("Default", self.l("System", "시스템")),
                ("Light", self.l("Light", "밝게")),
                ("Dark", self.l("Dark", "어둡게")),
            ],
            &o.theme,
            c,
            cx,
        );
        let language = self.options(
            "Language",
            &[("ko-KR", "한국어"), ("en-US", "English")],
            if o.ko { "ko-KR" } else { "en-US" },
            c,
            cx,
        );
        col()
            .w(px(width))
            .flex_shrink_0()
            .gap(px(12.))
            .child(
                group()
                    .child(self.pref("\u{e790}", self.l("Theme", "테마"), theme, c))
                    .child(divider())
                    .child(self.pref("\u{e774}", self.l("Language", "언어"), language, c)),
            )
            .child(
                group()
                    .child(self.pref(
                        "\u{e768}",
                        self.l("Run at startup", "Windows 시작 시 실행"),
                        self.switch("StartupTask", o.startup, c, cx),
                        c,
                    ))
                    .child(divider())
                    .child(self.pref(
                        "\u{e921}",
                        self.l("Start in the tray", "트레이에서 시작"),
                        self.switch("StartOnTray", o.tray, c, cx),
                        c,
                    ))
                    .child(divider())
                    .child(self.pref(
                        "\u{e718}",
                        self.l("Always on top", "항상 위에"),
                        self.switch("TopMost", o.top, c, cx),
                        c,
                    ))
                    .child(divider())
                    .child(self.pref(
                        "\u{ea8f}",
                        self.l("Notifications", "알림"),
                        self.switch("Notification", o.notify, c, cx),
                        c,
                    )),
            )
            .child(self.mcp(width, c, cx))
            .child(
                row()
                    .gap(px(6.))
                    .child(
                        button("import", c)
                            .child(icon("\u{e896}").text_size(px(14.)))
                            .child(self.l("Import", "가져오기"))
                            .on_click(cx.listener(|s, _, w, cx| s.pick(true, w, cx))),
                    )
                    .child(
                        button("export", c)
                            .child(icon("\u{e898}").text_size(px(14.)))
                            .child(self.l("Export", "내보내기"))
                            .on_click(cx.listener(|s, _, w, cx| s.pick(false, w, cx))),
                    )
                    .child(flex())
                    .child(hint(concat!("v", env!("CARGO_PKG_VERSION")), c)),
            )
    }
}
