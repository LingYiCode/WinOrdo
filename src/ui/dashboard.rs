use super::*;
use gpui::{Hsla, PathBuilder, Stateful, canvas, point};
use gpui_kit::component::{progress::ProgressCircle, tooltip::Tooltip};
use winordo::analysis::Issue;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Metric {
    Activity,
    Cpu,
    Memory,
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
        let rate = st
            .success_rate()
            .map(|n| format!("{n:.1}%"))
            .unwrap_or_else(|| "—".into());
        let issues = self
            .index
            .findings
            .iter()
            .filter(|f| !matches!(f.issue, Issue::ThirdPartyAuto))
            .count();
        let n = self.data.services.len();
        [
            Tile {
                title: self.t("运行服务", "Running services"),
                count: st.running,
                icon: I::Boxes,
                color: self.c.accent,
                page: Page::Services,
                note: if self.en() {
                    format!("{n} total · {} stopped", st.stopped)
                } else {
                    format!("共 {n} 项  ·  已停止 {}", st.stopped)
                },
            },
            Tile {
                title: self.t("计划任务", "Scheduled tasks"),
                count: self.data.tasks.len(),
                icon: I::CalendarClock,
                color: self.c.good,
                page: Page::Tasks,
                note: if self.compact {
                    format!("{} {rate}", self.t("成功率", "Success"))
                } else {
                    format!(
                        "{}  {rate}",
                        self.t("上次执行成功率", "Last runs · success")
                    )
                },
            },
            Tile {
                title: self.t("任务失败", "Failed tasks"),
                count: st.failed,
                icon: I::CircleAlert,
                color: self.c.bad,
                page: Page::Tasks,
                note: format!(
                    "{}  {}",
                    self.t(
                        "有明确结果",
                        if self.compact {
                            "Known"
                        } else {
                            "Known results"
                        }
                    ),
                    st.failed + st.succeeded
                ),
            },
            Tile {
                title: self.t("待排查项", "Review items"),
                count: issues,
                icon: I::ScanSearch,
                color: self.c.violet,
                page: Page::Optimizer,
                note: self
                    .t(
                        "路径、重复与频次",
                        if self.compact {
                            "Needs review"
                        } else {
                            "Files, duplicates, frequency"
                        },
                    )
                    .into(),
            },
        ]
    }

    fn tile(&self, i: usize, tile: Tile, window: &mut Window, cx: &mut Cx) -> Stateful<Div> {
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
        let hint = if let Some(value) = scale {
            format!("{explanation}   {value:.1}%")
        } else {
            tile.page.label(self.en()).into()
        };
        let hover = motion::hover(
            ("tile-hover", i),
            self.motion.hot_tile == Some(i),
            window,
            cx,
        );
        let size = if self.compact { 41. } else { 50. };
        let mark = line()
            .size(px(size))
            .relative()
            .top(px(-1.5 * hover))
            .flex_shrink_0()
            .justify_center()
            .rounded_full()
            .when_some(scale, |el, value| {
                el.child(
                    ProgressCircle::new(("ratio", i))
                        .size(px(size))
                        .color(tile.color)
                        .value(value)
                        .accessibility_label(explanation)
                        .child(icon(tile.icon, size * 0.44, tile.color)),
                )
            })
            .when(scale.is_none(), |el| {
                el.bg(tile.color.alpha(0.12))
                    .child(icon(tile.icon, size * 0.52, tile.color))
            });
        self.panel()
            .id(("stat", i))
            .border_color(c.line.blend(tile.color.alpha(0.55 * hover)))
            .flex_1()
            .px(px(if self.compact { 12. } else { 17. }))
            .py(px(if self.short { 11. } else { 15. }))
            .gap(px(5.))
            .bg(gpui::linear_gradient(
                82.,
                gpui::linear_color_stop(c.surface, 0.14),
                gpui::linear_color_stop(
                    c.surface.blend(tile.color.alpha(0.075 + hover * 0.065)),
                    1.,
                ),
            ))
            .cursor_pointer()
            .on_hover(cx.listener(move |s, on: &bool, _, cx| {
                if *on {
                    s.motion.hot_tile = Some(i);
                } else if s.motion.hot_tile == Some(i) {
                    s.motion.hot_tile = None;
                }
                cx.notify();
            }))
            .active(|s| s.opacity(0.82))
            .child(
                line()
                    .relative()
                    .top(px(-hover))
                    .gap(px(4.))
                    .child(
                        stack()
                            .gap(px(2.))
                            .flex_1()
                            .child(strong(tile.title, 13., c.muted).truncate())
                            .child(strong(total, 30., c.text).font_family("Segoe UI")),
                    )
                    .child(mark),
            )
            .child(text(tile.note, 12., c.muted).truncate())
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
        let mut block = self
            .panel()
            .flex_1()
            .py_2()
            .px(px(15.))
            .min_h(px(235.))
            .child(
                line()
                    .gap_2()
                    .h(px(38.))
                    .child(if upcoming {
                        Page::Calendar.fluent(true, 18., c.accent)
                    } else {
                        Page::Timeline.fluent(true, 18., c.accent)
                    })
                    .child(strong(title, 16., c.text))
                    .child(spacer())
                    .child(self.button(
                        ("all", upcoming as usize),
                        self.t("查看全部", "View all"),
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
                    )),
            );
        let mut count = 0;
        if upcoming {
            for (i, &index) in self.index.upcoming.iter().enumerate() {
                let t = &self.data.tasks[index];
                let target = Target::Task(t.path.clone());
                let same_day = t.next.and_then(local_time).is_some_and(|d| {
                    d.date_naive()
                        == local_time(self.data.collected_at)
                            .unwrap_or_else(Local::now)
                            .date_naive()
                });
                let time = timestamp(t.next, if same_day { "%H:%M" } else { "%m-%d %H:%M" });
                block = block.child(
                    line()
                        .id(("next", i))
                        .gap(px(9.))
                        .flex_1()
                        .min_h(px(34.))
                        .px_1()
                        .cursor_pointer()
                        .rounded_md()
                        .hover(move |s| s.bg(c.hover))
                        .child(icon(I::Clock, 15., c.accent))
                        .child(text(t.name().to_owned(), 13., c.text).flex_1().truncate())
                        .child(
                            text(time, 13., c.accent)
                                .flex_shrink_0()
                                .font_family("Segoe UI"),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| s.jump(target.clone(), w, cx))),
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
                block = block.child(
                    line()
                        .id(("event", i))
                        .gap(px(10.))
                        .flex_1()
                        .min_h(px(34.))
                        .px_1()
                        .cursor_pointer()
                        .rounded_md()
                        .hover(move |s| s.bg(c.hover))
                        .child(
                            text(timestamp(Some(e.at), "%H:%M:%S"), 12., c.muted)
                                .font_family("Segoe UI")
                                .flex_shrink_0(),
                        )
                        .child(dot(color))
                        .child(text(name.to_owned(), 13., c.text).flex_1().truncate())
                        .child(text(kind, 12., color).flex_shrink_0())
                        .on_click(cx.listener(move |s, _, w, cx| s.event_detail(i, w, cx))),
                );
                count += 1;
            }
        }
        if count == 0 {
            block = block.child(self.empty(self.t("暂无记录", "No records available")));
        }
        block
    }

    fn trend(&self, cx: &Cx) -> Div {
        let c = self.c;
        let metric = self.chart;
        let active = metric == Metric::Activity;
        let mem = metric == Metric::Memory;
        let color = if mem { c.violet } else { c.accent };
        let mut points = Vec::new();
        let mut axis = vec![];
        let mut summary = String::new();
        let mut hits = line().absolute().inset_0().items_stretch();
        let mut count = 0;
        let mut peak = None;
        let mut high = f32::NEG_INFINITY;
        if active {
            for (i, hour) in self.index.activity.iter().copied().enumerate() {
                points.push(Some(hour.total as f32));
                count += hour.total;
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
                        .hover(move |el| el.bg(color.alpha(0.09)))
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                        .when(hour.total > 0, |el| {
                            el.cursor_pointer()
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    s.navigate(Page::Timeline, w, cx);
                                    s.filter.hour = Some(hour);
                                    s.rebuild(true);
                                    cx.notify();
                                }))
                        }),
                );
            }
            for i in [0, 4, 8, 12, 16, 20, 23] {
                axis.push(timestamp(Some(self.index.activity[i].start), "%H:%M"));
            }
            if self.data.collected_at > 0 {
                summary = if self.en() {
                    format!("{count} records · 24 h")
                } else {
                    format!("近 24 小时  ·  {count} 条记录")
                };
            }
        } else {
            let series = self.displayed_samples();
            for (i, sample) in series.iter().enumerate() {
                let v = if mem {
                    sample.totals.memory.map(|n| n as f32 / 1048576.)
                } else {
                    sample.totals.cpu
                };
                points.push(v);
                summary = match v {
                    Some(value) if mem => format!("{value:.0} MiB"),
                    Some(value) => format!("{value:.2}%"),
                    None => "—".into(),
                };
                let frame = sample.clone();
                if v.is_some_and(|value| value >= high) {
                    high = v.unwrap_or_default();
                    peak = Some((i, frame.clone()));
                }
            }
            if let Some(r) = &self.hosts.drag {
                let span = r.span();
                summary = format!(
                    "{} – {}",
                    timestamp(Some(span.start), "%H:%M:%S"),
                    timestamp(Some(span.end), "%H:%M:%S")
                );
            }
            hits = self.sample_hits(series.clone(), mem, cx);
            for point in [series.first(), series.last()].into_iter().flatten() {
                axis.push(timestamp(Some(point.at), "%H:%M:%S"));
            }
        }
        let need_samples = !active && points.iter().flatten().count() < 2;
        let no_events = active && count == 0;
        let max = points
            .iter()
            .flatten()
            .copied()
            .fold(0.0, f32::max)
            .max(1.)
            .ceil();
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
            .child(icon(I::ChartNoAxesCombined, 18., color))
            .child(
                strong(
                    if active {
                        self.t("后台活动", "Background activity")
                    } else {
                        self.t("服务宿主用量", "Service hosts")
                    },
                    16.,
                    c.text,
                )
                .whitespace_nowrap(),
            )
            .child(text(summary, 12., c.muted).truncate())
            .when_some(peak.filter(|_| !need_samples), |el, (_, frame)| {
                let label = if mem {
                    format!("{high:.1} MiB")
                } else {
                    format!("{high:.2}%")
                };
                el.child(
                    self.button(
                        "metric-peak",
                        format!("{}  {label}", self.t("回看峰值", "Review peak")),
                        Some(I::FileClock),
                        Tone::Selected,
                        cx,
                        move |s, w, cx| s.review_sample(frame.clone(), mem, w, cx),
                    )
                    .h(px(25.)),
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
            .when(active && !self.compact && !no_events, |el| {
                el.child(
                    text(
                        self.t("点击柱形查看该时段记录", "Select a bar to view its events"),
                        12.,
                        c.subtle,
                    )
                    .truncate(),
                )
            })
            .child(spacer())
            .child(self.segments(
                "metric",
                [self.t("活动", "Activity"), "CPU", self.t("内存", "Memory")],
                metric as usize,
                cx,
                |s, i, _, _| {
                    s.chart = [Metric::Activity, Metric::Cpu, Metric::Memory][i];
                },
            ));
        let plot = canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let x = b.origin.x;
                let y = b.origin.y;
                let width = b.size.width;
                let h = b.size.height;
                for n in 0..=4 {
                    let mut axis = PathBuilder::stroke(px(1.));
                    axis.move_to(point(x, y + h * (n as f32 / 4.)));
                    axis.line_to(point(x + width, y + h * (n as f32 / 4.)));
                    if let Ok(path) = axis.build() {
                        window.paint_path(path, c.line);
                    }
                }
                if active {
                    let col = width / 24.;
                    for (i, value) in points.iter().enumerate() {
                        let v = value.unwrap_or_default();
                        if v == 0. {
                            continue;
                        }
                        let bar = h * (v / max);
                        let bounds = Bounds::new(
                            point(x + col * (i as f32 + 0.22), y + h - bar),
                            size(col * 0.56, bar),
                        );
                        window.paint_quad(gpui::quad(
                            bounds,
                            px(3.),
                            gpui::linear_gradient(
                                180.,
                                gpui::linear_color_stop(
                                    color.alpha(if v == max { 1. } else { 0.83 }),
                                    0.,
                                ),
                                gpui::linear_color_stop(
                                    color.alpha(if v == max { 0.78 } else { 0.45 }),
                                    1.,
                                ),
                            ),
                            px(0.),
                            c.line,
                            Default::default(),
                        ));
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
        let mut content = stack().flex_1().gap(px(5.)).child(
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
                                if no_events {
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
        content = content.child(
            line().w_full().justify_between().children(
                axis.into_iter()
                    .map(|l| text(l, 11., c.subtle).font_family("Segoe UI")),
            ),
        );
        self.panel()
            .px(px(18.))
            .py(px(12.))
            .flex_1()
            .min_h(px(if self.short { 146. } else { 188. }))
            .gap(px(13.))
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
                            .child(text(format!("{max:.0}"), 11., c.subtle))
                            .child(text(format!("{}", (max + baseline) / 2.), 11., c.subtle))
                            .child(text(format!("{baseline:.0}"), 11., c.subtle)),
                    )
                    .child(motion::reveal(
                        ("chart-metric", metric as usize),
                        content,
                        6.,
                    )),
            )
    }

    pub(super) fn dashboard(&self, window: &mut Window, cx: &mut Cx) -> Div {
        let mut tiles = line().items_stretch().w_full().flex_shrink_0().gap(px(12.));
        for (i, tile) in self.tiles().into_iter().enumerate() {
            tiles = tiles.child(self.tile(i, tile, window, cx));
        }
        stack().flex_1().child(
            stack()
                .id("dashboard")
                .flex_1()
                .overflow_y_scrollbar()
                .gap(px(14.))
                .child(tiles)
                .child(self.trend(cx))
                .child(
                    line()
                        .items_stretch()
                        .flex_1()
                        .gap(px(14.))
                        .min_h(px(235.))
                        .child(self.recent(false, cx))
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
        let cards = line()
            .gap_3()
            .w_full()
            .flex_shrink_0()
            .children((0..4).map(|i| {
                self.panel()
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
        let blocks = line()
            .gap_3()
            .items_stretch()
            .w_full()
            .flex_1()
            .children((0..2).map(|i| {
                self.panel()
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
