use super::*;
use gpui_kit::component::switch::Switch;

impl Shell {
    pub(super) fn shortcut_panel(&self, head: Div, groups: Div, inset: f32) -> Div {
        stack()
            .size_full()
            .child(
                head.flex_shrink_0()
                    .px(px(inset))
                    .pt(px(if self.short { 10. } else { inset }))
                    .pb(px(7.))
                    .child(text(
                        self.t("翻阅", "Scroll"),
                        design::CAPTION,
                        self.c.muted,
                    ))
                    .child(Kbd::label("Page Up"))
                    .child(Kbd::label("Page Down")),
            )
            .child(
                self.preferences.content_area(
                    stack()
                        .id("shortcut-groups")
                        .child(groups.px(px(inset)).pb(px(inset))),
                ),
            )
    }

    pub(super) fn keys_pane(&self) -> Div {
        let c = self.c;
        let mut body = stack().flex_shrink_0().w_full().gap_3();
        for (index, (title, entries)) in [
            (
                self.t("全局导航", "Navigation"),
                &[
                    (self.t("快速跳转", "Quick jump"), "Ctrl+K"),
                    (
                        self.t("搜索或筛选当前列表", "Search or filter list"),
                        "Ctrl+F",
                    ),
                    (self.t("后退 / 前进", "Back / Forward"), "Alt+← / Alt+→"),
                    (self.t("打开设置", "Open settings"), "Ctrl+,"),
                    (self.t("关于与更新", "About and updates"), "Ctrl+9"),
                    (self.t("切换到指定页面", "Open a tab"), "Ctrl+1 … 8"),
                    (
                        self.t("下一个 / 上一个页面", "Next / Previous tab"),
                        "Ctrl+Tab / Ctrl+Shift+Tab",
                    ),
                    (self.t("立即刷新", "Refresh now"), "F5 / Ctrl+R"),
                    (self.t("取消 / 清空搜索", "Cancel / Clear search"), "Esc"),
                ][..],
            ),
            (
                self.t("设置", "Settings"),
                &[
                    (
                        self.t("上一个 / 下一个分类", "Previous / Next category"),
                        "↑ / ↓",
                    ),
                    (
                        self.t("首个 / 末个分类", "First / Last category"),
                        "Home / End",
                    ),
                    (
                        self.t("翻阅当前分类", "Scroll current section"),
                        "Page Up / Page Down",
                    ),
                    (
                        self.t("调整动效或刷新间隔", "Change motion or refresh interval"),
                        "← / →",
                    ),
                    (
                        self.t("页面动效 · 切换预览", "Page motion · Switch preview"),
                        "Enter",
                    ),
                    (
                        self.t("列表刷新 · 立即刷新", "List refresh · Refresh now"),
                        "Enter",
                    ),
                    (
                        self.t("关于 · 检查更新", "About · Check for updates"),
                        "Enter",
                    ),
                    (
                        self.t("有焦点时激活对应按钮", "Activate the focused button"),
                        "Enter / Space",
                    ),
                    (self.t("重新查看引导", "Replay tour"), "F1"),
                ],
            ),
            (
                self.t("执行日历", "Calendar"),
                &[
                    (self.t("前一天 / 后一天", "Previous / Next day"), "← / →"),
                    (self.t("上一周 / 下一周", "Previous / Next week"), "↑ / ↓"),
                    (
                        self.t("上一期 / 下一期", "Previous / Next period"),
                        "Page Up / Page Down",
                    ),
                    (self.t("回到今天", "Go to today"), "Home"),
                ],
            ),
            (
                self.t("列表与工具", "Lists and tools"),
                &[
                    (
                        self.t("上下选择 / 打开结果", "Select / Open result"),
                        "↑ ↓ / Enter",
                    ),
                    (self.t("资源表逐点回看", "Step through usage"), "← / →"),
                    (
                        self.t("调整采样区间", "Adjust usage range"),
                        "Shift+← / Shift+→",
                    ),
                    (self.t("展开或收起分支", "Toggle branch"), "Ctrl+/"),
                    (
                        self.t("选择应用查看关联服务", "Find an app’s services"),
                        "Ctrl+O",
                    ),
                    (self.t("新建计划任务", "New task"), "Ctrl+N"),
                ],
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let mut group = stack()
                .flex_shrink_0()
                .gap(px(if self.short { 2. } else { 3. }))
                .child(
                    strong(title, 14., c.accent)
                        .id(("shortcut-heading", index))
                        .role(Role::Heading)
                        .aria_level(1)
                        .aria_label(title),
                )
                .child(self.divider());
            for &(name, shortcut) in entries {
                group = group.child(
                    line()
                        .h(px(if self.short { 24. } else { 28. }))
                        .gap_2()
                        .child(text(name, 13., c.text))
                        .child(spacer())
                        .child(Kbd::label(shortcut)),
                );
            }
            body = body.child(group);
        }
        body
    }

    fn copy_data_path(&self, cx: &Cx) -> impl IntoElement {
        self.button(
            "prefs-copy",
            self.t("复制路径", "Copy path"),
            Some(I::Copy),
            Tone::Neutral,
            cx,
            |s, _, cx| {
                cx.write_to_clipboard(gpui::ClipboardItem::new_string(s.dir.display().to_string()));
                s.acknowledge(
                    s.t("已复制数据目录路径", "Folder path copied").to_owned(),
                    cx,
                );
            },
        )
        .aria_description(self.t(
            "本地数据目录的完整路径",
            "Full path to the local data folder",
        ))
        .focusable()
        .tab_stop(true)
        .map(reveal_on_focus)
    }

    fn startup_access(&self, cx: &Cx) -> Div {
        let c = self.c;
        let label = SettingControl::StartupAccess.label(self.en());
        let toggle = Switch::new("request-admin-on-start")
            .checked(self.request_admin_on_start())
            .color(c.primary)
            .accessibility_label(label)
            .on_change(cx.listener(|s, enabled: &bool, _, cx| {
                s.set_request_admin_on_start(*enabled, cx);
            }));
        stack()
            .flex_shrink_0()
            .gap_1()
            .child(
                line()
                    .gap_2()
                    .child(strong(label, design::BODY, c.text).flex_1())
                    .child(toggle),
            )
            .child(text(
                self.t(
                    "此设置仅适用于当前账户和程序位置。开启后，每次正常启动都会请求 Windows 授权。取消后仍以普通权限运行。",
                    "When enabled, Windows asks on each normal launch of this copy for your account. Cancel to continue with standard access.",
                ),
                13.,
                c.muted,
            ))
            .when(self.elevated() == Some(true), |group| {
                group.child(text(
                    self.t(
                        "若使用了其他管理员账户，下次启动时取消 UAC，即可在原账户中更改此设置。",
                        "Used another administrator account? Cancel UAC at the next launch to change this setting for the original account.",
                    ),
                    13.,
                    c.muted,
                ))
            })
    }

    pub(super) fn data_pane(&self, cx: &Cx) -> Div {
        let c = self.c;
        let local = self.t("本地数据", "Local data");
        let mut files = stack()
            .id("data-files")
            .role(Role::List)
            .aria_label(self.t("文件用途", "Local files and their purpose"))
            .flex_shrink_0()
            .gap(px(if self.short { 5. } else { 8. }));
        for (file, note) in [
            (
                "config.toml",
                self.t(
                    "主题、语言与列表刷新间隔",
                    "Theme, language and refresh interval",
                ),
            ),
            (
                "interface.toml",
                self.t(
                    "首次引导、页面动效与列表密度",
                    "Tour, page motion and row density",
                ),
            ),
            (
                "appearance.toml",
                self.t("强调色与列表字号", "Accent color and list text size"),
            ),
            (
                "updates.toml",
                self.t(
                    "更新偏好、检查时间与结果",
                    "Update preference, last check time and result",
                ),
            ),
            (
                "history.sqlite3",
                self.t("操作记录与配置快照", "Operation history and snapshots"),
            ),
        ] {
            files = files.child(data_file(file, note, c));
        }
        stack()
            .w_full()
            .flex_shrink_0()
            .gap(px(if self.short { 9. } else { 14. }))
            .child(
                stack()
                    .flex_shrink_0()
                    .gap_2()
                    .child(
                        line()
                            .gap_2()
                            .child(strong(Section::Data.label(self.en()), 19., c.text))
                            .child(spacer())
                            .child(text(self.t("当前进程", "This session"), 13., c.muted))
                            .child(pill(self.access_label(), c.muted)),
                    )
                    .child(self.highlight_group(
                        self.startup_access(cx).id("startup-access-group"),
                        SettingControl::StartupAccess,
                    )),
            )
            .child(self.divider())
            .child(
                line()
                    .child(
                        strong(local, 16., c.text)
                            .id("data-heading")
                            .role(Role::Heading)
                            .aria_level(1)
                            .aria_label(local),
                    )
                    .child(spacer())
                    .child(self.copy_data_path(cx)),
            )
            .child(
                line()
                    .items_start()
                    .gap_2()
                    .bg(c.nav)
                    .rounded(px(7.))
                    .px_3()
                    .py_2()
                    .child(icon(I::FolderOpen, 16., c.muted).mt(px(1.)))
                    .child(text(self.dir.display().to_string(), 13., c.text).flex_1().min_w_0()),
            )
            .child(
                stack()
                    .flex_shrink_0()
                    .gap_1()
                    .child(file_columns(
                        strong(self.t("文件", "File"), 12., c.muted),
                        strong(self.t("用途", "Purpose"), 12., c.muted),
                    ))
                    .child(self.divider())
                    .child(files),
            )
            .child(self.divider())
            .child(self.note(
                I::ShieldCheck,
                self.t(
                    "数据只保存在本地。任务 XML 可能含有私密参数，请妥善保管备份和导出文件。",
                    "Data stays on this computer. Protect backups and exports because task XML can contain private arguments.",
                ),
            ))
            .when(!self.data.warnings.is_empty(), |pane| {
                let title = self.t("数据受限", "Data limitations");
                pane.child(
                    stack()
                        .flex_shrink_0()
                        .gap_1()
                        .child(
                            line()
                                .gap_2()
                                .child(icon(I::CircleAlert, 15., c.warn))
                                .child(strong(title, 13., c.warn)
                                    .id("data-limitations")
                                    .role(Role::Heading)
                                    .aria_level(1)
                                    .aria_label(title)),
                        )
                        .children(self.data.warnings.iter().map(|message| {
                            text(self.data_warning(message), 12., c.text).pl(px(22.))
                        })),
                )
            })
    }
}

fn file_columns(name: Div, purpose: Div) -> Div {
    line()
        .items_start()
        .gap_3()
        .child(name.w(px(140.)).flex_shrink_0())
        .child(purpose.flex_1().min_w_0())
}

fn data_file(file: &'static str, purpose: &'static str, c: Colors) -> gpui::Stateful<Div> {
    file_columns(text(file, 13., c.text), text(purpose, 13., c.muted))
        .id(file)
        .role(Role::ListItem)
        .aria_label(file)
        .aria_description(purpose)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_files_expose_their_name_and_purpose_together() {
        use gpui::{Element, accesskit::Node};

        let colors = design::palette(false, Accent::Azure);
        for purpose in ["操作记录与配置快照", "Operation history and snapshots"] {
            let row = data_file("history.sqlite3", purpose, colors);
            let mut node = Node::new(row.a11y_role().unwrap());
            row.write_a11y_info(&mut node);
            assert_eq!(node.role(), Role::ListItem);
            assert_eq!(node.label(), Some("history.sqlite3"));
            assert_eq!(node.description(), Some(purpose));
        }
    }
}
