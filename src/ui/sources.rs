//! Read-only reverse lookup. A file drop is just a query. All references
//! live in the same inventory generation as the table and are never cached
//! in the navigation history.
mod details;
mod input;
mod services;

use super::*;
use gpui::{ExternalPaths, Stateful, uniform_list};
use gpui_kit::component::{kbd::Kbd, scroll::Scrollbar, tooltip::Tooltip};
use winordo::launch::{self, Hit, Match, Results, Source};

const RUNNING_SERVICES: usize = 4;

/// Explorer passes the dropped file as an argument when the drop target is
/// the portable executable itself. Only accept a single, local application.
pub(super) fn startup_path(args: impl Iterator<Item = std::ffi::OsString>) -> Option<String> {
    let mut args = args.filter(|s| s != "--no-activate");
    let raw = args.next()?.into_string().ok()?;
    let path = launch::lookup_input(&raw)?;
    (args.next().is_none() && path.contains(['\\', '/'])).then(|| path.to_owned())
}

#[derive(Clone)]
pub(super) struct Selection {
    info: native::application::Application,
    icon: Option<std::sync::Arc<gpui::RenderImage>>,
}

#[derive(Default)]
pub(super) struct Lookup {
    pub(super) app: Option<Selection>,
    generation: u64,
    reading: bool,
    preview: Option<input::Preview>,
    result: Option<Results>,
    visible: Vec<usize>,
    current: usize,
}

impl Shell {
    pub(super) fn has_source_results(&self) -> bool {
        self.lookup.result.is_some()
    }

    pub(super) fn find_sources(&mut self, reset: bool) {
        let (product, company) = self
            .lookup
            .app
            .as_ref()
            .map(|app| (app.info.product.as_str(), app.info.company.as_str()))
            .unwrap_or_default();
        self.lookup.result = self.index.programs.find_app(&self.query, product, company);
        self.limit_sources(reset);
    }

    fn limit_sources(&mut self, reset: bool) {
        let rows = &mut self.lookup;
        rows.visible.clear();
        if let Some(r) = &rows.result {
            for (i, hit) in r.hits.iter().enumerate() {
                let section = r.app_section(hit);
                let visible = if self.filter.state == RUNNING_SERVICES {
                    section == 0
                        && matches!(hit.source, Source::Service(n) if self.data.services[n].state == State::Running)
                } else {
                    section == self.filter.state
                        && (!self.filter.exact || hit.relation == Match::SamePath)
                };
                if visible {
                    rows.visible.push(i);
                }
            }
        }
        if reset {
            rows.current = 0;
            self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        } else {
            rows.current = rows.current.min(rows.visible.len().saturating_sub(1));
        }
    }

    fn source_section(&mut self, state: usize) {
        self.filter.state = state;
        self.filter.exact = false;
        self.limit_sources(true);
    }

    fn open_source(&mut self, id: usize, w: &mut Window, cx: &mut Cx) {
        let Some(hit) = self.lookup.result.as_ref().and_then(|r| r.hits.get(id)) else {
            return;
        };
        match hit.source {
            Source::Service(i) => {
                self.jump(Target::Service(self.data.services[i].name.clone()), w, cx)
            }
            Source::Task(i) => self.jump(Target::Task(self.data.tasks[i].path.clone()), w, cx),
            Source::Log(i) => self.event_detail(i, w, cx),
        }
    }

    pub(super) fn source_key(
        &mut self,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        if key.modifiers.control
            || key.modifiers.alt
            || (!self.search.focus_handle(cx).is_focused(w) && !self.focus.is_focused(w))
        {
            return false;
        }
        if key.key == "enter"
            && self.lookup.app.is_none()
            && let Some(path) = launch::lookup_input(&self.query)
            && path.contains(['\\', '/'])
        {
            let raw = self.search.read(cx).value().to_string();
            self.lookup_program(&raw, w, cx);
            return true;
        }
        if self.lookup.visible.is_empty() {
            return false;
        }
        let step = match key.key.as_str() {
            "up" => -1,
            "down" => 1,
            "pageup" => -6,
            "pagedown" => 6,
            "enter" => {
                self.open_source(self.lookup.visible[self.lookup.current], w, cx);
                return true;
            }
            _ => return false,
        };
        self.lookup.current = winordo::interaction::move_selection(
            self.lookup.current,
            self.lookup.visible.len(),
            step,
        );
        self.scroll
            .scroll_to_item(self.lookup.current, ScrollStrategy::Nearest);
        true
    }

    fn source_welcome(&self, cx: &Cx) -> Div {
        let c = self.c;
        let shortcut = launch::lookup_input(&self.query).is_some_and(launch::is_shortcut);
        let title = if self.lookup.reading {
            self.t("正在读取应用信息…", "Reading app information…")
        } else if self.query.is_empty() {
            self.t(
                "拖入应用图标，查看关联服务",
                "Drop an app icon to find its services",
            )
        } else if shortcut {
            self.t(
                "查找快捷方式指向的应用",
                "Find the app behind this shortcut",
            )
        } else {
            self.t("请补全文件名和扩展名", "Include the file extension")
        };
        let hint = if shortcut {
            self.t(
                "确认后读取本机快捷方式的目标路径，不会启动应用。",
                "Read the target of this local shortcut without launching the app.",
            )
        } else if self.query.is_empty() {
            self.t(
                "支持桌面快捷方式和程序文件。无需启动应用，也能查到已停止或已禁用的服务。",
                "Drop a shortcut or an .exe. Stopped and disabled services are included.",
            )
        } else {
            self.t(
                "在顶部搜索框输入程序名或粘贴完整路径，例如 notepad.exe。",
                "Enter a name such as notepad.exe or paste the full path in the search bar.",
            )
        };
        let browse = self
            .button(
                "source-browse",
                self.t("选择应用", "Choose app"),
                Some(I::FolderOpen),
                if shortcut {
                    Tone::Neutral
                } else {
                    Tone::Primary
                },
                cx,
                |s, w, cx| s.choose_program(w, cx),
            )
            .aria_keyshortcuts("Ctrl+O")
            .focusable()
            .tab_stop(true)
            .tooltip(|w, cx| Tooltip::new("Ctrl+O").build(w, cx));
        let actions = if shortcut {
            line().gap_2().child(browse).child(
                self.button(
                    "read-shortcut",
                    self.t("查找目标", "Check target"),
                    Some(I::Search),
                    Tone::Primary,
                    cx,
                    |s, w, cx| {
                        let raw = s.search.read(cx).value().to_string();
                        s.lookup_program(&raw, w, cx);
                    },
                )
                .aria_keyshortcuts("Enter")
                .focusable()
                .tab_stop(true)
                .tooltip(|w, cx| Tooltip::new("Enter").build(w, cx)),
            )
        } else {
            line().gap_2().child(browse).child(
                self.button(
                    "source-by-name",
                    self.t("输入名称或路径", "Type name or path"),
                    Some(I::Search),
                    Tone::Neutral,
                    cx,
                    |s, w, cx| {
                        s.search.update(cx, |input, cx| {
                            input.focus(w, cx);
                            input.select_all(w, cx);
                        });
                    },
                )
                .child(Kbd::label("Ctrl+F"))
                .aria_keyshortcuts("Ctrl+F")
                .focusable()
                .tab_stop(true),
            )
        };
        self.panel()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_3()
            .p_5()
            .child(
                line()
                    .size(px(56.))
                    .rounded(px(design::RADIUS_PANEL + 4.))
                    .bg(c.tint)
                    .justify_center()
                    .child(icon(I::FolderInput, 29., c.accent)),
            )
            .child(strong(title, 19., c.text))
            .child(text(hint, 13., c.muted).max_w(px(550.)).text_center())
            .when(!self.lookup.reading, |el| el.child(actions.mt_2()))
    }

    fn source_row(&self, row: usize, id: usize, hit: &Hit, cx: &Cx) -> Stateful<Div> {
        let c = self.c;
        let (label, color) = match hit.relation {
            Match::SamePath => (self.t("路径相同", "Same path"), c.good),
            Match::NameOnly => (self.t("仅同名", "Name only"), c.muted),
            Match::DifferentPath => (self.t("同名异路径", "Different path"), c.warn),
            other => (self.relation(other).0, c.accent),
        };
        let (glyph, kind, tint, title, context) = match hit.source {
            Source::Service(i) => {
                let s = &self.data.services[i];
                let title = if s.display.is_empty() || s.display == s.name {
                    s.name.clone()
                } else {
                    format!("{}  ·  {}", s.display, s.name)
                };
                let context = format!("{}  ·  {}", self.state(s.state).0, self.startup(s.startup));
                let kind = if hit.module {
                    self.t("服务模块", "Service DLL")
                } else {
                    self.t("服务", "Service")
                };
                (I::Server, kind, c.accent, title, context)
            }
            Source::Task(i) => {
                let t = &self.data.tasks[i];
                let trigger = if t.enabled == Some(false) {
                    self.t("已禁用", "Disabled")
                } else if t
                    .triggers
                    .iter()
                    .any(|a| a.enabled && a.kind == "BootTrigger")
                {
                    self.t("开机时", "At boot")
                } else if t
                    .triggers
                    .iter()
                    .any(|a| a.enabled && a.kind == "LogonTrigger")
                {
                    self.t("登录时", "At logon")
                } else if t.next.is_some() {
                    self.t("下次", "Next")
                } else {
                    self.state(t.state).0
                };
                let context = if t.enabled != Some(false) && t.outcome() == Outcome::Failure {
                    format!(
                        "{}  ·  {}",
                        self.t("上次失败", "Last failed"),
                        timestamp(t.last, "%m-%d %H:%M")
                    )
                } else if t.next.is_some() && t.enabled != Some(false) {
                    format!("{}  {}", trigger, timestamp(t.next, "%m-%d %H:%M"))
                } else {
                    trigger.to_string()
                };
                (
                    I::Calendar,
                    self.t("计划任务", "Task"),
                    c.violet,
                    t.path.clone(),
                    context,
                )
            }
            Source::Log(i) => {
                let e = &self.data.events[i];
                let context = format!(
                    "{}  ·  ID {}",
                    timestamp(Some(e.at), "%m-%d %H:%M:%S"),
                    e.event_id
                );
                let name = e.target.as_ref().map(|t| t.name()).unwrap_or(&e.label);
                (
                    I::Activity,
                    self.t("任务日志", "Task log"),
                    c.good,
                    name.to_string(),
                    context,
                )
            }
        };
        let active = row == self.lookup.current;
        let step = self.reading_step();
        let tip = format!("{title}\n{}", hit.path);
        // Preserve the actionable task name even when the folder path is
        // wider than the column. The tooltip keeps the exact scheduler path.
        let title = if matches!(hit.source, Source::Task(_) | Source::Log(_)) {
            task_label(title)
        } else {
            title
        };
        line()
            .id(("launch-hit", row))
            .role(gpui::Role::ListBoxOption)
            .aria_label(tip.clone())
            .aria_selected(active)
            .relative()
            .w_full()
            .gap_3()
            .px_4()
            .h(px(self.inventory_row_height() + 6.))
            .border_b_1()
            .border_color(c.line)
            .when(active, |v| {
                v.bg(c.tint).child(
                    div()
                        .absolute()
                        .left_0()
                        .w(px(3.))
                        .h(px(32.))
                        .rounded_full()
                        .bg(c.accent),
                )
            })
            .when(!active, |el| el.hover(move |s| s.bg(c.hover)))
            .cursor_pointer()
            .child(
                line()
                    .w(px(106.))
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        line()
                            .justify_center()
                            .size(px(18.))
                            .child(icon(glyph, 16., tint)),
                    )
                    .child(text(kind, 13., c.text)),
            )
            .child(
                stack()
                    .flex_1()
                    .child(strong(title, design::BODY + step, c.text).truncate())
                    .child(truncate_identifier(text(
                        hit.path.clone(),
                        design::CAPTION + step,
                        c.muted,
                    ))),
            )
            .child(
                text(context, design::CAPTION + step, c.muted)
                    .font_features(design::tabular())
                    .w(px(178.))
                    .truncate(),
            )
            .child(
                line()
                    .w(px(if self.en() { 128. } else { 103. }))
                    .child(pill(label, color)),
            )
            .child(icon(
                I::ArrowUpRight,
                16.,
                if active { c.accent } else { c.subtle },
            ))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .on_click(cx.listener(move |s, _, w, cx| {
                s.lookup.current = row;
                s.open_source(id, w, cx);
                cx.notify();
            }))
    }

    fn source_results(&self, r: &Results, cx: &Cx) -> Div {
        let c = self.c;
        let mut pane = self.panel().flex_1().overflow_hidden();
        if self.lookup.visible.is_empty() {
            return if self.loading {
                pane.child(self.empty(self.t(
                    "正在读取服务、任务和日志…",
                    "Reading services, tasks and logs…",
                )))
            } else if matches!(self.filter.state, 0 | RUNNING_SERVICES) {
                self.no_services(pane, r, cx)
            } else if r.hits.is_empty() {
                let scope = self.t(
                    "启动文件夹、注册表启动项、命令参数和脚本内部不在本次检查范围。",
                    "Startup folders, Run keys, arguments and script contents are outside this lookup.",
                );
                pane.child(
                    self.empty(self.t(
                        "在已读取的配置与日志中没有找到直接引用",
                        "No direct references in the loaded data",
                    ))
                    .child(text(scope, 13., c.muted)),
                )
            } else {
                pane.child(
                    self.empty(self.t(
                        "其他筛选条件隐藏了匹配项",
                        "Filters hide the available references",
                    ))
                    .child(self.button(
                        "all-references",
                        self.t("清除筛选", "Clear filter"),
                        Some(I::ListFilter),
                        Tone::Selected,
                        cx,
                        |s, _, _| {
                            s.source_section(if s.filter.exact { s.filter.state } else { 0 });
                        },
                    )),
                )
            };
        }
        if matches!(self.filter.state, 0 | RUNNING_SERVICES) {
            return self.app_services(r, cx);
        }
        // A lone hit has its own detail pane. Keep it directly below the
        // row instead of stretching a mostly empty table across the screen.
        let row_height = self.inventory_row_height() + 6.;
        if self.lookup.visible.len() == 1 {
            pane = pane.flex_none().h(px(34. + row_height + 2.));
        }
        let col = |zh, en| strong(self.t(zh, en), 12., c.muted);
        pane = pane.child(
            line()
                .w_full()
                .px_4()
                .h(px(34.))
                .gap_3()
                .flex_shrink_0()
                .bg(c.nav)
                .border_b_1()
                .border_color(c.line)
                .child(col("来源", "Source").w(px(106.)))
                .child(col("名称与引用路径", "Name and reference").flex_1())
                .child(col("状态或时间", "Status or time").w(px(178.)))
                .child(col("匹配依据", "Evidence").w(px(if self.en() { 128. } else { 103. })))
                .child(div().w(px(16.))),
        );
        let list = uniform_list(
            "program-results",
            self.lookup.visible.len(),
            cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|row| {
                        let id = *s.lookup.visible.get(row)?;
                        let hit = s.lookup.result.as_ref()?.hits.get(id)?;
                        Some(s.source_row(row, id, hit, cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        pane.child(
            div()
                .id("source-results")
                .role(gpui::Role::ListBox)
                .aria_label(self.t("应用引用", "App references"))
                .flex_1()
                .relative()
                .min_h_0()
                .child(list)
                .child(Scrollbar::vertical(&self.scroll).viewport_from_layout()),
        )
    }

    pub(super) fn source_view(&self, cx: &Cx) -> Div {
        let c = self.c;
        let Some(r) = &self.lookup.result else {
            return self.source_welcome(cx);
        };
        let mut counts = [0usize; 4];
        for hit in &r.hits {
            counts[r.app_section(hit)] += 1;
        }
        let services = matches!(self.filter.state, 0 | RUNNING_SERVICES);
        let mut controls = line().flex_shrink_0().gap_2();
        for (i, name) in [
            self.t("关联服务", "Services"),
            self.t("其他同名服务", "Other paths"),
            self.t("计划任务", "Tasks"),
            self.t("任务日志", "Task logs"),
        ]
        .into_iter()
        .enumerate()
        {
            if i != 0 && counts[i] == 0 && self.filter.state != i {
                continue;
            }
            if services && counts[1..].iter().all(|&n| n == 0) {
                let count = counts[0];
                let summary = match (self.en(), count) {
                    (true, 1) => "1 related service".into(),
                    (true, _) => format!("{count} related services"),
                    (false, _) => format!("{count} 个关联服务"),
                };
                controls = controls.child(strong(summary, 15., c.text));
                break;
            }
            let selected = self.filter.state == i || (services && i == 0);
            controls = controls.child(
                self.button(
                    ("source-kind", i),
                    format!("{name}  {}", counts[i]),
                    None,
                    if selected {
                        Tone::Selected
                    } else {
                        Tone::Quiet
                    },
                    cx,
                    move |s, w, cx| {
                        s.source_section(i);
                        s.focus.focus(w, cx);
                    },
                )
                .role(gpui::Role::Tab)
                .aria_selected(selected)
                .focusable()
                .tab_stop(true),
            );
        }
        controls = controls.child(spacer());
        if services && (counts[0] > 1 || self.filter.state == RUNNING_SERVICES) {
            let active = self.filter.state == RUNNING_SERVICES;
            let running = r.hits.iter().filter(|h| r.app_section(h)==0 && matches!(h.source, Source::Service(i) if self.data.services[i].state == State::Running)).count();
            controls = controls.child(
                self.button(
                    "running-ref",
                    format!("{}  {running}", self.t("仅看运行中", "Running only")),
                    Some(if active { I::Check } else { I::Activity }),
                    if active {
                        Tone::Selected
                    } else {
                        Tone::Neutral
                    },
                    cx,
                    move |s, w, cx| {
                        s.source_section(if active { 0 } else { RUNNING_SERVICES });
                        s.focus.focus(w, cx);
                    },
                )
                .focusable()
                .tab_stop(true),
            );
        } else if matches!(self.filter.state, 2 | 3) && r.full_path {
            controls = controls.child(
                self.button(
                    "exact-path",
                    self.t("仅路径相同", "Same path only"),
                    Some(if self.filter.exact {
                        I::Check
                    } else {
                        I::ListFilter
                    }),
                    if self.filter.exact {
                        Tone::Selected
                    } else {
                        Tone::Neutral
                    },
                    cx,
                    |s, w, cx| {
                        s.filter.exact = !s.filter.exact;
                        s.limit_sources(true);
                        s.focus.focus(w, cx);
                    },
                )
                .focusable()
                .tab_stop(true),
            );
        }
        let mut body = stack()
            .flex_1()
            .gap_3()
            .child(self.app_header(r, cx))
            .child(controls)
            .child(self.source_results(r, cx));
        if services {
            return body;
        }
        if (!self.short || self.lookup.visible.len() == 1)
            && let Some(&id) = self.lookup.visible.get(self.lookup.current)
        {
            body = body.child(self.source_details(&r.hits[id], id, cx));
        }
        let has_gap = self.filter.state >= 2
            && self
                .data
                .warnings
                .iter()
                .any(|w| w.starts_with(native::events::TASK_LOG));
        let coverage = if self.filter.state == 1 {
            self.t("这里只列出同名但路径不同或无法核实的程序，未计入关联服务。", "These file names have different or unknown paths and are excluded from the service count.")
        } else if has_gap {
            self.t(
                "任务日志读取受限。仅凭配置无法确定本次是谁启动了应用。",
                "Task logs are limited. A reference alone cannot explain a particular run.",
            )
        } else {
            self.t(
                "这里只显示直接引用该文件或同名文件的任务和日志。",
                "Only tasks and logs referencing this file or a file with the same name are shown.",
            )
        };
        body.child(
            line()
                .gap_2()
                .when(has_gap, |el| el.child(icon(I::Info, 14., c.warn)))
                .child(text(coverage, 12., if has_gap { c.warn } else { c.muted }).flex_1()),
        )
    }
}

fn task_label(path: String) -> String {
    match path.rsplit_once('\\') {
        Some((folder, name)) if !name.is_empty() && !folder.is_empty() => {
            format!("{name}  ·  {folder}")
        }
        Some(("", name)) if !name.is_empty() => name.to_owned(),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_accepts_one_local_app_and_never_parses_an_argument_list_as_a_command() {
        let parse = |args: &[&str]| startup_path(args.iter().map(std::ffi::OsString::from));
        let link = r"C:\Users\Public\Desktop\Some App.lnk";
        let exe = r"D:\Portable\App.exe";
        assert_eq!(parse(&[link]).as_deref(), Some(link));
        assert_eq!(parse(&["--no-activate", exe]).as_deref(), Some(exe));
        for args in [
            &[][..],
            &["prog.exe"],
            &[r"\\host\app.exe"],
            &[exe, link],
            &[link, "/run"],
            &[r"C:\some.ico"],
        ] {
            assert!(parse(args).is_none());
        }
    }

    #[test]
    fn narrow_title_starts_with_the_task_name_including_root_tasks() {
        assert_eq!(task_label(r"\A\B\Cleanup".into()), r"Cleanup  ·  \A\B");
        assert_eq!(task_label(r"\Root".into()), "Root");
        assert_eq!(task_label("Log label".into()), "Log label");
    }
}
