use super::*;
use chrono::{Datelike, Days, Months, TimeZone};
use gpui::{AnyElement, uniform_list};
use gpui_kit::component::scroll::Scrollbar;
use std::collections::BTreeMap;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Mode {
    Day,
    Week,
    Month,
}

pub(super) struct Calendar {
    mode: Mode,
    day: NaiveDate,
    range: Option<(i64, i64)>,
    generation: u64,
    pending: bool,
    events: Vec<Occurrence>,
    collisions: BTreeSet<i64>,
    counts: BTreeMap<NaiveDate, (usize, usize)>,
    agenda: Vec<usize>,
    note: Option<String>,
    scroll: UniformListScrollHandle,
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
            note: None,
            scroll: UniformListScrollHandle::new(),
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
        let length = match self.mode {
            Mode::Day => 1,
            Mode::Week => 7,
            Mode::Month => 42,
        };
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
            let n = self.counts.entry(t.date_naive()).or_default();
            n.0 += 1;
            if row.failed {
                n.1 += 1;
            }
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
        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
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

    fn shift(&mut self, forward: bool, cx: &Cx) {
        let d = self.calendar.day;
        let next = match self.calendar.mode {
            Mode::Day => {
                if forward {
                    d.succ_opt()
                } else {
                    d.pred_opt()
                }
            }
            Mode::Week => {
                if forward {
                    d.checked_add_days(Days::new(7))
                } else {
                    d.checked_sub_days(Days::new(7))
                }
            }
            Mode::Month => {
                if forward {
                    d.checked_add_months(Months::new(1))
                } else {
                    d.checked_sub_months(Months::new(1))
                }
            }
        };
        if let Some(next) = next.filter(|d| (1970..=9998).contains(&d.year())) {
            self.calendar.day = next;
            self.plan_calendar(cx);
        }
    }

    pub(super) fn calendar_tools(&self, cx: &Cx) -> Vec<AnyElement> {
        let mut items = vec![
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
        ];
        items.push(
            self.button(
                "today",
                self.t("今天", "Today"),
                None,
                Tone::Neutral,
                cx,
                |s, _, cx| {
                    s.calendar.day = Local::now().date_naive();
                    s.plan_calendar(cx);
                },
            )
            .into_any_element(),
        );
        items
    }

    fn calendar_grid(&self, cx: &Cx) -> Div {
        let cal = &self.calendar;
        let c = self.c;
        let today = Local::now().date_naive();
        let tight = self.short && cal.mode == Mode::Month;
        let spacing = if tight { 2. } else { 4. };
        let mut days = line()
            .gap(px(spacing))
            .h(px(if tight { 21. } else { 32. }))
            .flex_shrink_0();
        let labels = if self.en() {
            ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
        } else {
            ["一", "二", "三", "四", "五", "六", "日"]
        };
        for label in labels {
            days = days.child(text(label, 12., c.muted).text_center().flex_1());
        }
        let mut grid = self
            .panel()
            .p(px(if tight { 6. } else { 10. }))
            .gap(px(spacing))
            .overflow_hidden()
            .child(days);
        let nrows = if cal.mode == Mode::Week { 1 } else { 6 };
        for week in 0..nrows {
            let mut row = line().items_stretch().flex_1().min_h_0().gap(px(spacing));
            for col in 0..7 {
                let i = week * 7 + col;
                let day = cal.first() + Days::new(i as u64);
                let selected = day == cal.day;
                let outside = day.month() != cal.day.month() && cal.mode == Mode::Month;
                let (count, errors) = cal.counts.get(&day).copied().unwrap_or_default();
                let color = if errors > 0 {
                    c.bad
                } else if day < today {
                    c.muted
                } else {
                    c.accent
                };
                let number = if cal.mode == Mode::Week {
                    day.format("%m/%d").to_string()
                } else {
                    day.day().to_string()
                };
                row = row.child(
                    stack()
                        .id(("day", i as usize))
                        .flex_1()
                        .justify_between()
                        .gap(px(if tight { 0. } else { 3. }))
                        .rounded(px(7.))
                        .border_1()
                        .border_color(if selected {
                            c.accent
                        } else {
                            c.line.alpha(0.68)
                        })
                        .bg(if selected {
                            c.tint
                        } else if outside {
                            c.bg
                        } else {
                            c.surface
                        })
                        .px(px(if self.compact { 3. } else { 7. }))
                        .py(px(if tight { 1. } else { 5. }))
                        .cursor_pointer()
                        .overflow_hidden()
                        .hover(move |s| s.border_color(c.accent))
                        .child(
                            line()
                                .gap_1()
                                .child(
                                    strong(
                                        number,
                                        if tight { 12. } else { 13. },
                                        if today == day || selected {
                                            c.accent
                                        } else if outside {
                                            c.subtle
                                        } else {
                                            c.text
                                        },
                                    )
                                    .when(tight, |el| el.line_height(px(15.))),
                                )
                                .when(day == today, |s| s.child(dot(c.accent))),
                        )
                        .when(count > 0, |s| {
                            s.child(
                                text(count.to_string(), if tight { 11. } else { 12. }, color)
                                    .when(tight, |el| el.line_height(px(15.)))
                                    .px(px(4.))
                                    .bg(color.alpha(0.11))
                                    .rounded(px(4.))
                                    .truncate(),
                            )
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.calendar.select_day(day);
                            if s.calendar.mode == Mode::Week {
                                s.calendar.mode = Mode::Day;
                            }
                            s.plan_calendar(cx);
                            cx.notify();
                        })),
                );
            }
            grid = grid.child(row);
        }
        grid
    }

    fn agenda(&self, cx: &Cx) -> Div {
        let cal = &self.calendar;
        let c = self.c;
        let heading = if cal.mode == Mode::Week {
            self.t("本周安排", "Week agenda").to_owned()
        } else {
            cal.day.format("%Y-%m-%d").to_string()
        };
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        let mut conflicts = BTreeSet::new();
        for &idx in &cal.agenda {
            let e = &cal.events[idx];
            *counts.entry(&e.path).or_default() += 1;
            if cal.collisions.contains(&(e.at / 60)) {
                conflicts.insert(e.at / 60);
            }
        }
        let max = counts.into_iter().max_by_key(|(_, n)| *n);
        let mut panel = self
            .panel()
            .p(px(13.))
            .flex_1()
            .gap_2()
            .child(
                line()
                    .justify_between()
                    .child(strong(heading, 15., c.text))
                    .child(text(
                        format!("{} {}", cal.agenda.len(), self.t("项", "runs")),
                        12.,
                        c.muted,
                    )),
            )
            .child(text(
                format!(
                    "{}  {}",
                    self.t(
                        "同分钟多任务 · 潜在冲突时段",
                        "Potential conflicts · minutes"
                    ),
                    conflicts.len()
                ),
                12.,
                c.muted,
            ));
        if let Some((path, n)) = max.filter(|(_, n)| *n > 1) {
            let name = path.rsplit('\\').next().unwrap_or(path);
            panel = panel.child(
                text(
                    format!("{}  {n} × {name}", self.t("最频繁", "Most frequent")),
                    12.,
                    c.violet,
                )
                .truncate(),
            );
        }
        panel = panel.child(self.divider());
        if cal.agenda.is_empty() {
            return panel
                .child(self.empty(self.t("当天没有可用记录", "No records in this period")));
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
                                    let collision = s.calendar.collisions.contains(&(o.at / 60));
                                    stack()
                                        .id(("run", i))
                                        .h(px(57.))
                                        .px_2()
                                        .justify_center()
                                        .gap(px(2.))
                                        .cursor_pointer()
                                        .rounded_md()
                                        .hover(move |el| el.bg(c.hover))
                                        .child(
                                            line()
                                                .gap_2()
                                                .child(dot(color))
                                                .child(text(day, 12., c.muted))
                                                .when(collision, |el| {
                                                    el.child(icon(I::TriangleAlert, 13., c.warn))
                                                })
                                                .child(spacer())
                                                .child(text(label, 12., color)),
                                        )
                                        .child(
                                            text(
                                                o.path.rsplit('\\').next().unwrap_or("").to_owned(),
                                                13.,
                                                c.text,
                                            )
                                            .truncate(),
                                        )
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
        let label = match cal.mode {
            Mode::Month => cal
                .day
                .format(if self.en() { "%B %Y" } else { "%Y 年 %m 月" })
                .to_string(),
            Mode::Week => format!(
                "{} — {}",
                cal.first().format("%m-%d"),
                (cal.first() + Days::new(6)).format("%m-%d")
            ),
            Mode::Day => cal.day.format("%Y-%m-%d").to_string(),
        };
        let bar = line()
            .gap_2()
            .flex_shrink_0()
            .child(self.button(
                "prev",
                "",
                Some(I::ChevronLeft),
                Tone::Neutral,
                cx,
                |s, _, cx| s.shift(false, cx),
            ))
            .child(strong(label, 15., c.text))
            .child(self.button(
                "next",
                "",
                Some(I::ChevronRight),
                Tone::Neutral,
                cx,
                |s, _, cx| s.shift(true, cx),
            ))
            .child(spacer())
            .when(cal.pending, |s| {
                s.child(text(
                    self.t("读取计划中…", "Loading schedule…"),
                    12.,
                    c.muted,
                ))
            })
            .when_some(cal.note.clone(), |s, n| {
                s.child(text(n, 12., c.warn).truncate())
            });
        let content = match cal.mode {
            Mode::Day => self.agenda(cx),
            Mode::Week => stack()
                .flex_1()
                .gap_3()
                .child(self.calendar_grid(cx).h(px(114.)).flex_shrink_0())
                .child(self.agenda(cx)),
            Mode::Month => line()
                .items_stretch()
                .min_h_0()
                .flex_1()
                .gap_3()
                .child(self.calendar_grid(cx).flex_1())
                .child(
                    stack()
                        .w(px(if self.compact { 235. } else { 300. }))
                        .child(self.agenda(cx)),
                ),
        };
        stack().gap(px(if self.short { 7. } else { 12. })).flex_1().child(bar).child(content)
            .child(text(self.t("计划时间来自调度器，可能受电源、登录和触发器条件影响。历史仅含可读取的记录。","Planned times depend on trigger conditions and power. Past runs reflect available records only."),12.,c.muted))
    }
}
