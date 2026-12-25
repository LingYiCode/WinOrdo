use super::*;
use windows::core::HRESULT;
use winordo::changes::Action;

fn shown(s: &str) -> &str {
    if s.trim().is_empty() { "—" } else { s }
}

impl Shell {
    pub(super) fn trigger_name<'a>(&self, kind: &'a str) -> &'a str {
        match kind {
            "LogonTrigger" => self.t("登录时", "At logon"),
            "BootTrigger" => self.t("开机时", "At startup"),
            "TimeTrigger" => self.t("指定时间", "At time"),
            "CalendarTrigger" => self.t("日历", "Calendar"),
            "EventTrigger" => self.t("事件", "Event"),
            "IdleTrigger" => self.t("空闲时", "When idle"),
            "RegistrationTrigger" => self.t("注册任务时", "On registration"),
            "SessionStateChangeTrigger" => self.t("会话状态改变时", "On session change"),
            _ => kind,
        }
    }

    pub(super) fn result_text(&self, code: u32) -> String {
        let known = match code {
            0 => Some(self.t("执行成功", "Success")),
            0x41300 => Some(self.t("就绪", "Ready")),
            0x41301 => Some(self.t("正在运行", "Running")),
            0x41302 => Some(self.t("已禁用", "Disabled")),
            0x41303 => Some(self.t("从未运行", "Never run")),
            0x41304 => Some(self.t("没有后续计划", "No more runs")),
            0x41305 => Some(self.t("未设置调度", "Not scheduled")),
            0x41306 => Some(self.t("已终止", "Terminated")),
            0x41307 => Some(self.t("没有有效触发器", "No enabled triggers")),
            0x41308 => Some(self.t("事件触发", "Event trigger")),
            _ => None,
        };
        let reason = if let Some(label) = known {
            label.to_owned()
        } else if code & 0x8000_0000 != 0 {
            let hr = HRESULT(code as i32);
            hr.message().trim().to_owned()
        } else {
            self.t(
                "程序返回非零值，具体含义请查阅程序说明",
                "Nonzero exit code. Check the program’s documentation.",
            )
            .to_owned()
        };
        format!("0x{code:08X}  ·  {reason}")
    }

    pub(super) fn property(&self, key: &'static str, value: impl AsRef<str>) -> Div {
        let query = if self.dialog.is_none()
            && matches!(self.page, Page::Services | Page::Tasks | Page::Search)
        {
            self.query.as_str()
        } else {
            ""
        };
        stack()
            .flex_shrink_0()
            .gap(px(2.))
            .child(text(key, design::CAPTION, self.c.muted))
            .child(
                self.c
                    .matched_text(shown(value.as_ref()).to_owned(), query, 13., self.c.text),
            )
    }

    pub(super) fn divider(&self) -> Div {
        div().w_full().h(px(1.)).flex_shrink_0().bg(self.c.line)
    }

    fn actions(
        &self,
        on_service: bool,
        state: Option<State>,
        can_stop: bool,
        can_pause: bool,
        enabled: Option<bool>,
        cx: &Cx,
    ) -> Div {
        let batch = state.is_none();
        let mut group = line().flex_wrap().gap(px(7.)).flex_shrink_0();
        let mut options = vec![];
        if on_service {
            if batch || state == Some(State::Stopped) {
                options.push((
                    self.t("启动", "Start"),
                    I::Play,
                    Action::Start,
                    Tone::Primary,
                ));
            }
            if can_stop {
                options.push((
                    self.t("停止", "Stop"),
                    I::Square,
                    Action::Stop,
                    Tone::Danger,
                ));
                options.push((
                    self.t("重启", "Restart"),
                    I::RotateCw,
                    Action::Restart,
                    Tone::Neutral,
                ));
            }
            if can_pause {
                if batch || state == Some(State::Running) {
                    options.push((
                        self.t("暂停", "Pause"),
                        I::Pause,
                        Action::Pause,
                        Tone::Neutral,
                    ));
                }
                if batch || state == Some(State::Paused) {
                    options.push((
                        self.t("恢复", "Resume"),
                        I::Play,
                        Action::Resume,
                        Tone::Neutral,
                    ));
                }
            }
        } else {
            if batch || (enabled == Some(true) && state == Some(State::Ready)) {
                options.push((
                    self.t("立即运行", "Run now"),
                    I::Play,
                    Action::RunTask,
                    Tone::Primary,
                ));
            }
            if batch || state == Some(State::Running) {
                options.push((
                    self.t("停止", "Stop"),
                    I::Square,
                    Action::StopTask,
                    Tone::Danger,
                ));
            }
            if batch || enabled == Some(false) {
                options.push((
                    self.t("启用", "Enable"),
                    I::CircleCheck,
                    Action::Enable(true),
                    Tone::Neutral,
                ));
            }
            if batch || enabled == Some(true) {
                options.push((
                    self.t("禁用", "Disable"),
                    I::Ban,
                    Action::Enable(false),
                    Tone::Neutral,
                ));
            }
            options.push((
                self.t("删除", "Delete"),
                I::Delete,
                Action::DeleteTask,
                Tone::Danger,
            ));
        }
        for (i, (label, ico, op, tone)) in options.into_iter().enumerate() {
            group =
                group.child(
                    self.button(("op", i), label, Some(ico), tone, cx, move |s, _, _| {
                        s.propose(op.clone())
                    }),
                );
        }
        group
    }

    fn startup_buttons(&self, current: Option<Startup>, cx: &Cx) -> Div {
        let mut types = line().gap(px(6.)).flex_wrap();
        for (i, mode) in [
            Startup::Automatic,
            Startup::Delayed,
            Startup::Manual,
            Startup::Disabled,
        ]
        .into_iter()
        .enumerate()
        {
            let active = current == Some(mode);
            types = types.child(self.button(
                ("type", i),
                self.startup(Some(mode)),
                None,
                if active {
                    Tone::Selected
                } else {
                    Tone::Neutral
                },
                cx,
                move |s, _, _| {
                    if !active {
                        s.propose(Action::Startup(mode));
                    }
                },
            ));
        }
        stack()
            .flex_shrink_0()
            .gap_2()
            .child(strong(self.t("启动类型", "Startup type"), 13., self.c.text))
            .child(types)
    }

    fn signature_check(&mut self, path: String, cx: &Cx) {
        let target = path.clone();
        self.signature
            .insert(path.clone(), self.t("校验中…", "Checking…").into());
        self.job(
            cx,
            move || native::files::verify_signature(&target),
            move |s, result, _| {
                let value = match result {
                    Ok(0) => s
                        .t(
                            "嵌入签名通过离线校验",
                            "Embedded signature verified offline",
                        )
                        .into(),
                    Ok(v) if v as u32 == 0x800b0100 => s
                        .t(
                            "未发现嵌入签名，未核查目录签名",
                            "No embedded signature. Catalog not checked.",
                        )
                        .into(),
                    Ok(v) => format!("{}  0x{:08X}", s.t("无法验证", "Unverified"), v as u32),
                    Err(e) => format!("{e:#}"),
                };
                s.signature.insert(path, value);
            },
        );
    }

    fn service_detail(&self, svc: &Service, cx: &Cx) -> Div {
        let c = self.c;
        let (label, color) = self.state(svc.state);
        let mut panel = stack()
            .p(px(16.))
            .gap(px(13.))
            .flex_shrink_0()
            .child(
                line()
                    .gap_2()
                    .child(icon(I::Boxes, 18., c.accent))
                    .child(pill(label, color))
                    .child(spacer())
                    .child(self.button(
                        "copy-service",
                        self.t("复制名称", "Copy"),
                        Some(I::Copy),
                        Tone::Quiet,
                        cx,
                        |s, _, cx| s.copy_selected(cx),
                    )),
            )
            .child(
                stack()
                    .gap_1()
                    .child(strong(svc.display.clone(), 17., c.text))
                    .child(text(svc.name.clone(), 12., c.muted)),
            );
        if svc.startup.is_some() {
            panel = panel
                .child(self.actions(true, Some(svc.state), svc.can_stop, svc.can_pause, None, cx))
                .child(self.divider())
                .child(self.startup_buttons(svc.startup, cx));
        }
        if let Some(error) = &svc.config_error {
            panel = panel.child(text(error.clone(), 12., c.warn));
        }
        panel = panel.child(self.divider());
        if !svc.description.is_empty() {
            panel = panel.child(c.matched_text(svc.description.clone(), &self.query, 13., c.muted));
        }
        if let Some(pid) = svc.pid {
            let host = self.frame.service_host(pid, &svc.name);
            let resource = host.map(|h| &h.usage);
            let cpu = hosts::cpu(resource.and_then(|r| r.cpu_percent));
            let mem = hosts::memory(resource.and_then(|r| r.working_set));
            let shared = host.map_or(0, |h| h.group.services.len());
            panel = panel.child(self.property(
                self.t("宿主进程 · CPU · 工作集", "Host · CPU · working set"),
                format!("PID {pid}  ·  {cpu}  ·  {mem}"),
            ));
            if shared > 1 {
                panel = panel.child(text(
                    format!(
                        "{} {shared} {}",
                        self.t("该进程由", "Shared by"),
                        self.t(
                            "项服务共享，以上为合计用量。",
                            "services. Process total shown."
                        )
                    ),
                    12.,
                    c.warn,
                ));
            }
            if host.is_some() {
                let name = svc.name.clone();
                panel = panel.child(self.button(
                    "locate-host",
                    self.t("在实时资源表中定位", "Locate in live usage"),
                    Some(I::ChartColumn),
                    Tone::Selected,
                    cx,
                    move |s, w, cx| s.locate_host(pid, &name, w, cx),
                ));
            }
        }
        let source = match svc.origin {
            Origin::Windows => self.t("系统服务", "Windows"),
            Origin::ThirdParty => self.t("第三方", "Third party"),
            Origin::Unknown => self.t("来源未知", "Unknown origin"),
        };
        panel = panel
            .child(self.property(
                self.t("厂商 · 来源推断", "Vendor · estimated origin"),
                format!("{} · {source}", shown(&svc.vendor)),
            ))
            .child(self.property(self.t("登录账户", "Account"), &svc.account))
            .child(self.property(self.t("启动命令", "Command"), &svc.command));
        if !svc.file.is_empty() {
            panel = panel.child(self.property(self.t("检查文件", "File to inspect"), &svc.file));
            if let Some(label) = self.signature.get(&svc.file) {
                panel = panel.child(text(label.clone(), 12., c.muted));
            } else if svc.availability == Availability::Present {
                let file = svc.file.clone();
                panel = panel.child(self.button(
                    "signature",
                    self.t("离线校验数字签名", "Verify signature offline"),
                    Some(I::ShieldCheck),
                    Tone::Neutral,
                    cx,
                    move |s, _, cx| s.signature_check(file.clone(), cx),
                ));
            }
        }
        panel
            .child(self.property(self.t("依赖服务", "Requires"), svc.dependencies.join(" · ")))
            .child(self.button(
                "save-svc",
                self.t("保存配置快照", "Save snapshot"),
                Some(I::Archive),
                Tone::Neutral,
                cx,
                |s, _, cx| s.save_selected(cx),
            ))
    }

    fn task_detail(&self, index: usize, cx: &Cx) -> Div {
        let c = self.c;
        let t = &self.data.tasks[index];
        let (label, color) = self.state(t.state);
        let mut panel = stack()
            .p(px(16.))
            .gap(px(13.))
            .flex_shrink_0()
            .child(
                line()
                    .gap_2()
                    .child(icon(I::CalendarClock, 18., c.accent))
                    .child(pill(label, color))
                    .child(spacer())
                    .child(self.button(
                        "copy-task",
                        self.t("复制路径", "Copy path"),
                        Some(I::Copy),
                        Tone::Quiet,
                        cx,
                        |s, _, cx| s.copy_selected(cx),
                    )),
            )
            .child(strong(t.name().to_owned(), 16., c.text))
            .child(text(t.path.clone(), 12., c.muted));
        if let Some(e) = &t.config_error {
            panel = panel.child(text(e.clone(), 12., c.warn));
        }
        if t.config_error.is_none() {
            panel = panel
                .child(self.actions(false, Some(t.state), false, false, t.enabled, cx))
                .child(
                    line()
                        .flex_wrap()
                        .gap_2()
                        .child(self.button(
                            "edit",
                            self.t("编辑 XML", "Edit XML"),
                            Some(I::Pencil),
                            Tone::Neutral,
                            cx,
                            move |s, w, cx| s.editor(Some(index), w, cx),
                        ))
                        .child(self.button(
                            "export",
                            self.t("导出 XML", "Export XML"),
                            Some(I::Download),
                            Tone::Neutral,
                            cx,
                            move |s, _, cx| s.export_xml(index, cx),
                        )),
                );
        }
        panel = panel
            .child(self.divider())
            .child(self.property(
                self.t("上次执行", "Last run"),
                timestamp(t.last, "%Y-%m-%d %H:%M:%S"),
            ))
            .child(self.property(
                self.t("下次预计执行", "Next scheduled"),
                timestamp(t.next, "%Y-%m-%d %H:%M:%S"),
            ))
            .child(self.property(
                self.t("上次返回值", "Last result"),
                t.result.map(|v| self.result_text(v)).unwrap_or_default(),
            ))
            .child(self.divider());
        for trigger in &t.triggers {
            let description = self.trigger_name(&trigger.kind);
            let mut desc = vec![
                description,
                &trigger.start,
                &trigger.repeat,
                &trigger.schedule,
            ];
            if !trigger.enabled {
                desc.push(self.t("已禁用", "Disabled"));
            }
            panel = panel.child(
                self.property(
                    self.t("触发器", "Trigger"),
                    desc.into_iter()
                        .filter(|v| !v.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · "),
                ),
            );
        }
        for a in &t.actions {
            let name = if a.path.is_empty() { &a.kind } else { &a.path };
            panel = panel.child(self.property(self.t("执行操作", "Action"), name));
            if !a.args.is_empty() {
                panel = panel.child(self.property(self.t("参数", "Arguments"), &a.args));
            }
            if !a.directory.is_empty() {
                panel =
                    panel.child(self.property(self.t("起始位置", "Working folder"), &a.directory));
            }
        }
        panel
            .child(self.property(self.t("作者", "Author"), &t.author))
            .child(self.property(self.t("运行身份", "Principal"), &t.principal))
            .child(self.property(self.t("说明", "Description"), &t.description))
            .child(self.button(
                "save-task",
                self.t("保存配置快照", "Save snapshot"),
                Some(I::Archive),
                Tone::Neutral,
                cx,
                |s, _, cx| s.save_selected(cx),
            ))
    }
    fn copy_selected(&mut self, cx: &mut Cx) {
        if let Some(t) = &self.selected {
            cx.write_to_clipboard(gpui::ClipboardItem::new_string(t.name().to_owned()));
            self.acknowledge(self.t("已复制", "Copied").into(), cx);
        }
    }

    pub(super) fn inspector(&self, cx: &Cx) -> Div {
        if !self.checked.is_empty() {
            let service = self.page == Page::Services;
            let mut panel = stack()
                .p_4()
                .gap_3()
                .flex_shrink_0()
                .child(strong(
                    format!("{}  {}", self.t("已选择", "Selected"), self.checked.len()),
                    17.,
                    self.c.text,
                ))
                .child(self.actions(service, None, true, true, None, cx));
            if service {
                panel = panel.child(self.startup_buttons(None, cx));
            }
            return panel
                .child(self.button(
                    "save-batch",
                    self.t("保存选中项快照", "Save snapshots"),
                    Some(I::Archive),
                    Tone::Neutral,
                    cx,
                    |s, _, cx| s.save_selected(cx),
                ))
                .child(self.button(
                    "clear-batch",
                    self.t("清空选择", "Clear selection"),
                    None,
                    Tone::Quiet,
                    cx,
                    |s, _, _| s.checked.clear(),
                ))
                .child(self.divider())
                .children(
                    self.checked
                        .iter()
                        .map(|t| text(t.name().to_owned(), 13., self.c.muted)),
                );
        }
        match &self.selected {
            Some(Target::Service(name)) => {
                if let Some(s) = self.data.services.iter().find(|s| s.name == *name) {
                    return self.service_detail(s, cx);
                }
            }
            Some(Target::Task(path)) => {
                if let Some(i) = self.data.tasks.iter().position(|t| t.path == *path) {
                    return self.task_detail(i, cx);
                }
            }
            _ => {}
        }
        self.empty(self.t("选择一项查看详情", "Select an item for details"))
    }
}
