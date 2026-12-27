use super::*;
use chrono::{Datelike, Days, Months, TimeZone, Timelike};
use gpui::{AnyElement, canvas, point, uniform_list};
use gpui_kit::{
    base::ElementExt,
    component::{scroll::Scrollbar, tooltip::Tooltip},
};
use std::{cell::Cell, collections::BTreeMap, rc::Rc};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Mode {
    Day,
    Week,
    Month,
}

// One stripe per local hour. A failure stays visible even if the same hour
// contains subsequent runs, including a repeated hour on a DST boundary.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Hour {
    #[default]
    Empty,
    Planned,
    Recorded,
    Failed,
}

#[derive(Clone, Copy, Default)]
struct DayActivity {
    hours: [Hour; 24],
    runs: usize,
    planned: usize,
    failed: usize,
}

fn run_unit(count: usize) -> &'static str {
    if count == 1 { "run" } else { "runs" }
}

impl DayActivity {
    fn add(&mut self, hour: usize, run: &Occurrence) {
        self.runs += 1;
        let kind = if run.failed {
            self.failed += 1;
            Hour::Failed
        } else if run.planned {
            self.planned += 1;
            Hour::Planned
        } else {
            Hour::Recorded
        };
        self.hours[hour] = self.hours[hour].max(kind);
    }

    fn tooltip(self, day: NaiveDate, english: bool) -> String {
        if english {
            format!(
                "{day} · {} {} · {} planned · {} failed",
                self.runs,
                run_unit(self.runs),
                self.planned,
                self.failed
            )
        } else {
            format!(
                "{day} · 共 {} 项 · 预计 {} 项 · 失败 {} 项",
                self.runs, self.planned, self.failed
            )
        }
    }

    fn daily_total(self) -> Option<(String, Hour)> {
        if self.runs == 0 {
            return None;
        }
        let kind = if self.failed > 0 {
            Hour::Failed
        } else if self.planned == self.runs {
            Hour::Planned
        } else {
            Hour::Recorded
        };
        // The tooltip and accessible label always give the exact counts.
        let count = if self.runs > 999 {
            "999+".to_owned()
        } else {
            self.runs.to_string()
        };
        Some((count, kind))
    }
}

#[derive(Clone, Copy)]
struct GridSize {
    padding: f32,
    heading: f32,
    gap: f32,
    daily: bool,
}

impl GridSize {
    const NORMAL: Self = Self {
        padding: 10.,
        heading: 26.,
        gap: 4.,
        daily: false,
    };
    const SHORT: Self = Self {
        padding: 6.,
        heading: 21.,
        gap: 2.,
        daily: false,
    };
    const DAILY: Self = Self {
        padding: 4.,
        heading: 17.,
        gap: 1.,
        daily: true,
    };

    fn row_height(self, height: f32, weeks: u64) -> f32 {
        // Each week follows a divider, with a gap on either side.
        (height - 2. - 2. * self.padding - self.heading) / weeks as f32 - 1. - 2. * self.gap
    }

    fn short_month(height: f32, weeks: u64) -> Self {
        // Two borders, vertical padding, date, count, gap and hourly strip.
        let hourly = 2. + 6. + 13. + design::LEADING + 14. + 2. + 5.;
        if Self::SHORT.row_height(height, weeks) < hourly {
            Self::DAILY
        } else {
            Self::SHORT
        }
    }
}

fn period_days(first: NaiveDate, day: NaiveDate, mode: Mode) -> u64 {
    match mode {
        Mode::Day => 1,
        Mode::Week => 7,
        Mode::Month => {
            let next = day.with_day(1).unwrap() + Months::new(1);
            ((next - first).num_days() as u64).div_ceil(7) * 7
        }
    }
}

fn shift_date(date: NaiveDate, mode: Mode, forward: bool) -> Option<NaiveDate> {
    let next = match (mode, forward) {
        (Mode::Day, true) => date.succ_opt(),
        (Mode::Day, false) => date.pred_opt(),
        (Mode::Week, true) => date.checked_add_days(Days::new(7)),
        (Mode::Week, false) => date.checked_sub_days(Days::new(7)),
        (Mode::Month, true) => date.checked_add_months(Months::new(1)),
        (Mode::Month, false) => date.checked_sub_months(Months::new(1)),
    };
    next.filter(|d| (1970..=9998).contains(&d.year()))
}

#[derive(Default)]
struct AgendaSummary {
    planned: Option<usize>,
    collision: Option<usize>,
    minutes: usize,
    frequent: Option<(String, usize)>,
}

impl AgendaSummary {
    fn new(events: &[Occurrence], agenda: &[usize], collisions: &BTreeSet<i64>) -> Self {
        let mut result = Self::default();
        let mut counts = BTreeMap::<&str, usize>::new();
        let mut last_collision = None;
        for (index, &id) in agenda.iter().enumerate() {
            let run = &events[id];
            *counts.entry(&run.path).or_default() += 1;
            if run.planned {
                result.planned.get_or_insert(index);
            }
            let minute = run.at.div_euclid(60);
            // analysis::calendar returns runs ordered by start time.
            if last_collision != Some(minute) && collisions.contains(&minute) {
                last_collision = Some(minute);
                result.collision.get_or_insert(index);
                result.minutes += 1;
            }
        }
        if let Some((path, n)) = counts.into_iter().max_by_key(|(_, n)| *n)
            && n > 1
        {
            result.frequent = Some((path.rsplit('\\').next().unwrap_or(path).to_owned(), n));
        }
        result
    }
}

pub(super) struct Calendar {
    mode: Mode,
    day: NaiveDate,
    range: Option<(i64, i64)>,
    generation: u64,
    pending: bool,
    events: Vec<Occurrence>,
    collisions: BTreeSet<i64>,
    counts: BTreeMap<NaiveDate, DayActivity>,
    agenda: Vec<usize>,
    summary: AgendaSummary,
    note: Option<String>,
    scroll: UniformListScrollHandle,
    month_height: Rc<Cell<f32>>,
}
impl Default for Calendar {
    fn default() -> Self {
        Self {
            mode: Mode::Month,
            day: Local::now().date_naive(),
            range: None,
            generation: 0,
            pending: false,
            events: vec![],
            collisions: BTreeSet::new(),
            counts: BTreeMap::new(),
            agenda: vec![],
            summary: AgendaSummary::default(),
            note: None,
            scroll: UniformListScrollHandle::new(),
            month_height: Rc::default(),
        }
    }
}
impl Calendar {
    pub(super) fn invalidate(&mut self) {
        self.range = None;
        self.generation += 1;
        self.pending = false;
    }
    fn first(&self) -> NaiveDate {
        let day = if self.mode == Mode::Month {
            self.day.with_day(1).unwrap()
        } else {
            self.day
        };
        if self.mode == Mode::Day {
            day
        } else {
            day - Days::new(day.weekday().num_days_from_monday() as u64)
        }
    }
    fn bounds(&self) -> (i64, i64) {
        let anchor = self.first();
        let length = period_days(anchor, self.day, self.mode);
        let local = |d: NaiveDate| {
            let time = d.and_hms_opt(0, 0, 0).unwrap();
            Local
                .from_local_datetime(&time)
                .earliest()
                .map(|v| v.timestamp())
                .unwrap_or(time.and_utc().timestamp())
        };
        (local(anchor), local(anchor + Days::new(length)))
    }
    fn update(&mut self, events: Vec<Occurrence>) {
        self.collisions = analysis::conflicts(&events);
        self.counts.clear();
        for row in &events {
            let Some(t) = local_time(row.at) else {
                continue;
            };
            self.counts
                .entry(t.date_naive())
                .or_default()
                .add(t.hour() as usize, row);
        }
        self.events = events;
        self.select_day(self.day);
    }
    fn select_day(&mut self, date: NaiveDate) {
        self.day = date;
        self.agenda = self
            .events
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                self.mode == Mode::Week || local_time(e.at).is_some_and(|t| t.date_naive() == date)
            })
            .map(|(index, _)| index)
            .collect();
        self.summary = AgendaSummary::new(&self.events, &self.agenda, &self.collisions);
        let start = if self.mode == Mode::Week {
            self.agenda
                .iter()
                .position(|&i| {
                    local_time(self.events[i].at).is_some_and(|t| t.date_naive() == date)
                })
                .unwrap_or_default()
        } else {
            0
        };
        self.scroll
            .scroll_to_item_strict(start, ScrollStrategy::Top);
    }

    fn period_label(&self, english: bool) -> String {
        match self.mode {
            Mode::Month => self
                .day
                .format(if english { "%B %Y" } else { "%Y 年 %-m 月" })
                .to_string(),
            Mode::Week => {
                let start = self.first();
                let end = start + Days::new(6);
                let format = if start.year() == end.year() {
                    "%m-%d"
                } else {
                    "%Y-%m-%d"
                };
                format!("{} – {}", start.format("%Y-%m-%d"), end.format(format))
            }
            Mode::Day => self.day.format("%Y-%m-%d").to_string(),
        }
    }
}

impl Shell {
    pub(super) fn plan_calendar(&mut self, cx: &Cx) {
        let (from, to) = self.calendar.bounds();
        if self.calendar.range == Some((from, to)) {
            self.calendar.select_day(self.calendar.day);
            return;
        }
        self.calendar.generation += 1;
        let ticket = self.calendar.generation;
        self.calendar.range = Some((from, to));
        self.calendar.note = None;
        self.calendar.pending = false;
        self.calendar
            .update(analysis::calendar(&self.data, &[], from, to));
        let now = Local::now().timestamp();
        if to <= now || self.data.tasks.is_empty() {
            return;
        }
        let paths = self
            .data
            .tasks
            .iter()
            .filter(|t| {
                t.enabled == Some(true)
                    && t.triggers.iter().any(|tr| {
                        tr.enabled && matches!(tr.kind.as_str(), "CalendarTrigger" | "TimeTrigger")
                    })
            })
            .map(|t| t.path.clone())
            .collect::<Vec<_>>();
        self.calendar.pending = true;
        self.job(
            cx,
            move || native::tasks::runs(&paths, from.max(now), to),
            move |s, result, _| {
                if ticket != s.calendar.generation {
                    return;
                }
                s.calendar.pending = false;
                match result {
                    Ok(schedule) => {
                        if schedule.unavailable + schedule.limited > 0 {
                            s.calendar.note = Some(format!(
                                "{} {} · {} {}",
                                s.t("无法读取", "Unavailable"),
                                schedule.unavailable,
                                s.t("预测不完整", "truncated"),
                                schedule.limited
                            ));
                        }
                        s.calendar
                            .update(analysis::calendar(&s.data, &schedule.rows, from, to));
                    }
                    Err(e) => s.calendar.note = Some(format!("{e:#}")),
                }
            },
        );
    }

    fn calendar_move(&mut self, mode: Mode, forward: bool, cx: &Cx) {
        if let Some(day) = shift_date(self.calendar.day, mode, forward) {
            self.calendar.day = day;
            self.plan_calendar(cx);
        }
    }

    fn calendar_today(&mut self, cx: &Cx) {
        self.calendar.day = Local::now().date_naive();
        self.plan_calendar(cx);
    }

    pub(super) fn calendar_key(
        &mut self,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        if key.modifiers.control
            || key.modifiers.alt
            || key.modifiers.shift
            || key.modifiers.platform
            || self.search.focus_handle(cx).is_focused(w)
        {
            return false;
        }
        match key.key.as_str() {
            "left" | "right" => self.calendar_move(Mode::Day, key.key == "right", cx),
            "up" | "down" => self.calendar_move(Mode::Week, key.key == "down", cx),
            "pageup" | "pagedown" => {
                self.calendar_move(self.calendar.mode, key.key == "pagedown", cx)
            }
            "home" => self.calendar_today(cx),
            _ => return false,
        }
        self.focus.focus(w, cx);
        true
    }

    pub(super) fn calendar_tools(&self, cx: &Cx) -> Vec<AnyElement> {
        let c = self.c;
        let arrow = |forward: bool, hint: &'static str| {
            self.button(
                if forward { "next" } else { "prev" },
                "",
                Some(if forward {
                    I::ChevronRight
                } else {
                    I::ChevronLeft
                }),
                Tone::Quiet,
                cx,
                move |s, _, cx| s.calendar_move(s.calendar.mode, forward, cx),
            )
            .focusable()
            .tab_stop(true)
            .aria_label(hint)
            .tooltip(move |w, cx| Tooltip::new(hint).build(w, cx))
        };
        let navigation = line()
            .bg(c.surface)
            .rounded(px(design::RADIUS_CONTROL))
            .border_1()
            .border_color(c.line)
            .child(arrow(
                false,
                self.t("上一时段 · Page Up", "Previous period · Page Up"),
            ))
            .child(
                self.button(
                    "today",
                    self.t("今天", "Today"),
                    None,
                    Tone::Quiet,
                    cx,
                    |s, _, cx| s.calendar_today(cx),
                )
                .focusable()
                .tab_stop(true),
            )
            .child(arrow(
                true,
                self.t("下一时段 · Page Down", "Next period · Page Down"),
            ));
        vec![
            strong(self.calendar.period_label(self.en()), 15., c.text)
                .font_features(design::tabular())
                .whitespace_nowrap()
                .into_any_element(),
            navigation.into_any_element(),
            self.segments(
                "calendar-granularity",
                [
                    self.t("日", "Day"),
                    self.t("周", "Week"),
                    self.t("月", "Month"),
                ],
                self.calendar.mode as usize,
                cx,
                |s, i, _, cx| {
                    s.calendar.mode = [Mode::Day, Mode::Week, Mode::Month][i];
                    s.plan_calendar(cx);
                },
            )
            .into_any_element(),
        ]
    }

    fn hour_strip(&self, activity: DayActivity) -> Div {
        let c = self.c;
        div().w_full().h(px(5.)).flex_shrink_0().child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let width = bounds.size.width / 24.;
                    for (i, slot) in activity.hours.iter().enumerate() {
                        let color = match slot {
                            Hour::Empty => c.line.alpha(0.7),
                            Hour::Recorded => c.good,
                            Hour::Planned => c.accent.alpha(0.57),
                            Hour::Failed => c.bad,
                        };
                        let x = bounds.origin.x + width * i as f32;
                        let strip = Bounds::new(
                            point(x, bounds.origin.y),
                            size((width - px(0.8)).max(px(1.)), bounds.size.height),
                        );
                        window.paint_quad(gpui::fill(strip, color).corner_radii(px(1.)));
                    }
                },
            )
            .size_full(),
        )
    }

    fn calendar_grid(&self, sizing: GridSize, cx: &Cx) -> Div {
        let cal = &self.calendar;
        let c = self.c;
        let today = Local::now().date_naive();
        let tight = self.short && cal.mode == Mode::Month;
        let spacing = sizing.gap;
        let first = cal.first();
        let weeks = period_days(first, cal.day, cal.mode) / 7;
        let labels = if self.en() {
            ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        } else {
            ["一", "二", "三", "四", "五", "六", "日"]
        };
        let headings = line()
            .gap(px(2. * spacing + 1.))
            .h(px(sizing.heading))
            .flex_shrink_0()
            .children(labels.into_iter().map(|label| {
                text(label, design::CAPTION, c.muted)
                    .when(sizing.daily, |el| el.line_height(px(sizing.heading)))
                    .text_center()
                    .flex_1()
            }));
        let mut grid = self
            .panel()
            .p(px(sizing.padding))
            .gap(px(spacing))
            .overflow_hidden()
            .child(headings);
        for week in 0..weeks {
            grid = grid.child(self.divider());
            let mut row = line().items_stretch().flex_1().min_h_0().gap(px(spacing));
            for col in 0..7 {
                let i = week * 7 + col;
                let day = first + Days::new(i);
                let selected = day == cal.day;
                let outside = day.month() != cal.day.month() && cal.mode == Mode::Month;
                let activity = cal.counts.get(&day).copied().unwrap_or_default();
                let number = if cal.mode == Mode::Week {
                    day.format("%m/%d").to_string()
                } else {
                    day.day().to_string()
                };
                let ink = if today == day || selected {
                    c.accent
                } else if outside {
                    c.subtle
                } else {
                    c.text
                };
                let tip = activity.tooltip(day, self.en());
                let date = line()
                    .gap(px(if sizing.daily { 2. } else { 3. }))
                    .child(
                        strong(number, 13., ink)
                            .when(sizing.daily, |el| el.line_height(px(15.)))
                            .font_features(design::tabular())
                            .whitespace_nowrap(),
                    )
                    .when(day == today, |s| {
                        s.child(dot(c.accent).when(sizing.daily, |el| el.size(px(4.))))
                    })
                    .when(sizing.daily, |el| {
                        el.flex_1()
                            .when_some(activity.daily_total(), |el, (count, kind)| {
                                let failed = kind == Hour::Failed;
                                el.child(spacer()).child(
                                    line()
                                        .gap(px(1.))
                                        .flex_shrink_0()
                                        .when(failed, |el| {
                                            el.child(icon(I::CircleAlert, 11., c.bad))
                                        })
                                        .when(kind == Hour::Planned, |el| {
                                            el.child(icon(I::Clock, 11., c.accent))
                                        })
                                        .child(
                                            text(
                                                count,
                                                if activity.runs > 999 {
                                                    11.
                                                } else {
                                                    design::CAPTION
                                                },
                                                if failed { c.bad } else { c.muted },
                                            )
                                            .font_features(design::tabular())
                                            .line_height(px(15.))
                                            .whitespace_nowrap(),
                                        ),
                                )
                            })
                    });
                let cell = stack()
                    .id(("day", i as usize))
                    .role(gpui::Role::Button)
                    .aria_label(tip.clone())
                    .aria_selected(selected)
                    .focusable()
                    .tab_stop(selected)
                    .flex_1()
                    .justify_between()
                    .rounded(px(design::RADIUS_CONTROL))
                    .border_1()
                    .border_color(if selected {
                        c.accent
                    } else {
                        gpui::transparent_black()
                    })
                    .focus_visible(move |s| s.border_color(c.accent))
                    .when(selected, |s| s.bg(c.tint))
                    .when(!selected && col > 4, |s| s.bg(c.bg.alpha(0.58)))
                    .px(px(if self.compact { 4. } else { 7. }))
                    .py(px(if tight { 3. } else { 6. }))
                    .when(sizing.daily, |s| s.py(px(0.)).px(px(2.)))
                    .overflow_hidden()
                    .child(date)
                    .when(!sizing.daily && activity.runs > 0, |s| {
                        let unit = self.t("次", run_unit(activity.runs));
                        let color = if activity.failed > 0 { c.bad } else { c.muted };
                        s.child(
                            stack()
                                .gap(px(2.))
                                .child(
                                    text(
                                        format!("{} {unit}", activity.runs),
                                        design::CAPTION,
                                        color,
                                    )
                                    .font_features(design::tabular())
                                    .line_height(px(if tight { 14. } else { 17. }))
                                    .truncate(),
                                )
                                .child(self.hour_strip(activity)),
                        )
                    })
                    .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                    .when((1970..=9998).contains(&day.year()), |s| {
                        s.cursor_pointer()
                            .hover(move |v| v.bg(if selected { c.highlight } else { c.hover }))
                            .active(|v| v.opacity(0.82))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.calendar.day = day;
                                if s.calendar.mode == Mode::Week {
                                    s.calendar.mode = Mode::Day;
                                }
                                s.plan_calendar(cx);
                                s.focus.focus(w, cx);
                                cx.notify();
                            }))
                    });
                if col > 0 {
                    row = row.child(
                        div()
                            .w(px(1.))
                            .my_1()
                            .flex_shrink_0()
                            .bg(c.line.alpha(0.52)),
                    );
                }
                row = row.child(cell);
            }
            grid = grid.child(row);
        }
        grid
    }

    fn agenda(&self, cx: &Cx) -> Div {
        let cal = &self.calendar;
        let c = self.c;
        let heading = match cal.mode {
            Mode::Month => cal.day.format("%Y-%m-%d").to_string(),
            Mode::Week => self.t("周安排", "Week agenda").to_owned(),
            Mode::Day => self.t("当日安排", "Day agenda").to_owned(),
        };
        let summary = &cal.summary;
        let count = cal.agenda.len();
        let mut panel = self
            .panel()
            .p(px(if self.short { 10. } else { 13. }))
            .flex_1()
            .gap(px(if self.short { 5. } else { 8. }))
            .child(
                line()
                    .justify_between()
                    .child(strong(heading, 15., c.text).font_features(design::tabular()))
                    .child(text(
                        format!("{count} {}", self.t("项", run_unit(count))),
                        design::CAPTION,
                        c.muted,
                    )),
            );
        if summary.collision.is_some() || summary.planned.is_some() {
            let mut jumps = line().gap_1().flex_shrink_0();
            if let Some(index) = summary.planned {
                let at = cal.events[cal.agenda[index]].at;
                let label = timestamp(
                    Some(at),
                    if cal.mode == Mode::Week {
                        "%m-%d %H:%M"
                    } else {
                        "%H:%M"
                    },
                );
                let tip = self.t("定位首个预计执行的任务", "Jump to the first planned run");
                jumps = jumps.child(
                    self.button(
                        "first-planned",
                        label,
                        Some(I::Clock),
                        Tone::Selected,
                        cx,
                        move |s, _, _| {
                            s.calendar
                                .scroll
                                .scroll_to_item_strict(index, ScrollStrategy::Top)
                        },
                    )
                    .h(px(26.))
                    .focusable()
                    .tab_stop(true)
                    .aria_label(tip)
                    .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx)),
                );
            }
            if let Some(index) = summary.collision {
                let tip = self.t(
                    "定位首个同分钟多任务的时段，可能存在冲突",
                    "Jump to the first minute with multiple tasks",
                );
                let label = format!(
                    "{} {}",
                    self.t("同分钟启动", "Busy minutes"),
                    summary.minutes
                );
                jumps = jumps.child(
                    self.button(
                        "first-collision",
                        label,
                        Some(I::TriangleAlert),
                        Tone::Quiet,
                        cx,
                        move |s, _, _| {
                            s.calendar
                                .scroll
                                .scroll_to_item_strict(index, ScrollStrategy::Top)
                        },
                    )
                    .h(px(26.))
                    .px(px(5.))
                    .focusable()
                    .tab_stop(true)
                    .aria_label(tip)
                    .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx)),
                );
            }
            panel = panel.child(jumps);
        }
        if let Some((name, n)) = &summary.frequent {
            panel = panel.child(
                text(
                    format!("{}  {n} × {name}", self.t("最频繁", "Most frequent")),
                    design::CAPTION,
                    c.muted,
                )
                .truncate(),
            );
        }
        panel = panel.child(self.divider());
        if cal.agenda.is_empty() {
            return panel
                .child(self.empty(self.t("该时段没有可用记录", "No records in this period")));
        }
        panel.child(
            div()
                .flex_1()
                .relative()
                .min_h_0()
                .child(
                    uniform_list(
                        "agenda",
                        cal.agenda.len(),
                        cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|i| {
                                    let o = &s.calendar.events[s.calendar.agenda[i]];
                                    let day = timestamp(
                                        Some(o.at),
                                        if s.calendar.mode == Mode::Week {
                                            "%m-%d %H:%M"
                                        } else {
                                            "%H:%M:%S"
                                        },
                                    );
                                    let target = Target::Task(o.path.clone());
                                    let (label, color) = if o.failed {
                                        (s.t("失败", "Failed"), c.bad)
                                    } else if o.planned {
                                        (s.t("预计", "Planned"), c.accent)
                                    } else {
                                        (s.t("已记录", "Observed"), c.good)
                                    };
                                    let collision =
                                        s.calendar.collisions.contains(&o.at.div_euclid(60));
                                    let name =
                                        o.path.rsplit('\\').next().unwrap_or_default().to_owned();
                                    let title = format!("{day} · {label} · {}", o.path);
                                    let stamp = text(day, design::CAPTION, c.muted)
                                        .font_features(design::tabular())
                                        .whitespace_nowrap();
                                    let status =
                                        text(label, design::CAPTION, color).flex_shrink_0();
                                    let details = line()
                                        .gap_2()
                                        .child(dot(color))
                                        .child(stamp)
                                        .when(collision, |el| {
                                            el.child(icon(I::TriangleAlert, 13., c.warn))
                                        });
                                    let name = text(name, design::BODY, c.text).truncate();
                                    let compact = s.calendar.mode == Mode::Month;
                                    stack()
                                        .id(("run", i))
                                        .w_full()
                                        .role(gpui::Role::Button)
                                        .aria_label(title.clone())
                                        .h(px(if compact { 53. } else { 39. }))
                                        .px_2()
                                        .justify_center()
                                        .cursor_pointer()
                                        .rounded_md()
                                        .hover(move |el| el.bg(c.hover))
                                        .active(|v| v.opacity(0.82))
                                        .tooltip(move |w, cx| {
                                            Tooltip::new(title.clone()).build(w, cx)
                                        })
                                        .child(if compact {
                                            stack()
                                                .w_full()
                                                .child(
                                                    details.w_full().child(spacer()).child(status),
                                                )
                                                .child(name.w_full())
                                        } else {
                                            line()
                                                .gap_3()
                                                .child(details.w(px(
                                                    if s.calendar.mode == Mode::Week {
                                                        134.
                                                    } else {
                                                        98.
                                                    },
                                                )))
                                                .child(name.flex_1())
                                                .child(status)
                                        })
                                        .on_click(cx.listener(move |s, _, w, cx| {
                                            s.jump(target.clone(), w, cx)
                                        }))
                                })
                                .collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&cal.scroll)
                    .size_full(),
                )
                .child(Scrollbar::vertical(&cal.scroll).viewport_from_layout()),
        )
    }

    pub(super) fn calendar_view(&self, cx: &Cx) -> Div {
        let c = self.c;
        let cal = &self.calendar;
        let weeks = period_days(cal.first(), cal.day, cal.mode) / 7;
        let tight = self.short && cal.mode == Mode::Month;
        let sizing = if tight {
            GridSize::short_month(cal.month_height.get(), weeks)
        } else {
            GridSize::NORMAL
        };
        let mut footer = line().gap_2().flex_shrink_0();
        if sizing.daily {
            footer = footer.child(text(
                self.t("每日总数", "Daily total"),
                design::CAPTION,
                c.muted,
            ));
            for (label, glyph, color) in [
                (self.t("仅预计", "Planned only"), I::Clock, c.accent),
                (self.t("有失败", "Has failures"), I::CircleAlert, c.bad),
            ] {
                footer = footer.child(line().gap_1().child(icon(glyph, 13., color)).child(text(
                    label,
                    design::CAPTION,
                    c.muted,
                )));
            }
            footer = footer.child(spacer());
        } else if cal.mode != Mode::Day {
            footer = footer.child(text(
                self.t("每格 1 小时", "1 block = 1 h"),
                design::CAPTION,
                c.muted,
            ));
            for (label, color) in [
                (self.t("已记录", "Observed"), c.good),
                (self.t("预计", "Planned"), c.accent),
                (self.t("失败", "Failed"), c.bad),
            ] {
                footer = footer.child(line().gap_1().child(dot(color)).child(text(
                    label,
                    design::CAPTION,
                    c.muted,
                )));
            }
            footer = footer.child(spacer());
        }
        let (message, color) =
            if let Some(note) = &cal.note {
                (note.clone(), c.warn)
            } else if cal.pending {
                (self.t("读取计划中…", "Loading schedule…").into(), c.muted)
            } else {
                (self.t(
                "预计时间受电源、登录及触发条件影响，历史仅含可读记录。",
                "Power, sign-in and triggers affect plans. History shows available runs only.",
            ).into(), c.muted)
            };
        footer = footer.child(
            text(message.clone(), design::CAPTION, color)
                .truncate()
                .id("calendar-note")
                .tooltip(move |w, cx| Tooltip::new(message.clone()).build(w, cx)),
        );
        let content = match cal.mode {
            Mode::Day => self.agenda(cx),
            Mode::Week => stack()
                .flex_1()
                .gap_3()
                .child(self.calendar_grid(sizing, cx).h(px(108.)).flex_shrink_0())
                .child(self.agenda(cx)),
            Mode::Month => line()
                .items_stretch()
                .min_h_0()
                .flex_1()
                .gap_3()
                .when(tight, |el| {
                    let height = cal.month_height.clone();
                    el.on_prepaint(move |bounds, window, _| {
                        let actual = f32::from(bounds.size.height);
                        height.set(actual);
                        if GridSize::short_month(actual, weeks).daily != sizing.daily {
                            window.request_animation_frame();
                        }
                    })
                })
                .child(self.calendar_grid(sizing, cx).flex_1())
                .child(
                    stack()
                        .w(px(if self.compact { 260. } else { 300. }))
                        .child(self.agenda(cx)),
                ),
        };
        stack()
            .gap(px(if self.short { 7. } else { 12. }))
            .flex_1()
            .child(content)
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn month_grid_and_query_cover_only_complete_visible_weeks() {
        for (year, month, days) in [(2021, 2, 28), (2024, 2, 35), (2025, 3, 42)] {
            let calendar = Calendar {
                day: date(year, month, 15),
                ..Calendar::default()
            };
            let start = calendar.first();
            assert_eq!(start.weekday(), chrono::Weekday::Mon);
            assert_eq!(period_days(start, calendar.day, Mode::Month), days);
            assert_eq!(period_days(start, calendar.day, Mode::Week), 7);
            assert_eq!(period_days(start, calendar.day, Mode::Day), 1);
        }
    }

    #[test]
    fn calendar_navigation_respects_leap_months_years_and_date_limits() {
        let jan = date(2024, 1, 31);
        assert_eq!(shift_date(jan, Mode::Month, true), Some(date(2024, 2, 29)));
        assert_eq!(shift_date(jan, Mode::Week, false), Some(date(2024, 1, 24)));
        assert_eq!(shift_date(date(1970, 1, 1), Mode::Day, false), None);
        assert_eq!(shift_date(date(9998, 12, 1), Mode::Month, true), None);
        let weeks = Calendar {
            mode: Mode::Week,
            day: date(2025, 1, 1),
            ..Calendar::default()
        };
        assert_eq!(weeks.period_label(true), "2024-12-30 – 2025-01-05");
    }

    fn run(at: i64, path: &str, planned: bool, failed: bool) -> Occurrence {
        Occurrence {
            at,
            path: path.into(),
            planned,
            failed,
        }
    }

    #[test]
    fn calendar_counts_use_singular_only_for_one_run() {
        let day = date(2026, 11, 27);
        for (runs, unit) in [(0, "runs"), (1, "run"), (2, "runs")] {
            let activity = DayActivity {
                runs,
                planned: runs,
                ..DayActivity::default()
            };
            assert_eq!(run_unit(runs), unit);
            assert_eq!(
                activity.tooltip(day, true),
                format!("2026-11-27 · {runs} {unit} · {runs} planned · 0 failed")
            );
            assert_eq!(
                activity.tooltip(day, false),
                format!("2026-11-27 · 共 {runs} 项 · 预计 {runs} 项 · 失败 0 项")
            );
        }
    }

    #[test]
    fn short_months_keep_daily_totals_visible_until_hourly_strips_fit() {
        // Month panel heights at 780×370, 805×396 and 863×428.
        for height in [149., 175., 207.] {
            for weeks in [5, 6] {
                let grid = GridSize::short_month(height, weeks);
                assert!(grid.daily);
                assert!(grid.row_height(height, weeks) >= 15. + 2.);
            }
        }
        assert!(!GridSize::short_month(320., 5).daily);
        assert!(GridSize::short_month(320., 6).daily);
        assert!(!GridSize::short_month(369., 6).daily);
    }

    #[test]
    fn daily_totals_mark_plans_and_keep_failures_visible_among_other_runs() {
        let mut activity = DayActivity::default();
        assert_eq!(activity.daily_total(), None);
        activity.add(8, &run(0, "backup", true, false));
        assert_eq!(activity.daily_total(), Some(("1".into(), Hour::Planned)));
        activity.add(7, &run(0, "audit", false, false));
        assert_eq!(activity.daily_total(), Some(("2".into(), Hour::Recorded)));
        activity.add(7, &run(0, "sync", false, true));
        assert_eq!(activity.daily_total(), Some(("3".into(), Hour::Failed)));
        activity.runs = 1000;
        assert_eq!(activity.daily_total(), Some(("999+".into(), Hour::Failed)));
        assert_eq!(activity.runs, 1000);
    }

    #[test]
    fn overlapping_hours_keep_failures_visible_in_any_order() {
        let failed = run(120, "sync", false, true);
        let recorded = run(125, "audit", false, false);
        let planned = run(141, "backup", true, false);
        for runs in [
            [&failed, &recorded, &planned],
            [&planned, &recorded, &failed],
        ] {
            let mut activity = DayActivity::default();
            for row in runs {
                activity.add(23, row);
            }
            assert_eq!(activity.hours[23], Hour::Failed);
            assert_eq!(activity.hours[0], Hour::Empty);
            assert_eq!(
                (activity.runs, activity.planned, activity.failed),
                (3, 1, 1)
            );
        }
    }

    #[test]
    fn agenda_jumps_are_relative_to_the_filtered_list_and_count_minutes_once() {
        let events = [
            run(0, "earlier", false, false),
            run(60, "audit", false, false),
            run(120, "sync", false, true),
            run(126, "audit", true, false),
            run(128, "backup", true, false),
        ];
        let summary = AgendaSummary::new(&events, &[1, 2, 3, 4], &analysis::conflicts(&events));
        assert_eq!(summary.planned, Some(2));
        assert_eq!(summary.collision, Some(1));
        assert_eq!(summary.minutes, 1);
        assert_eq!(summary.frequent, Some(("audit".into(), 2)));
    }
}
