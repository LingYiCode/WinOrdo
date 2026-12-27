use super::*;
use gpui::Hsla;
use gpui_kit::component::{Sizable, spinner::Spinner, switch::Switch, tooltip::Tooltip};
use std::path::Path;
use winordo::updates::{self, CURRENT, Failure, PROJECT, Updates, VERSION};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum AboutControl {
    Notes,
    Check,
    Automatic,
    Repository,
    Guide,
    Feedback,
    Releases,
    License,
    Components,
}

impl AboutControl {
    pub(in crate::ui) const ALL: [Self; 9] = [
        Self::Notes,
        Self::Check,
        Self::Automatic,
        Self::Repository,
        Self::Guide,
        Self::Feedback,
        Self::Releases,
        Self::License,
        Self::Components,
    ];

    pub(in crate::ui) const fn label(self, en: bool) -> &'static str {
        let (zh, english) = match self {
            Self::Notes => ("本版更新", "What's new"),
            Self::Check => ("检查更新", "Check for updates"),
            Self::Automatic => ("自动检查更新", "Check for updates automatically"),
            Self::Repository => ("项目主页", "Repository"),
            Self::Guide => ("使用指南", "User guide"),
            Self::Feedback => ("问题反馈", "Feedback"),
            Self::Releases => ("历史版本", "All releases"),
            Self::License => ("AGPL-3.0-only", "AGPL-3.0-only"),
            Self::Components => ("开源组件", "Components"),
        };
        if en { english } else { zh }
    }

    pub(in crate::ui) fn exact(query: &str) -> Option<Self> {
        let query = query.trim();
        Self::ALL
            .into_iter()
            .find(|item| item.label(false) == query || item.label(true).eq_ignore_ascii_case(query))
    }

    // Direct children of about_pane, measured by GPUI before its first paint.
    pub(super) fn group(self) -> usize {
        match self {
            Self::Notes => 0,
            Self::Check | Self::Automatic => 1,
            Self::Repository | Self::Guide | Self::Feedback => 3,
            Self::Releases | Self::License | Self::Components => 4,
        }
    }
}

pub(in crate::ui) struct ReleaseCheck {
    settings: Updates,
    timer: Option<gpui::Task<()>>,
    checking: bool,
    save_failed: bool,
    elevated: Option<bool>,
}

impl ReleaseCheck {
    pub(in crate::ui) fn load(dir: &Path) -> Self {
        let loaded = Updates::load(dir);
        Self {
            timer: None,
            checking: false,
            save_failed: loaded.is_err(),
            // Never silently enable network access after a config read error.
            settings: loaded.unwrap_or_else(|_| Updates {
                automatic: false,
                ..Updates::default()
            }),
            elevated: native::updates::elevated(),
        }
    }
}

fn available_label(state: &Updates, en: bool) -> Option<String> {
    let version = state.available()?;
    // A failed request retains the last known release, not its check time.
    Some(match (en, state.failure.is_some()) {
        (false, false) => format!("发现新版本 v{version}"),
        (false, true) => format!("上次发现新版 v{version}"),
        (true, false) => format!("v{version} is available"),
        (true, true) => format!("Previously found v{version}"),
    })
}

fn version_entry(state: &Updates, en: bool, c: Colors) -> gpui::Stateful<Div> {
    let current: gpui::SharedString = format!("{} v{VERSION}", Section::About.label(en)).into();
    let available = state.available();
    let caption = match available {
        Some(v) if en => format!("Update v{v}").into(),
        Some(v) => format!("新版 v{v}").into(),
        None => current.clone(),
    };
    let color = if available.is_some() {
        c.accent
    } else {
        c.muted
    };
    line()
        .id("footer-version")
        .role(Role::Button)
        .aria_label(current)
        .aria_keyshortcuts("Ctrl+9")
        .when_some(available_label(state, en), |v, label| {
            v.aria_description(label)
        })
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .h(px(design::FOOTER_HEIGHT - 5.))
        .max_w(px(160.))
        .flex_shrink_0()
        .px_2()
        .gap(px(5.))
        .rounded(px(design::RADIUS_CONTROL))
        .border_1()
        .border_color(c.line)
        .bg(c.surface)
        .focus_visible(move |v| v.border_color(c.accent))
        .when_else(
            available.is_some(),
            |v| v.bg(c.tint).child(icon(I::ArrowDownToLine, 15., color)),
            |v| v.child(Section::About.icon(false, 15., color)),
        )
        .hover(move |v| v.bg(c.hover))
        .active(|v| v.opacity(0.75))
        .child(text(caption, design::CAPTION, color).min_w_0().truncate())
}

fn release_lines(en: bool) -> impl Iterator<Item = &'static str> {
    let notes = if en {
        "Compare total CPU usage with service CPU usage to find out what slowed down your PC.

## Investigate CPU usage
- Open Services → Usage to compare total CPU, service CPU and the service working set. Filters affect only table totals. Shared processes count once.
- Select CPU leaders to see the five busiest processes over about three seconds. Open a process to see its services, or press Esc to cancel sampling.
- Drag across the chart to review average and peak service CPU alongside activity during that period. Process rankings require a manual sample.

## Search and appearance
- Service and task searches highlight matches and identify hidden fields such as accounts and startup commands.
- Select an hour with failures in Overview to see activity during that hour.
- In Settings, choose an accent color, list text size and density for light and dark themes. Reduce motion for page changes and the welcome tour."
    } else {
        include_str!(concat!(
            "../../../docs/releases/v",
            env!("CARGO_PKG_VERSION"),
            ".md"
        ))
    };
    notes
        .lines()
        .take_while(|line| !line.starts_with("## 安装"))
        .filter(|line| !line.is_empty() && !line.starts_with("# "))
}

fn release_heading(index: usize, title: &'static str, color: Hsla) -> gpui::Stateful<Div> {
    strong(title, 15., color)
        .mt_2()
        .id(("release-heading", index))
        .role(Role::Heading)
        // GPUI forwards this unchanged. AccessKit adds one for the Windows UIA level.
        .aria_level(1)
        .aria_label(title)
}

impl Shell {
    pub(super) fn notes_focus(&self, cx: &Cx) -> &FocusHandle {
        self.preferences
            .notes_focus
            .get_or_init(|| cx.focus_handle().tab_stop(true))
    }

    fn about_target(&self, control: AboutControl) -> Option<&FocusHandle> {
        self.preferences.jump_focus(SettingControl::About(control))
    }

    fn check_delay(&self) -> Option<Duration> {
        self.releases.settings.delay(
            Local::now().timestamp(),
            self.ui.guide_completed && self.guide.is_none(),
        )
    }

    pub(in crate::ui) fn schedule_release_check(&mut self, cx: &Cx) {
        if self.releases.checking || !self.releases.settings.automatic || self.guide.is_some() {
            self.releases.timer = None;
            return;
        }
        if self.releases.timer.is_some() {
            return;
        }
        let Some(delay) = self.check_delay() else {
            return;
        };
        let timer = cx.background_executor().timer(delay);
        self.releases.timer = Some(cx.spawn(async move |weak, cx| {
            timer.await;
            let _ = weak.update(cx, |shell, cx| {
                shell.releases.timer = None;
                shell.check_release(false, cx);
            });
        }));
    }

    pub(super) fn check_release(&mut self, manual: bool, cx: &mut Cx) {
        if self.releases.checking || (!manual && self.check_delay().is_none()) {
            return;
        }
        self.releases.timer = None;
        self.releases.checking = true;
        cx.notify();
        self.job(
            cx,
            || Ok(native::updates::latest()),
            move |s, response, cx| {
                s.releases.checking = false;
                if !manual && !s.releases.settings.automatic {
                    return;
                }
                let state = &mut s.releases;
                state.settings.record(
                    Local::now().timestamp(),
                    response.unwrap_or(Err(Failure::Network)),
                );
                state.save_failed = state.settings.save(&s.dir).is_err();
                let on_page = s.page == Page::Settings && s.preferences.active == Section::About;
                if !on_page && (manual || s.releases.settings.available().is_some()) {
                    s.acknowledge(s.release_status().0, cx);
                }
                s.schedule_release_check(cx);
            },
        );
    }

    pub(in crate::ui) fn update_switch(&self, id: &'static str, cx: &Cx) -> Switch {
        Switch::new(id)
            .checked(self.releases.settings.automatic)
            .color(self.c.primary)
            .accessibility_label(AboutControl::Automatic.label(self.en()))
            .on_change(cx.listener(|s, automatic: &bool, _, cx| {
                let mut next = s.releases.settings.clone();
                next.automatic = *automatic;
                if s.saved_preference(next.save(&s.dir), cx) {
                    s.releases.settings = next;
                    s.releases.save_failed = false;
                    s.releases.timer = None;
                    s.schedule_release_check(cx);
                }
            }))
    }

    fn release_status(&self) -> (String, I, Hsla) {
        let state = &self.releases.settings;
        let c = self.c;
        if self.releases.checking {
            return (
                self.t("正在检查更新…", "Checking for updates…").into(),
                I::RefreshCw,
                c.accent,
            );
        }
        if let Some(message) = available_label(state, self.en()) {
            return (message, I::ArrowDownToLine, c.accent);
        }
        if state.failure.is_some() {
            return (
                self.t("检查更新失败", "Update check failed").into(),
                I::CircleAlert,
                c.warn,
            );
        }
        if let Some(version) = state.latest.as_ref() {
            if version < &*CURRENT {
                return (
                    self.t("当前版本高于最新正式版", "Ahead of the latest release")
                        .into(),
                    I::Info,
                    c.accent,
                );
            }
            return (
                self.t("已是最新版本", "You're up to date").into(),
                I::CircleCheck,
                c.good,
            );
        }
        (
            self.t("软件更新", "Software updates").into(),
            I::RefreshCw,
            c.accent,
        )
    }

    fn check_message(&self) -> String {
        let state = &self.releases.settings;
        if self.releases.checking {
            return self
                .t(
                    "正在向 GitHub 查询正式版号",
                    "Checking the latest GitHub release",
                )
                .into();
        }
        let Some(when) = state
            .checked_at
            .and_then(chrono::DateTime::from_timestamp_secs)
        else {
            return self
                .t(
                    "尚未检查 · 仅接收正式版",
                    "Not checked yet · Stable releases",
                )
                .into();
        };
        let local = when
            .with_timezone(&Local)
            .format("%Y-%m-%d %H:%M:%S")
            .to_string();
        let label = if state.failure.is_some() {
            self.t("上次尝试", "Last attempt")
        } else {
            self.t("上次检查", "Last checked")
        };
        format!("{label}  {local}")
    }

    fn release_error(&self, error: Failure) -> &'static str {
        match error {
            Failure::Timeout => self.t(
                "连接超时，请稍后重试。",
                "The connection timed out. Try again later.",
            ),
            Failure::Limited => self.t(
                "GitHub 暂时限制了访问，请稍后重试。",
                "GitHub temporarily limited access. Try again later.",
            ),
            Failure::Unavailable => self.t(
                "暂时无法获取正式版，请稍后重试。",
                "Releases are temporarily unavailable. Please try again.",
            ),
            Failure::SecureConnection => self.t(
                "安全连接失败，请检查系统时间和网络。",
                "Secure connection failed. Check your clock and network.",
            ),
            Failure::Network => self.t(
                "无法连接 GitHub，请检查网络或系统代理。",
                "Cannot reach GitHub. Check your network or proxy.",
            ),
            Failure::InvalidResponse => self.t(
                "未能确认正式版号，请稍后重试。",
                "Could not verify the release version. Try again later.",
            ),
        }
    }

    pub(in crate::ui) fn version_button(&self, cx: &Cx) -> impl IntoElement {
        let tip = self.t("关于与更新", "About and updates");
        version_entry(&self.releases.settings, self.en(), self.c)
            .tooltip(move |w, cx| {
                Tooltip::new(tip)
                    .key_binding(Some(Kbd::label("Ctrl+9")))
                    .build(w, cx)
            })
            .on_click(cx.listener(|s, _, w, cx| s.open_setting(Section::About, w, cx)))
    }

    fn update_card(&self, cx: &Cx) -> Div {
        let c = self.c;
        let state = &self.releases.settings;
        let checking = self.releases.checking;
        let new_version = state.available();
        let (status, glyph, ink) = self.release_status();
        let action = if checking {
            self.t("检查中", "Checking")
        } else if state.failure.is_some() {
            self.t("重试", "Retry")
        } else {
            AboutControl::Check.label(self.en())
        };
        let check = self
            .button(
                "check-for-update",
                action,
                None,
                if new_version.is_some() {
                    Tone::Neutral
                } else {
                    Tone::Primary
                },
                cx,
                |s, _, cx| s.check_release(true, cx),
            )
            .w(px(if self.en() { 144. } else { 96. }))
            .aria_label(action)
            .focus_visible(move |v| v.border_color(c.text))
            .when_some(self.about_target(AboutControl::Check), |v, focus| {
                v.track_focus(&focus.clone().tab_stop(!checking))
                    .focus(move |v| v.border_color(c.text))
            })
            .when(checking, |v| v.opacity(0.58).cursor_default())
            .map(|button| read_button(button, checking));
        let summary = line()
            .gap_2()
            .child(
                line()
                    .justify_center()
                    .size(px(24.))
                    .flex_shrink_0()
                    .when(checking && !cx.reduce_motion(), |v| {
                        v.child(Spinner::new().small().color(ink))
                    })
                    .when(!checking || cx.reduce_motion(), |v| {
                        v.child(icon(glyph, 19., ink))
                    }),
            )
            .child(
                stack()
                    .gap(px(2.))
                    .flex_1()
                    .min_w_0()
                    .child(strong(status, 15., c.text))
                    .child(text(self.check_message(), 12., c.muted)),
            )
            // The release link must never appear under the pointer that started the check.
            .when_some(new_version, |v, version| {
                let url = updates::release_url(version);
                let label = self.t("查看新版", "View release");
                v.child(
                    self.button(
                        "view-upgrade",
                        label,
                        Some(I::ArrowUpRight),
                        Tone::Primary,
                        cx,
                        move |_, _, cx| cx.open_url(&url),
                    )
                    .role(Role::Button)
                    .aria_label(label)
                    .focusable()
                    .tab_stop(true)
                    .map(reveal_on_focus),
                )
            })
            .child(check);
        let hint = if !state.automatic {
            self.t(
                "已关闭自动检查，仅在你点击时查询。",
                "Only check when you ask.",
            )
        } else if state.failure.is_some() {
            self.t(
                "检查失败后 6 小时重试，随时可以手动检查。",
                "Retry in six hours after a failed check, or check now.",
            )
        } else {
            self.t(
                "首次引导结束 1 分钟后检查，之后每天一次。",
                "Check a minute after the welcome tour, then daily.",
            )
        };
        stack()
            .gap(px(if self.short { 7. } else { 14. }))
            .px(px(if self.short { 11. } else { 18. }))
            .py(px(if self.short { 8. } else { 16. }))
            .rounded(px(design::RADIUS_PANEL))
            .border_1()
            .border_color(c.line)
            .flex_shrink_0()
            .child(summary)
            .when_some(state.failure.filter(|_| !checking), |v, error| {
                v.child(text(self.release_error(error), 13., c.warn).pl(px(32.)))
            })
            .when(self.releases.save_failed, |v| {
                v.child(
                    text(
                        self.t(
                            "更新设置或检查记录无法读写，请检查数据目录。",
                            "Cannot read or save update preferences. Check your data folder.",
                        ),
                        12.,
                        c.warn,
                    )
                    .pl(px(32.)),
                )
            })
            .child(self.divider())
            .child(
                line()
                    .id("about-automatic")
                    .gap_2()
                    // The switch keeps its own Tab stop. Landing on its label
                    // must never change whether the app may check for updates.
                    .map(|row| {
                        self.highlight_group(row, SettingControl::About(AboutControl::Automatic))
                    })
                    .child(
                        line()
                            .size(px(24.))
                            .justify_center()
                            .flex_shrink_0()
                            .child(icon(I::Clock, 19., c.muted)),
                    )
                    .child(
                        stack()
                            .flex_1()
                            .gap(px(2.))
                            .child(strong(
                                AboutControl::Automatic.label(self.en()),
                                14.,
                                c.text,
                            ))
                            .child(text(hint, 12., c.muted)),
                    )
                    .child(self.update_switch("automatic-release-check", cx)),
            )
    }

    fn project_link(
        &self,
        id: &'static str,
        control: AboutControl,
        glyph: I,
        url: String,
        cx: &Cx,
    ) -> impl IntoElement {
        let c = self.c;
        let label = control.label(self.en());
        line()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .aria_description(self.t("在浏览器中打开", "Opens in a browser"))
            .focusable()
            .tab_stop(true)
            .h(px(if self.short { 34. } else { 42. }))
            .px_2()
            .gap_2()
            .flex_1()
            .rounded(px(design::RADIUS_CONTROL))
            .border_1()
            .border_color(c.line.alpha(0.))
            .cursor_pointer()
            .hover(move |v| v.bg(c.hover))
            .focus_visible(move |v| v.bg(c.tint).border_color(c.accent))
            .when_some(self.about_target(control), |v, focus| {
                v.track_focus(focus)
                    .focus(move |v| v.bg(c.tint).border_color(c.accent))
            })
            .active(move |v| v.bg(c.highlight))
            .child(icon(glyph, 16., c.muted))
            .child(text(label, 13., c.text).whitespace_nowrap())
            .child(spacer())
            .child(icon(I::ArrowUpRight, 14., c.subtle))
            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)))
            .map(reveal_on_focus)
    }

    pub(in crate::ui) fn release_notes(&self) -> (String, Div) {
        let c = self.c;
        let title = format!("{} · v{VERSION}", AboutControl::Notes.label(self.en()));
        let mut body = stack().gap_2().pr_2();
        let mut lines = release_lines(self.en()).enumerate().peekable();
        while let Some((index, value)) = lines.next() {
            let Some(heading) = value.strip_prefix("## ") else {
                body = body.child(text(value, design::BODY, c.text));
                continue;
            };
            body = body.child(release_heading(index, heading, c.text));
            let mut list = stack().id(("release-list", index)).role(Role::List).gap_2();
            while let Some((id, item)) = lines.next_if(|(_, line)| line.starts_with("- ")) {
                let item = item.trim_start_matches("- ");
                list = list.child(
                    line()
                        .id(("release-item", id))
                        .role(Role::ListItem)
                        .aria_label(item)
                        .items_start()
                        .gap_2()
                        .child(
                            div()
                                .size(px(5.))
                                .flex_shrink_0()
                                .mt(px(8.))
                                .ml(px(3.))
                                .rounded_full()
                                .bg(c.accent),
                        )
                        .child(text(item, design::BODY, c.text).flex_1().min_w_0()),
                );
            }
            body = body.child(list);
        }
        (title, body)
    }

    pub(super) fn about_pane(&self, cx: &Cx) -> Div {
        let c = self.c;
        let elevation = match self.releases.elevated {
            Some(true) => self.t("管理员权限", "Administrator"),
            Some(false) => self.t("普通权限", "Standard user"),
            None => self.t("权限未知", "Unknown privileges"),
        };
        let notes = AboutControl::Notes.label(self.en());
        let heading = line()
            .gap_3()
            .flex_shrink_0()
            .child(navigation::brand_icon(if self.short { 48. } else { 56. }))
            .child(
                stack()
                    .gap(px(2.))
                    .flex_1()
                    .min_w_0()
                    .child(strong(
                        self.t("关于 WinOrdo · 时序", "About WinOrdo"),
                        if self.short { 20. } else { 22. },
                        c.text,
                    ))
                    .child(text(
                        format!("v{VERSION}  ·  Windows x64  ·  {elevation}"),
                        13.,
                        c.muted,
                    )),
            )
            .child(
                self.button(
                    "about-changes",
                    notes,
                    Some(I::FileClock),
                    Tone::Neutral,
                    cx,
                    |s, _, _| s.dialog = Some(Dialog::ReleaseNotes),
                )
                .role(Role::Button)
                .aria_label(notes)
                .track_focus(self.notes_focus(cx))
                .when(self.about_target(AboutControl::Notes).is_some(), |v| {
                    v.focus(move |v| v.border_color(c.accent))
                })
                .map(reveal_on_focus),
            );
        let guide = if self.en() {
            "docs/readme-en.md"
        } else {
            "docs/guide.md"
        };
        let links = line()
            .gap_2()
            .child(self.project_link(
                "about-source",
                AboutControl::Repository,
                I::Boxes,
                PROJECT.into(),
                cx,
            ))
            .child(self.project_link(
                "about-guide",
                AboutControl::Guide,
                I::ListChecks,
                format!("{PROJECT}/blob/main/{guide}"),
                cx,
            ))
            .child(self.project_link(
                "about-issues",
                AboutControl::Feedback,
                I::CircleQuestionMark,
                format!("{PROJECT}/issues"),
                cx,
            ));
        let licensing = line()
            .gap_2()
            .child(self.project_link(
                "about-history",
                AboutControl::Releases,
                I::FileClock,
                format!("{PROJECT}/releases"),
                cx,
            ))
            .child(self.project_link(
                "about-license",
                AboutControl::License,
                I::Shield,
                format!("{PROJECT}/blob/main/LICENSE"),
                cx,
            ))
            .child(self.project_link(
                "about-libraries",
                AboutControl::Components,
                I::Layers,
                format!("{PROJECT}/blob/main/docs/development.md#工程与许可"),
                cx,
            ));
        let privacy = self.t(
            "仅向 GitHub 查询正式版号，不上传本机清单，不自动下载或安装。",
            "Only checks the GitHub release tag. No inventory uploads or automatic installs.",
        );
        let group = |id: &'static str, title: &'static str, row: Div| {
            stack()
                .id(id)
                .role(Role::Group)
                .aria_label(title)
                .flex_shrink_0()
                .gap(px(if self.short { 4. } else { 6. }))
                .child(
                    line()
                        .gap_3()
                        .child(strong(title, 13., c.muted))
                        .child(div().flex_1().h(px(1.)).bg(c.line)),
                )
                .child(row)
        };
        stack()
            .gap(px(if self.short { 8. } else { 15. }))
            .flex_shrink_0()
            .child(heading)
            .child(self.update_card(cx))
            .child(self.note(I::ShieldCheck, privacy))
            .child(group(
                "about-project",
                self.t("项目资源", "Project resources"),
                links,
            ))
            .child(group(
                "about-licensing",
                self.t("版本与许可", "Releases and licenses"),
                licensing,
            ))
            .when(!self.short, |v| {
                v.child(text("© 2026 WinOrdo contributors", 12., c.subtle))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_notes_keep_both_topics_without_installation_instructions() {
        for en in [false, true] {
            let mut lines = release_lines(en);
            assert!(lines.next().unwrap().contains("CPU"));
            let mut counts = Vec::new();
            for line in lines {
                if line.starts_with("## ") {
                    counts.push(0);
                } else {
                    assert!(line.starts_with("- "), "{line}");
                    *counts.last_mut().unwrap() += 1;
                }
            }
            assert_eq!(counts, [3, 3]);
        }
    }

    #[test]
    fn release_headings_expose_their_text_and_level_to_accesskit() {
        use gpui::{Element, accesskit::Node};

        let heading = release_heading(1, "搜索与界面", gpui::rgb(0).into());
        let mut node = Node::new(heading.a11y_role().unwrap());
        heading.write_a11y_info(&mut node);
        assert_eq!(node.role(), Role::Heading);
        assert_eq!(node.level(), Some(1));
        assert_eq!(node.label(), Some("搜索与界面"));
    }

    #[test]
    fn footer_keeps_the_installed_version_and_shortcut_when_an_update_is_available() {
        use gpui::{Element, accesskit::Node};

        let mut state = Updates::default();
        let mut newer = CURRENT.clone();
        newer.patch += 1;
        for available in [false, true] {
            if available {
                state.record(10, Ok(newer.clone()));
            }
            for (en, name) in [(false, "关于"), (true, "About")] {
                let entry = version_entry(&state, en, design::palette(false, Accent::Azure));
                let mut node = Node::new(entry.a11y_role().unwrap());
                entry.write_a11y_info(&mut node);
                assert_eq!(node.role(), Role::Button);
                assert_eq!(node.label(), Some(format!("{name} v{VERSION}").as_str()));
                assert_eq!(node.keyboard_shortcut(), Some("Ctrl+9"));
                assert_eq!(node.description(), available_label(&state, en).as_deref());
            }
        }
    }

    #[test]
    fn failed_recheck_labels_the_available_version_as_previously_found() {
        let mut newer = CURRENT.clone();
        newer.patch += 1;
        let mut state = Updates::default();
        state.record(10, Ok(newer.clone()));
        assert_eq!(
            available_label(&state, true),
            Some(format!("v{newer} is available"))
        );
        state.record(20, Err(Failure::Network));
        assert_eq!(
            available_label(&state, true),
            Some(format!("Previously found v{newer}"))
        );
        assert_eq!(
            available_label(&state, false),
            Some(format!("上次发现新版 v{newer}"))
        );
        state.record(30, Ok(CURRENT.clone()));
        assert_eq!(available_label(&state, false), None);
    }
}
