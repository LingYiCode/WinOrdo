//! The final guide page stages one profile preference. Only Finish may apply it.
use super::*;

impl AdminChoice {
    fn commit(self, completed: bool, save: impl FnOnce(bool) -> bool) -> bool {
        match self {
            Self::Unchanged => false,
            Self::Save(enabled) => {
                if completed || !enabled {
                    save(enabled);
                }
                false
            }
            Self::RequestNow => completed && save(true),
        }
    }
}

// Only a newly enabled preference reaches this worker. A previous opt-in is
// never cleared by replaying the tour after a cancelled startup prompt.
fn undo_failed_request(outcome: Elevation, undo: impl FnOnce() -> bool) -> Option<bool> {
    match outcome {
        Elevation::Launched | Elevation::AlreadyElevated => None,
        _ => Some(undo()),
    }
}

impl Shell {
    pub(super) fn finish_guide(&mut self, cx: &mut Cx) {
        let Some(tour) = &self.guide else { return };
        let choice = tour.admin_choice(self.request_admin_on_start(), self.elevated());
        let goal = tour.choice.map(Goal::issue);
        let completed =
            self.ui.guide_completed || self.change_interface(cx, |ui| ui.guide_completed = true);
        if choice.commit(completed, |enabled| {
            self.set_request_admin_on_start(enabled, cx)
        }) {
            self.busy = true;
            self.job(
                cx,
                move || Ok(native::elevation::request(goal)),
                |s, result, cx| s.finish_authorization(result.unwrap_or(Elevation::Failed), cx),
            );
        } else if let Some(tour) = &mut self.guide {
            tour.finish();
        }
        cx.notify();
    }

    fn finish_authorization(&mut self, outcome: Elevation, cx: &mut Cx) {
        if outcome == Elevation::Launched {
            cx.quit();
            return;
        }
        self.busy = false;
        if let Some(reset) =
            undo_failed_request(outcome, || self.set_request_admin_on_start(false, cx))
        {
            let hint = if reset {
                self.t("已关闭管理员启动。", "Administrator startup is off.")
            } else {
                self.t(
                    "未能关闭管理员启动，请在设置中重试。",
                    "Could not turn off administrator startup. Retry in Settings.",
                )
            };
            let details = self
                .notice
                .take()
                .map_or_else(|| hint.to_owned(), |msg| format!("{hint}\n\n{msg}"));
            self.notice = elevation_notice(outcome, self.prefs.language, Some(details));
        }
        if let Some(tour) = &mut self.guide {
            tour.finish();
        }
    }

    pub(super) fn safety_body(&self, tour: &Tour, ready: bool, cx: &Cx) -> Div {
        let c = self.c;
        let saved = self.request_admin_on_start();
        let title = self.t("以管理员身份启动？", "Start as administrator?");
        let copy = if tour.ordinary_launch && self.elevated() == Some(false) && !saved {
            self.t(
                "普通权限可查看，修改受保护的项目需要管理员权限。开启后，Windows 将在本次及以后每次正常启动时请求确认，可能需要管理员凭据。取消后仍可普通查看。",
                "Admin rights are optional for viewing and required for protected changes. If enabled, Windows asks now and on each normal launch. You may need admin credentials. Cancel to keep viewing.",
            )
        } else {
            self.t(
                "普通权限可查看，修改受保护的项目需要管理员权限。本次不重启。开启后，Windows 将从下次正常启动起请求确认，可能需要管理员凭据。取消后仍可普通查看。",
                "Admin rights are optional for viewing and required for protected changes. No restart now. If enabled, Windows asks on each normal launch and may need admin credentials. Cancel to keep viewing.",
            )
        };
        let switch = Switch::new("guide-admin")
            .checked(tour.administrator.unwrap_or(saved))
            .color(c.primary)
            .tab_stop(ready)
            .accessibility_label(title)
            .on_change(cx.listener(|s, value: &bool, _, cx| {
                let saved = s.request_admin_on_start();
                if !s.busy
                    && let Some(tour) = &mut s.guide
                    && tour.step == Guide::Safety
                    && tour.body_ready()
                {
                    tour.administrator = (*value != saved).then_some(*value);
                    cx.notify();
                }
            }));
        let mut body = stack()
            .w_full()
            .gap(px(9.))
            .child(
                line()
                    .child(strong(title, 22., c.text))
                    .child(spacer())
                    .child(switch),
            )
            .child(text(copy, 13., c.muted));
        let first = tour.choice.map_or_else(
            || {
                (
                    I::Waypoints,
                    c.accent,
                    self.t("先核对影响范围", "Check dependencies"),
                    self.t(
                        "停止服务前，先查看哪些服务依赖它。",
                        "See what depends on a service before stopping it.",
                    ),
                )
            },
            |goal| goal.next_step(self),
        );
        for (glyph, color, label, note) in [
            first,
            (
                I::ShieldCheck,
                c.good,
                self.t("预览并确认更改", "Preview and confirm changes"),
                self.t(
                    "核对目标、命令和账户。修改前自动备份配置，已执行的程序无法撤回。",
                    "Review the target, command and account. Automatic backups restore settings but cannot undo a run.",
                ),
            ),
        ] {
            body = body.child(
                line()
                    .gap_3()
                    .items_start()
                    .child(
                        line()
                            .size(px(33.))
                            .flex_shrink_0()
                            .justify_center()
                            .rounded(px(10.))
                            .bg(color.alpha(0.1))
                            .child(icon(glyph, 18., color)),
                    )
                    .child(
                        stack()
                            .gap(px(2.))
                            .flex_1()
                            .child(strong(label, 14., c.text))
                            .child(text(note, 12., c.muted)),
                    ),
            );
        }
        body.child(
            line()
                .gap_2()
                .child(
                    text(
                        self.t(
                            "自动检查更新（仅查询 GitHub 版本号）",
                            "Check GitHub for updates automatically",
                        ),
                        13.,
                        c.text,
                    )
                    .flex_1(),
                )
                .child(self.update_switch("guide-update-check", cx).tab_stop(ready)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_skip_and_reverting_the_switch_never_request_again() {
        let mut tour = Tour::new();
        tour.ordinary_launch = true;
        tour.go(Guide::Safety);
        let standard = Some(false);
        assert_eq!(tour.admin_choice(true, standard), AdminChoice::Unchanged);
        tour.administrator = Some(false);
        assert_eq!(tour.admin_choice(true, standard), AdminChoice::Save(false));
        tour.administrator = Some(true);
        assert_eq!(tour.admin_choice(true, standard), AdminChoice::Unchanged);
        tour.close();
        let skipped = tour.admin_choice(false, standard);
        assert!(!skipped.commit(true, |_| panic!("skip wrote the preference")));
    }

    #[test]
    fn a_new_request_needs_both_successful_saves_and_a_plain_standard_launch() {
        let mut tour = Tour::new();
        tour.go(Guide::Explore);
        tour.choose(Goal::Impact);
        tour.go(Guide::Safety);
        tour.administrator = Some(true);
        tour.ordinary_launch = false;
        assert_eq!(
            tour.admin_choice(false, Some(false)),
            AdminChoice::Save(true)
        );
        tour.ordinary_launch = true;
        for status in [None, Some(true)] {
            assert_eq!(tour.admin_choice(false, status), AdminChoice::Save(true));
        }
        let choice = tour.admin_choice(false, Some(false));
        assert!(!choice.commit(false, |_| panic!("the guide was not saved")));
        assert!(!choice.commit(true, |_| false));
        assert!(choice.commit(true, |enabled| enabled));
        tour.finish();
        assert_eq!(tour.destination, Some(Goal::Impact));
    }

    #[test]
    fn only_an_unsuccessful_new_request_reverts_the_preference() {
        for outcome in [Elevation::Launched, Elevation::AlreadyElevated] {
            assert_eq!(
                undo_failed_request(outcome, || panic!("unexpected reset")),
                None
            );
        }
        for outcome in [
            Elevation::Cancelled,
            Elevation::Denied,
            Elevation::Failed,
            Elevation::UnknownElevation,
            Elevation::Skipped,
        ] {
            for saved in [true, false] {
                assert_eq!(undo_failed_request(outcome, || saved), Some(saved));
            }
        }
    }
}
