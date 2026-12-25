//! The overview and the resource table use the same hit testing, selection
//! and clock. Only a committed selection rebuilds the table.
use super::*;
use gpui::{MouseButton, Point, fill};
use gpui_kit::base::ElementExt;
use std::{cell::Cell, rc::Rc};
use winordo::usage::TimeSpan;

type Series = Arc<[Arc<Frame>]>;

fn nearest(bounds: Bounds<Pixels>, items: usize, position: Point<Pixels>) -> usize {
    if items <= 1 || bounds.size.width <= px(0.) {
        return 0;
    }
    let x = f32::from(position.x - bounds.left()) / f32::from(bounds.size.width);
    (x.clamp(0., 1.) * (items - 1) as f32).round() as usize
}

// A handle stays within its nearest sample's hit area, even on a narrow plot.
// Resizing fixes the opposite end, so crossing it reverses the selection.
fn begin_drag(
    series: Series,
    previous: Option<&Review>,
    bounds: Bounds<Pixels>,
    pointer: Point<Pixels>,
    shift: bool,
) -> Option<Review> {
    let len = series.len();
    let i = nearest(bounds, len, pointer);
    if let Some(r) = previous {
        let (a, b) = r.indices();
        let mut next = r.clone();
        if shift {
            next.select(i, true);
            return Some(next);
        }
        if a != b && (i == a || i == b) {
            let x = bounds.left() + bounds.size.width * (i as f32 / (len - 1) as f32);
            if (pointer.x - x).abs() <= px(6.) {
                next.select(if i == a { b } else { a }, false);
                next.select(i, true);
                return Some(next);
            }
        }
    }
    Review::new(series, i)
}

fn plot_peak(choice: Option<&Review>, full: Option<&Review>, metric: Measure) -> Option<usize> {
    choice
        .filter(|r| r.selected().len() > 1)
        .or(full)?
        .peak_for(metric)
}

fn stamp(at: i64) -> String {
    timestamp(Some(at), "%H:%M:%S")
}

pub(super) fn dates(span: TimeSpan) -> String {
    if span.start == span.end {
        stamp(span.start)
    } else {
        format!("{} – {}", stamp(span.start), stamp(span.end))
    }
}

fn display_value(metric: Measure, value: Option<f64>) -> String {
    if metric == Measure::ServiceMemory {
        value.map_or_else(|| "—".into(), |n| format!("{n:.1} MiB"))
    } else {
        cpu(value.map(|n| n as f32))
    }
}

fn chart_value(metric: Measure, choice: Option<&Review>, series: &[Arc<Frame>]) -> String {
    let value = match choice {
        Some(review) => review.mean(metric),
        None => series.last().and_then(|frame| metric.value(frame)),
    };
    display_value(metric, value)
}

fn chart_color(c: Colors, metric: Measure) -> Hsla {
    match metric {
        Measure::SystemCpu => c.good,
        Measure::ServiceCpu => c.accent,
        Measure::ServiceMemory => c.violet,
    }
}

impl Shell {
    pub(in crate::ui) fn displayed_samples(&self) -> Series {
        if let Some(drag) = &self.hosts.drag {
            return drag.series();
        }
        if self.page == Page::Hosts
            && let Some(r) = &self.hosts.review
        {
            return r.series();
        }
        self.samples.iter().cloned().collect()
    }

    pub(in crate::ui) fn restore_usage(&mut self, mark: Bookmark, cx: &mut Cx) {
        self.hosts.shared_only = mark.shared_only;
        self.hosts.measure = mark.measure;
        self.hosts
            .table
            .update(cx, |state, _| state.delegate_mut().sort = mark.sort);
        let Some(selection) = mark.review else {
            self.hosts.review = None;
            return;
        };
        let restored = self
            .hosts
            .review
            .as_ref()
            .and_then(|r| selection.restore(r.series()))
            .or_else(|| selection.restore(self.samples.iter().cloned().collect()));
        if let Some(review) = restored {
            self.pin_review(review, cx);
        } else {
            self.hosts.review = None;
            self.acknowledge(
                self.t(
                    "原时段的采样已过期，已返回实时数据。",
                    "The selected samples expired. Showing live usage.",
                )
                .into(),
                cx,
            );
        }
    }

    fn pin_review(&mut self, review: Review, cx: &mut Cx) {
        let frames = review.selected();
        let last = frames[frames.len() - 1].clone();
        let report = (frames.len() > 1).then(|| review.summarize());
        self.hosts.review = Some(review);
        self.hosts.table.update(cx, |state, _| {
            let table = state.delegate_mut();
            table.frame = last;
            table.report = report;
        });
    }

    /// Retain the same filters while scrubbing. Navigating from Home starts
    /// with all hosts visible, ordered by the metric that prompted the jump.
    fn commit_review(&mut self, review: Review, metric: Measure, w: &mut Window, cx: &mut Cx) {
        let entering = self.page != Page::Hosts;
        if entering {
            self.hosts.shared_only = false;
        }
        self.set_measure(metric, entering, cx);
        self.pin_review(review, cx);
        if entering {
            self.navigate(Page::Hosts, w, cx);
        } else {
            self.sync_table(false, cx);
        }
        self.focus_host_row(entering, cx);
        self.focus.focus(w, cx);
        cx.notify();
    }

    /// GPUI Kit follows a row's stable key across refreshes. Keep that
    /// selection in view when the sort or interval changes.
    fn focus_host_row(&self, entering: bool, cx: &mut Cx) {
        self.hosts.table.update(cx, |state, cx| {
            if entering {
                state.clear_selection(cx);
            }
            if let Some(row) = state.selected_row() {
                state
                    .vertical_scroll_handle
                    .scroll_to_item(row, ScrollStrategy::Nearest);
            } else if !state.delegate().rows.is_empty() {
                state.set_selected_row(0, cx);
                state.scroll_to_row(0, cx);
            }
        });
    }

    pub(in crate::ui) fn review_sample(
        &mut self,
        sample: Arc<Frame>,
        metric: Measure,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let series = self.displayed_samples();
        let pinned = series
            .iter()
            .position(|f| Arc::ptr_eq(f, &sample))
            .and_then(|index| Review::new(series, index))
            .or_else(|| Review::new(Arc::from([sample]), 0));
        if let Some(r) = pinned {
            self.commit_review(r, metric, w, cx);
        }
    }

    pub(super) fn move_review(&mut self, by: isize, extend: bool, w: &mut Window, cx: &mut Cx) {
        let live = self.hosts.live();
        let Some(mut r) =
            self.hosts.review.clone().or_else(|| {
                Review::new(self.displayed_samples(), self.samples.len().checked_sub(1)?)
            })
        else {
            return;
        };
        if r.step(by, extend) || live {
            self.commit_review(r, self.hosts.measure, w, cx);
        }
    }

    pub(super) fn toggle_live(&mut self, w: &mut Window, cx: &mut Cx) {
        self.hosts.drag = None;
        if self.hosts.live() {
            self.move_review(0, false, w, cx);
        } else {
            self.hosts.review = None;
            self.sync_table(true, cx);
            self.focus.focus(w, cx);
        }
    }

    pub(super) fn related_events(&mut self, span: TimeSpan, w: &mut Window, cx: &mut Cx) {
        self.navigate(Page::Timeline, w, cx);
        self.filter.span = Some(span.for_events());
        self.rebuild(true);
        if self.data.collected_at < span.end
            || Local::now().timestamp() - self.data.collected_at >= 3
        {
            self.refresh(cx);
        }
    }

    fn release_selection(&mut self, metric: Measure, w: &mut Window, cx: &mut Cx) {
        if let Some(r) = self.hosts.drag.take() {
            self.commit_review(r, metric, w, cx);
        }
    }

    pub(in crate::ui) fn sample_hits(&self, series: Series, metric: Measure, cx: &Cx) -> Div {
        let len = series.len();
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let (measure, start, slide, outside) = (
            bounds.clone(),
            bounds.clone(),
            bounds.clone(),
            bounds.clone(),
        );
        let c = self.c;
        let accent = chart_color(c, metric);
        let mem = metric == Measure::ServiceMemory;
        let mut overlay = line().absolute().inset_0().items_stretch();
        let selection = self.hosts.drag.as_ref().or_else(|| {
            (self.page == Page::Hosts)
                .then_some(self.hosts.review.as_ref())
                .flatten()
        });
        if let Some(r) = selection {
            let (a, b) = r.indices();
            let fraction = |i| {
                if len <= 1 {
                    0.5
                } else {
                    i as f32 / (len - 1) as f32
                }
            };
            let left = fraction(a);
            let right = fraction(b);
            overlay = overlay.child(
                div()
                    .absolute()
                    .h_full()
                    .left(relative(left))
                    .w(relative(right - left))
                    .bg(accent.alpha(0.13)),
            );
            for i in [Some(a), (b != a).then_some(b)].into_iter().flatten() {
                overlay = overlay.child(
                    line()
                        .absolute()
                        .h_full()
                        .left(relative(fraction(i)))
                        .ml(px(-1.))
                        .w(px(2.))
                        .bg(accent)
                        .justify_center()
                        .child(
                            div()
                                .absolute()
                                .rounded_full()
                                .h(px(17.))
                                .w(px(7.))
                                .cursor(gpui::CursorStyle::ResizeLeftRight)
                                .bg(c.surface)
                                .border_2()
                                .border_color(accent),
                        ),
                );
            }
        }
        let scope = self.t("整机", "System");
        let service = self.t("服务进程", "Services");
        let top_service = self.t("用量最高的服务进程", "Top service host");
        for (i, frame) in series.iter().enumerate() {
            let time = frame.at;
            let frame = frame.clone();
            overlay = overlay.child(
                div()
                    .id(("usage-point", i))
                    .flex_1()
                    .when(i == 0 || i + 1 == len, |v| v.flex_grow(0.5))
                    .hover(move |v| v.bg(accent.alpha(0.12)))
                    .when(self.hosts.drag.is_none(), |v| {
                        v.tooltip(move |w, cx| {
                            let label = if mem {
                                format!("{service} {}", memory(frame.totals.memory))
                            } else {
                                format!(
                                    "{scope} {}   ·   {service} {}",
                                    cpu(frame.system_cpu),
                                    cpu(frame.totals.cpu)
                                )
                            };
                            let field = if mem { Field::Memory } else { Field::Cpu };
                            let name = frame
                                .hosts
                                .iter()
                                .min_by(|a, b| a.compare(b, field, true))
                                .filter(|h| {
                                    if mem {
                                        h.usage.working_set.is_some()
                                    } else {
                                        h.usage.cpu_percent.is_some_and(|v| v > 0.)
                                    }
                                })
                                .and_then(Host::process)
                                .map(|p| format!("   ·   {top_service} {p}"))
                                .unwrap_or_default();
                            Tooltip::new(format!("{}   ·   {label}{name}", stamp(time)))
                                .build(w, cx)
                        })
                    }),
            );
        }
        overlay
            .cursor(gpui::CursorStyle::Crosshair)
            .on_prepaint(move |b, _, _| measure.set(b))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &gpui::MouseDownEvent, w, cx| {
                    s.focus.focus(w, cx);
                    let previous = if s.page == Page::Hosts {
                        s.hosts.review.as_ref()
                    } else {
                        None
                    };
                    s.hosts.drag = begin_drag(
                        series.clone(),
                        previous,
                        start.get(),
                        e.position,
                        e.modifiers.shift,
                    );
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |s, e: &gpui::MouseMoveEvent, _, cx| {
                if let Some(r) = &mut s.hosts.drag {
                    if e.pressed_button != Some(MouseButton::Left) {
                        s.hosts.drag = None;
                        cx.notify();
                    } else if r.select(nearest(slide.get(), len, e.position), true) {
                        cx.notify();
                    }
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |s, e: &gpui::MouseUpEvent, w, cx| {
                    if let Some(r) = &mut s.hosts.drag {
                        r.select(nearest(bounds.get(), len, e.position), true);
                        s.release_selection(metric, w, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |s, e: &gpui::MouseUpEvent, w, cx| {
                    if let Some(r) = &mut s.hosts.drag {
                        r.select(nearest(outside.get(), len, e.position), true);
                        s.release_selection(metric, w, cx);
                    }
                }),
            )
    }

    fn scrubber(&self, series: Series, peak: Option<usize>, cx: &Cx) -> Div {
        let c = self.c;
        let metric = self.hosts.measure;
        let mem = metric == Measure::ServiceMemory;
        let points: Vec<_> = series
            .iter()
            .map(|f| metric.value(f).map(|v| v as f32))
            .collect();
        let fg = chart_color(c, metric);
        let hi = points
            .iter()
            .flatten()
            .copied()
            .fold(0., f32::max)
            .max(0.01);
        let min = points.iter().flatten().copied().fold(hi, f32::min);
        let base = if mem {
            (min - (hi - min).max(15.) * 0.2).max(0.)
        } else {
            0.
        };
        let plot = canvas(
            |_, _, _| (),
            move |b, _, w, _| {
                let mut curve = PathBuilder::stroke(px(1.8));
                let mut previous: Option<Point<Pixels>> = None;
                let mut tip = None;
                for i in 0..=4 {
                    let x = b.left() + b.size.width * (i as f32 / 4.);
                    w.paint_quad(fill(
                        Bounds::new(point(x, b.top()), size(px(1.), b.size.height)),
                        c.line.alpha(0.6),
                    ));
                }
                for (i, v) in points.iter().enumerate() {
                    let Some(v) = v else {
                        previous = None;
                        continue;
                    };
                    let t = if points.len() > 1 {
                        i as f32 / (points.len() - 1) as f32
                    } else {
                        0.5
                    };
                    let p = point(
                        b.left() + b.size.width * t,
                        b.bottom()
                            - px(3.)
                            - (b.size.height - px(7.)) * ((*v - base) / (hi - base).max(0.001)),
                    );
                    if let Some(a) = previous {
                        let mut shade = PathBuilder::fill();
                        shade.move_to(a);
                        shade.line_to(p);
                        shade.line_to(point(p.x, b.bottom()));
                        shade.line_to(point(a.x, b.bottom()));
                        shade.close();
                        if let Ok(path) = shade.build() {
                            w.paint_path(path, fg.alpha(0.09));
                        }
                        curve.line_to(p);
                    } else {
                        curve.move_to(p);
                    }
                    if Some(i) == peak {
                        tip = Some(p);
                    }
                    previous = Some(p);
                }
                if let Ok(path) = curve.build() {
                    w.paint_path(path, fg);
                }
                if let Some(p) = tip {
                    for (r, fill_color) in [(6., fg.alpha(0.16)), (3., fg)] {
                        w.paint_quad(
                            fill(
                                Bounds::new(
                                    point(p.x - px(r), p.y - px(r)),
                                    size(px(r * 2.), px(r * 2.)),
                                ),
                                fill_color,
                            )
                            .corner_radii(px(r)),
                        );
                    }
                }
            },
        )
        .size_full();
        let start = series.first().map_or_else(String::new, |f| stamp(f.at));
        let end = series.last().map_or_else(String::new, |f| stamp(f.at));
        stack()
            .flex_1()
            .gap_1()
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(if self.short { 34. } else { 46. }))
                    .child(plot)
                    .child(self.sample_hits(series, metric, cx)),
            )
            .child(
                line()
                    .justify_between()
                    .child(text(start, 11., c.subtle))
                    .child(
                        text(
                            self.t(
                                "点选时刻  ·  拖选区间  ·  拖动端点或 Shift + ← → 调整",
                                "Click or drag  ·  Resize at either end or use Shift + ← →",
                            ),
                            11.,
                            c.muted,
                        )
                        .truncate(),
                    )
                    .child(text(end, 11., c.subtle)),
            )
    }

    // Comparing CPU scopes should keep the same rows, sorting and scroll.
    fn set_measure(&mut self, metric: Measure, entering: bool, cx: &mut Cx) -> bool {
        let memory = metric == Measure::ServiceMemory;
        let resort = entering || memory != (self.hosts.measure == Measure::ServiceMemory);
        self.hosts.measure = metric;
        if resort {
            self.hosts.table.update(cx, |state, _| {
                state.delegate_mut().sort = (if memory { 3 } else { 2 }, ColumnSort::Descending);
            });
        }
        resort
    }

    fn measure_button(&self, metric: Measure, value: String, cx: &Cx) -> gpui::Stateful<Div> {
        let c = self.c;
        let color = chart_color(c, metric);
        let selected = metric == self.hosts.measure;
        let (id, label, help) = match metric {
            Measure::SystemCpu => (
                "plot-system",
                self.t("整机 CPU", "System CPU"),
                self.t("查看所有应用、服务和 Windows 的 CPU 总占用。下方表格仍只列服务进程。",
                    "CPU used by apps, services and Windows. The table below lists service processes only."),
            ),
            Measure::ServiceCpu => (
                "plot-cpu",
                self.t("服务进程 CPU", "Service CPU"),
                self.t("查看可读取的服务进程占整机 CPU 的比例。共享进程只计一次。",
                    "CPU used by readable service processes as a share of total capacity. Shared hosts count once."),
            ),
            Measure::ServiceMemory => (
                "plot-memory",
                self.t("服务工作集", "Service memory"),
                self.t("查看服务进程的工作集合计。不同进程的共享内存可能重复计算。",
                    "Combined working set of service processes. Pages shared across different processes can be counted more than once."),
            ),
        };
        line()
            .id(id)
            .flex_1()
            .h(px(if self.short { 32. } else { 38. }))
            .px(px(if self.compact { 8. } else { 12. }))
            .gap(px(if self.compact { 5. } else { 8. }))
            .rounded(px(design::RADIUS_CONTROL))
            .border_1()
            .border_color(if selected { color.alpha(0.46) } else { c.line })
            .bg(if selected {
                color.alpha(0.085)
            } else {
                c.surface
            })
            .cursor_pointer()
            .hover(move |el| el.bg(color.alpha(0.13)))
            .active(|el| el.opacity(0.84))
            .child(dot(color))
            .child(text(label, 13., if selected { color } else { c.muted }).truncate())
            .child(spacer())
            .child(
                strong(
                    value,
                    if self.compact { 14. } else { 16. },
                    if selected { color } else { c.text },
                )
                .font_features(design::tabular())
                .whitespace_nowrap()
                .flex_shrink_0(),
            )
            .tooltip(move |w, cx| Tooltip::new(help).build(w, cx))
            .on_click(cx.listener(move |s, _, w, cx| {
                cx.stop_propagation();
                if s.hosts.measure == metric {
                    return;
                }
                if s.set_measure(metric, false, cx) {
                    s.sync_table(false, cx);
                    s.focus_host_row(false, cx);
                }
                s.focus.focus(w, cx);
                cx.notify();
            }))
    }

    pub(super) fn replay_bar(&self, cx: &Cx) -> Div {
        let c = self.c;
        let metric = self.hosts.measure;
        let series = self.displayed_samples();
        let choice = self.hosts.drag.as_ref().or(self.hosts.review.as_ref());
        let full = Review::new(series.clone(), 0).map(|mut v| {
            v.all();
            v
        });
        let peak = plot_peak(choice, full.as_ref(), metric);
        let row_h = px(if self.short { 32. } else { 38. });
        let side_w = px(if self.compact { 136. } else { 148. });
        let mut metrics = line().gap_2().w_full().h(row_h).children(
            [
                Measure::SystemCpu,
                Measure::ServiceCpu,
                Measure::ServiceMemory,
            ]
            .into_iter()
            .map(|m| self.measure_button(m, chart_value(m, choice, &series), cx)),
        );
        metrics = if let Some(review) = choice {
            let range = review.selected().len() > 1;
            metrics.child(
                stack()
                    .flex_shrink_0()
                    .items_end()
                    .w(side_w)
                    .child(strong(
                        if range {
                            self.t("区间均值", "Range mean")
                        } else {
                            self.t("所选时刻", "Selected time")
                        },
                        12.,
                        c.warn,
                    ))
                    .child(
                        text(dates(review.span()), 12., c.muted)
                            .font_features(design::tabular())
                            .whitespace_nowrap(),
                    ),
            )
        } else {
            metrics.child(
                self.button(
                    "inspect-cpu",
                    self.t("谁在占用 CPU", "CPU leaders"),
                    Some(I::Activity),
                    Tone::Selected,
                    cx,
                    |s, _, cx| s.inspect_cpu(cx),
                )
                .h(row_h)
                .w(side_w),
            )
        };
        let bar = stack()
            .gap(px(if self.short { 5. } else { 9. }))
            .flex_shrink_0()
            .px_3()
            .py_2()
            .bg(c.surface)
            .border_1()
            .border_color(c.line)
            .rounded(px(11.))
            .child(metrics);
        if choice.is_none() && !series.iter().any(|frame| metric.value(frame).is_some()) {
            let hint = if self.sample_error.is_some() {
                self.t("采样失败，等待重试", "Sampling failed. Waiting to retry.")
            } else if series.is_empty() {
                self.t("等待首次采样…", "Waiting for the first sample…")
            } else if series.len() == 1 && metric != Measure::ServiceMemory {
                self.t(
                    "正在测量 CPU，约 3 秒后显示首个读数",
                    "Measuring CPU. The first reading takes about 3 seconds.",
                )
            } else {
                self.t("暂无有效读数", "No valid readings available")
            };
            return bar.child(
                line()
                    .h(px(if self.short { 56. } else { 66. }))
                    .gap_2()
                    .justify_center()
                    .child(icon(I::Clock, 15., c.muted))
                    .child(text(hint, 13., c.muted)),
            );
        }
        let mut actions = stack().gap_1().flex_shrink_0().w(side_w);
        if let Some(all) = full {
            actions = actions.child(
                self.button(
                    "whole-history",
                    self.t("选中全段", "Full range"),
                    Some(I::ChartColumn),
                    Tone::Neutral,
                    cx,
                    move |s, w, cx| s.commit_review(all.clone(), metric, w, cx),
                )
                .h(px(26.)),
            );
        }
        if let Some(i) = peak
            && let Some(frame) = series.get(i)
        {
            let f = frame.clone();
            let label = display_value(metric, metric.value(&f));
            let caption = if metric == Measure::ServiceMemory && label.len() > 11 {
                self.t("查看峰值", "Peak").into()
            } else {
                format!("{}  {label}", self.t("峰值", "Peak"))
            };
            actions = actions.child(
                self.button(
                    "table-peak",
                    caption,
                    (!self.compact && metric != Measure::ServiceMemory).then_some(I::FileClock),
                    Tone::Selected,
                    cx,
                    move |s, w, cx| s.review_sample(f.clone(), metric, w, cx),
                )
                .h(px(26.)),
            );
        }
        bar.child(
            line()
                .gap_4()
                .child(self.scrubber(series, peak, cx))
                .child(actions),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series() -> Series {
        (0..5)
            .map(|i| {
                let mut f = Frame {
                    at: i * 3,
                    ..Default::default()
                };
                f.totals.cpu = Some(i as f32);
                Arc::new(f)
            })
            .collect()
    }

    #[test]
    fn paused_unknown_sample_never_inherits_newer_cpu_values() {
        let series: Series = Arc::from([
            Arc::new(Frame::default()),
            Arc::new(Frame {
                at: 3,
                system_cpu: Some(37.),
                ..Default::default()
            }),
        ]);
        let review = Review::new(series.clone(), 0).unwrap();
        assert_eq!(chart_value(Measure::SystemCpu, None, &series), "37.00%");
        assert_eq!(chart_value(Measure::SystemCpu, Some(&review), &series), "—");
        assert_eq!(chart_value(Measure::ServiceCpu, None, &series), "—");
        assert_eq!(chart_value(Measure::ServiceMemory, None, &series), "—");
        assert_eq!(display_value(Measure::ServiceCpu, Some(0.001)), "<0.01%");
        assert_eq!(display_value(Measure::ServiceMemory, Some(3.5)), "3.5 MiB");
    }

    #[test]
    fn dragging_either_handle_fixes_the_far_end_even_when_crossing_it() {
        let frames = series();
        let mut r = Review::new(frames.clone(), 3).unwrap();
        r.select(1, true);
        let bounds = Bounds::new(point(px(20.), px(7.)), size(px(400.), px(60.)));
        let drag = |x, to| {
            let mut next = begin_drag(
                frames.clone(),
                Some(&r),
                bounds,
                point(px(x), px(20.)),
                false,
            )
            .unwrap();
            next.select(to, true);
            next.indices()
        };
        assert_eq!(drag(123., 0), (0, 3));
        assert_eq!(drag(318., 4), (1, 4));
        assert_eq!(drag(120., 4), (3, 4));
        assert_eq!(drag(140., 2), (1, 2));
        assert_eq!(drag(220., 0), (0, 2));
    }

    #[test]
    fn peak_uses_the_range_or_the_whole_plot_when_inspecting_one_point() {
        let mut all = Review::new(series(), 0).unwrap();
        all.all();
        let mut chosen = all.clone();
        chosen.select(1, false);
        assert_eq!(
            plot_peak(Some(&chosen), Some(&all), Measure::ServiceCpu),
            Some(4)
        );
        chosen.select(3, true);
        assert_eq!(
            plot_peak(Some(&chosen), Some(&all), Measure::ServiceCpu),
            Some(3)
        );
        assert_eq!(
            plot_peak(Some(&chosen), Some(&all), Measure::ServiceMemory),
            None
        );
    }

    #[test]
    fn selection_tracks_the_closest_sample_and_clamps_at_both_edges() {
        let bounds = Bounds::new(point(px(20.), px(7.)), size(px(400.), px(60.)));
        let pick = |x, n| nearest(bounds, n, point(px(x), px(18.)));
        assert_eq!(pick(0., 5), 0);
        assert_eq!(pick(69., 5), 0);
        assert_eq!(pick(70., 5), 1);
        assert_eq!(pick(223., 5), 2);
        assert_eq!(pick(840., 5), 4);
        assert_eq!(pick(840., 1), 0);
    }
}
