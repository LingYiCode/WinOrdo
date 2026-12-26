use super::*;

impl Shell {
    pub(super) fn keys_pane(&self) -> Div {
        let c = self.c;
        let mut body = stack().flex_shrink_0().w_full().gap_4();
        for (title, entries) in [
            (
                self.t("设置", "Settings"),
                &[
                    (self.t("切换分类", "Change category"), "↑ / ↓"),
                    (
                        self.t("切换动效或刷新间隔", "Select motion or interval"),
                        "← / →",
                    ),
                    (
                        self.t("切换预览或立即刷新", "Switch preview or refresh"),
                        "Enter",
                    ),
                    (self.t("重新查看引导", "Replay tour"), "F1"),
                ][..],
            ),
            (
                self.t("全局导航", "Navigation"),
                &[
                    (self.t("快速跳转", "Quick jump"), "Ctrl + K"),
                    (
                        self.t("搜索或筛选当前列表", "Search or filter list"),
                        "Ctrl + F",
                    ),
                    (self.t("后退 / 前进", "Back / Forward"), "Alt + ← / →"),
                    (
                        self.t("上一个 / 下一个页面", "Previous / Next tab"),
                        "Ctrl + (Shift) Tab",
                    ),
                    (self.t("切换到指定页面", "Open a tab"), "Ctrl + 1 … 8"),
                    (self.t("打开设置", "Open settings"), "Ctrl + ,"),
                    (self.t("关于与更新", "About and updates"), "Ctrl + 9"),
                    (self.t("立即刷新", "Refresh now"), "F5"),
                    (self.t("取消 / 清空搜索", "Cancel / Clear search"), "Esc"),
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
                        "Shift + ← / →",
                    ),
                    (self.t("展开或收起分支", "Toggle branch"), "Ctrl + /"),
                    (
                        self.t("选择应用查看关联服务", "Find an app’s services"),
                        "Ctrl + O",
                    ),
                    (self.t("新建计划任务", "New task"), "Ctrl + N"),
                ],
            ),
        ] {
            let mut group = stack()
                .flex_shrink_0()
                .gap_1()
                .child(strong(title, 14., c.accent))
                .child(self.divider());
            for &(name, shortcut) in entries {
                group = group.child(
                    line()
                        .h(px(32.))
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

    pub(super) fn data_pane(&self, cx: &Cx) -> Div {
        let c = self.c;
        let copy = self.t("复制路径", "Copy path");
        let mut details = stack()
            .w_full()
            .gap_3()
            .flex_shrink_0()
            .child(
                line()
                    .gap_2()
                    .child(icon(I::Database, 16., c.accent))
                    .child(strong(
                        self.t("本地数据目录", "Local data folder"),
                        14.,
                        c.text,
                    ))
                    .child(spacer())
                    .child(
                        self.button(
                            "prefs-copy",
                            copy,
                            Some(I::Copy),
                            Tone::Neutral,
                            cx,
                            |s, _, cx| {
                                cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                    s.dir.display().to_string(),
                                ));
                                s.acknowledge(
                                    s.t("已复制数据目录路径", "Folder path copied").to_owned(),
                                    cx,
                                );
                            },
                        )
                        .role(Role::Button)
                        .aria_label(copy)
                        .focusable()
                        .tab_stop(true)
                        .focus_visible(move |v| v.border_color(c.accent))
                        .map(reveal_on_focus),
                    ),
            )
            .child(
                text(self.dir.display().to_string(), 13., c.text)
                    .bg(c.nav)
                    .rounded(px(7.))
                    .p_3(),
            );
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
            details = details.child(
                line()
                    .gap_3()
                    .child(text(file, 13., c.text).w(px(151.)))
                    .child(text(note, 13., c.muted).flex_1()),
            );
        }
        details.child(self.divider())
            .child(self.note(I::ShieldCheck,self.t("数据只保存在本地。任务 XML 可能含有私密参数，请妥善保管备份和导出文件。",
                "Data stays on this computer. Protect backups and exports because task XML can contain private arguments.")))
            .children(self.data.warnings.iter().map(|message|text(self.data_warning(message),12.,c.warn)))
    }
}
