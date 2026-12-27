use super::*;
use anyhow::{bail, ensure};
use gpui::{PathPromptOptions, WeakFocusHandle};
use gpui_kit::component::input::{Textarea, TextareaState};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use winordo::{
    changes::{Action, Bundle, ChangeBatch, Config, Plan, Snapshot},
    task_xml::{self, Template},
};

pub(super) enum Dialog {
    Info(String, String),
    DataLimitations(String),
    ReleaseNotes,
    CheckingCpu {
        seconds: u8,
        _task: gpui::Task<()>,
    },
    CpuRanking(Box<native::resources::CpuRanking>),
    Event(Box<lists::EventDetails>),
    Edit(Box<Editor>),
    Review {
        plans: Vec<Plan>,
        skipped: Vec<String>,
        editor: Option<Box<Editor>>,
    },
    Import(Vec<Snapshot>),
    Working,
    Applying {
        done: usize,
        total: usize,
        current: String,
        cancel: Arc<AtomicBool>,
    },
}

impl Dialog {
    fn reading_id(&self) -> Option<&'static str> {
        match self {
            Self::Info(..) => Some("info-scroll"),
            Self::DataLimitations(_) => Some("data-limitations-scroll"),
            Self::ReleaseNotes => Some("release-notes-scroll"),
            Self::Event(..) => Some("event-scroll"),
            Self::CpuRanking(_) => Some("ranking-scroll"),
            Self::Review { .. } => Some("review-scroll"),
            Self::Import(_) => Some("import-scroll"),
            Self::Edit(_) | Self::CheckingCpu { .. } | Self::Working | Self::Applying { .. } => {
                None
            }
        }
    }
}

// Keep the action in the confirmation explicit, including when restoring
// a snapshot involves deleting a task or disabling a service.
fn review_action(action: &Action, restoring: bool) -> (&'static str, bool) {
    let disruptive = matches!(
        action,
        Action::DeleteTask
            | Action::Startup(Startup::Disabled)
            | Action::Enable(false)
            | Action::Stop
            | Action::StopTask
            | Action::Pause
            | Action::Restart
    );
    let verb = match action {
        Action::Startup(Startup::Disabled) => "disable_service",
        _ if restoring && !disruptive => "restore",
        _ => action.label(),
    };
    (verb, disruptive)
}

fn review_command<'a>(actions: impl Iterator<Item = (&'a Action, bool)>) -> (&'static str, bool) {
    actions
        .map(|(action, restoring)| review_action(action, restoring))
        .reduce(|(first, risky), (next, more_risk)| {
            (
                if first == next { first } else { "apply" },
                risky || more_risk,
            )
        })
        .unwrap_or(("apply", false))
}

pub(super) struct Editor {
    return_focus: Option<WeakFocusHandle>,
    name: Entity<InputState>,
    program: Entity<InputState>,
    args: Entity<InputState>,
    when: Entity<InputState>,
    xml: Entity<TextareaState>,
    existing: Option<Snapshot>,
    raw: bool,
    template: Template,
    error: String,
}

impl Editor {
    fn new(
        name: String,
        xml: Option<String>,
        existing: Option<Snapshot>,
        return_focus: Option<WeakFocusHandle>,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        let mut input = |value: String, placeholder: &'static str| {
            cx.new(|cx| {
                InputState::new(w, cx)
                    .default_value(value)
                    .placeholder(placeholder)
            })
        };
        let name = input(name, r"\MyTask");
        let program = input(String::new(), r"C:\Windows\System32\notepad.exe");
        let args = input(String::new(), "");
        let date = (Local::now() + chrono::Duration::hours(1))
            .format("%Y-%m-%d %H:%M")
            .to_string();
        let when = input(date, "YYYY-MM-DD HH:MM");
        let raw = xml.is_some();
        let xml = cx.new(|cx| {
            TextareaState::new(w, cx)
                .rows(12)
                .default_value(xml.unwrap_or_default())
        });
        Self {
            return_focus,
            name,
            program,
            args,
            when,
            xml,
            existing,
            raw,
            template: Template::Daily,
            error: String::new(),
        }
    }
    fn plan(&self, data: &Inventory, cx: &App) -> Result<Plan> {
        let name = self.name.read(cx).value();
        let mut path = name.trim().to_owned();
        ensure!(!path.is_empty(), "Missing task name");
        if !path.starts_with('\\') {
            path.insert(0, '\\');
        }
        task_xml::validate_name(&path)?;
        let target = Target::Task(path);
        let before = Snapshot::from_inventory(data, &target)?;
        if let Some(original) = &self.existing {
            ensure!(original == &before, "Task changed. Open the editor again.");
        } else {
            ensure!(
                before.config == Config::Absent,
                "Name already in use. Edit the existing task instead."
            );
        }
        let xml = if self.raw {
            self.xml.read(cx).value().to_string()
        } else {
            task_xml::definition(
                self.template,
                &self.program.read(cx).value(),
                &self.args.read(cx).value(),
                &self.when.read(cx).value(),
            )?
        };
        Plan::prepare(data, &target, Action::WriteTask(xml))
    }
}

impl Shell {
    pub(super) fn editor(&mut self, index: Option<usize>, w: &mut Window, cx: &mut Cx) {
        let source = index.and_then(|i| self.data.tasks.get(i));
        let saved = source.and_then(|t| Snapshot::task(t).ok());
        let name = source.map(|t| t.path.clone()).unwrap_or_default();
        let xml = source.and_then(|t| t.xml.clone());
        let return_focus = w.focused(cx).map(|h| h.downgrade());
        let editor = Editor::new(name, xml, saved, return_focus, w, cx);
        if index.is_none() {
            editor.name.update(cx, |input, cx| input.focus(w, cx));
        }
        self.dialog = Some(Dialog::Edit(Box::new(editor)));
    }

    fn review_editor(&mut self, cx: &mut Cx) {
        let Some(Dialog::Edit(mut editor)) = self.dialog.take() else {
            return;
        };
        match editor.plan(&self.data, cx) {
            Err(e) => {
                editor.error = self.diagnostic(&e);
                self.dialog = Some(Dialog::Edit(editor));
            }
            Ok(plan) => {
                let Action::WriteTask(xml) = plan.action() else {
                    unreachable!()
                };
                let xml = xml.clone();
                self.dialog = Some(Dialog::Working);
                self.busy = true;
                self.job(
                    cx,
                    move || native::tasks::validate(&xml),
                    move |s, result, _| {
                        s.busy = false;
                        match result {
                            Ok(()) => {
                                s.dialog = Some(Dialog::Review {
                                    plans: vec![plan],
                                    skipped: vec![],
                                    editor: Some(editor),
                                })
                            }
                            Err(e) => {
                                editor.error = s.diagnostic(&e);
                                s.dialog = Some(Dialog::Edit(editor));
                            }
                        }
                    },
                );
            }
        }
    }

    pub(super) fn selected_targets(&self) -> Vec<Target> {
        if !self.checked.is_empty() {
            self.checked.iter().cloned().collect()
        } else {
            self.selected.iter().cloned().collect()
        }
    }

    pub(super) fn propose(&mut self, action: Action) {
        let items = self
            .selected_targets()
            .into_iter()
            .map(|target| {
                let result = Plan::prepare(&self.data, &target, action.clone());
                (target, result)
            })
            .collect();
        self.review(items);
    }

    pub(super) fn review(&mut self, items: Vec<(Target, Result<Plan>)>) {
        let mut skipped = vec![];
        let mut plans = vec![];
        for (target, result) in items {
            match result {
                Ok(p) => plans.push(p),
                Err(e) => skipped.push(format!("{} · {}", target.name(), self.diagnostic(&e))),
            }
        }
        self.dialog = Some(if plans.is_empty() {
            Dialog::Info(
                self.t("没有可执行的操作", "Nothing to apply").into(),
                skipped.join("\n"),
            )
        } else {
            Dialog::Review {
                plans,
                skipped,
                editor: None,
            }
        });
    }

    fn execute(&mut self, cx: &mut Cx) {
        if self.busy || self.loading {
            return;
        }
        let Some(Dialog::Review { plans, skipped, .. }) = self.dialog.take() else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let total = plans.len();
        self.dialog = Some(Dialog::Applying {
            done: 0,
            total,
            current: String::new(),
            cancel: cancel.clone(),
        });
        self.busy = true;
        let dir = self.dir.clone();
        let confirmed: Vec<_> = plans
            .into_iter()
            .map(|p| (p.before().target.name().to_owned(), p.confirm()))
            .collect();
        let (progress, mut receiver) = tokio::sync::mpsc::unbounded_channel::<(usize, String)>();
        cx.spawn(async move |weak, cx| {
            while let Some((completed, name)) = receiver.recv().await {
                if weak
                    .update(cx, |s, cx| {
                        if let Some(Dialog::Applying { done, current, .. }) = &mut s.dialog {
                            *done = completed;
                            *current = name;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        self.job(
            cx,
            move || {
                let mut store = Store::open(&dir)?;
                let mut batch = ChangeBatch::new(&mut store);
                let mut backend = native::Windows;
                let mut success = 0;
                let mut errors = vec![];
                for (index, (name, operation)) in confirmed.into_iter().enumerate() {
                    if cancel.load(Ordering::Acquire) {
                        break;
                    }
                    let _ = progress.send((index, name.clone()));
                    match operation.execute_in(&mut backend, &mut batch) {
                        Ok(()) => success += 1,
                        Err(e) => errors.push((name, e)),
                    }
                }
                Ok((success, errors))
            },
            move |s, result, cx| {
                s.busy = false;
                s.dialog = None;
                match result {
                    Err(error) => {
                        s.dialog = Some(Dialog::Info(
                            s.t(
                                "备份库无法打开，未执行操作",
                                "Backup unavailable. No changes applied.",
                            )
                            .into(),
                            format!("{error:#}"),
                        ));
                    }
                    Ok((success, errors)) => {
                        let failed = errors.len();
                        let skipped = skipped.len() + total - success - failed;
                        let summary = if s.en() {
                            format!("{success} applied · {failed} failed · {skipped} skipped")
                        } else {
                            format!("成功 {success} 项  ·  失败 {failed} 项  ·  跳过 {skipped} 项")
                        };
                        if errors.is_empty() {
                            s.acknowledge(summary, cx);
                        } else {
                            let help = s.t(
                                "请核实当前状态和权限。可在配置快照中查看修改前的记录。",
                                "Check state and permissions. Find backups under Snapshots.",
                            );
                            s.dialog = Some(Dialog::Info(
                                summary,
                                format!(
                                    "{help}\n\n{}",
                                    errors
                                        .iter()
                                        .map(|(name, e)| format!("{name} · {}", s.diagnostic(e)))
                                        .collect::<Vec<_>>()
                                        .join("\n")
                                ),
                            ));
                        }
                    }
                }
                s.checked.clear();
                s.history_checked.clear();
                s.history.previous.clear();
                s.refresh(cx);
            },
        );
    }

    pub(super) fn cancel_dialog(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.busy {
            return;
        }
        match self.dialog.take() {
            Some(Dialog::Review {
                editor: Some(editor),
                ..
            }) => self.dialog = Some(Dialog::Edit(editor)),
            Some(Dialog::DataLimitations(_))
                if !self.data.warnings.is_empty()
                    && self.warnings_focus.is_rendered(w)
                    && self.focus.contains(&self.warnings_focus, w) =>
            {
                self.warnings_focus.focus(w, cx)
            }
            Some(Dialog::ReleaseNotes) => self
                .preferences
                .notes_focus
                .get()
                .filter(|focus| focus.is_rendered(w) && self.focus.contains(focus, w))
                .unwrap_or(&self.focus)
                .focus(w, cx),
            Some(Dialog::Edit(editor)) => {
                let opener = editor
                    .return_focus
                    .as_ref()
                    .and_then(WeakFocusHandle::upgrade)
                    .filter(|h| {
                        h.is_rendered(w)
                            && self.focus.contains(h, w)
                            && !self.dialog_focus.contains(h, w)
                    });
                opener.as_ref().unwrap_or(&self.focus).focus(w, cx);
            }
            _ => self.focus.focus(w, cx),
        }
    }

    fn editor_body(&self, form: &Editor, cx: &Cx) -> Div {
        let c = self.c;
        let mut body = stack()
            .gap(px(10.))
            .flex_shrink_0()
            .child(text(
                self.t(
                    "任务路径 · 使用已存在的文件夹",
                    "Task path · existing folders only",
                ),
                13.,
                c.muted,
            ))
            .child(Input::new(&form.name).disabled(form.existing.is_some()));
        if form.raw {
            body = body
                .child(text(
                    self.t(
                        "任务 XML · 请核对触发器、运行账户和全部操作",
                        "Task XML · check triggers, account and all actions",
                    ),
                    13.,
                    c.muted,
                ))
                .child(Textarea::new(&form.xml).h(px(245.)));
        } else {
            let templates = self.segments(
                "schedule-pattern",
                [
                    self.t("一次", "Once"),
                    self.t("每天", "Daily"),
                    self.t("每周", "Weekly"),
                    self.t("登录时", "At logon"),
                ],
                form.template as usize,
                cx,
                |s, i, _, _| {
                    if let Some(Dialog::Edit(ref mut editor)) = s.dialog {
                        editor.template = [
                            Template::Once,
                            Template::Daily,
                            Template::Weekly,
                            Template::Logon,
                        ][i];
                    }
                },
            );
            body = body.child(templates);
            if form.template != Template::Logon {
                body = body
                    .child(text(
                        self.t(
                            "起始时间 · 本地时间，年-月-日 时:分",
                            "Local start · YYYY-MM-DD HH:MM",
                        ),
                        13.,
                        c.muted,
                    ))
                    .child(Input::new(&form.when));
            }
            body = body
                .child(text(self.t("执行程序", "Executable"), 13., c.muted))
                .child(
                    line()
                        .gap_2()
                        .child(div().flex_1().child(Input::new(&form.program)))
                        .child(self.button(
                            "browse",
                            self.t("浏览", "Browse"),
                            Some(I::FolderOpen),
                            Tone::Neutral,
                            cx,
                            |s, w, cx| s.pick_program(w, cx),
                        )),
                )
                .child(text(
                    self.t("参数（可选）", "Arguments (optional)"),
                    13.,
                    c.muted,
                ))
                .child(Input::new(&form.args))
                .child(text(
                    self.t(
                        "以当前交互用户的普通权限运行。到达触发时间时需已登录。",
                        "Runs with normal privileges in the current signed-in user’s session.",
                    ),
                    12.,
                    c.muted,
                ));
        }
        if !form.error.is_empty() {
            body = body.child(text(form.error.clone(), 13., c.bad));
        }
        body
    }

    pub(super) fn action_name(&self, key: &str) -> &'static str {
        match key {
            "start" => self.t("启动服务", "Start service"),
            "stop" => self.t("停止服务", "Stop service"),
            "restart" => self.t("重启服务", "Restart service"),
            "resume" => self.t("恢复服务", "Resume service"),
            "pause" => self.t("暂停服务", "Pause service"),
            "startup" => self.t("更改启动类型", "Change startup"),
            "run_task" => self.t("立即运行任务", "Run task"),
            "stop_task" => self.t("停止任务", "Stop task"),
            "register" => self.t("注册任务", "Register task"),
            "delete" => self.t("删除任务", "Delete task"),
            "enable" => self.t("启用任务", "Enable task"),
            "disable" => self.t("禁用任务", "Disable task"),
            "disable_service" => self.t("禁用服务", "Disable service"),
            "restore" => self.t("从快照恢复", "Restore snapshot"),
            "apply" => self.t("应用更改", "Apply changes"),
            "manual" => self.t("手动快照", "Manual snapshot"),
            "import" => self.t("导入快照", "Imported snapshot"),
            _ => self.t("未知", "Unknown"),
        }
    }

    fn task_summary(&self, xml: &str) -> Div {
        let mut task = Task::default();
        let mut summary = stack().gap_1().flex_shrink_0();
        if task_xml::populate(&mut task, xml).is_err() {
            return summary.child(text(
                self.t("内容无法解析", "Unknown definition"),
                13.,
                self.c.warn,
            ));
        }
        if !task.principal.is_empty() {
            summary = summary.child(self.property(self.t("运行身份", "Run as"), task.principal));
        }
        for t in task.triggers {
            let mode = if t.enabled {
                self.t("触发器", "Trigger")
            } else {
                self.t("已禁用触发器", "Disabled trigger")
            };
            let values = [t.kind, t.start, t.repeat, t.schedule];
            let parts = values
                .iter()
                .filter(|s| !s.is_empty())
                .map(String::as_str)
                .collect::<Vec<_>>();
            summary = summary.child(self.property(mode, parts.join(" · ")));
        }
        for a in task.actions {
            summary = summary.child(self.property(
                self.t("执行操作", "Action"),
                format!("{}   {}  {}", a.kind, a.path, a.args),
            ));
            if !a.directory.is_empty() {
                summary = summary
                    .child(self.property(self.t("起始目录", "Working directory"), a.directory));
            }
        }
        summary
    }

    fn event_body(&self, event: &lists::EventDetails) -> Div {
        let c = self.c;
        let (kind, color) = event.kind;
        let summary = stack()
            .gap(px(4.))
            .child(
                line()
                    .items_start()
                    .gap_3()
                    .child(
                        strong(event.title.clone(), 16., c.text)
                            .id("event-target")
                            .role(gpui::Role::Heading)
                            .aria_level(1)
                            .aria_label(event.title.clone())
                            .flex_1(),
                    )
                    .child(pill(kind, color)),
            )
            .when_some(event.identifier.clone(), |column, name| {
                column.child(text(name, 13., c.muted))
            })
            .child(
                line()
                    .flex_wrap()
                    .gap_3()
                    .font_features(design::tabular())
                    .child(text(event.time.clone(), 13., c.text))
                    .when_some(event.ids.clone(), |row, ids| {
                        row.child(text(ids, 13., c.muted))
                    }),
            );
        let evidence = stack()
            .gap(px(4.))
            .px_3()
            .py_2()
            .rounded_md()
            .bg(c.bg)
            .child(
                line()
                    .items_start()
                    .gap_2()
                    .child(strong(self.t("来源", "Source"), 13., c.muted).flex_shrink_0())
                    .child(text(event.channel, 13., c.text).flex_1()),
            )
            .when_some(event.result.clone(), |column, result| {
                column.child(strong(result, 13., c.text))
            })
            .when(!event.fields.is_empty(), |column| {
                column.child(text(event.fields.clone(), 14., c.text))
            })
            .when_some(event.instance.clone(), |column, id| {
                column.child(
                    line()
                        .items_start()
                        .gap_2()
                        .child(
                            text(self.t("执行实例", "Run instance"), 13., c.muted).flex_shrink_0(),
                        )
                        .child(text(id, 13., c.text).flex_1()),
                )
            });
        let mut body = stack().gap_3().child(summary).child(evidence);
        if let Some(steps) = &event.steps {
            let label = self.t("同一任务实例的事件", "Events from this task instance");
            body = body.child(
                stack()
                    .gap_1()
                    .child(strong(label, 14., c.text))
                    .child(text(steps.clone(), 13., c.text).font_features(design::tabular())),
            );
        }
        if let Some((_, command)) = &event.current
            && !command.is_empty()
        {
            let note = self.t(
                "事发时的配置可能不同",
                "Configuration may have changed since this event.",
            );
            let heading = line()
                .flex_wrap()
                .gap_2()
                .child(strong(self.t("当前命令", "Current command"), 14., c.text))
                .child(text(note, 13., c.muted));
            body = body.child(stack().gap_1().child(heading).child(text(
                command.clone(),
                13.,
                c.text,
            )));
        }
        let caution = self.t(
            "窗口来源未知。仅凭时间相近，无法确认此事件弹出了窗口或触发了其他服务。",
            "Window origin unknown. Timing alone cannot prove a pop-up or a service trigger.",
        );
        body.child(
            line()
                .items_start()
                .gap_2()
                .pt_2()
                .border_t_1()
                .border_color(c.line)
                .child(icon(I::Info, 15., c.muted).mt(px(2.)))
                .child(text(caution, 13., c.muted).flex_1()),
        )
    }

    fn review_body(&self, plans: &[Plan], skipped: &[String]) -> Div {
        let c = self.c;
        let control = plans.iter().any(|p| p.action().is_control());
        let lead = if control {
            self.t("操作会立即影响运行状态。快照只能恢复配置，无法撤销程序已经执行的工作。","Changes take effect immediately. Snapshots cannot undo work performed by programs.")
        } else {
            self.t(
                "将先核对并备份每项配置，再逐项执行。批量操作可能部分成功。",
                "Each configuration will be checked and backed up before applying it. A batch may partially succeed.",
            )
        };
        let mut body = stack()
            .gap_3()
            .flex_shrink_0()
            .child(text(lead, 13., c.muted));
        for p in plans {
            let old = &p.before().config;
            let target = &p.before().target;
            let caption = if p.restoring() {
                self.t("从快照恢复", "Restore snapshot")
            } else {
                self.action_name(p.action().label())
            };
            let mut block = stack()
                .bg(c.bg)
                .p_3()
                .gap_2()
                .rounded_md()
                .flex_shrink_0()
                .child(strong(
                    format!("{caption}  ·  {}", target.name()),
                    14.,
                    c.text,
                ));
            match old {
                Config::Service {
                    command, account, ..
                } => {
                    block = block
                        .child(self.property(self.t("启动命令", "Command"), command))
                        .child(self.property(self.t("登录账户", "Account"), account));
                }
                Config::Task { xml, .. } if !matches!(p.action(), Action::WriteTask(_)) => {
                    block = block.child(self.task_summary(xml));
                }
                _ => {}
            }
            let detail = match p.action() {
                Action::Startup(to) => {
                    let from = match old {
                        Config::Service{startup,..} => Some(*startup),
                        _ => None,
                    };
                    format!("{}   →   {}",self.startup(from),self.startup(Some(*to)))
                }
                Action::Enable(true) => self.t(
                    "已禁用 → 已启用，触发条件满足时可能运行",
                    "Disabled → enabled. Triggers may run the action.",
                ).into(),
                Action::Enable(false) => self.t(
                    "已启用 → 已禁用，后续计划可能被跳过",
                    "Enabled → disabled. Future runs may be skipped.",
                ).into(),
                Action::DeleteTask => self.t(
                    "将移除任务定义。删除后，任务历史和自定义权限可能无法恢复。",
                    "Removes the definition. Task history and custom permissions may not be recoverable.",
                ).into(),
                Action::WriteTask(xml) => {
                    let note = if *old == Config::Absent {
                        self.t("新建任务","Create task")
                    } else {
                        self.t("替换现有任务定义","Replace task definition")
                    };
                    block = block.child(text(note,13.,c.warn));
                    block = block.child(self.task_summary(xml));
                    if let Config::Task{xml:old_xml,..} = old {
                        block = block.child(self.xml_diff(old_xml,xml));
                    }
                    let title = self.t("即将注册的完整 XML","Full definition to register");
                    format!("{title}\n{xml}")
                }
                Action::RunTask => {
                    self.t(
                        "将立即请求调度器执行。提交成功不代表程序已执行成功。",
                        "Requests an immediate run. Check the final result separately.",
                    ).into()
                }
                _ => format!("{}  {}  →  {}",
                    self.t("当前状态","Current state"),
                    self.state(p.state()).0,
                    self.action_name(p.action().label())),
            };
            block = block.child(text(detail, 13., c.text));
            if matches!(
                p.action(),
                Action::Stop | Action::Restart | Action::Pause | Action::Startup(Startup::Disabled)
            ) {
                let affected = self.index.graph.impact(target.name());
                let impact = if affected.is_empty() {
                    self.t("未发现依赖此项的可见服务", "No visible dependents")
                        .into()
                } else {
                    affected.join(" · ")
                };
                let heading = self.t("潜在影响", "Potential impact");
                let note = self.t(
                    "仅列出可读配置推导的依赖，不会自动停止关联服务。",
                    "Based on readable configurations. Dependents will not be stopped automatically.",
                );
                block = block
                    .child(text(format!("{heading}  {impact}"), 13., c.warn))
                    .child(text(note, 12., c.muted));
            }
            body = body.child(block);
        }
        if !skipped.is_empty() {
            body = body.child(text(
                format!(
                    "{}\n{}",
                    self.t("将跳过以下项目", "Will skip"),
                    skipped.join("\n")
                ),
                13.,
                c.warn,
            ));
        }
        body
    }

    /// Wait until editor inputs have joined the focus tree. Keep their focus
    /// if set by the caller. Never let Tab reach a command behind the modal.
    pub(super) fn sync_dialog_focus(&self, visible: bool, w: &mut Window, cx: &Cx) {
        if visible == self.dialog_focus.contains_focused(w, cx) {
            return;
        }
        let modal = self.dialog_focus.clone();
        let owner = self.focus.clone();
        w.on_next_frame(move |w, cx| {
            if modal.is_rendered(w) {
                if !modal.contains_focused(w, cx) {
                    modal.focus(w, cx);
                }
            } else if modal.is_focused(w) || w.focused(cx).is_none_or(|h| !h.is_rendered(w)) {
                owner.focus(w, cx);
            }
        });
    }

    pub(super) fn with_dialog(&self, layer: Div, window: &mut Window, cx: &mut Cx) -> Div {
        // The focus trap or a footer button owns focus, not the scroll area.
        // Keyed state expires when the document closes or returns to an editor.
        let scroll = self.dialog.as_ref().and_then(Dialog::reading_id).map(|id| {
            window
                .use_keyed_state(id, cx, |_, _| gpui::ScrollHandle::new())
                .read(cx)
                .clone()
        });
        layer
            .child(self.overlay(scroll.as_ref(), cx))
            .when_some(scroll, |layer, scroll| {
                layer.capture_key_down(cx.listener(move |_, e: &gpui::KeyDownEvent, w, cx| {
                    let key = &e.keystroke;
                    if !key.modifiers.modified() && scroll_dialog_body(&scroll, &key.key) {
                        w.prevent_default();
                        cx.stop_propagation();
                        cx.notify();
                    }
                }))
            })
    }

    fn overlay(&self, scroll: Option<&gpui::ScrollHandle>, cx: &Cx) -> Div {
        let c = self.c;
        let mut buttons = line().justify_end().gap_2().flex_shrink_0();
        let dialog = self.dialog.as_ref().unwrap();
        let (title, content) = match dialog {
            Dialog::Applying {
                done,
                total,
                current,
                cancel,
            } => {
                let stopping = cancel.load(Ordering::Acquire);
                if *done + 1 < *total && !stopping {
                    let flag = cancel.clone();
                    buttons = buttons.child(self.button(
                        "stop-batch",
                        self.t("完成当前项后停止", "Stop after this item"),
                        Some(I::Square),
                        Tone::Neutral,
                        cx,
                        move |_, _, _| flag.store(true, Ordering::Release),
                    ).focusable().tab_stop(true));
                }
                let title = if stopping {
                    self.t("正在完成当前操作", "Finishing the current operation")
                } else {
                    self.t("正在逐项执行", "Applying changes")
                };
                (
                    format!("{title}  ·  {} / {total}", done + 1),
                    stack()
                        .gap_3()
                        .child(text(current.clone(), 14., c.text))
                        .child(
                            gpui_kit::component::progress::Progress::new("batch-progress")
                                .h(px(5.))
                                .color(c.primary)
                                .accessibility_label(title)
                                .value(*done as f32 * 100. / (*total).max(1) as f32),
                        ),
                )
            }
            Dialog::CheckingCpu { seconds, .. } => (
                self.t("谁在占用 CPU", "CPU leaders").into(),
                line()
                    .gap_3()
                    .py_2()
                    .child(
                        strong(format!("{seconds} s"), 17., c.accent)
                            .font_features(design::tabular())
                            .text_center()
                            .w(px(56.))
                            .py_2()
                            .rounded_md()
                            .bg(c.tint),
                    )
                    .child(text(
                        self.t(
                            "正在对比全机进程的 CPU 用量。排行只在此窗口显示，按 Esc 可取消。",
                            "Comparing CPU use across processes. Results stay in this window. Press Esc to cancel.",
                        ),
                        14.,
                        c.muted,
                    )),
            ),
            Dialog::CpuRanking(report) => {
                buttons = buttons.child(self.button(
                    "repeat-cpu",
                    self.t("重新采样", "Sample again"),
                    Some(I::RefreshCw),
                    Tone::Selected,
                    cx,
                    |s, _, cx| s.inspect_cpu(cx),
                ).focusable().tab_stop(true));
                (
                    self.t("谁在占用 CPU", "CPU leaders").into(),
                    self.cpu_report(report, cx),
                )
            }
            Dialog::Working => (
                self.t("正在处理…", "Working…").into(),
                text(self.t("请稍候", "Please wait"), 14., c.muted),
            ),
            Dialog::ReleaseNotes => self.release_notes(),
            Dialog::DataLimitations(message) => (
                self.t("数据来源与限制", "Data sources and limitations").into(),
                text(message.clone(), 14., c.text),
            ),
            Dialog::Info(title, message) => (title.clone(), text(message.clone(), 14., c.text)),
            Dialog::Event(event) => {
                if let Some((t, _)) = &event.current {
                    let target = t.clone();
                    buttons = buttons.child(self.button(
                        "source",
                        self.t("打开来源", "Show source"),
                        Some(I::ArrowUpRight),
                        Tone::Primary,
                        cx,
                        move |s, w, cx| {
                            s.dialog = None;
                            s.jump(target.clone(), w, cx);
                        },
                    ).focusable().tab_stop(true));
                }
                (self.t("活动详情", "Event details").into(), self.event_body(event))
            }
            Dialog::Edit(e) => {
                buttons = buttons.child(self.button(
                    "preview",
                    self.t("预览修改", "Review"),
                    Some(I::ArrowRight),
                    Tone::Primary,
                    cx,
                    |s, w, cx| {
                        // Move focus off the editor before removing its input
                        // elements. The review must retain Escape handling.
                        s.focus.focus(w, cx);
                        s.review_editor(cx);
                    },
                ).focusable().tab_stop(true));
                let title = if e.existing.is_some() {
                    self.t("编辑任务", "Edit task")
                } else if e.raw {
                    self.t("导入任务 XML", "Import task XML")
                } else {
                    self.t("新建任务", "New task")
                };
                (title.to_owned(), self.editor_body(e, cx))
            }
            Dialog::Import(items) => {
                let count = items.len();
                buttons = buttons.child(self.button(
                    "accept-import",
                    self.t("导入到快照库", "Save to snapshots"),
                    Some(I::Archive),
                    Tone::Primary,
                    cx,
                    |s, _, cx| {
                        if let Some(Dialog::Import(items)) = s.dialog.take() {
                            s.save_snapshots(items, true, cx);
                        }
                    },
                ));
                (
                    format!("{} · {count}", self.t("导入快照", "Import snapshots")),
                    stack()
                        .gap_2()
                        .child(text(
                            self.t(
                                "只保存到本地快照库，恢复时需另行确认。",
                                "Saving locally only. Restoration requires a separate review.",
                            ),
                            13.,
                            c.muted,
                        ))
                        .children(
                            items
                                .iter()
                                .map(|i| text(i.target.name().to_owned(), 13., c.text)),
                        ),
                )
            }
            Dialog::Review { plans, skipped, .. } => {
                let (verb, sensitive) = review_command(plans.iter().map(|p| (p.action(), p.restoring())));
                if !self.loading {
                    let action = self.action_name(verb);
                    let label = if plans.len() > 1 || !skipped.is_empty() {
                        format!("{action} ({})", plans.len())
                    } else {
                        action.to_owned()
                    };
                    buttons = buttons.child(self.button(
                        "execute",
                        label,
                        Some(if sensitive { I::CircleAlert } else { I::Check }),
                        if sensitive {
                            Tone::Danger
                        } else {
                            Tone::Primary
                        },
                        cx,
                        |s, _, cx| s.execute(cx),
                    ));
                }
                (
                    format!(
                        "{}  ·  {}",
                        self.t("确认操作", "Review changes"),
                        plans.len()
                    ),
                    self.review_body(plans, skipped),
                )
            }
        };
        if !self.busy {
            let cancel = if matches!(
                dialog,
                Dialog::Info(..)
                    | Dialog::DataLimitations(_)
                    | Dialog::ReleaseNotes
                    | Dialog::Event(..)
                    | Dialog::CpuRanking(_)
            ) {
                self.t("关闭", "Close")
            } else if matches!(
                dialog,
                Dialog::Review {
                    editor: Some(_),
                    ..
                }
            ) {
                self.t("返回编辑", "Back")
            } else {
                self.t("取消", "Cancel")
            };
            let cancel_button = self
                .button("cancel", cancel, None, Tone::Neutral, cx, |s, w, cx| {
                    s.cancel_dialog(w, cx)
                })
                .focusable()
                .tab_stop(true);
            // One predictable exit at the right of a read-only message.
            // In a review, keep Back/Cancel away from the operation itself.
            buttons = if matches!(
                dialog,
                Dialog::Info(..)
                    | Dialog::DataLimitations(_)
                    | Dialog::ReleaseNotes
                    | Dialog::CheckingCpu { .. }
            ) || matches!(dialog, Dialog::Event(event) if event.current.is_none())
            {
                buttons.child(cancel_button)
            } else {
                line().child(cancel_button).child(spacer()).child(buttons)
            };
            buttons = buttons
                .w_full()
                .flex_shrink_0()
                .pt_3()
                .border_t_1()
                .border_color(c.line);
        }
        let (mark, color, stage) = match dialog {
            Dialog::Edit(_) => (I::CalendarClock, c.accent, Some("1 / 2")),
            Dialog::Review { editor, .. } => {
                (I::ShieldCheck, c.warn, editor.as_ref().map(|_| "2 / 2"))
            }
            Dialog::Event(..) | Dialog::CheckingCpu { .. } | Dialog::CpuRanking(_) => {
                (I::Activity, c.accent, None)
            }
            Dialog::Import(..) => (I::Archive, c.violet, None),
            Dialog::Working | Dialog::Applying { .. } => (I::Clock, c.accent, None),
            Dialog::Info(..) | Dialog::DataLimitations(_) => (I::Info, c.accent, None),
            Dialog::ReleaseNotes => (I::FileClock, c.accent, None),
        };
        let heading = line()
            .flex_shrink_0()
            .gap_3()
            .child(
                line()
                    .size(px(35.))
                    .rounded(px(10.))
                    .justify_center()
                    .bg(color.alpha(0.12))
                    .child(icon(mark, 19., color)),
            )
            .child(strong(title, 19., c.text).flex_1().truncate())
            .when_some(stage, |el, step| {
                el.child(
                    strong(step, 13., c.muted)
                        .bg(c.bg)
                        .px_2()
                        .py_1()
                        .rounded_md(),
                )
            });
        let body = stack().pr_2().child(content.flex_shrink_0());
        let body = if let Some(scroll) = scroll {
            stack()
                .relative()
                .child(
                    body.id("reading-body")
                        .overflow_y_scroll()
                        .track_scroll(scroll),
                )
                .vertical_scrollbar(scroll)
                .into_any_element()
        } else {
            body.overflow_y_scrollbar()
                .id("dialog-body")
                .into_any_element()
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui::rgba(0x0b12205c))
            .flex()
            .items_center()
            .justify_center()
            .child(
                self.panel()
                    .w(px(640.))
                    .max_w(gpui::relative(0.95))
                    .rounded(px(design::RADIUS_PANEL + 4.))
                    .max_h(gpui::relative(0.89))
                    .p(px(22.))
                    .gap_4()
                    .shadow_xl()
                    .child(heading)
                    .child(body)
                    .child(buttons)
                    .with_animation(
                        "dialog-show",
                        Animation::new(Duration::from_millis(design::REVEAL_TIME))
                            .with_easing(motion::ease),
                        |el, t| el.opacity(0.82 + 0.18 * t),
                    ),
            )
    }

    pub(super) fn open_file(
        &mut self,
        w: &mut Window,
        cx: &mut Cx,
        done: impl FnOnce(&mut Self, PathBuf, &mut Window, &mut Cx) + 'static,
    ) {
        let select = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(w, async move |weak, window| {
            let result = select
                .await
                .context("File picker unavailable")
                .and_then(|x| x);
            let _ = window.update(|w, cx| {
                weak.update(cx, move |s, cx| {
                    match result {
                        Ok(Some(mut paths)) => {
                            if let Some(path) = paths.pop() {
                                done(s, path, w, cx);
                            }
                        }
                        Ok(None) => {}
                        Err(e) => s.notice = Some(format!("{e:#}")),
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    fn pick_program(&mut self, w: &mut Window, cx: &mut Cx) {
        self.open_file(w, cx, |s, path, w, cx| {
            if let Some(Dialog::Edit(editor)) = &s.dialog {
                editor.program.update(cx, |i, cx| {
                    i.set_value(path.to_string_lossy().to_string(), w, cx)
                });
            }
        });
    }

    pub(super) fn import(&mut self, snapshots: bool, w: &mut Window, cx: &mut Cx) {
        // Capture before the file picker and the temporary working dialog take focus.
        let return_focus = w.focused(cx).map(|h| h.downgrade());
        self.open_file(w, cx, move |s, path, w, cx| {
            let stem = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string();
            let read = s.rt.spawn_blocking(move || -> Result<_> {
                let limit = if snapshots {
                    64 * 1024 * 1024
                } else {
                    task_xml::MAX_XML * 2
                };
                use std::io::Read;
                let mut bytes = vec![];
                std::fs::File::open(path)?
                    .take(limit as u64 + 1)
                    .read_to_end(&mut bytes)?;
                if bytes.len() > limit {
                    bail!("File exceeds size limit");
                }
                if snapshots {
                    Ok(Ok(Bundle::parse(&bytes)?.entries))
                } else {
                    Ok(Err(task_xml::decode(&bytes)?))
                }
            });
            s.dialog = Some(Dialog::Working);
            s.busy = true;
            cx.spawn_in(w, async move |weak, window| {
                let result = read.await.context("Reading import").and_then(|x| x);
                let _ = window.update(|w, cx| {
                    weak.update(cx, |s, cx| {
                        s.busy = false;
                        s.dialog = Some(match result {
                            Ok(Ok(items)) => Dialog::Import(items),
                            Ok(Err(xml)) => Dialog::Edit(Box::new(Editor::new(
                                format!("\\{stem}"),
                                Some(xml),
                                None,
                                return_focus,
                                w,
                                cx,
                            ))),
                            Err(e) => Dialog::Info(
                                s.t("无法导入", "Unable to import").into(),
                                s.diagnostic(&e),
                            ),
                        });
                        cx.notify();
                    })
                });
            })
            .detach();
        });
    }

    pub(super) fn save_file(&self, name: String, data: Result<Vec<u8>>, cx: &Cx) {
        let dir = self.dir.parent().unwrap_or(&self.dir);
        let future = cx.prompt_for_new_path(dir, Some(&name));
        cx.spawn(async move |weak, cx| {
            let answer = future
                .await
                .context("Save dialog unavailable")
                .and_then(|x| x);
            let _ = weak.update(cx, |s, cx| {
                match answer {
                    Ok(Some(path)) => s.job(
                        cx,
                        move || {
                            use std::io::Write;
                            let contents = data?;
                            let mut output = std::fs::File::create_new(&path).context(
                                "Choose a new file name. Existing files are not overwritten.",
                            )?;
                            output.write_all(&contents)?;
                            output.sync_all()?;
                            Ok(path)
                        },
                        |s, result, cx| match result {
                            Ok(path) => s.acknowledge(
                                format!("{}  {}", s.t("已导出", "Exported"), path.display()),
                                cx,
                            ),
                            Err(e) => s.notice = Some(format!("{e:#}")),
                        },
                    ),
                    Ok(None) => {}
                    Err(e) => s.notice = Some(format!("{e:#}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn export_xml(&self, index: usize, cx: &Cx) {
        if let Some(t) = self.data.tasks.get(index)
            && let Some(xml) = &t.xml
        {
            self.save_file(format!("{}.xml", t.name()), task_xml::encode(xml), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_and_message_scroll_positions_are_independent() {
        let review = Dialog::Review {
            plans: vec![],
            skipped: vec![],
            editor: None,
        };
        let message = Dialog::Info(String::new(), String::new());
        let limitations = Dialog::DataLimitations(String::new()).reading_id();
        assert!(limitations.is_some());
        assert_ne!(limitations, message.reading_id());
        let notes = Dialog::ReleaseNotes.reading_id();
        assert!(notes.is_some());
        assert_ne!(notes, message.reading_id());
        assert!(review.reading_id().is_some());
        assert!(message.reading_id().is_some());
        assert_ne!(review.reading_id(), message.reading_id());
        assert!(Dialog::Working.reading_id().is_none());
    }

    #[test]
    fn confirmation_names_the_operation_and_preserves_disruption_warnings() {
        assert_eq!(
            review_action(&Action::Startup(Startup::Disabled), false),
            ("disable_service", true)
        );
        assert_eq!(review_action(&Action::DeleteTask, true), ("delete", true));
        assert_eq!(
            review_action(&Action::Enable(false), true),
            ("disable", true)
        );
        assert_eq!(
            review_action(&Action::Startup(Startup::Manual), true),
            ("restore", false)
        );
        assert_eq!(review_action(&Action::Start, false), ("start", false));
    }

    #[test]
    fn mixed_confirmation_never_describes_only_the_first_item() {
        let start = (&Action::Start, false);
        let stop = (&Action::Stop, false);
        assert_eq!(review_command([start, start].into_iter()), ("start", false));
        assert_eq!(
            review_command([start, stop, start].into_iter()),
            ("apply", true)
        );
        assert_eq!(review_command([stop, start].into_iter()), ("apply", true));
    }
}
