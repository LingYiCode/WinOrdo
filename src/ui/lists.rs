mod anchor;
mod match_hint;
use super::*;
pub(super) use anchor::ReadingPosition;
use gpui::{AnyElement, Focusable, SharedString, Stateful, uniform_list};
use gpui_kit::component::{
    button::Button,
    menu::{DropdownMenu, PopupMenuItem},
    scroll::Scrollbar,
    tooltip::Tooltip,
};
use std::borrow::Cow;
use winordo::analysis::Issue;

const STATE_WIDTH: f32 = 84.;
const SEARCH_ICON_SIZE: f32 = 18.;

fn service_view_labels(en: bool) -> [&'static str; 2] {
    if en {
        ["Service list", "Usage"]
    } else {
        ["服务列表", "资源表"]
    }
}

fn event_identity<'a>(event: &'a Event, query: &str, en: bool) -> (Page, &'a str, &'a str) {
    let label = event.label.as_str();
    if label.is_empty() {
        let (zh, english) = analysis::UNKNOWN_EVENT_TARGET;
        return (Page::Timeline, if en { english } else { zh }, "");
    }
    if !event.task_log {
        let name = match &event.target {
            Some(Target::Service(name)) if !name.eq_ignore_ascii_case(label) => name.as_str(),
            _ => "",
        };
        return (Page::Services, label, name);
    }
    task_identity(label, query, en)
}

fn task_identity<'a>(label: &'a str, query: &str, en: bool) -> (Page, &'a str, &'a str) {
    let Some((_, name)) = label.rsplit_once('\\').filter(|(_, name)| !name.is_empty()) else {
        return (Page::Tasks, label, "");
    };
    let split = label.len() - name.len();
    // A single highlighted match crossing the folder boundary needs one line.
    if query.contains('\\')
        && winordo::interaction::inventory_highlights(label, query)
            .iter()
            .any(|hit| hit.start < split && hit.end > split)
    {
        return (Page::Tasks, label, "");
    }
    let folder = if split == 1 {
        let (zh, english) = analysis::ROOT_TASK_FOLDER;
        if en { english } else { zh }
    } else {
        &label[..split]
    };
    (Page::Tasks, name, folder)
}

// Freeze the selected record and the current configuration together. An
// inventory refresh must not change the evidence or redirect Show source.
pub(super) struct EventDetails {
    pub(super) title: SharedString,
    pub(super) identifier: Option<SharedString>,
    pub(super) kind: (&'static str, gpui::Hsla),
    pub(super) time: SharedString,
    pub(super) channel: &'static str,
    pub(super) ids: Option<SharedString>,
    pub(super) result: Option<SharedString>,
    pub(super) fields: SharedString,
    pub(super) instance: Option<SharedString>,
    pub(super) steps: Option<SharedString>,
    pub(super) current: Option<(Target, SharedString)>,
}

impl EventDetails {
    fn capture(
        data: &Inventory,
        e: &Event,
        en: bool,
        kind: (&'static str, gpui::Hsla),
        result: Option<String>,
    ) -> Self {
        let (page, title, alias) = event_identity(e, "", en);
        let identifier = match page {
            Page::Tasks if title != e.label => Some(e.label.clone().into()),
            Page::Services if !alias.is_empty() => Some(alias.to_owned().into()),
            _ => None,
        };
        let channel = if e.event_id == 0 {
            if en {
                "Last-run property · incomplete history"
            } else {
                "任务属性 · 上次运行时间，不代表完整历史"
            }
        } else if e.task_log {
            "Microsoft-Windows-TaskScheduler/Operational"
        } else {
            "System · Service Control Manager"
        };
        let ids = (e.event_id != 0).then(|| {
            let labels = if en {
                ("Event ID", "Record ID")
            } else {
                ("事件 ID", "记录 ID")
            };
            format!(
                "{}  {}    ·    {}  {}",
                labels.0, e.event_id, labels.1, e.record_id
            )
            .into()
        });
        // Format all steps once as a single text block, even for a long run.
        let linked = analysis::related_run(&data.events, e);
        let steps = (linked.len() > 1).then(|| {
            use std::fmt::Write;
            let mut lines = String::new();
            for step in linked {
                let (zh, english) = analysis::event_titles(step);
                if !lines.is_empty() {
                    lines.push('\n');
                }
                write!(
                    lines,
                    "{}    {}  ·  ID {}   {}",
                    timestamp(Some(step.at), "%H:%M:%S"),
                    if en { english } else { zh },
                    step.event_id,
                    step.detail
                )
                .unwrap();
            }
            lines.into()
        });
        let current = e.target.as_ref().and_then(|target| match target {
            Target::Service(name) => data
                .services
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(name))
                .map(|s| (Target::Service(s.name.clone()), s.command.clone().into())),
            Target::Task(path) => data
                .tasks
                .iter()
                .find(|t| t.path.eq_ignore_ascii_case(path))
                .map(|t| {
                    (
                        Target::Task(t.path.clone()),
                        t.actions
                            .iter()
                            .map(|a| format!("{}   {}  {}", a.kind, a.path, a.args))
                            .collect::<Vec<_>>()
                            .join("\n")
                            .into(),
                    )
                }),
        });
        Self {
            title: title.to_owned().into(),
            identifier,
            kind,
            time: timestamp(Some(e.at), "%Y-%m-%d %H:%M:%S").into(),
            channel,
            ids,
            result: result.map(Into::into),
            fields: e.detail.clone().into(),
            instance: e.instance.clone().map(Into::into),
            steps,
            current,
        }
    }
}

fn row_tooltip(content: SharedString) -> Tooltip {
    Tooltip::element(move |w, _| {
        div()
            .max_w((w.viewport_size().width - px(48.)).min(px(440.)))
            .whitespace_normal()
            .child(content.clone())
    })
}

fn finding_identity<'a>(
    target: &'a Target,
    data: &'a Inventory,
    directory: &graph::Directory,
    query: &str,
    en: bool,
) -> (Page, &'a str, &'a str) {
    match target {
        Target::Task(path) => task_identity(path, query, en),
        Target::Service(name) => {
            let display = directory
                .service(data, name)
                .map(|s| s.display.trim())
                .unwrap_or_default();
            if display.is_empty() || display.eq_ignore_ascii_case(name) {
                (Page::Services, name, "")
            } else {
                (Page::Services, display, name)
            }
        }
    }
}

// Version metadata helps identify an auto-start entry. It is not a signature
// check. Never display the service command line or its arguments here.
fn startup_context(
    finding: &Finding,
    data: &Inventory,
    directory: &graph::Directory,
) -> Option<String> {
    let (Target::Service(name), Issue::ThirdPartyAuto) = (&finding.target, &finding.issue) else {
        return None;
    };
    let service = directory.service(data, name)?;
    let file = service.file.rsplit(['\\', '/']).next().unwrap_or_default();
    let fields = [service.display.trim(), service.vendor.trim(), file.trim()];
    let mut context = String::new();
    // The display name is already in the heading. Still use it to deduplicate metadata.
    for (i, &field) in fields.iter().enumerate().skip(1) {
        if field.is_empty()
            || field.eq_ignore_ascii_case(name)
            || fields[..i].iter().any(|s| s.eq_ignore_ascii_case(field))
        {
            continue;
        }
        if !context.is_empty() {
            context.push_str(" · ");
        }
        context.push_str(field);
    }
    (!context.is_empty()).then_some(context)
}

// Share the displayed badge and evidence with search. General advice about
// checking installations or changing settings is not evidence for a match.
fn finding_fields<'a>(
    finding: &'a Finding,
    data: &Inventory,
    directory: &graph::Directory,
    en: bool,
) -> (&'static str, Cow<'a, str>) {
    let t = |zh, english| if en { english } else { zh };
    match &finding.issue {
        Issue::MissingFile(path) => (t("疑似残留", "Missing file"), Cow::Borrowed(path)),
        Issue::Duplicate(name) => (t("疑似重复", "Potential duplicate"), Cow::Borrowed(name)),
        Issue::Frequent(n) => (
            t("频繁运行", "Frequent"),
            format!("{n} {}", t("次启动 / 近一小时", "starts in the last hour")).into(),
        ),
        Issue::ServiceFailure {
            at,
            event_id,
            count,
        } => (
            t("服务异常", "Service failure"),
            format!(
                "{count} {} · {} · SCM {event_id}",
                t("次 / 近 24 小时", "in 24 h"),
                timestamp(Some(*at), "%H:%M:%S"),
            )
            .into(),
        ),
        Issue::ThirdPartyAuto => (
            t("第三方自启", "Auto-start"),
            startup_context(finding, data, directory)
                .unwrap_or_default()
                .into(),
        ),
    }
}

fn finding_search_text(
    finding: &Finding,
    data: &Inventory,
    directory: &graph::Directory,
    en: bool,
) -> String {
    let (page, title, alias) = finding_identity(&finding.target, data, directory, "", en);
    let id = finding.target.name();
    // Full task paths already include both parts, except the localized root label.
    let extra = match page {
        Page::Services if !alias.is_empty() => title,
        Page::Tasks if !id.starts_with(alias) => alias,
        _ => "",
    };
    let (label, evidence) = finding_fields(finding, data, directory, en);
    format!("{id} {extra} {label} {evidence}").to_lowercase()
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Sort {
    #[default]
    Name,
    Status,
    Other,
    Detail,
}
#[derive(Clone, Copy, Default)]
pub(super) struct Filter {
    pub state: usize,
    pub pid: Option<u32>,
    pub outcome: usize,
    pub exact: bool,
    pub hour: Option<analysis::ActivityHour>,
    pub span: Option<winordo::usage::TimeSpan>,
    wider: bool,
    origin: usize,
    start: usize,
    sort: Sort,
    descending: bool,
}

impl Filter {
    // Keep the whole group together. A process or time constraint takes
    // substantially more room than a single dropdown, especially in English.
    fn in_header(&self, page: Page, compact: bool, wide: bool) -> bool {
        match page {
            Page::Services => !compact && (self.pid.is_none() || wide),
            Page::Tasks => !compact,
            Page::Timeline => !compact && self.hour.is_none() && self.span.is_none(),
            Page::Search | Page::Optimizer => true,
            _ => false,
        }
    }

    fn span(&self) -> Option<winordo::usage::TimeSpan> {
        self.span.map(|mut v| {
            if self.wider {
                v.start = v.start.saturating_sub(30);
                v.end = v.end.saturating_add(30);
            }
            v
        })
    }

    fn constrained(&self) -> bool {
        self.state != 0
            || self.origin != 0
            || self.start != 0
            || self.outcome != 0
            || self.pid.is_some()
            || self.hour.is_some()
            || self.span.is_some()
    }

    fn clear_constraints(&mut self) {
        *self = Self {
            sort: self.sort,
            descending: self.descending,
            ..Default::default()
        };
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) enum Row {
    Service(usize),
    Task(usize),
    Event(usize),
    Issue(usize),
    History(usize),
}

impl Shell {
    pub(super) fn rebuild(&mut self, reset: bool) {
        self.motion.hot_row = None;
        self.hidden_matches = 0;
        self.list_cursor = None;
        if self.page == Page::Graph && self.graph.browsing() {
            self.rows.clear();
            self.filter_links(!reset);
            return;
        }
        if self.page == Page::Sources {
            self.rows.clear();
            self.find_sources(reset);
            return;
        }
        if self.page == Page::Trace {
            self.rows.clear();
            self.rebuild_trace(reset);
            return;
        }
        let mut rows = vec![];
        let q = self.query.trim();
        let f = &self.filter;
        let d = &self.data;
        // Count search hits before applying orthogonal filters. A filtered
        // list cannot prove that an item is missing from the inventory.
        let mut matches = 0usize;
        let mut has = |s: &str| {
            let hit = analysis::matches_query(s, q);
            matches += usize::from(hit);
            hit
        };
        if matches!(self.page, Page::Services | Page::Search | Page::Graph) {
            for (i, v) in d.services.iter().enumerate() {
                if !has(&self.index.services[i]) || (f.pid.is_some() && f.pid != v.pid) {
                    continue;
                }
                if f.state != 0
                    && [State::Running, State::Stopped, State::Paused][f.state - 1] != v.state
                {
                    continue;
                }
                if f.origin != 0
                    && [Origin::Windows, Origin::ThirdParty, Origin::Unknown][f.origin - 1]
                        != v.origin
                {
                    continue;
                }
                if f.start != 0
                    && Some(
                        [
                            Startup::Automatic,
                            Startup::Delayed,
                            Startup::Manual,
                            Startup::Disabled,
                        ][f.start - 1],
                    ) != v.startup
                {
                    continue;
                }
                rows.push(Row::Service(i));
            }
        }
        if matches!(self.page, Page::Tasks | Page::Search) {
            for (i, v) in d.tasks.iter().enumerate() {
                if !has(&self.index.tasks[i]) {
                    continue;
                }
                if f.state != 0
                    && [State::Running, State::Ready, State::Disabled, State::Queued][f.state - 1]
                        != v.state
                {
                    continue;
                }
                if f.outcome != 0
                    && [Outcome::Failure, Outcome::Success, Outcome::Unknown][f.outcome - 1]
                        != v.outcome()
                {
                    continue;
                }
                if f.origin != 0 {
                    const WINDOWS: &str = "\\Microsoft\\Windows\\";
                    let microsoft = v
                        .path
                        .get(..WINDOWS.len())
                        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(WINDOWS));
                    if (f.origin == 1 && !microsoft) || (f.origin == 2 && microsoft) {
                        continue;
                    }
                }
                rows.push(Row::Task(i));
            }
        }
        if matches!(self.page, Page::Services | Page::Tasks | Page::Search) {
            // Both inventory vectors are already in name order.
            if f.sort != Sort::Name {
                rows.sort_by_key(|r| match *r {
                    Row::Service(i) => {
                        let s = &d.services[i];
                        match f.sort {
                            Sort::Name => (0, i as i64),
                            Sort::Status => (s.state as i32, i as i64),
                            Sort::Other => (s.startup.map(|v| v as i32).unwrap_or(10), i as i64),
                            Sort::Detail => (0, s.pid.map(i64::from).unwrap_or(i64::MAX)),
                        }
                    }
                    Row::Task(i) => {
                        let t = &d.tasks[i];
                        match f.sort {
                            Sort::Name => (1, i as i64),
                            Sort::Status => (t.state as i32, i as i64),
                            Sort::Other => (0, t.next.unwrap_or(i64::MAX)),
                            Sort::Detail => (0, t.last.unwrap_or(i64::MAX)),
                        }
                    }
                    _ => unreachable!(),
                });
            }
            if f.descending {
                rows.reverse();
            }
        }
        if !q.is_empty()
            && f.sort == Sort::Name
            && !f.descending
            && matches!(
                self.page,
                Page::Search | Page::Graph | Page::Services | Page::Tasks
            )
        {
            rows.sort_by_cached_key(|r| match *r {
                Row::Service(i) => {
                    analysis::search_rank(&d.services[i].name, &d.services[i].display, q)
                }
                Row::Task(i) => analysis::search_rank(&d.tasks[i].path, d.tasks[i].name(), q),
                _ => u8::MAX,
            });
        }
        if self.page == Page::Timeline {
            let span = f.span();
            for (i, e) in d.events.iter().enumerate() {
                if !has(&self.index.events[i])
                    || f.hour
                        .is_some_and(|hour| !hour.contains(e.at) || e.at > d.collected_at)
                    || span.is_some_and(|span| !span.contains(e.at) || e.at > d.collected_at)
                {
                    continue;
                }
                let matched = match f.state {
                    1 => e.kind == EventKind::Failed,
                    2 => e.task_log,
                    3 => !e.task_log,
                    4 => e.event_id != 0,
                    5 => e.event_id == 0,
                    6 => e.task_log && matches!(e.event_id, 118 | 119),
                    7 => e.kind == EventKind::Executed,
                    _ => true,
                };
                if matched {
                    rows.push(Row::Event(i));
                }
            }
        }
        if self.page == Page::Optimizer {
            for (i, item) in self.index.findings.iter().enumerate() {
                let text = if q.is_empty() {
                    String::new()
                } else {
                    finding_search_text(item, d, &self.index.directory, self.en())
                };
                if !has(&text) {
                    continue;
                }
                let matched = match f.state {
                    1 => !matches!(item.issue, Issue::ThirdPartyAuto),
                    2 => matches!(item.issue, Issue::MissingFile(_)),
                    3 => matches!(item.issue, Issue::Frequent(_)),
                    4 => matches!(item.issue, Issue::Duplicate(_)),
                    5 => matches!(item.issue, Issue::ThirdPartyAuto),
                    6 => matches!(item.issue, Issue::ServiceFailure { .. }),
                    _ => true,
                };
                if matched {
                    rows.push(Row::Issue(i));
                }
            }
        }
        if self.page == Page::History {
            for (i, h) in self.records.iter().enumerate() {
                if !has(&h.before.target.name().to_lowercase()) {
                    continue;
                }
                let show = match f.state {
                    1 => h.status == "saved",
                    2 => h.status == "applied",
                    3 => h.status == "failed" || h.status == "pending",
                    _ => true,
                };
                if show {
                    rows.push(Row::History(i));
                }
            }
        }
        self.hidden_matches = matches.saturating_sub(rows.len());
        self.rows = rows;
        let default_root = self.page == Page::Graph && self.selected.is_none() && q.is_empty();
        if default_root
            && let Some(i) = winordo::dependency::starting_service(
                &self.index.graph,
                &self.data.services,
                self.graph.reverse(),
            )
        {
            self.selected = Some(Target::Service(self.data.services[i].name.clone()));
        }
        if matches!(
            self.page,
            Page::Services | Page::Tasks | Page::Graph | Page::Optimizer | Page::Search
        ) {
            if !self.checked.is_empty() {
                let present: BTreeSet<_> = self
                    .rows
                    .iter()
                    .filter_map(|r| self.row_target(*r))
                    .collect();
                self.checked.retain(|t| present.contains(t));
            }
            if self.selected.is_none() || !self.rows.iter().any(|&r| self.is_selected(r)) {
                self.selected = self.rows.first().and_then(|r| self.row_target(*r));
                if self.page == Page::Graph {
                    self.graph.reset();
                }
            }
        }
        if self.page == Page::History {
            let current: BTreeSet<_> = self
                .rows
                .iter()
                .filter_map(|r| match *r {
                    Row::History(i) => Some(self.records[i].id),
                    _ => None,
                })
                .collect();
            self.history_checked.retain(|id| current.contains(id));
            if self.history_id.is_none_or(|id| !current.contains(&id)) {
                self.history_id = current.last().copied();
            }
        }
        if default_root {
            self.scroll_selection();
        } else if reset {
            self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        }
    }

    fn row_target(&self, r: Row) -> Option<Target> {
        match r {
            Row::Service(i) => Some(Target::Service(self.data.services[i].name.clone())),
            Row::Task(i) => Some(Target::Task(self.data.tasks[i].path.clone())),
            Row::Event(i) => self.data.events[i].target.clone(),
            Row::Issue(i) => Some(self.index.findings[i].target.clone()),
            Row::History(i) => Some(self.records[i].before.target.clone()),
        }
    }

    fn is_selected(&self, row: Row) -> bool {
        match row {
            Row::Service(i) => {
                matches!(&self.selected, Some(Target::Service(n)) if n == &self.data.services[i].name)
            }
            Row::Task(i) => {
                matches!(&self.selected, Some(Target::Task(n)) if n == &self.data.tasks[i].path)
            }
            Row::Issue(i) => self.selected.as_ref() == Some(&self.index.findings[i].target),
            Row::History(i) => self.history_id == Some(self.records[i].id),
            Row::Event(_) => false,
        }
    }

    // Keyboard navigation only moves the visible selection. Batch membership
    // and all operation confirmations remain explicit pointer actions.
    pub(super) fn list_key(&mut self, key: &gpui::Keystroke, w: &mut Window, cx: &mut Cx) -> bool {
        if key.modifiers.control
            || key.modifiers.alt
            || key.modifiers.shift
            || !self.checked.is_empty()
            || !self.history_checked.is_empty()
            || !matches!(
                key.key.as_str(),
                "down" | "up" | "enter" | "pageup" | "pagedown"
            )
        {
            return false;
        }
        let in_search = self.search.focus_handle(cx).is_focused(w);
        if !in_search && !self.focus.is_focused(w) {
            return false;
        }
        if key.key == "enter"
            && self.page == Page::Search
            && self.list_cursor.is_none()
            && winordo::launch::lookup_input(&self.query).is_some()
        {
            let path = self.search.read(cx).value().to_string();
            self.lookup_program(&path, w, cx);
            return true;
        }
        if self.rows.is_empty() {
            if key.key == "enter"
                && self.page == Page::Search
                && !self.loading
                && let Some(problem) = self.search_problem()
            {
                self.investigate_search(problem, w, cx);
                return true;
            }
            return false;
        }
        let before = if matches!(self.page, Page::Timeline | Page::Optimizer) {
            // These rows are highlighted solely by the keyboard cursor.
            // If an item disappears, Enter must not open a different record.
            self.list_cursor
        } else {
            self.list_cursor
                .or_else(|| self.rows.iter().position(|&r| self.is_selected(r)))
        };
        if key.key == "enter" {
            if !matches!(self.page, Page::Search | Page::Optimizer | Page::Timeline) {
                return false;
            }
            let Some(row) = before
                .or((self.page == Page::Search).then_some(0))
                .and_then(|i| self.rows.get(i))
                .copied()
            else {
                return false;
            };
            self.select_row(row, w, cx);
            return true;
        }
        let delta = match key.key.as_str() {
            "up" => -1,
            "pageup" => -7,
            "pagedown" => 7,
            _ => 1,
        };
        let index = before.map_or(0, |i| {
            winordo::interaction::move_selection(i, self.rows.len(), delta)
        });
        self.list_cursor = Some(index);
        let row = self.rows[index];
        match row {
            Row::History(i) => self.history_id = Some(self.records[i].id),
            Row::Service(_) | Row::Task(_) => {
                self.selected = self.row_target(row);
                if self.page == Page::Graph {
                    self.graph.reset();
                }
            }
            _ => {}
        }
        self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        true
    }

    pub(super) fn scroll_selection(&mut self) {
        if let Some(index) = self.rows.iter().position(|r| self.is_selected(*r)) {
            self.scroll
                .scroll_to_item_strict(index, ScrollStrategy::Center);
        } else {
            self.selected = None;
            self.notice = Some(
                self.t(
                    "此项已不存在或无权查看",
                    "Item no longer available or access denied",
                )
                .into(),
            );
        }
    }

    // Keep the Tab sequence on the toolbar and empty-state actions, not on
    // every virtualized row. List navigation stays with the page and search.
    fn list_button(
        &self,
        id: &'static str,
        label: impl Into<gpui::SharedString>,
        icon: Option<I>,
        tone: Tone,
        cx: &Cx,
        click: impl Fn(&mut Self, &mut Window, &mut Cx) + 'static,
    ) -> Stateful<Div> {
        self.button(id, label, icon, tone, cx, click)
            .when(!self.busy, |button| button.focusable().tab_stop(true))
    }

    fn filters(&self, cx: &Cx) -> Div {
        let c = self.c;
        let en = self.en();
        let opts = |zh: &'static [&'static str], english: &'static [&'static str]| {
            if en { english } else { zh }
        };
        let mut choices = Vec::new();
        match self.page {
            Page::Services => {
                choices.push((
                    0,
                    self.filter.state,
                    opts(
                        &["全部状态", "运行中", "已停止", "已暂停"],
                        &["All states", "Running", "Stopped", "Paused"],
                    ),
                ));
                choices.push((
                    1,
                    self.filter.origin,
                    opts(
                        &["全部来源", "系统服务", "第三方", "未知来源"],
                        &["All origins", "Windows", "Third party", "Unknown"],
                    ),
                ));
                choices.push((
                    2,
                    self.filter.start,
                    opts(
                        &["启动类型", "自动", "自动（延迟）", "手动", "已禁用"],
                        &["Startup", "Automatic", "Delayed", "Manual", "Disabled"],
                    ),
                ));
            }
            Page::Tasks => {
                choices.push((
                    0,
                    self.filter.state,
                    opts(
                        &["全部状态", "运行中", "就绪", "已禁用", "排队中"],
                        &["All states", "Running", "Ready", "Disabled", "Queued"],
                    ),
                ));
                choices.push((
                    1,
                    self.filter.origin,
                    opts(
                        &["全部目录", "Windows 目录", "其他目录"],
                        &["All folders", "Windows", "Other folders"],
                    ),
                ));
                choices.push((
                    3,
                    self.filter.outcome,
                    opts(
                        &["全部结果", "失败", "成功", "未知"],
                        &["All results", "Failed", "Success", "Unknown"],
                    ),
                ));
            }
            Page::Timeline => choices.push((
                0,
                self.filter.state,
                opts(
                    &[
                        "全部活动",
                        "仅失败",
                        "计划任务",
                        "系统服务",
                        "仅事件日志",
                        "仅上次运行",
                        "开机或登录触发",
                        "启动程序或操作",
                    ],
                    &[
                        "All events",
                        "Failed",
                        "Tasks",
                        "Services",
                        "Event log",
                        "Last run",
                        "Startup or logon",
                        "Action or process",
                    ],
                ),
            )),
            Page::Optimizer => choices.push((
                0,
                self.filter.state,
                opts(
                    &[
                        "全部建议",
                        "待排查项",
                        "路径失效",
                        "高频运行",
                        "疑似重复",
                        "第三方自启",
                        "服务异常",
                    ],
                    &[
                        "All findings",
                        "Review",
                        "Missing",
                        "Frequent",
                        "Duplicate",
                        "Auto-start",
                        "Service failures",
                    ],
                ),
            )),
            Page::History => choices.push((
                0,
                self.filter.state,
                opts(
                    &["全部记录", "手动快照和导入", "修改成功", "失败或待核实"],
                    &[
                        "All records",
                        "Manual and imported",
                        "Applied",
                        "Check results",
                    ],
                ),
            )),
            _ => {}
        }
        let inline = self.filter.in_header(self.page, self.compact, self.wide);
        let mut row = line()
            .gap(px(design::BUTTON_GAP))
            .flex_shrink_0()
            .when(!inline, |row| row.w_full().flex_wrap());
        let mut filtered = false;
        for (kind, current, labels) in choices {
            filtered |= current > 0;
            let view = cx.weak_entity();
            let control = Button::new(("filter", kind as usize))
                .outline()
                .label(labels[current])
                .toggled(current > 0)
                .dropdown_caret(true)
                .rounded(px(design::RADIUS_CONTROL))
                .h(px(design::CONTROL_HEIGHT))
                .dropdown_menu(move |mut menu, _, _| {
                    for (value, label) in labels.iter().copied().enumerate() {
                        let view = view.clone();
                        menu = menu.item(
                            PopupMenuItem::new(label)
                                .checked(current == value)
                                .on_click(move |_, _, cx| {
                                    let _ = view.update(cx, |s, cx| {
                                        match kind {
                                            0 => s.filter.state = value,
                                            1 => s.filter.origin = value,
                                            2 => s.filter.start = value,
                                            _ => s.filter.outcome = value,
                                        }
                                        s.checked.clear();
                                        s.history_checked.clear();
                                        s.rebuild(true);
                                        cx.notify();
                                    });
                                }),
                        );
                    }
                    menu.min_w(px(155.))
                });
            row = row.child(control);
        }
        if let Some(pid) = self.filter.pid {
            row = row.child(self.list_button(
                "clear-pid",
                format!("PID {pid}"),
                Some(I::Close),
                Tone::Selected,
                cx,
                |s, w, cx| {
                    s.filter.pid = None;
                    s.checked.clear();
                    s.rebuild(true);
                    s.focus.focus(w, cx);
                },
            ));
        }
        if let Some(hour) = self.filter.hour {
            let label = format!(
                "{} – {}",
                timestamp(Some(hour.start), "%m-%d %H:%M"),
                timestamp(Some(hour.start + 3600), "%H:%M")
            );
            row = row.child(self.list_button(
                "clear-hour",
                label,
                Some(I::Close),
                Tone::Selected,
                cx,
                |s, w, cx| {
                    s.filter.hour = None;
                    s.rebuild(true);
                    s.focus.focus(w, cx);
                },
            ));
        }
        if let Some(span) = self.filter.span() {
            let label = format!(
                "{} – {}",
                timestamp(Some(span.start), "%m-%d %H:%M:%S"),
                timestamp(Some(span.end), "%H:%M:%S")
            );
            row = row
                .child(self.list_button(
                    "clear-span",
                    label,
                    Some(I::Close),
                    Tone::Selected,
                    cx,
                    |s, w, cx| {
                        s.filter.span = None;
                        s.filter.wider = false;
                        s.rebuild(true);
                        s.focus.focus(w, cx);
                    },
                ))
                .child(self.list_button(
                    "wider-events",
                    self.t("前后各 30 秒", "Extend ±30 s"),
                    None,
                    if self.filter.wider {
                        Tone::Selected
                    } else {
                        Tone::Neutral
                    },
                    cx,
                    |s, w, cx| {
                        s.filter.wider = !s.filter.wider;
                        s.rebuild(true);
                        if !w.last_input_was_keyboard() {
                            s.focus.focus(w, cx);
                        }
                    },
                ));
        }
        if filtered {
            let clear = self.t("清除筛选", "Clear filters");
            let help = if self.query.trim().is_empty() {
                clear
            } else {
                self.t("清除筛选，保留搜索", "Clear filters and keep the search")
            };
            row = row.child(
                self.list_button(
                    "reset",
                    if inline { "" } else { clear },
                    Some(I::Close),
                    Tone::Quiet,
                    cx,
                    |s, w, cx| s.clear_list_filters(w, cx),
                )
                .aria_label(help)
                .tooltip(move |w, cx| Tooltip::new(help).build(w, cx)),
            );
        }
        if self.page == Page::Timeline && self.filter.span.is_none() {
            row = row.child(
                text(
                    self.t(
                        "近 7 天 · 每个通道最多 1,024 条",
                        "7 days · up to 1,024 per channel",
                    ),
                    12.,
                    c.muted,
                )
                .truncate(),
            );
        }
        if self.page == Page::History {
            let [previous, next] = self.history.page_buttons_enabled();
            row = row.child(
                line()
                    .flex_shrink_0()
                    .gap(px(design::BUTTON_GAP))
                    .child(self.history_button(
                        "newer",
                        self.t("上一页", "Previous page"),
                        I::ChevronLeft,
                        previous,
                        cx,
                        |s, cx| s.move_history(false, cx),
                    ))
                    .child(self.history_button(
                        "older",
                        self.t("下一页", "Next page"),
                        I::ChevronRight,
                        next,
                        cx,
                        |s, cx| s.move_history(true, cx),
                    )),
            );
            if self.history.reading {
                row = row.child(text(self.t("读取中…", "Loading…"), 12., c.muted));
            }
        }
        let visible = self.rows.len();
        let hidden = self.hidden_matches;
        let count = if hidden > 0 {
            if en {
                format!("{visible} shown · {hidden} hidden")
            } else {
                format!("显示 {visible} 项 · 隐藏 {hidden} 项")
            }
        } else if en {
            format!("{visible} {}", if visible == 1 { "item" } else { "items" })
        } else {
            format!("{visible} 项")
        };
        row.when(!inline, |row| row.child(spacer()))
            .when(inline && self.page != Page::Search, |row| {
                row.child(div().w(px(1.)).h(px(16.)).mx_1().bg(c.line))
            })
            .child(
                text(count, design::CAPTION, c.muted)
                    .font_features(design::tabular())
                    .whitespace_nowrap()
                    .flex_shrink_0(),
            )
    }

    fn clear_list_filters(&mut self, w: &mut Window, cx: &mut Cx) {
        self.filter.clear_constraints();
        self.checked.clear();
        self.history_checked.clear();
        self.rebuild(true);
        self.focus.focus(w, cx);
    }

    fn batch_checkbox(
        &self,
        id: impl Into<gpui::ElementId>,
        label: impl Into<gpui::SharedString>,
        checked: gpui::Toggled,
    ) -> Stateful<Div> {
        let c = self.c;
        line()
            .id(id)
            .role(gpui::Role::CheckBox)
            .aria_label(label)
            .aria_toggled(checked)
            .cursor_pointer()
            .size(px(24.))
            .flex_shrink_0()
            .justify_center()
            .rounded(px(design::RADIUS_CONTROL))
            .hover(move |s| s.bg(c.hover))
            .child(
                line()
                    .size(px(15.))
                    .justify_center()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(c.subtle)
                    .when(checked != gpui::Toggled::False, |s| {
                        s.bg(c.primary).border_color(c.primary)
                    })
                    .when(checked == gpui::Toggled::True, |s| {
                        s.child(icon(I::Check, 13., gpui::white()))
                    })
                    .when(checked == gpui::Toggled::Mixed, |s| {
                        s.child(div().w(px(8.)).h(px(2.)).bg(gpui::white()))
                    }),
            )
    }

    fn columns(&self, cx: &Cx) -> Div {
        let c = self.c;
        let mut head = line()
            .w_full()
            .h(px(38.))
            .flex_shrink_0()
            .px_3()
            .gap_2()
            .bg(c.nav)
            .border_b_1()
            .border_color(c.line);
        let batch = matches!(self.page, Page::Tasks | Page::Services | Page::History);
        if batch {
            let count = if self.page == Page::History {
                self.history_checked.len()
            } else {
                self.checked.len()
            };
            let all = count == self.rows.len() && count > 0;
            let toggle = if all {
                self.t("清空选择", "Clear selection")
            } else {
                self.t("选择全部结果", "Select all results")
            };
            head = head.child(
                self.batch_checkbox(
                    "select-all",
                    toggle,
                    if count > 0 && !all {
                        gpui::Toggled::Mixed
                    } else {
                        all.into()
                    },
                )
                .tooltip(move |w, cx| Tooltip::new(toggle).build(w, cx))
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.checked.clear();
                    s.history_checked.clear();
                    if !all {
                        for row in &s.rows {
                            if let Row::History(i) = row {
                                s.history_checked.insert(s.records[*i].id);
                            } else if let Some(target) = s.row_target(*row) {
                                s.checked.insert(target);
                            }
                        }
                    }
                    cx.notify();
                })),
            );
        }
        let is_services = self.page == Page::Services;
        let is_search = self.page == Page::Search;
        if matches!(self.page, Page::Services | Page::Tasks | Page::Search) {
            if is_search {
                head = head.child(div().w(px(SEARCH_ICON_SIZE)).flex_shrink_0());
            }
            for (i, (label, kind, width)) in [
                (self.t("名称", "Name"), Sort::Name, 0.),
                (self.t("状态", "State"), Sort::Status, STATE_WIDTH),
                (
                    if is_services {
                        self.t("启动类型", "Startup")
                    } else {
                        self.t("下次执行", "Next run")
                    },
                    Sort::Other,
                    if is_services { 106. } else { 116. },
                ),
                (
                    if is_services {
                        "PID"
                    } else {
                        self.t("上次执行", "Last run")
                    },
                    Sort::Detail,
                    if is_services { 74. } else { 113. },
                ),
            ]
            .into_iter()
            .enumerate()
            {
                if ((self.compact || is_search) && i >= 2) || (!self.wide && i == 3) {
                    continue;
                }
                let active = self.filter.sort == kind;
                head = head.child(
                    line()
                        .id(("sort", i))
                        .gap_1()
                        .cursor_pointer()
                        .h_full()
                        .when(width == 0., |s| s.flex_1())
                        .when(width > 0., |s| s.w(px(width)).flex_shrink_0())
                        .hover(move |v| v.bg(c.hover))
                        .child(strong(
                            label,
                            design::CAPTION,
                            if active { c.accent } else { c.muted },
                        ))
                        .when(active, |s| {
                            s.child(icon(
                                if self.filter.descending {
                                    I::ArrowDown
                                } else {
                                    I::ArrowUp
                                },
                                12.,
                                c.accent,
                            ))
                        })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.filter.descending = s.filter.sort == kind && !s.filter.descending;
                            s.filter.sort = kind;
                            s.rebuild(true);
                            cx.notify();
                        })),
                );
            }
        } else if self.page == Page::History {
            head = head
                .child(text(self.t("快照 / 操作", "Snapshot / operation"), 12., c.muted).flex_1())
                .child(text(self.t("结果", "Status"), 12., c.muted).w(px(76.)));
        }
        head
    }

    fn select_row(&mut self, r: Row, w: &mut Window, cx: &mut Cx) {
        self.focus.focus(w, cx);
        self.list_cursor = None;
        match r {
            Row::Event(i) => self.event_detail(i, w, cx),
            Row::History(i) => {
                self.history_checked.clear();
                self.history_id = Some(self.records[i].id);
            }
            Row::Issue(i) => self.jump(self.index.findings[i].target.clone(), w, cx),
            _ if self.page == Page::Search => {
                if let Some(t) = self.row_target(r) {
                    self.jump(t, w, cx);
                }
            }
            _ => {
                self.selected = self.row_target(r);
                self.checked.clear();
            }
        }
        cx.notify();
    }

    pub(super) fn event_detail(&mut self, i: usize, _w: &mut Window, _cx: &mut Cx) {
        let Some(e) = self.data.events.get(i) else {
            return;
        };
        let snapshot = EventDetails::capture(
            &self.data,
            e,
            self.en(),
            self.event_label(e),
            e.code.map(|code| self.result_text(code)),
        );
        self.dialog = Some(Dialog::Event(Box::new(snapshot)));
    }

    fn row_label(&self, value: String, secondary: bool, active: bool) -> Div {
        let c = self.c;
        let size = if secondary {
            design::CAPTION
        } else {
            design::BODY
        } + self.reading_step();
        c.matched_text(
            value,
            &self.query,
            size,
            if secondary { c.muted } else { c.text },
        )
        .when(active && !secondary, |v| {
            v.font_weight(gpui::FontWeight::SEMIBOLD)
        })
        .truncate()
    }

    fn row_badge(&self, label: &'static str, color: gpui::Hsla) -> Div {
        let badge = if self.query.trim().is_empty() {
            text(label, design::CAPTION, color)
        } else {
            self.c
                .matched_text(label.to_owned(), &self.query, design::CAPTION, color)
        };
        badge
            .whitespace_nowrap()
            .flex_shrink_0()
            .line_height(px(design::PILL_HEIGHT))
            .px(px(design::PILL_PADDING_X))
            .rounded(px(design::RADIUS_CONTROL))
            .bg(color.alpha(design::BADGE_STRENGTH))
    }

    fn row(&self, i: usize, window: &mut Window, cx: &mut Cx) -> Stateful<Div> {
        let r = self.rows[i];
        let c = self.c;
        let target = self.row_target(r);
        let (active, checked) = match r {
            Row::History(j) => (
                self.history_checked.is_empty() && self.history_id == Some(self.records[j].id),
                self.history_checked.contains(&self.records[j].id),
            ),
            Row::Event(_) | Row::Issue(_) => (self.list_cursor == Some(i), false),
            _ => (
                self.checked.is_empty() && target == self.selected,
                target.as_ref().is_some_and(|t| self.checked.contains(t)),
            ),
        };
        // Only visible rows are mounted. Keep hover feedback separate from
        // selection, which must follow the keyboard without a delayed fade.
        let hot = motion::hover(("row-hover", i), self.motion.hot_row == Some(i), window, cx);
        let mut row = line()
            .id(("row", i))
            .w_full()
            .h(px(self.inventory_row_height()))
            .px_3()
            .gap_2()
            .cursor_pointer()
            .overflow_hidden()
            .border_b_1()
            .border_color(c.line.alpha(0.60))
            .bg(if active {
                c.tint
            } else if checked {
                c.tint.alpha(0.50 + hot * 0.34)
            } else {
                c.hover.alpha(0.74 * hot)
            })
            .relative()
            .when(active, |el| {
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(10.))
                        .bottom(px(10.))
                        .w(px(3.))
                        .rounded_full()
                        .bg(c.accent),
                )
            })
            .on_hover(cx.listener(move |s, inside: &bool, _, cx| {
                if *inside {
                    s.motion.hot_row = Some(i);
                } else if s.motion.hot_row == Some(i) {
                    s.motion.hot_row = None;
                }
                cx.notify();
            }))
            .on_click(cx.listener(move |s, _, w, cx| s.select_row(r, w, cx)));
        if matches!(self.page, Page::Services | Page::Tasks | Page::History) {
            let name = target.as_ref().map(Target::name).unwrap_or_default();
            row = row.child(
                self.batch_checkbox(("check", i), name.to_owned(), checked.into())
                    .on_click(cx.listener(move |s, _, _, cx| {
                        cx.stop_propagation();
                        if let Row::History(j) = r {
                            let id = s.records[j].id;
                            if !s.history_checked.remove(&id) {
                                s.history_checked.insert(id);
                            }
                        } else if let Some(t) = s.row_target(r)
                            && !s.checked.remove(&t)
                        {
                            s.checked.insert(t);
                        }
                        cx.notify();
                    })),
            );
        }
        match r {
            Row::Service(_) | Row::Task(_) => {
                let (title, sub, state, extra, symbol, title_is_identifier) = match r {
                    Row::Service(j) => {
                        let v = &self.data.services[j];
                        let use_name = v.display.is_empty() || v.name == v.display;
                        (
                            if use_name {
                                v.name.clone()
                            } else {
                                v.display.clone()
                            },
                            if use_name {
                                v.vendor.clone()
                            } else {
                                v.name.clone()
                            },
                            v.state,
                            self.startup(v.startup).to_owned(),
                            I::Boxes,
                            use_name,
                        )
                    }
                    Row::Task(j) => {
                        let v = &self.data.tasks[j];
                        (
                            v.name().to_owned(),
                            v.path.clone(),
                            v.state,
                            timestamp(v.next, "%m-%d %H:%M"),
                            I::ListChecks,
                            true,
                        )
                    }
                    _ => unreachable!(),
                };
                // A service's secondary line is its internal name or a vendor.
                // Tasks always show the task name followed by its full path.
                let sub_is_identifier = matches!(r, Row::Task(_)) || !title_is_identifier;
                let (label, color) = self.state(state);
                let hint =
                    match_hint::missing_word(&self.query, &title, &sub).and_then(|word| match r {
                        Row::Service(j) => match_hint::service(&self.data.services[j], word),
                        Row::Task(j) => match_hint::task(&self.data.tasks[j], word),
                        _ => None,
                    });
                row = row
                    .when(self.page == Page::Search, |l| {
                        l.child(icon(symbol, SEARCH_ICON_SIZE, c.accent))
                    })
                    .child(
                        stack()
                            .flex_1()
                            .overflow_hidden()
                            .child(
                                self.row_label(title, false, active)
                                    .when(title_is_identifier, truncate_identifier),
                            )
                            .when(!sub.is_empty() || hint.is_some(), |v| {
                                v.child(
                                    line()
                                        .gap(px(7.))
                                        .when_some(hint, |line, (zh, en)| {
                                            line.child(
                                                text(
                                                    self.t(zh, en),
                                                    design::CAPTION + self.reading_step(),
                                                    c.accent,
                                                )
                                                .whitespace_nowrap()
                                                .flex_shrink_0(),
                                            )
                                        })
                                        .when(!sub.is_empty(), |line| {
                                            line.child(
                                                self.row_label(sub, true, active)
                                                    .when(sub_is_identifier, truncate_identifier)
                                                    .flex_1(),
                                            )
                                        }),
                                )
                            }),
                    )
                    .child(
                        line()
                            .w(px(STATE_WIDTH))
                            .gap(px(design::PILL_GAP))
                            .flex_shrink_0()
                            .child(dot(color))
                            .child(
                                text(label, design::CAPTION + self.reading_step(), c.muted)
                                    .whitespace_nowrap(),
                            ),
                    );
                if !self.compact && self.page != Page::Search {
                    let service = self.page == Page::Services;
                    row = row.child(
                        text(extra, 13. + self.reading_step(), c.muted)
                            .font_features(design::tabular())
                            .w(px(if service { 106. } else { 116. }))
                            .flex_shrink_0()
                            .truncate(),
                    );
                    if self.wide {
                        let (value, fg) = match r {
                            Row::Service(j) => (
                                self.data.services[j]
                                    .pid
                                    .map(|pid| pid.to_string())
                                    .unwrap_or_else(|| "—".into()),
                                c.muted,
                            ),
                            Row::Task(j) => {
                                let task = &self.data.tasks[j];
                                (
                                    timestamp(task.last, "%m-%d %H:%M"),
                                    if task.outcome() == Outcome::Failure {
                                        c.bad
                                    } else {
                                        c.muted
                                    },
                                )
                            }
                            _ => unreachable!(),
                        };
                        row = row.child(
                            text(value, 13. + self.reading_step(), fg)
                                .font_features(design::tabular())
                                .w(px(if service { 74. } else { 113. }))
                                .flex_shrink_0()
                                .truncate(),
                        );
                    }
                }
            }
            Row::Event(j) => {
                let e = &self.data.events[j];
                let (label, color) = self.event_label(e);
                let (page, title, context) = event_identity(e, &self.query, self.en());
                let mut caption = analysis::event_source(e, self.en());
                let stamp = timestamp(Some(e.at), "%m-%d  %H:%M:%S");
                let source = caption.len();
                if !context.is_empty() {
                    caption.push_str(" · ");
                    caption.push_str(context);
                }
                let full = if e.label.is_empty() { title } else { &e.label };
                let heading = truncate_identifier(self.row_label(title.to_owned(), false, active))
                    .id("event-title")
                    .when(e.task_log && full.contains('\\'), |v| {
                        let path = gpui::SharedString::from(full.to_owned());
                        v.tooltip(move |w, cx| row_tooltip(path.clone()).build(w, cx))
                    });
                // The accessible task name already contains the parent folder.
                let detail = if e.task_log {
                    &caption[..source]
                } else {
                    &caption
                };
                row = row
                    .role(gpui::Role::Button)
                    .aria_label(format!("{} · {full} · {label}", page.label(self.en())))
                    .aria_description(format!("{stamp} · {detail}"))
                    .child(
                        c.matched_text(stamp, &self.query, 13., c.muted)
                            .font_features(design::tabular())
                            .whitespace_nowrap()
                            .flex_shrink_0()
                            .w(px(110.)),
                    )
                    .child(page.page_icon(
                        active,
                        design::NAV_ICON_SIZE,
                        if active { c.accent } else { c.muted },
                    ))
                    .child(
                        stack()
                            .flex_1()
                            .overflow_hidden()
                            .child(heading)
                            .child(truncate_identifier(self.row_label(caption, true, active))),
                    )
                    .child(self.row_badge(label, color))
                    .child(icon(I::ChevronRight, 15., c.subtle));
            }
            Row::Issue(j) => {
                let f = &self.index.findings[j];
                let (page, title, alias) = finding_identity(
                    &f.target,
                    &self.data,
                    &self.index.directory,
                    &self.query,
                    self.en(),
                );
                let (label, note, color) = self.issue(f);
                let kind = page.label(self.en());
                let name = if page == Page::Services && !alias.is_empty() {
                    format!("{kind} · {title} · {alias} · {label}")
                } else {
                    format!("{kind} · {} · {label}", f.target.name())
                };
                let tip = SharedString::from(format!("{name}\n{note}"));
                let heading = |part: &str, secondary| {
                    truncate_identifier(self.row_label(part.to_owned(), secondary, active))
                };
                row = row
                    .role(gpui::Role::Button)
                    .aria_label(name)
                    .aria_description(note.clone())
                    .tooltip(move |w, cx| row_tooltip(tip.clone()).build(w, cx))
                    .child(page.page_icon(
                        active,
                        design::NAV_ICON_SIZE,
                        if active { c.accent } else { c.muted },
                    ))
                    .child(
                        stack()
                            .flex_1()
                            .overflow_hidden()
                            .child(
                                line()
                                    .gap_2()
                                    .child(heading(title, false))
                                    .when(!alias.is_empty(), |l| l.child(heading(alias, true))),
                            )
                            .child(self.row_label(note, true, active).when(
                                matches!(f.issue, Issue::MissingFile(_) | Issue::Duplicate(_)),
                                truncate_identifier,
                            )),
                    )
                    .child(self.row_badge(label, color))
                    .child(icon(I::ChevronRight, 15., c.subtle));
            }
            Row::History(j) => {
                let h = &self.records[j];
                let (status, color) = self.history_status(h);
                row = row
                    .child(
                        stack()
                            .flex_1()
                            .overflow_hidden()
                            .child(truncate_identifier(self.row_label(
                                h.before.target.name().to_owned(),
                                false,
                                active,
                            )))
                            .child(self.row_label(
                                format!(
                                    "{}   {}",
                                    timestamp(Some(h.at), "%m-%d %H:%M:%S"),
                                    self.history_action(h)
                                ),
                                true,
                                active,
                            )),
                    )
                    .child(line().w(px(76.)).child(pill(status, color)));
            }
        }
        row
    }

    fn issue(&self, finding: &Finding) -> (&'static str, String, gpui::Hsla) {
        let c = self.c;
        let (label, evidence) =
            finding_fields(finding, &self.data, &self.index.directory, self.en());
        let (note, color) = match &finding.issue {
            Issue::ServiceFailure { .. } => (
                format!(
                    "{evidence} · {}",
                    self.t(
                        "请检查事件和依赖，服务可能已恢复",
                        "Check logs and dependencies. It may have recovered."
                    )
                ),
                c.bad,
            ),
            Issue::MissingFile(_) => (
                format!(
                    "{} · {evidence}",
                    self.t(
                        "文件未找到，先核对路径和软件安装状态",
                        "File not found. Check installation and path."
                    )
                ),
                c.bad,
            ),
            Issue::Frequent(_) => (
                format!(
                    "{evidence}{}",
                    self.t(
                        "，调整频率可能延误同步",
                        ". Lower frequency can delay sync."
                    )
                ),
                c.warn,
            ),
            Issue::Duplicate(_) => (
                format!(
                    "{} · {evidence}",
                    self.t(
                        "定义相似，停用前请核实用途",
                        "Compare purpose before disabling"
                    )
                ),
                c.warn,
            ),
            Issue::ThirdPartyAuto => (
                if evidence.is_empty() {
                    self.t(
                        "请核实服务用途和文件签名",
                        "Check service purpose and file signature.",
                    )
                    .into()
                } else {
                    evidence.into_owned()
                },
                c.accent,
            ),
        };
        (label, note, color)
    }

    fn excluded_item(&self) -> Option<Div> {
        if self.hidden_matches != 1 || !self.rows.is_empty() || self.query.trim().is_empty() {
            return None;
        }
        let matches = |text: &String| analysis::matches_query(text, self.query.trim());
        let (name, state, icon_name, identifier) = match self.page {
            Page::Services => {
                let svc = self
                    .data
                    .services
                    .get(self.index.services.iter().position(matches)?)?;
                let title = if svc.display.is_empty() {
                    &svc.name
                } else {
                    &svc.display
                };
                (title.as_str(), svc.state, I::Server, title == &svc.name)
            }
            Page::Tasks => {
                let task = self
                    .data
                    .tasks
                    .get(self.index.tasks.iter().position(matches)?)?;
                (task.path.as_str(), task.state, I::Calendar, true)
            }
            _ => return None,
        };
        let c = self.c;
        let (label, fg) = self.state(state);
        Some(
            line()
                .max_w(px(480.))
                .px_4()
                .py_2()
                .rounded(px(8.))
                .bg(c.bg)
                .gap_3()
                .child(icon(icon_name, 16., c.accent))
                .child(strong(name.to_string(), 14., c.text).when_else(
                    identifier,
                    truncate_identifier,
                    |v| v.truncate(),
                ))
                .child(pill(label, fg)),
        )
    }

    fn empty_list(&self, cx: &Cx) -> Div {
        if self.loading || (self.page == Page::History && self.history.reading) {
            return self.empty(self.t("正在读取…", "Loading…"));
        }
        let n = self.hidden_matches;
        let searched = !self.query.trim().is_empty();
        let constrained = self.filter.constrained();
        let mut blank = if searched && n > 0 {
            self.empty(if self.en() {
                format!("Hidden by filters · {n} matches")
            } else {
                format!("有 {n} 项匹配搜索，被当前筛选条件隐藏")
            })
            .when_some(self.excluded_item(), |el, item| el.child(item))
        } else if searched {
            self.empty(self.t(
                "当前读取的数据中没有匹配的项目",
                "No matches in the loaded data",
            ))
        } else if self.filter.span.is_some() && self.filter.state == 0 {
            self.empty(self.t(
                "这段时间没有可用的活动记录",
                "No activity records available for this interval",
            ))
            .child(text(
                if self.filter.wider {
                    self.t(
                        "时间已向前后各延长 30 秒。可以按 F5 重新读取日志。",
                        "Extended by 30 s on each side. Press F5 to refresh the logs.",
                    )
                } else {
                    self.t(
                        "可尝试前后各延长 30 秒。未记录的活动不会出现在这里。",
                        "Try extending by 30 seconds. Unlogged events cannot be shown.",
                    )
                },
                13.,
                self.c.muted,
            ))
        } else if constrained {
            self.empty(self.t("没有符合当前条件的项目", "No items match these filters"))
        } else if self.page == Page::History {
            self.empty(self.t(
                "还没有配置快照或操作记录",
                "No snapshots or changes recorded yet",
            ))
        } else if self.page == Page::Timeline {
            self.empty(self.t("没有可用的活动记录", "No activity records available"))
        } else {
            self.empty(self.t("暂无项目", "No items available"))
        };
        let mut buttons = line().gap_2();
        if constrained && (!searched || n > 0) {
            buttons = buttons.child(self.list_button(
                "relax-filters",
                if searched {
                    self.t("保留搜索，清除筛选", "Keep search, clear filters")
                } else {
                    self.t("清除筛选", "Clear filters")
                },
                Some(I::ListFilter),
                Tone::Selected,
                cx,
                |s, w, cx| s.clear_list_filters(w, cx),
            ));
        }
        if searched {
            buttons = buttons.child(self.list_button(
                "clear-query-only",
                self.t("清除搜索", "Clear search"),
                Some(I::Close),
                if n == 0 { Tone::Selected } else { Tone::Quiet },
                cx,
                |s, w, cx| s.clear_query(w, cx),
            ));
        }
        if searched || constrained {
            blank = blank.child(buttons);
        }
        blank
    }

    fn review_context(&self, cx: &Cx) -> Div {
        let c = self.c;
        let note = self.t(
            "时间相近只能提供线索。请核对进程和事件来源。",
            "Timing alone does not establish a cause. Check the process and event source.",
        );
        line()
            .w_full()
            .flex_shrink_0()
            .rounded(px(9.))
            .bg(c.tint)
            .py_1()
            .px_3()
            .gap_2()
            .child(icon(I::Activity, 16., c.accent))
            .child(text(note, 13., c.text).truncate())
            .child(spacer())
            .child(self.list_button(
                "return-to-review",
                self.t("返回资源表", "Back to usage"),
                Some(I::ArrowLeft),
                Tone::Quiet,
                cx,
                |s, w, cx| s.visit(false, w, cx),
            ))
    }

    pub(super) fn list_view(&self, cx: &Cx) -> Div {
        let c = self.c;
        let mut table = self.panel().flex_1().relative().overflow_hidden();
        if self.page == Page::Search
            && self.rows.is_empty()
            && !self.loading
            && let Some(problem) = self.search_problem()
        {
            return table.child(self.investigation_card(problem, cx));
        }
        if self.page == Page::History
            && !self.history.reading
            && self.history.previous.is_empty()
            && self.records.is_empty()
            && self.filter.state == 0
            && self.query.is_empty()
            && self.notice.is_none()
        {
            return table.child(self.history_welcome(cx));
        }
        if !self.rows.is_empty() && !matches!(self.page, Page::Timeline | Page::Optimizer) {
            table = table.child(self.columns(cx));
        }
        table = if self.rows.is_empty() {
            table.child(self.empty_list(cx))
        } else {
            table.child(
                div()
                    .relative()
                    .min_h_0()
                    .flex_1()
                    .child(
                        uniform_list(
                            "inventory",
                            self.rows.len(),
                            cx.processor(move |s, range: std::ops::Range<usize>, w, cx| {
                                range.map(|i| s.row(i, w, cx)).collect::<Vec<_>>()
                            }),
                        )
                        .track_scroll(&self.scroll)
                        .size_full(),
                    )
                    .child(Scrollbar::vertical(&self.scroll).viewport_from_layout()),
            )
        };
        let area = line().items_stretch().min_h_0().w_full().flex_1();
        let area = if !self.rows.is_empty()
            && matches!(self.page, Page::Services | Page::Tasks | Page::History)
        {
            use gpui_kit::component::resizable::{h_resizable, resizable_panel};
            let detail = if self.page == Page::History {
                self.history_detail(cx)
            } else {
                self.inspector(cx)
            };
            let scroll_id = if !self.checked.is_empty() || !self.history_checked.is_empty() {
                String::from("batch-details")
            } else if self.page == Page::History {
                format!("record-{}", self.history_id.unwrap_or_default())
            } else {
                format!(
                    "inspector-{}",
                    self.selected.as_ref().map(Target::name).unwrap_or_default()
                )
            };
            let width = if self.compact {
                308.
            } else if self.wide {
                368.
            } else {
                340.
            };
            let min_list = if self.compact {
                292.
            } else if self.wide {
                551.
            } else {
                450.
            };
            let details = self.panel().size_full().overflow_hidden().child(
                stack()
                    .size_full()
                    .overflow_y_scrollbar()
                    .id(scroll_id.clone())
                    .child(motion::reveal(scroll_id, detail, 7.)),
            );
            area.child(
                h_resizable("list-and-details")
                    .with_state(&self.split)
                    .child(
                        resizable_panel()
                            .size_range(px(min_list)..px(10000.))
                            .pr(px(6.))
                            .child(table),
                    )
                    .child(
                        resizable_panel()
                            .size(px(width))
                            .size_range(px(278.)..px(574.))
                            .pl(px(6.))
                            .child(details),
                    ),
            )
        } else {
            area.child(table)
        };
        let mut view = stack().flex_1().gap(px(if self.short {
            design::PAGE_SHORT_GAP
        } else {
            design::PAGE_GAP
        }));
        if self.page == Page::Optimizer {
            let tip = self.t(
                "建议仅供排查。文件缺失不代表软件已卸载。调整前请核实用途、签名和依赖，避免影响驱动、更新或同步。",
                "Review only. Missing files don’t prove removal. Check purpose, publisher and dependencies to protect drivers and updates.",
            );
            view = view.child(text(tip, 13., c.muted));
        }
        if self.page == Page::Timeline && self.filter.span.is_some() {
            view = view.child(self.review_context(cx));
        }
        view.when(
            !self.filter.in_header(self.page, self.compact, self.wide),
            |v| v.child(self.filters(cx)),
        )
        .child(area)
    }

    pub(super) fn toolbar(&self, cx: &Cx) -> Vec<AnyElement> {
        let mut items = vec![];
        let inline = self.filter.in_header(self.page, self.compact, self.wide);
        match self.page {
            Page::Home => {
                let drop_hint = self.t(
                    "拖入应用图标，查看相关服务和计划任务",
                    "Drop an app icon to find its services and scheduled tasks",
                );
                items.push(
                    self.list_button(
                        "check-source",
                        self.t("查应用服务", "App services"),
                        Some(I::FolderInput),
                        Tone::Selected,
                        cx,
                        |s, w, cx| s.navigate(Page::Sources, w, cx),
                    )
                    .tooltip(move |w, cx| Tooltip::new(drop_hint).build(w, cx))
                    .into_any_element(),
                );
                items.push(
                    self.list_button(
                        "usage-link",
                        self.t("资源表", "Service usage"),
                        Some(I::ChartColumn),
                        Tone::Neutral,
                        cx,
                        |s, w, cx| s.navigate(Page::Hosts, w, cx),
                    )
                    .into_any_element(),
                );
                items.push(
                    self.list_button(
                        "trace-link",
                        self.t("闪窗排查", "Window trace"),
                        Some(I::ScanSearch),
                        Tone::Primary,
                        cx,
                        |s, w, cx| s.navigate(Page::Trace, w, cx),
                    )
                    .into_any_element(),
                );
            }
            Page::Trace | Page::Timeline => {
                items.push(
                    self.segments(
                        "activity-mode",
                        [
                            self.t("活动列表", "Activity"),
                            self.t("闪窗排查", "Window trace"),
                        ],
                        usize::from(self.page == Page::Trace),
                        cx,
                        |s, i, w, cx| {
                            s.navigate(if i == 0 { Page::Timeline } else { Page::Trace }, w, cx)
                        },
                    )
                    .into_any_element(),
                );
                items.push(spacer().into_any_element());
            }
            Page::Tasks => {
                if inline {
                    items.push(self.filters(cx).into_any_element());
                    items.push(
                        div()
                            .w(px(1.))
                            .h(px(18.))
                            .mx_1()
                            .bg(self.c.line)
                            .into_any_element(),
                    );
                }
                items.push(
                    self.list_button(
                        "import-xml",
                        self.t("导入 XML", "Import XML"),
                        Some(I::Upload),
                        Tone::Neutral,
                        cx,
                        |s, w, cx| s.import(false, w, cx),
                    )
                    .into_any_element(),
                );
                items.push(
                    self.list_button(
                        "create-task",
                        self.t("新建任务", "New task"),
                        Some(I::Plus),
                        Tone::Primary,
                        cx,
                        |s, w, cx| s.editor(None, w, cx),
                    )
                    .aria_keyshortcuts("Ctrl+N")
                    .into_any_element(),
                );
            }
            Page::Calendar => return self.calendar_tools(cx),
            Page::Sources => {
                if self.has_source_results() {
                    items.push(
                        self.list_button(
                            "select-program",
                            self.t("选择其他应用", "Choose app"),
                            Some(I::FolderOpen),
                            Tone::Selected,
                            cx,
                            |s, w, cx| s.choose_program(w, cx),
                        )
                        .aria_keyshortcuts("Ctrl+O")
                        .into_any_element(),
                    );
                }
            }
            Page::Search if winordo::launch::lookup_input(&self.query).is_some() => {
                items.push(
                    self.list_button(
                        "search-where",
                        self.t("查应用服务", "App services"),
                        Some(I::FolderInput),
                        Tone::Selected,
                        cx,
                        |s, w, cx| {
                            let query = s.search.read(cx).value().to_string();
                            s.lookup_program(&query, w, cx);
                        },
                    )
                    .into_any_element(),
                );
            }
            Page::Search if !self.rows.is_empty() => {
                if let Some(button) = self.search_suggestion(cx) {
                    items.push(button.into_any_element());
                }
            }
            Page::Graph => return self.graph_tools(cx),
            Page::History => return self.history_tools(cx),
            Page::Services | Page::Hosts => {
                items.push(
                    self.segments(
                        "host-mode",
                        service_view_labels(self.en()),
                        usize::from(self.page == Page::Hosts),
                        cx,
                        |s, i, w, cx| {
                            s.navigate(if i == 0 { Page::Services } else { Page::Hosts }, w, cx)
                        },
                    )
                    .into_any_element(),
                );
                items.push(spacer().into_any_element());
            }
            _ => {}
        }
        if self.page != Page::Tasks && inline {
            items.push(self.filters(cx).into_any_element());
        }
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winordo::usage::TimeSpan;

    fn task_property() -> Event {
        Event {
            at: 0,
            label: r"\应用\同步\Update".into(),
            target: None,
            task_log: true,
            event_id: 0,
            record_id: 0,
            kind: EventKind::Other,
            detail: String::new(),
            instance: None,
            process_id: None,
            code: None,
            image: None,
        }
    }

    #[test]
    fn event_details_keep_history_separate_from_the_configuration_at_open() {
        let mut event = task_property();
        event.target = Some(Target::Task(event.label.clone()));
        event.event_id = 201;
        event.record_id = 1234;
        event.kind = EventKind::Failed;
        event.instance = Some("{run-a}".into());
        event.detail = "ActionName=old.exe · ResultCode=5".into();
        event.code = Some(5);
        let start = Event {
            event_id: 100,
            record_id: 1233,
            kind: EventKind::Started,
            detail: "earlier step".into(),
            code: None,
            ..event.clone()
        };
        let other = Event {
            instance: Some("{run-b}".into()),
            detail: "unrelated".into(),
            ..start.clone()
        };
        let mut data = Inventory {
            events: vec![event.clone(), other, start],
            tasks: vec![Task {
                path: event.label.clone(),
                actions: vec![Program {
                    path: "now.exe".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let details = EventDetails::capture(
            &data,
            &event,
            true,
            ("Failed", gpui::black()),
            Some("0x00000005".into()),
        );
        data.tasks.clear();
        data.events.clear();
        assert_eq!(&*details.title, "Update");
        assert_eq!(details.identifier.as_deref(), Some(event.label.as_str()));
        assert!(details.channel.ends_with("TaskScheduler/Operational"));
        let ids = details.ids.unwrap();
        assert!(ids.contains("201") && ids.contains("1234"));
        assert_eq!(details.result.as_deref(), Some("0x00000005"));
        assert_eq!(&*details.fields, event.detail);
        let steps = details.steps.unwrap();
        assert!(steps.lines().next().unwrap().contains("earlier step"));
        assert_eq!(steps.lines().count(), 2);
        assert!(!steps.contains("unrelated"));
        let (target, command) = details.current.unwrap();
        assert_eq!(Some(target), event.target);
        assert_eq!(command.trim(), "now.exe");
    }

    #[test]
    fn task_properties_and_unknown_targets_do_not_invent_log_or_navigation_links() {
        let data = Inventory::default();
        let capture = |event: &Event| {
            EventDetails::capture(&data, event, false, ("上次运行", gpui::black()), None)
        };
        let property = capture(&task_property());
        assert!(property.channel.contains("不代表完整历史"));
        assert!(property.ids.is_none() && property.steps.is_none());
        let unknown = capture(&Event {
            label: String::new(),
            task_log: false,
            event_id: 7040,
            ..task_property()
        });
        assert_eq!(&*unknown.title, "未知目标");
        assert_eq!(unknown.channel, "System · Service Control Manager");
        assert!(unknown.identifier.is_none() && unknown.current.is_none());
    }

    #[test]
    fn timeline_preserves_task_suffixes_and_cross_folder_matches() {
        let mut event = task_property();
        let (page, name, folder) = event_identity(&event, "同步 update", false);
        assert_eq!(
            (page, name, folder),
            (Page::Tasks, "Update", r"\应用\同步\")
        );
        assert_eq!(format!("{folder}{name}"), event.label);
        assert_eq!(
            event_identity(&event, r"同步\up", true),
            (Page::Tasks, event.label.as_str(), "")
        );
        event.event_id = 100;
        event.label = r"\Update".into();
        assert_eq!(
            event_identity(&event, "", false),
            (Page::Tasks, "Update", r"\（根目录）")
        );
        event.task_log = false;
        event.event_id = 7036;
        event.label = "Print service".into();
        event.target = Some(Target::Service("Spooler".into()));
        assert_eq!(
            event_identity(&event, "", true),
            (Page::Services, "Print service", "Spooler")
        );
        event.label.clear();
        event.target = None;
        assert_eq!(
            event_identity(&event, "", true),
            (Page::Timeline, "Unknown target", "")
        );
    }

    #[test]
    fn startup_findings_show_distinct_file_metadata_without_commands() {
        let data = Inventory {
            services: vec![
                Service {
                    name: "SyncSvc".into(),
                    display: " 同步服务 ".into(),
                    vendor: "Example Labs".into(),
                    file: r"C:\Users\private\sync.exe".into(),
                    command: "sync.exe --token private".into(),
                    ..Service::default()
                },
                Service {
                    name: "Agent".into(),
                    display: "agent".into(),
                    vendor: "Tool".into(),
                    file: "bin/tool".into(),
                    ..Service::default()
                },
                Service {
                    name: "Empty".into(),
                    ..Service::default()
                },
            ],
            ..Inventory::default()
        };
        let directory = graph::Directory::build(&data);
        let context = |name: &str, issue| {
            let finding = Finding {
                target: Target::Service(name.into()),
                issue,
            };
            startup_context(&finding, &data, &directory)
        };
        assert_eq!(
            context("SyncSvc", Issue::ThirdPartyAuto).as_deref(),
            Some("Example Labs · sync.exe")
        );
        assert_eq!(
            context("Agent", Issue::ThirdPartyAuto).as_deref(),
            Some("Tool")
        );
        assert_eq!(context("Empty", Issue::ThirdPartyAuto), None);
        assert_eq!(context("Gone", Issue::ThirdPartyAuto), None);
        assert_eq!(
            context("SyncSvc", Issue::MissingFile("missing.exe".into())),
            None
        );
        let startup = Finding {
            target: Target::Service("SyncSvc".into()),
            issue: Issue::ThirdPartyAuto,
        };
        let text = finding_search_text(&startup, &data, &directory, true);
        assert!(analysis::matches_query(
            &text,
            "auto-start 同步服务 syncsvc labs .exe"
        ));
        assert!(!analysis::matches_query(&text, "private"));
    }

    #[test]
    fn optimizer_headings_distinguish_equal_titles_and_keep_full_path_matches() {
        let data = Inventory {
            services: ["SyncA", "SyncB"]
                .map(|name| Service {
                    name: name.into(),
                    display: " 同步服务 ".into(),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        let directory = graph::Directory::build(&data);
        for name in ["SyncA", "SyncB"] {
            let target = Target::Service(name.into());
            assert_eq!(
                finding_identity(&target, &data, &directory, "", false),
                (Page::Services, "同步服务", name)
            );
        }
        for folder in [r"\个人\", r"\项目\共享\"] {
            let target = Target::Task(format!("{folder}同步"));
            assert_eq!(
                finding_identity(&target, &data, &directory, "", false),
                (Page::Tasks, "同步", folder)
            );
            assert_eq!(
                finding_identity(&target, &data, &directory, r"\同步", false),
                (Page::Tasks, target.name(), "")
            );
        }
    }

    #[test]
    fn optimizer_search_combines_names_badges_and_evidence_but_excludes_advice() {
        let data = Inventory {
            services: vec![Service {
                name: "PrintSvc".into(),
                display: "文档打印".into(),
                command: "worker.exe --token private".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let directory = graph::Directory::build(&data);
        let text = |target, issue, en| {
            finding_search_text(&Finding { target, issue }, &data, &directory, en)
        };
        let service = Target::Service("PrintSvc".into());
        let task = Target::Task(r"\Daily\同步".into());
        let missing = text(
            service.clone(),
            Issue::MissingFile(r"D:\Tools\旧版\Worker.EXE".into()),
            true,
        );
        assert!(analysis::matches_query(
            &missing,
            "文档打印 printsvc missing file 旧版 .exe"
        ));
        assert!(!analysis::matches_query(&missing, "installation"));
        assert!(!analysis::matches_query(&missing, "private"));
        let duplicate = text(task.clone(), Issue::Duplicate(r"\备份\Sync".into()), false);
        assert!(analysis::matches_query(
            &duplicate,
            r"daily 疑似重复 备份\sync"
        ));
        assert!(!analysis::matches_query(&duplicate, "停用"));
        let frequent = text(task, Issue::Frequent(17), false);
        assert!(analysis::matches_query(&frequent, "同步 频繁运行 17"));
        assert!(analysis::matches_query(&frequent, r"daily\同步"));
        assert!(!analysis::matches_query(&frequent, "根目录"));
        assert!(!analysis::matches_query(&frequent, "延误"));
        for (en, query) in [(false, r"根目录 \同步"), (true, r"root folder \同步")] {
            let root = text(Target::Task(r"\同步".into()), Issue::Frequent(17), en);
            assert!(analysis::matches_query(&root, query));
        }
        let at = 1_700_000_000;
        let failure = text(
            service,
            Issue::ServiceFailure {
                at,
                event_id: 7031,
                count: 8,
            },
            true,
        );
        let time = timestamp(Some(at), "%H:%M:%S");
        assert!(analysis::matches_query(
            &failure,
            &format!("文档打印 failure 8 scm 7031 {time}")
        ));
        assert!(!analysis::matches_query(&failure, "recovered"));
        assert!(!analysis::matches_query(&failure, "private"));
    }

    #[test]
    fn compact_views_keep_filter_menus_below_the_title_and_view_switch() {
        let filter = Filter::default();
        for en in [false, true] {
            let narrow = design::layout(880., 590., en);
            let normal = design::layout(1120., 750., en);
            let [list, usage] = service_view_labels(en);
            assert_ne!(list, Page::Services.label(en));
            assert_ne!(usage, Page::Hosts.label(en));
            for page in [Page::Services, Page::Tasks, Page::Timeline] {
                assert!(!filter.in_header(page, narrow.compact, narrow.wide));
                assert!(filter.in_header(page, normal.compact, normal.wide));
            }
            assert!(filter.in_header(Page::Search, narrow.compact, narrow.wide));
            assert!(!filter.in_header(Page::Hosts, normal.compact, normal.wide));
        }
    }

    #[test]
    fn process_and_time_filters_get_space_for_their_extra_controls() {
        let mut f = Filter {
            pid: Some(1278),
            ..Default::default()
        };
        assert!(!f.in_header(Page::Services, false, false));
        assert!(f.in_header(Page::Services, false, true));
        f.clear_constraints();
        assert!(f.in_header(Page::Services, false, false));
        f.span = Some(TimeSpan {
            start: 20,
            end: 200,
        });
        assert!(!f.in_header(Page::Timeline, false, true));
    }

    #[test]
    fn widening_is_reversible_and_never_accumulates_or_overflows() {
        let original = TimeSpan { start: 10, end: 70 };
        let mut f = Filter {
            span: Some(original),
            wider: true,
            ..Default::default()
        };
        for _ in 0..2 {
            assert_eq!(
                f.span(),
                Some(TimeSpan {
                    start: -20,
                    end: 100
                })
            );
            f.wider = false;
            assert_eq!(f.span(), Some(original));
            f.wider = true;
        }
        f.span = Some(TimeSpan {
            start: i64::MIN,
            end: i64::MAX,
        });
        assert_eq!(f.span(), f.span);
    }

    #[test]
    fn clearing_constraints_keeps_the_chosen_column_and_direction() {
        let mut f = Filter {
            state: 1,
            pid: Some(8),
            origin: 2,
            outcome: 1,
            start: 3,
            span: Some(TimeSpan { start: 2, end: 15 }),
            wider: true,
            sort: Sort::Detail,
            descending: true,
            ..Default::default()
        };
        assert!(f.constrained());
        f.clear_constraints();
        assert!(!f.constrained());
        assert!(!f.wider);
        assert!(f.sort == Sort::Detail && f.descending);
    }
}
