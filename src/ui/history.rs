use super::*;
use gpui::{AnyElement, Hsla};
use winordo::changes::{Bundle, Config, Plan, Snapshot};

#[derive(Default)]
pub(super) struct Pager {
    pub(super) previous: Vec<i64>,
    pub(super) older: bool,
    pub(super) reading: bool,
    generation: u64,
}

impl Shell {
    pub(super) fn leave_history(&mut self) {
        self.history.previous.clear();
        self.history.older = false;
        self.history.reading = false;
        self.history.generation += 1;
        self.history_id = None;
        self.records.clear();
    }

    pub(super) fn load_history(&mut self, reset: bool, cx: &Cx) {
        self.history.generation += 1;
        let generation = self.history.generation;
        self.history.reading = true;
        let before = self.history.previous.last().copied();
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
        if self.history.reading {
            return;
        }
        if older {
            if let Some(row) = self.records.last() {
                self.history.previous.push(row.id);
            }
        } else {
            self.history.previous.pop();
        }
        self.load_history(true, cx);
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
                            s.history.previous.clear();
                            s.load_history(true, cx);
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

    pub(super) fn history_tools(&self, cx: &Cx) -> Vec<AnyElement> {
        let mut tools = vec![
            self.button(
                "import",
                self.t("导入", "Import"),
                Some(I::Upload),
                Tone::Neutral,
                cx,
                |s, w, cx| s.import(true, w, cx),
            )
            .into_any_element(),
        ];
        if self.history_id.is_some() || !self.history_checked.is_empty() {
            tools.push(
                self.button(
                    "export",
                    self.t("导出选中项", "Export selection"),
                    Some(I::Download),
                    Tone::Neutral,
                    cx,
                    |s, _, cx| s.export_records(cx),
                )
                .into_any_element(),
            );
        }
        if self.data.collected_at > 0 {
            tools.push(
                self.button(
                    "save-all",
                    self.t("快照全部可读配置", "Snapshot readable items"),
                    Some(I::Archive),
                    Tone::Primary,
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
            .gap_3()
            .child(self.button(
                "choose-service",
                Page::Services.label(self.en()),
                Some(I::Server),
                Tone::Selected,
                cx,
                |s, w, cx| s.navigate(Page::Services, w, cx),
            ))
            .child(self.button(
                "choose-task",
                Page::Tasks.label(self.en()),
                Some(I::CalendarClock),
                Tone::Neutral,
                cx,
                |s, w, cx| s.navigate(Page::Tasks, w, cx),
            ));
        stack()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                line()
                    .size(px(62.))
                    .justify_center()
                    .rounded(px(19.))
                    .bg(c.tint)
                    .child(Page::History.fluent(true, 32., c.accent)),
            )
            .child(strong(
                self.t("还没有配置快照", "No snapshots yet"),
                19.,
                c.text,
            ))
            .child(text(
                self.t(
                    "选择服务或计划任务，在详情中保存配置快照。",
                    "Select a service or scheduled task and save a snapshot from its details.",
                ),
                14.,
                c.muted,
            ))
            .child(text(
                self.t(
                    "执行修改前，时序也会自动备份相关配置。",
                    "WinOrdo also backs up the relevant settings before you apply changes.",
                ),
                13.,
                c.muted,
            ))
            .child(links.mt_2())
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

    pub(super) fn history_detail(&self, cx: &Cx) -> Div {
        let c = self.c;
        let chosen = self.chosen();
        if chosen.is_empty() {
            return self.empty(self.t("尚未保存快照", "No snapshots yet"));
        }
        let note = self.t(
            "只恢复服务启动类型或任务定义及启用状态。运行记录和已发生的操作无法回退。",
            "Restores service startup or task definitions and enabled state. Execution history and side effects cannot be reverted.",
        );
        let mut block = stack()
            .p_4()
            .gap_3()
            .flex_shrink_0()
            .child(strong(
                format!(
                    "{} · {}",
                    self.t("已选记录", "Selected records"),
                    chosen.len()
                ),
                16.,
                c.text,
            ))
            .child(self.button(
                "restore",
                self.t("预览恢复", "Review restore"),
                Some(I::Undo2),
                Tone::Primary,
                cx,
                |s, _, _| s.restore(),
            ))
            .child(text(note, 12., c.muted));
        if chosen.len() > 1 {
            return block
                .child(self.button(
                    "clear-records",
                    self.t("清空选择", "Clear"),
                    None,
                    Tone::Quiet,
                    cx,
                    |s, _, _| s.history_checked.clear(),
                ))
                .children(
                    chosen
                        .into_iter()
                        .map(|r| text(r.before.target.name().to_owned(), 13., c.text)),
                );
        }
        let h = chosen[0];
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
                block = block.child(self.button(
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
        block = block
            .child(self.divider())
            .child(strong(h.before.target.name().to_owned(), 15., c.text))
            .child(self.property(
                self.history_action(h),
                timestamp(Some(h.at), "%Y-%m-%d %H:%M:%S"),
            ))
            .child(self.property(
                self.t("快照值", "Saved value"),
                self.config_summary(&h.before.config),
            ));
        if !h.message.is_empty() {
            block = block.child(text(h.message.clone(), 13., c.bad));
        }
        if let Some(after) = &h.after {
            block = block.child(self.property(
                self.t("操作后", "After operation"),
                self.config_summary(after),
            ));
            if let (Config::Task { xml: a, .. }, Config::Task { xml: b, .. }) =
                (&h.before.config, after)
                && a != b
            {
                block = block.child(self.xml_diff(a, b));
            }
        }
        match Snapshot::from_inventory(&self.data, &h.before.target) {
            Ok(now) => {
                block = block.child(self.property(
                    self.t("当前值", "Current value"),
                    self.config_summary(&now.config),
                ));
                if now.config == h.before.config {
                    block =
                        block.child(text(self.t("与快照一致", "Matches snapshot"), 13., c.good));
                } else if let (Config::Task { xml: a, .. }, Config::Task { xml: b, .. }) =
                    (&h.before.config, &now.config)
                    && a != b
                {
                    block = block.child(self.xml_diff(a, b));
                }
            }
            Err(e) => block = block.child(text(e.to_string(), 13., c.warn)),
        }
        if let Config::Task { xml, .. } = &h.before.config {
            let xml = xml.clone();
            block = block.child(self.button(
                "saved-xml",
                self.t("查看快照 XML", "View saved XML"),
                Some(I::FileCode),
                Tone::Neutral,
                cx,
                move |s, _, _| s.dialog = Some(Dialog::Info("XML".into(), xml.clone())),
            ));
        }
        block
    }
}
