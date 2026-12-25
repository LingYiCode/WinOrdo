//! A separate, short machine-wide capture only runs on explicit request.
//! Leaving the dialog drops its task. Results never enter the service history.
use super::*;
use native::resources::{CpuRanking, ProcessSnapshot};

impl Shell {
    pub(in crate::ui) fn inspect_cpu(&mut self, cx: &mut Cx) {
        let rt = self.rt.clone();
        let executor = cx.background_executor().clone();
        let task = cx.spawn(async move |weak, cx| {
            // Keep the dialog transition out of the measured interval.
            executor.timer(Duration::from_millis(180)).await;
            let result: Result<CpuRanking> = async {
                let before = rt.spawn_blocking(ProcessSnapshot::start).await??;
                // A continuous spinner makes the monitor itself a CPU leader.
                for remaining in (0..3).rev() {
                    executor.timer(Duration::from_secs(1)).await;
                    if remaining > 0 {
                        let _ = weak.update(cx, |s, cx| {
                            if let Some(Dialog::CheckingCpu { seconds, .. }) = &mut s.dialog {
                                *seconds = remaining;
                                cx.notify();
                            }
                        });
                    }
                }
                rt.spawn_blocking(move || before.finish()).await?
            }.await;
            let _ = weak.update(cx, |s, cx| {
                if matches!(s.dialog, Some(Dialog::CheckingCpu { .. })) {
                    s.dialog = Some(match result {
                        Ok(report) => Dialog::CpuRanking(Box::new(report)),
                        Err(error) => Dialog::Info(
                            s.t("无法比较 CPU 占用", "Unable to compare CPU usage").into(),
                            format!("{}\n\n{error:#}", s.t(
                                "请保持电脑唤醒，稍后再试。无法获得整机计数器时，进程排行不可用。",
                                "Keep the PC awake and try again. Ranking requires a system-wide CPU counter."
                            )),
                        ),
                    });
                    cx.notify();
                }
            });
        });
        self.dialog = Some(Dialog::CheckingCpu {
            _task: task,
            seconds: 3,
        });
        cx.notify();
    }

    pub(in crate::ui) fn cpu_report(&self, report: &CpuRanking, cx: &Cx) -> Div {
        let c = self.c;
        let span = format!(
            "{} – {}",
            timestamp(Some(report.start), "%H:%M:%S"),
            timestamp(Some(report.end), "%H:%M:%S")
        );
        let mut body = stack().gap_2().child(
            line()
                .gap_2()
                .bg(c.bg)
                .px_3()
                .py_2()
                .rounded_md()
                .child(text(self.t("整机 CPU", "System CPU"), 13., c.muted))
                .child(
                    strong(cpu(Some(report.system_cpu)), 16., c.text)
                        .font_features(design::tabular()),
                )
                .child(self.divider_vertical())
                .child(text(self.t("服务进程 CPU", "Service CPU"), 13., c.muted))
                .child(
                    strong(cpu(report.service_cpu), 16., c.accent).font_features(design::tabular()),
                )
                .child(spacer())
                .child(text(span, 12., c.muted).font_features(design::tabular())),
        );
        if report.top.is_empty() {
            body = body.child(
                text(
                    self.t(
                        "本次未观察到有 CPU 活动的可读进程。",
                        "No readable process showed CPU activity during this sample.",
                    ),
                    14.,
                    c.muted,
                )
                .py_3(),
            );
        }
        let maximum = report.top.first().map_or(1., |p| p.cpu.max(0.01));
        for (i, item) in report.top.iter().enumerate() {
            let color = if item.service { c.accent } else { c.muted };
            let name = if item.name.is_empty() {
                self.t("名称未知", "Unknown process").to_string()
            } else {
                item.name.clone()
            };
            body = body.child(
                line()
                    .h(px(34.))
                    .gap_2()
                    .px_1()
                    .child(strong(format!("{:02}", i + 1), 12., c.subtle).w(px(21.)))
                    .child(
                        strong(name.clone(), 14., c.text)
                            .id(("ranked-name", i))
                            .flex_1()
                            .truncate()
                            .tooltip(move |w, cx| Tooltip::new(name.clone()).build(w, cx)),
                    )
                    .child(
                        text(format!("PID {}", item.pid), 12., c.muted)
                            .w(px(88.))
                            .font_features(design::tabular()),
                    )
                    .child(if item.service {
                        let (pid, birth) = (item.pid, item.birth);
                        self.button(
                            ("ranked-services", i),
                            self.t("查看服务", "Services"),
                            Some(I::ArrowUpRight),
                            Tone::Selected,
                            cx,
                            move |s, w, cx| {
                                s.dialog = None;
                                if s.frame.host_instance(pid, birth).is_some() {
                                    s.show_host_services(pid, w, cx);
                                } else {
                                    s.focus.focus(w, cx);
                                    s.notice = Some(s.t("该进程已变化，无法确认当前服务。请重新采样。",
                                        "The process changed. Sample again to check its services.").into());
                                }
                            },
                        ).w(px(92.)).px_1().h(px(27.)).into_any_element()
                    } else {
                        text(self.t("其他进程", "Other process"), 12., color).w(px(92.)).text_center().into_any_element()
                    })
                    .child(
                        div().w(px(90.)).h(px(6.)).rounded_full().bg(c.line).child(
                            div()
                                .rounded_full()
                                .h_full()
                                .bg(color)
                                .w(relative(item.cpu / maximum))
                                .min_w(px(2.)),
                        ),
                    )
                    .child(
                        strong(cpu(Some(item.cpu)), 14., c.text)
                            .font_features(design::tabular())
                            .w(px(73.))
                            .text_right(),
                    ),
            );
        }
        let count = match (self.en(), report.skipped) {
            (true, 0) => format!("Compared {} processes.", report.compared),
            (false, 0) => format!("已比较 {} 个进程。", report.compared),
            (true, n) => format!(
                "Compared {} processes. Skipped {n} without two valid readings.",
                report.compared
            ),
            (false, n) => format!(
                "已比较 {} 个进程。另有 {n} 个进程缺少两次有效读数，已略过。",
                report.compared
            ),
        };
        body.child(
            stack()
                .gap_1()
                .border_t_1()
                .border_color(c.line)
                .pt_2()
                .child(text(count, 13., c.muted))
                .child(text(self.t(
                    "本次独立采样最多列出 5 项，条形按最高值缩放。内核、受保护进程及短时活动可能遗漏。",
                    "Separate sample of up to five processes. Bars scale to the top reading. Kernel activity, protected and short-lived processes may be missing.",
                ), 12., c.muted)),
        )
    }
}
