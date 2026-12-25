//! Keep the evidence beside the list while browsing with the arrow keys.
use super::*;

impl Shell {
    fn enabled_triggers(&self, task: &Task) -> String {
        if task.enabled == Some(false) {
            return self.t("任务已禁用", "Task disabled").into();
        }
        if task.config_error.is_some() && task.triggers.is_empty() {
            return self.t("信息不全", "Unavailable").into();
        }
        let mut names = Vec::new();
        for trigger in task.triggers.iter().filter(|tr| tr.enabled) {
            let name = self.trigger_name(&trigger.kind);
            if !names.contains(&name) {
                names.push(name);
            }
        }
        if names.is_empty() {
            self.t("未见启用的触发器", "No enabled trigger found")
                .into()
        } else {
            names.join(" · ")
        }
    }

    pub(super) fn source_details(&self, hit: &Hit, id: usize, cx: &Cx) -> Div {
        let c = self.c;
        let when = |at| timestamp(at, "%m-%d  %H:%M:%S");
        let cell = |key, value: String| {
            stack()
                .id(key)
                .flex_1()
                .gap_1()
                .child(text(key, 12., c.muted).truncate())
                .child(strong(value.clone(), 14., c.text).truncate())
                .tooltip(move |w, cx| Tooltip::new(value.clone()).build(w, cx))
        };
        let mut fields = line().gap_4();
        let (title, action, glyph) = match hit.source {
            Source::Task(i) => {
                let t = &self.data.tasks[i];
                let last = match (t.last, t.result) {
                    (Some(at), Some(code)) => format!("{}  ·  0x{code:08X}", when(Some(at))),
                    _ => when(t.last),
                };
                let next = if t.enabled == Some(false) {
                    "—".into()
                } else if t.next.is_none() {
                    self.t("未提供下次时间", "No next time reported").into()
                } else {
                    when(t.next)
                };
                fields = fields
                    .child(cell(
                        self.t("启用的触发器", "Enabled triggers"),
                        self.enabled_triggers(t),
                    ))
                    .child(cell(
                        self.t("上次运行与返回值", "Last run and result"),
                        last,
                    ))
                    .child(cell(self.t("下次预计执行", "Next scheduled run"), next));
                (t.name(), self.t("查看任务", "View task"), I::CalendarClock)
            }
            Source::Service(i) => {
                let s = &self.data.services[i];
                let host = s
                    .pid
                    .filter(|pid| *pid > 0)
                    .map(|pid| {
                        let count = self
                            .data
                            .services
                            .iter()
                            .filter(|v| v.pid == Some(pid))
                            .count();
                        if count > 1 {
                            if self.en() {
                                format!("PID {pid}  ·  {count} services")
                            } else {
                                format!("PID {pid}  ·  {count} 个服务共享")
                            }
                        } else {
                            format!("PID {pid}")
                        }
                    })
                    .unwrap_or_else(|| "—".into());
                fields = fields
                    .child(cell(
                        self.t("启动类型", "Startup type"),
                        self.startup(s.startup).into(),
                    ))
                    .child(cell(
                        self.t("当前状态", "Current state"),
                        self.state(s.state).0.into(),
                    ))
                    .child(cell(self.t("清单中的宿主", "Host in inventory"), host));
                (
                    s.name.as_str(),
                    self.t("查看服务", "View service"),
                    I::Server,
                )
            }
            Source::Log(i) => {
                let e = &self.data.events[i];
                fields = fields
                    .child(cell(self.t("记录时间", "Recorded"), when(Some(e.at))))
                    .child(cell(self.t("事件 ID", "Event ID"), e.event_id.to_string()))
                    .child(cell(
                        self.t("记录的进程 ID", "Recorded PID"),
                        e.process_id
                            .map(|pid| pid.to_string())
                            .unwrap_or_else(|| "—".into()),
                    ));
                (
                    e.label.as_str(),
                    self.t("查看记录", "View record"),
                    I::FileClock,
                )
            }
        };
        let open = self.button(
            "source-details",
            action,
            Some(I::ArrowUpRight),
            Tone::Selected,
            cx,
            move |s, w, cx| s.open_source(id, w, cx),
        );
        let panel = self.panel().px_4().py_3().gap_2().flex_shrink_0();
        if self.short {
            panel.child(fields.child(open))
        } else {
            panel
                .child(
                    line()
                        .gap_2()
                        .child(icon(glyph, 17., c.accent))
                        .child(strong(title.to_owned(), 14., c.text).flex_1().truncate())
                        .child(open),
                )
                .child(fields)
        }
    }
}
