use super::*;
use gpui::{AnyElement, Hsla};
use winordo::changes::{Bundle, Config, Plan, Snapshot};

// Keep version navigation inside the currently visible page and its filters.
// SQLite IDs order records even when multiple snapshots share a timestamp.
#[derive(Default, Debug, PartialEq, Eq)]
struct Versions {
    older: Option<i64>,
    newer: Option<i64>,
    position: usize,
    total: usize,
}

fn visible_versions(rows: &[Row], records: &[Record], selected: &Record) -> Versions {
    let mut versions = Versions::default();
    for row in rows {
        let Row::History(index) = *row else {
            continue;
        };
        let record = &records[index];
        if record.before.target != selected.before.target {
            continue;
        }
        versions.total += 1;
        if record.id > selected.id {
            versions.newer = Some(record.id);
        } else {
            versions.position += 1;
            if record.id < selected.id && versions.older.is_none() {
                versions.older = Some(record.id);
            }
        }
    }
    versions
}

fn keep_version_focus(
    keyboard: bool,
    rows: &[Row],
    records: &[Record],
    from: Option<i64>,
    to: Option<i64>,
) -> bool {
    let (Some(from), Some(to)) = (from, to) else {
        return false;
    };
    if !keyboard || from == to {
        return false;
    }
    let Some(selected) = rows.iter().find_map(|row| match *row {
        Row::History(i) if records[i].id == to => Some(&records[i]),
        _ => None,
    }) else {
        return false;
    };
    // The previous selection must still be the adjacent version in the
    // opposite direction. Only keep focus if another step is possible.
    let next = visible_versions(rows, records, selected);
    (next.newer == Some(from) && next.older.is_some())
        || (next.older == Some(from) && next.newer.is_some())
}

#[derive(Default)]
pub(super) struct Pager {
    pub(super) previous: Vec<i64>,
    pub(super) older: bool,
    pub(super) reading: bool,
    generation: u64,
    // The detail scroll container is keyed by record. Keep the two version
    // controls' focus handles outside that subtree when changing records.
    version_focus: std::cell::OnceCell<[FocusHandle; 2]>,
}

impl Pager {
    pub(super) fn page_buttons_enabled(&self) -> [bool; 2] {
        [
            !self.reading && !self.previous.is_empty(),
            !self.reading && self.older,
        ]
    }

    fn destination(&self, older: bool, last: Option<i64>) -> Option<Vec<i64>> {
        if self.reading {
            return None;
        }
        let mut previous = self.previous.clone();
        if older {
            previous.push(last.filter(|_| self.older)?);
        } else {
            previous.pop()?;
        }
        Some(previous)
    }
}

// Match Snapshot::service and Snapshot::task without copying XML during render.
fn has_snapshot_source(data: &Inventory) -> bool {
    data.services.iter().any(|s| s.startup.is_some())
        || data
            .tasks
            .iter()
            .any(|t| t.enabled.is_some() && t.xml.is_some())
}

fn welcome_heading(label: &'static str, short: bool, c: Colors) -> Div {
    let (heading, badge, glyph) = if short {
        (line().gap_2(), 36., 22.)
    } else {
        (stack().items_center().gap_3(), 62., 32.)
    };
    heading
        .flex_shrink_0()
        .child(
            line()
                .size(px(badge))
                .justify_center()
                .rounded(px(badge * 0.3))
                .bg(c.tint)
                .child(Page::History.page_icon(true, glyph, c.accent)),
        )
        .child(strong(label, 19., c.text))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RestoreState {
    Matches,
    Review,
    Blocked,
}

struct SnapshotComparison {
    state: RestoreState,
    summary: String,
}

fn restore_unavailable(comparison: Option<&SnapshotComparison>) -> Option<&str> {
    // Multiple selections and unreadable configurations still go through review.
    comparison
        .filter(|c| c.state != RestoreState::Review)
        .map(|c| c.summary.as_str())
}

// Name the changed fields without copying command lines, accounts or XML
// into the summary. Plan::restore still checks the full service identity.
fn snapshot_comparison(saved: &Config, current: &Config, english: bool) -> SnapshotComparison {
    let t = |zh: &'static str, en: &'static str| if english { en } else { zh };
    let matched = || SnapshotComparison {
        state: RestoreState::Matches,
        summary: t(
            "与快照一致，无需恢复。",
            "Matches snapshot. No restore needed.",
        )
        .into(),
    };
    let message = match (saved, current) {
        (
            Config::Service {
                startup,
                command,
                account,
            },
            Config::Service {
                startup: now,
                command: cmd,
                account: user,
            },
        ) => {
            let identity = match (command != cmd, account != user) {
                (true, true) => Some(t("启动命令和登录账户", "Startup command and logon account")),
                (true, false) => Some(t("启动命令", "Startup command")),
                (false, true) => Some(t("登录账户", "Logon account")),
                (false, false) => None,
            };
            if let Some(identity) = identity {
                let mut warning = identity.to_owned();
                warning.push_str(t(
                    "已变更，无法自动恢复。",
                    " changed. Automatic restore is blocked.",
                ));
                if startup != now {
                    warning.push_str(t("\n启动类型也已变更。", "\nStartup type also changed."));
                }
                return SnapshotComparison {
                    state: RestoreState::Blocked,
                    summary: warning,
                };
            }
            if startup == now {
                return matched();
            }
            t(
                "启动类型与快照不同。",
                "Startup type differs from the snapshot.",
            )
        }
        (
            Config::Task { enabled, xml },
            Config::Task {
                enabled: active,
                xml: definition,
            },
        ) => match (enabled != active, xml != definition) {
            // The Enabled element alone can account for the XML change.
            (true, true) => t(
                "启用状态已变更，请核对下方 XML 差异。",
                "Enabled state changed. Review the XML differences below.",
            ),
            (false, true) => t(
                "任务定义与快照不同。",
                "Task definition differs from the snapshot.",
            ),
            (true, false) => t(
                "启用状态与快照不同。",
                "Enabled state differs from the snapshot.",
            ),
            (false, false) => return matched(),
        },
        (Config::Absent, Config::Absent) => return matched(),
        (Config::Absent, Config::Task { .. }) => {
            t("快照中没有此任务。", "The task was absent in the snapshot.")
        }
        (Config::Task { .. }, Config::Absent) => {
            t("此任务当前不存在。", "The task is now missing.")
        }
        _ => t(
            "配置类型与快照不同。",
            "Configuration type differs from the snapshot.",
        ),
    };
    SnapshotComparison {
        state: RestoreState::Review,
        summary: message.into(),
    }
}

impl Shell {
    pub(super) fn leave_history(&mut self) {
        self.history.previous.clear();
        self.history.older = false;
        self.history.reading = false;
        self.history.generation += 1;
        self.history.version_focus.take();
        self.history_id = None;
        self.records.clear();
    }

    pub(super) fn load_history(&mut self, reset: bool, cx: &Cx) {
        self.load_history_page(self.history.previous.clone(), reset, cx);
    }

    fn load_history_page(&mut self, previous: Vec<i64>, reset: bool, cx: &Cx) {
        self.history.generation += 1;
        let generation = self.history.generation;
        self.history.reading = true;
        let before = previous.last().copied();
        let dir = self.dir.clone();
        self.job(
            cx,
            move || {
                if !dir.join("history.sqlite3").try_exists()? {
                    return Ok((vec![], false));
                }
                Store::open(&dir)?.page(before, 300)
            },
            move |s, result, _| {
                if s.history.generation != generation || s.page != Page::History {
                    return;
                }
                s.history.reading = false;
                match result {
                    Ok((records, older)) => {
                        // A failed page read must keep the old navigation cursor.
                        s.history.previous = previous;
                        s.records = records;
                        s.history.older = older;
                        if reset {
                            s.history_checked.clear();
                            s.history_id = None;
                        }
                        s.rebuild(reset);
                    }
                    Err(error) => s.notice = Some(format!("SQLite · {error:#}")),
                }
            },
        );
    }

    pub(super) fn move_history(&mut self, older: bool, cx: &Cx) {
        if let Some(previous) = self
            .history
            .destination(older, self.records.last().map(|r| r.id))
        {
            self.load_history_page(previous, true, cx);
        }
    }

    pub(super) fn history_status(&self, r: &Record) -> (&'static str, Hsla) {
        match r.status.as_str() {
            "saved" => (self.t("已保存", "Saved"), self.c.accent),
            "applied" => (self.t("已执行", "Applied"), self.c.good),
            "failed" => (self.t("失败", "Failed"), self.c.bad),
            _ => (self.t("待核实", "Pending"), self.c.warn),
        }
    }
    pub(super) fn history_action(&self, r: &Record) -> &'static str {
        if r.restoring {
            self.t("恢复配置", "Restore")
        } else {
            self.action_name(&r.action)
        }
    }

    fn chosen(&self) -> Vec<&Record> {
        self.records
            .iter()
            .filter(|r| {
                if self.history_checked.is_empty() {
                    self.history_id == Some(r.id)
                } else {
                    self.history_checked.contains(&r.id)
                }
            })
            .collect()
    }

    fn checked_records(&self) -> Result<Vec<&Record>> {
        let items = self.chosen();
        anyhow::ensure!(
            !items.is_empty(),
            "{}",
            self.t("请先选择快照", "Select snapshots first")
        );
        let mut seen = BTreeSet::new();
        for h in &items {
            anyhow::ensure!(
                seen.insert(h.before.target.name().to_lowercase()),
                "{}  {}",
                self.t("每个目标请只选一个版本", "Select only one version of"),
                h.before.target.name()
            );
        }
        Ok(items)
    }

    fn restore(&mut self) {
        match self.checked_records() {
            Ok(rows) => {
                let items = rows
                    .into_iter()
                    .map(|r| (r.before.target.clone(), Plan::restore_record(&self.data, r)))
                    .collect();
                self.review(items);
            }
            Err(e) => self.notice = Some(e.to_string()),
        }
    }

    pub(super) fn save_snapshots(&mut self, items: Vec<Snapshot>, imported: bool, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let dir = self.dir.clone();
        let count = items.len();
        self.busy = true;
        self.dialog = Some(Dialog::Working);
        self.job(
            cx,
            move || {
                let mut db = Store::open(&dir)?;
                db.save(&items, imported)
            },
            move |s, result, cx| {
                s.busy = false;
                s.dialog = None;
                match result {
                    Ok(()) => {
                        if s.page == Page::History {
                            s.load_history_page(Vec::new(), true, cx);
                        }
                        s.acknowledge(
                            format!("{}  {count}", s.t("已保存快照", "Snapshots saved")),
                            cx,
                        );
                        s.rebuild(false);
                    }
                    Err(e) => {
                        s.dialog = Some(Dialog::Info(
                            s.t("保存失败", "Save failed").into(),
                            format!("{e:#}"),
                        ))
                    }
                }
            },
        );
    }

    pub(super) fn save_selected(&mut self, cx: &mut Cx) {
        let result = self
            .selected_targets()
            .iter()
            .map(|t| Snapshot::from_inventory(&self.data, t))
            .collect::<Result<Vec<_>>>();
        match result {
            Ok(items) => self.save_snapshots(items, false, cx),
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
    }

    fn save_all(&mut self, cx: &mut Cx) {
        let items: Vec<_> = self
            .data
            .services
            .iter()
            .filter_map(|s| Snapshot::service(s).ok())
            .chain(
                self.data
                    .tasks
                    .iter()
                    .filter_map(|t| Snapshot::task(t).ok()),
            )
            .collect();
        if !items.is_empty() {
            self.save_snapshots(items, false, cx);
        }
    }

    fn export_records(&mut self, cx: &mut Cx) {
        match self.checked_records() {
            Err(e) => self.notice = Some(e.to_string()),
            Ok(rows) => {
                let entries: Result<Vec<_>> =
                    rows.into_iter().map(Record::export_snapshot).collect();
                let bytes = entries.and_then(|entries| {
                    let backup = Bundle {
                        version: 1,
                        entries,
                    };
                    let bytes = serde_json::to_vec_pretty(&backup)?;
                    anyhow::ensure!(bytes.len() <= 64 * 1024 * 1024, "Bundle exceeds 64 MiB");
                    Ok(bytes)
                });
                let name = format!("winordo-{}.json", Local::now().format("%Y%m%d-%H%M%S"));
                self.save_file(name, bytes, cx);
            }
        }
    }

    fn history_ready(&self) -> bool {
        self.page == Page::History && !self.busy && !self.history.reading && self.dialog.is_none()
    }

    fn snapshot_button(
        &self,
        id: &'static str,
        label: impl Into<gpui::SharedString>,
        icon: Option<I>,
        tone: Tone,
        cx: &Cx,
        click: impl Fn(&mut Self, &mut Window, &mut Cx) + 'static,
    ) -> gpui::Stateful<Div> {
        let ready = self.history_ready();
        self.button(id, label, icon, tone, cx, move |s, w, cx| {
            if ready && s.history_ready() {
                // These actions can replace their own controls or open a preview.
                s.focus.focus(w, cx);
                click(s, w, cx);
            }
        })
        .when(ready, |button| button.focusable().tab_stop(true))
        .when(!ready, |button| button.opacity(0.4).cursor_default())
        .when(tone == Tone::Primary, |button| {
            button.focus_visible(|style| style.border_color(self.c.text))
        })
    }

    pub(super) fn history_tools(&self, cx: &Cx) -> Vec<AnyElement> {
        let mut tools = vec![
            self.snapshot_button(
                "import",
                self.t("导入", "Import"),
                Some(I::Upload),
                Tone::Neutral,
                cx,
                |s, w, cx| s.import(true, w, cx),
            )
            .into_any_element(),
        ];
        if self.data.collected_at > 0 && has_snapshot_source(&self.data) {
            tools.push(
                self.snapshot_button(
                    "save-all",
                    self.t("快照全部可读配置", "Snapshot readable items"),
                    Some(I::Archive),
                    if self.records.is_empty() {
                        Tone::Primary
                    } else {
                        Tone::Neutral
                    },
                    cx,
                    |s, _, cx| s.save_all(cx),
                )
                .into_any_element(),
            );
        }
        tools
    }

    pub(super) fn history_welcome(&self, cx: &Cx) -> Div {
        let c = self.c;
        let links = line()
            .flex_shrink_0()
            .gap_3()
            .child(self.snapshot_button(
                "choose-service",
                Page::Services.label(self.en()),
                Some(I::Server),
                Tone::Neutral,
                cx,
                |s, w, cx| s.navigate(Page::Services, w, cx),
            ))
            .child(self.snapshot_button(
                "choose-task",
                Page::Tasks.label(self.en()),
                Some(I::CalendarClock),
                Tone::Neutral,
                cx,
                |s, w, cx| s.navigate(Page::Tasks, w, cx),
            ));
        stack()
            .flex_1()
            .px_4()
            .items_center()
            .justify_center()
            .gap(px(if self.short { 8. } else { 12. }))
            .child(welcome_heading(
                self.t("还没有配置快照", "No snapshots yet"),
                self.short,
                c,
            ))
            .child(
                text(
                    self.t(
                        "在服务或计划任务的详情中保存第一份快照。",
                        "Save a snapshot from the details of a service or scheduled task.",
                    ),
                    14.,
                    c.muted,
                )
                .text_center(),
            )
            .child(
                text(
                    self.t(
                        "执行修改前，时序也会自动备份相关配置。",
                        "WinOrdo also saves a snapshot before applying changes.",
                    ),
                    13.,
                    c.muted,
                )
                .text_center(),
            )
            .child(links.mt(px(if self.short { 4. } else { 8. })))
    }

    pub(super) fn xml_diff(&self, old: &str, new: &str) -> Div {
        let c = self.c;
        let left: Vec<_> = old.lines().collect();
        let right: Vec<_> = new.lines().collect();
        let common = left.iter().zip(&right).take_while(|(a, b)| a == b).count();
        let end = left[common..]
            .iter()
            .rev()
            .zip(right[common..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        let diff = |lines: &[&str], mark: &str| {
            let snippet = lines[common..lines.len() - end]
                .iter()
                .take(12)
                .map(|line| {
                    format!(
                        "{mark} {}",
                        line.trim().chars().take(350).collect::<String>()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            if snippet.is_empty() {
                "—".into()
            } else {
                snippet
            }
        };
        stack()
            .gap_1()
            .child(text(
                self.t(
                    "变更区段预览 · 前 12 行",
                    "Changed section · first 12 lines",
                ),
                12.,
                c.muted,
            ))
            .child(text(diff(&left, "−"), 12., c.bad))
            .child(text(diff(&right, "+"), 12., c.good))
    }

    fn config_summary(&self, cfg: &Config) -> String {
        match cfg {
            Config::Service { startup, .. } => self.startup(Some(*startup)).to_owned(),
            Config::Task { enabled, .. } => if *enabled {
                self.t("任务已启用", "Task enabled")
            } else {
                self.t("任务已禁用", "Task disabled")
            }
            .into(),
            Config::Absent => self.t("任务不存在", "Task absent").into(),
        }
    }

    // Keep both directions in place so repeated clicks can't reverse direction at an edge.
    pub(super) fn history_button(
        &self,
        id: &'static str,
        label: &'static str,
        glyph: I,
        enabled: bool,
        cx: &Cx,
        navigate: impl Fn(&mut Self, &mut Cx) + 'static,
    ) -> gpui::Stateful<Div> {
        let enabled = enabled && self.history_ready();
        self.button(id, label, Some(glyph), Tone::Quiet, cx, move |s, w, cx| {
            if enabled && s.history_ready() {
                let previous = s.history_id;
                navigate(s, cx);
                if !s.history_ready()
                    || !s.history_checked.is_empty()
                    || !keep_version_focus(
                        w.last_input_was_keyboard(),
                        &s.rows,
                        &s.records,
                        previous,
                        s.history_id,
                    )
                {
                    s.focus.focus(w, cx);
                }
            }
        })
        .when(enabled, |el| el.focusable().tab_stop(true))
        .when(!enabled, |el| {
            el.opacity(0.4)
                .cursor_default()
                .aria_description(self.t("不可用", "Unavailable"))
        })
    }

    fn history_versions(&self, versions: Versions, cx: &Cx) -> Div {
        let c = self.c;
        let [older_focus, newer_focus] = self
            .history
            .version_focus
            .get_or_init(|| std::array::from_fn(|_| cx.focus_handle().tab_stop(true)));
        let mut row = line()
            .child(
                text(
                    format!(
                        "{} {}/{}",
                        self.t("本页版本", "Version"),
                        versions.position,
                        versions.total
                    ),
                    design::CAPTION,
                    c.muted,
                )
                .font_features(design::tabular()),
            )
            .child(spacer());
        for (id, label, glyph, destination, focus) in [
            (
                "older-version",
                self.t("上一版", "Older"),
                I::ChevronLeft,
                versions.older,
                older_focus,
            ),
            (
                "newer-version",
                self.t("下一版", "Newer"),
                I::ChevronRight,
                versions.newer,
                newer_focus,
            ),
        ] {
            row = row.child(
                self.history_button(id, label, glyph, destination.is_some(), cx, move |s, _| {
                    if let Some(record_id) = destination
                        && let Some(index) = s.rows.iter().position(
                            |row| matches!(row, Row::History(i) if s.records[*i].id == record_id),
                        )
                    {
                        s.history_id = Some(record_id);
                        s.list_cursor = Some(index);
                        s.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
                    }
                })
                .when(destination.is_some() && self.history_ready(), |el| {
                    el.track_focus(focus)
                })
                .h(px(26.))
                .px(px(4.)),
            );
        }
        row
    }

    fn history_actions(&self, comparison: Option<&SnapshotComparison>, cx: &Cx) -> Div {
        let label = self.t("预览恢复", "Review restore");
        let restore = if let Some(reason) = restore_unavailable(comparison) {
            // Keep the primary button's dimensions without attaching a click or focus handler.
            line()
                .id("restore")
                .role(gpui::Role::Button)
                .aria_label(label)
                .aria_description(reason.to_owned())
                .h(px(design::CONTROL_HEIGHT))
                .min_h(px(design::CONTROL_MIN_HEIGHT))
                .gap(px(design::BUTTON_GAP))
                .px(px(design::BUTTON_PADDING_X))
                .rounded(px(design::RADIUS_CONTROL))
                .border_1()
                .border_color(self.c.line)
                .bg(self.c.bg)
                .flex_shrink_0()
                .cursor_default()
                .child(icon(I::Undo2, design::BUTTON_ICON_SIZE, self.c.muted))
                .child(strong(label, design::CONTROL_FONT_SIZE, self.c.muted).whitespace_nowrap())
        } else {
            self.snapshot_button(
                "restore",
                label,
                Some(I::Undo2),
                Tone::Primary,
                cx,
                |s, _, _| s.restore(),
            )
        };
        line().gap_2().child(restore).child(self.snapshot_button(
            "export",
            self.t("导出", "Export"),
            Some(I::Download),
            Tone::Neutral,
            cx,
            |s, _, cx| s.export_records(cx),
        ))
    }

    fn snapshot_value(&self, label: &'static str, value: &Config) -> Div {
        line()
            .gap_2()
            .justify_between()
            .child(text(label, design::CAPTION, self.c.muted).flex_shrink_0())
            .child(strong(
                self.config_summary(value),
                design::CONTROL_FONT_SIZE,
                self.c.text,
            ))
    }

    pub(super) fn history_detail(&self, cx: &Cx) -> Div {
        let c = self.c;
        let chosen = self.chosen();
        if chosen.is_empty() {
            return self.empty(self.t("尚未保存快照", "No snapshots yet"));
        }
        let note = if chosen.iter().any(|r| r.before.config == Config::Absent) {
            self.t(
                "恢复到任务创建前会删除该任务。请先核对恢复预览，已执行的操作无法撤销。",
                "Restoring a task to before its creation removes it. Review the changes first. Completed work cannot be undone.",
            )
        } else {
            self.t(
                "只恢复服务启动类型或任务定义及启用状态。运行记录和已发生的操作无法回退。",
                "Restores service startup or task definitions and enabled state. Execution history and side effects cannot be reverted.",
            )
        };
        let mut block = stack()
            .p(px(if self.compact { 12. } else { 15. }))
            .gap(px(10.))
            .flex_shrink_0();
        let clear = || {
            self.snapshot_button(
                "clear-records",
                self.t("清空选择", "Clear"),
                None,
                Tone::Quiet,
                cx,
                |s, _, _| s.history_checked.clear(),
            )
            .h(px(26.))
        };
        if chosen.len() > 1 {
            return block
                .child(
                    line()
                        .gap_2()
                        .child(strong(
                            format!("{}  {}", self.t("已选快照", "Selected"), chosen.len()),
                            16.,
                            c.text,
                        ))
                        .child(spacer())
                        .child(clear()),
                )
                .child(self.history_actions(None, cx))
                .child(text(note, design::CAPTION, c.muted))
                .child(self.divider())
                .children(chosen.into_iter().map(|r| {
                    let (status, color) = self.history_status(r);
                    stack()
                        .gap_1()
                        .flex_shrink_0()
                        .child(strong(r.before.target.name().to_owned(), 13., c.text))
                        .child(
                            line()
                                .gap_2()
                                .child(
                                    text(
                                        timestamp(Some(r.at), "%Y-%m-%d %H:%M:%S"),
                                        design::CAPTION,
                                        c.muted,
                                    )
                                    .font_features(design::tabular()),
                                )
                                .child(spacer())
                                .child(text(status, design::CAPTION, color)),
                        )
                }));
        }
        let h = chosen[0];
        let (status, color) = self.history_status(h);
        block = block
            .child(strong(h.before.target.name().to_owned(), 16., c.text))
            .child(
                line()
                    .gap_2()
                    .child(dot(color))
                    .child(text(status, design::CAPTION, color))
                    .child(
                        text(self.history_action(h), design::CAPTION, c.muted)
                            .flex_1()
                            .truncate(),
                    )
                    .when(!self.history_checked.is_empty(), |row| row.child(clear())),
            )
            .child(
                text(timestamp(Some(h.at), "%Y-%m-%d %H:%M:%S"), 13., c.text)
                    .font_features(design::tabular()),
            );
        if self.history_checked.is_empty() {
            let versions = visible_versions(&self.rows, &self.records, h);
            if versions.total > 1 {
                block = block.child(self.history_versions(versions, cx));
            }
        }
        let current = Snapshot::from_inventory(&self.data, &h.before.target);
        let comparison = current
            .as_ref()
            .ok()
            .map(|now| snapshot_comparison(&h.before.config, &now.config, self.en()));
        block = block.child(self.history_actions(comparison.as_ref(), cx));
        if let Some(batch) = h.batch
            && matches!(h.status.as_str(), "applied" | "saved")
        {
            let group = self
                .records
                .iter()
                .filter(|r| {
                    r.batch == Some(batch) && matches!(r.status.as_str(), "applied" | "saved")
                })
                .map(|r| r.id)
                .collect::<BTreeSet<_>>();
            if group.len() > 1 {
                block = block.child(self.snapshot_button(
                    "batch",
                    format!(
                        "{}  ·  {}",
                        self.t("选择同一批快照", "Select batch"),
                        group.len()
                    ),
                    Some(I::Layers),
                    Tone::Neutral,
                    cx,
                    move |s, w, cx| {
                        // Reveal every selected item, including filtered rows.
                        s.filter = Filter::default();
                        s.query.clear();
                        s.search.update(cx, |i, cx| i.set_value("", w, cx));
                        s.history_checked = group.clone();
                        s.rebuild(true);
                    },
                ));
            }
        }
        // Keep the comparison above potentially long XML previews.
        if let Some(comparison) = comparison {
            let color = if comparison.state == RestoreState::Matches {
                c.good
            } else {
                c.warn
            };
            block = block.child(text(comparison.summary, 13., color));
        }
        block = block
            .child(text(note, design::CAPTION, c.muted))
            .child(self.divider())
            .child(self.snapshot_value(self.t("快照值", "Saved"), &h.before.config));
        if !h.message.is_empty() {
            block = block.child(text(h.message.clone(), 13., c.bad));
        }
        if let Some(after) = &h.after {
            block = block.child(self.snapshot_value(self.t("操作后", "After operation"), after));
            if let (Config::Task { xml: a, .. }, Config::Task { xml: b, .. }) =
                (&h.before.config, after)
                && a != b
            {
                block = block.child(self.xml_diff(a, b));
            }
        }
        match current {
            Ok(now) => {
                block = block.child(self.snapshot_value(self.t("当前值", "Current"), &now.config));
                if let (Config::Task { xml: a, .. }, Config::Task { xml: b, .. }) =
                    (&h.before.config, &now.config)
                    && a != b
                    && h.after.as_ref() != Some(&now.config)
                {
                    block = block.child(self.xml_diff(a, b));
                }
            }
            Err(e) => block = block.child(text(e.to_string(), 13., c.warn)),
        }
        if let Config::Task { xml, .. } = &h.before.config {
            let xml = xml.clone();
            block = block.child(self.snapshot_button(
                "saved-xml",
                self.t("查看快照 XML", "View saved XML"),
                Some(I::FileCode),
                Tone::Quiet,
                cx,
                move |s, _, _| s.dialog = Some(Dialog::Info("XML".into(), xml.clone())),
            ));
        }
        block
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_snapshot_pages_keep_the_icon_beside_the_heading_to_make_room_for_actions() {
        use gpui::FlexDirection::{Column, Row};
        for (width, height, direction) in
            [(780., 370., Row), (805., 396., Row), (1260., 826., Column)]
        {
            let layout = design::layout(width, height, true);
            let mut heading = welcome_heading(
                "No snapshots yet",
                layout.short,
                design::palette(false, Accent::Azure),
            );
            assert_eq!(heading.style().flex_direction, Some(direction));
            assert_eq!(heading.style().flex_shrink, Some(0.));
        }
    }

    #[test]
    fn only_matched_or_blocked_single_snapshots_disable_restore_review() {
        assert_eq!(restore_unavailable(None), None);
        for state in [
            RestoreState::Matches,
            RestoreState::Blocked,
            RestoreState::Review,
        ] {
            let comparison = SnapshotComparison {
                state,
                summary: "reason".into(),
            };
            let reason = restore_unavailable(Some(&comparison));
            match state {
                RestoreState::Review => assert_eq!(reason, None),
                RestoreState::Matches | RestoreState::Blocked => assert_eq!(reason, Some("reason")),
            }
        }
    }

    #[test]
    fn service_differences_name_identity_changes_without_revealing_values() {
        let service = |startup, command: &str, account: &str| Config::Service {
            startup,
            command: command.to_owned(),
            account: account.to_owned(),
        };
        let saved = service(Startup::Automatic, "private-old", "private-user");
        assert_eq!(
            snapshot_comparison(&saved, &saved, false).state,
            RestoreState::Matches
        );
        let describe = |current, english, expected| {
            let result = snapshot_comparison(&saved, &current, english);
            assert_eq!(result.state, expected);
            assert!(!result.summary.contains("private-"));
            result.summary
        };
        let startup = service(Startup::Manual, "private-old", "private-user");
        let message = describe(startup, true, RestoreState::Review);
        assert!(message.contains("Startup type") && !message.contains("blocked"));

        let command = service(Startup::Automatic, "private-new", "private-user");
        let message = describe(command, false, RestoreState::Blocked);
        assert!(message.contains("启动命令") && !message.contains("登录账户"));
        assert!(message.contains("无法自动恢复"));

        let account = service(Startup::Automatic, "private-old", "private-admin");
        let message = describe(account, true, RestoreState::Blocked);
        assert!(message.contains("Logon account") && !message.contains("command"));
        assert!(message.contains("Automatic restore is blocked"));

        let all = service(Startup::Manual, "private-new", "private-admin");
        let message = describe(all, false, RestoreState::Blocked);
        for field in ["启动类型", "启动命令", "登录账户", "无法自动恢复"] {
            assert!(message.contains(field));
        }
    }

    #[test]
    fn task_differences_distinguish_definition_enabled_state_and_absence() {
        let task = |enabled, xml: &str| Config::Task {
            enabled,
            xml: xml.into(),
        };
        let saved = task(true, "old-xml");
        assert_eq!(
            snapshot_comparison(&saved, &saved, true).state,
            RestoreState::Matches
        );
        for (current, definition, state) in [
            (task(true, "new-xml"), true, false),
            (task(false, "old-xml"), false, true),
            (task(false, "new-xml"), false, true),
        ] {
            let result = snapshot_comparison(&saved, &current, false);
            assert_eq!(result.state, RestoreState::Review);
            let summary = result.summary;
            assert_eq!(summary.contains("任务定义"), definition);
            assert_eq!(summary.contains("启用状态"), state);
            assert!(!summary.contains("xml"));
        }
        assert_eq!(
            snapshot_comparison(&Config::Absent, &Config::Absent, true).state,
            RestoreState::Matches
        );
        let missing = snapshot_comparison(&saved, &Config::Absent, true);
        assert_eq!(missing.state, RestoreState::Review);
        assert!(missing.summary.contains("missing"));
        let created = snapshot_comparison(&Config::Absent, &saved, true);
        assert_eq!(created.state, RestoreState::Review);
        assert!(created.summary.contains("absent"));
    }

    #[test]
    fn toggling_enabled_alone_does_not_imply_other_task_changes() {
        let task = |enabled| Config::Task {
            enabled,
            xml: format!(
                r#"<Task xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"><Settings><Enabled>{enabled}</Enabled></Settings></Task>"#
            ),
        };
        let (saved, current) = (task(true), task(false));
        let zh = snapshot_comparison(&saved, &current, false).summary;
        let en = snapshot_comparison(&saved, &current, true).summary;
        assert!(zh.contains("启用状态") && zh.contains("XML") && !zh.contains("任务定义"));
        assert!(en.contains("Enabled state") && en.contains("XML") && !en.contains("definition"));
    }

    #[test]
    fn snapshot_all_requires_a_readable_service_or_a_complete_task() {
        let mut data = Inventory::default();
        data.services.push(Service::default());
        data.tasks.push(Task::default());
        assert!(!has_snapshot_source(&data));
        data.tasks[0].enabled = Some(false);
        assert!(!has_snapshot_source(&data));
        data.tasks[0].xml = Some("<Task/>".into());
        assert!(has_snapshot_source(&data));
        data.tasks[0].enabled = None;
        assert!(!has_snapshot_source(&data));
        data.services[0].startup = Some(Startup::Disabled);
        assert!(has_snapshot_source(&data));
    }

    #[test]
    fn page_buttons_keep_previous_on_the_left_and_next_on_the_right() {
        let mut pager = Pager {
            older: true,
            ..Pager::default()
        };
        assert_eq!(pager.page_buttons_enabled(), [false, true]);
        pager.previous.push(400);
        assert_eq!(pager.page_buttons_enabled(), [true, true]);
        pager.reading = true;
        assert_eq!(pager.page_buttons_enabled(), [false, false]);
        pager.reading = false;
        pager.older = false;
        assert_eq!(pager.page_buttons_enabled(), [true, false]);
    }

    #[test]
    fn pager_keeps_the_visible_cursor_until_the_next_read_succeeds() {
        let mut pager = Pager {
            previous: vec![400],
            older: true,
            ..Pager::default()
        };
        assert_eq!(pager.destination(true, Some(100)), Some(vec![400, 100]));
        assert_eq!(pager.destination(false, Some(100)), Some(vec![]));
        assert_eq!(pager.previous, [400]);
        pager.reading = true;
        assert_eq!(pager.destination(true, Some(100)), None);
        pager.reading = false;
        pager.older = false;
        assert_eq!(pager.destination(true, Some(100)), None);
        assert_eq!(Pager::default().destination(false, None), None);
    }

    fn record(id: i64, path: &str) -> Record {
        Record {
            id,
            at: 42,
            action: "save".into(),
            restoring: false,
            before: Snapshot {
                target: Target::Task(path.into()),
                config: Config::Task {
                    enabled: true,
                    xml: String::new(),
                },
            },
            after: None,
            status: "saved".into(),
            message: String::new(),
            batch: None,
        }
    }

    #[test]
    fn keyboard_version_steps_keep_focus_until_the_visible_edge() {
        let records = [
            record(5, "sync"),
            record(4, "other"),
            record(3, "sync"),
            record(2, "sync"),
            record(1, "sync"),
        ];
        let rows = [0, 1, 2, 4].map(Row::History);
        let keep = |keyboard, from, to| {
            keep_version_focus(keyboard, &rows, &records, Some(from), Some(to))
        };
        assert!(keep(true, 5, 3));
        assert!(keep(true, 1, 3));
        assert!(!keep(true, 3, 1));
        assert!(!keep(true, 3, 5));
        assert!(!keep(false, 5, 3));
        assert!(!keep(true, 3, 3));
        assert!(!keep(true, 3, 2));
        assert!(!keep(true, 4, 3));
    }

    #[test]
    fn version_links_skip_hidden_records_and_other_targets_even_on_tied_timestamps() {
        let records = [
            record(6, "sync"),
            record(5, "sync"),
            record(4, "backup"),
            record(3, "sync"),
            record(2, "sync"),
            record(1, "sync"),
        ];
        let rows = [0, 1, 2, 3, 5].map(Row::History);
        let version = visible_versions(&rows, &records, &records[3]);
        assert_eq!(
            version,
            Versions {
                older: Some(1),
                newer: Some(5),
                position: 2,
                total: 4,
            }
        );
        let only = visible_versions(&rows, &records, &records[2]);
        assert_eq!(only.total, 1);
        assert_eq!((only.older, only.newer), (None, None));
        let newest = visible_versions(&rows, &records, &records[0]);
        let oldest = visible_versions(&rows, &records, &records[5]);
        assert_eq!((newest.older, newest.newer), (Some(5), None));
        assert_eq!((oldest.older, oldest.newer), (None, Some(3)));
    }
}
