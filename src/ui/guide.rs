use super::*;
use gpui::{Hsla, PathBuilder, canvas, linear_color_stop, linear_gradient, point, relative, rgb};
use gpui_kit::component::{kbd::Kbd, switch::Switch};
use std::time::Instant;
mod goal;
mod transition;
use goal::Goal;
use transition::Frame;
pub(super) use transition::Tour;

const STEPS: [Guide; 3] = [Guide::Welcome, Guide::Explore, Guide::Safety];

impl Shell {
    pub(super) fn start_guide(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.dialog.is_some() || self.busy || self.quick.is_some() {
            return;
        }
        self.focus.focus(w, cx);
        self.guide = Some(Tour::new());
        cx.notify();
    }

    pub(super) fn advance_guide(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(tour) = self.guide.as_mut() else {
            return;
        };
        if tour.advance(Instant::now(), cx.reduce_motion()) {
            w.request_animation_frame();
        } else if tour.closing() {
            let launch = tour.destination;
            self.guide = None;
            if let Some(goal) = launch {
                self.investigate(goal.issue(), w, cx);
            }
        }
    }

    fn close_guide(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(tour) = self.guide.as_mut() else {
            return;
        };
        tour.close();
        if !self.ui.guide_completed {
            self.change_interface(cx, |ui| ui.guide_completed = true);
        }
        self.dialog_focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn guide_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) {
        let Some(tour) = self.guide.as_mut() else {
            return;
        };
        if tour.closing() {
            if key == "f1" {
                self.start_guide(w, cx);
            }
            return;
        }
        let step = tour.step;
        if matches!(key, "left" | "right" | "enter") {
            // A Switch that just received focus may disappear on the next page.
            // Return focus to this stable owner before its children are replaced.
            self.dialog_focus.focus(w, cx);
        }
        match key {
            "escape" => self.close_guide(w, cx),
            "1" | "2" | "3" if step == Guide::Explore => {
                let n = usize::from(key.as_bytes()[0] - b'1');
                self.dialog_focus.focus(w, cx);
                tour.choose(Goal::ALL[n]);
            }
            "left" => tour.go(step.previous()),
            "enter" | "right" => {
                if let Some(next) = step.next() {
                    tour.go(next);
                } else {
                    tour.finish();
                    self.close_guide(w, cx);
                }
            }
            _ => {}
        }
    }

    pub(super) fn dense_switch(&self, cx: &Cx) -> Switch {
        Switch::new("dense")
            .checked(self.ui.dense_rows)
            .color(self.c.primary)
            .accessibility_label(self.t("紧凑列表", "Compact rows"))
            .on_change(cx.listener(|s, enabled: &bool, _, cx| {
                s.change_interface(cx, |ui| ui.dense_rows = *enabled);
            }))
    }

    pub(super) fn motion_options(&self, cx: &Cx) -> Div {
        let active = self.motion_index();
        let label = if active == 0 && cx.reduce_motion() {
            self.t("页面动效 · 已减少", "Motion · Reduced")
        } else {
            self.t("页面动效", "Motion")
        };
        line()
            .gap_2()
            .child(text(label, 13., self.c.text))
            .child(spacer())
            .child(
                self.segments(
                    "motion-choice",
                    self.motion_labels(),
                    active,
                    cx,
                    |s, i, _, cx| {
                        if s.choose_motion(i, cx)
                            && !cx.reduce_motion()
                            && let Some(tour) = s.guide.as_mut()
                        {
                            tour.preview();
                        }
                    },
                )
                .map(reveal_on_focus),
            )
    }

    fn languages(&self, ready: bool, cx: &Cx) -> Div {
        let mut row = line().gap_2();
        for (index, (language, label)) in [(Language::Zh, "简体中文"), (Language::En, "English")]
            .into_iter()
            .enumerate()
        {
            let selected = self.prefs.language == language;
            row = row.child(
                self.button(
                    ("locale", index),
                    label,
                    selected.then_some(I::Check),
                    if selected {
                        Tone::Selected
                    } else {
                        Tone::Neutral
                    },
                    cx,
                    move |s, w, cx| {
                        s.choose_language(language, w, cx);
                    },
                )
                .aria_toggled(selected.into())
                .focusable()
                .tab_stop(ready)
                .flex_1()
                .map(reveal_on_focus),
            );
        }
        row
    }

    fn themes(&self, ready: bool, cx: &Cx) -> Div {
        let mut row = line().gap_2();
        for (i, (mode, label, img)) in [
            (Theme::System, self.t("跟随系统", "System"), I::Monitor),
            (Theme::Light, self.t("浅色", "Light"), I::Sun),
            (Theme::Dark, self.t("深色", "Dark"), I::Moon),
        ]
        .into_iter()
        .enumerate()
        {
            row = row.child(
                self.button(
                    ("mode", i),
                    label,
                    Some(img),
                    if mode == self.prefs.theme {
                        Tone::Selected
                    } else {
                        Tone::Neutral
                    },
                    cx,
                    move |s, w, cx| {
                        s.choose_theme(mode, w, cx);
                    },
                )
                .aria_toggled((mode == self.prefs.theme).into())
                .focusable()
                .tab_stop(ready)
                .flex_1()
                .map(reveal_on_focus),
            );
        }
        row
    }

    fn welcome_body(&self, step: Guide, tour: &Tour, cx: &Cx) -> Div {
        let c = self.c;
        let ready = tour.body_ready() && step == tour.step;
        let (title, copy) = match step {
            Guide::Welcome => (
                self.t("欢迎使用 WinOrdo", "Welcome to WinOrdo"),
                self.t(
                    "随时把桌面应用图标拖进窗口，就能查看它的后台服务。",
                    "Drop a desktop shortcut here to see the app’s services.",
                ),
            ),
            Guide::Explore => (
                self.t("先解决哪个问题？", "Where would you like to start?"),
                self.t(
                    "可选一项，完成引导后直接打开。再次点击可取消。",
                    "Choose a starting point, or skip. Click again to deselect.",
                ),
            ),
            Guide::Safety => (
                self.t("预览后再决定", "Review before applying"),
                self.t(
                    "系统优化仅提供建议。更改服务或任务前，需要你确认。",
                    "Changes to services and tasks need your confirmation.",
                ),
            ),
        };
        let mut body = stack()
            .w_full()
            .gap(px(10.))
            .child(strong(title, 23., c.text))
            .child(text(copy, 14., c.muted));
        match step {
            Guide::Welcome => {
                body = body
                    .child(strong("界面语言  /  Language", 13., c.text).mt_2())
                    .child(self.languages(ready, cx))
                    .child(strong(self.t("外观", "Appearance"), 13., c.text).mt_2())
                    .child(self.themes(ready, cx))
                    .child(self.motion_options(cx).mt_2());
            }
            Guide::Explore => {
                body = body.child(self.goal_cards(ready, cx)).child(
                    line()
                        .h(px(25.))
                        .child(text(self.t("紧凑列表", "Compact rows"), 13., c.text))
                        .child(spacer())
                        .child(self.dense_switch(cx).tab_stop(ready)),
                );
            }
            Guide::Safety => {
                let mut rows = [
                    (
                        I::Waypoints,
                        c.accent,
                        self.t("核对影响范围", "Check dependencies"),
                        self.t(
                            "停止服务前，先查看哪些服务依赖它。",
                            "See what depends on a service before stopping it.",
                        ),
                    ),
                    (
                        I::ShieldCheck,
                        c.good,
                        self.t("明确确认后才执行", "Confirm each change"),
                        self.t(
                            "核对目标、命令和账户，按 Esc 可退出预览。",
                            "Review the target, command and account. Esc cancels.",
                        ),
                    ),
                    (
                        I::Archive,
                        c.violet,
                        self.t("在配置快照中回看", "Check your snapshots"),
                        self.t(
                            "修改前自动备份配置。已执行的程序无法撤回。",
                            "Backups restore configuration. They cannot undo a run.",
                        ),
                    ),
                ];
                if let Some(goal) = tour.choice {
                    rows[0] = goal.next_step(self);
                }
                for (icon_name, color, label, note) in rows {
                    body = body.child(
                        line()
                            .gap_3()
                            .mt_1()
                            .items_start()
                            .child(
                                line()
                                    .size(px(33.))
                                    .flex_shrink_0()
                                    .justify_center()
                                    .rounded(px(10.))
                                    .bg(color.alpha(0.1))
                                    .child(icon(icon_name, 18., color)),
                            )
                            .child(
                                stack()
                                    .gap(px(2.))
                                    .flex_1()
                                    .child(strong(label, 14., c.text))
                                    .child(text(note, 12., c.muted)),
                            ),
                    );
                }
                body = body.child(
                    line()
                        .gap_2()
                        .child(
                            text(
                                self.t(
                                    "自动检查更新（仅查询 GitHub 版本号）",
                                    "Check GitHub for updates automatically",
                                ),
                                13.,
                                c.text,
                            )
                            .flex_1(),
                        )
                        .child(self.update_switch("guide-update-check", cx).tab_stop(ready)),
                );
            }
        }
        body
    }

    fn guide_art(&self, frame: Frame) -> Div {
        let weights = frame.weights;
        let pos = frame.position();
        let blend = |palette: [u32; 3]| {
            let [blue, violet, teal] = palette.map(|v| Hsla::from(rgb(v)));
            let t = weights[1] / (weights[0] + weights[1]).max(f32::EPSILON);
            blue.blend(violet.alpha(t)).blend(teal.alpha(weights[2]))
        };
        let background = linear_gradient(
            125. + 12. * pos,
            linear_color_stop(blend([0x153db0, 0x3126a1, 0x065c77]), 0.),
            linear_color_stop(blend([0x149ff2, 0x7a67ef, 0x13bfa6]), 1.),
        );
        let choice = self.guide.as_ref().and_then(|t| t.choice);
        let marks = [
            None,
            Some(choice.map_or(I::Search, Goal::icon)),
            Some(I::ShieldCheck),
        ];
        let satellites = [
            [Page::Services, Page::Calendar, Page::Timeline],
            [Page::Tasks, Page::Graph, Page::Home],
            [Page::History, Page::Services, Page::Optimizer],
        ];
        // Each settled step lands on a major division of the dial.
        let phase = frame.sweep + pos;
        let angle = std::f32::consts::FRAC_PI_6 * (phase - 1.);
        let pulse = (std::f32::consts::PI * phase).sin().abs();
        let ink: Hsla = gpui::white();
        let clock = canvas(
            |_, _, _| (),
            move |b, _, w, _| {
                let center = b.center();
                for i in 0..60 {
                    let phi = angle + std::f32::consts::TAU * i as f32 / 60.;
                    let pos =
                        |r: f32| point(center.x + px(r * phi.sin()), center.y - px(r * phi.cos()));
                    let strong = i % 5 == 0;
                    let mut tick = PathBuilder::stroke(px(if strong { 2. } else { 1. }));
                    tick.move_to(pos(if strong { 67. } else { 71. }));
                    tick.line_to(pos(75.));
                    if let Ok(path) = tick.build() {
                        w.paint_path(path, ink.alpha(if strong { 0.84 } else { 0.44 }));
                    }
                }
            },
        )
        .size_full();
        let mut art = stack()
            .relative()
            .w(px(244.))
            .flex_shrink_0()
            .rounded_l(px(18.))
            .bg(background)
            .overflow_hidden()
            .justify_center()
            .items_center();
        for base in [52., 87., 125., 165., 210.] {
            let radius = base * (1. + 0.045 * pulse - 0.13 * (1. - frame.visibility));
            art = art.child(
                div()
                    .absolute()
                    .size(px(2. * radius))
                    .rounded_full()
                    .border_1()
                    .border_color(ink.alpha(if base == 52. { 0.35 } else { 0.16 }))
                    .when(radius < 100., |el| el.bg(ink.alpha(0.06))),
            );
        }
        let mut center = line()
            .relative()
            .size(px(92. - 5. * pulse))
            .rounded_full()
            .justify_center()
            .bg(ink.alpha(0.13 + 0.08 * pulse));
        for (i, mark) in marks.into_iter().enumerate() {
            let weight = weights[i];
            if weight > 0. {
                let artwork = match mark {
                    None => navigation::brand_icon(42. + 31. * weight).into_any_element(),
                    Some(icon_id) => icon(icon_id, 30. + 19. * weight, ink).into_any_element(),
                };
                center = center.child(
                    div().absolute().opacity(weight).child(
                        div()
                            .relative()
                            .left(px((i as f32 - pos) * 51.))
                            .child(artwork),
                    ),
                );
            }
        }
        art = art
            .child(div().absolute().size(px(180.)).child(clock))
            .child(center);
        for (x, y, r) in [
            (35., 42., 3.),
            (114., 91., 2.),
            (211., 65., 2.),
            (61., 305., 2.),
            (180., 345., 4.),
            (30., 237., 2.),
            (226., 173., 2.),
        ] {
            art = art.child(
                div()
                    .absolute()
                    .top(px(y))
                    .left(px(x))
                    .size(px(2. * r))
                    .bg(ink.alpha(0.50))
                    .rounded_full(),
            );
        }
        // Keep these orbits finite. An idle welcome screen requests no frames.
        for (index, (x, y)) in [(32., 0.19), (181., 0.29), (60., 0.70)]
            .into_iter()
            .enumerate()
        {
            let sign = if index == 1 { -1. } else { 1. };
            let travel = sign * (phase * std::f32::consts::TAU).sin();
            let mut tile = line()
                .absolute()
                .left(px(x + 7. * travel + 6. * sign * (pos - 1.)))
                .top(relative(y + sign * (0.032 * pulse + 0.008 * pos)))
                .size(px(40.))
                .justify_center()
                .rounded(px(12.))
                .shadow_md()
                .bg(ink);
            for (i, weight) in weights.into_iter().enumerate() {
                if weight > 0. {
                    tile = tile.child(
                        div().absolute().opacity(weight).child(
                            satellites[i][index]
                                .page_icon(true, 11. + 11. * weight, rgb(0x235cca).into())
                                .relative()
                                .top(px(17. * (i as f32 - pos))),
                        ),
                    );
                }
            }
            art = art.child(tile);
        }
        art.child(
            line()
                .absolute()
                .bottom(px(27.))
                .gap(px(7.))
                .child(icon(I::Monitor, 14., ink.alpha(0.85)))
                .child(text(
                    self.t("本机运行  ·  离线可用", "Local  ·  Offline"),
                    12.,
                    ink.alpha(0.95),
                )),
        )
    }

    fn guide_pages(&self, tour: &Tour, cx: &Cx) -> Div {
        let frame = tour.frame;
        // Borrow space from the panel inset for the scrollbar. Keep the
        // content aligned with the fixed header and footer.
        let gutter = px(16.);
        let mut pages = stack().relative().flex_1().mr(-gutter).overflow_hidden();
        for (i, step) in STEPS.into_iter().enumerate() {
            let weight = frame.weights[i];
            if weight == 0. {
                continue;
            }
            // The scrollbar installs a wrapper. Position the whole wrapper
            // on the horizontal track so page heights never split in two.
            pages = pages.child(
                stack()
                    .absolute()
                    .top_0()
                    .left(relative(1.07 * (i as f32 - frame.position())))
                    .size_full()
                    .opacity(0.26 + 0.74 * weight)
                    .child(
                        stack()
                            .size_full()
                            .pr(gutter)
                            .overflow_y_scrollbar()
                            .id(("tour-body", i))
                            .child(self.welcome_body(step, tour, cx).flex_shrink_0()),
                    ),
            );
        }
        // The fixed Back / Next controls remain live throughout the slide.
        // Never let clicks fall through to the outgoing page's controls.
        if !tour.body_ready() {
            pages = pages.child(div().absolute().inset_0().occlude());
        }
        pages
    }

    pub(super) fn guide_overlay(&self, tour: &Tour, cx: &Cx) -> Div {
        let step = tour.step;
        let frame = tour.frame;
        let c = self.c;
        let first = step == Guide::Welcome;
        let last = step == Guide::Safety;
        let visible = tour.controls_visible();
        let mut progress = line()
            .id("guide-progress")
            .role(gpui::Role::TabList)
            .gap(px(2.));
        for (i, target) in STEPS.into_iter().enumerate() {
            let completed: f32 = frame.weights[i..].iter().sum();
            progress = progress.child(
                line()
                    .id(("guide-goto", i))
                    .role(gpui::Role::Tab)
                    .aria_label(match target {
                        Guide::Welcome => self.t("欢迎", "Welcome"),
                        Guide::Explore => self.t("选择目标", "Choose a goal"),
                        Guide::Safety => self.t("安全提示", "Safety"),
                    })
                    .aria_selected(target == step)
                    .focusable()
                    .tab_stop(visible && target == step)
                    .h(px(24.))
                    .px(px(2.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .focus_visible(|v| v.border_color(c.accent))
                    .cursor_pointer()
                    .rounded_md()
                    .hover(move |e| e.bg(c.hover))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if let Some(t) = &mut s.guide {
                            t.go(target);
                        }
                        s.dialog_focus.focus(w, cx);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .h(px(4.))
                            .w(px(10. + frame.weights[i] * 15.))
                            .rounded_full()
                            .bg(c.line.blend(c.accent.alpha(completed))),
                    ),
            );
        }
        let head = line()
            .h(px(design::CONTROL_HEIGHT))
            .flex_shrink_0()
            .gap_3()
            .child(progress)
            .child(text(format!("{} / 3", step as usize + 1), 12., c.muted))
            .child(line().id("guide-notice").flex_1().gap_1().when_some(
                self.notice.as_deref(),
                |v, message| {
                    let summary = notice_summary(message).to_owned();
                    v.role(gpui::Role::Alert)
                        .aria_label(summary.clone())
                        .child(icon(I::CircleAlert, 15., c.warn))
                        .child(text(summary, design::CAPTION, c.warn).min_w_0().truncate())
                },
            ))
            .child(
                self.button(
                    "skip-tour",
                    if self.ui.guide_completed {
                        self.t("关闭", "Close")
                    } else {
                        self.t("跳过", "Skip")
                    },
                    None,
                    Tone::Quiet,
                    cx,
                    |s, w, cx| s.close_guide(w, cx),
                )
                .focusable()
                .tab_stop(visible)
                .aria_keyshortcuts("Esc"),
            );
        let mut actions = line().h(px(38.)).flex_shrink_0();
        if !first {
            actions = actions.child(
                self.button(
                    "guide-prev",
                    self.t("上一步", "Back"),
                    Some(I::ArrowLeft),
                    Tone::Quiet,
                    cx,
                    |s, w, cx| s.guide_key("left", w, cx),
                )
                .focusable()
                .tab_stop(visible),
            );
        } else {
            actions = actions.child(text(
                self.t("随时按 F1 重看", "Press F1 to replay"),
                12.,
                c.subtle,
            ));
        }
        actions = actions.child(spacer()).child(
            self.button(
                "guide-next",
                if last {
                    tour.choice.map_or_else(
                        || self.t("开始使用", "Get started"),
                        |goal| goal.caption(self),
                    )
                } else {
                    self.t("下一步", "Next")
                },
                Some(if last && tour.choice.is_none() {
                    I::Check
                } else {
                    I::ArrowRight
                }),
                Tone::Primary,
                cx,
                |s, w, cx| s.guide_key("right", w, cx),
            )
            .focusable()
            .tab_stop(visible)
            .focus_visible(|v| v.border_color(c.text))
            .h(px(37.))
            .px(px(20.)),
        );
        let controls = stack()
            .id("tour-controls")
            .flex_1()
            .px(px(28.))
            .py(px(20.))
            .gap(px(15.))
            .child(head)
            .child(self.guide_pages(tour, cx))
            .child(actions);
        let panel = line()
            .relative()
            .top(px(22. * (1. - frame.visibility)))
            .opacity(frame.visibility)
            .items_stretch()
            .w(px(714.))
            .max_w(relative(0.95))
            .h(px(if self.en() { 442. } else { 424. }))
            .max_h(relative(0.96))
            .rounded(px(18.))
            .shadow_xl()
            .overflow_hidden()
            .bg(c.surface)
            .child(self.guide_art(frame))
            .child(controls);
        stack()
            .absolute()
            .top(px(design::TITLE_BAR_HEIGHT))
            .bottom_0()
            .left_0()
            .right_0()
            .occlude()
            .bg(rgb(0x0a1735).alpha(0.27 * frame.visibility))
            .items_center()
            .justify_center()
            .pb(px(if self.short { 8. } else { 48. }))
            .child(panel)
            .when(tour.closing(), |v| {
                v.child(div().absolute().inset_0().occlude())
            })
    }
}
