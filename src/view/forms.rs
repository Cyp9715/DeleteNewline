use super::*;

struct RuleDrag(usize);

fn section(text: &'static str) -> Div {
    title(text).mt(px(14.)).mb(px(2.)).ml(px(3.))
}
fn line(name: &'static str, element: impl IntoElement) -> Div {
    row()
        .justify_between()
        .gap(px(14.))
        .child(name)
        .child(div().w(px(335.)).child(element))
}

impl Editor {
    pub(super) fn details(&self, f: &Form, c: Palette, cx: &mut Cx) -> Div {
        let p = self.profiles.iter().find(|p| p.id == f.id);
        let shortcut = p.map(|p| p.shortcut.as_str()).unwrap_or_default();
        let failed = p.is_some_and(|p| p.failed);
        let current_group = p
            .and_then(|p| self.groups.iter().find(|g| Some(&g.id) == p.group.as_ref()))
            .map(|g| g.name.as_str())
            .unwrap_or_else(|| self.l("Ungrouped", "미분류"));
        let caption = if self.recording {
            self.l("Press a shortcut…", "단축키를 누르세요…")
        } else if shortcut.is_empty() {
            self.l("Press to set a shortcut", "클릭하여 단축키 지정")
        } else {
            shortcut
        };
        let mut rules=card(c).gap(px(12.))
            .child(hint(self.l("Rules run in sequence. Drag to reorder. Replacements accept $1, \\n and \\t.",
                "정규표현식을 순서대로 적용합니다. 항목을 끌어 순서를 바꿀 수 있습니다. 치환에는 $1, \\n, \\t를 사용할 수 있습니다."),c));
        for (i, (pattern, replacement)) in f.rules.iter().enumerate() {
            let drag_title = self.l("Rule", "규칙");
            rules =
                rules.child(
                    row()
                        .id(("rule", i))
                        .gap(px(10.))
                        .pt(px(5.))
                        .border_t_1()
                        .border_color(c.border)
                        .child(
                            row()
                                .id(("handle", i))
                                .cursor_pointer()
                                .text_color(c.muted)
                                .gap_1()
                                .child(icon("\u{e700}").text_size(px(13.)))
                                .child(label(format!("{:02}", i + 1), c.muted))
                                .on_drag(RuleDrag(i), move |_, _, _, cx| {
                                    cx.new(|_| DragLabel(format!("{} {}", drag_title, i + 1)))
                                }),
                        )
                        .child(
                            col()
                                .min_w_0()
                                .flex_1()
                                .gap(px(5.))
                                .child(line(
                                    self.l("Regular expression", "정규식 표현"),
                                    Input::new(pattern).font_family("Consolas"),
                                ))
                                .child(line(
                                    self.l("└  Replace with", "└  치환하기"),
                                    Input::new(replacement)
                                        .font_family("Consolas")
                                        .text_color(c.replacement),
                                )),
                        )
                        .child(small(("remove", i), "\u{e738}", c).bg(c.hover).on_click(
                            cx.listener(move |s, _, _, cx| {
                                if let Some(f) = s.form.as_mut()
                                    && i < f.rules.len()
                                {
                                    f.rules.remove(i);
                                    s.changed(cx);
                                }
                            }),
                        ))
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
        col().w_full().max_w(px(900.)).flex_shrink_0().gap(px(5.))
            .child(title(self.l("Hotkey settings","단축키 설정")).ml(px(3.)).mb(px(2.)))
            .child(card(c)
                .child(hint(self.l("Select text in any app, press this shortcut and paste the transformed text.",
                    "다른 프로그램에서 텍스트를 선택하고 단축키를 누르면 변환된 내용이 클립보드에 복사됩니다."),c).mb(px(5.)))
                .child(line(self.l("Hotkey name","단축키 이름"),Input::new(&f.name)))
                .child(line(self.l("Description","단축키 설명"),Input::new(&f.note)))
                .child(line(self.l("Hotkey","단축키"),row().gap_1()
                    .child(button("record",c).track_focus(&self.recorder).flex_1().min_w_0().bg(c.bg)
                        .border_1().border_color(if failed {c.danger}else if self.recording {c.accent}else{c.border})
                        .when(self.recording,|x|x.text_color(c.accent)).child(caption.to_owned())
                        .on_click(cx.listener(|s,_,w,cx| {
                            s.recording = !s.recording;
                            if s.recording {w.focus(&s.recorder);}else{w.focus(&s.root);}
                            s.record_state(w);cx.notify();
                        })))
                    .when(!shortcut.is_empty(),|x|x.child(small("clear-key","\u{e711}",c)
                        .on_click(cx.listener(|s,_,w,cx|s.set_shortcut(0,0,w,cx)))))))
                .when(failed,|x|x.child(label(self.l("Shortcut unavailable. Choose another combination.","등록할 수 없는 단축키입니다. 다른 조합을 선택하세요."),c.danger)))
                .child(line(self.l("Group","그룹"),button("assign",c).justify_start().bg(c.bg).border_1().border_color(c.border)
                    .child(icon("\u{e8b7}")).child(flex().truncate().child(current_group.to_owned())).child(icon("\u{e70d}").text_size(px(11.)))
                    .on_click(cx.listener(|s,_,_,cx| {s.popup=Some(Popup::Move);cx.notify();})))))
            .child(section(self.l("Regex chain","정규식 체인"))).child(rules)
            .child(button("add-rule",c).h(px(49.)).bg(c.panel).border_1().border_color(c.border)
                .child(icon("\u{e710}")).child(self.l("Add regex item","정규식 항목 추가"))
                .on_click(cx.listener(|s,_,w,cx|{
                    if let Some(f)=s.form.as_mut(){
                        let pair=rule_fields(&Rule::default(),w,cx);
                        pair.0.update(cx,|state,cx|state.focus(w,cx));
                        f.rules.push(pair);s.changed(cx);
                    }
                })))
            .child(section(self.l("Test regex chain","정규식 체인 테스트")))
            .child(card(c)
                .child(hint(self.l("Type or paste sample text. The result updates below as you edit the rules.",
                    "위쪽에 테스트할 텍스트를 입력하면 정규식 체인을 적용한 결과가 아래에 표시됩니다."),c))
                .child(Input::new(&f.input).h(px(300.)))
                .child(row().justify_center().h(px(28.)).child(icon("\u{e70d}")))
                .when_some(f.error.as_ref(),|x,e|x.child(label(e.clone(),c.danger)))
                .child(Input::new(&f.output).h(px(300.)).disabled(true))
                .child(row().justify_end().child(button("copy",c).text_color(c.accent).child(icon("\u{e8c8}")).child(self.l("Copy output","결과 복사"))
                    .when(f.error.is_none()&&!self.dirty&&self.saving.is_none(),|x|x.on_click(cx.listener(|s,_,_,cx|{
                        if let Some(f)=&s.form{
                            cx.write_to_clipboard(ClipboardItem::new_string(f.result.clone()));
                            s.message(s.l("Output copied.","결과를 복사했습니다."),false,cx);
                        }
                    }))))))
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
        let installed = o.skill == "installed";
        let narrow =
            crate::model::stack_mcp_controls(f32::from(w.viewport_size().width), self.expanded);
        let controls = row()
            .flex_shrink_0()
            .gap(px(12.))
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(96.))
                    .min_w(px(96.))
                    .child(Input::new(&self.port).disabled(o.mcp)),
            )
            .child(self.switch("McpEnabled", o.mcp, c, cx));
        let help = hint(self.l(
            "Local agents can manage profiles and settings. Turn the server off to edit the port.",
            "같은 PC의 에이전트가 프로필과 설정을 관리합니다. 포트를 바꾸려면 서버를 끄세요."), c)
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
                    "Start with the editor closed.",
                    "편집기를 열지 않고 시스템 트레이에서 시작합니다.",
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
                    "Show a Windows notification after a shortcut runs.",
                    "단축키로 텍스트를 변환한 후 Windows 알림을 보냅니다.",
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
                card(c).gap(px(12.)).child(heading).child(
                    row()
                        .gap(px(8.))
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
                            action("url", c)
                                .w(px(32.))
                                .px_0()
                                .child(icon("\u{e8c8}"))
                                .when(!o.mcp, |x| x.opacity(0.4).cursor_default())
                                .when(o.mcp, |x| {
                                    x.on_click(cx.listener(move |s, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            url.clone(),
                                        ));
                                        s.message(
                                            s.l("URL copied.", "주소를 복사했습니다."),
                                            false,
                                            cx,
                                        );
                                    }))
                                }),
                        ),
                ),
            )
            .child(
                self.pref(
                    self.l("Codex skill", "Codex 스킬"),
                    r"%USERPROFILE%\.agents\skills\DeleteNewline",
                    button("install-skill", c)
                        .bg(c.bg)
                        .when(installed, |x| {
                            x.cursor_default()
                                .text_color(c.good)
                                .child(icon("\u{e73e}"))
                                .child(self.l("Installed", "설치됨"))
                        })
                        .when(!installed, |x| {
                            x.child(self.l("Install", "설치")).on_click(
                                cx.listener(|s, _, _, _| s.send(json!({"op":"installSkill"}))),
                            )
                        }),
                    c,
                ),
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
