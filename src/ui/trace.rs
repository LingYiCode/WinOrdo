//! Incident review. The default view reads only the existing inventory.
//! The user must explicitly start a timed window observation session.
use super::*;
use gpui::{Focusable, Hsla, Stateful, uniform_list};
use gpui_kit::component::{
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
    scroll::Scrollbar,
    tooltip::Tooltip,
};
use std::{rc::Rc, sync::mpsc::TryRecvError, time::Instant};
use winordo::{
    investigation::{Candidate, Evidence, Flash, Link, MAX_FLASHES},
    native::flashes::{Report, Watch},
};

const MINUTES: [i64; 3] = [5, 15, 60];

struct TraceSession {
    _task: gpui::Task<()>,
    watch: Rc<Watch>,
    ready: bool,
    progress_focus: FocusHandle,
    stop_focus: FocusHandle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TracePhase {
    Idle,
    Connecting,
    Watching,
    Stopping,
}

impl TracePhase {
    fn from_session(session: Option<(bool, bool)>) -> Self {
        let Some((ready, stopping)) = session else {
            return Self::Idle;
        };
        // Ready may arrive after the user has already cancelled the connection.
        if stopping {
            Self::Stopping
        } else if ready {
            Self::Watching
        } else {
            Self::Connecting
        }
    }

    fn can_stop(self) -> bool {
        matches!(self, Self::Connecting | Self::Watching)
    }
}

#[derive(Default)]
pub(super) struct Trace {
    session: Option<TraceSession>,
    remaining: u64,
    flashes: Vec<Flash>,
    focus: Option<usize>,
    period: usize,
    hits: Vec<Candidate>,
    index: usize,
    pinned: Option<(i64, u64, String)>,
}

impl Trace {
    pub(super) fn new() -> Self {
        Self {
            period: 1,
            ..Self::default()
        }
    }
    pub(super) fn active(&self) -> bool {
        self.session.is_some()
    }

    fn phase(&self) -> TracePhase {
        TracePhase::from_session(self.session.as_ref().map(|s| (s.ready, s.watch.stopping())))
    }

    fn flash(&self) -> Option<&Flash> {
        self.focus.and_then(|i| self.flashes.get(i))
    }

    fn receive(&mut self, flash: Flash, first_in_session: bool) {
        if self.flashes.len() == MAX_FLASHES {
            self.flashes.remove(0);
            self.focus = self.focus.and_then(|i| i.checked_sub(1));
        }
        self.flashes.push(flash);
        // Start each trace on its first new result. Subsequent arrivals should
        // never interrupt a user reading an older record or browsing history.
        if first_in_session {
            self.focus = self.flashes.len().checked_sub(1);
            self.pinned = None;
        }
    }

    fn countdown(&self) -> String {
        format!("{:02}:{:02}", self.remaining / 60, self.remaining % 60)
    }

    fn captured_count(&self) -> String {
        let total = self.flashes.len();
        match self.focus.filter(|&i| i < total) {
            Some(i) => format!("{} / {total}", i + 1),
            None => total.to_string(),
        }
    }
}

fn time_ms(f: &Flash) -> String {
    format!(
        "{}.{:03}",
        timestamp(Some(f.at_ms.div_euclid(1000)), "%H:%M:%S"),
        f.at_ms.rem_euclid(1000)
    )
}

impl Shell {
    fn start_watch(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.trace.active() {
            return;
        }
        let watch = match Watch::start() {
            Ok(w) => w,
            Err(e) => {
                self.notice = Some(format!("{e:#}"));
                return;
            }
        };
        self.focus.focus(w, cx);
        self.trace.remaining = watch.remaining();
        let window = w.window_handle();
        let executor = cx.background_executor().clone();
        let mut due = None;
        let mut first_in_session = true;
        let watch = Rc::new(watch);
        let reader = watch.clone();
        let task = cx.spawn(async move |weak, cx| {
            let watch = reader;
            loop {
                executor.timer(Duration::from_millis(250)).await;
                let result = weak.update(cx, |s, cx| {
                    let mut done = false;
                    let mut changed = false;
                    let mut new_flash = false;
                    let left = watch.remaining();
                    if left != s.trace.remaining {
                        s.trace.remaining = left;
                        changed = true;
                    }
                    loop {
                        match watch.reports.try_recv() {
                            Ok(Report::Ready) => {
                                if let Some(session) = &mut s.trace.session {
                                    session.ready = true;
                                }
                                changed = true;
                            }
                            Ok(Report::Observed(flash)) => {
                                s.trace.receive(flash, first_in_session);
                                first_in_session = false;
                                new_flash = true;
                                changed = true;
                            }
                            Ok(Report::Failed(error)) => {
                                s.notice = Some(error);
                                done = true;
                                break;
                            }
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => {
                                done = true;
                                break;
                            }
                        }
                    }
                    if new_flash {
                        due.get_or_insert(Instant::now() + Duration::from_millis(950));
                        if s.page == Page::Trace {
                            s.rebuild_trace(false);
                        }
                    }
                    if due.is_some_and(|d| done || d <= Instant::now())
                        && !s.busy
                        && !s.loading
                        && s.dialog.is_none()
                        && s.guide.is_none()
                        && s.quick.is_none()
                    {
                        s.refresh(cx);
                        due = None;
                    }
                    if done {
                        let stopped = watch.stopping();
                        // Expiry removes both controls. Leave unrelated input alone.
                        if let Some(session) = s.trace.session.take() {
                            let _ = window.update(cx, |_, w, cx| {
                                if session.stop_focus.is_focused(w)
                                    || session.progress_focus.is_focused(w)
                                {
                                    s.focus.focus(w, cx);
                                }
                            });
                        }
                        if stopped && !s.trace.flashes.is_empty() && s.dialog.is_none() {
                            s.refresh(cx);
                        }
                        if s.notice.is_none() {
                            let message = if stopped {
                                s.t("已停止捕捉", "Trace stopped")
                            } else {
                                s.t(
                                    "捕捉结束，可在闪窗排查中回看",
                                    "Trace finished. Review in Window trace.",
                                )
                            };
                            s.acknowledge(message.into(), cx);
                        }
                    }
                    if changed || done {
                        cx.notify();
                    }
                    done
                });
                if !matches!(result, Ok(false)) {
                    break;
                }
            }
        });
        self.trace.session = Some(TraceSession {
            _task: task,
            watch,
            ready: false,
            progress_focus: cx.focus_handle().tab_stop(true),
            stop_focus: cx.focus_handle().tab_stop(true),
        });
        cx.notify();
    }

    fn stop_watch(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(session) = &self.trace.session
            && self.trace.phase().can_stop()
        {
            self.focus.focus(w, cx);
            session.watch.stop();
            cx.notify();
        }
    }

    fn trace_stop_button(&self, session: &TraceSession, cx: &Cx) -> Stateful<Div> {
        let label = self.t("停止", "Stop");
        let (id, title) = if self.page == Page::Trace {
            ("end-watch", format!("{label}  {}", self.trace.countdown()))
        } else {
            ("trace-stop", label.to_owned())
        };
        self.button(
            id,
            title,
            Some(I::CircleStop),
            Tone::Danger,
            cx,
            Self::stop_watch,
        )
        .when_else(
            self.trace.phase().can_stop(),
            |button| button.track_focus(&session.stop_focus),
            |button| {
                button
                    .opacity(0.45)
                    .cursor_default()
                    .aria_description(self.t("不可用", "Unavailable"))
            },
        )
    }

    pub(super) fn trace_status(&self, cx: &Cx) -> Div {
        let Some(session) = &self.trace.session else {
            return line();
        };
        if self.page == Page::Trace {
            // The banner already has a stop control and timer. Keep the
            // footer action available on every other page during a trace.
            return line().gap_2().child(dot(self.c.bad)).child(
                text(
                    format!(
                        "{}  {}",
                        self.t("已捕捉", "Captured"),
                        self.trace.flashes.len()
                    ),
                    12.,
                    self.c.muted,
                )
                .font_features(design::tabular()),
            );
        }
        line()
            .gap_1()
            .child(dot(self.c.bad))
            .child(
                self.button(
                    "trace-progress",
                    format!(
                        "{}  {}  ·  {}",
                        match self.trace.phase() {
                            TracePhase::Connecting => self.t("连接中", "Starting"),
                            TracePhase::Stopping => self.t("停止中", "Stopping"),
                            _ => self.t("捕捉中", "Tracing"),
                        },
                        self.trace.countdown(),
                        self.trace.flashes.len()
                    ),
                    None,
                    Tone::Quiet,
                    cx,
                    |s, w, cx| s.navigate(Page::Trace, w, cx),
                )
                .track_focus(&session.progress_focus)
                .aria_description(self.t("打开闪窗排查", "Open window trace")),
            )
            .child(self.trace_stop_button(session, cx).h(px(24.)))
    }

    pub(super) fn rebuild_trace(&mut self, reset: bool) {
        if reset {
            self.trace.pinned = None;
            self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        }
        let since = self.data.collected_at - MINUTES[self.trace.period] * 60;
        let mut hits = self
            .index
            .evidence
            .candidates(&self.data, self.trace.flash(), since);
        let q = self.query.trim();
        if !q.is_empty() {
            hits.retain(|r| {
                if analysis::matches_query(&self.index.events[r.event], q) {
                    return true;
                }
                match self.index.evidence.link(r.event) {
                    Some(Link::Task(i)) => analysis::matches_query(&self.index.tasks[i], q),
                    Some(Link::Service(i)) => analysis::matches_query(&self.index.services[i], q),
                    None => false,
                }
            });
        }
        self.trace.index = self
            .trace
            .pinned
            .as_ref()
            .and_then(|(at, id, label)| {
                hits.iter().position(|r| {
                    let e = &self.data.events[r.event];
                    *at == e.at && *id == e.record_id && *label == e.label
                })
            })
            .unwrap_or_default();
        self.trace.hits = hits;
    }

    fn select_hit(&mut self, index: usize) {
        if let Some(hit) = self.trace.hits.get(index) {
            let e = &self.data.events[hit.event];
            self.trace.index = index;
            self.trace.pinned = Some((e.at, e.record_id, e.label.clone()));
        }
    }

    pub(super) fn trace_key(&mut self, key: &gpui::Keystroke, w: &mut Window, cx: &mut Cx) -> bool {
        if self.trace.hits.is_empty()
            || key.modifiers.alt
            || key.modifiers.control
            || (!self.search.focus_handle(cx).is_focused(w) && !self.focus.is_focused(w))
        {
            return false;
        }
        let delta = match key.key.as_str() {
            "up" => -1,
            "down" => 1,
            "pageup" => -6,
            "pagedown" => 6,
            "enter" => {
                self.event_detail(self.trace.hits[self.trace.index].event, w, cx);
                return true;
            }
            _ => return false,
        };
        let next =
            winordo::interaction::move_selection(self.trace.index, self.trace.hits.len(), delta);
        self.select_hit(next);
        self.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
        true
    }
    fn trace_banner(&self, cx: &Cx) -> Div {
        let c = self.c;
        let active = self.trace.active();
        let title = match self.trace.phase() {
            TracePhase::Idle => self.t("捕捉下一次闪窗", "Trace the next pop-up"),
            TracePhase::Stopping => self.t("正在结束捕捉…", "Finishing trace…"),
            TracePhase::Connecting => self.t("正在连接窗口事件…", "Connecting to window events…"),
            TracePhase::Watching => {
                self.t("正在等待短暂出现的窗口", "Watching for short-lived windows")
            }
        };
        let copy=self.t("仅捕捉 5 秒内消失的顶层窗口。时间、进程和路径只存内存，不读取标题或屏幕。",
            "Top-level windows visible for up to 5 s. Times, processes and paths stay in memory. No titles or screenshots.");
        let bar = line()
            .px_4()
            .py(px(if self.short { 8. } else { 12. }))
            .gap_3()
            .child(
                line()
                    .size(px(38.))
                    .flex_shrink_0()
                    .justify_center()
                    .rounded(px(design::RADIUS_PANEL))
                    .bg(c.tint)
                    .child(icon(
                        if active { I::Activity } else { I::ScanSearch },
                        21.,
                        c.accent,
                    )),
            )
            .child(
                stack()
                    .flex_1()
                    .gap_1()
                    .child(strong(title, 16., c.text))
                    .child(text(copy, 12., c.muted)),
            );
        let bar = bar.child(
            if let Some(session) = &self.trace.session {
                self.trace_stop_button(session, cx)
            } else {
                self.button(
                    "begin-watch",
                    self.t("捕捉 5 分钟", "Trace for 5 min"),
                    Some(I::CirclePlay),
                    Tone::Primary,
                    cx,
                    Self::start_watch,
                )
                .focusable()
                .tab_stop(true)
                .focus_visible(|style| style.border_color(c.text))
            }
            .w(px(if self.en() { 136. } else { 126. }))
            .font_features(design::tabular()),
        );
        let mut panel = self.panel().flex_shrink_0().child(bar);
        if !self.trace.flashes.is_empty() {
            panel = panel.child(self.divider()).child(self.flash_selection(cx));
        }
        panel
    }

    fn flash_selection(&self, cx: &Cx) -> Div {
        let c = self.c;
        let focus = self.trace.focus;
        let total = self.trace.flashes.len();
        let labels: Vec<_> = self
            .trace
            .flashes
            .iter()
            .map(|f| {
                (
                    f.at_ms,
                    f.owner.pid,
                    f.elapsed_ms,
                    format!(
                        "{}    {}    ·    PID {}    ·    {} ms",
                        time_ms(f),
                        f.owner.display_name().unwrap_or("—"),
                        f.owner.pid,
                        f.elapsed_ms
                    ),
                )
            })
            .collect();
        let weak = cx.weak_entity();
        let button = Button::new("select-flash")
            .outline()
            .h(px(30.))
            .dropdown_caret(true)
            .label(format!(
                "{}  {}",
                self.t("已捕捉", "Captured"),
                self.trace.captured_count()
            ))
            .dropdown_menu(move |mut menu, _, _| {
                for (i, (at, pid, elapsed, label)) in labels.iter().cloned().enumerate().rev() {
                    let weak = weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(label)
                            .checked(Some(i) == focus)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |s, cx| {
                                    // Earlier rows can expire while this menu is open.
                                    if let Some(now) = s.trace.flashes.iter().position(|f| {
                                        (f.at_ms, f.owner.pid, f.elapsed_ms) == (at, pid, elapsed)
                                    }) {
                                        s.trace.focus = Some(now);
                                        s.rebuild_trace(true);
                                        cx.notify();
                                    }
                                });
                            }),
                    );
                }
                menu.max_h(px(298.)).scrollable(true)
            });
        let mut row = line().px_3().py_2().gap_2().child(button);
        if !self.trace.active() {
            let clear = self.t("清空捕捉", "Clear traces");
            row = row.child(
                self.button(
                    "trace-clear",
                    if self.compact { "" } else { clear },
                    Some(I::Delete),
                    Tone::Quiet,
                    cx,
                    |s, _, _| {
                        if !s.trace.active() {
                            s.trace.flashes.clear();
                            s.trace.focus = None;
                            s.rebuild_trace(true);
                        }
                    },
                )
                .aria_label(clear)
                .tooltip(move |w, cx| Tooltip::new(clear).build(w, cx)),
            );
        }
        row = row.child(div().h(px(18.)).w(px(1.)).mx_1().bg(c.line).flex_shrink_0());
        let latest = || {
            self.button(
                "show-latest",
                self.t("查看最新", "Latest"),
                Some(I::ArrowUpRight),
                Tone::Selected,
                cx,
                |s, _, _| {
                    s.trace.focus = s.trace.flashes.len().checked_sub(1);
                    s.rebuild_trace(true);
                },
            )
        };
        if let Some(flash) = self.trace.flash() {
            let title = format!(
                "{}   ·   {}    ·    PID {}   ·   {} ms",
                time_ms(flash),
                flash
                    .owner
                    .display_name()
                    .unwrap_or(self.t("程序未知", "Unknown image")),
                flash.owner.pid,
                flash.elapsed_ms
            );
            let tip = format!(
                "{}\n{}",
                title,
                flash.owner.image.as_deref().unwrap_or_default()
            );
            let mut detail = stack()
                .id("captured-window")
                .flex_1()
                .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
                .child(strong(title, 13., c.text).truncate())
                .child(
                    text(
                        flash.owner.image.clone().unwrap_or_else(|| {
                            self.t("未能读取进程路径", "Image path unavailable").into()
                        }),
                        12.,
                        c.muted,
                    )
                    .truncate(),
                );
            if flash.owner.console {
                detail = detail.child(text(
                    self.t(
                        "检测到终端宿主，启动它的程序未知。",
                        "Terminal host detected. The caller is unknown.",
                    ),
                    12.,
                    c.warn,
                ));
            }
            row = row.child(detail);
            if focus.is_some_and(|i| i + 1 < total) {
                row = row.child(latest());
            }
            if let Some(image) = flash.owner.image.clone() {
                row = row.child(self.button(
                    "copy-observed",
                    self.t("复制路径", "Copy path"),
                    Some(I::Copy),
                    Tone::Quiet,
                    cx,
                    move |s, _, cx| {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(image.clone()));
                        s.acknowledge(s.t("已复制路径", "Path copied").into(), cx);
                    },
                ));
            }
            row.child(self.button(
                "show-retrospect",
                self.t("回看历史", "History"),
                Some(I::FileClock),
                Tone::Neutral,
                cx,
                |s, _, _| {
                    s.trace.focus = None;
                    s.rebuild_trace(true);
                },
            ))
        } else {
            row.child(
                text(
                    self.t(
                        "选择一条捕捉记录以查找关联活动",
                        "Pick a captured window to check nearby activity",
                    ),
                    13.,
                    c.muted,
                )
                .flex_1(),
            )
            .child(latest())
        }
    }

    fn evidence(&self, hit: Candidate) -> (&'static str, Hsla) {
        let c = self.c;
        if self.trace.focus.is_none() {
            let event = &self.data.events[hit.event];
            return if event.event_id == 0 {
                (self.t("任务属性", "Last run"), c.muted)
            } else if event.task_log {
                (self.t("任务日志", "Task log"), c.accent)
            } else {
                (self.t("服务日志", "SCM log"), c.violet)
            };
        }
        match hit.evidence {
            Evidence::ProcessAndPath => (self.t("PID 与路径一致", "PID + path"), c.good),
            Evidence::ProcessId => (self.t("PID 一致", "Same PID"), c.accent),
            Evidence::LoggedPath => (self.t("日志路径一致", "Same image"), c.accent),
            Evidence::ConfiguredPath => (self.t("配置路径一致", "Same setting"), c.violet),
            Evidence::TimeOnly => (self.t("仅时间接近", "Time only"), c.muted),
        }
    }

    fn hit_row(&self, i: usize, cx: &Cx) -> Stateful<Div> {
        let c = self.c;
        let step = self.reading_step();
        let hit = self.trace.hits[i];
        let event = &self.data.events[hit.event];
        let active = i == self.trace.index;
        let (badge, color) = self.evidence(hit);
        let (state, fg) = self.event_label(event);
        let name = event
            .label
            .rsplit('\\')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(self.t("未知", "Unknown"))
            .to_owned();
        line()
            .id(("hit", i))
            .role(gpui::Role::ListBoxOption)
            .aria_selected(active)
            .aria_label(format!("{name} · {state} · {badge}"))
            .w_full()
            .h(px(self.inventory_row_height() + 4.))
            .cursor_pointer()
            .bg(if active { c.tint } else { c.surface })
            .when(!active, |el| el.hover(move |el| el.bg(c.hover)))
            .border_b_1()
            .border_color(c.line.alpha(0.52))
            .pr_3()
            .gap_3()
            .child(
                div()
                    .w(px(3.))
                    .h(px(33.))
                    .rounded_full()
                    .when(active, |el| el.bg(c.accent)),
            )
            .child(
                stack()
                    .flex_1()
                    .gap(px(2.))
                    .child(
                        strong(
                            name,
                            design::BODY + step,
                            if active { c.accent } else { c.text },
                        )
                        .truncate(),
                    )
                    .child(
                        line()
                            .gap_2()
                            .child(
                                text(
                                    timestamp(Some(event.at), "%H:%M:%S"),
                                    design::CAPTION + step,
                                    c.muted,
                                )
                                .font_features(design::tabular()),
                            )
                            .child(dot(fg))
                            .child(text(state, design::CAPTION + step, fg).truncate()),
                    ),
            )
            .when(self.trace.focus.is_some() || event.event_id != 0, |el| {
                el.child(pill(badge, color))
            })
            .on_click(cx.listener(move |s, _, w, cx| {
                s.focus.focus(w, cx);
                s.select_hit(i);
                cx.notify();
            }))
    }

    fn trace_node(
        &self,
        glyph: I,
        color: Hsla,
        title: &str,
        source: &str,
        content: String,
        last: bool,
    ) -> Div {
        let c = self.c;
        line()
            .items_stretch()
            .gap_3()
            .flex_shrink_0()
            .child(
                stack()
                    .items_center()
                    .flex_shrink_0()
                    .child(
                        line()
                            .size(px(29.))
                            .bg(color.alpha(0.12))
                            .rounded_full()
                            .justify_center()
                            .child(icon(glyph, 16., color)),
                    )
                    .when(!last, |el| {
                        el.child(div().w(px(2.)).my_1().flex_1().bg(c.line))
                    }),
            )
            .child(
                stack()
                    .flex_1()
                    .gap_1()
                    .pb(px(if last { 3. } else { 18. }))
                    .child(
                        line()
                            .h(px(27.))
                            .gap_2()
                            .child(strong(title.to_string(), 14., c.text))
                            .child(spacer())
                            .child(text(source.to_string(), 12., c.muted).truncate()),
                    )
                    .child(text(content, 13., c.text).whitespace_normal()),
            )
    }

    fn hit_detail(&self, hit: Candidate, cx: &Cx) -> (Div, Div) {
        let c = self.c;
        let event = &self.data.events[hit.event];
        let mut related: Vec<_> = self
            .index
            .evidence
            .related(hit.event)
            .iter()
            .map(|&i| &self.data.events[i])
            .collect();
        if related.is_empty() {
            related.push(event);
        }
        let (task, service) = match self.index.evidence.link(hit.event) {
            Some(Link::Task(i)) => (Some(&self.data.tasks[i]), None),
            Some(Link::Service(i)) => (None, Some(&self.data.services[i])),
            None => (None, None),
        };
        let (badge, color) = self.evidence(hit);
        let explain = if self.trace.focus.is_some() {
            match hit.evidence{
                Evidence::TimeOnly=>self.t("只有时间接近，无法确定是谁弹出了窗口。","Timing alone cannot identify the program that opened the window."),
                Evidence::ConfiguredPath=>self.t("当前配置与窗口路径一致。配置可能已变更，无法确认本次执行。","The current definition matches the image. It may have changed since the event."),
                Evidence::LoggedPath=>self.t("日志中的程序与窗口路径相同，仍可能是同一个程序的不同进程。","The log and window name the same image. They may be different processes."),
                Evidence::ProcessId=>self.t("任务启动的 PID 与窗口一致。路径证据不足，PID 也可能被重复使用。","The process ID matches. A missing path or a reused ID leaves uncertainty."),
                Evidence::ProcessAndPath=>self.t("任务日志中的进程号和程序路径均与窗口一致。仍需核对触发时间。","The task log matches the window’s PID and image. Check the trigger time."),
            }
        } else if event.event_id == 0 {
            self.t("只有任务的上次运行属性，触发原因和是否弹窗均未知。","Only the last run is available. The actual trigger and window visibility are unknown.")
        } else {
            self.t(
                "日志能说明后台发生了什么，无法单独证明出现过窗口。",
                "The event records activity. It cannot establish whether a window appeared.",
            )
        };
        let source = |e: &Event| {
            if e.event_id == 0 {
                self.t("上次运行属性", "Last-run property").to_string()
            } else {
                format!(
                    "{}  ·  ID {}",
                    timestamp(Some(e.at), "%H:%M:%S"),
                    e.event_id
                )
            }
        };
        let mut detail = stack()
            .p(px(if self.short { 12. } else { 16. }))
            .gap(px(if self.short { 8. } else { 12. }))
            .flex_shrink_0()
            .child(
                line()
                    .gap_2()
                    .child(pill(badge, color))
                    .child(spacer())
                    .child(
                        text(
                            timestamp(Some(event.at), "%Y-%m-%d  %H:%M:%S"),
                            12.,
                            c.muted,
                        )
                        .font_features(design::tabular()),
                    ),
            )
            .child(strong(
                if event.label.is_empty() {
                    self.t("未知对象", "Unknown target").into()
                } else {
                    event.label.clone()
                },
                16.,
                c.text,
            ))
            .child(text(explain, 13., c.muted).p_3().rounded(px(8.)).bg(c.bg))
            .child(
                line()
                    .gap_2()
                    .child(icon(I::Waypoints, 17., c.accent))
                    .child(strong(
                        self.t("触发与执行", "Trigger and execution"),
                        15.,
                        c.text,
                    ))
                    .when(related.len() > 1, |el| {
                        el.child(spacer()).child(text(
                            format!("{} · {}", self.t("同一实例", "Same run"), related.len()),
                            12.,
                            c.muted,
                        ))
                    }),
            );
        let trigger = related.iter().find(|e| e.kind == EventKind::Triggered);
        let image = self.index.evidence.program(&self.data, hit.event);
        let result = related
            .iter()
            .rev()
            .find(|e| e.kind == EventKind::Failed)
            .or_else(|| related.iter().rev().find(|e| e.code.is_some()))
            .or_else(|| {
                related
                    .iter()
                    .rev()
                    .find(|e| matches!(e.kind, EventKind::Completed | EventKind::Stopped))
            });
        let mut chain = stack().flex_shrink_0();
        let unknown = self.t("未知", "Unknown");
        let (why, value) = if let Some(e) = trigger {
            (source(e), self.event_label(e).0.to_string())
        } else if !event.task_log {
            (
                source(event),
                format!(
                    "{} · {}",
                    self.event_label(event).0,
                    self.t("发起者未知", "Caller unknown")
                ),
            )
        } else {
            (
                unknown.to_owned(),
                self.t("没有同一实例的触发记录", "No matching trigger event")
                    .to_string(),
            )
        };
        chain = chain.child(self.trace_node(
            I::Clock,
            c.violet,
            self.t("触发来源", "Trigger"),
            &why,
            value,
            false,
        ));
        let (from, path) = if let Some(e) = image {
            let mut path = e.image.clone().unwrap_or_else(|| unknown.into());
            if let Some(pid) = e.process_id {
                path.push_str(&format!("  ·  PID {pid}"));
            }
            (source(e), path)
        } else {
            let paths = task
                .map(|t| {
                    t.actions
                        .iter()
                        .map(|a| match a.kind.as_str() {
                            "Exec" => a.path.clone(),
                            "ComHandler" => {
                                format!("{}  {}", self.t("COM 组件", "COM handler"), a.path)
                            }
                            _ => a.kind.clone(),
                        })
                        .filter(|v| !v.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .or_else(|| service.map(|s| s.file.clone()))
                .unwrap_or_default();
            if paths.is_empty() {
                (String::new(), unknown.into())
            } else {
                (self.t("当前配置", "Current definition").to_string(), paths)
            }
        };
        chain = chain.child(self.trace_node(
            I::Monitor,
            c.accent,
            self.t("关联程序", "Program"),
            &from,
            path,
            false,
        ));
        let (source, value, color) = if let Some(e) = result {
            (
                source(e),
                e.code
                    .map(|code| self.result_text(code))
                    .unwrap_or_else(|| self.event_label(e).0.into()),
                self.event_label(e).1,
            )
        } else {
            (String::new(), unknown.into(), c.muted)
        };
        detail = detail.child(chain.child(self.trace_node(
            I::ListChecks,
            color,
            self.t("执行结果", "Result"),
            &source,
            value,
            true,
        )));
        let mut actions = line()
            .px_3()
            .py_2()
            .gap_2()
            .flex_shrink_0()
            .child(
                self.button(
                    "open-record",
                    self.t(
                        "查看记录",
                        if self.compact {
                            "Details"
                        } else {
                            "Event details"
                        },
                    ),
                    Some(I::FileClock),
                    Tone::Quiet,
                    cx,
                    move |s, w, cx| s.event_detail(hit.event, w, cx),
                )
                .focusable()
                .tab_stop(true)
                .aria_keyshortcuts("Enter")
                .tooltip(|w, cx| Tooltip::new("Enter").build(w, cx)),
            )
            .child(spacer());
        if let Some(service) = service {
            let name = service.name.clone();
            actions = actions.child(
                self.button(
                    "open-impact",
                    self.t(
                        "服务依赖",
                        if self.compact {
                            "Links"
                        } else {
                            "Dependencies"
                        },
                    ),
                    Some(I::Waypoints),
                    Tone::Neutral,
                    cx,
                    move |s, w, cx| {
                        s.navigate(Page::Graph, w, cx);
                        s.selected = Some(Target::Service(name.clone()));
                        s.scroll_selection();
                    },
                )
                .focusable()
                .tab_stop(true),
            );
        }
        if let Some(target) = task
            .map(|t| Target::Task(t.path.clone()))
            .or_else(|| service.map(|s| Target::Service(s.name.clone())))
        {
            let label = if task.is_some() {
                self.t("查看任务", "Open task")
            } else {
                self.t("查看服务", "Open service")
            };
            actions = actions.child(
                self.button(
                    "open-source",
                    label,
                    Some(I::ArrowUpRight),
                    Tone::Selected,
                    cx,
                    move |s, w, cx| s.jump(target.clone(), w, cx),
                )
                .focusable()
                .tab_stop(true),
            );
        }
        (detail, actions)
    }
    pub(super) fn trace_view(&self, cx: &Cx) -> Div {
        let c = self.c;
        let captured = self.trace.focus.is_some();
        let n = self.trace.hits.len();
        let mut header = line()
            .gap_2()
            .px_3()
            .h(px(51.))
            .flex_shrink_0()
            .child(strong(
                self.t(
                    if captured {
                        "前后 5 秒"
                    } else {
                        "最近活动"
                    },
                    if captured { "Within ±5 s" } else { "Recent" },
                ),
                14.,
                c.text,
            ))
            .child(text(n.to_string(), 13., c.muted))
            .child(spacer());
        if !captured {
            header = header.child(self.segments(
                "trace-period",
                if self.en() {
                    ["5 min", "15 min", "1 hour"]
                } else {
                    ["5 分钟", "15 分钟", "1 小时"]
                },
                self.trace.period,
                cx,
                |s, i, w, cx| {
                    s.trace.period = i;
                    s.focus.focus(w, cx);
                    s.rebuild_trace(true);
                    if Local::now().timestamp() - s.data.collected_at >= 5 {
                        s.refresh(cx);
                    }
                },
            ));
        } else {
            header = header.child(text(
                self.t("优先显示进程或路径吻合的记录", "PID and path matches first"),
                12.,
                c.muted,
            ));
        }
        let mut list = self
            .panel()
            .overflow_hidden()
            .flex_1()
            .child(header)
            .child(self.divider());
        list = if n > 0 {
            list.child(
                div()
                    .id("trace-activities")
                    .role(gpui::Role::ListBox)
                    .aria_label(self.t("关联活动", "Related activity"))
                    .relative()
                    .min_h_0()
                    .flex_1()
                    .child(
                        uniform_list(
                            "trace-list",
                            n,
                            cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                                range.map(|i| s.hit_row(i, cx)).collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.scroll)
                        .size_full(),
                    )
                    .child(Scrollbar::vertical(&self.scroll).viewport_from_layout()),
            )
        } else {
            let copy = if self.loading {
                self.t("正在读取…", "Refreshing…")
            } else if !self.query.is_empty() {
                self.t("没有符合搜索条件的活动", "No matching activities")
            } else {
                self.t("这个时间段内没有可用记录", "No events found in this period")
            };
            let mut state = self.empty(copy);
            if !self.query.is_empty() {
                state = state.child(self.button(
                    "clear-trace-search",
                    self.t("清除搜索", "Clear search"),
                    Some(I::Close),
                    Tone::Selected,
                    cx,
                    |s, w, cx| {
                        s.search.update(cx, |f, cx| f.set_value("", w, cx));
                        s.update_query(String::new(), cx);
                    },
                ));
            } else if !captured && self.trace.period < 2 {
                state = state.child(self.button(
                    "trace-widen",
                    self.t("查看最近 1 小时", "Show the past hour"),
                    Some(I::Clock),
                    Tone::Selected,
                    cx,
                    |s, _, cx| {
                        s.trace.period = 2;
                        s.rebuild_trace(true);
                        s.refresh(cx);
                    },
                ));
            }
            list.child(state.child(self.button(
                "check-now",
                self.t("刷新记录", "Refresh events"),
                Some(I::RefreshCw),
                Tone::Quiet,
                cx,
                |s, _, cx| s.refresh(cx),
            )))
        };
        let mut right = self.panel().flex_1().overflow_hidden();
        if let Some(&hit) = self.trace.hits.get(self.trace.index) {
            let event = &self.data.events[hit.event];
            let id = format!("trace-{}-{}-{}", event.at, event.record_id, event.label);
            let (detail, actions) = self.hit_detail(hit, cx);
            right = right
                .child(
                    stack()
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scrollbar()
                        .id(id.clone())
                        .child(motion::reveal(id, detail, 5.)),
                )
                .child(self.divider())
                .child(actions);
        } else {
            let (heading, body) = if captured {
                (self.t("已识别窗口，来源未知","Window observed, origin unknown"),
                 self.t("附近没有匹配的服务或任务记录。先查看捕捉到的进程路径，也可以稍后按 F5 更新日志。","There are no matching task or service events. Check the observed process path or press F5 to retry."))
            } else {
                (self.t("如何找到一闪而过的程序","How to trace a disappearing window"),
                 self.t("扩大时间范围，或者在复现前开启限时捕捉。已关闭的窗口无法事后捕捉，缺失的系统日志也不会自动补齐。","Widen the time range or start a trace before reproducing the issue. Closed windows and missing logs cannot be reconstructed."))
            };
            right = right.child(
                stack()
                    .flex_1()
                    .items_center()
                    .justify_center()
                    .p_5()
                    .gap_3()
                    .child(icon(I::ScanSearch, 29., c.accent))
                    .child(strong(heading, 15., c.text))
                    .child(text(body, 13., c.muted).max_w(px(345.))),
            );
        }
        stack().flex_1().gap_3().child(self.trace_banner(cx)).child(
            line()
                .items_stretch()
                .min_h_0()
                .flex_1()
                .gap_3()
                .child(list)
                .child(right),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winordo::investigation::Owner;

    #[test]
    fn connecting_and_watching_can_both_be_stopped_once() {
        for (ready, expected) in [
            (false, TracePhase::Connecting),
            (true, TracePhase::Watching),
        ] {
            let phase = TracePhase::from_session(Some((ready, false)));
            assert_eq!(phase, expected);
            assert!(phase.can_stop());
            let stopping = TracePhase::from_session(Some((ready, true)));
            assert_eq!(stopping, TracePhase::Stopping);
            assert!(!stopping.can_stop());
        }
        let idle = TracePhase::from_session(None);
        assert_eq!(idle, TracePhase::Idle);
        assert!(!idle.can_stop());
    }

    #[test]
    fn history_mode_shows_total_instead_of_a_nonexistent_window_zero() {
        let mut trace = Trace::new();
        trace.receive(
            Flash {
                at_ms: 101,
                elapsed_ms: 130,
                owner: Owner {
                    pid: 100,
                    image: None,
                    console: false,
                },
            },
            true,
        );
        assert_eq!(trace.captured_count(), "1 / 1");
        trace.focus = None;
        assert_eq!(trace.captured_count(), "1");
    }

    #[test]
    fn each_trace_opens_its_first_observation_then_keeps_the_selected_window() {
        let mut trace = Trace::new();
        let flash = |i| Flash {
            at_ms: i,
            elapsed_ms: 120,
            owner: Owner {
                pid: 45,
                image: None,
                console: false,
            },
        };
        trace.receive(flash(101), true);
        trace.receive(flash(102), false);
        assert_eq!(trace.flash().unwrap().at_ms, 101);
        trace.receive(flash(201), true);
        trace.receive(flash(202), false);
        assert_eq!(trace.flash().unwrap().at_ms, 201);
        trace.focus = None;
        trace.receive(flash(203), false);
        assert!(trace.flash().is_none());
    }
}
