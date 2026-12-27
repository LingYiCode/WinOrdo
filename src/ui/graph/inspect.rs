//! Shared by the graph header, path search and virtual rows. The directory
//! is rebuilt with each inventory so neither the cache nor a status can
//! outlive a refresh.
use super::*;
use std::{cell::RefCell, sync::Arc};
use winordo::dependency::{Check, Survey};

#[derive(Default)]
pub(in crate::ui) struct Directory {
    by_name: HashMap<String, usize>,
    last: RefCell<Option<Arc<Survey>>>,
}

impl Directory {
    pub(in crate::ui) fn build(d: &Inventory) -> Self {
        let by_name = d
            .services
            .iter()
            .chain(&d.supporting)
            .enumerate()
            .map(|(i, s)| (s.name.clone(), i))
            .collect();
        Self {
            by_name,
            last: RefCell::default(),
        }
    }

    pub(in crate::ui) fn service<'a>(&self, d: &'a Inventory, name: &str) -> Option<&'a Service> {
        let i = *self.by_name.get(name)?;
        d.services
            .get(i)
            .or_else(|| d.supporting.get(i.checked_sub(d.services.len())?))
    }

    pub(super) fn survey(
        &self,
        d: &Inventory,
        g: &Graph,
        root: &str,
        reverse: bool,
    ) -> Arc<Survey> {
        if let Some(prev) = &*self.last.borrow()
            && prev.reverse == reverse
            && prev.routes.nodes[0].name == root
        {
            return prev.clone();
        }
        let value = Arc::new(Survey::build(g, root, reverse, |name| {
            self.service(d, name)
        }));
        self.last.replace(Some(value.clone()));
        value
    }
}

impl Shell {
    pub(super) fn survey(&self) -> Arc<Survey> {
        self.index.directory.survey(
            &self.data,
            &self.index.graph,
            &self.graph.root,
            self.graph.reverse,
        )
    }

    pub(super) fn check_title(&self, check: Check) -> &'static str {
        match check {
            Check::Running => self.t("运行中", "Running"),
            Check::MissingFile => self.t("文件缺失", "Missing file"),
            Check::Disabled => self.t("启动已禁用", "Disabled"),
            Check::Paused => self.t("已暂停", "Paused"),
            Check::Stopped => self.t("已停止", "Stopped"),
            Check::Unknown => self.t("信息不全", "Incomplete"),
        }
    }

    pub(super) fn toggle_checks(&mut self, w: &mut Window, cx: &mut Cx) {
        if !self.graph.browsing() {
            self.toggle_paths(w, cx);
        }
        if let Some(b) = self.graph.browser.as_mut() {
            b.checked_only = !b.checked_only;
        }
        self.filter_links(false);
        self.focus.focus(w, cx);
        cx.notify();
    }

    pub(super) fn inspection_button(&self, survey: &Survey, cx: &Cx) -> impl IntoElement + use<> {
        let active = self.graph.browser.as_ref().is_some_and(|b| b.checked_only);
        let label = if survey.reverse {
            self.t("运行中", "Running")
        } else {
            self.t("待核查", "Review")
        };
        let tip = if survey.reverse {
            self.t(
                "查看所有正在运行的直接和间接关联项，包括折叠分支。",
                "Show running dependents, including hidden branches.",
            )
        } else {
            self.t(
                "检查已停止、暂停、禁用、文件缺失或信息不全的依赖。按需启动的服务可能正常停止。",
                "Review stopped, paused, disabled, missing or unreadable dependencies. On-demand services can be stopped normally.",
            )
        };
        self.button(
            "inspect-dependencies",
            format!("{label}  {}", survey.flagged),
            Some(if active { I::Check } else { I::ListFilter }),
            if active {
                Tone::Selected
            } else {
                Tone::Neutral
            },
            cx,
            |s, w, cx| s.toggle_checks(w, cx),
        )
        .h(px(28.))
        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
    }

    pub(super) fn inspection_note(&self, b: &Browser) -> Div {
        let (title, note) = if b.survey.reverse {
            (
                self.t("仅列出运行中的关联项", "Running only"),
                self.t("路径保留中间节点", "Paths keep all hops."),
            )
        } else {
            (
                self.t("按需启动时可正常停止", "Idle can be normal"),
                self.t("请核对启动类型和日志", "Check settings and logs."),
            )
        };
        stack()
            .w_full()
            .bg(self.c.tint)
            .px_3()
            .py_2()
            .flex_shrink_0()
            .child(strong(title, 12., self.c.accent))
            .child(text(note, 12., self.c.muted))
    }
}
