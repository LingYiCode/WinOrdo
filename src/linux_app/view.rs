use super::*;
use gpui::{Hsla, SharedString, Stateful, rgb, uniform_list};
use gpui_kit::{
    assets::IconName as I,
    base::FocusTrapElement,
    component::{
        input::Input,
        kbd::Kbd,
        scroll::{ScrollableElement, Scrollbar},
        tooltip::Tooltip,
    },
};
use winordo::model::timestamp;

gpui_kit::assets::icon_assets!(
    Icons,
    [
        Server,
        Timer,
        Monitor,
        UserRound,
        RefreshCw,
        Moon,
        Sun,
        X,
        CircleAlert,
        CirclePlay,
        CircleStop,
        CircleCheck,
        Info,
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
    Quiet,
    Selected,
    Primary,
    Danger,
    Disabled,
}

fn accessible_button(button: Stateful<Div>, tone: Tone) -> impl IntoElement {
    use gpui_kit::base::A11yDisabledExt;
    button.a11y_disabled(tone == Tone::Disabled)
}

fn backdrop() -> Div {
    stack()
        .absolute()
        .inset_0()
        .occlude()
        .bg(gpui::rgba(0x0e15256b))
}

fn kind_icon(kind: Kind) -> I {
    match kind {
        Kind::Service => I::Server,
        Kind::Timer => I::Timer,
    }
}

// Render in Tab order. Stop must never replace Start under the pointer after a refresh.
fn unit_actions(active: &str, enabled: &str) -> Vec<Action> {
    let running = matches!(active, "active" | "activating" | "reloading");
    let mut actions = vec![if running {
        Action::Restart
    } else {
        Action::Start
    }];
    match enabled {
        "enabled" => actions.push(Action::Disable),
        "disabled" => actions.push(Action::Enable),
        _ => {}
    }
    if running {
        actions.push(Action::Stop);
    }
    actions
}

fn clipped_unit_name<'a>(
    name: &'a str,
    width: gpui::Pixels,
    wrapper: &mut gpui::LineWrapper,
) -> Option<&'a str> {
    let hidden = wrapper.truncation_range(name, width, "…", gpui::TruncateFrom::Middle)?;
    // Middle truncation reserves just a third of the line for the suffix.
    // When the type would crowd out the instance, the icon still identifies it.
    if let Some((stem, "service" | "timer")) = name.rsplit_once('.')
        && hidden.end > stem.rfind(['-', '@', '_', '.']).map_or(0, |i| i + 1)
    {
        return Some(stem);
    }
    Some(name)
}

fn unit_tooltip(hint: String) -> Tooltip {
    Tooltip::element(move |w, _| {
        div()
            .max_w((w.viewport_size().width - px(48.)).clamp(px(80.), px(380.)))
            .whitespace_normal()
            .child(hint.clone())
    })
}

// Only hide values already shown in the header or summary. A different Id
// can be a resolved alias, and systemd may have changed since the last scan.
pub(super) fn repeated_field(unit: &Unit, key: &str, value: &str) -> bool {
    let same_time = |time: Option<i64>| {
        time.and_then(|t| chrono::DateTime::from_timestamp(t, 0))
            .is_some_and(|date| date.format("%a %F %T UTC").to_string() == value)
    };
    match key {
        "Id" | "Names" => unit.name == value,
        "Description" => unit.description == value,
        "LoadState" => unit.load == value,
        "ActiveState" => unit.active == value,
        "SubState" => unit.sub == value,
        "UnitFileState" => unit.enabled == value,
        "Triggers" | "Unit" if unit.kind == Kind::Timer => unit.triggers.join(" ") == value,
        "LastTriggerUSec" => same_time(unit.last),
        "NextElapseUSecRealtime" => same_time(unit.next),
        _ => false,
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
            Tone::Selected => (c.surface, c.accent, c.line, c.surface),
            Tone::Quiet => (c.surface.alpha(0.), c.muted, c.line.alpha(0.), c.hover),
            Tone::Normal => (c.surface, c.text, c.line, c.hover),
            Tone::Disabled => (c.bg, c.subtle, c.line, c.bg),
        };
        let label: SharedString = label.into();
        line()
            .id(id)
            .role(gpui::Role::Button)
            .aria_label(label.clone())
            .relative()
            .flex_shrink_0()
            .justify_center()
            .h(px(design::CONTROL_HEIGHT))
            .px(px(design::BUTTON_PADDING_X))
            .gap(px(design::BUTTON_GAP))
            .rounded(px(design::RADIUS_CONTROL))
            .bg(bg)
            .border_1()
            .border_color(border)
            // Keep the focus handle during refresh, but skip unavailable buttons in Tab order.
            // The confirmation dialog supplies its own handles and default focus.
            .when(self.confirmation.is_none(), |s| {
                s.focusable()
                    .tab_stop(tone != Tone::Disabled)
                    .focus_visible(|el| el.border_color(c.text))
            })
            .when(tone == Tone::Disabled, |s| {
                s.aria_description(self.t("暂不可用", "Unavailable"))
            })
            .when(tone != Tone::Disabled, |s| {
                s.cursor_pointer()
                    .on_hover(cx.listener(move |s, inside: &bool, _, cx| {
                        if *inside {
                            s.hot_button = Some(id);
                        } else if s.hot_button == Some(id) {
                            s.hot_button = None;
                        }
                        cx.notify();
                    }))
                    .active(move |s| s.bg(hover).border_color(fg.alpha(0.45)).opacity(0.87))
                    .child(feedback::ButtonTint {
                        color: hover,
                        hot: self.hot_button == Some(id),
                    })
                    .on_click(cx.listener(move |s, _, window, cx| {
                        cx.stop_propagation();
                        click(s, window, cx);
                        cx.notify();
                    }))
            })
            .when_some(symbol, |s, glyph| {
                s.child(icon(glyph, design::BUTTON_ICON_SIZE, fg))
            })
            .when(!label.is_empty(), |s| {
                s.child(text(label, design::CONTROL_FONT_SIZE, fg).whitespace_nowrap())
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
        let (theme, symbol) = match self.prefs.theme {
            Theme::System => (self.t("跟随系统", "System theme"), I::Monitor),
            Theme::Light => (self.t("浅色", "Light"), I::Sun),
            Theme::Dark => (self.t("深色", "Dark"), I::Moon),
        };
        // Reserve the longest label so cycling themes keeps the icon under the pointer.
        let theme_width = match self.prefs.language {
            Language::Zh => 104.,
            Language::En => 148.,
        };
        let label = self.t("设置", "Settings");
        let hint = self.t("设置 · 主题和语言", "Settings · Theme and language");
        let settings = line()
            .id("header-settings")
            .role(gpui::Role::Group)
            .aria_label(label)
            .flex_shrink_0()
            .gap_2()
            .child(text(label, design::CONTROL_FONT_SIZE, c.subtle))
            .child(div().w(px(1.)).h(px(16.)).bg(c.line))
            .child(
                self.button("theme", theme, Some(symbol), Tone::Quiet, cx, |s, w, cx| {
                    s.prefs.theme = match s.prefs.theme {
                        Theme::System => Theme::Dark,
                        Theme::Dark => Theme::Light,
                        Theme::Light => Theme::System,
                    };
                    s.theme(w, cx);
                    s.save();
                })
                .aria_description(self.t("切换主题", "Change theme"))
                .aria_keyshortcuts("Ctrl+,")
                .when(self.confirmation.is_none(), |button| {
                    button.track_focus(&self.theme_focus)
                })
                .tooltip(move |w, cx| {
                    Tooltip::new(hint)
                        .key_binding(Some(Kbd::label("Ctrl+,")))
                        .build(w, cx)
                })
                .w(px(theme_width))
                .justify_start(),
            )
            .child(
                self.button(
                    "language",
                    self.t("English", "简体中文"),
                    None,
                    Tone::Quiet,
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
                )
                .aria_description(self.t("切换至英语", "Switch to Simplified Chinese")),
            );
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
                    .child(settings),
            )
    }

    fn toolbar(&self, cx: &Cx) -> Div {
        let c = self.colors;
        let mut scopes = line()
            .p(px(2.))
            .rounded(px(design::RADIUS_CONTROL + 2.))
            .bg(c.line.alpha(0.52));
        for (scope, id, label, glyph) in [
            (
                Scope::System,
                "system",
                self.t("系统", "System"),
                I::Monitor,
            ),
            (
                Scope::User,
                "user",
                self.t("当前用户", "Current user"),
                I::UserRound,
            ),
        ] {
            let tone = if scope == self.scope {
                Tone::Selected
            } else if self.busy {
                Tone::Disabled
            } else {
                Tone::Quiet
            };
            scopes = scopes.child(
                self.button(id, label, Some(glyph), tone, cx, move |s, w, cx| {
                    if !w.last_input_was_keyboard() {
                        s.focus.focus(w, cx);
                    }
                    s.scope(scope, cx);
                })
                .aria_toggled((self.scope == scope).into())
                .map(|button| accessible_button(button, tone)),
            );
        }
        let refresh_tone = if self.busy || self.loading {
            Tone::Disabled
        } else {
            Tone::Normal
        };
        line()
            .w_full()
            .gap_3()
            .flex_shrink_0()
            .child(strong(
                self.t("服务与定时器", "Services & timers"),
                design::HEADING,
                c.text,
            ))
            .child(spacer())
            .child(scopes)
            .child(
                self.button(
                    "refresh",
                    if self.loading {
                        self.t("正在读取…", "Loading…")
                    } else {
                        self.t("刷新  F5", "Refresh  F5")
                    },
                    Some(I::RefreshCw),
                    refresh_tone,
                    cx,
                    |s, _, cx| {
                        if s.loading || s.busy || s.confirmation.is_some() {
                            return;
                        }
                        s.feedback = None;
                        s.refresh(cx);
                    },
                )
                .aria_keyshortcuts("F5")
                .map(|button| accessible_button(button, refresh_tone)),
            )
    }

    fn filters(&self, window: &Window, cx: &Cx) -> Div {
        let c = self.colors;
        let r = &self.results;
        let mut bar = line().gap_2().w_full().flex_shrink_0();
        for (kind, id, label, count) in [
            (None, "all", self.t("全部", "All"), r.services + r.timers),
            (
                Some(Kind::Service),
                "services",
                self.t("服务", "Services"),
                r.services,
            ),
            (
                Some(Kind::Timer),
                "timers",
                self.t("定时器", "Timers"),
                r.timers,
            ),
        ] {
            let active = self.filter.kind == kind;
            let ink = if active { c.accent } else { c.muted };
            bar = bar.child(
                line()
                    .id(id)
                    .role(gpui::Role::Button)
                    .aria_label(format!("{label} {count}"))
                    .aria_toggled(active.into())
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(|el| el.bg(c.tint).border_color(c.text))
                    .h(px(design::SEARCH_HEIGHT))
                    .flex_shrink_0()
                    .gap(px(6.))
                    .px_2()
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(if active { c.accent } else { c.bg.alpha(0.) })
                    .hover(move |el| el.bg(c.hover))
                    .active(|el| el.opacity(0.75))
                    .child(strong(label, design::CONTROL_FONT_SIZE, ink))
                    .child(
                        text(count.to_string(), design::CAPTION, ink)
                            .font_features(design::tabular()),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        if !w.last_input_was_keyboard() {
                            s.focus.focus(w, cx);
                        }
                        if s.filter.kind != kind {
                            s.filter.kind = kind;
                            s.filter_rows(cx);
                        }
                    })),
            );
        }
        let editing = self.search.focus_handle(cx).is_focused(window);
        bar.child(div().h(px(17.)).w(px(1.)).bg(c.line))
            .child(
                self.button(
                    "failed",
                    format!("{}  {}", self.t("仅失败", "Failed only"), r.failed),
                    Some(I::CircleAlert),
                    if self.filter.failed {
                        Tone::Danger
                    } else {
                        Tone::Quiet
                    },
                    cx,
                    |s, w, cx| {
                        if !w.last_input_was_keyboard() {
                            s.focus.focus(w, cx);
                        }
                        s.filter.failed = !s.filter.failed;
                        s.filter_rows(cx);
                    },
                )
                .aria_toggled(self.filter.failed.into()),
            )
            .child(spacer())
            .child(
                line()
                    .w(px(300.))
                    .h(px(design::SEARCH_HEIGHT))
                    .rounded(px(design::RADIUS_CONTROL))
                    .border_1()
                    .border_color(if editing { c.accent } else { c.line })
                    .bg(c.surface)
                    .child(
                        Input::new(&self.search)
                            .appearance(false)
                            .cleanable(true)
                            .prefix(icon(I::Search, 16., c.muted))
                            .when(!editing && self.filter.query.is_empty(), |input| {
                                input.suffix(
                                    text("Ctrl+F", design::CAPTION, c.subtle).whitespace_nowrap(),
                                )
                            }),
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
            "active" => self.t("已激活", "Active").into(),
            "inactive" => self.t("未激活", "Inactive").into(),
            "failed" => self.t("失败", "Failed").into(),
            "activating" => self.t("启动中", "Starting").into(),
            "deactivating" => self.t("停止中", "Stopping").into(),
            "reloading" => self.t("重新加载中", "Reloading").into(),
            "unknown" if unit.load == "unloaded" => self.t("未加载", "Unloaded").into(),
            "unknown" => self.t("未知", "Unknown").into(),
            _ => unit.active.clone(),
        }
    }

    fn row(
        &self,
        position: usize,
        short: bool,
        compact: Option<&mut (gpui::Pixels, gpui::LineWrapperHandle)>,
        cx: &Cx,
    ) -> Stateful<Div> {
        let id = self.results.rows[position];
        let unit = &self.units[id];
        let c = self.colors;
        let active = self.selected == Some(id);
        let color = if active { c.accent } else { c.text };
        let glyph = if active {
            c.accent
        } else if unit.kind == Kind::Timer {
            c.violet
        } else {
            c.subtle
        };
        let state = self.state_color(unit);
        let secondary = if unit.kind == Kind::Timer
            && unit.next.is_some()
            && (self.filter.query.is_empty() || unit.description.is_empty())
        {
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
        let state = line()
            .gap(px(6.))
            .flex_shrink_0()
            .child(dot(state))
            .child(text(self.state_label(unit), design::CAPTION, state));
        let description = c
            .matched_text(secondary, &self.filter.query, design::CAPTION, c.muted)
            .truncate();
        let narrow = compact.is_some();
        let clipped =
            compact.and_then(|(width, wrapper)| clipped_unit_name(&unit.name, *width, wrapper));
        let name = clipped.unwrap_or(&unit.name);
        let title = truncate_identifier(
            c.matched_text(name.to_owned(), &self.filter.query, design::BODY, color)
                .when(active, |el| el.font_weight(gpui::FontWeight::SEMIBOLD)),
        );
        let labels = stack().flex_1().child(title);
        line()
            .id(("unit", id))
            .relative()
            .w_full()
            .h(px(if short {
                design::ROW_DENSE
            } else {
                design::ROW_HEIGHT
            }))
            .px_3()
            .gap_3()
            .cursor_pointer()
            .when(active, |s| {
                s.bg(c.tint).child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(7.))
                        .bottom(px(7.))
                        .w(px(3.))
                        .rounded_full()
                        .bg(c.accent),
                )
            })
            .when(!active, |s| s.hover(move |s| s.bg(c.hover)))
            .active(|s| s.bg(c.highlight))
            .child(icon(kind_icon(unit.kind), 17., glyph))
            .map(|row| {
                if narrow {
                    row.child(labels.child(line().gap_2().child(description.flex_1()).child(state)))
                        .when(clipped.is_some(), |row| {
                            let hint = unit.name.clone();
                            row.tooltip(move |w, cx| unit_tooltip(hint.clone()).build(w, cx))
                        })
                } else {
                    row.child(labels.child(description)).child(state)
                }
            })
            .on_click(cx.listener(move |s, _, w, cx| {
                s.focus.focus(w, cx);
                s.select(Some(id), cx);
            }))
    }

    fn listing(&self, short: bool, compact_width: Option<gpui::Pixels>, cx: &Cx) -> Div {
        let c = self.colors;
        let table = self.frame().flex_1().child(
            line()
                .h(px(34.))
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
        if self.results.rows.is_empty() {
            let note = if self.loading {
                self.t("读取中…", "Loading…")
            } else if !self.warning.is_empty() && self.units.is_empty() {
                self.t(
                    "无法读取 systemd，检查右侧提示。",
                    "Cannot read systemd. See the details panel.",
                )
            } else if self.filter.failed && self.filter.query.is_empty() {
                self.t("当前范围内没有匹配的失败项", "No failed units in this view")
            } else {
                self.t("没有匹配项", "No matching units")
            };
            return table.child(
                stack()
                    .flex_1()
                    .justify_center()
                    .items_center()
                    .gap_3()
                    .child(text(note, design::BODY, c.muted))
                    .when(
                        !self.loading && !self.units.is_empty() && self.filter != Filter::default(),
                        |s| {
                            s.child(self.button(
                                "reset",
                                self.t("清除筛选", "Clear filters"),
                                None,
                                Tone::Normal,
                                cx,
                                Self::reset_filters,
                            ))
                        },
                    ),
            );
        }
        table.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(
                    uniform_list(
                        "units",
                        self.results.rows.len(),
                        cx.processor(move |s, range: std::ops::Range<usize>, w, cx| {
                            let mut compact = compact_width.map(|width| {
                                let mut font = w.text_style().font();
                                font.weight = gpui::FontWeight::SEMIBOLD;
                                (width, w.text_system().line_wrapper(font, px(design::BODY)))
                            });
                            range
                                .map(|i| s.row(i, short, compact.as_mut(), cx))
                                .collect::<Vec<_>>()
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
        if unit.name.ends_with("@.service")
            || unit.name.ends_with("@.timer")
            || matches!(unit.enabled.as_str(), "alias" | "masked" | "masked-runtime")
            || !matches!(unit.load.as_str(), "loaded" | "unloaded")
        {
            return line().flex_shrink_0().child(text(
                self.t("此单元仅供查看", "Read-only unit"),
                design::BODY,
                self.colors.subtle,
            ));
        }
        let actions = unit_actions(&unit.active, &unit.enabled);
        // A lone Start occupies the same left slot as Restart in a full row.
        let mut toolbar = div()
            .grid()
            .grid_cols(if actions.len() == 2 { 2 } else { 3 })
            .w_full()
            .flex_shrink_0()
            .gap(px(design::BUTTON_GAP));
        for action in actions {
            let (id, icon) = match action {
                Action::Start => ("start", I::CirclePlay),
                Action::Stop => ("stop", I::CircleStop),
                Action::Restart => ("restart", I::RotateCw),
                Action::Enable => ("enable", I::CircleCheck),
                Action::Disable => ("disable", I::Ban),
            };
            let tone = if self.loading || self.busy {
                Tone::Disabled
            } else if action == Action::Stop {
                Tone::Danger
            } else if action == Action::Start {
                Tone::Primary
            } else {
                Tone::Normal
            };
            let name = unit.name.clone();
            let scope = self.scope;
            let kind = unit.kind;
            let button = self.button(
                id,
                self.action_label(action),
                Some(icon),
                tone,
                cx,
                move |s, w, cx| {
                    if s.about_return.is_some() {
                        return;
                    }
                    s.cancel_focus.focus(w, cx);
                    s.confirmation_scroll = gpui::ScrollHandle::new();
                    s.confirmation = Some(Change {
                        scope,
                        kind,
                        name: name.clone(),
                        action,
                    });
                },
            );
            toolbar = toolbar.child(accessible_button(button, tone));
        }
        toolbar
    }

    fn property(&self, label: &str, value: impl Into<SharedString>) -> Div {
        let c = self.colors;
        line()
            .items_start()
            .flex_shrink_0()
            .gap_2()
            .child(
                text(label.to_owned(), design::CONTROL_FONT_SIZE, c.muted)
                    .w(px(101.))
                    .flex_shrink_0(),
            )
            .child(
                text(value, design::CONTROL_FONT_SIZE, c.text)
                    .font_features(design::tabular())
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal(),
            )
    }

    fn summary(&self, unit: &Unit) -> Div {
        let c = self.colors;
        let state = if unit.sub == unit.active || unit.sub == "unknown" {
            unit.active.clone()
        } else {
            format!("{} · {}", unit.active, unit.sub)
        };
        let mut info = stack()
            .flex_shrink_0()
            .gap_2()
            .child(
                line()
                    .gap_2()
                    .child(
                        text(
                            self.t("运行状态", "State"),
                            design::CONTROL_FONT_SIZE,
                            c.muted,
                        )
                        .w(px(101.))
                        .flex_shrink_0(),
                    )
                    .child(pill(state, self.state_color(unit))),
            )
            .child(self.property(self.t("单元文件", "Unit file"), unit.enabled.clone()))
            .child(self.property(self.t("加载状态", "Load state"), unit.load.clone()));
        if unit.kind == Kind::Timer {
            info = info
                .child(self.property(
                    self.t("下次触发", "Next trigger"),
                    timestamp(unit.next, "%F %T"),
                ))
                .child(self.property(
                    self.t("上次触发", "Last trigger"),
                    timestamp(unit.last, "%F %T"),
                ))
                .when(!unit.triggers.is_empty(), |el| {
                    el.child(
                        self.property(self.t("触发单元", "Triggers"), unit.triggers.join(", ")),
                    )
                });
        }
        info
    }

    fn properties(&self, unit: &Unit) -> Div {
        let c = self.colors;
        let mut fields = stack().flex_shrink_0().gap_2();
        let details = match &self.detail {
            None => {
                return fields.child(text(
                    self.t("正在读取属性…", "Loading properties…"),
                    design::CAPTION,
                    c.subtle,
                ));
            }
            Some(Err(error)) => return fields.child(self.notice(error.clone(), c.warn)),
            Some(Ok(details)) => details,
        };
        let mut heading = false;
        for item in details.lines().filter(|line| !line.is_empty()) {
            let Some((key, value)) = item.split_once('=') else {
                fields = fields.child(text(item.to_owned(), design::CONTROL_FONT_SIZE, c.muted));
                continue;
            };
            if repeated_field(unit, key, value) {
                continue;
            }
            if !heading {
                fields = fields.child(
                    strong(
                        self.t("更多属性", "More properties"),
                        design::CONTROL_FONT_SIZE,
                        c.text,
                    )
                    .border_t_1()
                    .border_color(c.line)
                    .pt_3(),
                );
                heading = true;
            }
            let label = match key {
                "Result" => self.t("执行结果", "Result"),
                "MainPID" => self.t("主进程 ID", "Main PID"),
                "ActiveEnterTimestamp" => self.t("激活时间", "Active since"),
                "StateChangeTimestamp" => self.t("状态变更", "Last change"),
                "FragmentPath" => self.t("文件路径", "File path"),
                "DropInPaths" => self.t("附加配置", "Drop-ins"),
                "Names" => self.t("名称与别名", "Names"),
                "Description" => self.t("描述", "Description"),
                "TriggeredBy" => self.t("触发来源", "Triggered by"),
                "LastTriggerUSec" => self.t("上次触发", "Last trigger"),
                "NextElapseUSecRealtime" => self.t("下次触发", "Next trigger"),
                _ => key,
            };
            fields = fields.child(self.property(label, value.to_owned()));
        }
        fields
    }

    fn notice(&self, message: String, color: Hsla) -> Div {
        text(message, design::CONTROL_FONT_SIZE, color)
            .p_2()
            .rounded(px(design::RADIUS_CONTROL))
            .bg(color.alpha(0.085))
            .flex_shrink_0()
    }

    fn feedback(&self, feedback: &Feedback, cx: &Cx) -> Div {
        let c = self.colors;
        let (change, outcome, error) = match feedback {
            Feedback::Applied(change) => (Some(change), self.t("已完成", "Completed"), None),
            Feedback::Failed(change, error) => (
                Some(change),
                self.t("操作失败", "Action failed"),
                Some(error.as_str()),
            ),
            Feedback::Settings(SettingsIssue::Read) => (
                None,
                self.t("无法读取 config.toml", "Could not read config.toml"),
                Some(self.t("当前使用默认设置。", "Using default settings.")),
            ),
            Feedback::Settings(issue) => (
                None,
                self.t("无法保存偏好", "Preferences not saved"),
                Some(if matches!(issue, SettingsIssue::NoDirectory) {
                    self.t(
                        "找不到配置目录。更改仅在本次运行中生效。",
                        "No configuration directory. Changes apply only to this session.",
                    )
                } else {
                    self.t("无法写入 config.toml。请检查配置目录的写入权限。", "Could not write config.toml. Check write access to the configuration directory.")
                }),
            ),
        };
        let color = if error.is_some() { c.bad } else { c.good };
        let message = match change {
            Some(change) => format!(
                "{outcome} · {}  {}",
                self.action_label(change.action),
                change.name
            ),
            None => outcome.to_string(),
        };
        stack()
            .flex_shrink_0()
            .gap_1()
            .p_2()
            .bg(color.alpha(0.085))
            .rounded(px(design::RADIUS_CONTROL))
            .child(
                line()
                    .gap_2()
                    .child(
                        strong(message, design::CONTROL_FONT_SIZE, color)
                            .flex_1()
                            .min_w_0(),
                    )
                    .child(
                        line()
                            .id("dismiss-feedback")
                            .role(gpui::Role::Button)
                            .aria_label(self.t("关闭操作反馈", "Dismiss feedback"))
                            .focusable()
                            .tab_stop(true)
                            .border_1()
                            .border_color(color.alpha(0.))
                            .focus_visible(|el| el.border_color(c.text))
                            .justify_center()
                            .flex_shrink_0()
                            .size(px(24.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .hover(move |el| el.bg(color.alpha(0.12)))
                            .child(icon(I::X, 15., color))
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.focus.focus(w, cx);
                                s.feedback = None;
                                cx.notify();
                            })),
                    ),
            )
            .when_some(error, |s, error| {
                s.child(text(error.to_owned(), design::CONTROL_FONT_SIZE, c.text))
            })
    }

    fn unit_title(&self, unit: &Unit, cx: &Cx) -> Div {
        let c = self.colors;
        let hint = format!("{}\n{}", unit.name, unit.description);
        let title = stack()
            .id("unit-title")
            .flex_1()
            .gap_1()
            .child(
                line()
                    .gap_2()
                    .child(icon(kind_icon(unit.kind), 17., c.accent))
                    .child(truncate_identifier(strong(unit.name.clone(), 16., c.text)).flex_1()),
            )
            .when(!unit.description.is_empty(), |s| {
                s.child(
                    text(unit.description.clone(), design::CONTROL_FONT_SIZE, c.muted).truncate(),
                )
            })
            .tooltip(move |w, cx| unit_tooltip(hint.clone()).build(w, cx));
        let (glyph, color, label) = if self.copied_unit.is_some() {
            (
                I::CircleCheck,
                c.good,
                self.t("已复制单元名", "Unit name copied"),
            )
        } else {
            (
                I::Copy,
                c.muted,
                self.t("复制完整单元名", "Copy full unit name"),
            )
        };
        let copy = self
            .button("copy-unit", "", None, Tone::Normal, cx, |s, _, cx| {
                s.copy_unit(cx)
            })
            .w(px(design::CONTROL_HEIGHT))
            .px_0()
            .aria_label(label)
            .aria_keyshortcuts("Ctrl+C")
            // Keep the primary action first when tabbing from search.
            .when(self.confirmation.is_none(), |s| s.tab_index(1))
            .tooltip(move |w, cx| Tooltip::new(format!("{label} · Ctrl+C")).build(w, cx))
            .child(icon(glyph, 16., color));
        line().gap_2().child(title).child(copy)
    }

    fn inspector(&self, width: f32, cx: &Cx) -> Div {
        let c = self.colors;
        let mut panel = self.frame().w(px(width)).flex_shrink_0();
        let mut body = stack().flex_none().gap_3().p_4();
        if let Some(feedback) = &self.feedback {
            body = body.child(self.feedback(feedback, cx));
        }
        if !self.warning.is_empty() {
            body = body.child(self.notice(self.warning.clone(), c.warn));
        }
        if let Some(unit) = self.selected_unit() {
            // Keep the target and its actions in view when reading long dependency lists.
            panel = panel.child(
                stack()
                    .flex_shrink_0()
                    .gap_2()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(c.line)
                    .child(self.unit_title(unit, cx))
                    .child(self.commands(unit, cx)),
            );
            body = body.child(self.summary(unit)).child(self.properties(unit));
        } else if self.warning.is_empty() {
            body = body.child(text(
                if self.loading {
                    self.t("正在读取 systemd…", "Reading systemd…")
                } else {
                    self.t("选择单元查看详情", "Select a unit to see details")
                },
                design::BODY,
                c.muted,
            ));
        }
        let details = stack()
            .relative()
            .flex_1()
            .child(
                stack()
                    .id(("inspector", self.detail_generation))
                    .size_full()
                    .overflow_y_scroll()
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.detail_scroll)
                    .child(body),
            )
            .vertical_scrollbar(&self.detail_scroll);
        if let Some(unit) = self.selected_unit() {
            panel.child(feedback::reveal(
                SharedString::from(unit.name.clone()),
                details,
                4.,
            ))
        } else {
            panel.child(details)
        }
    }

    fn version_button(&self, cx: &Cx) -> impl IntoElement {
        let title = self.t("关于 WinOrdo", "About WinOrdo");
        self.button(
            "footer-version",
            format!("{title}  {}", env!("CARGO_PKG_VERSION")),
            Some(I::Info),
            Tone::Quiet,
            cx,
            Self::open_about,
        )
        .h(px(26.))
        .px_2()
        .aria_keyshortcuts("Ctrl+9")
        // Follow the inspector's copy button without changing the search-to-action path.
        .when(self.confirmation.is_none(), |s| s.tab_index(2))
        .tooltip(move |w, cx| {
            Tooltip::new(title)
                .key_binding(Some(Kbd::label("Ctrl+9")))
                .build(w, cx)
        })
    }

    fn about(&self, cx: &Cx) -> Div {
        let c = self.colors;
        let title = self.t("关于 WinOrdo", "About WinOrdo");
        let mut keys = stack()
            .border_t_1()
            .border_color(c.line)
            .pt(px(10.))
            .gap(px(5.))
            .child(strong(
                self.t("常用快捷键", "Keyboard shortcuts"),
                14.,
                c.text,
            ));
        for (label, key) in [
            (self.t("搜索单元", "Search units"), "Ctrl+F"),
            (
                self.t("选择上一项或下一项", "Select previous or next unit"),
                "↑ ↓",
            ),
            (
                self.t(
                    "复制单元名或选中的搜索文字",
                    "Copy unit name or selected search text",
                ),
                "Ctrl+C",
            ),
            (self.t("刷新列表", "Refresh list"), "F5"),
            (title, "Ctrl+9"),
        ] {
            keys = keys.child(
                line()
                    .child(text(label, design::CONTROL_FONT_SIZE, c.text))
                    .child(spacer())
                    .child(Kbd::label(key)),
            );
        }
        let panel = self
            .frame()
            .id("about-panel")
            .role(gpui::Role::Dialog)
            .aria_label(title)
            .w(px(464.))
            .max_w(gpui::relative(0.94))
            .p(px(18.))
            .gap(px(10.))
            .child(
                line()
                    .gap_3()
                    .child(gpui::img("winordo.png").size(px(46.)).rounded(px(11.)))
                    .child(stack().child(strong(title, 19., c.text)).child(text(
                        "Linux · systemd",
                        design::CONTROL_FONT_SIZE,
                        c.muted,
                    )))
                    .child(spacer())
                    .child(strong(
                        concat!("v", env!("CARGO_PKG_VERSION")),
                        design::BODY,
                        c.accent,
                    )),
            )
            .child(line().gap_2().child(Kbd::label("Ctrl+,")).child(text(
                self.t(
                    "定位右上角的主题设置，按 Tab 移到语言。",
                    "Focus theme at top right. Tab moves to language.",
                ),
                design::CONTROL_FONT_SIZE,
                c.muted,
            )))
            .child(keys)
            .child(
                line()
                    .border_t_1()
                    .border_color(c.line)
                    .pt(px(12.))
                    .gap_2()
                    .child(text(self.t("许可证", "License"), design::CAPTION, c.muted))
                    .child(text(env!("CARGO_PKG_LICENSE"), design::CAPTION, c.text))
                    .child(spacer())
                    .child(
                        self.button(
                            "close-about",
                            self.t("关闭", "Close"),
                            None,
                            Tone::Normal,
                            cx,
                            Self::close_about,
                        )
                        .child(Kbd::label("Esc"))
                        .track_focus(&self.cancel_focus)
                        .tab_stop(true)
                        .focus(move |el| el.border_color(c.accent)),
                    ),
            );
        backdrop()
            .items_center()
            .justify_center()
            .child(feedback::reveal("about-entry", panel, 5.))
    }

    fn confirmation(&self, change: &Change, cx: &Cx) -> Div {
        let c = self.colors;
        let action = self.action_label(change.action);
        let label = match change.kind {
            Kind::Service => format!("{action}{}", self.t("服务", " service")),
            Kind::Timer => format!("{action}{}", self.t("定时器", " timer")),
        };
        let title = format!("{label}{}", self.t("？", "?"));
        let scope = match change.scope {
            Scope::User => self.t("当前用户 · systemd", "Current user · systemd"),
            Scope::System => self.t("系统 · 影响所有用户", "System · affects all users"),
        };
        let explanation = match change.action {
            Action::Enable => self.t(
                "持久启用此单元。关联单元也可能被启用，此操作不会立即启动它们。",
                "Enable this unit and any linked units persistently without starting them now."),
            Action::Disable => self.t(
                "取消此单元的持久启用状态。关联单元也可能被禁用，正在运行的单元不会停止。",
                "Disable this unit and any linked units persistently. Running units will keep running."),
            Action::Start => self.t("启动此单元，systemd 也可能启动相关依赖。", "Start this unit. systemd may also start its dependencies."),
            Action::Stop | Action::Restart => self.t(
                "操作可能中断正在进行的工作，也可能影响依赖此单元的服务。",
                "This may interrupt ongoing work and affect dependent services."),
        };
        // Keep wrapped unit names at their natural height. Only the body may
        // shrink, so a short window never moves the two confirmation buttons.
        let body = stack()
            .flex_shrink_0()
            .gap_3()
            .pr_2()
            .child(
                stack()
                    .flex_shrink_0()
                    .p_3()
                    .gap_1()
                    .rounded(px(design::RADIUS_CONTROL))
                    .bg(c.nav)
                    .child(text(scope, design::CONTROL_FONT_SIZE, c.accent))
                    .child(strong(change.name.clone(), design::BODY, c.text).whitespace_normal()),
            )
            .child(text(explanation, design::BODY, c.muted))
            .child(text(
                self.t(
                    "仅使用当前权限，不自动提权。",
                    "Uses your current permissions without elevation.",
                ),
                design::CAPTION,
                c.subtle,
            ));
        backdrop()
            .items_center()
            .justify_center()
            .child(feedback::reveal(
                "confirm-entry",
                self.frame()
                    .w(px(if change.name.len() > 128 { 576. } else { 467. }))
                    .max_w(gpui::relative(0.94))
                    .max_h(gpui::relative(0.94))
                    .p_5()
                    .gap_3()
                    .child(strong(title, 17., c.text).flex_shrink_0())
                    .child(
                        stack()
                            .relative()
                            .child(
                                stack()
                                    .id("confirmation-body")
                                    .overflow_y_scroll()
                                    .track_scroll(&self.confirmation_scroll)
                                    .child(body),
                            )
                            .vertical_scrollbar(&self.confirmation_scroll),
                    )
                    .child(
                        line()
                            .flex_shrink_0()
                            .gap_2()
                            .justify_end()
                            .child(
                                self.button(
                                    "cancel",
                                    self.t("取消", "Cancel"),
                                    None,
                                    Tone::Normal,
                                    cx,
                                    Self::cancel,
                                )
                                .track_focus(&self.cancel_focus)
                                .tab_stop(true)
                                .focus(move |el| el.border_color(c.accent)),
                            )
                            .child(
                                self.button(
                                    "confirm",
                                    label,
                                    None,
                                    if matches!(change.action, Action::Stop | Action::Disable) {
                                        Tone::Danger
                                    } else {
                                        Tone::Primary
                                    },
                                    cx,
                                    Self::confirm,
                                )
                                .track_focus(&self.confirm_focus)
                                .tab_stop(true)
                                .focus(move |el| el.border_color(c.text)),
                            ),
                    ),
                5.,
            ))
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
        // Below the usual minimum width the state shares the description line.
        // Deduct panel borders, icon, both gaps and row padding from the title.
        let compact_width = (viewport.width < px(820.)).then(|| {
            viewport.width
                - px(2. * spacing.side + inspector_width + 2. + 17.)
                - window.rem_size() * 3.
        });
        let status = if self.busy {
            self.t("正在执行操作，请稍候…", "Applying change…")
                .to_string()
        } else if self.loading {
            self.t("正在读取 systemd…", "Reading systemd…").to_string()
        } else {
            let count = self.results.rows.len();
            let total = self.units.len();
            let count = if count == total {
                total.to_string()
            } else {
                format!("{count} / {total}")
            };
            match self.updated {
                Some(at) => format!(
                    "{} {}   ·   {} {}",
                    count,
                    self.t("项", "units"),
                    self.t("刷新于", "Updated"),
                    timestamp(Some(at), "%T")
                ),
                None => self.t("无法读取 systemd", "Cannot read systemd").to_owned(),
            }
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
                    .min_h_0()
                    .child(self.filters(window, cx))
                    .child(
                        line()
                            .items_stretch()
                            .flex_1()
                            .min_h_0()
                            .gap_3()
                            .child(self.listing(layout.short, compact_width, cx))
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
                    .child(dot(if self.busy || self.loading {
                        c.accent
                    } else if self.updated.is_none() {
                        c.bad
                    } else if !self.warning.is_empty() {
                        c.warn
                    } else {
                        c.good
                    }))
                    .child(text(status, design::CAPTION, c.muted).font_features(design::tabular()))
                    .child(spacer())
                    .child(self.version_button(cx)),
            )
            .when_some(self.confirmation.as_ref(), |s, change| {
                s.child(
                    self.confirmation(change, cx)
                        .focus_trap("confirmation", &self.dialog_focus),
                )
            })
            .when(self.about_return.is_some(), |s| {
                s.child(self.about(cx).focus_trap("about", &self.dialog_focus))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_keep_stop_last_and_start_or_restart_first() {
        use Action::{Disable, Enable, Restart, Start, Stop};
        assert_eq!(unit_actions("inactive", "disabled"), [Start, Enable]);
        assert_eq!(unit_actions("failed", "enabled"), [Start, Disable]);
        assert_eq!(unit_actions("inactive", "static"), [Start]);
        assert_eq!(unit_actions("active", "enabled"), [Restart, Disable, Stop]);
        assert_eq!(
            unit_actions("activating", "disabled"),
            [Restart, Enable, Stop]
        );
        assert_eq!(unit_actions("reloading", "static"), [Restart, Stop]);
    }

    #[test]
    fn disabled_buttons_report_unavailable_without_losing_scope_selection() {
        use gpui::{Element, Role, accesskit::Node};
        for (tone, disabled) in [
            (Tone::Disabled, true),
            (Tone::Quiet, false),
            (Tone::Selected, false),
        ] {
            let selected = tone == Tone::Selected;
            let scope = line()
                .id("user")
                .role(Role::Button)
                .aria_toggled(selected.into());
            let button = accessible_button(scope, tone).into_element();
            let mut node = Node::new(button.a11y_role().unwrap());
            button.write_a11y_info(&mut node);
            assert_eq!(node.is_disabled(), disabled);
            assert_eq!(node.toggled(), Some(selected.into()));
        }
    }

    #[test]
    fn unit_labels_keep_distinct_instance_suffixes_and_short_names() {
        let mut label = truncate_identifier(div());
        let Some(gpui::TextOverflow::TruncateMiddle(mark)) = &label.text_style().text_overflow
        else {
            panic!("Unit names must preserve both ends");
        };
        let platform = gpui_kit::platform::current_platform(true);
        let text = Arc::new(gpui::TextSystem::new(platform.text_system()));
        let style = gpui::TextStyle {
            font_family: "DejaVu Sans".into(),
            font_weight: gpui::FontWeight::SEMIBOLD,
            ..Default::default()
        };
        let prefix = format!("worker@{}-", "wé".repeat(72));
        for (size, width, narrow) in [
            (design::BODY, 190., true),
            (design::BODY, 302., true),
            (design::BODY, 284., false),
            (16., 300., false),
        ] {
            let mut wrapper = text.line_wrapper(style.font(), px(size));
            assert_eq!(
                clipped_unit_name("demo.timer", px(width), &mut wrapper),
                None
            );
            let mut display = |name: String| {
                let name = if narrow {
                    clipped_unit_name(&name, px(width), &mut wrapper)
                        .unwrap_or(&name)
                        .to_owned()
                } else {
                    name
                };
                let runs = [style.to_run(name.len())];
                wrapper
                    .truncate_line(
                        name.into(),
                        px(width),
                        mark,
                        &runs,
                        gpui::TruncateFrom::Middle,
                    )
                    .0
            };
            assert_eq!(display("demo.timer".into()).as_ref(), "demo.timer");
            for suffix in ["24.service", "25.service", "25.timer", "ab.timer"] {
                let shown = display(format!("{prefix}{suffix}"));
                let expected = if width < 200. {
                    suffix.split_once('.').unwrap().0
                } else {
                    suffix
                };
                assert!(
                    shown.starts_with("worker@")
                        && shown.contains('…')
                        && shown.ends_with(expected),
                    "{shown}"
                );
            }
        }
    }
}
