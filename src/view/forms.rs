use super::*;

struct RuleDrag(usize);

const FIELD_WIDTH: f32 = 335.;
const FIELD_HEIGHT: Pixels = px(30.);

// Reserve the same drag border, inset and action column in both cards.
fn control_row() -> Div {
    row()
        .gap(px(10.))
        .px(px(7.))
        .border_2()
        .border_color(transparent_black())
}

fn action_slot() -> Div {
    div()
        .size(FIELD_HEIGHT)
        .flex_shrink_0()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

// GPUI Kit aligns the text, caret and selection together. Keep selection
// gestures inside the field so they cannot start a rule drag.
fn rule_input(field: &Field, color: Hsla, cx: &mut Cx) -> Div {
    // Input::h only affects multiline fields in GPUI Kit.
    let input = Styled::h(Input::new(field), FIELD_HEIGHT)
        .font_family("Consolas")
        .text_size(cx.theme().font_size)
        .text_color(color)
        .text_center();
    text_field(field, false, cx, input)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
}

fn section(text: &'static str) -> Div {
    title(text).ml(px(3.)).mb(px(2.))
}
fn line(name: &'static str, element: impl IntoElement) -> Div {
    row()
        .justify_between()
        .gap(px(14.))
        .child(name)
        .child(div().w(px(FIELD_WIDTH)).child(element))
}

impl Editor {
    fn shortcut_row(&self, f: &Form, c: Palette, cx: &mut Cx) -> Div {
        let profile = self.profiles.iter().find(|p| p.id == f.id);
        let key = profile.map_or("", |p| p.shortcut.as_str());
        let caption = if self.recording.is_some() {
            self.l("Press a shortcut…", "단축키를 누르세요…")
        } else if key.is_empty() {
            self.l("Click to set a shortcut", "클릭하여 단축키 지정")
        } else {
            key
        };
        let color = if self.recording.is_some() {
            c.accent
        } else if profile.is_some_and(|p| p.failed) {
            c.danger
        } else if key.is_empty() {
            c.muted
        } else {
            c.ink
        };
        let clear = self.l("Clear shortcut", "단축키 해제");
        let record = button("record", c)
            .track_focus(&self.recorder)
            .w_full()
            .h(FIELD_HEIGHT)
            .bg(c.bg)
            .border_1()
            .border_color(if self.recording.is_some() {
                c.accent
            } else {
                c.control_border
            })
            .text_color(color)
            .child(div().truncate().child(caption.to_owned()))
            .on_click(cx.listener(|s, _, w, cx| {
                if s.recording.is_some() {
                    s.stop_recording(w, cx);
                    w.focus(&s.root, cx);
                } else {
                    s.recording = Some(platform::ShortcutRecorder::new(w));
                    w.focus(&s.recorder, cx);
                    s.record_state(w);
                    cx.notify();
                }
            }));
        let controls = control_row()
            .child(
                line(self.l("Shortcut", "단축키"), record)
                    .min_w_0()
                    .flex_1(),
            )
            .child(action_slot().when(!key.is_empty(), |x| {
                x.child(
                    small("clear-key", "\u{e711}", c)
                        .size_full()
                        .bg(c.hover)
                        .when(!cx.has_active_drag(), |x| {
                            x.tooltip(move |w, cx| Tooltip::new(clear).build(w, cx))
                        })
                        .on_click(cx.listener(|s, _, w, cx| s.set_shortcut(0, 0, w, cx))),
                )
            }));
        card(c)
            .child(hint(
                self.l(
                    "Select text in another app and press this shortcut to copy the result to the clipboard.",
                    "다른 프로그램에서 텍스트를 선택하고 단축키를 누르면 변환된 내용이 클립보드에 복사됩니다.",
                ),
                c,
            ))
            .child(controls)
    }

    pub(super) fn details(&self, f: &Form, c: Palette, cx: &mut Cx) -> Div {
        let mut rules = card(c).gap(px(6.)).child(hint(
            self.l(
                "Regular expressions are applied in order.",
                "정규표현식을 순서대로 적용합니다.",
            ),
            c,
        ));
        for (i, (pattern, replacement)) in f.rules.iter().enumerate() {
            let editor = cx.entity().downgrade();
            let moving = matches!(self.dragging, Some(DragOrigin::Rule(index)) if i == index);
            rules = rules.child(
                control_row()
                    .id(("rule", i))
                    .py(px(7.))
                    .rounded(px(6.))
                    .when(moving, |x| {
                        x.border_dashed()
                            .border_color(c.drag)
                            .bg(c.drag.opacity(0.07))
                    })
                    .on_drag(RuleDrag(i), move |_, _, _, cx| {
                        let _ = editor.update(cx, |s, cx| {
                            s.dragging = Some(DragOrigin::Rule(i));
                            cx.notify();
                        });
                        cx.new(|_| Empty)
                    })
                    .child(label(format!("{:02}", i + 1), c.muted))
                    .child(
                        col()
                            .min_w_0()
                            .flex_1()
                            .gap(px(5.))
                            .child(line(
                                self.l("Regular expression", "정규식 표현"),
                                rule_input(pattern, c.ink, cx),
                            ))
                            .child(line(
                                self.l("└  Replace with", "└  치환하기"),
                                rule_input(replacement, c.replacement, cx),
                            )),
                    )
                    .child(
                        action_slot().child(
                            small(("remove", i), "\u{e738}", c)
                                .size_full()
                                .bg(c.hover)
                                .on_click(cx.listener(move |s, _, _, cx| {
                                    if let Some(f) = s.form.as_mut()
                                        && i < f.rules.len()
                                    {
                                        f.rules.remove(i);
                                        s.changed(cx);
                                    }
                                })),
                        ),
                    )
                    .drag_over::<RuleDrag>(move |style, drag, _, _| {
                        if drag.0 == i {
                            style
                        } else {
                            style.bg(c.drag.opacity(0.20)).border_color(c.drag)
                        }
                    })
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
        let add = button("add-rule", c)
            .h(px(49.))
            .bg(c.panel)
            .border_1()
            .border_color(c.border)
            .child(svg().path(icons::ADD).size(px(18.)).text_color(c.ink))
            .child(self.l("Add regex item", "정규식 항목 추가"))
            .on_click(cx.listener(|s, _, w, cx| {
                if let Some(f) = s.form.as_mut() {
                    let pair = rule_fields(&Rule::default(), w, cx);
                    pair.0.update(cx, |state, cx| state.focus(w, cx));
                    f.rules.push(pair);
                    s.changed(cx);
                }
            }));
        let test = card(c)
            .child(hint(
                self.l(
                    "Type or paste sample text. The result updates below as you edit the rules.",
                    "위쪽에 테스트할 텍스트를 입력하면 정규식 체인을 적용한 결과가 아래에 표시됩니다.",
                ),
                c,
            ))
            .child(text_field(&f.input, false, cx, Textarea::new(&f.input).h(px(300.))))
            .child(row().justify_center().h(px(28.)).child(icon("\u{e70d}")))
            .child(text_field(&f.output, true, cx, Textarea::new(&f.output).readonly(true).h(px(300.))));
        col()
            .w_full()
            .max_w(px(900.))
            .flex_shrink_0()
            .gap(px(5.))
            .child(section(self.l("Shortcut settings", "단축키 설정")))
            .child(self.shortcut_row(f, c, cx))
            .child(section(self.l("Regex chain", "정규식 체인")).mt(px(14.)))
            .child(rules)
            .child(add)
            .child(section(self.l("Test regex chain", "정규식 체인 테스트")).mt(px(14.)))
            .child(test)
    }

    fn switch(&self, key: &'static str, on: bool, c: Palette, cx: &mut Cx) -> Stateful<Div> {
        let toggle = row()
            .id(key)
            .w(px(40.))
            .h(px(21.))
            .px(px(4.))
            .rounded_full()
            .flex_shrink_0()
            .border_1()
            .border_color(if on { c.primary } else { c.muted })
            .when(on, |x| x.justify_end().bg(c.primary))
            .child(
                div()
                    .size(px(13.))
                    .rounded_full()
                    .bg(if on { c.panel } else { c.muted }),
            );
        if key == "StartOnTray" && !self.settings.startup {
            return toggle.cursor_default();
        }
        toggle
            .cursor_pointer()
            .on_click(cx.listener(move |s, _, w, cx| {
                if key == "McpEnabled" && !on {
                    let text = s.port.read(cx).value();
                    if text.trim().parse::<u16>().unwrap_or(0) == 0 {
                        s.commit_port(cx);
                        return;
                    }
                    s.commit_port(cx);
                }
                w.focus(&s.root, cx);
                s.setting(key, json!(!on));
            }))
    }

    fn pref(
        &self,
        name: &'static str,
        desc: Option<&'static str>,
        right: impl IntoElement,
        c: Palette,
    ) -> Div {
        card(c).py(px(10.)).min_h(px(54.)).justify_center().child(
            row()
                .gap(px(20.))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(name)
                        .children(desc.map(|text| hint(text, c).whitespace_normal())),
                )
                .child(right),
        )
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
            .flex_shrink_0()
            .gap(px(2.))
            .rounded(px(5.))
            .bg(c.bg)
            .p(px(2.));
        for &(value, caption) in options {
            group = group.child(
                button(value, c)
                    .px(px(8.))
                    .h(px(28.))
                    .child(caption)
                    .when(value == current, |x| x.bg(c.tint).text_color(c.accent))
                    .on_click(cx.listener(move |s, _, _, _| s.setting(key, json!(value)))),
            );
        }
        group
    }

    pub(super) fn preferences(&self, w: &Window, c: Palette, cx: &mut Cx) -> Div {
        let o = &self.settings;
        let url = format!("http://127.0.0.1:{}/mcp", o.port);
        let endpoint = |id: &'static str, caption: &'static str, url: String, cx: &mut Cx| {
            row()
                .w_full()
                .gap(px(8.))
                .child(hint(caption, c).w(px(78.)).flex_shrink_0())
                .child(
                    flex()
                        .bg(c.bg)
                        .px_3()
                        .py_2()
                        .rounded(px(4.))
                        .font_family("Consolas")
                        .truncate()
                        .child(url.clone()),
                )
                .child(
                    action(id, c)
                        .w(px(32.))
                        .px_0()
                        .child(
                            svg()
                                .path(icons::COPY)
                                .size(px(18.))
                                .text_color(c.on_primary),
                        )
                        .when(!o.mcp, |x| x.opacity(0.4).cursor_default())
                        .when(o.mcp, |x| {
                            x.on_click(cx.listener(move |s, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                s.notify_user(
                                    s.l("URL copied.", "주소를 복사했습니다."),
                                    ToastKind::Success,
                                    cx,
                                );
                            }))
                        }),
                )
        };
        let narrow = crate::model::stack_mcp_controls(f32::from(w.viewport_size().width));
        let controls = row()
            .flex_shrink_0()
            .gap(px(12.))
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(96.))
                    .min_w(px(96.))
                    .child(text_field(
                        &self.port,
                        o.mcp,
                        cx,
                        Input::new(&self.port).readonly(o.mcp),
                    )),
            )
            .child(self.switch("McpEnabled", o.mcp, c, cx));
        let help = hint(self.l(
            "Use Text only for transformations or Full access to edit profiles and settings. Turn off MCP to change the port.",
            "텍스트 변환에는 텍스트 전용 주소를, 프로필과 설정 변경에는 전체 기능 주소를 사용하세요. 포트를 바꾸려면 서버를 끄세요."), c)
            .min_w_0().whitespace_normal();
        let mcp_title = self.l("MCP server", "MCP 서버");
        let heading = if narrow {
            col()
                .w_full()
                .gap(px(7.))
                .child(
                    row()
                        .w_full()
                        .justify_between()
                        .gap(px(10.))
                        .child(mcp_title)
                        .child(controls),
                )
                .child(help)
        } else {
            row()
                .w_full()
                .gap(px(16.))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(mcp_title)
                        .child(help),
                )
                .child(controls)
        };
        col()
            .w_full()
            .max_w(px(800.))
            .flex_shrink_0()
            .gap(px(5.))
            .child(section(self.l("General", "일반")))
            .child(self.pref(
                self.l("Run at startup", "Windows 시작 시 실행"),
                None,
                self.switch("StartupTask", o.startup, c, cx),
                c,
            ))
            .child(
                self.pref(
                    self.l("Start in the tray", "트레이에서 시작"),
                    Some(if o.startup {
                        self.l(
                            "Keep the editor closed when you sign in.",
                            "로그인할 때 편집기를 열지 않고 트레이에서 시작합니다.",
                        )
                    } else {
                        self.l(
                            "Turn on Run at startup to use this option.",
                            "Windows 시작 시 실행을 켜면 사용할 수 있습니다.",
                        )
                    }),
                    self.switch("StartOnTray", o.tray, c, cx),
                    c,
                )
                .when(!o.startup, |x| x.opacity(0.55)),
            )
            .child(self.pref(
                self.l("Shortcut notifications", "단축키 알림"),
                Some(self.l(
                    "Show shortcut results in Windows notifications.",
                    "단축키 실행 결과를 Windows 알림으로 표시합니다.",
                )),
                self.options(
                    "NotificationMode",
                    &[
                        ("Off", self.l("Off", "끔")),
                        ("Silent", self.l("Silent", "알림만")),
                        ("Sound", self.l("With sound", "소리 포함")),
                    ],
                    &o.notification_mode,
                    c,
                    cx,
                ),
                c,
            ))
            .child(section(self.l("Appearance", "화면")).mt(px(14.)))
            .child(self.pref(
                self.l("Theme", "테마"),
                None,
                self.options(
                    "Theme",
                    &[
                        ("Default", self.l("System", "시스템")),
                        ("Light", self.l("Light", "밝게")),
                        ("Dark", self.l("Dark", "어둡게")),
                    ],
                    &o.theme,
                    c,
                    cx,
                ),
                c,
            ))
            .child(self.pref(
                self.l("Language", "언어"),
                None,
                self.options(
                    "Language",
                    &[("ko-KR", "한국어"), ("en-US", "English")],
                    if o.ko { "ko-KR" } else { "en-US" },
                    c,
                    cx,
                ),
                c,
            ))
            .child(self.pref(
                self.l("Always on top", "항상 위에"),
                None,
                self.switch("TopMost", o.top, c, cx),
                c,
            ))
            .child(section(self.l("AI agents", "AI 에이전트")).mt(px(14.)))
            .child(
                card(c)
                    .gap(px(10.))
                    .child(heading)
                    .child(endpoint(
                        "text-url",
                        self.l("Text only", "텍스트 전용"),
                        format!("{url}/text"),
                        cx,
                    ))
                    .child(endpoint("url", self.l("Full access", "전체 기능"), url, cx)),
            )
            .child(section(self.l("Data management", "데이터 관리")).mt(px(14.)))
            .child(
                row()
                    .gap(px(10.))
                    .child(
                        button("import", c)
                            .bg(c.panel)
                            .child(self.l("Import", "가져오기"))
                            .on_click(cx.listener(|s, _, w, cx| s.pick(true, w, cx))),
                    )
                    .child(
                        button("export", c)
                            .bg(c.panel)
                            .child(self.l("Export", "내보내기"))
                            .on_click(cx.listener(|s, _, w, cx| s.pick(false, w, cx))),
                    )
                    .child(flex())
                    .child(label(
                        concat!("Delete Newline ", env!("CARGO_PKG_VERSION")),
                        c.muted,
                    )),
            )
    }
}
