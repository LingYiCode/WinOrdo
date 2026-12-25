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

fn plot_peak(choice: Option<&Review>, full: Option<&Review>, mem: bool) -> Option<usize> {
    choice
        .filter(|r| r.selected().len() > 1)
        .or(full)?
        .peak(mem)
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

fn reading(f: &Frame, mem: bool) -> Option<f32> {
    if mem {
        f.totals.memory.map(|m| m as f32 / 1048576.)
    } else {
        f.totals.cpu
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
        self.hosts.memory = mark.memory;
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
    fn commit_review(&mut self, review: Review, mem: bool, w: &mut Window, cx: &mut Cx) {
        let entering = self.page != Page::Hosts;
        if entering {
            self.hosts.shared_only = false;
        }
        if entering || self.hosts.memory != mem {
            self.hosts.table.update(cx, |state, _| {
                state.delegate_mut().sort = (if mem { 3 } else { 2 }, ColumnSort::Descending);
            });
        }
        self.hosts.memory = mem;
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
        mem: bool,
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
            self.commit_review(r, mem, w, cx);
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
            self.commit_review(r, self.hosts.memory, w, cx);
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

    fn release_selection(&mut self, mem: bool, w: &mut Window, cx: &mut Cx) {
        if let Some(r) = self.hosts.drag.take() {
            self.commit_review(r, mem, w, cx);
        }
    }

    pub(in crate::ui) fn sample_hits(&self, series: Series, mem: bool, cx: &Cx) -> Div {
        let len = series.len();
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let (measure, start, slide, outside) = (
            bounds.clone(),
            bounds.clone(),
            bounds.clone(),
            bounds.clone(),
        );
        let c = self.c;
        let accent = if mem { c.violet } else { c.accent };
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
        for (i, frame) in series.iter().enumerate() {
            let label = if mem {
                memory(frame.totals.memory)
            } else {
                cpu(frame.totals.cpu)
            };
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
                                .map(|p| format!("   ·   {p}"))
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
                        s.release_selection(mem, w, cx);
                        cx.stop_propagation();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(move |s, e: &gpui::MouseUpEvent, w, cx| {
                    if let Some(r) = &mut s.hosts.drag {
                        r.select(nearest(outside.get(), len, e.position), true);
                        s.release_selection(mem, w, cx);
                    }
                }),
            )
    }

    fn scrubber(&self, series: Series, peak: Option<usize>, cx: &Cx) -> Div {
        let c = self.c;
        let mem = self.hosts.memory;
        let points: Vec<_> = series.iter().map(|f| reading(f, mem)).collect();
        let fg = if mem { c.violet } else { c.accent };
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
                    .child(self.sample_hits(series, mem, cx)),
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

    pub(super) fn replay_bar(&self, cx: &Cx) -> Div {
        let c = self.c;
        let mem = self.hosts.memory;
        let series = self.displayed_samples();
        let choice = self.hosts.drag.as_ref().or(self.hosts.review.as_ref());
        let full = Review::new(series.clone(), 0).map(|mut v| {
            v.all();
            v
        });
        let peak = plot_peak(choice, full.as_ref(), mem);
        let metric = |id, label, memory| {
            self.button(
                id,
                label,
                None,
                if memory == mem {
                    Tone::Selected
                } else {
                    Tone::Quiet
                },
                cx,
                move |s, _, cx| {
                    if s.hosts.memory != memory {
                        s.hosts.memory = memory;
                        s.hosts.table.update(cx, |t, _| {
                            t.delegate_mut().sort =
                                (if memory { 3 } else { 2 }, ColumnSort::Descending)
                        });
                        s.sync_table(false, cx);
                        s.focus_host_row(false, cx);
                    }
                },
            )
            .h(px(25.))
        };
        let mut data = stack()
            .gap_1()
            .w(px(if self.compact { 130. } else { 166. }))
            .flex_shrink_0()
            .child(
                line()
                    .gap_1()
                    .child(metric("plot-cpu", "CPU", false))
                    .child(metric("plot-memory", self.t("内存", "Memory"), true)),
            );
        let value = if let Some(r) = choice {
            dates(r.span())
        } else {
            self.t("全部服务宿主", "All service hosts").to_string()
        };
        data = data.child(text(value, 12., c.muted).truncate().pl_1());
        let mut actions = stack().gap_1().flex_shrink_0();
        if let Some(all) = full {
            actions = actions.child(
                self.button(
                    "whole-history",
                    self.t("选中全段", "Full range"),
                    Some(I::ChartColumn),
                    Tone::Neutral,
                    cx,
                    move |s, w, cx| s.commit_review(all.clone(), mem, w, cx),
                )
                .h(px(26.)),
            );
        }
        if let Some(i) = peak
            && let Some(frame) = series.get(i)
        {
            let f = frame.clone();
            let label = if mem {
                memory(f.totals.memory)
            } else {
                cpu(f.totals.cpu)
            };
            let caption = if self.compact {
                self.t("查看峰值", "Peak").into()
            } else {
                format!("{}  {label}", self.t("峰值", "Peak"))
            };
            actions = actions.child(
                self.button(
                    "table-peak",
                    caption,
                    Some(I::FileClock),
                    Tone::Selected,
                    cx,
                    move |s, w, cx| s.review_sample(f.clone(), mem, w, cx),
                )
                .h(px(26.)),
            );
        }
        line()
            .gap_4()
            .flex_shrink_0()
            .px_3()
            .py_2()
            .bg(c.surface)
            .border_1()
            .border_color(c.line)
            .rounded(px(11.))
            .child(data)
            .child(if series.is_empty() {
                line().flex_1().justify_center().child(text(
                    self.t("等待首次采样…", "Waiting for samples…"),
                    13.,
                    c.muted,
                ))
            } else {
                self.scrubber(series, peak, cx)
            })
            .child(actions)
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
        assert_eq!(plot_peak(Some(&chosen), Some(&all), false), Some(4));
        chosen.select(3, true);
        assert_eq!(plot_peak(Some(&chosen), Some(&all), false), Some(3));
        assert_eq!(plot_peak(Some(&chosen), Some(&all), true), None);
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
