//! Selecting a reason to open WinOrdo only chooses a read-only landing page.
//! No action, capture, selection or preference is saved with the choice.
use super::*;
use winordo::interaction::Symptom;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Goal {
    Slow,
    Flash,
    Impact,
}

impl Goal {
    pub const ALL: [Self; 3] = [Self::Slow, Self::Flash, Self::Impact];

    pub fn issue(self) -> Symptom {
        match self {
            Self::Slow => Symptom::Slowdown,
            Self::Flash => Symptom::Popup,
            Self::Impact => Symptom::Impact,
        }
    }

    pub fn icon(self) -> I {
        match self {
            Self::Slow => I::ChartNoAxesCombined,
            Self::Flash => I::ScanSearch,
            Self::Impact => I::Waypoints,
        }
    }

    pub fn caption(self, s: &Shell) -> &'static str {
        match self {
            Self::Slow => s.t("打开资源表", "Open service usage"),
            Self::Flash => s.t("排查闪窗", "Check pop-ups"),
            Self::Impact => s.t("查看影响范围", "Check impact"),
        }
    }

    fn card(self, s: &Shell) -> (&'static str, &'static str) {
        match self {
            Self::Slow => (
                s.t("电脑刚才卡了一下", "My PC just slowed down"),
                s.t(
                    "对比整机和服务 CPU，找出占用高的进程。",
                    "Compare system and service CPU. Check top processes.",
                ),
            ),
            Self::Flash => (
                s.t("黑色窗口一闪而过", "A console window flashed"),
                s.t(
                    "对照时间、程序和计划任务的运行记录。",
                    "Match timestamps, programs and task runs.",
                ),
            ),
            Self::Impact => (
                s.t("停掉服务会影响谁？", "What depends on this service?"),
                s.t(
                    "沿依赖路径检查仍在运行的服务。",
                    "Follow dependency paths to running services.",
                ),
            ),
        }
    }

    pub fn next_step(self, s: &Shell) -> (I, Hsla, &'static str, &'static str) {
        let (name, note) = match self {
            Self::Slow => (
                s.t("先对比两组 CPU 读数", "Compare both CPU readings"),
                s.t(
                    "仍在卡顿就点“谁在占用 CPU”。已经恢复则拖选曲线，查看同一时段的活动。",
                    "Still slow? Try CPU leaders. For a past spike, drag on the chart and check events.",
                ),
            ),
            Self::Flash => (
                s.t("从已有记录开始", "Start with existing records"),
                s.t(
                    "先看最近的任务记录。需要复现时，再手动开启窗口捕捉。",
                    "Check recent task records. Start a trace manually if you need to reproduce it.",
                ),
            ),
            Self::Impact => (
                s.t("选中要检查的服务", "Choose the service to check"),
                s.t(
                    "查看正在运行的关联项。点分支末端的 + 展开，点 − 收起。",
                    "Review running dependents. Use + or − at the end of a branch to toggle it.",
                ),
            ),
        };
        (self.icon(), s.c.accent, name, note)
    }
}

impl Shell {
    pub(super) fn goal_cards(&self, ready: bool, cx: &Cx) -> Div {
        let c = self.c;
        let current = self.guide.as_ref().and_then(|t| t.choice);
        let mut choices = stack().gap(px(6.)).w_full();
        for (i, goal) in Goal::ALL.into_iter().enumerate() {
            let active = current == Some(goal);
            let (name, note) = goal.card(self);
            let color = if active { c.accent } else { c.text };
            let mark = if active {
                motion::reveal(
                    ("guide-choice", i),
                    line()
                        .size(px(23.))
                        .rounded_full()
                        .bg(c.primary)
                        .justify_center()
                        .child(icon(I::Check, 14., gpui::white())),
                    5.,
                )
                .into_any_element()
            } else {
                Kbd::label(["1", "2", "3"][i]).into_any_element()
            };
            choices = choices.child(
                line()
                    .id(("guide-goal", i))
                    .role(gpui::Role::Button)
                    .aria_label(name)
                    .aria_description(note)
                    .aria_toggled(active.into())
                    .aria_keyshortcuts(["1", "2", "3"][i])
                    .focusable()
                    .tab_stop(ready)
                    .cursor_pointer()
                    .h(px(51.))
                    .w_full()
                    .gap_3()
                    .rounded(px(9.))
                    .border_1()
                    .px_3()
                    .bg(if active { c.tint } else { c.surface })
                    .border_color(if active { c.accent } else { c.line })
                    .focus_visible(|v| v.border_color(c.text))
                    .hover(move |el| {
                        el.border_color(c.accent)
                            .bg(if active { c.tint } else { c.hover })
                    })
                    .active(|v| v.opacity(0.82))
                    .child(icon(goal.icon(), 20., c.accent))
                    .child(
                        stack()
                            .flex_1()
                            .child(strong(name, 14., color).truncate())
                            .child(text(note, 12., c.muted).truncate()),
                    )
                    .child(mark)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(tour) = &mut s.guide {
                            tour.choose(goal);
                            cx.notify();
                        }
                    }))
                    .map(reveal_on_focus),
            );
        }
        choices
    }
}
