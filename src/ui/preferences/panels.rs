use super::*;
use std::time::Instant;

impl Shell {
    pub(super) fn note(&self, glyph: I, label: &'static str) -> Div {
        line()
            .gap_2()
            .flex_shrink_0()
            .child(icon(glyph, 15., self.c.muted))
            .child(text(label, 12., self.c.muted).flex_1())
    }

    fn accents(&self, w: &mut Window, cx: &mut Cx) -> Div {
        use gpui_kit::component::tooltip::Tooltip;
        let c = self.c;
        let mut row = line().gap(px(10.)).flex_shrink_0().child(strong(
            SettingControl::Accent.label(self.en()),
            design::BODY,
            c.text,
        ));
        let choices = [
            (Accent::Azure, self.t("晴蓝", "Azure")),
            (Accent::Iris, self.t("鸢尾紫", "Iris")),
            (Accent::Lagoon, self.t("湖青", "Lagoon")),
            (Accent::Berry, self.t("莓果红", "Berry")),
        ];
        let mut swatches = line().gap(px(12.));
        for (i, (accent, name)) in choices.into_iter().enumerate() {
            let selected = accent == self.appearance.accent;
            if selected {
                row = row.child(text(name, 13., c.accent));
            }
            let fill = design::palette(false, accent).primary;
            let progress = gpui_kit::base::transition(
                gpui::ElementId::from(("swatch", i)),
                if selected { 1.0_f32 } else { 0. },
                gpui_kit::base::Transition::new(Duration::from_millis(design::REVEAL_TIME))
                    .ease(motion::ease),
                w,
                cx,
            );
            swatches = swatches.child(
                line()
                    .id(("accent", i))
                    .size(px(34.))
                    .rounded_full()
                    .role(Role::Button)
                    .aria_label(name)
                    .aria_selected(selected)
                    .focusable()
                    .tab_stop(true)
                    .justify_center()
                    .border_2()
                    .border_color(c.accent.alpha(progress))
                    .cursor_pointer()
                    .hover(move |v| v.bg(c.hover))
                    .focus_visible(move |v| v.border_color(c.text))
                    .child(
                        line()
                            .size(px(26. - 2. * progress))
                            .rounded_full()
                            .bg(fill)
                            .justify_center()
                            .child(icon(I::Check, 16., gpui::white().alpha(progress))),
                    )
                    .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.choose_appearance(
                            Appearance {
                                accent,
                                ..s.appearance
                            },
                            w,
                            cx,
                        );
                    }))
                    .map(reveal_on_focus),
            );
        }
        row.child(spacer()).child(swatches)
    }

    pub(super) fn appearance_pane(&self, w: &mut Window, cx: &mut Cx) -> Div {
        use SettingControl as Group;
        let c = self.c;
        let mut themes = line().w_full().gap_3().flex_shrink_0();
        for (i, (theme, label, glyph)) in [
            (Theme::System, self.t("跟随系统", "System"), I::Monitor),
            (Theme::Light, self.t("浅色", "Light"), I::Sun),
            (Theme::Dark, self.t("深色", "Dark"), I::Moon),
        ]
        .into_iter()
        .enumerate()
        {
            let selected = self.prefs.theme == theme;
            let ink = if selected { c.accent } else { c.text };
            let miniature = line()
                .w_full()
                .items_stretch()
                .overflow_hidden()
                .rounded(px(6.))
                .h(px(if self.short { 42. } else { 74. }))
                .border_1()
                .border_color(c.line)
                .child(theme_sample(
                    design::palette(theme == Theme::Dark, self.appearance.accent),
                    true,
                ))
                .child(theme_sample(
                    design::palette(theme != Theme::Light, self.appearance.accent),
                    false,
                ));
            themes = themes.child(
                stack()
                    .id(("theme-card", i))
                    .role(Role::Button)
                    .aria_label(label)
                    .aria_selected(selected)
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |s| s.border_color(c.accent))
                    .flex_1()
                    .gap_2()
                    .rounded(px(10.))
                    .p(px(9.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if selected { c.accent } else { c.line })
                    .bg(if selected { c.tint } else { c.surface })
                    .when(!selected, |s| {
                        s.hover(move |v| v.bg(c.bg).border_color(c.subtle))
                    })
                    .active(|s| s.opacity(0.78))
                    .child(miniature)
                    .child(
                        line()
                            .w_full()
                            .gap_2()
                            .px_1()
                            .child(icon(glyph, 15., ink))
                            .child(text(label, 13., ink).whitespace_nowrap())
                            .child(spacer())
                            .when(selected, |v| v.child(icon(I::CircleCheck, 16., ink))),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| s.choose_theme(theme, w, cx)))
                    .map(reveal_on_focus),
            );
        }
        let language = self.choice(
            "settings-language",
            ["简体中文", "English"],
            usize::from(self.en()),
            w,
            cx,
            |s, i, w, cx| s.choose_language([Language::Zh, Language::En][i], w, cx),
        );
        let reading = self.choice(
            "list-type",
            [self.t("标准", "Standard"), self.t("大号", "Larger")],
            usize::from(self.appearance.large_rows),
            w,
            cx,
            |s, i, w, cx| {
                s.choose_appearance(
                    Appearance {
                        large_rows: i == 1,
                        ..s.appearance
                    },
                    w,
                    cx,
                )
            },
        );
        let spacing = if self.short { 7. } else { 13. };
        let group = |control: SettingControl, row: Div| {
            self.highlight_group(
                row.flex_shrink_0()
                    .id(("appearance-group", control.group())),
                control,
            )
        };
        stack()
            .flex_shrink_0()
            .w_full()
            .gap(px(spacing))
            .when(self.preferences.jump.is_some(), |pane| {
                pane.child(
                    strong(Section::Appearance.label(self.en()), 19., c.text)
                        .flex_shrink_0()
                        .mb(px(if self.short { 5. } else { 6. })),
                )
            })
            .child(group(
                Group::Theme,
                stack()
                    .gap_2()
                    .child(strong(Group::Theme.label(self.en()), 14., c.text))
                    .child(themes),
            ))
            .child(self.divider())
            .child(group(Group::Accent, self.accents(w, cx)))
            .child(self.divider())
            .child(group(
                Group::Language,
                line()
                    .w_full()
                    .gap_2()
                    .child(strong(Group::Language.label(self.en()), 14., c.text))
                    .child(spacer())
                    .child(div().w(px(258.)).child(language.map(reveal_on_focus))),
            ))
            .child(self.divider())
            .child(group(
                Group::TextSize,
                line()
                    .gap_2()
                    .child(
                        stack()
                            .flex_1()
                            .child(strong(
                                Group::TextSize.label(self.en()),
                                design::BODY,
                                c.text,
                            ))
                            .child(
                                text(
                                    self.t("示例 · 后台服务", "Sample · Windows service"),
                                    design::CAPTION + self.reading_step(),
                                    c.muted,
                                )
                                .truncate(),
                            ),
                    )
                    .child(div().w(px(258.)).child(reading.map(reveal_on_focus))),
            ))
            .child(self.divider())
            .child(group(
                Group::Compact,
                line()
                    .gap_2()
                    .child(
                        stack()
                            .gap_1()
                            .flex_1()
                            .child(strong(Group::Compact.label(self.en()), 14., c.text))
                            .child(text(
                                self.t(
                                    "减小行间距，在同一屏显示更多服务和任务。",
                                    "Fit more services and tasks on screen.",
                                ),
                                13.,
                                c.muted,
                            )),
                    )
                    .child(self.dense_switch(cx)),
            ))
    }

    pub(super) fn motion_pane(&self, w: &mut Window, cx: &mut Cx) -> Div {
        let c = self.c;
        let label = match self.ui.reduced_motion {
            None => self.t(
                "切回 WinOrdo 时同步 Windows 的动画设置。",
                "Rechecks Windows animation effects when you return.",
            ),
            Some(false) => self.t(
                "鼠标切页时平滑过渡，键盘切页时立即显示。",
                "Clicks animate page changes. Keyboard navigation is instant.",
            ),
            Some(true) => self.t(
                "切页即时生效，保留选中状态和焦点提示。",
                "Pages switch instantly. Selection and focus stay visible.",
            ),
        };
        let selector = self.choice(
            "settings-motion",
            self.motion_labels(),
            self.motion_index(),
            w,
            cx,
            |s, i, _, cx| {
                s.choose_motion(i, cx);
            },
        );
        stack()
            .flex_shrink_0()
            .w_full()
            .gap(px(if self.short { 8. } else { 14. }))
            .child(selector.map(reveal_on_focus))
            .child(
                line()
                    .gap_2()
                    .child(text(label, 13., c.muted).flex_1())
                    .child(Kbd::label("← →"))
                    .child(text(self.t("切换动效", "Change motion"), 13., c.muted)),
            )
            .child(self.motion_example(w, cx))
    }

    fn motion_example(&self, w: &mut Window, cx: &mut Cx) -> Div {
        let c = self.c;
        let active = self.preferences.demo;
        let position = gpui_kit::base::transition(
            "settings-demo",
            if active { 1.0_f32 } else { 0. },
            gpui_kit::base::Transition::new(Duration::from_millis(motion::PAGE_MS))
                .ease(motion::ease),
            w,
            cx,
        );
        let width = if self.short { 99. } else { 116. };
        let sample = self.t("示例数据", "Sample data");
        let mut tabs = line()
            .id("preview-tabs")
            .role(Role::TabList)
            .aria_label(sample)
            .w(px(2. * width))
            .h_full()
            .flex_shrink_0()
            .relative()
            .child(
                div()
                    .absolute()
                    .left(px(width * (0.5 + position) - 14.))
                    .bottom_0()
                    .h(px(3.))
                    .w(px(28.))
                    .bg(c.accent)
                    .rounded_full(),
            );
        let mut pages = div()
            .relative()
            .w_full()
            .h(px(if self.short { 74. } else { 110. }))
            .overflow_hidden();
        for (page, label, rows) in [
            (
                Page::Services,
                self.t("服务", "Services"),
                [
                    ("Windows Audio", State::Running),
                    ("Print Spooler", State::Stopped),
                ],
            ),
            (
                Page::Tasks,
                self.t("计划任务", "Tasks"),
                [
                    (self.t("磁盘清理", "Disk cleanup"), State::Ready),
                    (self.t("自动维护", "Maintenance"), State::Running),
                ],
            ),
        ] {
            let tasks = page == Page::Tasks;
            let selected = tasks == active;
            let ink = if selected { c.accent } else { c.muted };
            tabs = tabs.child(
                line()
                    .id(("preview-tab", usize::from(tasks)))
                    .role(Role::Tab)
                    .aria_label(label)
                    .aria_selected(selected)
                    .w(px(width))
                    .h_full()
                    .justify_center()
                    .gap_2()
                    .cursor_pointer()
                    .hover(move |v| v.bg(c.accent.alpha(0.05)))
                    .child(page.page_icon(selected, 15., ink))
                    .child(text(label, 13., ink))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.preferences.demo = tasks;
                        s.focus.focus(w, cx);
                        cx.notify();
                    })),
            );
            if selected {
                // Use exactly the app's entrance animation. Blending two text
                // layers makes both lists illegible half-way through a switch.
                let remaining = if tasks { 1. - position } else { -position };
                let mut page =
                    motion::page_frame(stack().absolute().top_0().size_full().px_4(), remaining);
                for (name, state) in rows {
                    let (status, tint) = self.state(state);
                    page = page.child(
                        line()
                            .flex_1()
                            .gap_2()
                            .child(text(name, 13., c.text))
                            .child(spacer())
                            .child(pill(status, tint)),
                    );
                }
                pages = pages.child(page);
            }
        }
        let switch = self
            .button(
                "toggle-example",
                self.t("切换预览", "Switch preview"),
                None,
                Tone::Neutral,
                cx,
                |s, _, _| s.preferences.demo = !s.preferences.demo,
            )
            .aria_keyshortcuts("Enter")
            .aria_description(if active {
                self.t("当前显示计划任务示例", "Showing sample tasks")
            } else {
                self.t("当前显示服务示例", "Showing sample services")
            })
            .focusable()
            .tab_stop(true)
            .child(Kbd::label("Enter"))
            .map(reveal_on_focus);
        self.panel()
            .flex_shrink_0()
            .overflow_hidden()
            .child(
                line()
                    .h(px(if self.short { 44. } else { 50. }))
                    .gap_3()
                    .pr_2()
                    .bg(c.nav)
                    .border_b_1()
                    .border_color(c.line)
                    .child(tabs)
                    .child(spacer())
                    .child(text(sample, 13., c.muted))
                    .child(switch),
            )
            .child(pages)
    }

    pub(super) fn refresh_pane(&self, w: &mut Window, cx: &mut Cx) -> Div {
        let c = self.c;
        let labels = if self.en() {
            ["Manual", "15 s", "30 s", "1 min", "2 min"]
        } else {
            ["手动", "15 秒", "30 秒", "1 分钟", "2 分钟"]
        };
        let selector = self.choice(
            "settings-refresh",
            labels,
            self.interval_index(),
            w,
            cx,
            |s, i, _, cx| s.choose_interval(i, cx),
        );
        let auto = self.prefs.refresh_seconds != 0;
        let now = Instant::now();
        let period = self.auto_refresh.period;
        let left = period.map_or(0, |p| p.remaining(now));
        let last = timestamp(self.auto_refresh.completed, "%H:%M:%S");
        let result = if self.loading {
            None
        } else if self.auto_refresh.failed {
            Some((
                I::Info,
                c.warn,
                self.t("读取失败，保留原列表", "Read failed. Lists unchanged."),
            ))
        } else if self.preferences.refreshed.is_some() {
            Some((I::CircleCheck, c.good, self.t("已刷新", "Updated")))
        } else {
            None
        };
        let action = self.t("立即刷新", "Refresh now");
        let disabled = self.loading || self.busy;
        let refresh = self
            .button(
                "settings-read",
                if self.loading {
                    self.t("读取中", "Reading…")
                } else {
                    action
                },
                Some(I::RefreshCw),
                Tone::Primary,
                cx,
                |s, _, cx| s.refresh(cx),
            )
            .aria_label(action)
            .aria_keyshortcuts("F5 Enter")
            .focus_visible(move |v| v.border_color(c.text))
            .w(px(if self.en() { 156. } else { 128. }))
            .child(Kbd::label("F5"))
            .when(disabled, |v| v.opacity(0.62).cursor_default())
            .map(|button| read_button(button, disabled));
        let inset = px(if self.short { 14. } else { 18. });
        let actions = line()
            .h(px(if self.short { 60. } else { 74. }))
            .px(inset)
            .gap_3()
            .bg(c.nav)
            .rounded_t(px(design::RADIUS_PANEL - 1.))
            .child(
                stack()
                    .flex_shrink_0()
                    .gap(px(1.))
                    .child(text(
                        self.t("上次成功刷新", "Last successful read"),
                        13.,
                        c.muted,
                    ))
                    .child(
                        strong(last, if self.short { 18. } else { 21. }, c.text)
                            .font_features(design::tabular()),
                    ),
            )
            .child(line().flex_1().justify_end().gap_2().when_some(
                result,
                |row, (glyph, ink, label)| {
                    row.child(icon(glyph, 15., ink))
                        .child(text(label, 13., ink))
                },
            ))
            .child(refresh);
        let schedule = line()
            .h(px(if self.short { 36. } else { 46. }))
            .px(inset)
            .gap_2()
            .child(icon(I::Clock3, 15., c.muted));
        let schedule = if !auto {
            schedule.child(text(
                self.t(
                    "启动应用或完成操作后仍会刷新列表。",
                    "Lists still refresh at startup and after changes.",
                ),
                13.,
                c.muted,
            ))
        } else if let Some(period) = period.filter(|_| left > 0) {
            let when = Local::now()
                + chrono::Duration::from_std(period.due.saturating_duration_since(now))
                    .unwrap_or_default();
            let countdown = if self.en() {
                format!("In {left} s")
            } else {
                format!("还剩 {left} 秒")
            };
            schedule
                .child(text(self.t("下次刷新", "Next refresh"), 13., c.muted))
                .child(
                    strong(when.format("%H:%M:%S").to_string(), 14., c.text)
                        .font_features(design::tabular()),
                )
                .child(spacer())
                .child(strong(countdown, 13., c.accent).font_features(design::tabular()))
        } else {
            let label = if self.loading {
                self.t("读取完成后重新计时", "Timer restarts after this read")
            } else {
                self.t("等待刷新", "Refresh pending")
            };
            schedule.child(text(label, 13., c.muted))
        };
        let progress = period.map_or(0., |p| 1. - left as f32 / p.seconds as f32);
        // Ease only the short step at a second boundary. A new interval
        // starts at zero immediately, with no backwards sweep or idle loop.
        let progress = gpui_kit::base::transition(
            "refresh-progress",
            progress,
            gpui_kit::base::Transition::new(if progress == 0. {
                Duration::ZERO
            } else {
                Duration::from_millis(130)
            })
            .ease(motion::ease),
            w,
            cx,
        );
        let card = self
            .panel()
            .w_full()
            .flex_shrink_0()
            .child(actions)
            .child(
                line().h(px(4.)).w_full().child(
                    div()
                        .w_full()
                        .bg(c.line)
                        .h(px(if auto { 4. } else { 1. }))
                        .child(div().bg(c.accent).h_full().w(relative(progress))),
                ),
            )
            .child(schedule);
        stack()
            .flex_shrink_0()
            .w_full()
            .gap(px(if self.short { 8. } else { 14. }))
            .child(selector.map(reveal_on_focus))
            .child(card)
            .child(self.note(
                I::Activity,
                self.t(
                    "服务资源每 3 秒独立采样，不受列表刷新间隔影响。",
                    "Resource usage is sampled separately every 3 seconds.",
                ),
            ))
            .when(auto, |v| {
                v.child(self.note(
                    I::RefreshCw,
                    self.t(
                        "调整间隔或刷新完成后重新计时。",
                        "The timer restarts when you change the interval or a read finishes.",
                    ),
                ))
            })
    }
}

fn theme_sample(c: Colors, left: bool) -> Div {
    let stroke = |width, color| div().w(relative(width)).h(px(4.)).rounded_full().bg(color);
    let bar = line()
        .h(px(15.))
        .px_2()
        .bg(c.surface)
        .gap_1()
        .when(left, |v| {
            v.child(div().size(px(7.)).rounded(px(2.)).bg(c.primary))
                .child(stroke(0.48, c.subtle))
        })
        .when(!left, |v| {
            v.justify_end()
                .children((0..3).map(|_| div().size(px(4.)).rounded_full().bg(c.subtle)))
        });
    stack().flex_1().bg(c.bg).child(bar).child(
        stack()
            .flex_1()
            .justify_center()
            .gap(px(6.))
            .px_2()
            .child(stroke(
                if left { 0.7 } else { 0.5 },
                if left { c.accent } else { c.good },
            ))
            .child(stroke(0.83, c.subtle.alpha(0.64)))
            .child(stroke(0.55, c.subtle.alpha(0.45))),
    )
}
