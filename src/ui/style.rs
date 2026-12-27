use super::{Cx, Shell, common::*, design, feedback::ButtonTint, motion};
use gpui::{
    Div, ElementId, FontWeight, Hsla, SharedString, Stateful, Window, div, prelude::*, px, rgb,
};
use gpui_kit::assets::IconName as I;
use winordo::model::{Startup, State};

// Keep the component bundle for standard inputs/window controls. Embed only
// the additional icons used by the application.
gpui_kit::assets::icon_assets!(
    ExtraIcons,
    [
        Clock,
        Activity,
        CalendarDays,
        Database,
        ListChecks,
        Waypoints,
        Timer,
        Layers,
        Archive,
        SquareCheck,
        ShieldCheck,
        FileClock,
        ListFilter,
        Download,
        Upload,
        Shield,
        ArrowUpRight,
        CirclePlay,
        CircleStop,
        Save,
        Pencil,
        FolderInput,
        ChartNoAxesCombined,
        ListRestart,
        ScanSearch,
        Monitor,
        Wrench,
        FileCode,
        Boxes,
        Gauge,
        ZoomIn,
        ZoomOut,
        Clock3,
        CircleDashed,
        PanelsTopLeft,
        Server,
        CalendarClock,
        CirclePause,
        ArrowDownToLine,
        Settings2,
        CalendarRange,
        CircleDot,
        Ellipsis,
        List,
        ChartColumn,
        CalendarCheck,
        CalendarX,
        Sparkles,
        Command,
        Keyboard,
        MousePointerClick,
        CircleQuestionMark,
        CircleCheck,
        CornerDownLeft,
        ArrowUpDown,
        Palette,
        Zap,
        SlidersHorizontal,
        ArrowRightLeft,
        CheckCheck,
    ]
);

pub struct Assets;
impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<std::borrow::Cow<'static, [u8]>>> {
        if let Some((_, data)) = super::navigation::glyphs().find(|(name, _)| *name == path) {
            return Ok(Some(std::borrow::Cow::Borrowed(data)));
        }
        if let Some(asset) = ExtraIcons.load(path)? {
            return Ok(Some(asset));
        }
        gpui_kit::assets::Assets.load(path)
    }
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        let mut files = gpui_kit::assets::Assets.list(path)?;
        files.extend(ExtraIcons.list(path)?);
        files.extend(
            super::navigation::glyphs()
                .filter(|(name, _)| name.starts_with(path))
                .map(|(name, _)| name.into()),
        );
        Ok(files)
    }
}

/// Use the same transparent root as GPUI Kit's enabled Switch. It reports
/// bounds to enclosing scroll areas when keyboard navigation moves focus.
pub(super) fn reveal_on_focus<T: gpui_kit::base::A11yDisabledExt>(control: T) -> T::Output {
    control.a11y_disabled(false)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Neutral,
    Primary,
    Quiet,
    Selected,
    Danger,
}

impl Tone {
    fn focus_border(self, colors: &Colors) -> Hsla {
        // In light themes the accent is also the primary button's fill.
        if self == Self::Primary {
            colors.text
        } else {
            colors.accent
        }
    }
}

#[derive(IntoElement)]
struct SegmentMarker {
    selected: usize,
    count: usize,
    c: Colors,
}

impl RenderOnce for SegmentMarker {
    fn render(self, w: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        let x = motion::position("indicator", self.selected, design::SELECTION_TIME, w, cx);
        div()
            .absolute()
            .top_0()
            .h_full()
            .left(gpui::relative(x / self.count as f32))
            .w(gpui::relative(1. / self.count as f32))
            .rounded(px(design::RADIUS_CONTROL - 1.))
            .bg(self.c.surface)
            .border_1()
            .border_color(self.c.line)
            .shadow_sm()
    }
}

impl Shell {
    pub(super) fn reading_step(&self) -> f32 {
        if self.appearance.large_rows {
            design::READING_STEP
        } else {
            0.
        }
    }

    /// Each line gets the extra font height even when compact rows are enabled.
    pub(super) fn inventory_row_height(&self) -> f32 {
        let base = if self.ui.dense_rows {
            design::ROW_DENSE
        } else {
            design::ROW_HEIGHT
        };
        base + 2. * self.reading_step()
    }

    /// Keep the padding above and below a graph label when its font grows.
    pub(super) fn single_row_metrics(&self) -> (f32, f32) {
        let base = if self.ui.dense_rows {
            design::SINGLE_ROW_DENSE
        } else {
            design::SINGLE_ROW_HEIGHT
        };
        let step = self.reading_step();
        (base + step, design::SINGLE_ROW_FONT_SIZE + step)
    }

    pub fn t(&self, zh: &'static str, en: &'static str) -> &'static str {
        if self.en() { en } else { zh }
    }
    pub fn panel(&self) -> Div {
        stack()
            .bg(self.c.surface)
            .rounded(px(design::RADIUS_PANEL))
            .border_1()
            .border_color(self.c.line)
    }
    pub fn button(
        &self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        symbol: Option<I>,
        tone: Tone,
        cx: &Cx,
        click: impl Fn(&mut Self, &mut Window, &mut Cx) + 'static,
    ) -> Stateful<Div> {
        let c = self.c;
        let (bg, fg, border, hover) = match tone {
            Tone::Primary => (c.primary, rgb(0xffffff).into(), c.primary, c.primary_hover),
            Tone::Selected => (c.tint, c.accent, c.tint, c.highlight),
            Tone::Danger => (
                c.bad.alpha(0.09),
                c.bad,
                c.bad.alpha(0.22),
                c.bad.alpha(0.17),
            ),
            Tone::Quiet => (c.surface.alpha(0.), c.muted, c.surface.alpha(0.), c.hover),
            Tone::Neutral => (c.surface, c.text, c.line, c.hover),
        };
        let title: SharedString = label.into();
        let id = id.into();
        let hot = self.motion.hot_button.as_ref() == Some(&id);
        line()
            .id(id.clone())
            .role(gpui::Role::Button)
            .when(!title.is_empty(), |el| el.aria_label(title.clone()))
            .relative()
            .h(px(design::CONTROL_HEIGHT))
            .min_h(px(design::CONTROL_MIN_HEIGHT))
            .gap(px(design::BUTTON_GAP))
            .justify_center()
            .rounded(px(design::RADIUS_CONTROL))
            .border_1()
            .border_color(border)
            .bg(bg)
            .flex_shrink_0()
            .cursor_pointer()
            .focus_visible(|s| s.border_color(tone.focus_border(&c)))
            .on_hover(cx.listener(move |s, inside: &bool, _, cx| {
                if *inside {
                    s.motion.hot_button = Some(id.clone());
                } else if s.motion.hot_button.as_ref() == Some(&id) {
                    s.motion.hot_button = None;
                }
                cx.notify();
            }))
            .active(move |s| s.bg(hover).border_color(fg.alpha(0.45)).opacity(0.87))
            .child(ButtonTint { color: hover, hot })
            .when_some(symbol, |s, i| {
                s.child(icon(i, design::BUTTON_ICON_SIZE, fg))
            })
            .when_else(
                title.is_empty(),
                |s| s.w(px(design::ICON_BUTTON_WIDTH)),
                |s| {
                    s.px(px(design::BUTTON_PADDING_X)).child(
                        text(title, design::CONTROL_FONT_SIZE, fg)
                            .whitespace_nowrap()
                            .when(matches!(tone, Tone::Primary | Tone::Selected), |el| {
                                el.font_weight(FontWeight::SEMIBOLD)
                            }),
                    )
                },
            )
            .on_click(cx.listener(move |this, _, w, cx| {
                cx.stop_propagation();
                click(this, w, cx);
                cx.notify();
            }))
    }
    pub fn state(&self, value: State) -> (&'static str, Hsla) {
        let c = self.c;
        match value {
            State::Stopped => (self.t("已停止", "Stopped"), c.muted),
            State::Running => (self.t("运行中", "Running"), c.good),
            State::Paused => (self.t("已暂停", "Paused"), c.warn),
            State::Disabled => (self.t("已禁用", "Disabled"), c.subtle),
            State::Ready => (self.t("就绪", "Ready"), c.accent),
            State::Queued => (self.t("排队中", "Queued"), c.violet),
            State::Starting => (self.t("启动中", "Starting"), c.accent),
            State::Stopping => (self.t("停止中", "Stopping"), c.warn),
            State::Pausing => (self.t("暂停中", "Pausing"), c.warn),
            State::Resuming => (self.t("恢复中", "Resuming"), c.accent),
            State::Unknown => (self.t("未知", "Unknown"), c.subtle),
        }
    }
    pub fn startup(&self, v: Option<Startup>) -> &'static str {
        match v {
            Some(Startup::Manual) => self.t("手动", "Manual"),
            Some(Startup::Automatic) => self.t("自动", "Automatic"),
            Some(Startup::Delayed) => self.t("自动（延迟）", "Delayed"),
            Some(Startup::Disabled) => self.t("已禁用", "Disabled"),
            None => self.t("未知", "Unknown"),
        }
    }
    pub fn empty(&self, message: impl Into<SharedString>) -> Div {
        stack()
            .flex_1()
            .p_4()
            .items_center()
            .justify_center()
            .gap_3()
            .child(icon(I::Inbox, 28., self.c.subtle))
            .child(text(message, 14., self.c.muted))
    }
}

/// Translate validation messages produced by this application. Preserve the
/// original diagnostics for OS, XML parser and I/O failures.
impl Shell {
    pub fn diagnostic(&self, error: &anyhow::Error) -> String {
        if self.en() {
            return format!("{error:#}");
        }
        let label = match error.to_string().as_str() {
            "Missing task name" => "请填写任务名称。",
            "Choose an executable" => "请指定要运行的程序。",
            "Invalid task name" => "任务名包含无效字符、空白或路径分隔符。",
            "Task changed. Open the editor again." => "任务已变化，请重新打开编辑器。",
            "Name already in use. Edit the existing task instead." => {
                "该路径已有任务，请打开原任务进行编辑。"
            }
            "YYYY-MM-DD HH:MM" => "起始时间无效，请使用 YYYY-MM-DD HH:MM 格式。",
            "Saved credentials cannot be backed up or restored" => {
                "该任务使用保存的密码，XML 无法包含这些凭据，已阻止操作。"
            }
            "XML cannot change task permissions" => {
                "任务带有自定义安全描述符，暂不支持替换或删除。"
            }
            "Expected Windows Task Scheduler XML" => "请选择 Windows 任务计划程序 XML 文件。",
            "Missing action" => "任务必须有可执行的操作。",
            "Invalid task enabled state" => "XML 中的任务启用状态无效。",
            "Service configuration unavailable" => "无法读取服务配置。",
            "Service unavailable" => "未找到可读的服务。",
            "Service identity changed" => "服务程序路径或运行账户已变化，已阻止恢复。",
            "Task identity or configuration changed. Automatic removal blocked." => {
                "无法核实此任务仍与创建时一致，已阻止删除。"
            }
            "Task enabled state unavailable" => "无法读取任务启用状态。",
            "Task definition unavailable" => "无法读取任务定义。",
            "Disabled service cannot start" => "该服务已禁用，不能启动或重启。",
            "Service does not accept stop requests" => "该服务目前不接受停止请求。",
            "Service does not accept pause or resume requests" => {
                "该服务目前不接受暂停或恢复请求。"
            }
            "Service is not stopped" => "该服务当前未停止。",
            "Service is not running" => "该服务当前未运行。",
            "Service is not paused" => "该服务当前未暂停。",
            "Service is not active" => "该服务当前未运行。",
            "Task is not ready to run" => "该任务当前未就绪。",
            "Task is not running" => "该任务当前未运行。",
            "Stop the task before replacing or deleting it" => "请确认任务已停止，再编辑或删除。",
            "No changes" | "Startup type already set" | "Enabled state already set" => {
                "配置没有变化。"
            }
            "Task XML and enabled state disagree" => "任务 XML 与启用状态不一致。",
            "Duplicate target" => "备份文件包含同一目标的多个版本。",
            "Invalid backup format" => "备份格式、版本或条目数量无效。",
            "File exceeds size limit" => "文件过大，无法导入。",
            "Configuration changed. Refresh and review again." => "配置已变化，请刷新后重新确认。",
            "State changed. Refresh and review again." => "运行状态已变化，请刷新后重新确认。",
            _ => return format!("{error:#}"),
        };
        label.to_owned()
    }

    pub fn data_warning(&self, message: &str) -> String {
        if message.ends_with("Channel disabled") {
            let name = message.split(" · ").next().unwrap_or_default();
            let reason = self.t(
                "此日志通道未启用。任务的上次执行时间来自当前任务属性，无法据此推断完整的执行过程或弹窗来源。WinOrdo 不会自行开启日志。",
                "This log is disabled. Last-run fields cannot reveal every execution or the source of a pop-up. WinOrdo leaves logging unchanged.",
            );
            format!("{name}\n{reason}")
        } else {
            message.to_owned()
        }
    }
}

impl Shell {
    pub(super) fn segments<const N: usize>(
        &self,
        id: &'static str,
        labels: [&'static str; N],
        selected: usize,
        cx: &Cx,
        choose: impl Fn(&mut Self, usize, &mut Window, &mut Cx) + 'static,
    ) -> Stateful<Div> {
        let c = self.c;
        let width = match N {
            2 | 4 => 108.,
            3 => 75.,
            _ => 65.,
        };
        let choose = std::rc::Rc::new(choose);
        let mut track = line().relative().size_full().child(SegmentMarker {
            selected,
            count: N,
            c,
        });
        for (i, label) in labels.into_iter().enumerate() {
            let active = i == selected;
            let choose = choose.clone();
            track = track.child(
                line()
                    .id((id, i))
                    .role(gpui::Role::Tab)
                    .aria_label(label)
                    .aria_selected(active)
                    .focusable()
                    .tab_stop(self.guide.as_ref().is_none_or(|t| t.body_ready()))
                    .h_full()
                    .flex_1()
                    .justify_center()
                    .rounded(px(design::RADIUS_CONTROL - 1.))
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .focus_visible(move |el| el.border_color(c.accent))
                    .when(!active, |el| {
                        el.cursor_pointer()
                            .hover(move |el| el.bg(c.accent.alpha(0.06)))
                    })
                    .active(|s| s.opacity(0.8))
                    .child(
                        text(
                            label,
                            design::CONTROL_FONT_SIZE,
                            if active { c.accent } else { c.muted },
                        )
                        .whitespace_nowrap()
                        .when(active, |el| el.font_weight(FontWeight::SEMIBOLD)),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        cx.stop_propagation();
                        if !active {
                            choose(s, i, w, cx);
                            cx.notify();
                        }
                    })),
            );
        }
        line()
            .id(id)
            .role(gpui::Role::TabList)
            .flex_shrink_0()
            .h(px(design::CONTROL_HEIGHT))
            .w(px(width * N as f32 + 6.))
            .rounded(px(design::RADIUS_CONTROL + 2.))
            .bg(c.hover)
            .p(px(3.))
            .child(track)
    }
}

impl Shell {
    // Routine acknowledgements expire. Errors stay on screen until dismissed
    // and can be expanded even when the text is wider than the window.
    pub(super) fn acknowledge(&mut self, message: String, cx: &mut Cx) {
        let timer = cx
            .background_executor()
            .timer(std::time::Duration::from_secs(4));
        let task = cx.spawn(async move |weak, cx| {
            timer.await;
            let _ = weak.update(cx, |s, cx| {
                s.acknowledgement = None;
                cx.notify();
            });
        });
        self.acknowledgement = Some((message, task));
        cx.notify();
    }

    fn take_notification(&mut self, w: &mut Window, cx: &mut Cx) -> Option<String> {
        if self.modal_open() {
            return None;
        }
        self.focus.focus(w, cx);
        let acknowledgement = self.acknowledgement.take().map(|(msg, _)| msg);
        self.notice.take().or(acknowledgement)
    }

    pub(super) fn notification(&self, cx: &Cx) -> Option<Stateful<Div>> {
        if self.modal_open() {
            return None;
        }
        let message = self
            .notice
            .as_deref()
            .or_else(|| self.acknowledgement.as_ref().map(|(msg, _)| msg.as_str()))?;
        let summary: SharedString = notice_summary(message).to_owned().into();
        let c = self.c;
        let error = self.notice.is_some();
        let details = self.t("查看通知详情", "Show notification details");
        let content = line()
            .id("notice-body")
            .role(gpui::Role::Button)
            .aria_label(details)
            .aria_description(summary.clone())
            .focusable()
            .tab_stop(true)
            .h(px(26.))
            .px_1()
            .gap_1()
            .border_1()
            .border_color(gpui::transparent_black())
            .rounded(px(design::RADIUS_CONTROL))
            .focus_visible(|v| v.border_color(c.accent))
            .cursor_pointer()
            .hover(move |v| v.bg(c.hover))
            .child(icon(
                if error {
                    I::CircleAlert
                } else {
                    I::CircleCheck
                },
                15.,
                if error { c.warn } else { c.good },
            ))
            .child(
                text(summary.clone(), design::CAPTION, c.text)
                    .min_w_0()
                    .truncate(),
            )
            .child(icon(I::ArrowUpRight, 14., c.subtle))
            .on_click(cx.listener(|s, _, w, cx| {
                if let Some(message) = s.take_notification(w, cx) {
                    s.dialog = Some(super::Dialog::Info(
                        s.t("通知详情", "Notification details").into(),
                        message,
                    ));
                    cx.notify();
                }
            }));
        Some(
            line()
                .id("notification")
                .track_focus(&self.notice_focus)
                .role(if error {
                    gpui::Role::Alert
                } else {
                    gpui::Role::Status
                })
                .aria_label(summary)
                .flex_1()
                .gap_1()
                .child(content)
                .child(
                    self.button(
                        "dismiss",
                        "",
                        Some(I::Close),
                        Tone::Quiet,
                        cx,
                        |s, w, cx| {
                            s.take_notification(w, cx);
                        },
                    )
                    .aria_label(self.t("关闭通知", "Dismiss notification"))
                    .focusable()
                    .tab_stop(true)
                    .h(px(26.)),
                ),
        )
    }
}

// GPUI truncates each line individually. Keep the original for the details dialog.
pub(super) fn notice_summary(message: &str) -> &str {
    message
        .split(['\r', '\n', '\u{85}', '\u{2028}', '\u{2029}'])
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primary_button_focus_stands_out_from_its_fill_in_both_themes() {
        use winordo::settings::Accent;
        for dark in [false, true] {
            for accent in [Accent::Azure, Accent::Iris, Accent::Lagoon, Accent::Berry] {
                let c = design::palette(dark, accent);
                let border = Tone::Primary.focus_border(&c);
                assert_ne!(border, c.primary);
                assert_ne!(border, c.primary_hover);
                assert_ne!(border, c.surface);
                for tone in [Tone::Neutral, Tone::Quiet, Tone::Selected, Tone::Danger] {
                    assert_eq!(tone.focus_border(&c), c.accent);
                }
            }
        }
    }

    #[test]
    fn focus_reveal_keeps_buttons_enabled_without_making_the_group_a_focus_target() {
        use gpui::{AccessibleAction, Role, accesskit::Node};
        let button = line()
            .id("theme")
            .role(Role::Button)
            .focusable()
            .tab_stop(true)
            .on_click(|_, _, _| {})
            .map(reveal_on_focus);
        let mut node = Node::new(gpui::Element::a11y_role(&button).unwrap());
        gpui::Element::write_a11y_info(&button, &mut node);
        assert_eq!(gpui::Element::id(&button), Some("theme".into()));
        assert!(!node.is_disabled());
        assert!(node.supports_action(AccessibleAction::Focus));
        assert!(node.supports_action(AccessibleAction::Click));

        let group = line()
            .id("choices")
            .role(Role::TabList)
            .child(button)
            .map(reveal_on_focus);
        let mut node = Node::new(gpui::Element::a11y_role(&group).unwrap());
        gpui::Element::write_a11y_info(&group, &mut node);
        assert!(!node.supports_action(AccessibleAction::Focus));
    }

    #[test]
    fn multiline_notices_show_only_the_first_nonempty_line() {
        let message = "\r\n  config.toml: TOML parse error at line 1  \r\n  1 | bad\r\n    | ^";
        assert_eq!(
            notice_summary(message),
            "config.toml: TOML parse error at line 1"
        );
        for separator in ["\n", "\r", "\r\n", "\u{85}", "\u{2028}", "\u{2029}"] {
            assert_eq!(
                notice_summary(&format!("保存失败{separator}文件只读")),
                "保存失败"
            );
        }
        assert_eq!(notice_summary("Path copied"), "Path copied");
    }
}
