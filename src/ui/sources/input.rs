//! Entry points for the same read-only lookup. File and COM work runs off
//! the UI thread. A newer drop, edit or page change supersedes older work.
use super::*;
use native::application::{self, ICON_SIZE, Problem};

#[derive(PartialEq)]
pub(super) enum Preview {
    File(String),
    Multiple,
    Unsupported,
}

impl Preview {
    /// Use only the file name supplied by Explorer. Defer all file access
    /// until the user releases the mouse button inside the window.
    fn from_paths(paths: &[PathBuf]) -> Self {
        let [path] = paths else { return Self::Multiple };
        if path.to_str().and_then(launch::lookup_input).is_none() {
            return Self::Unsupported;
        }
        Self::File(
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
        )
    }
}

impl Selection {
    fn read(input: &str) -> Result<Self, Problem> {
        let info = application::inspect(input)?;
        let icon = info
            .icon_bgra()
            .and_then(|pixels| image::RgbaImage::from_raw(ICON_SIZE, ICON_SIZE, pixels))
            .map(|pixels| std::sync::Arc::new(gpui::RenderImage::new([image::Frame::new(pixels)])));
        Ok(Self { info, icon })
    }
}

impl Lookup {
    pub(in crate::ui) fn leave_app(&mut self, query: &str, cx: &mut Cx) {
        self.cancel_pending();
        if let Some(previous) = self.app.take_if(|a| a.info.path.to_lowercase() != query)
            && let Some(icon) = previous.icon
        {
            cx.drop_image(icon, None);
        }
    }

    pub(in crate::ui) fn cancel_pending(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.reading = false;
    }
}

impl Shell {
    pub(in crate::ui) fn can_lookup(&self) -> bool {
        !self.busy && self.dialog.is_none()
    }

    fn dropped(&mut self, files: &ExternalPaths, w: &mut Window, cx: &mut Cx) {
        self.lookup.preview = None;
        if !self.can_lookup() {
            return;
        }
        let [path] = files.paths() else {
            self.lookup.cancel_pending();
            self.notice = Some(
                self.t("请一次拖入一个应用图标。", "Drop one app at a time.")
                    .into(),
            );
            cx.notify();
            return;
        };
        self.lookup_program(path.to_str().unwrap_or_default(), w, cx);
    }

    /// Render above even the first-run tour and scrollable, occluding panels.
    /// Internal drags (e.g. column sizing) never match ExternalPaths.
    pub(in crate::ui) fn app_drop_zone(&self, cx: &Cx) -> Div {
        let c = self.c;
        stack()
            .absolute()
            .inset_0()
            .items_center()
            .justify_center()
            .opacity(0.)
            .drag_over::<ExternalPaths>(move |style, _, _, _| {
                style.opacity(1.).bg(c.bg.alpha(0.86))
            })
            .on_drag_move::<ExternalPaths>(cx.listener(
                |s, event: &gpui::DragMoveEvent<ExternalPaths>, _, cx| {
                    let preview = Preview::from_paths(event.drag(cx).paths());
                    if s.lookup.preview.as_ref() != Some(&preview) {
                        s.lookup.preview = Some(preview);
                        cx.notify();
                    }
                },
            ))
            .on_file_drop_exit(cx.listener(|s, _, _, cx| {
                s.lookup.preview = None;
                cx.notify();
            }))
            .on_drop(cx.listener(Self::dropped))
            .when(cx.has_active_drag(), |v| {
                let (title, hint, glyph, color) = match &self.lookup.preview {
                    Some(Preview::Multiple) => (
                        self.t("请一次拖入一个应用", "One app at a time"),
                        self.t(
                            "选择一个桌面快捷方式或程序文件",
                            "Choose a single shortcut or .exe",
                        ),
                        I::Info,
                        c.warn,
                    ),
                    Some(Preview::Unsupported) => (
                        self.t("请拖入应用快捷方式", "Drop an app shortcut"),
                        self.t(
                            "支持本地 .lnk 和 .exe 文件",
                            "Choose a local .lnk or .exe file",
                        ),
                        I::Info,
                        c.warn,
                    ),
                    item => (
                        self.t("松开，查看应用服务", "Drop to see app services"),
                        if let Some(Preview::File(name)) = item {
                            name.as_str()
                        } else {
                            self.t("桌面快捷方式或程序文件", "Desktop shortcut or program file")
                        },
                        I::FolderInput,
                        c.accent,
                    ),
                };
                v.child(motion::reveal(
                    "drop-application",
                    self.panel()
                        .py_6()
                        .px_8()
                        .items_center()
                        .gap_2()
                        .border_color(color)
                        .child(icon(glyph, 36., color))
                        .child(strong(title, 20., c.text))
                        .child(
                            text(hint.to_owned(), 13., c.muted)
                                .max_w(px(350.))
                                .truncate(),
                        ),
                    7.,
                ))
            })
    }

    pub(in crate::ui) fn choose_program(&mut self, w: &mut Window, cx: &mut Cx) {
        self.open_file(w, cx, |s, path, w, cx| {
            s.lookup_program(path.to_str().unwrap_or_default(), w, cx)
        });
    }

    fn lookup_error(&mut self, problem: Problem, cx: &mut Cx) {
        self.notice = Some(
            match problem {
                Problem::Unsupported => self.t(
                    "请拖入桌面快捷方式或 .exe 文件",
                    "Drop a shortcut or an .exe file.",
                ),
                Problem::Shortcut => self.t(
                    "快捷方式无效，请拖入应用的 .exe",
                    "Invalid shortcut. Drop the .exe.",
                ),
                Problem::LocalOnly => self.t(
                    "请选择本机磁盘中的应用或快捷方式。",
                    "Choose an app or shortcut on a local fixed drive.",
                ),
            }
            .into(),
        );
        cx.notify();
    }

    pub(in crate::ui) fn lookup_program(&mut self, raw: &str, w: &mut Window, cx: &mut Cx) {
        if !self.can_lookup() {
            return;
        }
        self.lookup.cancel_pending();
        let Some(input) = launch::lookup_input(raw) else {
            return self.lookup_error(Problem::Unsupported, cx);
        };
        if !input.contains(['\\', '/']) {
            self.show_application(input.to_owned(), None, w, cx);
            return;
        }
        let generation = self.lookup.generation;
        let input = input.to_owned();
        self.lookup.reading = true;
        cx.notify();
        let read = self.rt.spawn_blocking(move || Selection::read(&input));
        cx.spawn_in(w, async move |weak, window| {
            let result = read.await.unwrap_or(Err(Problem::Shortcut));
            let _ = window.update(|w, cx| {
                weak.update(cx, |s, cx| {
                    if generation != s.lookup.generation {
                        return;
                    }
                    s.lookup.reading = false;
                    if s.can_lookup() {
                        match result {
                            Ok(app) => s.show_application(app.info.path.clone(), Some(app), w, cx),
                            Err(problem) => s.lookup_error(problem, cx),
                        }
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }

    fn show_application(
        &mut self,
        path: String,
        app: Option<Selection>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.quick = None;
        self.notice = None;
        self.acknowledgement = None;
        if self.guide.take().is_some() && !self.ui.guide_completed {
            // Like Skip. The guide can still be opened with F1 at any time.
            self.change_interface(cx, |ui| ui.guide_completed = true);
        }
        let query = path.to_lowercase();
        if self.page == Page::Sources && !self.query.is_empty() && self.query != query {
            self.visits.push(self.current_view(cx));
        }
        self.navigate(Page::Sources, w, cx);
        self.lookup.app = app;
        self.search
            .update(cx, |input, cx| input.set_value(path, w, cx));
        self.update_query(query, cx);
        self.focus.focus(w, cx);
        if Local::now().timestamp() - self.data.collected_at >= 3 {
            self.refresh(cx);
        }
    }

    pub(in crate::ui) fn refresh_application(&mut self, cx: &Cx) {
        if self.page != Page::Sources || self.lookup.reading {
            return;
        }
        let Some(app) = &self.lookup.app else { return };
        let path = app.info.path.clone();
        let generation = self.lookup.generation;
        self.job(
            cx,
            move || Ok(application::inspect(&path).ok()),
            move |s, result, _| {
                if generation == s.lookup.generation
                    && let Ok(Some(info)) = result
                    && let Some(app) = &mut s.lookup.app
                {
                    app.info = info;
                    s.find_sources(false);
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preview_shows_only_the_leaf_and_rejects_pictures_and_multiple_items() {
        let file = PathBuf::from(r"C:\Private folder\图标 · App.lnk");
        assert!(
            matches!(Preview::from_paths(std::slice::from_ref(&file)), Preview::File(s) if s == "图标 · App.lnk")
        );
        let other = PathBuf::from(r"D:\Icons\picture.ico");
        assert!(matches!(
            Preview::from_paths(std::slice::from_ref(&other)),
            Preview::Unsupported
        ));
        assert!(matches!(
            Preview::from_paths(&[file, other]),
            Preview::Multiple
        ));
    }
}
