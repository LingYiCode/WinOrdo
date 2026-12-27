use super::*;

const MOTION: [Option<bool>; 3] = [None, Some(false), Some(true)];

// Holding the task in the slot cancels the previous expiry when the
// user changes several preferences in quick succession.
fn clear_after(
    ms: u64,
    slot: fn(&mut Panel) -> &mut Option<gpui::Task<()>>,
    cx: &Cx,
) -> gpui::Task<()> {
    let wait = cx.background_executor().timer(Duration::from_millis(ms));
    cx.spawn(async move |weak, cx| {
        wait.await;
        let _ = weak.update(cx, |s, cx| {
            *slot(&mut s.preferences) = None;
            cx.notify();
        });
    })
}

impl Shell {
    // Windows may have started this process under a different account.
    // Its current access and the previous user's choice cannot tell us this preference.
    pub(in crate::ui) fn request_admin_on_start(&self) -> bool {
        self.preferences.admin_request(native::elevation::preferred)
    }

    pub(in crate::ui) fn set_request_admin_on_start(&mut self, enabled: bool, cx: &mut Cx) -> bool {
        let result = self
            .preferences
            .save_admin_request(enabled, native::elevation::set_preferred);
        self.saved_preference(result, cx)
    }

    pub(in crate::ui) fn show_read_result(&mut self, success: bool, cx: &Cx) {
        let visible = self.page == Page::Settings && self.preferences.active == Section::Refresh;
        self.preferences.refreshed =
            (visible && success).then(|| clear_after(1600, |p| &mut p.refreshed, cx));
    }

    pub(super) fn saved_preference(&mut self, result: Result<()>, cx: &mut Cx) -> bool {
        self.preferences.saved = None;
        cx.notify();
        if let Err(e) = result {
            self.notice = Some(format!(
                "{} · {e:#}",
                self.t(
                    "设置保存失败，已保留原选项",
                    "Could not save settings. The previous option was kept."
                )
            ));
            return false;
        }
        if self.page == Page::Settings && self.guide.is_none() {
            self.preferences.saved = Some(clear_after(2200, |p| &mut p.saved, cx));
        }
        true
    }

    pub(in crate::ui) fn preference_status(&self) -> Div {
        let c = self.c;
        let saved = self.preferences.saved.is_some();
        let ink = if saved { c.good } else { c.muted };
        let label = if saved {
            self.t("已保存", "Saved")
        } else {
            self.t("自动保存", "Auto-save")
        };
        line()
            .gap_2()
            .child(icon(if saved { I::CircleCheck } else { I::Save }, 15., ink))
            .child(text(label, 13., ink))
    }

    // Persist first, so a read-only portable folder never leaves the selected
    // option and the active timer or system motion preference out of sync.
    pub(in crate::ui) fn change_interface(
        &mut self,
        cx: &mut Cx,
        edit: impl FnOnce(&mut Interface),
    ) -> bool {
        let mut next = self.ui;
        edit(&mut next);
        if next == self.ui || !self.saved_preference(next.save(&self.dir), cx) {
            return false;
        }
        if self.ui.reduced_motion != next.reduced_motion {
            motion::apply(next.reduced_motion, cx);
        }
        self.ui = next;
        true
    }

    fn change_preferences(&mut self, cx: &mut Cx, edit: impl FnOnce(&mut Preferences)) -> bool {
        let mut next = self.prefs.clone();
        edit(&mut next);
        if next == self.prefs || !self.saved_preference(next.save(&self.dir), cx) {
            return false;
        }
        self.prefs = next;
        true
    }

    pub(in crate::ui) fn choose_theme(&mut self, theme: Theme, w: &mut Window, cx: &mut Cx) {
        if self.change_preferences(cx, |p| p.theme = theme) {
            self.apply_theme(w, cx);
        }
    }

    pub(super) fn choose_appearance(&mut self, next: Appearance, w: &mut Window, cx: &mut Cx) {
        if self.appearance == next || !self.saved_preference(next.save(&self.dir), cx) {
            return;
        }
        let recolor = self.appearance.accent != next.accent;
        self.appearance = next;
        if recolor {
            self.apply_theme(w, cx);
            self.sync_table(false, cx);
        }
    }

    pub(in crate::ui) fn choose_language(
        &mut self,
        language: Language,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.change_preferences(cx, |p| p.language = language) {
            self.localize(w, cx);
        }
    }

    pub(in crate::ui) fn motion_index(&self) -> usize {
        MOTION
            .iter()
            .position(|v| *v == self.ui.reduced_motion)
            .unwrap_or_default()
    }

    pub(in crate::ui) fn motion_labels(&self) -> [&'static str; 3] {
        [
            self.t("跟随系统", "System"),
            self.t("流畅动画", "Smooth"),
            self.t("减少动效", "Reduced"),
        ]
    }

    pub(in crate::ui) fn choose_motion(&mut self, index: usize, cx: &mut Cx) -> bool {
        let Some(&preference) = MOTION.get(index) else {
            return false;
        };
        if !self.change_interface(cx, |ui| ui.reduced_motion = preference) {
            return false;
        }
        if self.page == Page::Settings && self.guide.is_none() {
            self.preferences.demo = !self.preferences.demo;
        }
        true
    }

    pub(super) fn interval_index(&self) -> usize {
        REFRESH_INTERVALS
            .iter()
            .position(|v| *v == self.prefs.refresh_seconds)
            .unwrap_or_default()
    }

    pub(super) fn choose_interval(&mut self, index: usize, cx: &mut Cx) {
        let Some(&seconds) = REFRESH_INTERVALS.get(index) else {
            return;
        };
        if self.change_preferences(cx, |p| p.refresh_seconds = seconds) {
            self.preferences.refreshed = None;
            // If a read is in flight its completion will start the new period.
            self.auto_refresh
                .restart(if self.loading { 0 } else { seconds });
            self.sync_refresh_timer(cx);
        }
    }

    /// The selected surface moves independently of the hit regions. On a
    /// second choice GPUI continues from the in-flight position.
    pub(in crate::ui) fn choice<const N: usize>(
        &self,
        id: &'static str,
        labels: [&'static str; N],
        active: usize,
        w: &mut Window,
        cx: &mut Cx,
        select: fn(&mut Shell, usize, &mut Window, &mut Cx),
    ) -> Div {
        let c = self.c;
        let position = motion::position(id, active, design::SELECTION_TIME, w, cx);
        let mut track = line().w_full().h_full().relative().child(
            div()
                .absolute()
                .h_full()
                .w(relative(1. / N as f32))
                .left(relative(position / N as f32))
                .top_0()
                .rounded(px(7.))
                .bg(c.surface)
                .shadow_sm()
                .border_1()
                .border_color(c.line),
        );
        for (i, label) in labels.into_iter().enumerate() {
            let selected = i == active;
            let color = if selected { c.accent } else { c.muted };
            track = track.child(
                line()
                    .id((id, i))
                    .role(Role::Tab)
                    .aria_label(label)
                    .aria_selected(selected)
                    .focusable()
                    .tab_stop(
                        selected
                            || self.page != Page::Settings
                            || self.preferences.active == Section::Appearance,
                    )
                    .border_1()
                    .border_color(gpui::transparent_black())
                    .focus_visible(move |v| v.border_color(c.accent))
                    .justify_center()
                    .flex_1()
                    .h_full()
                    .gap_1()
                    .rounded(px(7.))
                    .when(!selected, |v| {
                        v.cursor_pointer()
                            .hover(move |v| v.bg(c.accent.alpha(0.06)))
                    })
                    .active(|v| v.opacity(0.7))
                    // A check sits beside the label without changing its centre.
                    .child(
                        line()
                            .relative()
                            .when(selected, |v| {
                                v.child(line().absolute().right(relative(1.)).pr_1().child(icon(
                                    I::Check,
                                    14.,
                                    color,
                                )))
                            })
                            .child(
                                text(label, 13., color)
                                    .whitespace_nowrap()
                                    .when(selected, |v| v.font_weight(gpui::FontWeight::SEMIBOLD)),
                            ),
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.preferences.by_keyboard = false;
                        if !selected {
                            select(s, i, w, cx);
                        }
                        // A mouse click gives the segment focus before the selection.
                        // Return it so Enter immediately works on the new preview/read.
                        s.focus.focus(w, cx);
                        cx.notify();
                    })),
            );
        }
        line()
            .h(px(if self.short { 40. } else { 44. }))
            .w_full()
            .flex_shrink_0()
            .rounded(px(10.))
            .bg(c.hover)
            .p(px(4.))
            .child(track)
    }
}
