//! A native, virtualized per-process table. The table keeps a snapshot while
//! paused. Other views keep sampling independently.
mod inspect;
mod replay;
use super::*;
use gpui::{Hsla, PathBuilder, Pixels, SharedString, canvas, point, relative};
use gpui_kit::component::{
    SelectionKey, Sizable,
    kbd::Kbd,
    table::{Column, ColumnSort, DataTable, TableDelegate, TableEvent, TableState},
    tooltip::Tooltip,
};
use std::sync::Arc;
use winordo::usage::{Coverage, Field, Frame, Host, Measure, POINTS, Report, Review, Summary};

const FIELDS: [Field; 7] = [
    Field::Process,
    Field::Pid,
    Field::Cpu,
    Field::Memory,
    Field::Trend,
    Field::Count,
    Field::Services,
];
const KEYS: [&str; 7] = [
    "process", "pid", "cpu", "memory", "peak", "count", "services",
];
const MIN: [f32; 7] = [136., 80., 98., 123., 134., 82., 144.];
const INITIAL: [f32; 7] = [200., 92., 131., 148., 174., 98., 332.];

// The shell captures keys before the focused control receives them. Only the
// table and page own chart shortcuts. Search also supports result navigation.
fn host_shortcut(key: &gpui::Keystroke, table_or_page: bool, search: bool) -> bool {
    match key.key.as_str() {
        "left" | "right" => {
            table_or_page && !key.modifiers.alt && !key.modifiers.control && !key.modifiers.platform
        }
        "up" | "down" | "pageup" | "pagedown" | "enter" => {
            (table_or_page || search) && !key.modifiers.modified()
        }
        _ => false,
    }
}

fn host_count(visible: usize, total: usize, range: bool, en: bool) -> String {
    let unit = match (range, en, total) {
        (false, false, _) => "进程",
        (true, false, _) => "组",
        (false, true, 1) => "host",
        (false, true, _) => "hosts",
        (true, true, 1) => "group",
        (true, true, _) => "groups",
    };
    if visible == total {
        format!("{total} {unit}")
    } else {
        format!("{visible} / {total} {unit}")
    }
}

pub(super) struct Panel {
    table: Entity<TableState<Hosts>>,
    shared_only: bool,
    measure: Measure,
    review: Option<Review>,
    pub(super) drag: Option<Review>,
}

pub(super) struct Bookmark {
    review: Option<winordo::usage::ReviewMark>,
    shared_only: bool,
    measure: Measure,
    sort: (usize, ColumnSort),
}

impl Panel {
    pub(super) fn bookmark(&self, cx: &Cx) -> Bookmark {
        Bookmark {
            review: self.review.as_ref().map(Review::bookmark),
            shared_only: self.shared_only,
            measure: self.measure,
            sort: self.table.read(cx).delegate().sort,
        }
    }

    pub(super) fn live(&self) -> bool {
        self.review.is_none()
    }

    pub(super) fn new(w: &mut Window, cx: &mut Cx) -> Self {
        let table = cx.new(|cx| {
            TableState::new(
                Hosts {
                    frame: Arc::default(),
                    report: None,
                    matched: 0,
                    rows: vec![],
                    en: false,
                    query: String::new(),
                    reading_step: 0.,
                    c: design::palette(false, Accent::default()),
                    widths: INITIAL.map(px),
                    sort: (2, ColumnSort::Descending),
                    totals: Summary::default(),
                },
                w,
                cx,
            )
            .col_movable(false)
            .col_resizable(true)
            .row_selectable(true)
            .loop_selection(false)
            .col_selectable(false)
            .sortable(true)
        });
        cx.subscribe_in(&table, w, |s, _, e: &TableEvent, w, cx| {
            if s.page != Page::Hosts {
                return;
            }
            match e {
                TableEvent::SelectRow(_) => cx.notify(),
                TableEvent::DoubleClickedRow(i) => s.open_host(*i, w, cx),
                _ => {}
            }
        })
        .detach();
        Self {
            table,
            shared_only: false,
            measure: Measure::default(),
            review: None,
            drag: None,
        }
    }
}

struct Hosts {
    frame: Arc<Frame>,
    report: Option<Report>,
    matched: usize,
    rows: Vec<usize>,
    c: Colors,
    en: bool,
    query: String,
    reading_step: f32,
    widths: [Pixels; 7],
    sort: (usize, ColumnSort),
    totals: Summary,
}

pub(super) fn cpu(v: Option<f32>) -> String {
    v.map(|n| {
        if n > 0. && n < 0.01 {
            "<0.01%".into()
        } else {
            format!("{n:.2}%")
        }
    })
    .unwrap_or_else(|| "—".into())
}
pub(super) fn memory(v: Option<u64>) -> String {
    v.map(|n| format!("{:.1} MiB", n as f64 / 1048576.))
        .unwrap_or_else(|| "—".into())
}

impl Hosts {
    fn data(&self) -> &[Host] {
        self.report.as_ref().map_or(&self.frame.hosts, |r| &r.hosts)
    }

    fn coverage(&self, i: usize) -> Option<&Coverage> {
        self.report.as_ref()?.coverage.get(*self.rows.get(i)?)
    }

    fn host(&self, i: usize) -> Option<&Host> {
        self.data().get(*self.rows.get(i)?)
    }

    fn order(&mut self) {
        let (col, sort) = self.sort;
        let mut field = FIELDS[col];
        let desc = match sort {
            ColumnSort::Default => {
                field = Field::Pid;
                false
            }
            ColumnSort::Descending => true,
            ColumnSort::Ascending => false,
        };
        let hosts = self.report.as_ref().map_or(&self.frame.hosts, |r| &r.hosts);
        self.rows
            .sort_unstable_by(|a, b| hosts[*a].compare(&hosts[*b], field, desc));
    }

    fn label(&self, col: usize) -> &'static str {
        if self.report.is_some() {
            match (self.en, col) {
                (true, 2) => return "Avg CPU",
                (true, 3) => return "Avg memory",
                (false, 2) => return "平均 CPU",
                (false, 3) => return "平均工作集",
                _ => {}
            }
        }
        if self.en {
            [
                "Host process",
                "PID",
                "CPU",
                "Working set",
                "CPU · peak",
                "Count",
                "Services",
            ][col]
        } else {
            [
                "宿主进程",
                "PID",
                "CPU",
                "工作集",
                "CPU 趋势 · 峰值",
                "服务数",
                "关联服务",
            ][col]
        }
    }

    fn cell(&self, row: &Host, col: usize) -> String {
        match FIELDS[col] {
            Field::Process => row
                .process()
                .unwrap_or(if self.en { "Unknown" } else { "未知进程" })
                .into(),
            Field::Pid => row.pid.to_string(),
            Field::Cpu => cpu(row.usage.cpu_percent),
            Field::Memory => memory(row.usage.working_set),
            Field::Trend => cpu(row.peak),
            Field::Count => row.group.services.len().to_string(),
            Field::Services => row.group.names.clone(),
        }
    }

    fn usage_cell(&self, value: String, fraction: f32, color: Hsla) -> Div {
        line()
            .size_full()
            .gap_2()
            .child(
                div()
                    .relative()
                    .rounded(px(4.))
                    .h(px(5.))
                    .flex_1()
                    .min_w(px(7.))
                    .bg(color.alpha(0.11))
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .h_full()
                            .rounded(px(4.))
                            .bg(color)
                            .w(relative(fraction.clamp(0., 1.))),
                    ),
            )
            .child(
                text(value, 13. + self.reading_step, self.c.text)
                    .font_features(design::tabular())
                    .whitespace_nowrap(),
            )
    }

    fn trend(&self, row: &Host, value: String) -> Div {
        let samples = row.trend.clone();
        let slots = if self.report.is_some() {
            samples.len().max(2)
        } else {
            POINTS
        };
        let peak = row.peak.unwrap_or_default().max(0.1);
        let c = self.c;
        let chart = canvas(
            |_, _, _| (),
            move |b, _, window, _| {
                let mut path = PathBuilder::stroke(px(1.6));
                let mut previous = false;
                let mut latest = None;
                for (i, pct) in samples.iter().enumerate() {
                    let Some(pct) = pct else {
                        previous = false;
                        continue;
                    };
                    let x = b.left()
                        + b.size.width * ((slots - samples.len() + i) as f32 / (slots - 1) as f32);
                    let y = b.bottom() - px(2.) - (b.size.height - px(4.)) * (*pct / peak);
                    let p = point(x, y);
                    if previous {
                        path.line_to(p);
                    } else {
                        path.move_to(p);
                    }
                    latest = Some(p);
                    previous = true;
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, c.accent);
                }
                if let Some(p) = latest {
                    window.paint_quad(gpui::quad(
                        Bounds::new(point(p.x - px(2.), p.y - px(2.)), size(px(4.), px(4.))),
                        px(2.),
                        c.accent,
                        px(0.),
                        c.accent,
                        gpui::BorderStyle::default(),
                    ));
                }
            },
        )
        .h(px(20.))
        .flex_1();
        line().size_full().gap_2().child(chart).child(
            text(value, design::CAPTION + self.reading_step, c.muted)
                .font_features(design::tabular())
                .whitespace_nowrap(),
        )
    }
}

impl TableDelegate for Hosts {
    fn columns_count(&self, _: &App) -> usize {
        FIELDS.len()
    }
    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }

    fn column(&self, col: usize, _: &App) -> Column {
        let column = Column::new(KEYS[col], self.label(col))
            .width(self.widths[col])
            .min_width(px(MIN[col]))
            .max_width(px(if col == 6 { 850. } else { 445. }))
            .resizable(true)
            .movable(false)
            .sort(if self.sort.0 == col {
                self.sort.1
            } else {
                ColumnSort::Default
            });
        if col == 0 {
            column.fixed_left()
        } else {
            column
        }
    }

    fn perform_sort(
        &mut self,
        col: usize,
        sort: ColumnSort,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        self.sort = (col, sort);
        self.order();
        cx.notify();
    }

    fn row_key(&self, row: usize, _: &App) -> Option<SelectionKey> {
        let h = self.host(row)?;
        // Rows for one process can split when its service membership changes.
        let id = format!(
            "{}-{}-{}",
            h.pid,
            h.usage.birth.unwrap_or_default(),
            h.group.names
        );
        Some(SharedString::from(id).into())
    }

    fn cell_label(&self, i: usize, col: usize, _: &App) -> Option<SharedString> {
        Some(self.cell(self.host(i)?, col).into())
    }

    fn render_th(
        &mut self,
        col: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let active = self.sort.0 == col && self.sort.1 != ColumnSort::Default;
        let c = self.c;
        let title = self.label(col);
        let help = match (self.en, FIELDS[col]) {
            (false, Field::Cpu) => {
                Some("百分比是此进程占整机 CPU 的比例。条形按当前表格的最高值缩放。")
            }
            (true, Field::Cpu) => Some(
                "Share of system CPU capacity. Bars scale to the highest reading in the table.",
            ),
            (false, Field::Memory) => Some("此进程的工作集。条形按当前表格的最高值缩放。"),
            (true, Field::Memory) => {
                Some("Process working set. Bars scale to the highest reading in the table.")
            }
            _ => None,
        };
        line()
            .id(("host-heading", col))
            .size_full()
            .cursor_pointer()
            .when_some(help, |el, tip| {
                el.tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
            })
            .child(strong(title, 13., if active { c.accent } else { c.muted }).truncate())
            .hover(move |el| el.bg(c.hover))
            .on_click(cx.listener(move |t, _, _, cx| {
                let widths = std::array::from_fn(|i| t.col_width(i).unwrap_or(px(INITIAL[i])));
                let d = t.delegate_mut();
                d.widths = widths;
                d.sort = (
                    col,
                    match d.sort {
                        (i, ColumnSort::Descending) if col == i => ColumnSort::Ascending,
                        (i, ColumnSort::Ascending) if col == i => ColumnSort::Default,
                        _ => ColumnSort::Descending,
                    },
                );
                d.order();
                t.refresh(cx);
                cx.stop_propagation();
                cx.notify();
            }))
    }

    fn fit_column(
        &mut self,
        col: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> Option<Pixels> {
        let width = self
            .rows
            .iter()
            .map(|&i| {
                self.cell(&self.data()[i], col)
                    .chars()
                    .map(|ch| if ch.is_ascii() { 7.3 } else { 14. })
                    .sum::<f32>()
            })
            .fold(0., f32::max);
        Some(px((width
            + if col == 0 {
                24.
            } else if matches!(col, 2..=4) {
                80.
            } else {
                5.
            })
        .max(MIN[col])))
    }

    fn render_td(
        &mut self,
        i: usize,
        col: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let Some(h) = self.host(i) else {
            return div().into_any_element();
        };
        let value = self.cell(h, col);
        let c = self.c;
        match FIELDS[col] {
            Field::Process | Field::Services => {
                let image = col == 0;
                let tooltip = if image {
                    h.usage.image.as_deref().unwrap_or("—").to_string()
                } else {
                    value.clone()
                };
                line()
                    .id(("host-td", i * 7 + col))
                    .size_full()
                    .gap_2()
                    .when(image, |el| {
                        el.child(icon(
                            if h.group.services.len() > 1 {
                                I::Layers
                            } else {
                                I::Server
                            },
                            15.,
                            if h.group.services.len() > 1 {
                                c.violet
                            } else {
                                c.accent
                            },
                        ))
                    })
                    .child(
                        c.matched_text(
                            value,
                            &self.query,
                            13. + self.reading_step,
                            if image { c.text } else { c.muted },
                        )
                        .truncate()
                        .flex_1(),
                    )
                    .tooltip(move |w, cx| Tooltip::new(tooltip.clone()).build(w, cx))
                    .into_any_element()
            }
            Field::Cpu if h.usage.cpu_percent.is_some() => self
                .usage_cell(
                    value,
                    h.usage.cpu_percent.unwrap_or_default() / self.totals.max_cpu.max(0.01),
                    c.accent,
                )
                .into_any_element(),
            Field::Memory if h.usage.working_set.is_some() => self
                .usage_cell(
                    value,
                    h.usage.working_set.unwrap_or_default() as f32
                        / self.totals.max_memory.max(1) as f32,
                    c.violet,
                )
                .into_any_element(),
            Field::Trend if h.peak.is_some() => self.trend(h, value).into_any_element(),
            Field::Count if h.group.services.len() > 1 => line()
                .gap_1()
                .child(icon(I::Layers, 14., c.violet))
                .child(
                    strong(value, 13. + self.reading_step, c.violet)
                        .font_features(design::tabular()),
                )
                .into_any_element(),
            _ => line()
                .size_full()
                .child(
                    text(value, 13. + self.reading_step, c.muted).font_features(design::tabular()),
                )
                .into_any_element(),
        }
    }
    fn render_empty(
        &mut self,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let copy = match (self.en, self.frame.at == 0) {
            (false, _) if self.matched > 0 => "匹配的宿主都只承载一项服务",
            (true, _) if self.matched > 0 => "All matching hosts run a single service",
            (false, _) if self.report.is_some() && self.data().is_empty() => {
                "区间内没有身份可确认的宿主"
            }
            (true, _) if self.report.is_some() && self.data().is_empty() => {
                "No verifiable hosts in this range"
            }
            (false, true) => "正在读取服务进程…",
            (true, true) => "Sampling service hosts…",
            (false, false) => "未找到匹配的服务进程",
            (true, false) => "No matching service hosts",
        };
        line()
            .size_full()
            .justify_center()
            .child(text(copy, 14., self.c.muted))
    }
}

impl Shell {
    pub(super) fn locate_host(&mut self, pid: u32, service: &str, w: &mut Window, cx: &mut Cx) {
        if self.frame.service_host(pid, service).is_none() {
            self.notice = Some(
                self.t(
                    "服务进程已变化，请刷新后再试。",
                    "The host changed. Refresh and try again.",
                )
                .into(),
            );
            cx.notify();
            return;
        }
        self.hosts.review = None;
        self.hosts.shared_only = false;
        self.navigate(Page::Hosts, w, cx);
        self.hosts.table.update(cx, |state, cx| {
            let table = state.delegate();
            let row = table
                .rows
                .iter()
                .position(|i| table.frame.hosts[*i].pid == pid);
            if let Some(index) = row {
                state.set_selected_row(index, cx);
                state.scroll_to_row(index, cx);
            }
        });
    }

    pub(super) fn sync_table(&self, reset: bool, cx: &mut Cx) {
        if self.page != Page::Hosts {
            return;
        }
        self.hosts.table.update(cx, |state, cx| {
            // GPUI rebuilds its column descriptors on refresh. Preserve the
            // user's widths and sort direction across new samples.
            let widths = std::array::from_fn(|i| state.col_width(i).unwrap_or(px(INITIAL[i])));
            let table = state.delegate_mut();
            table.widths = widths;
            table.c = self.c;
            table.en = self.en();
            table.query.clone_from(&self.query);
            table.reading_step = self.reading_step();
            if self.hosts.live() {
                table.frame = self.frame.clone();
                table.report = None;
            }
            let data = table.data();
            let mut indices: Vec<_> = data
                .iter()
                .enumerate()
                .filter_map(|(i, h)| h.matches(self.query.trim()).then_some(i))
                .collect();
            let matched = indices.len();
            if self.hosts.shared_only {
                indices.retain(|&i| data[i].group.services.len() > 1);
            }
            table.totals = if table.report.is_none() && indices.len() == data.len() {
                table.frame.totals
            } else {
                Summary::for_rows(data, &indices)
            };
            table.matched = matched;
            table.rows = indices;
            table.order();
            state.refresh(cx);
            if reset {
                state.clear_selection(cx);
                state.scroll_to_row(0, cx);
            }
            cx.notify();
        });
    }

    fn open_host(&mut self, i: usize, w: &mut Window, cx: &mut Cx) {
        let Some(row) = self.hosts.table.read(cx).delegate().host(i) else {
            return;
        };
        let pid = row.pid;
        if (!self.hosts.live() && row.usage.birth.is_none())
            || self.frame.host(pid).is_none_or(|h| {
                h.usage.birth != row.usage.birth || h.group.services != row.group.services
            })
        {
            let stamp = timestamp(
                Some(self.hosts.table.read(cx).delegate().frame.at),
                "%Y-%m-%d  %H:%M:%S",
            );
            self.dialog = Some(Dialog::Info(
                self.t(
                    "进程已变化或身份无法确认",
                    "Host changed or could not be verified",
                )
                .into(),
                format!(
                    "{stamp}   ·   PID {pid}\n{}\n\n{}\n{}\n\n{}",
                    row.usage.image.as_deref().unwrap_or("—"),
                    self.t("采样时关联的服务", "Services observed at the time"),
                    row.group.names,
                    self.t(
                        "当前进程或服务成员可能已变化。请返回实时列表重新核对。",
                        "The current host or members may differ. Check the live list again."
                    )
                ),
            ));
            cx.notify();
            return;
        }
        self.show_host_services(pid, w, cx);
    }

    fn show_host_services(&mut self, pid: u32, w: &mut Window, cx: &mut Cx) {
        let Some(row) = self.frame.host(pid) else {
            return;
        };
        let stale = self
            .data
            .services
            .iter()
            .filter(|s| s.pid == Some(pid))
            .count()
            != row.group.services.len()
            || row.group.services.iter().any(|name| {
                !self
                    .data
                    .services
                    .iter()
                    .any(|s| s.pid == Some(pid) && &s.name == name)
            });
        self.navigate(Page::Services, w, cx);
        self.filter.pid = Some(pid);
        self.rebuild(true);
        if stale {
            self.refresh(cx);
        }
    }

    pub(super) fn host_key(&mut self, key: &gpui::Keystroke, w: &mut Window, cx: &mut Cx) -> bool {
        let table_or_page =
            self.focus.is_focused(w) || self.hosts.table.focus_handle(cx).is_focused(w);
        if !host_shortcut(
            key,
            table_or_page,
            self.search.focus_handle(cx).is_focused(w),
        ) {
            return false;
        }
        if matches!(key.key.as_str(), "left" | "right")
            && (!self.samples.is_empty() || !self.hosts.live())
        {
            self.move_review(
                if key.key == "left" { -1 } else { 1 },
                key.modifiers.shift,
                w,
                cx,
            );
            return true;
        }
        let state = self.hosts.table.read(cx);
        if state.delegate().rows.is_empty() {
            return false;
        }
        if key.key == "enter" {
            if let Some(i) = state.selected_row() {
                self.open_host(i, w, cx);
                return true;
            }
            return false;
        }
        let page = state.visible_range().rows().len().saturating_sub(1).max(1) as isize;
        let by = match key.key.as_str() {
            "up" => -1,
            "down" => 1,
            "pageup" => -page,
            "pagedown" => page,
            _ => return false,
        };
        let next = state.selected_row().map_or(0, |i| {
            winordo::interaction::move_selection(i, state.delegate().rows.len(), by)
        });
        self.hosts.table.update(cx, |table, cx| {
            table.set_selected_row(next, cx);
            table
                .vertical_scroll_handle
                .scroll_to_item(next, ScrollStrategy::Nearest);
        });
        true
    }

    pub(super) fn hosts_view(&self, cx: &Cx) -> Div {
        let c = self.c;
        let state = self.hosts.table.read(cx);
        let table = state.delegate();
        let frame = &table.frame;
        let review = self.hosts.review.as_ref();
        let paused = review.is_some();
        let range = table.report.is_some();
        let filtered = self.hosts.shared_only || !self.query.trim().is_empty();
        let status = if range {
            self.t("区间", "Range")
        } else if paused {
            self.t("回看", "Review")
        } else if self.sample_error.is_some() {
            self.t("采样失败", "Sample failed")
        } else if frame.at == 0 {
            self.t("采样中", "Sampling")
        } else {
            self.t("每 3 秒", "Every 3 s")
        };
        let status_color = if paused || self.sample_error.is_some() {
            c.warn
        } else if frame.at == 0 {
            c.muted
        } else {
            c.good
        };
        let shared_hint = self.t(
            "只显示承载多个服务的宿主进程，保留当前搜索和曲线范围。",
            "Only show processes hosting multiple services. Keep the current search and chart range.",
        );
        // Put filters next to the result count and keep playback controls at
        // the same right edge when the selected interval or row count changes.
        let top = line()
            .gap(px(if self.compact { 6. } else { 10. }))
            .flex_shrink_0()
            .child(
                strong(
                    host_count(table.rows.len(), table.data().len(), range, self.en()),
                    13.,
                    c.text,
                )
                .font_features(design::tabular())
                .whitespace_nowrap()
                .min_w(px(if self.en() { 98. } else { 88. })),
            )
            .child(
                self.button(
                    "shared-hosts",
                    format!("{}  {}", self.t("仅共享", "Shared"), table.totals.shared),
                    Some(if self.hosts.shared_only {
                        I::Check
                    } else {
                        I::Layers
                    }),
                    if self.hosts.shared_only {
                        Tone::Selected
                    } else {
                        Tone::Neutral
                    },
                    cx,
                    |s, w, cx| {
                        s.hosts.shared_only = !s.hosts.shared_only;
                        s.sync_table(true, cx);
                        if !w.last_input_was_keyboard() {
                            s.focus.focus(w, cx);
                        }
                    },
                )
                .h(px(28.))
                .focusable()
                .tab_stop(true)
                .aria_toggled(self.hosts.shared_only.into())
                .tooltip(move |w, cx| Tooltip::new(shared_hint).build(w, cx)),
            )
            .when(!range && filtered, |el| {
                el.child(self.divider_vertical())
                    .child(
                        strong(
                            format!(
                                "{}  {}",
                                self.t("筛选合计 CPU", "Filtered CPU"),
                                cpu(table.totals.cpu)
                            ),
                            13.,
                            c.accent,
                        )
                        .font_features(design::tabular())
                        .whitespace_nowrap(),
                    )
                    .when(!self.compact && (!paused || self.wide), |el| {
                        el.child(
                            strong(memory(table.totals.memory), 13., c.violet)
                                .font_features(design::tabular())
                                .whitespace_nowrap(),
                        )
                    })
            })
            .child(spacer())
            .when(
                table.totals.unavailable > 0 && self.wide && !range && !(filtered && paused),
                |el| {
                    el.child(text(
                        format!(
                            "{} {}",
                            table.totals.unavailable,
                            self.t("项不可读", "unavailable")
                        ),
                        12.,
                        c.muted,
                    ))
                },
            )
            .when_some(review, |el, r| {
                let span = r.span();
                el.child(
                    self.button(
                        "same-time",
                        if range {
                            self.t("同一时段的活动", "Events in range")
                        } else {
                            self.t("前后 5 秒的活动", "Events ±5 s")
                        },
                        Some(I::Activity),
                        Tone::Selected,
                        cx,
                        move |s, w, cx| s.related_events(span, w, cx),
                    )
                    .focusable()
                    .tab_stop(true),
                )
                .child(self.divider_vertical())
            })
            .when(!paused && !self.compact && frame.at != 0, |el| {
                el.child(
                    text(timestamp(Some(frame.at), "%H:%M:%S"), 13., c.muted)
                        .font_features(design::tabular()),
                )
            })
            .when_some(review.filter(|_| range), |el, r| {
                el.child(
                    text(
                        format!("{} {}", r.selected().len(), self.t("次采样", "samples")),
                        13.,
                        c.muted,
                    )
                    .font_features(design::tabular()),
                )
            })
            .child(pill(status, status_color))
            .child(
                self.button(
                    "freeze-table",
                    if paused {
                        self.t("返回实时", "Live view")
                    } else {
                        self.t("暂停刷新", "Pause updates")
                    },
                    Some(if paused {
                        I::CirclePlay
                    } else {
                        I::CirclePause
                    }),
                    if paused { Tone::Primary } else { Tone::Neutral },
                    cx,
                    |s, w, cx| s.toggle_live(w, cx),
                )
                .focusable()
                .tab_stop(true)
                .when(paused, |button| {
                    button.focus_visible(move |style| style.border_color(c.text))
                })
                .w(px(if self.en() { 136. } else { 104. })),
            );
        let control = DataTable::new(&self.hosts.table)
            .bordered(false)
            .stripe(true)
            .fixed_cols_border(true)
            .header_row_height(px(38.))
            .accessibility_label(self.t("服务进程资源表", "Service host usage"))
            .when(self.ui.dense_rows, |t| t.small());
        let mut bottom = line()
            .gap_2()
            .h(px(if self.short { 42. } else { 50. }))
            .px_3()
            .flex_shrink_0()
            .border_t_1()
            .border_color(c.line);
        if table.rows.is_empty() && table.matched > 0 {
            let count = table.matched;
            let label = if self.en() {
                format!("Show all {count} matches")
            } else {
                format!("保留搜索，显示 {count} 项")
            };
            bottom = bottom
                .child(icon(I::Layers, 16., c.accent))
                .child(text(
                    self.t(
                        "“仅共享”隐藏了匹配项。",
                        "Shared hosts only is hiding matches.",
                    ),
                    13.,
                    c.muted,
                ))
                .child(spacer())
                .child(
                    self.button(
                        "show-all-hosts",
                        label,
                        None,
                        Tone::Selected,
                        cx,
                        |s, w, cx| {
                            s.hosts.shared_only = false;
                            s.sync_table(true, cx);
                            s.focus.focus(w, cx);
                        },
                    )
                    .focusable()
                    .tab_stop(true),
                );
        } else if table.rows.is_empty() && !self.query.is_empty() {
            bottom = bottom.child(
                self.button(
                    "clear-host-query",
                    self.t("清除搜索", "Clear search"),
                    Some(I::Close),
                    Tone::Selected,
                    cx,
                    |s, w, cx| s.clear_query(w, cx),
                )
                .focusable()
                .tab_stop(true),
            );
        } else if let Some(i) = state.selected_row()
            && let Some(h) = table.host(i)
        {
            let names = h.group.names.clone();
            bottom = bottom
                .child(icon(I::Server, 16., c.accent))
                .child(
                    strong(format!("PID {}", h.pid), 13., c.text).font_features(design::tabular()),
                )
                .child(self.divider_vertical())
                .child(
                    text(h.group.names.clone(), 13., c.muted)
                        .id("selected-host-services")
                        .flex_1()
                        .truncate()
                        .tooltip(move |w, cx| Tooltip::new(names.clone()).build(w, cx)),
                )
                .when_some(table.coverage(i), |el, seen| {
                    let (stamp, value, count) = if self.hosts.measure == Measure::ServiceMemory {
                        (
                            seen.memory_peak.map(|(_, t)| t),
                            memory(seen.memory_peak.map(|(n, _)| n)),
                            seen.memory,
                        )
                    } else {
                        (seen.cpu_peak_at, cpu(h.peak), seen.cpu)
                    };
                    let mut panel = el.child(text(
                        format!(
                            "{} {} / {}",
                            self.t("有效采样", "Samples"),
                            count,
                            h.trend.len()
                        ),
                        12.,
                        c.muted,
                    ));
                    if let Some(at) = stamp
                        && let Some(frame) =
                            review.and_then(|r| r.selected().iter().find(|f| f.at == at))
                    {
                        let measure = self.hosts.measure;
                        let frame = frame.clone();
                        let pid = h.pid;
                        let birth = h.usage.birth;
                        let label = format!(
                            "{}  {}  ·  {}",
                            self.t("峰值", "Peak"),
                            value,
                            timestamp(Some(at), "%H:%M:%S")
                        );
                        panel = panel.child(
                            self.button(
                                "host-peak",
                                label,
                                Some(I::FileClock),
                                Tone::Quiet,
                                cx,
                                move |s, w, cx| {
                                    s.review_sample(frame.clone(), measure, w, cx);
                                    s.hosts.table.update(cx, |state, cx| {
                                        let d = state.delegate();
                                        if let Some(row) = (0..d.rows.len()).position(|j| {
                                            d.host(j).is_some_and(|v| {
                                                v.pid == pid && v.usage.birth == birth
                                            })
                                        }) {
                                            state.set_selected_row(row, cx);
                                            state.scroll_to_row(row, cx);
                                        }
                                    });
                                },
                            )
                            .focusable()
                            .tab_stop(true),
                        );
                    }
                    panel
                })
                .child(
                    self.button(
                        "open-host",
                        format!(
                            "{} {} {}",
                            self.t("查看", "View"),
                            h.group.services.len(),
                            self.t(
                                "项服务",
                                if h.group.services.len() == 1 {
                                    "service"
                                } else {
                                    "services"
                                }
                            )
                        ),
                        Some(I::ArrowUpRight),
                        Tone::Selected,
                        cx,
                        move |s, w, cx| s.open_host(i, w, cx),
                    )
                    .focusable()
                    .tab_stop(true)
                    .aria_keyshortcuts("Enter"),
                );
        } else {
            bottom = bottom
                .child(icon(I::MousePointerClick, 16., c.accent))
                .child(text(
                    self.t(
                        "选中进程查看关联服务，双击打开。",
                        "Select a host to see its services. Double-click to open.",
                    ),
                    13.,
                    c.muted,
                ))
                .child(spacer())
                .child(Kbd::label("↑ ↓"))
                .child(text(self.t("选择", "Select"), 12., c.muted))
                .child(Kbd::label("Enter"))
                .child(text(self.t("打开", "Open"), 12., c.muted));
        }
        let note = if let Some(r) = &table.report {
            let n = r.unknown;
            if self.en() {
                format!(
                    "Averages use valid samples. Service changes split rows. Skipped {n} unidentified hosts. Filters only affect the table."
                )
            } else {
                format!(
                    "按有效读数求平均，服务变动时分行。已略过 {n} 条身份不明的进程记录。筛选只影响表格。"
                )
            }
        } else if paused {
            self.t(
                "表格只列出所选时刻的服务进程。短暂活动可能遗漏。返回实时后可查看全机进程排行。",
                "Service processes at the selected time. Brief activity may be missed. Return to live view for a new CPU check.",
            ).into()
        } else if let Some(error) = &self.sample_error {
            error.clone()
        } else if self.samples.len() < 2 {
            self.t(
                "整机 CPU 包含应用、服务和系统活动。表格只列服务进程。— 表示还没有有效读数。",
                "System CPU includes apps, services and Windows. The table lists service processes. A dash means no valid reading.",
            ).into()
        } else if frame.system_cpu.is_none() {
            self.t(
                "整机 CPU 暂不可用。多处理器组设备无法用当前计数器计算整机占用。— 表示没有有效读数。",
                "System CPU unavailable. These counters do not cover multiple processor groups. A dash means no valid reading.",
            ).into()
        } else {
            self.t(
                "整机 CPU 包含应用、服务和系统活动。表格只列服务进程，共享进程只计一次。筛选不影响上方读数。",
                "System CPU includes apps, services and Windows. The table counts each service process once. Filters only affect the table.",
            ).into()
        };
        stack()
            .flex_1()
            .gap(px(if self.short { 7. } else { 11. }))
            .child(self.replay_bar(cx))
            .child(top)
            .child(
                self.panel()
                    .flex_1()
                    .overflow_hidden()
                    .child(div().flex_1().min_h_0().overflow_hidden().child(control))
                    .child(bottom),
            )
            .child(text(
                note,
                12.,
                if self.sample_error.is_some() {
                    c.warn
                } else {
                    c.muted
                },
            ))
    }

    fn divider_vertical(&self) -> Div {
        div().w(px(1.)).h(px(15.)).bg(self.c.line).flex_shrink_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_shortcuts_do_not_steal_keys_from_navigation_buttons_or_text_editing() {
        for stroke in ["enter", "up", "down", "pageup", "pagedown"] {
            let key = gpui::Keystroke::parse(stroke).unwrap();
            assert!(!host_shortcut(&key, false, false));
            assert!(host_shortcut(&key, true, false));
            assert!(host_shortcut(&key, false, true));
        }
        for stroke in ["left", "right", "shift-left", "shift-right"] {
            let key = gpui::Keystroke::parse(stroke).unwrap();
            assert!(host_shortcut(&key, true, false));
            assert!(!host_shortcut(&key, false, true));
            assert!(!host_shortcut(&key, false, false));
        }
        for stroke in ["ctrl-left", "alt-right", "shift-up", "tab"] {
            let key = gpui::Keystroke::parse(stroke).unwrap();
            assert!(!host_shortcut(&key, false, true));
            assert!(!host_shortcut(&key, true, false));
        }
    }

    #[test]
    fn host_counts_show_a_ratio_only_when_some_results_are_hidden() {
        assert_eq!(host_count(105, 105, false, true), "105 hosts");
        assert_eq!(host_count(2, 105, false, false), "2 / 105 进程");
        assert_eq!(host_count(1, 1, true, true), "1 group");
        assert_eq!(host_count(0, 1, false, true), "0 / 1 host");
        assert_eq!(host_count(2, 3, true, false), "2 / 3 组");
    }
}
