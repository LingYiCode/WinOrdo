use super::*;
use gpui_kit::component::tooltip::Tooltip;
use windows::core::HRESULT;
use winordo::changes::Action;

fn shown(s: &str) -> &str {
    if s.trim().is_empty() { "—" } else { s }
}

fn startup_choice(button: gpui::Stateful<Div>, current: bool) -> impl IntoElement {
    button
        .when(!current, |el| el.focusable().tab_stop(true))
        .aria_toggled(current.into())
        .map(reveal_on_focus)
}

#[derive(IntoElement)]
struct DetailLabel {
    id: &'static str,
    full: gpui::SharedString,
    label: Div,
    service: bool,
}

impl DetailLabel {
    fn at_height(self, height: f32) -> gpui::Stateful<Div> {
        // Services have one command row. Allow their names to wrap sooner
        // than task paths, which also need room for the XML controls.
        let wrap_at = if self.service {
            480.
        } else {
            design::SHORT_BELOW
        };
        let single_line = height < wrap_at;
        let full = self.full;
        self.label
            .when(single_line, truncate_identifier)
            .id(self.id)
            .when(single_line, |label| {
                label
                    .role(gpui::Role::Label)
                    .aria_label(full.clone())
                    .tooltip(move |w, cx| Tooltip::new(full.clone()).build(w, cx))
            })
    }
}

impl RenderOnce for DetailLabel {
    fn render(self, w: &mut Window, _: &mut App) -> impl IntoElement {
        self.at_height(w.viewport_size().height.into())
    }
}

// A mixed selection offers a command when at least one item can use it.
// Plan::prepare still checks every target and reports skipped items at review.
fn service_commands(items: &[&Service]) -> Vec<Action> {
    [
        Action::Start,
        Action::Restart,
        Action::Pause,
        Action::Resume,
        Action::Stop,
    ]
    .into_iter()
    .filter(|command| {
        items.iter().any(|s| {
            let Some(startup) = s.startup else {
                return false;
            };
            let active = matches!(s.state, State::Running | State::Paused);
            match command {
                Action::Start => s.state == State::Stopped && startup != Startup::Disabled,
                Action::Restart => active && s.can_stop && startup != Startup::Disabled,
                Action::Pause => s.state == State::Running && s.can_pause,
                Action::Resume => s.state == State::Paused && s.can_pause,
                Action::Stop => active && s.can_stop,
                _ => false,
            }
        })
    })
    .collect()
}

// Six tracks fit either two or three equal buttons. For a mixed selection
// with all five commands, keep Start and Restart together on the first row.
fn service_slot(
    button: gpui::Stateful<Div>,
    count: usize,
    index: usize,
    stop: bool,
) -> gpui::Stateful<Div> {
    if count == 3 || (count == 5 && index >= 2) {
        // Leave room for “Resume” at the splitter's minimum width.
        button.col_span(2).gap(px(4.)).px(px(3.))
    } else {
        button
            .col_span(3)
            .when(count == 1 && stop, |b| b.col_start(4))
    }
}

fn task_commands(items: &[&Task]) -> Vec<Action> {
    [
        Action::RunTask,
        Action::StopTask,
        Action::Enable(true),
        Action::Enable(false),
        Action::DeleteTask,
    ]
    .into_iter()
    .filter(|command| {
        items.iter().any(|task| {
            let Some(enabled) = task.enabled else {
                return false;
            };
            task.xml.is_some()
                && match command {
                    Action::RunTask => enabled && task.state == State::Ready,
                    Action::StopTask => task.state == State::Running,
                    Action::Enable(next) => enabled != *next,
                    Action::DeleteTask => matches!(task.state, State::Ready | State::Disabled),
                    _ => false,
                }
        })
    })
    .collect()
}

// Keep execution on the left and scheduling on the right, including a
// mixed selection that offers both commands in either column.
#[derive(Default)]
struct TaskControls {
    execution: Vec<Action>,
    scheduling: Vec<Action>,
    can_delete: bool,
}

impl TaskControls {
    fn for_tasks(items: &[&Task]) -> Self {
        let mut controls = Self::default();
        for action in task_commands(items) {
            match action {
                Action::RunTask | Action::StopTask => controls.execution.push(action),
                Action::Enable(_) => controls.scheduling.push(action),
                Action::DeleteTask => controls.can_delete = true,
                _ => {}
            }
        }
        controls
    }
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

    fn actions(&self, commands: Vec<Action>, cx: &Cx) -> Option<Div> {
        let task = matches!(
            commands.first()?,
            Action::RunTask | Action::StopTask | Action::Enable(_)
        );
        let mut group = if task {
            stack().flex_1()
        } else {
            div().grid().grid_cols(6).w_full().flex_shrink_0()
        }
        .gap(px(design::BUTTON_GAP));
        let count = commands.len();
        for (index, op) in commands.into_iter().enumerate() {
            let stop = op == Action::Stop;
            let (label, ico, tone) = match op {
                Action::Start => (self.t("启动", "Start"), I::Play, Tone::Primary),
                Action::Restart => (self.t("重启", "Restart"), I::RotateCw, Tone::Neutral),
                Action::Pause => (self.t("暂停", "Pause"), I::Pause, Tone::Neutral),
                Action::Resume => (self.t("恢复", "Resume"), I::Play, Tone::Neutral),
                Action::Stop | Action::StopTask => {
                    (self.t("停止", "Stop"), I::Square, Tone::Danger)
                }
                Action::RunTask => (self.t("立即运行", "Run now"), I::Play, Tone::Primary),
                Action::Enable(true) => (self.t("启用", "Enable"), I::CircleCheck, Tone::Neutral),
                Action::Enable(false) => (self.t("禁用", "Disable"), I::Ban, Tone::Neutral),
                Action::DeleteTask | Action::Startup(_) | Action::WriteTask(_) => continue,
            };
            group = group.child(
                self.button(op.label(), label, Some(ico), tone, cx, move |s, _, _| {
                    s.propose(op.clone())
                })
                .focusable()
                .tab_stop(true)
                .px(px(8.))
                .when(!task, |button| service_slot(button, count, index, stop))
                .when(task && self.short, |el| el.h(px(28.)))
                .map(reveal_on_focus),
            );
        }
        Some(group)
    }

    fn task_actions(&self, items: &[&Task], cx: &Cx) -> (Option<Div>, bool) {
        let controls = TaskControls::for_tasks(items);
        let Some(scheduling) = self.actions(controls.scheduling, cx) else {
            return (None, controls.can_delete);
        };
        let execution = self.actions(controls.execution, cx).unwrap_or_else(|| {
            line().flex_1().justify_center().child(text(
                self.t("当前不可运行", "Not ready to run"),
                design::CAPTION,
                self.c.muted,
            ))
        });
        let actions = line()
            .w_full()
            .items_stretch()
            .flex_shrink_0()
            .gap(px(design::BUTTON_GAP))
            .child(execution)
            .child(scheduling);
        (Some(actions), controls.can_delete)
    }

    fn task_delete(&self, batch: bool, cx: &Cx) -> Div {
        let label = if batch {
            self.t("删除选中任务", "Delete selected tasks")
        } else {
            self.t("删除任务", "Delete task")
        };
        stack()
            .flex_shrink_0()
            .gap(px(10.))
            .child(self.divider())
            .child(
                self.button(
                    Action::DeleteTask.label(),
                    label,
                    Some(I::Delete),
                    Tone::Danger,
                    cx,
                    |s, _, _| s.propose(Action::DeleteTask),
                )
                .focusable()
                .tab_stop(true)
                .map(reveal_on_focus),
            )
    }

    fn startup_buttons(&self, current: Option<Startup>, cx: &Cx) -> Div {
        let mut group = stack()
            .flex_shrink_0()
            .gap(px(design::BUTTON_GAP))
            .child(strong(
                self.t("启动类型", "Startup type"),
                design::CONTROL_FONT_SIZE,
                self.c.text,
            ));
        // Two equal columns keep both languages stable when the split is dragged.
        for modes in [
            [Startup::Automatic, Startup::Delayed],
            [Startup::Manual, Startup::Disabled],
        ] {
            let mut row = line().w_full().gap(px(design::BUTTON_GAP));
            for mode in modes {
                let active = current == Some(mode);
                row = row.child(
                    self.button(
                        ("type", mode as usize),
                        if mode == Startup::Disabled && !active {
                            self.t("禁用", "Disable")
                        } else {
                            self.startup(Some(mode))
                        },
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
                    )
                    .flex_1()
                    .px(px(6.))
                    .when(active, |el| {
                        el.cursor_default()
                            .child(line().absolute().left(px(6.)).child(icon(
                                I::Check,
                                13.,
                                self.c.accent,
                            )))
                    })
                    .map(|button| startup_choice(button, active)),
                );
            }
            group = group.child(row);
        }
        group
    }

    fn item_heading(
        &self,
        state: State,
        title: &str,
        subtitle: &str,
        service: bool,
        cx: &Cx,
    ) -> Div {
        let c = self.c;
        let (label, color) = self.state(state);
        let copy = if service {
            self.t("复制服务名称", "Copy service name")
        } else {
            self.t("复制任务路径", "Copy task path")
        };
        let mut tools = line().gap(px(3.)).child(pill(label, color)).child(spacer());
        if service {
            tools = tools.child(
                self.button(
                    "browse-graph",
                    self.t("查看依赖", "Dependencies"),
                    Some(I::Waypoints),
                    Tone::Quiet,
                    cx,
                    |s, w, cx| s.show_graph(w, cx),
                )
                .focusable()
                .tab_stop(true)
                .px(px(5.))
                .map(reveal_on_focus),
            );
        }
        tools = tools.child(
            self.button(
                if service { "copy-service" } else { "copy-task" },
                "",
                Some(I::Copy),
                Tone::Quiet,
                cx,
                |s, _, cx| s.copy_selected(cx),
            )
            .aria_label(copy)
            .focusable()
            .tab_stop(true)
            .tooltip(move |w, cx| Tooltip::new(copy).build(w, cx))
            .map(reveal_on_focus),
        );
        let fit = |id, full: &str, label| DetailLabel {
            id,
            full: full.to_owned().into(),
            label,
            service,
        };
        stack()
            .flex_shrink_0()
            .gap(px(3.))
            .child(tools)
            .child(fit(
                "detail-title",
                title,
                c.matched_text(title.to_owned(), &self.query, 16., c.text)
                    .font_weight(gpui::FontWeight::SEMIBOLD),
            ))
            .when(!subtitle.is_empty() && title != subtitle, |heading| {
                heading.child(fit(
                    "detail-identifier",
                    subtitle,
                    c.matched_text(subtitle.to_owned(), &self.query, design::CAPTION, c.muted),
                ))
            })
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

    fn detail_panel(&self) -> Div {
        stack()
            .p(px(14.))
            .gap(px(10.))
            .when(self.short, |el| el.pt(px(8.)).gap(px(design::BUTTON_GAP)))
            .flex_shrink_0()
    }

    fn service_detail(&self, svc: &Service, cx: &Cx) -> Div {
        let c = self.c;
        let title = if svc.display.is_empty() {
            &svc.name
        } else {
            &svc.display
        };
        let mut panel = self
            .detail_panel()
            .child(self.item_heading(svc.state, title, &svc.name, true, cx));
        if let Some(startup) = svc.startup {
            panel = panel
                .children(self.actions(service_commands(&[svc]), cx))
                .child(self.divider())
                .child(self.startup_buttons(Some(startup), cx));
            if startup == Startup::Disabled && svc.state == State::Stopped {
                panel = panel.child(text(
                    self.t(
                        "请先更改启动类型，再启动此服务。",
                        "Change the startup type before starting this service.",
                    ),
                    design::CAPTION,
                    c.muted,
                ));
            }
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
                panel = panel.child(
                    self.button(
                        "locate-host",
                        self.t("在实时资源表中定位", "Locate in live usage"),
                        Some(I::ChartColumn),
                        Tone::Selected,
                        cx,
                        move |s, w, cx| s.locate_host(pid, &name, w, cx),
                    )
                    .focusable()
                    .tab_stop(true)
                    .map(reveal_on_focus),
                );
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
                panel = panel.child(
                    self.button(
                        "signature",
                        self.t("离线校验数字签名", "Verify signature offline"),
                        Some(I::ShieldCheck),
                        Tone::Neutral,
                        cx,
                        move |s, _, cx| s.signature_check(file.clone(), cx),
                    )
                    .focusable()
                    .tab_stop(true)
                    .map(reveal_on_focus),
                );
            }
        }
        panel
            .child(self.property(self.t("依赖服务", "Requires"), svc.dependencies.join(" · ")))
            .child(
                self.button(
                    "save-svc",
                    self.t("保存配置快照", "Save snapshot"),
                    Some(I::Archive),
                    Tone::Neutral,
                    cx,
                    |s, _, cx| s.save_selected(cx),
                )
                .focusable()
                .tab_stop(true)
                .map(reveal_on_focus),
            )
    }

    fn task_detail(&self, index: usize, cx: &Cx) -> Div {
        let c = self.c;
        let t = &self.data.tasks[index];
        let mut panel =
            self.detail_panel()
                .child(self.item_heading(t.state, t.name(), &t.path, false, cx));
        let can_delete = if let Some(e) = &t.config_error {
            panel = panel.child(text(e.clone(), 12., c.warn));
            false
        } else {
            let (actions, deletable) = self.task_actions(&[t], cx);
            panel = panel.children(actions).child(
                line()
                    .gap(px(design::BUTTON_GAP))
                    .child(
                        self.button(
                            "edit",
                            self.t("编辑 XML", "Edit XML"),
                            Some(I::Pencil),
                            Tone::Neutral,
                            cx,
                            move |s, w, cx| s.editor(Some(index), w, cx),
                        )
                        .focusable()
                        .tab_stop(true)
                        .flex_1()
                        .px(px(6.))
                        .when(self.short, |el| el.h(px(28.)))
                        .map(reveal_on_focus),
                    )
                    .child(
                        self.button(
                            "export",
                            self.t("导出 XML", "Export XML"),
                            Some(I::Download),
                            Tone::Neutral,
                            cx,
                            move |s, _, cx| s.export_xml(index, cx),
                        )
                        .focusable()
                        .tab_stop(true)
                        .flex_1()
                        .px(px(6.))
                        .when(self.short, |el| el.h(px(28.)))
                        .map(reveal_on_focus),
                    ),
            );
            deletable
        };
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
            .child(
                self.button(
                    "save-task",
                    self.t("保存配置快照", "Save snapshot"),
                    Some(I::Archive),
                    Tone::Neutral,
                    cx,
                    |s, _, cx| s.save_selected(cx),
                )
                .focusable()
                .tab_stop(true)
                .map(reveal_on_focus),
            )
            .when(can_delete, |el| el.child(self.task_delete(false, cx)))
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
            let names: BTreeSet<_> = self.checked.iter().map(Target::name).collect();
            let (actions, can_delete) = if service {
                let selected = self
                    .data
                    .services
                    .iter()
                    .filter(|s| names.contains(s.name.as_str()))
                    .collect::<Vec<_>>();
                (self.actions(service_commands(&selected), cx), false)
            } else {
                let selected = self
                    .data
                    .tasks
                    .iter()
                    .filter(|t| names.contains(t.path.as_str()))
                    .collect::<Vec<_>>();
                self.task_actions(&selected, cx)
            };
            let mut panel = stack()
                .p(px(14.))
                .gap(px(10.))
                .flex_shrink_0()
                .child(
                    line()
                        .flex_wrap()
                        .gap_1()
                        .child(strong(
                            format!("{}  {}", self.t("已选择", "Selected"), self.checked.len()),
                            design::BODY,
                            self.c.text,
                        ))
                        .child(spacer())
                        .child(
                            self.button(
                                "clear-batch",
                                self.t("清空选择", "Clear selection"),
                                Some(I::Close),
                                Tone::Quiet,
                                cx,
                                |s, w, cx| {
                                    s.checked.clear();
                                    s.focus.focus(w, cx);
                                },
                            )
                            .focusable()
                            .tab_stop(true)
                            .px(px(5.))
                            .map(reveal_on_focus),
                        ),
                )
                .child(self.divider())
                .children(actions);
            if service {
                panel = panel.child(self.startup_buttons(None, cx));
            }
            return panel
                .child(
                    self.button(
                        "save-batch",
                        self.t("保存选中项快照", "Save snapshots"),
                        Some(I::Archive),
                        Tone::Neutral,
                        cx,
                        |s, _, cx| s.save_selected(cx),
                    )
                    .focusable()
                    .tab_stop(true)
                    .map(reveal_on_focus),
                )
                .when(can_delete, |el| el.child(self.task_delete(true, cx)))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_service_headings_keep_both_ends_and_expose_the_full_name() {
        use gpui::{Element, TextOverflow, accesskit::Node};
        let full = "Background Intelligent Transfer Service";
        let label = |height, service| {
            DetailLabel {
                id: "detail-title",
                full: full.into(),
                label: div().child(full),
                service,
            }
            .at_height(height)
        };
        for height in [370., 396., 428.] {
            let mut title = label(height, true);
            assert!(matches!(
                title.text_style().text_overflow,
                Some(TextOverflow::TruncateMiddle(_))
            ));
            let mut node = Node::new(title.a11y_role().unwrap());
            title.write_a11y_info(&mut node);
            assert_eq!(node.label(), Some(full));
        }
        assert!(label(590., true).text_style().text_overflow.is_none());
        assert!(label(590., false).text_style().text_overflow.is_some());
    }

    #[test]
    fn startup_choices_keep_the_current_mode_out_of_keyboard_navigation() {
        use gpui::{AccessibleAction, Element, Role, accesskit::Node};
        for current in [true, false] {
            let button =
                startup_choice(line().id("mode").role(Role::Button), current).into_element();
            let mut node = Node::new(button.a11y_role().unwrap());
            button.write_a11y_info(&mut node);
            assert_eq!(node.toggled(), Some(current.into()));
            assert_eq!(node.supports_action(AccessibleAction::Focus), !current);
        }
    }

    #[test]
    fn service_controls_keep_stop_on_the_right_and_fill_mixed_rows_in_order() {
        use gpui::GridPlacement::{Line, Span};
        let columns = |count, index, stop| {
            let mut button = service_slot(line().id("service"), count, index, stop);
            button.style().grid_location_mut().column.clone()
        };
        assert_eq!(columns(1, 0, false), Span(3)..Span(3));
        assert_eq!(columns(1, 0, true), Line(4)..Span(3));
        for widths in [&[3, 3][..], &[2, 2, 2], &[3, 3, 3, 3], &[3, 3, 2, 2, 2]] {
            let count = widths.len();
            for (index, &width) in widths.iter().enumerate() {
                assert_eq!(
                    columns(count, index, index + 1 == count),
                    Span(width)..Span(width)
                );
            }
        }
    }

    #[test]
    fn disabled_services_may_stop_but_cannot_start_or_restart() {
        let mut service = Service {
            state: State::Stopped,
            startup: Some(Startup::Disabled),
            can_stop: true,
            ..Default::default()
        };
        assert!(service_commands(&[&service]).is_empty());
        service.state = State::Running;
        assert_eq!(service_commands(&[&service]), [Action::Stop]);
        service.startup = None;
        assert!(service_commands(&[&service]).is_empty());
    }

    #[test]
    fn mixed_services_offer_each_applicable_command_once() {
        let running = Service {
            startup: Some(Startup::Manual),
            state: State::Running,
            can_pause: true,
            ..Default::default()
        };
        let paused = Service {
            state: State::Paused,
            can_stop: true,
            ..running.clone()
        };
        assert_eq!(service_commands(&[&running]), [Action::Pause]);
        assert_eq!(
            service_commands(&[&running, &paused]),
            [Action::Restart, Action::Pause, Action::Resume, Action::Stop]
        );
    }

    #[test]
    fn task_columns_never_mix_deletion_with_control_or_scheduling() {
        let ready = Task {
            enabled: Some(true),
            state: State::Ready,
            xml: Some("<Task/>".into()),
            ..Task::default()
        };
        let running = Task {
            state: State::Running,
            ..ready.clone()
        };
        let disabled = Task {
            enabled: Some(false),
            state: State::Disabled,
            ..ready.clone()
        };
        let blocked = Task {
            xml: None,
            ..ready.clone()
        };

        let single = TaskControls::for_tasks(&[&disabled]);
        assert!(single.execution.is_empty());
        assert_eq!(single.scheduling, [Action::Enable(true)]);
        assert!(single.can_delete);
        let mixed = TaskControls::for_tasks(&[&ready, &running, &disabled]);
        assert_eq!(mixed.execution, [Action::RunTask, Action::StopTask]);
        assert_eq!(
            mixed.scheduling,
            [Action::Enable(true), Action::Enable(false)]
        );
        assert!(mixed.can_delete);
        let restricted = TaskControls::for_tasks(&[&running, &blocked]);
        assert_eq!(restricted.execution, [Action::StopTask]);
        assert_eq!(restricted.scheduling, [Action::Enable(false)]);
        assert!(!restricted.can_delete);
    }

    #[test]
    fn only_ready_enabled_tasks_offer_run_and_running_tasks_cannot_be_deleted() {
        let task = Task {
            enabled: Some(true),
            state: State::Running,
            xml: Some("<Task/>".into()),
            ..Default::default()
        };
        assert_eq!(
            task_commands(&[&task]),
            [Action::StopTask, Action::Enable(false)]
        );
        let ready = Task {
            state: State::Ready,
            ..task.clone()
        };
        assert_eq!(
            task_commands(&[&ready]),
            [Action::RunTask, Action::Enable(false), Action::DeleteTask]
        );
        let disabled = Task {
            enabled: Some(false),
            state: State::Disabled,
            ..task
        };
        assert_eq!(
            task_commands(&[&disabled]),
            [Action::Enable(true), Action::DeleteTask]
        );
    }
}
