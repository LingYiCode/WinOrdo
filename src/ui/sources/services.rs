//! Primary result of dropping an app. The client process and its service
//! hosts are deliberately shown in different places.
use super::*;

impl Shell {
    pub(super) fn app_header(&self, result: &Results, cx: &Cx) -> Div {
        let c = self.c;
        let raw = self.search.read(cx).value().to_string();
        let path = launch::program(&raw).unwrap_or(&self.query);
        let app = self.lookup.app.as_ref().map(|selected| &selected.info);
        let image = self
            .lookup
            .app
            .as_ref()
            .and_then(|selected| selected.icon.clone());
        let leaf = path.rsplit(['\\', '/']).next().unwrap_or(path);
        let title = app
            .map(|a| a.product.as_str())
            .filter(|s| !s.is_empty() && !s.starts_with("Microsoft® Windows"))
            .unwrap_or(leaf);
        let hint = if result.full_path {
            path
        } else {
            self.t(
                "仅按文件名查找。拖入图标可以核对路径。",
                "Name only. Drop the app icon to check the path.",
            )
        };
        let status = app.and_then(|a| {
            if a.availability == Availability::Missing {
                return Some((
                    self.t("程序文件不存在", "Program not found").to_owned(),
                    c.warn,
                ));
            }
            if !a.path.to_ascii_lowercase().ends_with(".exe") {
                return None;
            }
            let (message, color) = match a.pids.as_deref() {
                Some([]) => (
                    self.t("未发现应用进程", "App process not found").into(),
                    c.muted,
                ),
                Some([pid]) => (
                    format!("{}  ·  PID {pid}", self.t("应用运行中", "App running")),
                    c.good,
                ),
                Some(pids) => (
                    if self.en() {
                        format!("App running  ·  {} processes", pids.len())
                    } else {
                        format!("应用运行中  ·  {} 个进程", pids.len())
                    },
                    c.good,
                ),
                None => (self.t("应用状态未知", "App status unknown").into(), c.muted),
            };
            Some((message, color))
        });
        let tip = path.to_owned();
        self.panel().flex_shrink_0().px_4().py_3().child(
            line()
                .gap_3()
                .child(
                    line()
                        .size(px(44.))
                        .flex_shrink_0()
                        .justify_center()
                        .rounded(px(11.))
                        .when(image.is_none(), |el| {
                            el.bg(c.tint).child(icon(I::PanelsTopLeft, 23., c.accent))
                        })
                        .when_some(image, |el, img| el.child(gpui::img(img).size(px(40.)))),
                )
                .child(
                    stack()
                        .id(("selected-app", self.lookup.generation as usize))
                        .flex_1()
                        .child(strong(title.to_owned(), 17., c.text).truncate())
                        .child(text(hint.to_owned(), 12., c.muted).truncate())
                        .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx)),
                )
                .when_some(status, |el, (text, color)| el.child(pill(text, color))),
        )
    }

    pub(super) fn no_services(&self, pane: Div, result: &Results, cx: &Cx) -> Div {
        let c = self.c;
        let filtered = self.filter.state == RUNNING_SERVICES;
        let (title, note) = if self.data.warnings.iter().any(|w| w.starts_with("SCM")) {
            (
                self.t("服务清单读取失败", "Could not read services"),
                self.t(
                    "按 F5 重试，或查看底部的读取提示。",
                    "Press F5 to retry, or check the warning below.",
                ),
            )
        } else if filtered {
            (
                self.t("没有正在运行的关联服务", "No running services found"),
                self.t(
                    "取消筛选可查看其他状态的服务。",
                    "Clear the filter to see other states.",
                ),
            )
        } else {
            (self.t("没有找到关联的 Windows 服务", "No related Windows services found"),
             self.t("应用可以独立运行。部分服务也可能使用其他名称或路径。", "Apps can run without a service. Some services also use unrelated names or paths."))
        };
        let next = if filtered {
            Some((0, self.t("查看全部服务", "Show all services")))
        } else {
            [
                (2, self.t("查看计划任务", "View tasks")),
                (3, self.t("查看任务日志", "View task logs")),
                (1, self.t("查看同名服务", "Review other paths")),
            ]
            .into_iter()
            .find(|(section, _)| {
                result
                    .hits
                    .iter()
                    .any(|h| result.app_section(h) == *section)
            })
        };
        pane.child(self.empty(title).child(text(note, 13., c.muted)).when_some(
            next,
            |el, (section, label)| {
                el.child(self.button(
                    "view-other-sources",
                    label,
                    Some(I::ListFilter),
                    Tone::Selected,
                    cx,
                    move |s, _, _| s.source_section(section),
                ))
            },
        ))
    }

    pub(super) fn relation(&self, relation: Match) -> (&'static str, &'static str) {
        match relation {
            Match::SamePath => (
                self.t("路径相同", "Same file"),
                self.t(
                    "服务直接使用你选择的文件。",
                    "The service uses the selected file directly.",
                ),
            ),
            Match::SameProduct => (
                self.t("产品信息相同", "Same product"),
                self.t(
                    "两个文件的产品名称相同，可能属于同一应用。",
                    "Both files report the same product name.",
                ),
            ),
            Match::SameFolder => (
                self.t("同一安装目录", "Install folder"),
                self.t(
                    "服务文件位于应用目录中，可能属于同一应用。",
                    "The service file is inside the application folder.",
                ),
            ),
            Match::AppName => (
                self.t("名称相符", "App name"),
                self.t(
                    "服务名或服务文件名与应用名相符，可能属于此应用。",
                    "The service or its file is named after this app. This is a possible match.",
                ),
            ),
            Match::FolderName => (
                self.t("目录名相符", "Folder name"),
                self.t(
                    "服务所在目录的名称与应用名相符，可能属于此应用。",
                    "The service folder is named after this app. This is a possible match.",
                ),
            ),
            _ => (
                self.t("仅同名", "Name only"),
                self.t(
                    "只比对了文件名，拖入应用图标可以核对路径。",
                    "Only the file name matches. Drop an app icon to check the path.",
                ),
            ),
        }
    }

    fn service_path(&self, hit: &Hit) -> String {
        if hit.path.is_empty() {
            self.t("无法读取服务路径", "Service path unavailable")
                .into()
        } else {
            hit.path.clone()
        }
    }

    fn one_service(&self, id: usize, hit: &Hit, s: &Service, cx: &Cx) -> Div {
        let c = self.c;
        let (status, color) = self.state(s.state);
        let (reason, why) = self.relation(hit.relation);
        let path = self.service_path(hit);
        let name = if s.display.is_empty() {
            &s.name
        } else {
            &s.display
        };
        let field = |key, value: String| {
            stack()
                .id(key)
                .flex_1()
                .gap_1()
                .child(text(key, 12., c.muted))
                .child(strong(value.clone(), 14., c.text).truncate())
                .tooltip(move |w, cx| Tooltip::new(value.clone()).build(w, cx))
        };
        let title = line()
            .gap_3()
            .child(icon(I::Server, 21., c.accent))
            .child(strong(name.clone(), 17., c.text).truncate())
            .child(pill(status, color))
            .child(spacer())
            .child(self.button(
                "service-details",
                self.t("查看服务", "View service"),
                Some(I::ArrowUpRight),
                Tone::Selected,
                cx,
                move |shell, w, cx| shell.open_source(id, w, cx),
            ));
        let fields = line()
            .gap_3()
            .child(field(self.t("服务名称", "Service name"), s.name.clone()).flex_grow(2.))
            .child(field(
                self.t("启动类型", "Startup type"),
                self.startup(s.startup).into(),
            ))
            .child(field(self.t("服务进程", "Service process"), pid(s)))
            .child(field(self.t("关联依据", "Matched by"), reason.into()));
        let description = s.description.trim().to_owned();
        let card = self
            .panel()
            .id(("service-card", self.lookup.generation as usize))
            .overflow_hidden()
            .child(
                stack()
                    .p_4()
                    .gap_3()
                    .child(title)
                    .when(!description.is_empty(), |e| {
                        e.child(
                            text(description.clone(), 13., c.muted)
                                .truncate()
                                .id(("service-description", self.lookup.generation as usize))
                                .tooltip(move |w, cx| {
                                    Tooltip::new(description.clone()).build(w, cx)
                                }),
                        )
                    })
                    .child(fields)
                    .child(
                        stack()
                            .id(("service-image", self.lookup.generation as usize))
                            .gap_1()
                            .child(text(self.t("服务文件", "Service file"), 12., c.muted))
                            .child(text(path.clone(), 14., c.text).truncate())
                            .tooltip(move |w, cx| Tooltip::new(path.clone()).build(w, cx)),
                    ),
            )
            .child(
                line()
                    .gap_2()
                    .px_4()
                    .py_2()
                    .bg(c.tint.alpha(0.55))
                    .child(icon(I::Info, 15., c.accent))
                    .child(text(why, 12., c.muted).flex_1()),
            );
        stack().flex_1().child(motion::reveal(
            ("related-service", self.lookup.generation as usize),
            card,
            5.,
        ))
    }

    fn service_row(&self, row: usize, id: usize, hit: &Hit, s: &Service, cx: &Cx) -> Stateful<Div> {
        let c = self.c;
        let step = self.reading_step();
        let active = self.lookup.current == row;
        let (status, color) = self.state(s.state);
        let (reason, why) = self.relation(hit.relation);
        let title = if s.display.is_empty() || s.display == s.name {
            s.name.clone()
        } else {
            format!("{}  ·  {}", s.display, s.name)
        };
        let path = self.service_path(hit);
        let tip = format!("{title}\n{path}\n{why}");
        line()
            .id(("app-service", row))
            .w_full()
            .gap_3()
            .px_4()
            .h(px(self.inventory_row_height() + 6.))
            .border_b_1()
            .border_color(c.line)
            .when(active, |el| el.bg(c.tint))
            .when(!active, |el| el.hover(move |el| el.bg(c.hover)))
            .cursor_pointer()
            .child(
                stack()
                    .flex_1()
                    .child(strong(title, design::BODY + step, c.text).truncate())
                    .child(text(path, design::CAPTION + step, c.muted).truncate()),
            )
            .child(line().w(px(105.)).child(pill(status, color)))
            .child(
                text(self.startup(s.startup), 13. + step, c.text)
                    .w(px(125.))
                    .truncate(),
            )
            .child(
                text(pid(s), design::CAPTION + step, c.muted)
                    .font_features(design::tabular())
                    .w(px(90.))
                    .truncate(),
            )
            .child(text(reason, 13. + step, c.muted).w(px(112.)).truncate())
            .child(icon(
                I::ArrowUpRight,
                16.,
                if active { c.accent } else { c.subtle },
            ))
            .tooltip(move |w, cx| Tooltip::new(tip.clone()).build(w, cx))
            .on_click(cx.listener(move |shell, _, w, cx| {
                shell.lookup.current = row;
                shell.open_source(id, w, cx);
                cx.notify();
            }))
    }

    pub(super) fn app_services(&self, results: &Results, cx: &Cx) -> Div {
        let c = self.c;
        if let &[id] = self.lookup.visible.as_slice()
            && let Source::Service(index) = results.hits[id].source
        {
            return self.one_service(id, &results.hits[id], &self.data.services[index], cx);
        }
        let heading = |zh, en| strong(self.t(zh, en), 12., c.muted);
        let hint = if self
            .lookup
            .visible
            .iter()
            .all(|&id| results.hits[id].relation == Match::SamePath)
        {
            self.t(
                "这些服务都使用同一个程序文件。点击服务查看详情。",
                "These services use the same file. Select a service for details.",
            )
        } else if !results.full_path {
            self.t(
                "当前只按文件名查找，拖入应用图标可以核对路径。",
                "Searching by file name only. Drop the app icon to verify its path.",
            )
        } else {
            self.t("按产品、目录或名称找到的服务可能与应用有关。点击服务查看详情。", "Matches by product, folder or name are suggestions. Select a service to inspect it.")
        };
        let header = line()
            .w_full()
            .px_4()
            .gap_3()
            .h(px(34.))
            .flex_shrink_0()
            .bg(c.bg.alpha(0.6))
            .border_b_1()
            .border_color(c.line)
            .child(heading("服务与文件路径", "Service and path").flex_1())
            .child(heading("状态", "Status").w(px(105.)))
            .child(heading("启动类型", "Startup type").w(px(125.)))
            .child(heading("服务进程", "Process").w(px(90.)))
            .child(heading("关联依据", "Matched by").w(px(112.)))
            .child(div().w(px(16.)));
        let list = uniform_list(
            "related-services",
            self.lookup.visible.len(),
            cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                range
                    .filter_map(|row| {
                        let id = *s.lookup.visible.get(row)?;
                        let hit = s.lookup.result.as_ref()?.hits.get(id)?;
                        let Source::Service(index) = hit.source else {
                            return None;
                        };
                        Some(s.service_row(row, id, hit, &s.data.services[index], cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        self.panel()
            .flex_1()
            .overflow_hidden()
            .child(header)
            .child(
                div()
                    .flex_1()
                    .relative()
                    .min_h_0()
                    .child(list)
                    .child(Scrollbar::vertical(&self.scroll).viewport_from_layout()),
            )
            .child(
                line()
                    .gap_2()
                    .px_4()
                    .py_2()
                    .flex_shrink_0()
                    .child(icon(I::Info, 15., c.accent))
                    .child(text(hint, 12., c.muted)),
            )
    }
}

fn pid(s: &Service) -> String {
    s.pid
        .filter(|&n| n != 0)
        .map(|id| format!("PID {id}"))
        .unwrap_or_else(|| "—".into())
}
