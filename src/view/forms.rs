use super::*;

struct RuleDrag(usize);

const FIELD_WIDTH: f32 = 335.;

// The input paints its own text, caret and selection. Inset all three at
// once using the cached glyph layout. Let long lines scroll normally.
fn rule_inset(width: Pixels) -> Pixels {
    ((px(FIELD_WIDTH - 2.) - width) * 0.5).max(px(12.))
}

// Bubble through the text control first, then stop before the row can
// start a drag. Selecting a pattern must never move its rule.
fn rule_input(field: &Field, color: Hsla, w: &Window, cx: &mut Cx) -> Div {
    let font_size = cx.theme().font_size;
    let width = match field.read(cx).text().as_str() {
        Some("") => px(0.),
        Some(text) if text.len() <= 512 && !text.contains(['\n', '\r']) => {
            let mut run = w.text_style().to_run(text.len());
            run.font = font("Consolas");
            w.text_system()
                .layout_line(text, font_size, &[run], None)
                .width
        }
        _ => px(FIELD_WIDTH),
    };
    text_field(field, false, cx, |x| {
        // The input reserves another 10 px to the right of the caret.
        x.font_family("Consolas")
            .text_size(font_size)
            .text_color(color)
            .pl(rule_inset(width))
            .pr(px(2.))
    })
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
        let caption = if self.recording {
            self.l("Press a shortcut…", "단축키를 누르세요…")
        } else if key.is_empty() {
            self.l("Click to set a shortcut", "클릭하여 단축키 지정")
        } else {
            key
        };
        let color = if self.recording {
            c.accent
        } else if profile.is_some_and(|p| p.failed) {
            c.danger
        } else if key.is_empty() {
            c.muted
        } else {
            c.ink
        };
        let clear = self.l("Clear shortcut", "단축키 해제");
        let controls = row()
            .gap_1()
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
                        c.control_border
                    })
                    .text_color(color)
                    .child(div().truncate().child(caption.to_owned()))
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
                x.child(
                    small("clear-key", "\u{e711}", c)
                        .when(!cx.has_active_drag(), |x| {
                            x.tooltip(move |w, cx| Tooltip::new(clear).build(w, cx))
                        })
                        .on_click(cx.listener(|s, _, w, cx| s.set_shortcut(0, 0, w, cx))),
                )
            });
        card(c)
            .child(hint(
                self.l(
                    "Select text in another app and press this shortcut to copy the result to the clipboard.",
                    "다른 프로그램에서 텍스트를 선택하고 단축키를 누르면 변환된 내용이 클립보드에 복사됩니다.",
                ),
                c,
            ))
            .child(line(self.l("Shortcut", "단축키"), controls))
    }

    pub(super) fn details(&self, f: &Form, w: &Window, c: Palette, cx: &mut Cx) -> Div {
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
                row()
                    .id(("rule", i))
                    .gap(px(10.))
                    .p(px(7.))
                    .rounded(px(6.))
                    .border_2()
                    .border_color(transparent_black())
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
                                rule_input(pattern, c.ink, w, cx),
                            ))
                            .child(line(
                                self.l("└  Replace with", "└  치환하기"),
                                rule_input(replacement, c.replacement, w, cx),
                            )),
                    )
                    .child(
                        div()
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .child(small(("remove", i), "\u{e738}", c).bg(c.hover).on_click(
                                cx.listener(move |s, _, _, cx| {
                                    if let Some(f) = s.form.as_mut()
                                        && i < f.rules.len()
                                    {
                                        f.rules.remove(i);
                                        s.changed(cx);
                                    }
                                }),
                            )),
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
            .child(text_field(&f.input, false, cx, |x| x.h(px(300.))))
            .child(row().justify_center().h(px(28.)).child(icon("\u{e70d}")))
            .child(text_field(&f.output, true, cx, |x| x.h(px(300.))));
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
        name: &'static str,
        desc: &'static str,
        right: impl IntoElement,
        c: Palette,
    ) -> Div {
        card(c).child(
            row()
                .gap(px(20.))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .gap(px(3.))
                        .child(name)
                        .child(hint(desc, c)),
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
        let mut group = row().gap(px(2.)).rounded(px(5.)).bg(c.bg).p(px(2.));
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
                    .child(text_field(&self.port, o.mcp, cx, |x| x)),
            )
            .child(self.switch("McpEnabled", o.mcp, c, cx));
        let help = hint(self.l(
            "Use Text only for cleanup, or Full access to edit profiles and settings. Turn off MCP to change the port.",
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
            .child(self.pref(
                self.l("Run at startup", "Windows 시작 시 실행"),
                self.l(
                    "Start the application when you sign in to Windows.",
                    "Windows에 로그인할 때 자동으로 애플리케이션을 시작합니다.",
                ),
                self.switch("StartupTask", o.startup, c, cx),
                c,
            ))
            .child(self.pref(
                self.l("Start in the tray", "트레이에서 시작"),
                self.l(
                    "Keep the editor closed at sign-in. Opening the app from Start always shows it.",
                    "로그인할 때 트레이에서 시작합니다. 시작 메뉴에서 열면 편집기가 표시됩니다.",
                ),
                self.switch("StartOnTray", o.tray, c, cx),
                c,
            ))
            .child(self.pref(
                self.l("Theme", "테마"),
                self.l(
                    "Change the appearance of the application.",
                    "애플리케이션의 테마를 변경합니다.",
                ),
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
                self.l(
                    "Change the display language.",
                    "애플리케이션 표시 언어를 변경합니다.",
                ),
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
                self.l("Notifications", "알림"),
                self.l(
                    "Show a notification after a shortcut runs.",
                    "단축키로 텍스트를 변환한 후 알림을 표시합니다.",
                ),
                self.switch("Notification", o.notify, c, cx),
                c,
            ))
            .child(self.pref(
                self.l("Always on top", "항상 위에"),
                self.l(
                    "Keep this window above other windows.",
                    "애플리케이션 창을 다른 창들 위에 유지합니다.",
                ),
                self.switch("TopMost", o.top, c, cx),
                c,
            ))
            .child(
                card(c).gap(px(10.)).child(heading)
                    .child(endpoint("text-url", self.l("Text only", "텍스트 전용"), format!("{url}/text"), cx))
                    .child(endpoint("url", self.l("Full access", "전체 기능"), url, cx))
            )
            .child(
                row()
                    .mt(px(15.))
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

#[cfg(test)]
mod tests {
    use super::{FIELD_WIDTH, px, rule_inset};

    #[test]
    fn rule_inset_centers_short_values_and_allows_overflow() {
        for width in [0., 23., 143.5, 309.] {
            assert_eq!(
                px(1.) + rule_inset(px(width)) + px(width / 2.),
                px(FIELD_WIDTH / 2.)
            );
        }
        assert_eq!(rule_inset(px(1000.)), px(12.));
    }
}
