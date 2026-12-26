use super::*;
use gpui::{Hsla, SharedString, Stateful, rgb, uniform_list};
use gpui_kit::{
    assets::IconName as I,
    component::{
        input::Input,
        scroll::{ScrollableElement, Scrollbar},
    },
};
use winordo::model::timestamp;

gpui_kit::assets::icon_assets!(
    Icons,
    [
        Server,
        Timer,
        Monitor,
        CircleAlert,
        CirclePlay,
        CircleStop,
        ListRestart,
        CircleCheck,
        CircleDashed,
    ]
);

pub(super) struct Assets;
impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if path == "winordo.png" {
            return Ok(Some(std::borrow::Cow::Borrowed(LOGO)));
        }
        if let Some(asset) = Icons.load(path)? {
            return Ok(Some(asset));
        }
        gpui_kit::assets::Assets.load(path)
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut files = gpui_kit::assets::Assets.list(path)?;
        files.extend(Icons.list(path)?);
        if "winordo.png".starts_with(path) {
            files.push("winordo.png".into());
        }
        Ok(files)
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Normal,
    Selected,
    Primary,
    Danger,
    Disabled,
}

fn toggle(active: bool) -> Tone {
    if active { Tone::Selected } else { Tone::Normal }
}

fn kind_icon(kind: Kind) -> I {
    match kind {
        Kind::Service => I::Server,
        Kind::Timer => I::Timer,
    }
}

impl Desktop {
    fn button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        symbol: Option<I>,
        tone: Tone,
        cx: &Cx,
        click: impl Fn(&mut Self, &mut Window, &mut Cx) + 'static,
    ) -> Stateful<Div> {
        let c = self.colors;
        let (bg, fg, border, hover) = match tone {
            Tone::Primary => (c.primary, rgb(0xffffff).into(), c.primary, c.primary_hover),
            Tone::Danger => (
                c.bad.alpha(0.09),
                c.bad,
                c.bad.alpha(0.3),
                c.bad.alpha(0.17),
            ),
            Tone::Selected => (c.tint, c.accent, c.tint, c.highlight),
            Tone::Normal => (c.surface, c.text, c.line, c.hover),
            Tone::Disabled => (c.bg, c.subtle, c.line, c.bg),
        };
        let label: SharedString = label.into();
        line()
            .id(id)
            .flex_shrink_0()
            .justify_center()
            .h(px(design::CONTROL_HEIGHT))
            .px(px(design::BUTTON_PADDING_X))
            .gap(px(design::BUTTON_GAP))
            .rounded(px(design::RADIUS_CONTROL))
            .bg(bg)
            .border_1()
            .border_color(border)
            .when_some(symbol, |s, glyph| {
                s.child(icon(glyph, design::BUTTON_ICON_SIZE, fg))
            })
            .child(text(label, design::CONTROL_FONT_SIZE, fg).whitespace_nowrap())
            .when(tone != Tone::Disabled, |s| {
                s.cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .on_click(cx.listener(move |s, _, window, cx| {
                        cx.stop_propagation();
                        click(s, window, cx);
                        cx.notify();
                    }))
            })
    }

    fn frame(&self) -> Div {
        stack()
            .rounded(px(design::RADIUS_PANEL))
            .border_1()
            .border_color(self.colors.line)
            .bg(self.colors.surface)
            .overflow_hidden()
    }

    fn header(&self, cx: &Cx) -> TitleBar {
        let c = self.colors;
        let theme = match self.prefs.theme {
            Theme::System => self.t("跟随系统", "System theme"),
            Theme::Light => self.t("浅色", "Light"),
            Theme::Dark => self.t("深色", "Dark"),
        };
        TitleBar::new()
            .h(px(design::TITLE_BAR_HEIGHT))
            .bg(c.surface)
            .border_color(c.line)
            .child(
                line()
                    .w_full()
                    .px_2()
                    .gap_2()
                    .child(gpui::img("winordo.png").size(px(29.)).rounded(px(7.)))
                    .child(strong("WinOrdo", 17., c.text))
                    .child(text("systemd", design::BODY, c.subtle))
                    .child(spacer())
                    .child(
                        self.button("theme", theme, None, Tone::Normal, cx, |s, w, cx| {
                            s.prefs.theme = match s.prefs.theme {
                                Theme::System => Theme::Dark,
                                Theme::Dark => Theme::Light,
                                Theme::Light => Theme::System,
                            };
                            s.theme(w, cx);
                            s.save();
                        }),
                    )
                    .child(self.button(
                        "language",
                        self.t("English", "ZH"),
                        None,
                        Tone::Normal,
                        cx,
                        |s, w, cx| {
                            s.prefs.language = if s.prefs.language == Language::Zh {
                                Language::En
                            } else {
                                Language::Zh
                            };
                            s.localize(w, cx);
                            s.save();
                        },
                    )),
            )
    }

    fn toolbar(&self, cx: &Cx) -> Div {
        let c = self.colors;
        let locked = self.busy || self.loading;
        line()
            .w_full()
            .gap_2()
            .flex_shrink_0()
            .child(strong(
                self.t("服务与定时器", "Services & timers"),
                design::HEADING,
                c.text,
            ))
            .child(spacer())
            .child(self.button(
                "system",
                self.t("系统", "System"),
                Some(I::Monitor),
                toggle(self.scope == Scope::System),
                cx,
                |s, _, cx| s.scope(Scope::System, cx),
            ))
            .child(self.button(
                "user",
                self.t("当前用户", "User"),
                None,
                toggle(self.scope == Scope::User),
                cx,
                |s, _, cx| s.scope(Scope::User, cx),
            ))
            .child(self.button(
                "refresh",
                if self.loading {
                    self.t("正在读取…", "Loading…")
                } else {
                    self.t("刷新  F5", "Refresh  F5")
                },
                None,
                if locked {
                    Tone::Disabled
                } else {
                    Tone::Primary
                },
                cx,
                |s, _, cx| {
                    s.message.clear();
                    s.refresh(cx);
                },
            ))
    }

    fn filters(&self, cx: &Cx) -> Div {
        let c = self.colors;
        let mut bar = line().gap_2().w_full().flex_shrink_0();
        for (kind, id, label) in [
            (None, "all", self.t("全部", "All")),
            (Some(Kind::Service), "services", self.t("服务", "Services")),
            (Some(Kind::Timer), "timers", self.t("定时器", "Timers")),
        ] {
            let total = self
                .units
                .iter()
                .filter(|u| kind.is_none_or(|k| u.kind == k))
                .count();
            bar = bar.child(self.button(
                id,
                format!("{label}  {total}"),
                kind.map(kind_icon),
                toggle(self.filter.kind == kind),
                cx,
                move |s, _, cx| {
                    s.filter.kind = kind;
                    s.filter_rows(cx);
                },
            ));
        }
        let failed = self.units.iter().filter(|u| u.active == "failed").count();
        bar.child(self.button(
            "failed",
            format!("{}  {failed}", self.t("仅失败", "Failed only")),
            Some(I::CircleAlert),
            toggle(self.filter.failed),
            cx,
            |s, _, cx| {
                s.filter.failed = !s.filter.failed;
                s.filter_rows(cx);
            },
        ))
        .child(spacer())
        .child(
            line()
                .w(px(305.))
                .h(px(design::SEARCH_HEIGHT))
                .rounded(px(design::RADIUS_CONTROL))
                .border_1()
                .border_color(c.line)
                .bg(c.surface)
                .child(
                    Input::new(&self.search)
                        .appearance(false)
                        .cleanable(true)
                        .prefix(icon(I::Search, 16., c.muted))
                        .suffix(text("Ctrl+F", design::CAPTION, c.muted).whitespace_nowrap()),
                ),
        )
    }

    fn state_color(&self, unit: &Unit) -> Hsla {
        let c = self.colors;
        match unit.active.as_str() {
            "active" => c.good,
            "failed" => c.bad,
            "activating" | "deactivating" | "reloading" => c.warn,
            _ if unit.load == "unloaded" => c.subtle,
            _ => c.muted,
        }
    }

    fn state_label(&self, unit: &Unit) -> String {
        match unit.active.as_str() {
            "unknown" if unit.load == "unloaded" => self.t("未加载", "Unloaded").into(),
            "unknown" => self.t("未知", "Unknown").into(),
            _ => unit.active.clone(),
        }
    }

    fn row(&self, position: usize, cx: &Cx) -> Stateful<Div> {
        let id = self.rows[position];
        let unit = &self.units[id];
        let c = self.colors;
        let active = self.selected == Some(id);
        let color = if active {
            c.accent
        } else if unit.kind == Kind::Timer {
            c.violet
        } else {
            c.text
        };
        let secondary = if unit.kind == Kind::Timer && unit.next.is_some() {
            format!(
                "{}  {}",
                self.t("下次", "Next"),
                timestamp(unit.next, "%F %T")
            )
        } else if unit.description.is_empty() {
            unit.enabled.clone()
        } else {
            unit.description.clone()
        };
        line()
            .id(("unit", id))
            .w_full()
            .h(px(design::ROW_HEIGHT))
            .px_3()
            .gap_3()
            .cursor_pointer()
            .when(active, |s| s.bg(c.tint))
            .when(!active, |s| s.hover(move |s| s.bg(c.hover)))
            .child(icon(kind_icon(unit.kind), 18., color))
            .child(
                stack()
                    .flex_1()
                    .child(
                        c.matched_text(unit.name.clone(), &self.filter.query, design::BODY, color)
                            .truncate(),
                    )
                    .child(
                        c.matched_text(secondary, &self.filter.query, design::CAPTION, c.muted)
                            .truncate(),
                    ),
            )
            .child(pill(self.state_label(unit), self.state_color(unit)))
            .on_click(cx.listener(move |s, _, w, cx| {
                s.focus.focus(w, cx);
                s.select(Some(id), cx);
            }))
    }

    fn listing(&self, cx: &Cx) -> Div {
        let c = self.colors;
        let table = self.frame().flex_1().child(
            line()
                .h(px(39.))
                .px_3()
                .flex_shrink_0()
                .bg(c.nav)
                .border_b_1()
                .border_color(c.line)
                .child(strong(
                    self.t("单元名称", "Unit name"),
                    design::CONTROL_FONT_SIZE,
                    c.muted,
                ))
                .child(spacer())
                .child(strong(
                    self.t("状态", "State"),
                    design::CONTROL_FONT_SIZE,
                    c.muted,
                )),
        );
        if self.rows.is_empty() {
            let note = if self.loading {
                self.t("读取中…", "Loading…")
            } else if !self.warning.is_empty() && self.units.is_empty() {
                self.t(
                    "无法读取 systemd，检查右侧提示。",
                    "Cannot read systemd. See the details panel.",
                )
            } else {
                self.t("没有匹配项", "No matching units")
            };
            return table.child(stack().flex_1().justify_center().items_center().child(text(
                note,
                design::BODY,
                c.muted,
            )));
        }
        table.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list(
                        "units",
                        self.rows.len(),
                        cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                            range.map(|i| s.row(i, cx)).collect::<Vec<_>>()
                        }),
                    )
                    .track_scroll(&self.scroll)
                    .size_full(),
                )
                .child(Scrollbar::vertical(&self.scroll).viewport_from_layout()),
        )
    }

    fn action_label(&self, action: Action) -> &'static str {
        match action {
            Action::Start => self.t("启动", "Start"),
            Action::Stop => self.t("停止", "Stop"),
            Action::Restart => self.t("重启", "Restart"),
            Action::Enable => self.t("启用", "Enable"),
            Action::Disable => self.t("禁用", "Disable"),
        }
    }

    fn commands(&self, unit: &Unit, cx: &Cx) -> Div {
        let mut toolbar = line().gap_2().flex_shrink_0();
        if unit.name.ends_with("@.service")
            || unit.name.ends_with("@.timer")
            || matches!(unit.enabled.as_str(), "alias" | "masked" | "masked-runtime")
            || !matches!(unit.load.as_str(), "loaded" | "unloaded")
        {
            return toolbar.child(text(
                self.t("此单元仅供查看", "Read-only unit"),
                design::BODY,
                self.colors.subtle,
            ));
        }
        let active = matches!(unit.active.as_str(), "active" | "activating" | "reloading");
        let mut actions = vec![if active { Action::Stop } else { Action::Start }];
        if active {
            actions.push(Action::Restart);
        }
        match unit.enabled.as_str() {
            "enabled" => actions.push(Action::Disable),
            "disabled" => actions.push(Action::Enable),
            _ => {}
        }
        for action in actions {
            let (id, icon) = match action {
                Action::Start => ("start", I::CirclePlay),
                Action::Stop => ("stop", I::CircleStop),
                Action::Restart => ("restart", I::ListRestart),
                Action::Enable => ("enable", I::CircleCheck),
                Action::Disable => ("disable", I::CircleDashed),
            };
            let tone = if self.loading || self.busy {
                Tone::Disabled
            } else if action == Action::Stop {
                Tone::Danger
            } else {
                Tone::Normal
            };
            let name = unit.name.clone();
            let scope = self.scope;
            toolbar = toolbar.child(self.button(
                id,
                self.action_label(action),
                Some(icon),
                tone,
                cx,
                move |s, w, cx| {
                    s.focus.focus(w, cx);
                    s.confirmation = Some(Change {
                        scope,
                        name: name.clone(),
                        action,
                    });
                },
            ));
        }
        toolbar
    }

    fn inspector(&self, width: f32, cx: &Cx) -> Div {
        let c = self.colors;
        let mut body = stack().gap_3().px_4().py_4();
        if !self.message.is_empty() {
            body = body.child(
                text(self.message.clone(), design::CONTROL_FONT_SIZE, c.text)
                    .p_2()
                    .rounded(px(design::RADIUS_CONTROL))
                    .bg(c.tint)
                    .flex_shrink_0(),
            );
        }
        if !self.warning.is_empty() {
            body = body.child(
                text(self.warning.clone(), design::CONTROL_FONT_SIZE, c.warn)
                    .p_2()
                    .rounded(px(design::RADIUS_CONTROL))
                    .bg(c.warn.alpha(0.09))
                    .flex_shrink_0(),
            );
        }
        if let Some(unit) = self.selected_unit() {
            body = body
                .child(
                    line()
                        .gap_2()
                        .flex_shrink_0()
                        .child(icon(kind_icon(unit.kind), 18., c.accent))
                        .child(strong(unit.name.clone(), 16., c.text).truncate().flex_1()),
                )
                .when(!unit.description.is_empty(), |v| {
                    v.child(text(unit.description.clone(), design::BODY, c.muted).flex_shrink_0())
                })
                .child(self.commands(unit, cx));
            let mut fields = vec![
                (
                    self.t("运行状态", "State"),
                    format!("{} · {}", self.state_label(unit), unit.sub),
                ),
                (self.t("单元文件", "Unit file"), unit.enabled.clone()),
                (self.t("加载状态", "Load state"), unit.load.clone()),
            ];
            if unit.kind == Kind::Timer {
                fields.extend([
                    (
                        self.t("下次触发", "Next trigger"),
                        timestamp(unit.next, "%F %T"),
                    ),
                    (
                        self.t("上次触发", "Last trigger"),
                        timestamp(unit.last, "%F %T"),
                    ),
                ]);
                if !unit.triggers.is_empty() {
                    fields.push((self.t("触发单元", "Triggers"), unit.triggers.join(", ")));
                }
            }
            let mut info = stack()
                .flex_shrink_0()
                .gap_2()
                .p_3()
                .bg(c.nav)
                .rounded(px(design::RADIUS_CONTROL));
            for (label, value) in fields {
                info = info.child(
                    line()
                        .gap_2()
                        .child(text(label, design::CONTROL_FONT_SIZE, c.muted))
                        .child(spacer())
                        .child(text(value, design::CONTROL_FONT_SIZE, c.text).truncate()),
                );
            }
            body = body.child(info).child(
                strong(self.t("单元详情", "Unit details"), design::BODY, c.text).flex_shrink_0(),
            );
            if let Some(detail) = self.detail.as_ref() {
                for item in detail.lines() {
                    body = body.child(if let Some((key, value)) = item.split_once('=') {
                        stack()
                            .flex_shrink_0()
                            .child(text(key.to_string(), design::CAPTION, c.subtle))
                            .child(text(value.to_string(), design::CONTROL_FONT_SIZE, c.text))
                    } else {
                        text(item.to_string(), design::CONTROL_FONT_SIZE, c.muted).flex_shrink_0()
                    });
                }
            } else {
                body = body.child(text(self.t("读取中…", "Loading…"), design::BODY, c.muted));
            }
        } else if self.warning.is_empty() {
            body = body.child(text(
                self.t("选择单元查看详情", "Select a unit to see details"),
                design::BODY,
                c.muted,
            ));
        }
        self.frame().w(px(width)).flex_shrink_0().child(
            // The scrollbar owns the offset. A new selection must start at its title.
            body.overflow_y_scrollbar()
                .id(("inspector", self.detail_generation)),
        )
    }

    fn confirmation(&self, change: &Change, cx: &Cx) -> Div {
        let c = self.colors;
        let title = format!("{}  {}", self.action_label(change.action), change.name);
        let scope = match change.scope {
            Scope::User => self.t("当前用户 · systemd", "Current user · systemd"),
            Scope::System => self.t("系统 · 影响所有用户", "System · affects all users"),
        };
        let explanation = match change.action {
            Action::Enable | Action::Disable => self.t(
                "更改单元的启用状态。关联单元也可能受影响。本次操作不会立即启动或停止单元。",
                "Change enablement, including any linked units. This does not start or stop the unit now."),
            Action::Start => self.t("启动此单元，systemd 也可能启动相关依赖。", "Start this unit. systemd may also start its dependencies."),
            Action::Stop | Action::Restart => self.t(
                "操作可能中断正在进行的工作，也可能影响依赖此单元的服务。",
                "This may interrupt ongoing work and affect dependent services."),
        };
        stack()
            .absolute()
            .inset_0()
            .occlude()
            .bg(gpui::rgba(0x0e15256b))
            .items_center()
            .justify_center()
            .child(
                self.frame()
                    .w(px(467.))
                    .p_5()
                    .gap_3()
                    .child(strong(title, 17., c.text))
                    .child(text(scope, design::BODY, c.accent))
                    .child(text(explanation, design::BODY, c.muted))
                    .child(text(
                        self.t(
                            "仅使用当前权限，不自动提权。",
                            "Uses your current permissions without elevation.",
                        ),
                        design::CAPTION,
                        c.subtle,
                    ))
                    .child(
                        line()
                            .gap_2()
                            .justify_end()
                            .child(self.button(
                                "cancel",
                                self.t("取消", "Cancel"),
                                None,
                                Tone::Normal,
                                cx,
                                |s, _, _| s.confirmation = None,
                            ))
                            .child(self.button(
                                "confirm",
                                self.t("确认操作", "Confirm"),
                                None,
                                Tone::Primary,
                                cx,
                                |s, _, cx| s.confirm(cx),
                            )),
                    ),
            )
    }
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let c = self.colors;
        let viewport = window.viewport_size();
        let layout = design::layout(
            viewport.width.into(),
            viewport.height.into(),
            self.prefs.language == Language::En,
        );
        let spacing = design::page_spacing(layout.compact, layout.short);
        let inspector_width = (f32::from(viewport.width) * 0.36).clamp(354., 465.);
        let status = if self.busy {
            self.t("正在执行操作，请稍候…", "Applying change…")
                .to_string()
        } else if self.loading {
            self.t("正在读取 systemd…", "Reading systemd…").to_string()
        } else {
            format!(
                "{} {}  ·  {}",
                self.rows.len(),
                self.t("项", "units"),
                timestamp(self.updated, "%T")
            )
        };
        stack()
            .size_full()
            .relative()
            .bg(c.bg)
            .text_color(c.text)
            .text_size(px(design::BODY))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .child(self.header(cx))
            .child(
                stack()
                    .flex_1()
                    .px(px(spacing.side))
                    .pt(px(spacing.top))
                    .pb(px(design::PAGE_PADDING_BOTTOM))
                    .gap(px(spacing.gap))
                    .child(self.toolbar(cx))
                    .child(self.filters(cx))
                    .child(
                        line()
                            .items_stretch()
                            .flex_1()
                            .min_h_0()
                            .gap_3()
                            .child(self.listing(cx))
                            .child(self.inspector(inspector_width, cx)),
                    ),
            )
            .child(
                line()
                    .h(px(design::FOOTER_HEIGHT))
                    .flex_shrink_0()
                    .px(px(spacing.side))
                    .border_t_1()
                    .border_color(c.line)
                    .gap_2()
                    .child(dot(if self.warning.is_empty() {
                        c.good
                    } else {
                        c.warn
                    }))
                    .child(text(status, design::CAPTION, c.muted))
                    .child(spacer())
                    .child(text(
                        concat!("WinOrdo  ", env!("CARGO_PKG_VERSION"), "  ·  Linux"),
                        design::CAPTION,
                        c.muted,
                    )),
            )
            .when_some(self.confirmation.as_ref(), |s, change| {
                s.child(self.confirmation(change, cx))
            })
    }
}
