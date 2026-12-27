use super::*;
use gpui::{Hsla, PathBuilder, Stateful, canvas, point};
use gpui_kit::component::tooltip::Tooltip;
use winordo::{analysis::Issue, usage::Measure};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Metric {
    Activity,
    Failures,
    Cpu,
    Memory,
}

impl Metric {
    const ALL: [Self; 4] = [Self::Activity, Self::Failures, Self::Cpu, Self::Memory];

    pub(super) fn is_event(self) -> bool {
        matches!(self, Self::Activity | Self::Failures)
    }

    // Prefer the latest hour when several columns have the same peak.
    fn peak_hour(self, hours: &[analysis::ActivityHour]) -> Option<analysis::ActivityHour> {
        if !self.is_event() {
            return None;
        }
        hours
            .iter()
            .copied()
            .filter(|hour| self.events(*hour) > 0)
            .max_by_key(|hour| (self.events(*hour), hour.start))
    }

    fn events(self, hour: analysis::ActivityHour) -> usize {
        if self == Self::Failures {
            hour.failed
        } else {
            hour.total
        }
    }
}

// Two identical integer intervals prevent meaningless half-event labels.
fn event_ceiling(peak: f32) -> f32 {
    (peak * 0.5).ceil().max(1.) * 2.
}

fn rate_label(rate: f32) -> String {
    if rate > 0. && rate < 1. {
        "<1%".into()
    } else if rate > 99. && rate < 100. {
        ">99%".into()
    } else {
        format!("{rate:.0}%")
    }
}

// Keep all four totals and the time axis above the fold. Take space from
// the three-line tiles first, then from the chart only on the shortest screens.
fn dashboard_compression(height: f32) -> (f32, f32) {
    let spacing = design::page_spacing(true, true);
    let bars = design::TITLE_BAR_HEIGHT + design::NAV_HEIGHT + design::FOOTER_HEIGHT;
    let header = spacing.top + design::CONTROL_HEIGHT + spacing.gap;
    let available = height - bars - header - design::PAGE_PADDING_BOTTOM - 2.; // Pixel rounding.
    // Tiles and gap shrink from 91 + 8 to 66 + 6. The chart keeps at least 103 px.
    let deficit = 91. + 8. + 127. - available;
    (
        (deficit / 27.).clamp(0., 1.),
        ((deficit - 27.) / 24.).clamp(0., 1.),
    )
}

struct Tile {
    title: &'static str,
    count: usize,
    note: String,
    icon: I,
    color: Hsla,
    page: Page,
}

impl Shell {
    fn tiles(&self) -> [Tile; 4] {
        let st = &self.index.stats;
        let mut service_issues = 0;
        let mut task_issues = 0;
        for finding in &self.index.findings {
            if !matches!(finding.issue, Issue::ThirdPartyAuto) {
                match finding.target {
                    Target::Service(_) => service_issues += 1,
                    Target::Task(_) => task_issues += 1,
                }
            }
        }
        let known = st.succeeded + st.failed;
        let n = self.data.services.len();
        [
            Tile {
                title: self.t("运行服务", "Running services"),
                count: st.running,
                icon: I::Boxes,
                color: self.c.accent,
                page: Page::Services,
                note: if self.en() && self.compact {
                    format!("{n} total · {} disabled", st.disabled)
                } else if self.en() {
                    format!(
                        "{n} total · {} stopped · {} disabled",
                        st.stopped, st.disabled
                    )
                } else {
                    format!("共 {n} · 停止 {} · 禁用 {}", st.stopped, st.disabled)
                },
            },
            Tile {
                title: self.t("计划任务", "Scheduled tasks"),
                count: self.data.tasks.len(),
                icon: I::CalendarClock,
                color: self.c.good,
                page: Page::Tasks,
                note: if known == 0 {
                    self.t("暂无执行结果", "No known results").into()
                } else if self.en() {
                    format!("{} of {known} succeeded", st.succeeded)
                } else {
                    format!("上次成功 {} / {known}", st.succeeded)
                },
            },
            Tile {
                title: self.t("任务失败", "Failed tasks"),
                count: st.failed,
                icon: I::CircleAlert,
                color: if st.failed > 0 {
                    self.c.bad
                } else {
                    self.c.muted
                },
                page: Page::Tasks,
                note: if self.en() {
                    format!("{known} known results")
                } else {
                    format!("共 {known} 项有执行结果")
                },
            },
            Tile {
                title: self.t("待排查项", "Review items"),
                count: service_issues + task_issues,
                icon: I::ShieldCheck,
                color: self.c.violet,
                page: Page::Optimizer,
                note: if self.en() {
                    format!("Services {service_issues}  ·  Tasks {task_issues}")
                } else {
                    format!("服务 {service_issues} 项  ·  任务 {task_issues} 项")
                },
            },
        ]
    }

    fn tile(
        &self,
        i: usize,
        tile: Tile,
        compression: f32,
        window: &mut Window,
        cx: &mut Cx,
    ) -> Stateful<Div> {
        let c = self.c;
        let total = if self.data.collected_at == 0 {
            "—".into()
        } else {
            tile.count.to_string()
        };
        let stats = &self.index.stats;
        let known = stats.succeeded + stats.failed;
        let scale = match i {
            0 if !self.data.services.is_empty() => {
                Some(100. * stats.running as f32 / self.data.services.len() as f32)
            }
            1 => stats.success_rate(),
            2 if known > 0 => Some(100. * stats.failed as f32 / known as f32),
            _ => None,
        };
        let explanation = match i {
            0 => self.t(
                "运行中的服务占全部服务的比例",
                "Running share of all services",
            ),
            1 => self.t(
                "有明确结果的任务中上次成功的比例",
                "Success among known last results",
            ),
            2 => self.t(
                "有明确结果的任务中上次失败的比例",
                "Failure among known last results",
            ),
            _ => self.t("查看待排查项", "View review items"),
        };
        let mut hint = if let Some(value) = scale {
            format!("{explanation}   {value:.1}%")
        } else {
            tile.page.label(self.en()).into()
        };
        if i == 0 && self.en() && self.compact {
            hint.push_str(&format!(" · {} stopped", stats.stopped));
        }
        let hover = motion::hover(
            ("tile-hover", i),
            self.motion.hot_tile == Some(i),
            window,
            cx,
        );
        let ink = if tile.count > 0 && i == 2 {
            c.bad
        } else {
            c.text
        };
        let (stat, padding) = if self.short {
            (26. - 6. * compression, 4. - 2. * compression)
        } else {
            (design::STAT, 9.)
        };
        stack()
            .id(("stat", i))
            .role(gpui::Role::Button)
            .aria_label(format!(
                "{} · {} · {} · {}",
                tile.title, total, tile.note, hint
            ))
            .focusable()
            .tab_stop(true)
            .rounded(px(design::RADIUS_CONTROL))
            .border_1()
            .border_color(gpui::transparent_black())
            .focus_visible(move |v| v.border_color(c.accent))
            .flex_1()
            .px(px(if self.compact { 10. } else { 15. }))
            .py(px(padding))
            .gap(px(if self.short { 0. } else { 2. }))
            .bg(c.surface.blend(c.hover.alpha(hover)))
            .cursor_pointer()
            .on_hover(cx.listener(move |s, on: &bool, _, cx| {
                if *on {
                    s.motion.hot_tile = Some(i);
                } else if s.motion.hot_tile == Some(i) {
                    s.motion.hot_tile = None;
                }
                cx.notify();
            }))
            .active(|s| s.opacity(0.86))
            .child(
                line()
                    .gap(px(7.))
                    .child(icon(tile.icon, 16., tile.color))
                    .child(
                        strong(tile.title, 13., c.text)
                            .line_height(px(13. + design::LEADING - 4. * compression))
                            .flex_1()
                            .truncate(),
                    )
                    .child(icon(
                        I::ArrowUpRight,
                        14.,
                        c.subtle.blend(c.accent.alpha(hover)),
                    )),
            )
            .child(
                line()
                    .gap_2()
                    .child(
                        strong(total, stat, ink)
                            .line_height(px(stat + design::LEADING - 5. * compression))
                            .font_features(design::tabular())
                            .truncate(),
                    )
                    .when_some(scale, |row, value| {
                        row.child(
                            strong(rate_label(value), 13., tile.color)
                                .font_features(design::tabular())
                                .whitespace_nowrap(),
                        )
                    }),
            )
            .child(
                text(tile.note, design::CAPTION, c.muted)
                    .line_height(px(design::CAPTION + design::LEADING - 3. * compression))
                    .font_features(design::tabular())
                    .truncate(),
            )
            .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
            .on_click(cx.listener(move |s, _, w, cx| {
                s.navigate(tile.page, w, cx);
                match i {
                    0 => s.filter.state = 1,
                    2 => s.filter.outcome = 1,
                    3 => s.filter.state = 1,
                    _ => {}
                }
                s.rebuild(true);
            }))
    }

    pub(super) fn event_label(&self, e: &Event) -> (&'static str, Hsla) {
        let c = self.c;
        let (zh, en) = analysis::event_titles(e);
        let color = match e.kind {
            EventKind::Failed => c.bad,
            _ if e.event_id == 0 => c.muted,
            EventKind::Triggered | EventKind::Executed => c.accent,
            EventKind::Started | EventKind::Completed => c.good,
            EventKind::Changed => c.violet,
            EventKind::Stopped | EventKind::Other => c.muted,
        };
        (self.t(zh, en), color)
    }

    fn recent(&self, upcoming: bool, cx: &Cx) -> Div {
        let c = self.c;
        let title = if upcoming {
            self.t("即将执行", "Up next")
        } else {
            self.t("最近活动", "Recent activity")
        };
        let mut block = stack()
            .flex_1()
            .px(px(if self.compact { 11. } else { 16. }))
            .child(
                line()
                    .gap_2()
                    .h(px(if self.short { 32. } else { 38. }))
                    .child(if upcoming {
                        Page::Calendar.page_icon(true, 18., c.accent)
                    } else {
                        Page::Timeline.page_icon(true, 18., c.accent)
                    })
                    .child(strong(title, 16., c.text))
                    .child(spacer())
                    .child(
                        self.button(
                            ("all", upcoming as usize),
                            if upcoming {
                                self.t("查看日历", "Calendar")
                            } else {
                                self.t("查看历史", "Timeline")
                            },
                            Some(I::ArrowUpRight),
                            Tone::Quiet,
                            cx,
                            move |s, w, cx| {
                                s.navigate(
                                    if upcoming {
                                        Page::Calendar
                                    } else {
                                        Page::Timeline
                                    },
                                    w,
                                    cx,
                                )
                            },
                        )
                        .focusable()
                        .tab_stop(true)
                        .map(reveal_on_focus),
                    ),
            );
        let mut count = 0;
        let snapshot = local_time(self.data.collected_at).map(|at| at.date_naive());
        let stamp = |at: Option<i64>, planned: bool| {
            let day = at.and_then(local_time).map(|d| d.date_naive());
            let format = if day != snapshot {
                "%m-%d %H:%M"
            } else if planned {
                "%H:%M"
            } else {
                "%H:%M:%S"
            };
            text(
                timestamp(at, format),
                design::CAPTION,
                if planned { c.accent } else { c.muted },
            )
            .w(px(79.))
            .flex_shrink_0()
            .font_features(design::tabular())
            .whitespace_nowrap()
        };
        if upcoming {
            for (i, &index) in self.index.upcoming.iter().enumerate() {
                let t = &self.data.tasks[index];
                let target = Target::Task(t.path.clone());
                let hint = format!("{} · {}", timestamp(t.next, "%Y-%m-%d %H:%M:%S"), t.path);
                block = block.child(
                    line()
                        .id(("next", i))
                        .role(gpui::Role::Button)
                        .aria_label(hint.clone())
                        .focusable()
                        .tab_stop(true)
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .focus_visible(move |s| s.border_color(c.accent))
                        .gap_2()
                        .flex_1()
                        .min_h(px(if self.short { 24. } else { 30. }))
                        .px_1()
                        .cursor_pointer()
                        .rounded_md()
                        .hover(move |s| s.bg(c.hover))
                        .active(|s| s.opacity(0.82))
                        .child(stamp(t.next, true))
                        .child(dot(c.accent))
                        .child(text(t.name().to_owned(), 13., c.text).flex_1().truncate())
                        .child(icon(I::ChevronRight, 14., c.subtle))
                        .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                        .on_click(cx.listener(move |s, _, w, cx| s.jump(target.clone(), w, cx)))
                        .map(reveal_on_focus),
                );
                count += 1;
            }
        } else {
            for (i, e) in self.data.events.iter().take(5).enumerate() {
                let (kind, color) = self.event_label(e);
                let name = e.label.rsplit('\\').next().unwrap_or_default();
                let name = if name.is_empty() {
                    self.t("未知", "Unknown")
                } else {
                    name
                };
                let hint = format!(
                    "{} · {kind} · {}",
                    timestamp(Some(e.at), "%Y-%m-%d %H:%M:%S"),
                    e.label
                );
                block = block.child(
                    line()
                        .id(("event", i))
                        .role(gpui::Role::Button)
                        .aria_label(hint.clone())
                        .focusable()
                        .tab_stop(true)
                        .border_1()
                        .border_color(gpui::transparent_black())
                        .focus_visible(move |s| s.border_color(c.accent))
                        .gap_2()
                        .flex_1()
                        .min_h(px(if self.short { 24. } else { 30. }))
                        .px_1()
                        .cursor_pointer()
                        .rounded_md()
                        .hover(move |s| s.bg(c.hover))
                        .active(|s| s.opacity(0.82))
                        .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                        .child(stamp(Some(e.at), false))
                        .child(dot(color))
                        .child(text(name.to_owned(), 13., c.text).flex_1().truncate())
                        .child(text(kind, 12., color).flex_shrink_0())
                        .on_click(cx.listener(move |s, _, w, cx| s.event_detail(i, w, cx)))
                        .map(reveal_on_focus),
                );
                count += 1;
            }
        }
        if count == 0 {
            block = block.child(self.empty(self.t("暂无记录", "No records available")));
        }
        block
    }

    fn open_hour(
        &mut self,
        hour: analysis::ActivityHour,
        failures: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.navigate(Page::Timeline, w, cx);
        self.filter.hour = Some(hour);
        self.filter.state = usize::from(failures);
        self.rebuild(true);
        cx.notify();
    }

    fn trend(&self, compression: f32, window: &mut Window, cx: &mut Cx) -> Div {
        let c = self.c;
        let metric = self.chart;
        let active = metric.is_event();
        let failures = metric == Metric::Failures;
        let mem = metric == Metric::Memory;
        let measure = if mem {
            Measure::ServiceMemory
        } else {
            Measure::ServiceCpu
        };
        let color = if failures {
            c.bad
        } else if mem {
            c.violet
        } else {
            c.accent
        };
        let hours = self.index.activity;
        let hover = self
            .motion
            .hot_hour
            .and_then(|t| hours.iter().position(|h| h.start == t));
        let failed: usize = hours.iter().map(|h| h.failed).sum();
        let mut points = Vec::new();
        let mut axis = vec![];
        let mut summary = String::new();
        let mut hits = line().absolute().inset_0().items_stretch();
        let mut count = 0;
        let mut peak = None;
        let mut high = f32::NEG_INFINITY;
        if active {
            for (i, hour) in hours.iter().copied().enumerate() {
                let visible = metric.events(hour);
                points.push(Some(visible as f32));
                count += visible;
                let stamp = timestamp(Some(hour.start), "%m-%d %H:%M");
                let tip = if self.en() {
                    format!(
                        "{stamp}   ·   {} records   ·   {} failed",
                        hour.total, hour.failed
                    )
                } else {
                    format!(
                        "{stamp}   ·   {} 条记录   ·   {} 条失败",
                        hour.total, hour.failed
                    )
                };
                hits = hits.child(
                    div()
                        .id(("hour", i))
                        .flex_1()
                        .rounded(px(5.))
                        .on_hover(cx.listener(move |s, hot: &bool, _, cx| {
                            if *hot {
                                s.motion.hot_hour = Some(hour.start);
                            } else if s.motion.hot_hour == Some(hour.start) {
                                s.motion.hot_hour = None;
                            }
                            cx.notify();
                        }))
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                        .when(visible > 0, |el| {
                            el.cursor_pointer()
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.open_hour(hour, failures, w, cx);
                                }))
                        }),
                );
            }
            if let Some(i) = hover {
                let at = timestamp(Some(hours[i].start), "%H:%M");
                let value = metric.events(hours[i]);
                summary = if self.en() {
                    format!("{at}   ·   {value} records")
                } else {
                    format!("{at}   ·   {value} 条记录")
                };
            } else if self.data.collected_at > 0 {
                summary = if self.en() {
                    format!("{count} records · 24 h")
                } else {
                    format!("近 24 小时  ·  {count} 条记录")
                };
            }
        } else {
            let series = self.displayed_samples();
            for (i, sample) in series.iter().enumerate() {
                let v = measure.value(sample).map(|v| v as f32);
                points.push(v);
                if let Some(value) = v
                    && value >= high
                {
                    high = value;
                    peak = Some((i, sample.clone()));
                }
            }
            if let Some(last) = series.last() {
                summary = if mem {
                    measure
                        .value(last)
                        .map_or_else(|| "—".into(), |v| format!("{v:.0} MiB"))
                } else {
                    format!(
                        "{}   ·   {} {}",
                        hosts::cpu(last.totals.cpu),
                        self.t("整机", "System"),
                        hosts::cpu(last.system_cpu)
                    )
                };
            }
            if let Some(r) = &self.hosts.drag {
                let span = r.span();
                summary = format!(
                    "{} – {}",
                    timestamp(Some(span.start), "%H:%M:%S"),
                    timestamp(Some(span.end), "%H:%M:%S")
                );
            }
            hits = self.sample_hits(series.clone(), measure, cx);
            for point in [series.first(), series.last()].into_iter().flatten() {
                axis.push(timestamp(Some(point.at), "%H:%M:%S"));
            }
        }
        let need_samples = !active && points.iter().flatten().count() < 2;
        let no_events = active && count == 0;
        let maximum = points.iter().flatten().copied().fold(0.0, f32::max);
        let max = if active {
            event_ceiling(maximum)
        } else {
            maximum.max(1.).ceil()
        };
        let peak_index = peak.as_ref().map(|(i, _)| *i);
        let baseline = if mem && !need_samples {
            let min = points.iter().flatten().copied().fold(max, f32::min);
            (min - (max - min).max(5.) * 0.12).floor().max(0.)
        } else {
            0.
        };
        let top = line()
            .w_full()
            .gap(px(9.))
            .when(!self.compact, |v| {
                v.child(icon(I::ChartNoAxesCombined, 18., color))
            })
            .child(
                strong(
                    if failures {
                        self.t("失败记录", "Failed events")
                    } else if active && self.compact {
                        self.t("活动", "Activity")
                    } else if active {
                        self.t("后台活动", "Background activity")
                    } else if mem {
                        self.t("服务工作集", "Service memory")
                    } else {
                        self.t("服务进程 CPU", "Service CPU")
                    },
                    16.,
                    c.text,
                )
                .whitespace_nowrap(),
            )
            .child(
                text(summary, 13., c.muted)
                    .font_features(design::tabular())
                    .truncate(),
            )
            .when(active && !failures && failed != 0, |el| {
                let n = hover.map_or(failed, |i| hours[i].failed);
                let caption = if self.en() {
                    format!("{n} failed")
                } else {
                    format!("失败 {n}")
                };
                el.child(
                    text(caption, 13., if n == 0 { c.muted } else { c.bad })
                        .font_features(design::tabular())
                        .whitespace_nowrap(),
                )
            })
            .when_some(metric.peak_hour(&hours), |el, hour| {
                let stamp = timestamp(Some(hour.start), "%H:%M");
                let date = timestamp(Some(hour.start), "%Y-%m-%d %H:%M");
                let total = metric.events(hour);
                let hint = if self.en() {
                    format!("Open {date} · {total} records")
                } else {
                    format!("查看 {date} 时段 · {total} 条记录")
                };
                el.child(
                    self.button(
                        "hour-peak",
                        format!("{}  {stamp}", self.t("峰值", "Peak")),
                        (!self.compact).then_some(I::FileClock),
                        Tone::Selected,
                        cx,
                        move |s, w, cx| s.open_hour(hour, failures, w, cx),
                    )
                    .h(px(26.))
                    .focusable()
                    .tab_stop(true)
                    .aria_label(hint.clone())
                    .tooltip(move |w, cx| Tooltip::new(hint.clone()).build(w, cx))
                    .map(reveal_on_focus),
                )
            })
            .when_some(peak.filter(|_| !need_samples), |el, (_, frame)| {
                let label = if mem {
                    format!("{high:.1} MiB")
                } else {
                    hosts::cpu(Some(high))
                };
                let title = if self.compact {
                    self.t("峰值", "Peak")
                } else if mem {
                    self.t("回看峰值", "Review peak")
                } else {
                    self.t("服务峰值", "Service peak")
                };
                el.child(
                    self.button(
                        "metric-peak",
                        format!("{title}  {label}"),
                        (!self.compact).then_some(I::FileClock),
                        Tone::Selected,
                        cx,
                        move |s, w, cx| s.review_sample(frame.clone(), measure, w, cx),
                    )
                    .h(px(26.))
                    .focusable()
                    .tab_stop(true)
                    .map(reveal_on_focus),
                )
            })
            .when(
                !active && !self.compact && !need_samples && self.hosts.drag.is_none(),
                |el| {
                    el.child(
                        text(
                            self.t("点选时刻，拖选区间", "Click a point or drag a range"),
                            12.,
                            c.subtle,
                        )
                        .truncate(),
                    )
                },
            )
            .child(spacer())
            .child(
                self.choice(
                    "metric",
                    [
                        self.t("活动", "Activity"),
                        self.t("失败", "Failed"),
                        "CPU",
                        self.t("内存", "Memory"),
                    ],
                    metric as usize,
                    window,
                    cx,
                    |s, i, _, _| {
                        s.hosts.drag = None;
                        s.motion.hot_hour = None;
                        s.chart = Metric::ALL[i];
                    },
                )
                .w(px(if self.en() { 338. } else { 286. }))
                .h(px(35. - 3. * compression))
                .map(reveal_on_focus),
            );
        let plot = canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let x = b.origin.x;
                let y = b.origin.y;
                let width = b.size.width;
                let h = b.size.height;
                let ticks = if active { 2 } else { 4 };
                for n in 0..=ticks {
                    let mut axis = PathBuilder::stroke(px(1.));
                    let py = y + h * (n as f32 / ticks as f32);
                    axis.move_to(point(x, py));
                    axis.line_to(point(x + width, py));
                    if let Ok(path) = axis.build() {
                        window.paint_path(path, c.line);
                    }
                }
                if active {
                    let col = width / 24.;
                    for (i, value) in points.iter().enumerate() {
                        let hot = hover == Some(i);
                        if hot {
                            window.paint_quad(
                                gpui::fill(
                                    Bounds::new(point(x + col * i as f32, y), size(col, h)),
                                    color.alpha(0.085),
                                )
                                .corner_radii(px(5.)),
                            );
                        }
                        let v = value.unwrap_or_default();
                        if v == 0. {
                            continue;
                        }
                        let bar = (h * (v / max)).max(px(2.));
                        let bold = hot || v == maximum;
                        let bounds = Bounds::new(
                            point(x + col * (i as f32 + 0.21), y + h - bar),
                            size(col * 0.58, bar),
                        );
                        window.paint_quad(gpui::quad(
                            bounds,
                            px(3.),
                            gpui::linear_gradient(
                                180.,
                                gpui::linear_color_stop(
                                    color.alpha(if bold { 1. } else { 0.80 }),
                                    0.,
                                ),
                                gpui::linear_color_stop(
                                    color.alpha(if bold { 0.8 } else { 0.52 }),
                                    1.,
                                ),
                            ),
                            px(0.),
                            c.line,
                            Default::default(),
                        ));
                        if !failures && hours[i].failed > 0 {
                            let height = (h * (hours[i].failed as f32 / max)).max(px(3.)).min(bar);
                            window.paint_quad(
                                gpui::fill(
                                    Bounds::new(bounds.origin, size(bounds.size.width, height)),
                                    c.bad,
                                )
                                .corner_radii(px(2.)),
                            );
                        }
                    }
                } else if points.len() > 1 {
                    let mut curve = PathBuilder::stroke(px(2.));
                    let mut started = false;
                    for (i, value) in points.iter().enumerate() {
                        if let Some(value) = value {
                            let p = point(
                                x + width * (i as f32 / (points.len() - 1) as f32),
                                y + h * (1. - (value - baseline) / (max - baseline).max(0.01)),
                            );
                            if peak_index == Some(i) {
                                for (r, fg) in [(px(7.), color.alpha(0.16)), (px(3.5), color)] {
                                    window.paint_quad(
                                        gpui::fill(
                                            Bounds::new(
                                                point(p.x - r, p.y - r),
                                                size(r * 2., r * 2.),
                                            ),
                                            fg,
                                        )
                                        .corner_radii(r),
                                    );
                                }
                            }
                            if started {
                                curve.line_to(p);
                            } else {
                                curve.move_to(p);
                                started = true;
                            }
                        } else {
                            started = false;
                        }
                    }
                    if let Ok(path) = curve.build() {
                        window.paint_path(path, color);
                    }
                }
            },
        )
        .size_full();
        let mut content = stack()
            .flex_1()
            .gap(px(if self.short { 2. } else { 5. }))
            .child(
                div()
                    .w_full()
                    .min_h_0()
                    .flex_1()
                    .relative()
                    .child(plot)
                    .when(!need_samples && !no_events, |el| el.child(hits))
                    .when(need_samples || no_events, |el| {
                        el.child(
                            line().absolute().inset_0().justify_center().child(
                                text(
                                    if no_events && failures {
                                        self.t(
                                            "当前记录中没有失败事件",
                                            "No failures in the available records",
                                        )
                                    } else if no_events {
                                        self.t(
                                            "此时段内没有可用记录",
                                            "No records available for these hours",
                                        )
                                    } else {
                                        self.t("正在采集资源用量…", "Collecting usage samples…")
                                    },
                                    13.,
                                    c.muted,
                                )
                                .rounded_md()
                                .bg(c.surface)
                                .px_3()
                                .py_1(),
                            ),
                        )
                    }),
            );
        // Each event label shares a column with its bar, including the last
        // partial day. Sample labels instead mark the endpoints of the curve.
        let tick = |label| text(label, design::CAPTION, c.subtle).font_features(design::tabular());
        let x_axis = line().w_full().justify_between();
        content = content.child(if active {
            x_axis.children(hours.into_iter().enumerate().map(|(i, hour)| {
                line()
                    .flex_1()
                    .justify_center()
                    .when(i % 4 == 0 || i == 23, |v| {
                        v.child(
                            tick(timestamp(Some(hour.start), "%H:%M"))
                                .flex_shrink_0()
                                .whitespace_nowrap(),
                        )
                    })
            }))
        } else {
            x_axis.children(axis.into_iter().map(tick))
        });
        let (padding, height, gap) = if self.short {
            (
                5. - 2. * compression,
                127. - 24. * compression,
                4. - 2. * compression,
            )
        } else {
            (12., 164., 11.)
        };
        let y_label = |value| {
            text(value, 11., c.subtle).line_height(px(11. + design::LEADING - 5. * compression))
        };
        self.panel()
            .px(px(18.))
            .py(px(padding))
            .flex_1()
            .min_h(px(height))
            .gap(px(gap))
            .child(top)
            .child(
                line()
                    .flex_1()
                    .items_stretch()
                    .gap_2()
                    .child(
                        stack()
                            .w(px(40.))
                            .mb(px(21.))
                            .justify_between()
                            .items_end()
                            .child(y_label(format!("{max:.0}")))
                            .child(y_label(format!("{}", (max + baseline) / 2.)))
                            .child(y_label(format!("{baseline:.0}"))),
                    )
                    .child(motion::reveal(
                        ("chart-metric", metric as usize),
                        content,
                        6.,
                    )),
            )
    }

    pub(super) fn dashboard(&self, window: &mut Window, cx: &mut Cx) -> Div {
        let (summary, chart) = dashboard_compression(window.viewport_size().height.into());
        let rule = || div().w(px(1.)).my_2().bg(self.c.line).flex_shrink_0();
        let mut tiles = self
            .panel()
            .flex_row()
            .items_stretch()
            .w_full()
            .flex_shrink_0()
            .p_1()
            .when(summary > 0., |v| v.py(px(3.5 - 1.5 * summary)));
        for (i, tile) in self.tiles().into_iter().enumerate() {
            if i > 0 {
                tiles = tiles.child(rule());
            }
            tiles = tiles.child(self.tile(i, tile, summary, window, cx).map(reveal_on_focus));
        }
        stack().flex_1().child(
            stack()
                .id("dashboard")
                .flex_1()
                .overflow_y_scrollbar()
                .gap(px(if self.short { 8. - 2. * summary } else { 12. }))
                .child(tiles)
                .child(self.trend(chart, window, cx))
                .child(
                    self.panel()
                        .flex_row()
                        .items_stretch()
                        .flex_1()
                        .py(px(if self.short { 3. } else { 7. }))
                        .min_h(px(if self.short { 160. } else { 204. }))
                        .child(self.recent(false, cx))
                        .child(rule())
                        .child(self.recent(true, cx)),
                ),
        )
    }
}

impl Shell {
    /// The guide uses a still preview. No local names are visible behind it,
    /// and it needs no repeating animation while the user reads it.
    pub(super) fn loading_view(&self, preview: bool) -> Div {
        use gpui_kit::component::skeleton::Skeleton;
        let ghost = |width: f32, height: f32| {
            let el = div()
                .w(gpui::relative(width))
                .h(px(height))
                .rounded(px(5.))
                .flex_shrink_0();
            if preview {
                el.bg(self.c.hover)
            } else {
                el.child(Skeleton::new().size_full().rounded(px(5.)))
            }
        };
        let cards = self
            .panel()
            .flex_row()
            .gap_3()
            .w_full()
            .flex_shrink_0()
            .children((0..4).map(|i| {
                stack()
                    .id(("pending-info", i as usize))
                    .flex_1()
                    .p_4()
                    .gap_3()
                    .child(ghost(0.35, 12.))
                    .child(ghost(0.22, 26.))
                    .child(ghost(0.63, 11.))
            }));
        let chart = self
            .panel()
            .flex_1()
            .px_4()
            .py_4()
            .gap_4()
            .child(ghost(0.17, 15.))
            .child(div().flex_1().rounded(px(7.)).bg(self.c.bg));
        let blocks = self
            .panel()
            .flex_row()
            .gap_3()
            .items_stretch()
            .w_full()
            .flex_1()
            .children((0..2).map(|i| {
                stack()
                    .id(("pending-recent", i as usize))
                    .p_4()
                    .flex_1()
                    .gap_4()
                    .child(ghost(0.28, 15.))
                    .children((0..4).map(|j| {
                        line()
                            .id(("pending-row", j))
                            .gap_3()
                            .child(ghost(0.1, 12.))
                            .child(ghost([0.49, 0.6, 0.34, 0.52][j], 12.))
                            .child(spacer())
                            .child(ghost(0.12, 12.))
                    }))
            }));
        stack()
            .flex_1()
            .gap_3()
            .overflow_hidden()
            .child(cards)
            .child(chart)
            .child(blocks)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_overviews_fit_the_summary_and_both_axes_before_recent_activity() {
        for height in 370..=430 {
            let (summary, chart) = dashboard_compression(height as f32);
            let tiles_and_gap = 99. - 27. * summary;
            let trend = 127. - 24. * chart;
            // 193 px are occupied by window chrome, toolbar and page insets.
            assert!(tiles_and_gap + trend <= height as f32 - 193., "{height}");
            let plot = trend - (72. - 9. * chart); // Header, border, gaps and time labels.
            assert!(plot >= 3. * (18. - 5. * chart), "{height}");
            assert!(plot >= 40., "{height}");
        }
        assert_eq!(dashboard_compression(396.).1, 0.);
        assert_eq!(dashboard_compression(590.), (0., 0.));
    }

    #[test]
    fn zero_and_odd_activity_counts_have_whole_number_axis_labels() {
        for (peak, ceiling) in [(0., 2.), (1., 2.), (2., 2.), (37., 38.), (38., 38.)] {
            assert_eq!(event_ceiling(peak), ceiling);
        }
    }

    #[test]
    fn failure_tab_counts_only_failed_events_in_the_hour() {
        let hour = analysis::ActivityHour {
            start: 7_200,
            total: 15,
            failed: 3,
        };
        assert_eq!(Metric::Activity.events(hour), 15);
        assert_eq!(Metric::Failures.events(hour), 3);
        assert!(Metric::Failures.is_event());
        assert!(!Metric::Cpu.is_event());
        assert!(!Metric::Memory.is_event());
    }

    #[test]
    fn peak_shortcut_uses_the_latest_matching_nonempty_hour() {
        let hours = [
            analysis::ActivityHour {
                start: 0,
                total: 25,
                failed: 2,
            },
            analysis::ActivityHour {
                start: 3600,
                total: 7,
                failed: 4,
            },
            analysis::ActivityHour {
                start: 7200,
                total: 25,
                failed: 1,
            },
        ];
        assert_eq!(Metric::Activity.peak_hour(&hours), Some(hours[2]));
        assert_eq!(Metric::Failures.peak_hour(&hours), Some(hours[1]));
        assert_eq!(Metric::Cpu.peak_hour(&hours), None);
        assert_eq!(Metric::Activity.peak_hour(&[]), None);
        assert_eq!(
            Metric::Failures.peak_hour(&[analysis::ActivityHour {
                total: 8,
                ..Default::default()
            }]),
            None
        );
    }

    #[test]
    fn rounded_percentages_never_hide_a_small_nonzero_share() {
        assert_eq!(rate_label(0.), "0%");
        assert_eq!(rate_label(0.1), "<1%");
        assert_eq!(rate_label(36.75), "37%");
        assert_eq!(rate_label(99.9), ">99%");
        assert_eq!(rate_label(100.), "100%");
    }
}
