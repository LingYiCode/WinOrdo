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
            self.t("强调色", "Accent color"),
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
        stack()
            .flex_shrink_0()
            .w_full()
            .gap(px(spacing))
            .child(
                stack()
                    .gap_2()
                    .child(strong(self.t("应用主题", "App theme"), 14., c.text))
                    .child(themes),
            )
            .child(self.divider())
            .child(self.accents(w, cx))
            .child(self.divider())
            .child(
                line()
                    .w_full()
                    .gap_2()
                    .child(strong(self.t("界面语言", "Language"), 14., c.text))
                    .child(spacer())
                    .child(div().w(px(258.)).child(language.map(reveal_on_focus))),
            )
            .child(self.divider())
            .child(
                line()
                    .gap_2()
                    .child(
                        stack()
                            .flex_1()
                            .child(strong(
                                self.t("列表字号", "List text size"),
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
            )
            .child(self.divider())
            .child(
                line()
                    .gap_2()
                    .child(
                        stack()
                            .gap_1()
                            .flex_1()
                            .child(strong(self.t("紧凑列表", "Compact rows"), 14., c.text))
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
            )
    }

    pub(super) fn motion_pane(&self, w: &mut Window, cx: &mut Cx) -> Div {
        let c = self.c;
        let label = match self.ui.reduced_motion {
            None => self.t(
                "跟随 Windows 的“动画效果”。切回 WinOrdo 时会重新检查。",
                "Checks Windows animation effects when you return to WinOrdo.",
            ),
            Some(false) => self.t(
                "鼠标点击切页时平滑过渡，键盘切页时立即显示。",
                "Mouse clicks animate page changes. Keyboard navigation is instant.",
            ),
            Some(true) => self.t(
                "鼠标和键盘都能即时切页，保留选中状态和焦点提示。",
                "Pages switch instantly. Selection and focus indicators stay visible.",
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
        let switch = self.t("切换预览", "Switch preview");
        let preview = stack()
            .flex_shrink_0()
            .w_full()
            .rounded(px(11.))
            .bg(c.nav)
            .gap(px(if self.short { 9. } else { 17. }))
            .p(px(if self.short { 12. } else { 19. }))
            .child(
                line()
                    .gap_2()
                    .child(icon(I::PanelsTopLeft, 17., c.accent))
                    .child(strong(self.t("切页预览", "Page preview"), 14., c.text))
                    .child(text(self.t("示例数据", "Sample data"), 12., c.muted))
                    .child(spacer())
                    .child(
                        self.button(
                            "toggle-example",
                            switch,
                            Some(I::ArrowRightLeft),
                            Tone::Neutral,
                            cx,
                            |s, _, _| s.preferences.demo = !s.preferences.demo,
                        )
                        .role(Role::Button)
                        .aria_label(switch)
                        .focusable()
                        .tab_stop(true)
                        .focus_visible(move |v| v.border_color(c.accent))
                        .map(reveal_on_focus),
                    ),
            )
            .child(self.motion_example(w, cx));
        stack()
            .flex_shrink_0()
            .w_full()
            .gap(px(if self.short { 12. } else { 19. }))
            .child(
                stack()
                    .gap_2()
                    .child(selector.map(reveal_on_focus))
                    .child(text(label, 13., c.muted)),
            )
            .child(preview)
            .child(self.note(
                I::Keyboard,
                self.t(
                    "按 ← → 切换动效，按 Enter 预览切页。",
                    "Use ← → to change motion and Enter to preview.",
                ),
            ))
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
        let mut tabs = line()
            .w_full()
            .h(px(if self.short { 36. } else { 44. }))
            .relative()
            .border_b_1()
            .border_color(c.line)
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
        self.panel()
            .flex_shrink_0()
            .overflow_hidden()
            .child(tabs)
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
        let explanation = if auto {
            self.t(
                "调整间隔后立即计时，每次读取完成后开始下一轮。",
                "The timer restarts when you change the interval or a read finishes.",
            )
        } else {
            self.t(
                "已关闭定时刷新。按 F5 可随时更新服务和任务列表。",
                "No scheduled reads. Press F5 to update the service and task lists.",
            )
        };
        let now = Instant::now();
        let period = self.auto_refresh.period;
        let left = period.map_or(0, |p| p.remaining(now));
        let last = timestamp(self.auto_refresh.completed, "%H:%M:%S");
        let next = if !auto {
            self.t("未安排", "Not scheduled").to_owned()
        } else if self.loading {
            self.t("读取完成后", "After this read").to_owned()
        } else if let Some(period) = period {
            if left == 0 {
                self.t("等待刷新", "Pending").to_owned()
            } else {
                let when = Local::now()
                    + chrono::Duration::from_std(period.due.saturating_duration_since(now))
                        .unwrap_or_default();
                when.format("%H:%M:%S").to_string()
            }
        } else {
            "—".to_owned()
        };
        let column = |title: &'static str, value: String, ink| {
            stack()
                .flex_1()
                .gap(px(4.))
                .child(text(title, 13., c.muted))
                .child(strong(value, if self.short { 18. } else { 21. }, ink))
        };
        let failed = self.auto_refresh.failed && !self.loading;
        let recent = !self.loading && self.preferences.refreshed.is_some();
        let (glyph, ink) = if failed {
            (I::Info, c.warn)
        } else if recent {
            (I::CircleCheck, c.good)
        } else if self.loading {
            (I::RefreshCw, c.accent)
        } else {
            (I::Clock3, c.muted)
        };
        let status = if self.loading {
            self.t("正在读取服务和计划任务…", "Reading services and tasks…")
                .to_owned()
        } else if failed {
            self.t(
                "上次读取失败，保留原列表。",
                "Read failed. Previous lists retained.",
            )
            .to_owned()
        } else if auto {
            let prefix = if recent {
                self.t("已刷新 · ", "Updated · ")
            } else {
                ""
            };
            if self.en() {
                format!("{prefix}Refresh in {left} s")
            } else {
                format!("{prefix}还剩 {left} 秒")
            }
        } else if recent {
            self.t("列表已更新", "Lists updated").to_owned()
        } else {
            self.t("按需刷新", "Refresh on demand").to_owned()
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
            .role(Role::Button)
            .aria_label(action)
            .focusable()
            .tab_stop(!disabled)
            .focus_visible(move |v| v.border_color(c.text))
            .w(px(if self.en() { 135. } else { 112. }))
            .when(disabled, |v| v.opacity(0.62).cursor_default())
            .map(reveal_on_focus);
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
        let card = stack()
            .w_full()
            .flex_shrink_0()
            .bg(c.nav)
            .rounded(px(11.))
            .p(px(if self.short { 15. } else { 21. }))
            .gap(px(if self.short { 14. } else { 20. }))
            .child(
                line()
                    .w_full()
                    .gap_4()
                    .child(column(
                        self.t("上次成功刷新", "Last successful read"),
                        last,
                        c.text,
                    ))
                    .child(div().w(px(1.)).h(px(38.)).bg(c.line))
                    .child(column(
                        self.t("下次刷新", "Next refresh"),
                        next,
                        if auto { c.accent } else { c.muted },
                    )),
            )
            .child(
                line().h(px(4.)).w_full().child(
                    div()
                        .w_full()
                        .rounded_full()
                        .bg(c.line)
                        .h(px(if auto { 4. } else { 1. }))
                        .child(
                            div()
                                .rounded_full()
                                .bg(c.accent)
                                .h_full()
                                .w(relative(progress)),
                        ),
                ),
            )
            .child(
                line()
                    .gap_2()
                    .child(icon(glyph, 16., ink))
                    .child(text(
                        status,
                        13.,
                        if recent || failed { ink } else { c.text },
                    ))
                    .child(spacer())
                    .child(Kbd::label("F5"))
                    .child(refresh),
            );
        stack()
            .flex_shrink_0()
            .w_full()
            .gap(px(if self.short { 13. } else { 20. }))
            .child(
                stack()
                    .gap_2()
                    .child(strong(
                        self.t("列表刷新间隔", "Refresh interval"),
                        14.,
                        c.text,
                    ))
                    .child(selector.map(reveal_on_focus))
                    .child(text(explanation, 13., c.muted)),
            )
            .child(card)
            .child(self.note(
                I::Activity,
                self.t(
                    "服务资源每 3 秒独立采样，不受列表刷新间隔影响。",
                    "Resource usage is sampled separately every 3 seconds.",
                ),
            ))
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
