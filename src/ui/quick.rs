//! An isolated, read-only navigator. It never sends commands to the OS.
use super::*;
use gpui::{Context, WeakEntity, WeakFocusHandle, uniform_list};
use gpui_kit::component::{kbd::Kbd, scroll::Scrollbar};
use preferences::{AboutControl, Section, SettingControl};
use winordo::interaction::{QuickSearch, Symptom, move_selection};

use std::{ops::Range, sync::Arc};

const PAGE_COUNT: usize = NAV.len() + 4;

// These are alternate names for the existing section destinations, never
// commands. Keep both languages searchable without lengthening the summaries.
const fn group_name(control: SettingControl) -> (SettingControl, &'static str, &'static str) {
    (control, control.label(false), control.label(true))
}

const SETTING_GROUPS: &[(SettingControl, &str, &str)] = &[
    group_name(SettingControl::Theme),
    (SettingControl::Theme, "跟随系统", "System"),
    (SettingControl::Theme, "浅色", "Light"),
    (SettingControl::Theme, "深色", "Dark"),
    group_name(SettingControl::Accent),
    (SettingControl::Accent, "晴蓝", "Azure"),
    (SettingControl::Accent, "鸢尾紫", "Iris"),
    (SettingControl::Accent, "湖青", "Lagoon"),
    (SettingControl::Accent, "莓果红", "Berry"),
    group_name(SettingControl::Language),
    (SettingControl::Language, "简体中文", "English"),
    group_name(SettingControl::TextSize),
    (SettingControl::TextSize, "标准", "Standard"),
    (SettingControl::TextSize, "大号", "Larger"),
    group_name(SettingControl::Compact),
    group_name(SettingControl::StartupAccess),
    (SettingControl::StartupAccess, "管理员", "Administrator"),
    (
        SettingControl::StartupAccess,
        "管理员权限",
        "Administrator access",
    ),
    (
        SettingControl::StartupAccess,
        "启动权限",
        "Startup permissions",
    ),
    (SettingControl::StartupAccess, "UAC", "UAC"),
];

fn exact_control(section: Section, query: &str) -> Option<SettingControl> {
    let query = query.trim();
    match section {
        Section::Appearance | Section::Data => {
            SETTING_GROUPS.iter().find_map(|&(control, zh, en)| {
                (control.section() == section && (query == zh || query.eq_ignore_ascii_case(en)))
                    .then_some(control)
            })
        }
        Section::About => AboutControl::exact(query).map(SettingControl::About),
        _ => None,
    }
}

const CONTROL_COUNT: usize = SETTING_GROUPS.len() + AboutControl::ALL.len();

fn setting_control(index: usize) -> (Section, &'static str, &'static str) {
    if let Some(&(control, zh, en)) = SETTING_GROUPS.get(index) {
        return (control.section(), zh, en);
    }
    let item = AboutControl::ALL[index - SETTING_GROUPS.len()];
    (Section::About, item.label(false), item.label(true))
}

gpui::actions!(quick_jump, [NextHit, PreviousHit]);

pub(super) fn bind_keys(cx: &mut App) {
    // Root handles Tab before raw key events. Override it only in this palette.
    cx.bind_keys([
        gpui::KeyBinding::new("tab", NextHit, Some("QuickJump")),
        gpui::KeyBinding::new("shift-tab", PreviousHit, Some("QuickJump")),
    ]);
}

fn suggestion(problem: Symptom, en: bool) -> (Page, &'static str) {
    let (page, zh, english) = match problem {
        Symptom::Popup => (
            Page::Trace,
            "回看最近活动，或捕捉下一次闪窗",
            "Check recent activity or trace the next pop-up",
        ),
        Symptom::Slowdown => (
            Page::Hosts,
            "对比整机与服务 CPU，查看进程排行和内存",
            "Compare system and service CPU, top processes and memory",
        ),
        Symptom::Impact => (
            Page::Graph,
            "查看停止服务可能影响的其他服务",
            "See which services depend on this one",
        ),
        Symptom::Relaunch => (
            Page::Sources,
            "拖入桌面图标，查看相关服务和计划任务",
            "Drop an app icon to see related services and tasks",
        ),
        Symptom::Startup => (
            Page::Optimizer,
            "检查第三方自启动服务",
            "Review third-party services that start automatically",
        ),
        Symptom::Failure => (Page::Timeline, "查看执行失败记录", "Review failed runs"),
    };
    (page, if en { english } else { zh })
}

enum Entry {
    Page(Page),
    Setting(Section),
    Service { display: String, name: String },
    Task(String),
}

impl Entry {
    fn same_destination(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Page(a), Self::Page(b)) => a == b,
            (Self::Setting(a), Self::Setting(b)) => a == b,
            (Self::Service { name: a, .. }, Self::Service { name: b, .. })
            | (Self::Task(a), Self::Task(b)) => a == b,
            _ => false,
        }
    }

    fn action(&self, en: bool) -> &'static str {
        let (zh, english) = match self {
            Self::Page(_) => ("打开页面", "Open page"),
            Self::Setting(_) => ("打开设置", "Open setting"),
            Self::Service { .. } => ("查看服务", "Show service"),
            Self::Task(_) => ("查看任务", "Show task"),
        };
        if en { english } else { zh }
    }

    fn labels(&self, en: bool) -> (&str, &str) {
        match self {
            Self::Page(p) => (p.label(en), p.label(!en)),
            Self::Setting(section) => (section.label(en), section.alias(en)),
            Self::Service { display, name } => (display, name),
            Self::Task(path) => (path.rsplit('\\').next().unwrap_or(path), path),
        }
    }

    // Search and exact-match ranking keep the whole path. Only the result
    // row drops the repeated task name from its second line.
    fn row_labels(&self, en: bool) -> (&str, &str) {
        let (title, alias) = self.labels(en);
        if let Self::Task(path) = self {
            let folder = &path[..path.len() - title.len()];
            let folder = match folder {
                "" | "\\" if en => r"\  (Root folder)",
                "" | "\\" => r"\（根目录）",
                _ => folder,
            };
            (title, folder)
        } else {
            (title, alias)
        }
    }

    fn truncate_label(&self, label: Div, alias: bool) -> Div {
        let identifier = match self {
            Self::Task(_) => true,
            Self::Service { display, name } => alias || display == name,
            Self::Page(_) | Self::Setting(_) => false,
        };
        label.when_else(identifier, truncate_identifier, |el| el.truncate())
    }
}

/// A cheap shared handle to a read-only inventory assembled away from the UI.
/// Keep just one copy of the labels, never task XML or service commands.
#[derive(Clone)]
pub(super) struct Catalog(Arc<[Entry]>);

impl Default for Catalog {
    fn default() -> Self {
        Self::new(&Inventory::default())
    }
}
impl Catalog {
    pub(super) fn new(data: &Inventory) -> Self {
        let pages = NAV
            .into_iter()
            .chain([Page::Trace, Page::Hosts, Page::Sources, Page::Settings])
            .map(Entry::Page);
        let services = data.services.iter().map(|s| Entry::Service {
            display: s.display.clone(),
            name: s.name.clone(),
        });
        let tasks = data.tasks.iter().map(|t| Entry::Task(t.path.clone()));
        // Empty queries keep showing only the main pages, as before.
        let settings = Section::ALL.into_iter().map(Entry::Setting);
        Self(pages.chain(settings).chain(services).chain(tasks).collect())
    }

    fn matches(&self, query: &str, en: bool, search: &mut QuickSearch, limit: usize) -> Vec<Hit> {
        // A single ASCII letter is too broad. A single CJK character can
        // already distinguish a control, for example “紫”.
        let controls = if query.len() < 2 { 0 } else { CONTROL_COUNT };
        let labels = self.0.iter().map(|e| e.labels(en));
        let aliases = (0..controls)
            .map(setting_control)
            .map(|(_, zh, english)| (zh, english));
        // Reserve enough ranks for duplicates, but only highlight the visible
        // results. The inventory is searched once, regardless of its size.
        let ranked = search.rank(labels.chain(aliases), query, limit + controls);
        let mut seen = [false; Section::ALL.len()];
        ranked
            .into_iter()
            .filter_map(|rank| {
                let control = rank.checked_sub(self.0.len()).map(setting_control);
                let index = control.map_or(rank, |(section, _, _)| PAGE_COUNT + section as usize);
                let entry = &self.0[index];
                if let Entry::Setting(section) = entry
                    && std::mem::replace(&mut seen[*section as usize], true)
                {
                    return None;
                }
                let mut hit = Hit::matched(index, entry, en, search);
                if let Some((_, zh, english)) = control {
                    let (local, other) = if en { (english, zh) } else { (zh, english) };
                    let mut alias = search.highlights(local);
                    hit.control = Some(if alias.is_empty() {
                        alias = search.highlights(other);
                        other
                    } else {
                        local
                    });
                    hit.alias = alias;
                }
                Some(hit)
            })
            .take(limit)
            .collect()
    }
}

#[derive(Default)]
struct Hit {
    index: usize,
    problem: Option<Symptom>,
    control: Option<&'static str>,
    title: Vec<Range<usize>>,
    alias: Vec<Range<usize>>,
}

impl Hit {
    fn matched(index: usize, entry: &Entry, en: bool, search: &mut QuickSearch) -> Self {
        let (title, alias) = entry.labels(en);
        let mut hit = Self {
            index,
            problem: None,
            control: None,
            title: search.highlights(title),
            alias: search.highlights(alias),
        };
        if let Entry::Task(path) = entry {
            // The name is a UTF-8 suffix of the search path. A query spanning
            // both lines can match the full path without matching the name alone.
            let split = path.len() - title.len();
            if hit.title.is_empty() {
                hit.title.extend(
                    hit.alias
                        .iter()
                        .filter(|r| r.end > split)
                        .map(|r| r.start.saturating_sub(split)..r.end - split),
                );
            }
            hit.alias.retain_mut(|r| {
                r.end = r.end.min(split);
                r.start < r.end
            });
        }
        hit
    }
}

pub(super) struct Palette {
    parent: WeakEntity<Shell>,
    return_focus: Option<WeakFocusHandle>,
    input: Entity<InputState>,
    query: gpui::SharedString,
    search: QuickSearch,
    catalog: Catalog,
    loading: bool,
    hits: Vec<Hit>,
    cursor: usize,
    moved: bool,
    scroll: UniformListScrollHandle,
    en: bool,
    c: Colors,
}

impl Shell {
    pub(super) fn search_problem(&self) -> Option<Symptom> {
        if winordo::launch::lookup_input(&self.query).is_some() {
            Some(Symptom::Relaunch)
        } else {
            Symptom::recognize(&self.query)
        }
    }

    pub(super) fn investigate_search(&mut self, problem: Symptom, w: &mut Window, cx: &mut Cx) {
        if problem == Symptom::Relaunch && winordo::launch::lookup_input(&self.query).is_some() {
            let query = self.search.read(cx).value().to_string();
            self.lookup_program(&query, w, cx);
        } else {
            self.investigate(problem, w, cx);
        }
    }

    pub(super) fn investigate(&mut self, problem: Symptom, w: &mut Window, cx: &mut Cx) {
        if problem == Symptom::Impact {
            self.show_impact(w, cx);
            return;
        }
        self.navigate(suggestion(problem, self.en()).0, w, cx);
        match problem {
            Symptom::Startup => self.filter.state = 5,
            Symptom::Failure => self.filter.state = 1,
            _ => return,
        }
        self.rebuild(true);
    }

    pub(super) fn investigation_card(&self, problem: Symptom, cx: &Cx) -> Div {
        let (page, hint) = suggestion(problem, self.en());
        let c = self.c;
        stack()
            .size_full()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                line()
                    .size(px(52.))
                    .justify_center()
                    .rounded(px(15.))
                    .bg(c.tint)
                    .child(page.page_icon(true, 26., c.accent)),
            )
            .child(strong(hint, 18., c.text))
            .child(text(
                self.t(
                    "没有匹配的服务或任务，可以从这里开始排查。",
                    "No matching services or tasks. Try this view to investigate.",
                ),
                14.,
                c.muted,
            ))
            .child(
                line()
                    .mt_2()
                    .gap_2()
                    .child(self.button(
                        "open-investigation",
                        page.label(self.en()),
                        Some(I::ArrowUpRight),
                        Tone::Primary,
                        cx,
                        move |s, w, cx| s.investigate_search(problem, w, cx),
                    ))
                    .child(Kbd::label("Enter")),
            )
    }

    pub(super) fn search_suggestion(&self, cx: &Cx) -> Option<impl IntoElement + use<>> {
        let problem = Symptom::recognize(&self.query)?;
        let (page, hint) = suggestion(problem, self.en());
        Some(self.button(
            "search-suggestion",
            format!("{}  ·  {hint}", page.label(self.en())),
            Some(I::ArrowUpRight),
            Tone::Selected,
            cx,
            move |s, w, cx| s.investigate(problem, w, cx),
        ))
    }

    pub(super) fn open_quick(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.busy || self.dialog.is_some() || self.guide.is_some() || self.quick.is_some() {
            return;
        }
        let en = self.en();
        let c = self.c;
        let catalog = self.index.catalog.clone();
        let loading = self.loading;
        let parent = cx.weak_entity();
        let return_focus = w.focused(cx).map(|h| h.downgrade());
        self.quick = Some(cx.new(move |cx: &mut Context<Palette>| {
            let input = cx.new(|cx| InputState::new(w, cx));
            input.update(cx, |input, cx| {
                input.set_placeholder(
                    if en {
                        "Page, service, task, program.exe or symptom…"
                    } else {
                        "搜页面、服务、任务、程序名，或输入「黑窗」「关了又开」…"
                    },
                    w,
                    cx,
                );
                input.focus(w, cx);
            });
            cx.subscribe(&input, |view, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = input.read(cx).value();
                    if !same_search(&view.query, &query) {
                        view.query = query;
                        view.filter(cx);
                    }
                }
            })
            .detach();
            Palette {
                parent,
                return_focus,
                input,
                query: Default::default(),
                search: QuickSearch::default(),
                catalog,
                loading,
                hits: (0..PAGE_COUNT)
                    .map(|index| Hit {
                        index,
                        ..Default::default()
                    })
                    .collect(),
                cursor: 0,
                moved: false,
                scroll: UniformListScrollHandle::new(),
                en,
                c,
            }
        }));
        cx.notify();
    }
}

impl Palette {
    pub(super) fn reload(&mut self, catalog: Catalog, cx: &mut Context<Self>) {
        let previous = std::mem::replace(&mut self.catalog, catalog);
        let destination = self
            .hits
            .get(self.cursor)
            .filter(|_| self.moved)
            .map(|hit| &previous.0[hit.index]);
        self.loading = false;
        self.filter(cx);
        // Receiving the inventory while the palette is open must not
        // redirect Enter to a different item purely because its rank changed.
        if let Some(entry) = destination
            && let Some(index) = self
                .hits
                .iter()
                .position(|hit| entry.same_destination(&self.catalog.0[hit.index]))
        {
            self.cursor = index;
            self.moved = true;
            self.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let query = self.query.trim();
        let limit = if query.is_empty() { PAGE_COUNT } else { 48 };
        self.hits = self
            .catalog
            .matches(query, self.en, &mut self.search, limit);
        if winordo::launch::lookup_input(query).is_some() {
            if let Some(index) = self
                .catalog
                .0
                .iter()
                .position(|item| matches!(item, Entry::Page(Page::Sources)))
            {
                self.hits.retain(|hit| hit.index != index);
                self.hits.insert(
                    0,
                    Hit {
                        index,
                        ..Hit::default()
                    },
                );
                self.hits.truncate(limit);
            }
        } else if let Some(problem) = Symptom::recognize(query) {
            let (page, _) = suggestion(problem, self.en);
            let index = self
                .catalog
                .0
                .iter()
                .position(|item| matches!(item, Entry::Page(p) if *p == page));
            if let Some(index) = index {
                self.hits.retain(|hit| hit.index != index);
                // Keep exact names ahead of suggestions, including real
                // services or tasks with names like "CPU" or "startup".
                let after = self
                    .hits
                    .iter()
                    .take_while(|h| {
                        let (title, alias) = self.catalog.0[h.index].labels(self.en);
                        title.eq_ignore_ascii_case(query)
                            || h.control.unwrap_or(alias).eq_ignore_ascii_case(query)
                    })
                    .count();
                self.hits.insert(
                    after,
                    Hit {
                        index,
                        problem: Some(problem),
                        ..Hit::default()
                    },
                );
                self.hits.truncate(limit);
            }
        }
        self.cursor = 0;
        self.moved = false;
        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn finish(&mut self, ix: Option<usize>, w: &mut Window, cx: &mut Context<Self>) {
        let selected = ix.and_then(|i| self.hits.get(i));
        let destination = selected.map(|hit| &self.catalog.0[hit.index]);
        let query = self.input.read(cx).value();
        if ix.is_some() && destination.is_none() {
            return;
        }
        let palette = cx.entity_id();
        let _ = self.parent.update(cx, |shell, cx| {
            if shell
                .quick
                .as_ref()
                .is_none_or(|q| q.entity_id() != palette)
            {
                return;
            }
            shell.quick = None;
            // Only cancellation returns to the opener. Refreshing the inventory
            // while the palette was open may have removed that control.
            let opener = self
                .return_focus
                .as_ref()
                .filter(|_| destination.is_none())
                .and_then(WeakFocusHandle::upgrade)
                .filter(|h| {
                    h.is_rendered(w)
                        && shell.focus.contains(h, w)
                        && !shell.dialog_focus.contains(h, w)
                });
            opener.as_ref().unwrap_or(&shell.focus).focus(w, cx);
            match destination {
                Some(Entry::Page(_)) if let Some(problem) = selected.and_then(|h| h.problem) => {
                    shell.investigate(problem, w, cx)
                }
                Some(Entry::Page(Page::Sources))
                    if winordo::launch::lookup_input(&query).is_some() =>
                {
                    shell.lookup_program(&query, w, cx);
                }
                Some(Entry::Page(p)) => shell.switch_page(*p, w, cx),
                Some(Entry::Setting(section))
                    if let Some(target) = exact_control(*section, &query) =>
                {
                    shell.jump_to_setting(target, w, cx);
                }
                Some(Entry::Setting(section)) => shell.open_setting(*section, w, cx),
                Some(Entry::Service { name, .. }) => {
                    shell.jump(Target::Service(name.clone()), w, cx)
                }
                Some(Entry::Task(path)) => shell.jump(Target::Task(path.clone()), w, cx),
                None => {}
            }
            cx.notify();
        });
    }

    fn move_cursor(&mut self, by: isize, cx: &mut Context<Self>) {
        self.cursor = move_selection(self.cursor, self.hits.len(), by);
        self.moved = true;
        self.scroll
            .scroll_to_item(self.cursor, ScrollStrategy::Nearest);
        cx.notify();
    }

    fn key(&mut self, e: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "escape" => self.finish(None, w, cx),
            "k" if e.keystroke.modifiers.control => self.finish(None, w, cx),
            "enter" => self.finish(Some(self.cursor), w, cx),
            "down" | "up" | "pageup" | "pagedown" => {
                let step =
                    visible_rows(f32::from(w.viewport_size().height)).saturating_sub(1) as isize;
                let by = match e.keystroke.key.as_str() {
                    "up" => -1,
                    "pageup" => -step,
                    "pagedown" => step,
                    _ => 1,
                };
                self.move_cursor(by, cx);
            }
            _ => return,
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn row(&self, ix: usize, cx: &Context<Self>) -> impl IntoElement + use<> {
        let c = self.c;
        let active = ix == self.cursor;
        let hit = &self.hits[ix];
        let entry = &self.catalog.0[hit.index];
        let (page, detail) = match entry {
            Entry::Page(p) => (*p, false),
            Entry::Setting(_) => (Page::Settings, true),
            Entry::Service { .. } => (Page::Services, true),
            Entry::Task(_) => (Page::Tasks, true),
        };
        let (title, alias) = entry.row_labels(self.en);
        let alias = hit
            .problem
            .map_or(hit.control.unwrap_or(alias), |p| suggestion(p, self.en).1);
        let alias = ((detail || hit.problem.is_some() || !hit.alias.is_empty()) && title != alias)
            .then(|| gpui::SharedString::from(alias.to_owned()));
        let title = gpui::SharedString::from(title.to_owned());
        let marked = |value: gpui::SharedString, ranges: &[Range<usize>], font: f32, color| {
            let highlight = gpui::HighlightStyle {
                color: Some(c.accent),
                font_weight: Some(gpui::FontWeight::BOLD),
                ..Default::default()
            };
            div()
                .text_size(px(font))
                .line_height(px(font + design::QUICK_LEADING))
                .text_color(color)
                .child(
                    gpui::StyledText::new(value)
                        .with_highlights(ranges.iter().cloned().map(|r| (r, highlight))),
                )
        };
        line()
            .id(("jump", ix))
            .role(gpui::Role::ListBoxOption)
            .aria_label(title.clone())
            .when(
                matches!(entry, Entry::Task(_) | Entry::Service { .. }) || hit.control.is_some(),
                |el| {
                    el.when_some(alias.clone(), |el, description| {
                        el.aria_description(description)
                    })
                },
            )
            .aria_selected(active)
            .h(px(design::QUICK_ROW_HEIGHT))
            .w_full()
            .px_3()
            .gap_3()
            .rounded(px(design::RADIUS_CONTROL))
            .cursor_pointer()
            .when(active, |el| el.bg(c.tint))
            .on_mouse_move(cx.listener(move |s, _, _, cx| {
                if s.cursor != ix && ix < s.hits.len() {
                    s.cursor = ix;
                    s.moved = true;
                    cx.notify();
                }
            }))
            .active(|el| el.opacity(0.85))
            .child(page.page_icon(active, 19., if active { c.accent } else { c.muted }))
            .child(
                stack()
                    .flex_1()
                    .overflow_hidden()
                    .child(
                        entry
                            .truncate_label(marked(title, &hit.title, design::BODY, c.text), false),
                    )
                    .when_some(alias, |s, alias| {
                        s.child(entry.truncate_label(
                            marked(alias, &hit.alias, design::ANNOTATION, c.muted),
                            true,
                        ))
                    }),
            )
            .when(detail, |s| {
                s.child(text(page.label(self.en), design::CAPTION, c.muted))
            })
            .when(
                !detail && hit.problem.is_none() && page.tab_page() == page,
                |s| s.child(Kbd::label(page.shortcut())),
            )
            .child(icon(
                I::CornerDownLeft,
                14.,
                if active { c.accent } else { c.subtle.alpha(0.) },
            ))
            .on_click(cx.listener(move |v, _, w, cx| {
                cx.stop_propagation();
                v.finish(Some(ix), w, cx)
            }))
    }
}

// Keep a whole number of results on screen and one row of overlap when paging.
fn visible_rows(height: f32) -> usize {
    ((height * 0.58 / design::QUICK_ROW_HEIGHT).floor() as usize).clamp(2, 9)
}

impl Render for Palette {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.c;
        let empty = self.hits.is_empty();
        let waiting = match (self.en, self.loading && empty) {
            (true, true) => "Loading services and tasks…",
            (false, true) => "正在读取服务与任务…",
            (true, false) => "No matches. Try a shorter name.",
            (false, false) => "没有匹配项，试试更短的名称。",
        };
        let rows = visible_rows(w.viewport_size().height.into());
        let height = self.hits.len().clamp(2, rows) as f32 * design::QUICK_ROW_HEIGHT;
        let current = self
            .hits
            .get(self.cursor)
            .map(|hit| &self.catalog.0[hit.index]);
        let close = if self.en { "Close" } else { "关闭" };
        let input = line()
            .h(px(59.))
            .gap_2()
            .px_4()
            .border_b_1()
            .border_color(c.line)
            .child(icon(I::Search, 19., c.accent))
            .child(Input::new(&self.input).appearance(false).cleanable(true))
            .child(
                line()
                    .id("close-jump")
                    .role(gpui::Role::Button)
                    .aria_label(close)
                    .aria_keyshortcuts("Esc")
                    .p_1()
                    .rounded(px(design::RADIUS_CONTROL))
                    .cursor_pointer()
                    .hover(move |el| el.bg(c.hover))
                    .child(Kbd::label("Esc"))
                    .on_click(cx.listener(|s, _, w, cx| {
                        cx.stop_propagation();
                        s.finish(None, w, cx)
                    })),
            );
        let panel = stack()
            .id("jump-card")
            .w(px(575.))
            .max_w(gpui::relative(0.92))
            .bg(c.surface)
            .border_1()
            .border_color(c.line)
            .rounded(px(design::RADIUS_PANEL + 4.))
            .shadow_xl()
            .overflow_hidden()
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(input)
            .child(
                stack()
                    .id("jump-list")
                    .role(gpui::Role::ListBox)
                    .aria_label(if self.en {
                        "Quick jump"
                    } else {
                        "快速跳转"
                    })
                    .m_2()
                    .h(px(height))
                    .relative()
                    .when(empty, |v| {
                        v.justify_center()
                            .items_center()
                            .gap_2()
                            .child(icon(I::Search, 20., c.subtle))
                            .child(text(waiting, 13., c.muted))
                    })
                    .when(!empty, |el| {
                        el.child(
                            uniform_list(
                                "jump-results",
                                self.hits.len(),
                                cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                                    range.map(|i| this.row(i, cx)).collect::<Vec<_>>()
                                }),
                            )
                            .track_scroll(&self.scroll)
                            .size_full(),
                        )
                        .child(Scrollbar::vertical(&self.scroll).viewport_from_layout())
                    }),
            )
            .child(
                line()
                    .h(px(41.))
                    .rounded_b(px(14.))
                    .px_4()
                    .gap_2()
                    .border_t_1()
                    .border_color(c.line)
                    .bg(c.bg)
                    .when_some(current, |el, entry| {
                        el.child(Kbd::label("↑ ↓"))
                            .child(text(if self.en { "Select" } else { "选择" }, 12., c.muted))
                            .child(
                                text(
                                    format!("{} / {}", self.cursor + 1, self.hits.len()),
                                    12.,
                                    c.subtle,
                                )
                                .font_features(design::tabular()),
                            )
                            .child(spacer())
                            .child(strong(entry.action(self.en), 13., c.text))
                            .child(Kbd::label("Enter"))
                    })
                    .when(empty, |el| {
                        el.child(text(
                            if self.en {
                                "Quick jump"
                            } else {
                                "快速跳转"
                            },
                            12.,
                            c.muted,
                        ))
                    }),
            );
        stack()
            .id("jump-backdrop")
            .key_context("QuickJump")
            .on_action(cx.listener(|s, _: &NextHit, _, cx| s.move_cursor(1, cx)))
            .on_action(cx.listener(|s, _: &PreviousHit, _, cx| s.move_cursor(-1, cx)))
            .absolute()
            .inset_0()
            .occlude()
            .items_center()
            .pt(px((f32::from(w.viewport_size().height) * 0.13).min(105.)))
            .bg(gpui::rgba(0x0b12205c))
            .on_click(cx.listener(|this, _, w, cx| this.finish(None, w, cx)))
            .capture_key_down(cx.listener(Self::key))
            .child(motion::reveal("jump-in", panel, -6.))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching_task_names_show_distinct_folders_and_rank_by_full_path() {
        let entries = [
            Entry::Task(r"\甲组\Sync 同步".into()),
            Entry::Task(r"\乙组\Sync 同步".into()),
        ];
        assert_eq!(entries[0].row_labels(false), ("Sync 同步", "\\甲组\\"));
        assert_eq!(entries[1].row_labels(true), ("Sync 同步", "\\乙组\\"));
        assert!(!entries[0].same_destination(&entries[1]));
        let mut search = QuickSearch::default();
        let path = r"\乙组\Sync 同步";
        assert_eq!(entries[1].labels(true).1, path);
        assert_eq!(
            search.rank(entries.iter().map(|e| e.labels(true)), path, 2),
            [1]
        );
    }

    #[test]
    fn a_match_across_the_folder_separator_highlights_both_utf8_labels() {
        let entry = Entry::Task(r"\工具\Beta组\同步Sync".into());
        let mut search = QuickSearch::default();
        assert_eq!(search.rank([entry.labels(false)], r"Beta组\同步", 1), [0]);
        let hit = Hit::matched(0, &entry, false, &mut search);
        let (title, folder) = entry.row_labels(false);
        let marked = |text: &str, ranges: Vec<Range<usize>>| {
            ranges.into_iter().map(|r| &text[r]).collect::<String>()
        };
        assert_eq!(marked(title, hit.title), "同步");
        assert_eq!(marked(folder, hit.alias), "Beta组\\");
    }

    #[test]
    fn root_task_labels_are_localized_without_changing_the_search_path() {
        let entry = Entry::Task(r"\清理".into());
        assert_eq!(entry.labels(false), ("清理", r"\清理"));
        assert!(entry.row_labels(false).1.contains("根目录"));
        assert!(entry.row_labels(true).1.contains("Root folder"));
        let mut search = QuickSearch::default();
        assert_eq!(search.rank([entry.labels(false)], r"\清理", 1), [0]);
        let hit = Hit::matched(0, &entry, false, &mut search);
        let (title, folder) = entry.row_labels(false);
        assert_eq!(&title[hit.title[0].clone()], "清理");
        assert_eq!(&folder[hit.alias[0].clone()], "\\");
    }

    #[test]
    fn only_task_and_service_identifiers_keep_both_ends_in_quick_jump() {
        let keeps_suffix = |entry: &Entry, alias| {
            let mut label = entry.truncate_label(div(), alias);
            matches!(
                label.text_style().text_overflow,
                Some(gpui::TextOverflow::TruncateMiddle(_))
            )
        };
        let task = Entry::Task(r"\Vendor\同步任务-25".into());
        assert!(keeps_suffix(&task, false));
        assert!(keeps_suffix(&task, true));
        let service = Entry::Service {
            display: "Background sync".into(),
            name: "Sync_25".into(),
        };
        assert!(!keeps_suffix(&service, false));
        assert!(keeps_suffix(&service, true));
        assert!(!keeps_suffix(&Entry::Setting(Section::About), true));
    }

    #[test]
    fn reload_matches_destinations_not_display_names_or_positions() {
        let service = |name: &str, title: &str| Entry::Service {
            name: name.into(),
            display: title.into(),
        };
        let before = service("Svc", "Example");
        assert!(before.same_destination(&service("Svc", "Renamed")));
        assert!(!before.same_destination(&service("Other", "Example")));
        assert!(!before.same_destination(&Entry::Task("Svc".into())));
        assert!(!Entry::Page(Page::Services).same_destination(&Entry::Page(Page::Hosts)));
    }

    #[test]
    fn quick_jump_pages_fit_the_short_window() {
        for height in [590., 660., 720., 820., 1080.] {
            let count = visible_rows(height);
            assert!((2..=9).contains(&count));
            assert!(count as f32 * design::QUICK_ROW_HEIGHT <= height * 0.58);
        }
    }

    #[test]
    fn settings_can_be_found_by_control_name_without_filling_the_default_menu() {
        let catalog = Catalog::default();
        let mut search = QuickSearch::default();
        let pages = catalog.matches("", false, &mut search, PAGE_COUNT);
        assert_eq!(pages.len(), PAGE_COUNT);
        assert!(
            pages
                .iter()
                .all(|hit| matches!(catalog.0[hit.index], Entry::Page(_)))
        );
        for (query, english, section) in [
            ("检查更新", false, Section::About),
            ("自动检查更新", false, Section::About),
            ("check for updates", true, Section::About),
            ("列表刷新间隔", false, Section::Refresh),
            ("刷新间隔", false, Section::Refresh),
            ("页面动效", false, Section::Motion),
            ("减少动效", false, Section::Motion),
            ("紧凑列表", false, Section::Appearance),
            ("本地数据", false, Section::Data),
            ("local data", true, Section::Data),
            ("refresh interval", true, Section::Refresh),
            ("reduced motion", true, Section::Motion),
        ] {
            let results = catalog.matches(query, english, &mut search, 48);
            assert!(
                matches!(results.first().map(|hit| &catalog.0[hit.index]), Some(Entry::Setting(actual)) if *actual == section),
                "{query}"
            );
        }
    }

    #[test]
    fn bilingual_control_names_highlight_one_section_without_creating_actions() {
        let catalog = Catalog::default();
        let mut search = QuickSearch::default();
        for (section, zh, english) in (0..CONTROL_COUNT).map(setting_control) {
            for name in [zh, english] {
                for en in [false, true] {
                    let hits = catalog.matches(name, en, &mut search, 48);
                    let first = hits.first().expect(name);
                    assert!(
                        matches!(catalog.0[first.index], Entry::Setting(s) if s == section),
                        "{name}"
                    );
                    assert_eq!(first.control, Some(name));
                    let marked: String = first.alias.iter().map(|r| &name[r.clone()]).collect();
                    assert_eq!(marked, name.replace(' ', ""));
                    assert_eq!(hits.iter().filter(|h| h.index == first.index).count(), 1);
                }
            }
        }
    }

    #[test]
    fn complete_appearance_names_land_on_their_group_in_either_language() {
        for (zh, en, group) in [
            ("深色", "Dark", SettingControl::Theme),
            ("湖青", "Lagoon", SettingControl::Accent),
            ("界面语言", "English", SettingControl::Language),
            ("列表字号", "Larger", SettingControl::TextSize),
            ("紧凑列表", "Compact rows", SettingControl::Compact),
        ] {
            for query in [zh, en, group.label(false), group.label(true)] {
                let query = format!(" {} ", query.to_ascii_uppercase());
                assert_eq!(exact_control(Section::Appearance, &query), Some(group));
                assert_eq!(exact_control(Section::About, &query), None);
            }
        }
        for query in ["", "列表", "compact", "字号", "Appearance", "Components"] {
            assert_eq!(exact_control(Section::Appearance, query), None);
        }
    }

    #[test]
    fn only_complete_startup_access_queries_focus_the_read_only_group() {
        let access = SettingControl::StartupAccess;
        for name in [
            "管理员",
            "管理员权限",
            "启动权限",
            " administrator ",
            "Administrator access",
            "uAc",
            access.label(false),
            access.label(true),
        ] {
            assert_eq!(exact_control(Section::Data, name), Some(access));
            assert_eq!(exact_control(Section::Appearance, name), None);
        }
        for query in [
            "本地数据",
            "local data",
            "权限",
            "admin",
            r"C:\Tools\UAC.exe",
            r"\管理员\任务",
        ] {
            assert_eq!(exact_control(Section::Data, query), None);
        }
    }

    #[test]
    fn only_complete_about_labels_focus_a_control_in_either_language() {
        for item in AboutControl::ALL {
            assert_eq!(AboutControl::exact(item.label(false)), Some(item));
            let query = format!(" {} ", item.label(true).to_ascii_uppercase());
            assert_eq!(AboutControl::exact(&query), Some(item));
        }
        for query in [
            "",
            "关于",
            "About",
            "开组",
            "updates",
            "检查",
            "Compact rows",
        ] {
            assert_eq!(AboutControl::exact(query), None);
        }
    }

    #[test]
    fn matching_multiple_controls_keeps_room_for_other_destinations() {
        let data = Inventory {
            tasks: (0..100)
                .map(|i| Task {
                    path: format!(r"\Jobs\Check for updates {i}"),
                    ..Task::default()
                })
                .collect(),
            ..Inventory::default()
        };
        let catalog = Catalog::new(&data);
        let mut search = QuickSearch::default();
        let hits = catalog.matches("CHECK for updatES", true, &mut search, 48);
        assert_eq!(hits.len(), 48);
        assert_eq!(
            hits.iter()
                .filter(|h| matches!(catalog.0[h.index], Entry::Setting(Section::About)))
                .count(),
            1
        );
        let hits = catalog.matches("开组", true, &mut search, 48);
        let first = &hits[0];
        assert_eq!(first.control, Some("开源组件"));
        assert_eq!(first.alias, [0..3, 6..9]);
    }
}
