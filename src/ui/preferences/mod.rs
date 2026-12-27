//! Settings has its own navigation rail. Only the active pane is built.
use super::*;
use gpui::{Pixels, Role, ScrollHandle, relative};
use gpui_kit::component::kbd::Kbd;
use settings::REFRESH_INTERVALS;
use std::time::Instant;

mod about;
mod controls;
mod help;
mod panels;
mod schedule;
pub(super) use about::{AboutControl, ReleaseCheck};
pub(super) use schedule::AutoRefresh;

fn read_button(button: gpui::Stateful<Div>, disabled: bool) -> impl IntoElement {
    use gpui_kit::base::A11yDisabledExt;
    button
        .role(Role::Button)
        .focusable()
        .tab_stop(!disabled)
        .a11y_disabled(disabled)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Section {
    #[default]
    Appearance,
    Motion,
    Refresh,
    Keys,
    Data,
    About,
}

impl Section {
    pub(super) const ALL: [Self; 6] = [
        Self::Appearance,
        Self::Motion,
        Self::Refresh,
        Self::Keys,
        Self::Data,
        Self::About,
    ];

    pub(super) fn label(self, en: bool) -> &'static str {
        let (zh, english) = match self {
            Self::Appearance => ("外观与语言", "Appearance"),
            Self::Motion => ("页面动效", "Page motion"),
            Self::Refresh => ("列表刷新", "List refresh"),
            Self::Keys => ("快捷键", "Shortcuts"),
            Self::Data => ("权限与数据", "Access & data"),
            Self::About => ("关于", "About"),
        };
        if en { english } else { zh }
    }

    pub(super) fn alias(self, en: bool) -> &'static str {
        let (zh, english) = match self {
            Self::Appearance => (
                "主题、强调色、列表字号、语言与紧凑列表",
                "Theme, accent color, list font size, language and density",
            ),
            Self::Motion => ("流畅动画与减少动效", "Animation and reduced motion"),
            Self::Refresh => (
                "列表刷新间隔、自动刷新与手动刷新",
                "Auto refresh interval and manual refresh",
            ),
            Self::Keys => (
                "键盘操作与首次使用引导",
                "Keyboard controls and welcome tour",
            ),
            Self::Data => (
                "本地数据、启动权限、管理员、UAC、配置文件、历史与快照",
                "Local data, startup permissions, administrator, UAC, settings, history and snapshots",
            ),
            Self::About => (
                "检查更新、自动检查更新、版本、许可证和问题反馈",
                "Check for updates, automatic updates, version, license and feedback",
            ),
        };
        if en { english } else { zh }
    }

    fn offset(self, delta: isize) -> Self {
        Self::ALL[(self as usize)
            .saturating_add_signed(delta)
            .min(Self::ALL.len() - 1)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SettingControl {
    Theme,
    Accent,
    Language,
    TextSize,
    Compact,
    StartupAccess,
    About(AboutControl),
}

impl SettingControl {
    pub(super) const fn label(self, en: bool) -> &'static str {
        let (zh, english) = match self {
            Self::Theme => ("应用主题", "App theme"),
            Self::Accent => ("强调色", "Accent color"),
            Self::Language => ("界面语言", "Language"),
            Self::TextSize => ("列表字号", "List text size"),
            Self::Compact => ("紧凑列表", "Compact rows"),
            Self::StartupAccess => (
                "启动时请求管理员权限",
                "Request administrator access at startup",
            ),
            Self::About(control) => return control.label(en),
        };
        if en { english } else { zh }
    }

    pub(super) fn section(self) -> Section {
        match self {
            Self::StartupAccess => Section::Data,
            Self::About(_) => Section::About,
            _ => Section::Appearance,
        }
    }

    fn group(self) -> usize {
        // The appearance pane starts with its heading, then alternates
        // groups and dividers. GPUI measures each child before scrolling.
        match self {
            Self::Theme => 1,
            Self::Accent => 3,
            Self::Language => 5,
            Self::TextSize => 7,
            Self::Compact => 9,
            Self::StartupAccess => 0,
            Self::About(control) => control.group(),
        }
    }
}

struct SettingJump {
    control: SettingControl,
    focus: FocusHandle,
}

struct SidebarLayout {
    row: f32,
    gap: f32,
    inset: f32,
    replay: f32,
    hint: bool,
}

impl SidebarLayout {
    const HINT_HEIGHT: f32 = 39.;

    fn for_window(height: f32, compact: bool, short: bool) -> Self {
        let spacing = design::page_spacing(compact, short);
        let bars = design::TITLE_BAR_HEIGHT + design::NAV_HEIGHT + design::FOOTER_HEIGHT;
        let heading = spacing.top + design::HEADING + design::LEADING + spacing.gap;
        let available = height - bars - heading - design::PAGE_PADDING_BOTTOM - 2.; // Panel borders.
        let mut layout = Self {
            row: if short { 42. } else { 47. },
            gap: 4.,
            inset: 10.,
            replay: 39.,
            hint: false,
        };
        let normal = layout.required_height();
        if available >= normal + Self::HINT_HEIGHT {
            layout.hint = true;
        } else if available < normal {
            // Keep the tour pinned. Below the minimum hit area, scroll only the tabs.
            layout.gap = 1.;
            layout.inset = 4.;
            layout.replay = 28.;
            let free = available - layout.required_height();
            let row = layout.row + (free / Section::ALL.len() as f32).floor();
            layout.row = row.clamp(26., layout.row);
        }
        layout
    }

    fn required_height(&self) -> f32 {
        let count = Section::ALL.len() as f32;
        let tabs = count * self.row + (count - 1.) * self.gap;
        let footer = 1. + self.inset.min(8.) + self.replay;
        2. * self.inset + tabs + footer + if self.hint { Self::HINT_HEIGHT } else { 0. }
    }
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) active: Section,
    categories: ScrollHandle,
    content: ScrollHandle,
    revealed_at_height: Option<Pixels>,
    hover: Option<Section>,
    sequence: usize,
    last_pointer: Option<Instant>,
    change: PaneChange,
    demo: bool,
    admin_on_start: std::cell::OnceCell<bool>,
    saved: Option<gpui::Task<()>>,
    refreshed: Option<gpui::Task<()>>,
    by_keyboard: bool,
    jump: Option<SettingJump>,
    pub(super) notes_focus: std::cell::OnceCell<FocusHandle>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum PaneChange {
    #[default]
    Initial,
    Keyboard,
    Rapid,
    Pointer(f32),
}

impl Panel {
    fn admin_request(&self, load: impl FnOnce() -> bool) -> bool {
        *self.admin_on_start.get_or_init(load)
    }

    fn save_admin_request(
        &mut self,
        enabled: bool,
        save: impl FnOnce(bool) -> Result<()>,
    ) -> Result<()> {
        if self.admin_on_start.get() != Some(&enabled) {
            save(enabled)?;
            self.admin_on_start = enabled.into();
        }
        Ok(())
    }

    fn page_content(&self, key: &gpui::Keystroke) -> bool {
        !key.modifiers.modified()
            && matches!(key.key.as_str(), "pageup" | "pagedown")
            && scroll_dialog_body(&self.content, &key.key)
    }

    // Wheel, Tab reveal, quick jumps and paging must move the same viewport.
    fn content_area(&self, body: gpui::Stateful<Div>) -> Div {
        stack()
            .relative()
            .flex_1()
            .overflow_hidden()
            .child(
                body.size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.content),
            )
            .vertical_scrollbar(&self.content)
    }

    fn jump_focus(&self, control: SettingControl) -> Option<&FocusHandle> {
        self.jump
            .as_ref()
            .filter(|jump| jump.control == control)
            .map(|jump| &jump.focus)
    }

    pub(super) fn jumped_control_focused(&self, w: &Window) -> bool {
        self.jump
            .as_ref()
            .is_some_and(|jump| jump.focus.is_focused(w))
    }

    // Reveal a selection once, including after a resize. Subsequent redraws must
    // leave the wheel free to reach categories outside the current viewport.
    fn category_target(&mut self, viewport_height: Pixels) -> Option<usize> {
        if self.revealed_at_height.replace(viewport_height) == Some(viewport_height) {
            return None;
        }
        // The animated marker is the first direct child of the scroll area.
        Some(1 + self.active as usize)
    }

    pub(super) fn select(&mut self, target: Section, within: bool, keyboard: bool) {
        self.select_at(target, within, keyboard, Instant::now());
    }

    fn select_at(&mut self, target: Section, within: bool, keyboard: bool, now: Instant) {
        self.content = ScrollHandle::new();
        self.revealed_at_height = None;
        self.jump = None;
        self.hover = None;
        self.refreshed = None;
        self.by_keyboard = keyboard;
        if !within || keyboard {
            self.last_pointer = None;
        }
        self.change = if !within || target == self.active {
            PaneChange::Initial
        } else if keyboard {
            PaneChange::Keyboard
        } else if motion::interrupted(self.last_pointer.replace(now), now, design::SETTINGS_TIME) {
            PaneChange::Rapid
        } else {
            PaneChange::Pointer(if target as usize > self.active as usize {
                1.
            } else {
                -1.
            })
        };
        self.active = target;
        self.sequence = self.sequence.wrapping_add(1);
    }
}

impl Shell {
    fn highlight_group(
        &self,
        row: gpui::Stateful<Div>,
        control: SettingControl,
    ) -> gpui::Stateful<Div> {
        let c = self.c;
        row.when_some(self.preferences.jump_focus(control), |row, focus| {
            row.role(Role::Group)
                .aria_label(control.label(self.en()))
                .track_focus(focus)
                .when(!matches!(control, SettingControl::About(_)), |row| {
                    // Borrow the gap around the row, including the 1 px border.
                    // Keep that space when Tab moves into a child control.
                    let outset = if self.compact || self.short { 4. } else { 7. };
                    row.w_auto().m(px(-outset)).p(px(outset - 1.))
                })
                .rounded(px(design::RADIUS_CONTROL))
                .border_1()
                .border_color(gpui::transparent_black())
                .focus(move |v| v.bg(c.tint).border_color(c.accent))
        })
    }

    pub(super) fn jump_to_setting(&mut self, control: SettingControl, w: &mut Window, cx: &mut Cx) {
        self.open_setting(control.section(), w, cx);
        self.preferences.content.set_offset(Default::default());
        self.preferences.content.scroll_to_item(control.group());
        let focus = match control {
            SettingControl::About(AboutControl::Notes) => self.notes_focus(cx).clone(),
            SettingControl::About(item) => {
                cx.focus_handle().tab_stop(item != AboutControl::Automatic)
            }
            // A group is a read-only landing point. Tab enters its real controls.
            _ => cx.focus_handle(),
        };
        focus.focus(w, cx);
        self.preferences.jump = Some(SettingJump { control, focus });
    }

    pub(super) fn open_setting(&mut self, section: Section, w: &mut Window, cx: &mut Cx) {
        let within = self.page == Page::Settings;
        if !within {
            self.navigate(Page::Settings, w, cx);
        } else if self.preferences.active != section {
            self.visits.push(self.current_view(cx));
        } else {
            self.preferences.revealed_at_height = None;
            if self.preferences.jump.take().is_some() {
                self.preferences.content = ScrollHandle::new();
            }
            self.focus.focus(w, cx);
            cx.notify();
            return;
        }
        self.preferences
            .select(section, within, w.last_input_was_keyboard());
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn settings_key(
        &mut self,
        key: &gpui::Keystroke,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        if key.modifiers.control
            || key.modifiers.alt
            || key.modifiers.platform
            || self.search.focus_handle(cx).is_focused(w)
        {
            return false;
        }
        if self.preferences.page_content(key) {
            return true;
        }
        let section = self.preferences.active;
        match key.key.as_str() {
            "up" | "down" | "home" | "end" => {
                let next = match key.key.as_str() {
                    "home" => Section::Appearance,
                    "end" => Section::About,
                    "up" => section.offset(-1),
                    _ => section.offset(1),
                };
                self.open_setting(next, w, cx);
                self.preferences.by_keyboard = true;
            }
            "left" | "right" if matches!(section, Section::Motion | Section::Refresh) => {
                let delta = if key.key == "left" { -1 } else { 1 };
                if section == Section::Motion {
                    let index = self.motion_index().saturating_add_signed(delta).min(2);
                    self.choose_motion(index, cx);
                } else {
                    let index = self
                        .interval_index()
                        .saturating_add_signed(delta)
                        .min(REFRESH_INTERVALS.len() - 1);
                    self.choose_interval(index, cx);
                }
                self.focus.focus(w, cx);
                self.preferences.by_keyboard = true;
                self.preferences.revealed_at_height = None;
            }
            "enter" if self.focus.is_focused(w) && section == Section::Motion => {
                self.preferences.demo = !self.preferences.demo;
            }
            "enter" if self.focus.is_focused(w) && section == Section::Refresh => self.refresh(cx),
            "enter" if self.focus.is_focused(w) && section == Section::About => {
                self.check_release(true, cx)
            }
            _ => return false,
        }
        true
    }

    fn sidebar(&mut self, w: &mut Window, cx: &mut Cx) -> Div {
        let c = self.c;
        let active = self.preferences.active;
        if let Some(target) = self.preferences.category_target(w.viewport_size().height) {
            self.preferences.categories.scroll_to_item(target);
        }
        let layout =
            SidebarLayout::for_window(w.viewport_size().height.into(), self.compact, self.short);
        let stride = layout.row + layout.gap;
        let position = motion::position(
            "settings-marker",
            active as usize,
            design::SETTINGS_TIME,
            w,
            cx,
        );
        let marker = line()
            .absolute()
            .left_0()
            .top(px(stride * position))
            .h(px(layout.row))
            .w_full()
            .rounded(px(8.))
            .bg(c.tint)
            .child(
                div()
                    .w(px(3.))
                    .h(px((layout.row - 12.).min(20.)))
                    .rounded_full()
                    .bg(c.accent),
            );
        let mut nav = stack()
            .relative()
            .gap(px(layout.gap))
            .flex_1()
            .child(marker);
        for (i, section) in Section::ALL.into_iter().enumerate() {
            let chosen = section == active;
            let hot = motion::hover(
                ("settings-hover", i),
                self.preferences.hover == Some(section),
                w,
                cx,
            );
            let ink = if chosen { c.accent } else { c.text };
            let label = section.label(self.en());
            let ring = self.preferences.by_keyboard && chosen && self.focus.is_focused(w);
            nav = nav.child(
                line()
                    .id(("setting-section", i))
                    .role(Role::Tab)
                    .aria_label(label)
                    .aria_selected(chosen)
                    .focusable()
                    .tab_stop(chosen)
                    .h(px(layout.row))
                    .w_full()
                    .flex_shrink_0()
                    .gap(px(11.))
                    .px(px(13.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .border_1()
                    .border_color(if ring {
                        c.accent
                    } else {
                        gpui::transparent_black()
                    })
                    .focus_visible(move |v| v.border_color(c.accent))
                    .when(!chosen, |v| v.bg(c.hover.alpha(hot * 0.82)))
                    .active(|v| v.opacity(0.7))
                    .child(section.icon(chosen, 17., if chosen { ink } else { c.muted }))
                    .child(
                        text(label, 14., ink)
                            .whitespace_nowrap()
                            .when(chosen, |v| v.font_weight(gpui::FontWeight::SEMIBOLD)),
                    )
                    .on_hover(cx.listener(move |s, inside: &bool, _, cx| {
                        if *inside {
                            s.preferences.hover = Some(section)
                        } else if s.preferences.hover == Some(section) {
                            s.preferences.hover = None
                        }
                        cx.notify();
                    }))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.preferences.by_keyboard = false;
                        s.open_setting(section, w, cx);
                        cx.notify();
                    }))
                    .map(reveal_on_focus),
            );
        }
        let inset = px(10.);
        let scroll = self.preferences.categories.clone();
        let scrollable = scroll.max_offset().y > px(0.);
        let categories = stack()
            .relative()
            .flex_1()
            // The scrollbar overlays this wrapper. Borrow the panel inset
            // and reserve its full track outside the category buttons.
            .when(scrollable, |el| el.mr(-inset).pr(px(16.)))
            .child(
                nav.id("settings-categories")
                    .role(Role::TabList)
                    .aria_label(self.t("设置分类", "Settings menu"))
                    .overflow_y_scroll()
                    .track_scroll(&scroll),
            )
            .vertical_scrollbar(&scroll)
            .on_children_prepainted(move |_, window, _| {
                // The current layout updates the handle after we chose the inset.
                if (scroll.max_offset().y > px(0.)) != scrollable {
                    window.request_animation_frame();
                }
            });
        let replay = self.t("首次使用引导", "Welcome tour");
        stack()
            .flex_shrink_0()
            .w(px(if self.compact { 202. } else { 240. }))
            .rounded_l(px(design::RADIUS_PANEL - 1.))
            .bg(c.nav)
            .border_r_1()
            .border_color(c.line)
            .px(inset)
            .py(px(layout.inset))
            .when(layout.hint, |el| {
                el.child(
                    line()
                        .flex_shrink_0()
                        .h(px(SidebarLayout::HINT_HEIGHT))
                        .px(px(14.))
                        .gap(px(11.))
                        .child(icon(I::ArrowUpDown, 17., c.muted))
                        .child(text(
                            self.t("上下键切换分类", "Use Up / Down"),
                            12.,
                            c.muted,
                        )),
                )
            })
            .child(categories)
            .child(self.divider())
            .child(
                line()
                    .flex_shrink_0()
                    .mt(px(layout.inset.min(8.)))
                    .id("tour-replay")
                    .role(Role::Button)
                    .aria_label(replay)
                    .focusable()
                    .tab_stop(true)
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .focus_visible(move |v| v.border_color(c.accent))
                    .px_2()
                    .gap_2()
                    .rounded(px(7.))
                    .h(px(layout.replay))
                    .cursor_pointer()
                    .hover(move |v| v.bg(c.hover))
                    .active(|v| v.opacity(0.72))
                    .child(icon(I::CirclePlay, 17., c.accent))
                    .child(text(replay, 13., c.text))
                    .child(spacer())
                    .child(Kbd::label("F1"))
                    .on_click(cx.listener(|s, _, w, cx| s.start_guide(w, cx))),
            )
    }

    pub(super) fn settings(&mut self, w: &mut Window, cx: &mut Cx) -> Div {
        let section = self.preferences.active;
        let c = self.c;
        let inner = match section {
            Section::Appearance => self.appearance_pane(w, cx),
            Section::Motion => self.motion_pane(w, cx),
            Section::Refresh => self.refresh_pane(w, cx),
            Section::Keys => self.keys_pane(),
            Section::Data => self.data_pane(cx),
            Section::About => self.about_pane(cx),
        };
        let inset = if self.compact || self.short { 16. } else { 24. };
        let frame = self
            .panel()
            .flex_row()
            .w_full()
            .flex_1()
            .items_stretch()
            .child(self.sidebar(w, cx));
        if self.preferences.jump.is_some() {
            // Enter and pointer navigation don't dispatch GPUI Kit's Tab reveal.
            // Expose the actual groups directly to the one-shot scroll request.
            return frame.child(
                self.preferences.content_area(
                    inner
                        .id(("setting-destination", section as usize))
                        .p(px(inset)),
                ),
            );
        }
        let head = line()
            .w_full()
            .gap_2()
            .child(strong(section.label(self.en()), 19., c.text))
            .child(spacer())
            .when(
                section == Section::Motion && self.ui.reduced_motion.is_none(),
                |v| {
                    v.child(if cx.reduce_motion() {
                        pill(self.t("已减少动效", "Reduced"), c.muted)
                    } else {
                        pill(self.t("流畅动画", "Smooth"), c.accent)
                    })
                },
            )
            .when(section == Section::Refresh, |v| {
                v.child(Kbd::label("← →")).child(text(
                    self.t("调整间隔", "Change interval"),
                    13.,
                    c.muted,
                ))
            });
        let panel = if section == Section::Keys {
            self.shortcut_panel(head, inner, inset)
        } else {
            stack()
                .w_full()
                .flex_shrink_0()
                .p(px(inset))
                .gap(px(if self.short { 12. } else { 19. }))
                .when(!matches!(section, Section::Data | Section::About), |el| {
                    el.child(head)
                })
                .child(inner)
        };
        let id = self.preferences.sequence;
        let body = match self.preferences.change {
            PaneChange::Pointer(direction) => panel
                .relative()
                .with_animation(
                    ("preference-pane", id),
                    Animation::new(Duration::from_millis(design::SETTINGS_TIME))
                        .with_easing(motion::ease),
                    move |el, t| {
                        #[cfg(feature = "frame-metrics")]
                        super::metrics::settings(id, t, false);
                        el.top(px((1. - t) * direction * design::SLIDE_DISTANCE))
                            .opacity(0.76 + 0.24 * t)
                    },
                )
                .into_any_element(),
            PaneChange::Keyboard | PaneChange::Rapid => {
                #[cfg(feature = "frame-metrics")]
                super::metrics::settings(id, 1., self.preferences.change == PaneChange::Keyboard);
                panel.into_any_element()
            }
            PaneChange::Initial => panel.into_any_element(),
        };
        if section == Section::Keys {
            frame.child(stack().flex_1().overflow_hidden().child(body))
        } else {
            frame.child(
                self.preferences.content_area(
                    stack()
                        .id(("preference-content", section as usize))
                        .restrict_scroll_to_axis()
                        .child(body),
                ),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paging_moves_only_the_active_settings_content() {
        let mut panel = Panel::default();
        let page = |panel: &Panel, name| panel.page_content(&gpui::Keystroke::parse(name).unwrap());
        panel.categories.set_offset(gpui::point(px(0.), px(-24.)));
        for section in Section::ALL {
            panel.select(section, true, true);
            assert_eq!(panel.content.offset().y, px(0.));
            for name in ["pageup", "pagedown"] {
                assert!(page(&panel, name));
            }
            panel.content.set_offset(gpui::point(px(0.), px(-120.)));
            for name in [
                "up",
                "down",
                "left",
                "right",
                "home",
                "end",
                "shift-pagedown",
                "ctrl-pageup",
            ] {
                assert!(!page(&panel, name));
            }
            assert_eq!(panel.content.offset().y, px(-120.));
            assert_eq!(panel.categories.offset().y, px(-24.));
            assert_eq!(panel.active, section);
        }
    }

    #[test]
    fn short_windows_fit_all_categories_and_the_tour_before_resorting_to_scroll() {
        for (height, available) in [(396., 204.), (428., 236.)] {
            let layout = SidebarLayout::for_window(height, true, true);
            assert!(layout.required_height() <= available);
            assert!(layout.row >= 26. && layout.replay >= 28.);
        }
        let smaller = SidebarLayout::for_window(370., true, true);
        assert!(smaller.required_height() > 178.);
        assert!(smaller.row >= 26. && smaller.replay >= 28.);
        let regular = SidebarLayout::for_window(590., true, true);
        assert!(regular.hint && regular.required_height() <= 398.);
        assert_eq!(regular.row + regular.gap, 46.);
    }

    #[test]
    fn read_buttons_report_disabled_only_while_unavailable() {
        use gpui::{Element, accesskit::Node};
        for disabled in [true, false] {
            let button =
                read_button(line().id("read").aria_label("Refresh"), disabled).into_element();
            let mut node = Node::new(button.a11y_role().unwrap());
            button.write_a11y_info(&mut node);
            assert_eq!(node.role(), Role::Button);
            assert_eq!(node.label(), Some("Refresh"));
            assert_eq!(node.is_disabled(), disabled);
        }
    }

    #[test]
    fn startup_request_keeps_the_previous_choice_when_saving_fails() {
        let mut panel = Panel::default();
        let cached: fn() -> bool = || panic!("the account preference should be read only once");
        assert!(!panel.admin_request(|| false));
        assert!(!panel.admin_request(cached));
        panel.save_admin_request(true, |_| Ok(())).unwrap();
        assert!(panel.admin_request(cached));
        assert!(
            panel
                .save_admin_request(false, |_| anyhow::bail!("read-only"))
                .is_err()
        );
        assert!(panel.admin_request(cached));
        panel.save_admin_request(false, |_| Ok(())).unwrap();
        assert!(!panel.admin_request(cached));
    }

    #[test]
    fn settings_navigation_stops_at_either_end_and_keeps_the_previous_direction() {
        let mut panel = Panel::default();
        assert_eq!(panel.active.offset(-1), Section::Appearance);
        assert_eq!(Section::Data.offset(1), Section::About);
        assert_eq!(Section::About.offset(1), Section::About);
        let start = Instant::now();
        panel.select_at(Section::Refresh, true, false, start);
        assert_eq!(panel.change, PaneChange::Pointer(1.));
        panel.select_at(
            Section::Motion,
            true,
            false,
            start + Duration::from_millis(design::SETTINGS_TIME + 1),
        );
        assert_eq!(panel.change, PaneChange::Pointer(-1.));
        panel.select(Section::Data, false, false);
        assert_eq!(panel.change, PaneChange::Initial);
    }

    #[test]
    fn rapid_category_changes_stop_on_keyboard_navigation_or_reentry() {
        let mut panel = Panel::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        panel.select_at(Section::Motion, true, false, start);
        for (ms, section) in [
            (50, Section::Appearance),
            (125, Section::Motion),
            (200, Section::About),
        ] {
            panel.select_at(section, true, false, at(ms));
            assert_eq!(panel.active, section);
            assert_eq!(panel.change, PaneChange::Rapid);
        }
        panel.select_at(Section::Data, true, true, at(210));
        assert_eq!(panel.change, PaneChange::Keyboard);
        panel.select_at(Section::Motion, true, false, at(220));
        assert_eq!(panel.change, PaneChange::Pointer(-1.));
        panel.select_at(Section::Motion, false, false, at(230));
        assert_eq!(panel.change, PaneChange::Initial);
        panel.select_at(Section::About, true, false, at(240));
        assert_eq!(panel.change, PaneChange::Pointer(1.));
    }

    #[test]
    fn keyboard_changes_are_instant_even_after_focus_changes() {
        let mut panel = Panel::default();
        panel.select(Section::About, true, true);
        panel.by_keyboard = false;
        assert_eq!(panel.change, PaneChange::Keyboard);
        panel.select(Section::Appearance, true, false);
        assert_eq!(panel.change, PaneChange::Pointer(-1.));
    }

    #[test]
    fn categories_reveal_navigation_and_resize_without_undoing_manual_scroll() {
        let mut panel = Panel::default();
        let short = px(396.);
        assert_eq!(panel.category_target(short), Some(1));
        for (target, within, keyboard, child) in [
            (Section::About, true, true, 6),
            (Section::Data, true, true, 5),
            (Section::Appearance, true, true, 1),
            (Section::About, false, false, 6),
        ] {
            panel.select(target, within, keyboard);
            assert_eq!(panel.category_target(short), Some(child));
            assert_eq!(panel.category_target(short), None);
        }
        assert_eq!(panel.category_target(px(428.)), Some(6));
        assert_eq!(panel.category_target(px(428.)), None);
    }
}
