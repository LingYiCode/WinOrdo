use super::*;
use gpui::{Hsla, Svg, svg};
use gpui_kit::base::ElementExt;
use gpui_kit::component::{Sizable, kbd::Kbd, spinner::Spinner, tooltip::Tooltip};

pub(super) struct View {
    page: Page,
    section: preferences::Section,
    query: String,
    filter: Filter,
    selected: Option<Target>,
    application: Option<sources::Selection>,
    graph: Option<Box<graph::Diagram>>,
    usage: Option<hosts::Bookmark>,
    scroll: UniformListScrollHandle,
}

macro_rules! glyph_pair {
    ($name:literal) => {
        [
            (
                concat!("navigation/", $name, "_20_regular.svg"),
                include_bytes!(concat!(
                    "../../assets/navigation/",
                    $name,
                    "_20_regular.svg"
                ))
                .as_slice(),
            ),
            (
                concat!("navigation/", $name, "_20_filled.svg"),
                include_bytes!(concat!("../../assets/navigation/", $name, "_20_filled.svg"))
                    .as_slice(),
            ),
        ]
    };
}

type Glyph = (&'static str, &'static [u8]);
const BRAND: Glyph = ("winordo.png", include_bytes!("../../assets/winordo.png"));
const ICONS: [[Glyph; 2]; 10] = [
    glyph_pair!("overview"),
    glyph_pair!("services"),
    glyph_pair!("tasks"),
    glyph_pair!("calendar"),
    glyph_pair!("dependencies"),
    glyph_pair!("activity"),
    glyph_pair!("optimizer"),
    glyph_pair!("snapshots"),
    glyph_pair!("settings"),
    glyph_pair!("search"),
];

pub(super) fn glyphs() -> impl Iterator<Item = Glyph> {
    ICONS
        .into_iter()
        .chain(
            preferences::Section::ALL
                .into_iter()
                .map(preferences::Section::glyph_pair),
        )
        .flatten()
        .chain([BRAND])
}

fn navigation_icon(pair: [Glyph; 2], filled: bool, size: f32, color: Hsla) -> Svg {
    svg()
        .path(pair[filled as usize].0)
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}

impl preferences::Section {
    fn glyph_pair(self) -> [Glyph; 2] {
        match self {
            Self::Appearance => glyph_pair!("appearance"),
            Self::Motion => glyph_pair!("motion"),
            Self::Refresh => glyph_pair!("refresh"),
            Self::Keys => glyph_pair!("shortcuts"),
            Self::Data => glyph_pair!("data"),
            Self::About => glyph_pair!("about"),
        }
    }

    pub(super) fn icon(self, filled: bool, size: f32, color: Hsla) -> Svg {
        navigation_icon(self.glyph_pair(), filled, size, color)
    }
}

pub(super) fn brand_icon(side: f32) -> gpui::Img {
    gpui::img(BRAND.0)
        .size(px(side))
        .flex_shrink_0()
        .rounded(px(side * 0.24))
}

fn tab_target(stacked: bool) -> Div {
    let target = stack().h_full().relative().justify_center().items_center();
    if stacked {
        // A zero flex basis keeps the hit areas and the recorded marker
        // centers independent of caption length or selected font weight.
        target.flex_1()
    } else {
        target.flex_shrink_0()
    }
}

impl Page {
    pub(super) fn page_icon(self, filled: bool, size: f32, color: Hsla) -> Svg {
        navigation_icon(ICONS[self.tab_page() as usize], filled, size, color)
    }

    fn tab_label(self, en: bool, short: bool) -> &'static str {
        if !short {
            return self.label(en);
        }
        let names = if en {
            [
                "Home",
                "Services",
                "Tasks",
                "Calendar",
                "Links",
                "Timeline",
                "Optimizer",
                Self::History.label(true),
                "Settings",
                "Search",
            ]
        } else {
            [
                "概览", "服务", "任务", "日历", "依赖", "活动", "优化", "快照", "设置", "搜索",
            ]
        };
        names[self.tab_page() as usize]
    }

    pub(super) fn shortcut(self) -> &'static str {
        [
            "Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4", "Ctrl+5", "Ctrl+6", "Ctrl+7", "Ctrl+8",
            "Ctrl+,", "Ctrl+K",
        ][self.tab_page() as usize]
    }
}

impl Shell {
    pub(super) fn enter_search(&mut self, cx: &Cx) {
        let mut view = self.current_view(cx);
        view.query.clear();
        self.visits.push(view);
        self.page = Page::Search;
        self.scroll = UniformListScrollHandle::new();
    }

    pub(super) fn current_view(&self, cx: &Cx) -> View {
        View {
            page: self.page,
            section: self.preferences.active,
            query: self.search.read(cx).value().to_string(),
            filter: self.filter,
            selected: self.selected.clone(),
            application: self.lookup.app.clone(),
            graph: (self.page == Page::Graph).then(|| self.graph.bookmark()),
            usage: (self.page == Page::Hosts).then(|| self.hosts.bookmark(cx)),
            scroll: self.scroll.clone(),
        }
    }

    // Plain page shortcuts behave like clicking a tab. Targeted jumps and
    // investigations still use navigate to start with a fresh filter.
    pub(super) fn switch_page(&mut self, page: Page, w: &mut Window, cx: &mut Cx) {
        if self.page != page {
            self.navigate(page, w, cx);
        }
    }

    pub(super) fn navigate(&mut self, page: Page, w: &mut Window, cx: &mut Cx) {
        if self.page != page {
            self.visits.push(self.current_view(cx));
        }
        self.open_view(
            View {
                page,
                section: self.preferences.active,
                query: String::new(),
                filter: Filter::default(),
                selected: None,
                application: None,
                graph: None,
                usage: None,
                scroll: UniformListScrollHandle::new(),
            },
            w,
            cx,
        );
    }

    pub(super) fn visit(&mut self, forward: bool, w: &mut Window, cx: &mut Cx) {
        if let Some(view) = self.visits.go(self.current_view(cx), forward) {
            self.open_view(view, w, cx);
        }
    }

    fn open_view(&mut self, view: View, w: &mut Window, cx: &mut Cx) {
        self.hosts.drag = None;
        let within_settings = self.page == Page::Settings && view.page == Page::Settings;
        self.page = view.page;
        self.lookup.leave_app("", cx);
        self.lookup.app = view.application;
        if self.page == Page::Settings {
            self.preferences
                .select(view.section, within_settings, w.last_input_was_keyboard());
        }
        self.query = view.query.to_lowercase();
        self.search
            .update(cx, |i, cx| i.set_value(view.query, w, cx));
        self.focus.focus(w, cx);
        self.filter = view.filter;
        self.checked.clear();
        self.history_checked.clear();
        self.selected = view.selected;
        self.scroll = view.scroll;
        self.leave_history();
        if self.page == Page::History {
            self.load_history(true, cx);
        }
        if let Some(graph) = view.graph {
            self.graph = *graph;
        } else if self.page == Page::Graph {
            self.graph.reset();
        }
        self.placeholder(w, cx);
        if let Some(mark) = view.usage {
            self.restore_usage(mark, cx);
        }
        self.rebuild(false);
        self.refresh_application(cx);
        self.sync_table(false, cx);
        if self.page == Page::Trace && Local::now().timestamp() - self.data.collected_at >= 3 {
            self.refresh(cx);
        }
        if self.page == Page::Sources && self.query.is_empty() {
            self.search.update(cx, |i, cx| i.focus(w, cx));
        }
        if self.page == Page::Calendar {
            self.plan_calendar(cx);
        }
        cx.notify();
    }

    fn tab(
        &self,
        page: Page,
        stacked: bool,
        window: &mut Window,
        cx: &mut Cx,
    ) -> impl IntoElement + use<> {
        let c = self.c;
        let active = self.page.tab_page() == page;
        let hover = motion::hover(
            ("tab-interaction", page as usize),
            self.motion.hot_tab == Some(page),
            window,
            cx,
        );
        let fg = if active {
            c.accent
        } else {
            c.muted.blend(c.accent.alpha(hover))
        };
        let label = page.tab_label(self.en(), self.compact);
        let title = page.label(self.en());
        let shortcut = page.shortcut();
        let slot = if stacked {
            stack()
                .w_full()
                .h(px(40.))
                .mb(px(design::NAV_INDICATOR_HEIGHT))
                .px(px(design::NAV_STACKED_PADDING_X))
                .items_center()
                .gap(px(1.))
        } else {
            line()
                .gap(px(design::NAV_LABEL_GAP))
                .px(px(if self.compact { 9. } else { 13. }))
                .h(px(design::CONTROL_HEIGHT))
        };
        let ink = if active {
            fg
        } else {
            c.muted.blend(c.text.alpha(hover))
        };
        let font = if stacked {
            design::CAPTION
        } else {
            design::CONTROL_FONT_SIZE
        };
        let slot = slot
            .justify_center()
            .rounded(px(design::RADIUS_CONTROL))
            .bg(c.hover.alpha(hover))
            .child(page.page_icon(active, design::NAV_ICON_SIZE, fg))
            .child(
                text(label, font, ink)
                    .whitespace_nowrap()
                    .when(stacked, |el| {
                        el.w_full().line_height(px(16.)).text_center().truncate()
                    })
                    .when(active, |el| el.font_weight(gpui::FontWeight::SEMIBOLD)),
            );
        tab_target(stacked)
            .id(("navigation", page as usize))
            .role(gpui::Role::Tab)
            .aria_label(title)
            .aria_keyshortcuts(shortcut)
            .aria_selected(active)
            .focusable()
            .tab_stop(true)
            .focus_visible(move |v| v.bg(c.tint))
            .cursor_pointer()
            .active(|s| s.opacity(0.7))
            .child(slot)
            .on_hover(cx.listener(move |s, hot: &bool, _, cx| {
                if *hot {
                    s.motion.hot_tab = Some(page);
                } else if s.motion.hot_tab == Some(page) {
                    s.motion.hot_tab = None;
                }
                cx.notify();
            }))
            .on_prepaint(self.motion.record_tab(page))
            .when(active, |el| el.child(self.motion.indicator(c.accent)))
            .tooltip(move |w, cx| {
                Tooltip::new(title)
                    .key_binding(Some(Kbd::label(shortcut)))
                    .build(w, cx)
            })
            .on_click(cx.listener(move |s, _, w, cx| s.switch_page(page, w, cx)))
    }

    pub(super) fn navigation(
        &self,
        stacked: bool,
        window: &mut Window,
        cx: &mut Cx,
    ) -> impl IntoElement + use<> {
        let c = self.c;
        let mut bar = line()
            .id("main-navigation")
            .role(gpui::Role::TabList)
            .aria_label(self.t("主导航", "Main navigation"))
            .w_full()
            .h(px(design::NAV_HEIGHT))
            .flex_shrink_0()
            .bg(c.surface)
            .px(px(if self.compact { 12. } else { 20. }))
            .gap(px(if self.compact {
                design::NAV_COMPACT_GAP
            } else {
                design::NAV_GAP
            }))
            .border_b_1()
            .border_color(c.line);
        for page in NAV {
            bar = bar.child(self.tab(page, stacked, window, cx));
        }
        bar.when(!stacked, |bar| bar.child(spacer()))
            .child(div().h(px(17.)).w(px(1.)).mx_1().flex_shrink_0().bg(c.line))
            .child(self.tab(Page::Settings, stacked, window, cx))
    }
    fn arrow(&self, forward: bool, cx: &Cx) -> impl IntoElement + use<> {
        let enabled = self.visits.available(forward);
        let (symbol, caption, key) = if forward {
            (I::ArrowRight, self.t("前进", "Forward"), "Alt+→")
        } else {
            (I::ArrowLeft, self.t("后退", "Back"), "Alt+←")
        };
        let c = self.c;
        line()
            .id(("history-arrow", forward as usize))
            .role(gpui::Role::Button)
            .aria_label(caption)
            .aria_keyshortcuts(key)
            .size(px(30.))
            .justify_center()
            .rounded(px(design::RADIUS_CONTROL))
            .when(enabled, |el| {
                el.cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |s| s.bg(c.highlight))
                    .hover(move |el| el.bg(c.hover))
                    .active(|s| s.opacity(0.65))
            })
            .child(icon(
                symbol,
                16.,
                if enabled {
                    c.text
                } else {
                    c.subtle.alpha(0.45)
                },
            ))
            .tooltip(move |w, cx| {
                Tooltip::new(caption)
                    .key_binding(Some(Kbd::label(key)))
                    .build(w, cx)
            })
            .on_click(cx.listener(move |s, _, w, cx| s.visit(forward, w, cx)))
    }

    pub(super) fn header(&self, window: &mut Window, cx: &mut Cx) -> TitleBar {
        if self.guide.is_some() {
            return TitleBar::new()
                .h(px(design::TITLE_BAR_HEIGHT))
                .bg(self.c.surface)
                .border_color(self.c.line)
                .child(
                    line()
                        .pl_2()
                        .gap_2()
                        .child(brand_icon(26.))
                        .child(strong("WinOrdo", 16., self.c.text).font_family(design::FONT_UI)),
                );
        }
        let c = self.c;
        let editing = self.search.focus_handle(cx).is_focused(window);
        let focus = motion::position(
            "search-focus",
            usize::from(editing),
            design::HOVER_TIME,
            window,
            cx,
        );
        let search = line()
            .w(px(if self.compact { 302. } else { 414. }))
            .h(px(design::SEARCH_HEIGHT))
            .border_1()
            .rounded(px(design::RADIUS_CONTROL + 2.))
            .bg(c.bg.blend(c.surface.alpha(focus)))
            .relative()
            .border_color(c.line.blend(c.accent.alpha(focus)))
            .hover(move |v| v.border_color(if editing { c.accent } else { c.subtle }))
            .child(
                Input::new(&self.search)
                    .appearance(false)
                    .prefix(icon(I::Search, 16., c.muted.blend(c.accent.alpha(focus))))
                    .cleanable(true)
                    .when(!editing && self.query.is_empty(), |input| {
                        input.suffix(Kbd::label("Ctrl+F"))
                    }),
            );
        let jump = self.t("快速跳转", "Quick jump");
        let refresh = self.t("刷新本机数据", "Refresh inventory");
        let help = self.t("使用引导", "Getting started");
        let brand = line()
            .gap(px(9.))
            .pl(px(6.))
            .child(brand_icon(30.))
            .child(strong("WinOrdo", 17., c.text).font_family(design::FONT_UI))
            .when(!self.en() && !self.compact, |s| {
                s.child(text("时序", 13., c.subtle))
            })
            .child(div().w(px(1.)).h(px(17.)).mx_1().bg(c.line))
            .child(
                line()
                    .gap_1()
                    .child(self.arrow(false, cx))
                    .child(self.arrow(true, cx)),
            );
        let quick = self
            .button(
                "quick-jump",
                if self.wide { jump } else { "" },
                Some(I::Zap),
                Tone::Quiet,
                cx,
                |s, w, cx| s.open_quick(w, cx),
            )
            .aria_label(jump)
            .aria_keyshortcuts("Ctrl+K")
            .focusable()
            .tab_stop(true)
            .when(self.wide, |el| el.child(Kbd::label("Ctrl+K")))
            .tooltip(move |w, cx| {
                Tooltip::new(jump)
                    .key_binding(Some(Kbd::label("Ctrl+K")))
                    .build(w, cx)
            });
        let tools = line()
            .gap(px(3.))
            .pr(px(10.))
            .justify_end()
            .child(quick)
            .when(!self.loading, |el| {
                el.child(
                    self.button(
                        "refresh",
                        "",
                        Some(I::RefreshCw),
                        Tone::Quiet,
                        cx,
                        |s, _, cx| s.refresh(cx),
                    )
                    .aria_label(refresh)
                    .aria_keyshortcuts("F5")
                    .focusable()
                    .tab_stop(true)
                    .tooltip(move |w, cx| {
                        Tooltip::new(refresh)
                            .key_binding(Some(Kbd::label("F5")))
                            .build(w, cx)
                    }),
                )
            })
            .when(self.loading, |el| {
                el.child(
                    line()
                        .w(px(design::ICON_BUTTON_WIDTH))
                        .justify_center()
                        .child(Spinner::new().small().color(c.accent)),
                )
            })
            .child(
                self.button(
                    "help",
                    "",
                    Some(I::CircleQuestionMark),
                    Tone::Quiet,
                    cx,
                    |s, w, cx| s.start_guide(w, cx),
                )
                .aria_label(help)
                .aria_keyshortcuts("F1")
                .focusable()
                .tab_stop(true)
                .tooltip(move |w, cx| {
                    Tooltip::new(help)
                        .key_binding(Some(Kbd::label("F1")))
                        .build(w, cx)
                }),
            )
            .child(div().w(px(1.)).h(px(17.)).ml_1().bg(c.line));
        TitleBar::new()
            .h(px(design::TITLE_BAR_HEIGHT))
            .bg(c.surface)
            .border_color(c.surface)
            .child(brand)
            .child(spacer())
            .child(search)
            .child(spacer())
            .child(tools)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AssetSource;

    #[test]
    fn compact_snapshot_navigation_matches_the_english_page_title() {
        assert_eq!(
            Page::History.tab_label(true, true),
            Page::History.label(true)
        );
    }

    #[test]
    fn narrow_tabs_share_space_regardless_of_caption_or_selection() {
        for (width, en) in [(780., true), (805., true), (863., true), (752., false)] {
            let layout = design::layout(width, 396., en);
            for page in NAV.into_iter().chain([Page::Settings]) {
                let label = page.tab_label(en, layout.compact);
                assert!(!label.is_empty());
                let mut target = tab_target(layout.stacked_navigation).child(label);
                assert_eq!(target.style().flex_grow, Some(1.));
                assert_eq!(target.style().flex_basis, Some(gpui::relative(0.).into()));
            }
        }
        for en in [false, true] {
            let mut target = tab_target(design::layout(880., 590., en).stacked_navigation);
            assert_eq!(target.style().flex_shrink, Some(0.));
        }
    }

    #[test]
    fn every_page_and_settings_section_load_two_distinct_self_contained_navigation_icons() {
        let mut listed = Assets
            .list("navigation/")
            .unwrap()
            .into_iter()
            .map(|name| name.to_string())
            .collect::<BTreeSet<_>>();
        let mut artwork = BTreeSet::new();
        let mut view_boxes = BTreeSet::new();
        let pages = NAV
            .into_iter()
            .chain([Page::Settings, Page::Search])
            .map(|page| ICONS[page.tab_page() as usize]);
        let sections = preferences::Section::ALL.map(preferences::Section::glyph_pair);
        for pair in pages.chain(sections) {
            for ((path, bytes), state) in pair.into_iter().zip(["_regular.svg", "_filled.svg"]) {
                assert!(path.ends_with(state), "wrong icon state: {path}");
                assert!(listed.remove(path), "missing or reused icon: {path}");
                let loaded = Assets.load(path).unwrap().unwrap();
                assert!(loaded.as_ref() == bytes, "wrong asset for {path}");
                assert!(artwork.insert(bytes), "duplicate artwork: {path}");

                let svg = std::str::from_utf8(bytes).unwrap();
                let doc = roxmltree::Document::parse(svg).unwrap();
                let root = doc.root_element();
                assert!(
                    root.has_tag_name(("http://www.w3.org/2000/svg", "svg")),
                    "{path}"
                );
                view_boxes.insert(root.attribute("viewBox").expect(path).to_owned());
                assert!(
                    root.children().any(|node| node.is_element()),
                    "empty icon: {path}"
                );
                for attr in root.descendants().flat_map(|node| node.attributes()) {
                    assert!(
                        attr.name() != "href" && !attr.value().contains("url("),
                        "resource reference in {path}"
                    );
                }
            }
        }
        assert!(listed.is_empty(), "unmapped navigation icons: {listed:?}");
        assert_eq!(
            view_boxes.len(),
            1,
            "inconsistent icon bounds: {view_boxes:?}"
        );
    }
}
