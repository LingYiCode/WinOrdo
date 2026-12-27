mod calendar;
mod common;
mod dashboard;
mod design;
mod detail;
mod dialogs;
mod feedback;
mod graph;
mod guide;
mod history;
mod hosts;
mod lists;
#[cfg(feature = "frame-metrics")]
mod metrics;
mod motion;
mod navigation;
mod preferences;
mod quick;
mod sources;
mod style;
mod trace;

use anyhow::{Context as _, Result};
use chrono::{Local, NaiveDate};
use common::*;
use dialogs::Dialog;
use gpui::{
    Animation, AnimationExt, App, Bounds, Context, Div, Entity, FocusHandle, Focusable,
    ScrollStrategy, UniformListScrollHandle, Window, WindowBounds, WindowOptions, div, prelude::*,
    px, size,
};
use gpui_kit::{
    assets::IconName as I,
    base::FocusTrapElement,
    component::{
        self, Theme as KitTheme, ThemeMode, TitleBar,
        input::{Input, InputEvent, InputState},
        resizable::ResizableState,
        scroll::ScrollableElement,
    },
};
use lists::{Filter, Row};
use std::{
    collections::{BTreeSet, HashMap, VecDeque},
    ops::ControlFlow,
    path::PathBuf,
    time::Duration,
};
use style::*;
use tokio::{
    runtime::{Builder, Handle},
    task::JoinHandle,
};
use winordo::{
    analysis::{self, Finding, Graph, Stats},
    interaction::{Guide, Visits},
    model::*,
    native::{self, elevation::Outcome as Elevation, resources::Monitor},
    settings::{self, Accent, Appearance, Interface, Language, Preferences, Theme},
    store::{Record, Store},
};

type Cx<'a> = Context<'a, Shell>;

fn startup_request(enabled: bool, ask: impl FnOnce() -> Elevation) -> ControlFlow<(), Elevation> {
    if !enabled {
        return ControlFlow::Continue(Elevation::Skipped);
    }
    match ask() {
        Elevation::Launched => ControlFlow::Break(()),
        other => ControlFlow::Continue(other),
    }
}

pub fn run() -> Result<()> {
    let ControlFlow::Continue(request) =
        startup_request(native::elevation::should_request(), || {
            native::elevation::request(None)
        })
    else {
        return Ok(());
    };
    let rt = Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("winordo")
        .enable_time()
        .build()?;
    let handle = rt.handle().clone();
    let dir = settings::data_dir()?;
    let prefs = Preferences::load(&dir);
    // Start the read-only Windows inventory while GPUI creates its device
    // and window. Never wait on the UI thread, even for the first frame.
    let initial_inventory = read_inventory(&handle);
    gpui_kit::application().with_assets(Assets).run(move |cx| {
        gpui_kit::init(cx);
        quick::bind_keys(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let area = cx
            .primary_display()
            .map(|d| d.visible_bounds().size)
            .unwrap_or(size(px(1366.), px(800.)));
        let initial = size(
            (area.width - px(48.)).min(px(1260.)),
            (area.height - px(44.)).min(px(826.)),
        );
        let bounds = Bounds::centered(None, initial, cx);
        // Window tests send input only to their own HWND. Opening inactive
        // keeps the current editor in front and its keyboard focus intact.
        let activate = !std::env::args_os()
            .skip(1)
            .any(|arg| arg == "--no-activate");
        let minimum = size(px(880.).min(initial.width), px(590.).min(initial.height));
        // Simulate a small high-DPI work area in a background diagnostic window.
        #[cfg(feature = "frame-metrics")]
        let minimum = if !activate
            && std::env::args_os()
                .skip(1)
                .any(|arg| arg == "--compact-test")
        {
            size(px(780.).min(minimum.width), px(370.).min(minimum.height))
        } else {
            minimum
        };
        let options = WindowOptions {
            focus: activate,
            // Profiling in a background window keeps keyboard focus with the
            // user. Only the isolated test opts out of GPUI's idle 30 Hz cap.
            #[cfg(feature = "frame-metrics")]
            inactive_frame_interval: if !activate && metrics::enabled() {
                None
            } else {
                WindowOptions::default().inactive_frame_interval
            },
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(minimum),
            ..TitleBar::window_options()
        };
        let opened = gpui_kit::open_window(options, cx, move |window, cx| {
            window.set_window_title("WinOrdo · 时序");
            cx.new(|cx| Shell::new(window, cx, handle, dir, prefs, initial_inventory, request))
        });
        cx.spawn(async move |cx| {
            if let Err(error) = opened.await {
                use windows::{
                    Win32::UI::WindowsAndMessaging::*,
                    core::{HSTRING, w},
                };
                unsafe {
                    MessageBoxW(
                        None,
                        &HSTRING::from(format!("{error:#}")),
                        w!("WinOrdo"),
                        MB_ICONERROR,
                    );
                }
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
    Ok(())
}

#[derive(Debug, Clone, Copy, Default, Eq, PartialEq)]
enum Page {
    #[default]
    Home,
    Services,
    Tasks,
    Calendar,
    Graph,
    Timeline,
    Optimizer,
    History,
    Settings,
    Search,
    Trace,
    Hosts,
    Sources,
}
const NAV: [Page; 8] = [
    Page::Home,
    Page::Services,
    Page::Tasks,
    Page::Calendar,
    Page::Graph,
    Page::Timeline,
    Page::Optimizer,
    Page::History,
];

impl Page {
    fn tab_page(self) -> Self {
        match self {
            Self::Trace => Self::Timeline,
            Self::Hosts => Self::Services,
            Self::Sources => Self::Home,
            _ => self,
        }
    }
    fn search_hint(self, en: bool, browsing: bool) -> &'static str {
        let (zh, english) = match self {
            Self::Sources => ("输入文件名或粘贴路径…", "File name or path…"),
            Self::Hosts => ("筛选进程、PID 或关联服务…", "Process, PID or service…"),
            Self::Graph if browsing => ("查找与根服务关联的服务…", "Find a related service…"),
            Self::Services | Self::Graph => ("筛选服务、厂商或 PID…", "Service, publisher or PID…"),
            Self::Tasks => ("筛选任务、路径或参数…", "Task, path or arguments…"),
            Self::Trace => ("筛选相关服务、任务或程序…", "Service, task or program…"),
            Self::Timeline => ("筛选活动、时间或事件 ID…", "Activity, time or event ID…"),
            Self::History => ("筛选当前页快照…", "Snapshots on this page…"),
            Self::Optimizer => ("筛选待排查项…", "Filter review items…"),
            _ => ("搜索服务、计划任务…", "Search services and tasks…"),
        };
        if en { english } else { zh }
    }

    fn label(self, en: bool) -> &'static str {
        let (zh, english) = match self {
            Self::Home => ("系统概览", "Overview"),
            Self::Services => ("服务管理", "Services"),
            Self::Tasks => ("计划任务", "Scheduled tasks"),
            Self::Calendar => ("执行日历", "Calendar"),
            Self::Graph => ("依赖关系", "Dependencies"),
            Self::Timeline => ("活动历史", "Timeline"),
            Self::Optimizer => ("系统优化", "Optimizer"),
            Self::History => ("配置快照", "Snapshots"),
            Self::Settings => ("设置", "Settings"),
            Self::Search => ("搜索结果", "Search results"),
            Self::Trace => ("闪窗排查", "Window trace"),
            Self::Hosts => ("服务资源表", "Service usage"),
            Self::Sources => ("查应用服务", "App services"),
        };
        if en { english } else { zh }
    }
}

#[derive(Default)]
struct Index {
    services: Vec<String>,
    tasks: Vec<String>,
    events: Vec<String>,
    evidence: winordo::investigation::EventIndex,
    catalog: quick::Catalog,
    programs: winordo::launch::Catalog,
    activity: [analysis::ActivityHour; 24],
    upcoming: Vec<usize>,
    stats: Stats,
    graph: Graph,
    directory: graph::Directory,
    findings: Vec<Finding>,
}
type InventoryTask = JoinHandle<Result<(Inventory, Index)>>;

fn read_inventory(rt: &Handle) -> InventoryTask {
    rt.spawn_blocking(|| {
        let data = native::inventory();
        let index = Index::build(&data);
        Ok((data, index))
    })
}

impl Index {
    fn build(d: &Inventory) -> Self {
        let mut upcoming: Vec<_> = d
            .tasks
            .iter()
            .enumerate()
            .filter_map(|(i, t)| {
                (t.next.is_some_and(|at| at > d.collected_at) && t.enabled == Some(true))
                    .then_some(i)
            })
            .collect();
        upcoming.sort_by_key(|i| d.tasks[*i].next);
        upcoming.truncate(5);
        Self {
            upcoming,
            services: d.services.iter().map(analysis::search_service).collect(),
            tasks: d.tasks.iter().map(analysis::search_task).collect(),
            events: d.events.iter().map(analysis::search_event).collect(),
            catalog: quick::Catalog::new(d),
            programs: winordo::launch::Catalog::build(
                d,
                &std::env::var("SystemRoot").unwrap_or_default(),
                native::files::executable,
            ),
            evidence: winordo::investigation::EventIndex::build(d),
            activity: analysis::hourly_activity(&d.events, d.collected_at),
            stats: Stats::collect(d),
            graph: Graph::with_support(&d.services, &d.supporting),
            directory: graph::Directory::build(d),
            findings: analysis::findings(d),
        }
    }
}

struct Shell {
    rt: Handle,
    dir: PathBuf,
    prefs: Preferences,
    ui: Interface,
    appearance: Appearance,
    preferences: preferences::Panel,
    auto_refresh: preferences::AutoRefresh,
    releases: preferences::ReleaseCheck,
    guide: Option<guide::Tour>,
    quick: Option<Entity<quick::Palette>>,
    visits: Visits<navigation::View>,
    motion: motion::Motion,
    c: Colors,
    focus: FocusHandle,
    dialog_focus: FocusHandle,
    notice_focus: FocusHandle,
    warnings_focus: FocusHandle,
    search: Entity<InputState>,
    visible: bool,
    loading: bool,
    busy: bool,
    compact: bool,
    wide: bool,
    short: bool,
    notice: Option<String>,
    acknowledgement: Option<(String, gpui::Task<()>)>,
    dialog: Option<Dialog>,
    data: Inventory,
    index: Index,
    frame: std::sync::Arc<winordo::usage::Frame>,
    sample_error: Option<String>,
    hosts: hosts::Panel,
    lookup: sources::Lookup,
    samples: VecDeque<std::sync::Arc<winordo::usage::Frame>>,
    chart: dashboard::Metric,
    records: Vec<Record>,
    history: history::Pager,
    page: Page,
    query: String,
    filter: Filter,
    selected: Option<Target>,
    checked: BTreeSet<Target>,
    rows: Vec<Row>,
    hidden_matches: usize,
    list_cursor: Option<usize>,
    split: Entity<ResizableState>,
    scroll: UniformListScrollHandle,
    trace: trace::Trace,
    graph: graph::Diagram,
    calendar: calendar::Calendar,
    history_id: Option<i64>,
    history_checked: BTreeSet<i64>,
    signature: HashMap<String, String>,
}

// Both search views trim for matching. Keep the typed spaces for the next
// word without resetting the keyboard choice that Enter will open.
fn same_search(previous: &str, next: &str) -> bool {
    previous.trim() == next.trim()
}

fn settings_load_notice(file: &str, error: &anyhow::Error, language: Language) -> String {
    let invalid_interval = error.is::<settings::InvalidRefreshInterval>();
    let summary = match (language, invalid_interval) {
        (Language::Zh, true) => "刷新间隔无效，已改用手动刷新".to_owned(),
        (Language::En, true) => "Invalid interval. Using manual refresh.".to_owned(),
        (Language::Zh, false) => format!("无法读取 {file}，已使用默认设置"),
        (Language::En, false) => format!("Cannot read {file}. Using defaults."),
    };
    format!("{summary}\n\n{error:#}")
}

fn elevation_notice(
    outcome: Elevation,
    language: Language,
    existing: Option<String>,
) -> Option<String> {
    let (zh, en) = match outcome {
        Elevation::Cancelled => (
            "已取消授权，正以普通权限运行",
            "Cancelled. Running without admin rights.",
        ),
        Elevation::Denied => (
            "Windows 拒绝授权，正以普通权限运行",
            "Access denied. Running without admin rights.",
        ),
        Elevation::Failed => (
            "管理员启动失败，正以普通权限运行",
            "Admin launch failed. Running without admin rights.",
        ),
        Elevation::UnknownElevation => (
            "无法确认当前权限，已继续启动",
            "Could not verify privileges. Continuing startup.",
        ),
        Elevation::AlreadyElevated | Elevation::Skipped | Elevation::Launched => return existing,
    };
    let summary = if language == Language::En { en } else { zh };
    Some(match existing {
        Some(details) => format!("{summary}\n\n{details}"),
        None => summary.to_owned(),
    })
}

impl Shell {
    fn new(
        window: &mut Window,
        cx: &mut Cx,
        rt: Handle,
        dir: PathBuf,
        prefs: Result<Preferences>,
        initial_inventory: InventoryTask,
        request: Elevation,
    ) -> Self {
        let language = prefs.as_ref().map(|p| p.language).unwrap_or_default();
        let mut notice = prefs
            .as_ref()
            .err()
            .map(|e| settings_load_notice("config.toml", e, language));
        let ui = Interface::load(&dir).unwrap_or_else(|e| {
            notice = Some(settings_load_notice("interface.toml", &e, language));
            Interface {
                guide_completed: true,
                ..Default::default()
            }
        });
        motion::apply(ui.reduced_motion, cx);
        let appearance = Appearance::load(&dir).unwrap_or_else(|e| {
            notice.get_or_insert_with(|| settings_load_notice("appearance.toml", &e, language));
            Appearance::default()
        });
        let prefs = prefs.unwrap_or_default();
        let (request, goal) = match native::elevation::resumed_goal() {
            Ok(goal) => (request, goal),
            Err(failure) => (failure, None),
        };
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let search = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&search, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.update_query(input.read(cx).value().to_lowercase(), cx);
            }
        })
        .detach();
        cx.observe_window_visibility(window, |this, v, _, cx| {
            this.visible = v.is_visible();
            this.sync_refresh_timer(cx);
            cx.notify();
        })
        .detach();
        // GPUI Kit reads SPI_GETCLIENTAREAANIMATION only on request on Windows.
        // Pick up changes made in Windows Settings when returning to this app.
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() && this.ui.reduced_motion.is_none() {
                let previous = cx.reduce_motion();
                gpui_kit::base::apply_system_reduce_motion(cx);
                if previous != cx.reduce_motion() {
                    cx.notify();
                }
            }
        })
        .detach();
        cx.observe_window_appearance(window, |this, window, cx| {
            if this.prefs.theme == Theme::System {
                this.apply_theme(window, cx);
            }
        })
        .detach();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_window, cx| {
            weak.update(cx, |this, cx| {
                if this.busy {
                    this.notice = Some(
                        this.t(
                            "正在写入，请稍后关闭",
                            "A change is in progress. Please wait.",
                        )
                        .into(),
                    );
                    cx.notify();
                }
                #[cfg(feature = "frame-metrics")]
                if !this.busy {
                    metrics::report(_window, &this.dir);
                }
                !this.busy
            })
            .unwrap_or(true)
        });
        let releases = preferences::ReleaseCheck::load(&dir);
        let mut this = Self {
            releases,
            rt,
            dir,
            prefs,
            ui,
            appearance,
            preferences: Default::default(),
            auto_refresh: Default::default(),
            guide: (!ui.guide_completed && goal.is_none()).then(guide::Tour::new),
            quick: None,
            visits: Visits::default(),
            motion: motion::Motion::default(),
            c: design::palette(false, appearance.accent),
            focus,
            dialog_focus: cx.focus_handle(),
            notice_focus: cx.focus_handle(),
            warnings_focus: cx.focus_handle().tab_stop(true),
            search,
            visible: true,
            loading: false,
            busy: false,
            compact: false,
            wide: false,
            short: false,
            notice: elevation_notice(request, language, notice),
            acknowledgement: None,
            dialog: None,
            data: Inventory::default(),
            index: Index::default(),
            frame: Default::default(),
            lookup: Default::default(),
            sample_error: None,
            hosts: hosts::Panel::new(window, cx),
            samples: VecDeque::new(),
            chart: dashboard::Metric::Activity,
            records: vec![],
            history: Default::default(),
            page: Page::Home,
            query: String::new(),
            filter: Filter::default(),
            selected: None,
            checked: BTreeSet::new(),
            rows: vec![],
            hidden_matches: 0,
            list_cursor: None,
            split: cx.new(|_| ResizableState::default()),
            scroll: UniformListScrollHandle::new(),
            trace: trace::Trace::new(),
            graph: Default::default(),
            calendar: Default::default(),
            history_id: None,
            history_checked: BTreeSet::new(),
            signature: HashMap::new(),
        };
        this.apply_theme(window, cx);
        this.localize(window, cx);
        this.receive_inventory(initial_inventory, cx);
        this.poll(cx);
        if let Some(problem) = goal {
            this.investigate(problem, window, cx);
        } else if request == Elevation::Skipped
            && let Some(path) = sources::startup_path(std::env::args_os().skip(1))
        {
            this.lookup_program(&path, window, cx);
        }
        this
    }

    fn en(&self) -> bool {
        self.prefs.language == Language::En
    }
    fn localize(&self, window: &mut Window, cx: &mut Cx) {
        component::set_locale(self.t("zh-CN", "en"));
        self.placeholder(window, cx);
    }
    fn placeholder(&self, window: &mut Window, cx: &mut Cx) {
        let hint = self.page.search_hint(self.en(), self.graph.browsing());
        self.search
            .update(cx, |input, cx| input.set_placeholder(hint, window, cx));
    }
    fn apply_theme(&mut self, window: &mut Window, cx: &mut Cx) {
        let mode = match self.prefs.theme {
            Theme::Light => ThemeMode::Light,
            Theme::Dark => ThemeMode::Dark,
            Theme::System => window.appearance().into(),
        };
        self.c = design::palette(mode.is_dark(), self.appearance.accent);
        KitTheme::change(mode, Some(window), cx);
        let c = self.c;
        KitTheme::update(cx, |theme| {
            theme.font_family = design::FONT_UI.into();
            theme.mono_font_family = design::FONT_MONO.into();
            theme.font_size = px(design::BODY);
            theme.radius = px(design::RADIUS_CONTROL);
            theme.radius_lg = px(design::RADIUS_PANEL);
            let colors = &mut theme.colors;
            colors.background = c.surface;
            colors.foreground = c.text;
            colors.border = c.line;
            colors.input = c.line;
            colors.ring = c.accent.alpha(0.48);
            colors.selection = c.accent.alpha(0.22);
            colors.accent = c.tint;
            colors.accent_foreground = c.accent;
            colors.popover = c.surface;
            colors.popover_foreground = c.text;
            colors.primary = c.primary;
            colors.primary_hover = c.primary_hover;
            colors.primary_active = c.primary_hover;
            colors.primary_foreground = gpui::white();
            colors.secondary = c.nav;
            colors.secondary_hover = c.hover;
            colors.secondary_active = c.tint;
            colors.secondary_foreground = c.text;
            colors.muted = c.hover;
            colors.muted_foreground = c.muted;
            colors.switch = c.subtle;
            colors.list = c.surface;
            colors.list_active = c.tint;
            colors.list_active_border = c.accent;
            colors.list_hover = c.hover;
            colors.list_head = c.nav;
            colors.list_highlight_foreground = c.accent;
            colors.tab_bar_segmented = c.hover;
            colors.tab_active = c.surface;
            colors.tab_active_foreground = c.accent;
            colors.tab_foreground = c.muted;
            colors.switch_thumb = gpui::white();
            colors.skeleton = c.hover;
            colors.table = c.surface;
            colors.table_head = c.nav;
            colors.table_head_foreground = c.muted;
            colors.table_even = c.bg.alpha(0.52);
            colors.table_active = c.tint;
            colors.table_active_border = c.accent;
            colors.table_row_border = c.line.alpha(0.64);
            colors.table_hover = c.hover;
        });
        cx.notify();
    }

    fn job<V: Send + 'static>(
        &self,
        cx: &Cx,
        work: impl FnOnce() -> Result<V> + Send + 'static,
        finish: impl FnOnce(&mut Self, Result<V>, &mut Cx) + 'static,
    ) {
        Self::receive(cx, self.rt.spawn_blocking(work), finish);
    }

    fn receive<V: Send + 'static>(
        cx: &Cx,
        task: JoinHandle<Result<V>>,
        finish: impl FnOnce(&mut Self, Result<V>, &mut Cx) + 'static,
    ) {
        cx.spawn(async move |weak, cx| {
            let result = task
                .await
                .context("Background worker failed")
                .and_then(|x| x);
            let _ = weak.update(cx, |this, cx| {
                finish(this, result, cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh(&mut self, cx: &mut Cx) {
        if self.loading || self.busy {
            return;
        }
        if self.page == Page::History {
            self.load_history(false, cx);
        }
        self.receive_inventory(read_inventory(&self.rt), cx);
    }

    fn receive_inventory(&mut self, task: InventoryTask, cx: &mut Cx) {
        self.loading = true;
        self.auto_refresh.begin();
        Self::receive(cx, task, |s, res, cx| {
            s.loading = false;
            s.show_read_result(res.is_ok(), cx);
            s.auto_refresh
                .complete(s.prefs.refresh_seconds, res.is_ok());
            match res {
                Ok((data, index)) => {
                    let reading = lists::ReadingPosition::capture(s);
                    s.data = data;
                    s.index = index;
                    s.signature.clear();
                    s.calendar.invalidate();
                    s.rebuild(false);
                    s.refresh_application(cx);
                    reading.restore(s);
                    if s.page == Page::Calendar {
                        s.plan_calendar(cx);
                    }
                }
                Err(e) => s.notice = Some(format!("{e:#}")),
            }
            if let Some(quick) = &s.quick {
                quick.update(cx, |view, cx| view.reload(s.index.catalog.clone(), cx));
            }
        });
        cx.notify();
    }

    fn poll(&self, cx: &Cx) {
        let rt = self.rt.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |weak, cx| {
            let mut sampler = Monitor::default();
            executor.timer(Duration::from_millis(550)).await;
            loop {
                let Ok(sample) = weak.update(cx, |s, _| s.visible && !s.busy) else {
                    break;
                };
                if !sample {
                    executor.timer(Duration::from_secs(3)).await;
                    continue;
                }
                let Ok((used, res)) = rt
                    .spawn_blocking(move || {
                        let frame = sampler.read();
                        (sampler, frame)
                    })
                    .await
                else {
                    break;
                };
                sampler = used;
                if weak
                    .update(cx, |s, cx| {
                        match res {
                            Ok(frame) => {
                                s.sample_error = None;
                                s.frame = std::sync::Arc::new(frame);
                                winordo::usage::remember(&mut s.samples, s.frame.clone());
                            }
                            Err(e) => {
                                s.sample_error = Some(format!(
                                    "{} · {e:#}",
                                    s.t("资源采样失败", "Sampling failed")
                                ));
                                s.frame = Default::default();
                                s.samples.clear();
                            }
                        }
                        if s.page == Page::Hosts && s.hosts.live() {
                            s.sync_table(false, cx);
                            cx.notify();
                        }
                        if s.dialog.is_none()
                            && s.guide.is_none()
                            && s.quick.is_none()
                            && ((s.page == Page::Home && !s.chart.is_event())
                                || (s.page == Page::Services && s.checked.is_empty()))
                        {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
                executor.timer(Duration::from_secs(3)).await;
            }
        })
        .detach();
    }

    fn clear_query(&mut self, w: &mut Window, cx: &mut Cx) {
        self.search
            .update(cx, |input, cx| input.set_value("", w, cx));
        self.update_query(String::new(), cx);
        self.focus.focus(w, cx);
    }

    fn update_query(&mut self, query: String, cx: &mut Cx) {
        if self.query == query || (self.page == Page::Search && same_search(&self.query, &query)) {
            self.query = query;
            return;
        }
        self.lookup.leave_app(&query, cx);
        self.query = query;
        if self.page == Page::Sources {
            self.filter.state = 0;
            self.filter.exact = false;
        }
        if !self.query.is_empty()
            && matches!(self.page, Page::Home | Page::Calendar | Page::Settings)
        {
            self.enter_search(cx);
        }
        self.checked.clear();
        self.history_checked.clear();
        self.selected = None;
        self.history_id = None;
        self.rebuild(true);
        self.sync_table(true, cx);
        cx.notify();
    }

    fn jump(&mut self, target: Target, window: &mut Window, cx: &mut Cx) {
        let page = match target {
            Target::Service(_) => Page::Services,
            Target::Task(_) => Page::Tasks,
        };
        // A jump to another item on this page also leaves its list filter.
        // Keep that view reachable via Back, like a cross-page jump.
        if self.page == page {
            self.visits.push(self.current_view(cx));
        }
        self.navigate(page, window, cx);
        self.selected = Some(target);
        self.scroll_selection();
    }

    fn key(&mut self, e: &gpui::KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let key = &e.keystroke;
        if self.busy || self.quick.is_some() {
            return;
        }
        if let Some(tour) = &self.guide {
            // Root's focus trap owns Tab. A focused control turns an
            // unmodified Enter or Space into one click on key release.
            if !e.is_held
                && self.dialog_focus.contains_focused(w, cx)
                && tour.control_key(&key.key, !self.dialog_focus.is_focused(w))
            {
                return;
            }
            if !e.is_held {
                self.guide_key(&key.key, w, cx);
            }
            w.prevent_default();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        // A held dismiss key must not leave the restored button or reopen its dialog.
        if e.is_held
            && self.dialog.is_none()
            && matches!(key.key.as_str(), "escape" | "enter" | "space")
            && (self.warnings_focus.is_focused(w)
                || self
                    .preferences
                    .notes_focus
                    .get()
                    .is_some_and(|h| h.is_focused(w)))
        {
            w.prevent_default();
            cx.stop_propagation();
            return;
        }
        if key.key == "escape" && self.hosts.drag.take().is_some() {
            cx.notify();
        } else if key.key == "escape" {
            if self.dialog.is_some() {
                self.cancel_dialog(w, cx);
            } else {
                if !self.query.is_empty() {
                    self.clear_query(w, cx);
                } else if self.page == Page::Graph && self.graph.browsing() && self.notice.is_none()
                {
                    self.toggle_paths(w, cx);
                } else if matches!(self.page, Page::Search | Page::Sources) && self.notice.is_none()
                {
                    self.visit(false, w, cx);
                } else {
                    self.checked.clear();
                    self.history_checked.clear();
                    self.notice = None;
                    self.acknowledgement = None;
                }
                self.focus.focus(w, cx);
            }
        } else if self.dialog.is_some() {
            return;
        } else if key.key == "f5" || (key.modifiers.control && key.key == "r") {
            self.refresh(cx);
        } else if key.key == "f1" {
            self.start_guide(w, cx);
        } else if key.modifiers.alt && matches!(key.key.as_str(), "left" | "right") {
            self.visit(key.key == "right", w, cx);
        } else if key.modifiers.control && key.key == "9" {
            self.open_setting(preferences::Section::About, w, cx);
        } else if key.modifiers.control && key.key == "," {
            self.navigate(Page::Settings, w, cx);
        } else if key.modifiers.control && key.key == "tab" {
            let i = NAV
                .iter()
                .position(|&p| p == self.page.tab_page())
                .unwrap_or(if key.modifiers.shift { 0 } else { 7 });
            self.navigate(
                NAV[(i + if key.modifiers.shift { 7 } else { 1 }) % 8],
                w,
                cx,
            );
        } else if key.modifiers.control && key.key == "k" {
            self.open_quick(w, cx);
        } else if key.modifiers.control && key.key == "f" {
            self.search.update(cx, |input, cx| {
                input.focus(w, cx);
                input.select_all(w, cx);
            });
        } else if key.modifiers.control && key.key == "o" {
            if !e.is_held {
                self.choose_program(w, cx);
            }
        } else if key.modifiers.control && key.key == "n" {
            self.editor(None, w, cx);
        } else if key.modifiers.control
            && let Ok(i @ 1..=8) = key.key.parse::<usize>()
        {
            self.switch_page(NAV[i - 1], w, cx);
        } else if self.page == Page::Graph && self.graph.browsing() {
            if !self.link_key(key, w, cx) {
                return;
            }
        } else if self.page == Page::Graph
            && key.modifiers.control
            && !key.modifiers.alt
            && !key.modifiers.shift
            && key.key == "/"
            && !self.search.focus_handle(cx).is_focused(w)
        {
            if !e.is_held {
                self.graph.toggle_focused();
            }
        } else if self.page == Page::Calendar {
            if !self.calendar_key(key, w, cx) {
                return;
            }
        } else if self.page == Page::Settings {
            // Holding Enter after a jump must not run the destination's action.
            if e.is_held
                && key.key == "enter"
                && (self.focus.is_focused(w) || self.preferences.jumped_control_focused(w))
            {
                w.prevent_default();
                cx.stop_propagation();
                return;
            }
            if !self.settings_key(key, w, cx) {
                return;
            }
        } else if self.page == Page::Sources {
            if !self.source_key(key, w, cx) {
                return;
            }
        } else if self.page == Page::Hosts {
            if !self.host_key(key, w, cx) {
                return;
            }
        } else if self.page == Page::Trace {
            if !self.trace_key(key, w, cx) {
                return;
            }
        } else if !self.list_key(key, w, cx) {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
        cx.notify();
    }

    fn modal_open(&self) -> bool {
        self.dialog.is_some() || self.guide.is_some() || self.quick.is_some()
    }

    fn footer(&self, cx: &Cx) -> Div {
        let c = self.c;
        let status = if self.busy {
            self.t("正在操作…", "Applying…")
        } else if self.loading {
            self.t("正在读取…", "Refreshing…")
        } else if self.auto_refresh.failed {
            self.t("刷新失败", "Refresh failed")
        } else {
            self.t("已刷新", "Updated")
        };
        let notice = self.notification(cx);
        let mut info = line().flex_1().gap_2();
        if notice.is_none() || self.busy || self.loading || self.auto_refresh.failed {
            info = info
                .child(dot(if self.loading || self.busy {
                    c.accent
                } else if self.auto_refresh.failed {
                    c.warn
                } else {
                    c.good
                }))
                .child(text(status, 12., c.muted).flex_shrink_0());
        }
        info = if let Some(notice) = notice {
            info.child(notice)
        } else {
            info.when_some(self.auto_refresh.completed, |s, at| {
                s.child(
                    text(timestamp(Some(at), "%H:%M:%S"), 12., c.muted)
                        .font_features(design::tabular())
                        .flex_shrink_0(),
                )
            })
            .child(div().w(px(1.)).h(px(13.)).mx_1().bg(c.line))
            .child(icon(I::Monitor, 14., c.subtle))
            .child(
                text(self.t("本地计算机", "Local computer"), 12., c.muted)
                    .min_w_0()
                    .truncate(),
            )
        };
        line()
            .h(px(design::FOOTER_HEIGHT))
            .flex_shrink_0()
            .px(px(design::page_spacing(self.compact, self.short).side))
            .gap_2()
            .bg(c.bg)
            .border_t_1()
            .border_color(c.line)
            .child(info)
            .when(self.trace.active(), |s| {
                s.child(self.trace_status(cx).flex_shrink_0())
            })
            .when_some(
                limitations_entry(self.data.warnings.len(), self.en(), c),
                |bar, entry| {
                    bar.child(
                        entry
                            .track_focus(&self.warnings_focus)
                            .on_click(cx.listener(|s, _, _, cx| {
                                cx.stop_propagation();
                                s.dialog = Some(Dialog::DataLimitations(
                                    s.data
                                        .warnings
                                        .iter()
                                        .map(|m| s.data_warning(m))
                                        .collect::<Vec<_>>()
                                        .join("\n\n"),
                                ));
                                cx.notify();
                            })),
                    )
                },
            )
            .child(self.version_button(cx))
    }
}

fn footer_entry(id: &'static str, c: Colors) -> gpui::Stateful<Div> {
    line()
        .id(id)
        .role(gpui::Role::Button)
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
        .hover(move |v| v.bg(c.hover))
        .active(|v| v.opacity(0.75))
}

fn limitations_entry(count: usize, en: bool, c: Colors) -> Option<gpui::Stateful<Div>> {
    let label = match (count, en) {
        (0, _) => return None,
        (_, false) => "项数据受限",
        (1, true) => "data limitation",
        (_, true) => "data limitations",
    };
    let caption: gpui::SharedString = format!("{count} {label}").into();
    Some(
        footer_entry("warnings", c)
            .aria_label(caption.clone())
            .aria_description(if en {
                "Show data sources and limitations"
            } else {
                "查看数据来源与限制"
            })
            .child(icon(I::CircleAlert, 15., c.warn))
            .child(text(caption, design::CAPTION, c.muted).min_w_0().truncate()),
    )
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let viewport = window.viewport_size();
        let layout = design::layout(viewport.width.into(), viewport.height.into(), self.en());
        self.compact = layout.compact;
        self.wide = layout.wide;
        self.short = layout.short;
        let spacing = design::page_spacing(self.compact, self.short);
        self.motion.observe(
            self.page.tab_page(),
            usize::from(self.page != self.page.tab_page()),
            window.last_input_was_keyboard() || self.page == Page::Search,
        );
        self.advance_guide(window, cx);
        let modal = self.modal_open();
        // A timeout or a fresh inventory can remove the focused footer control.
        if !modal
            && ((self.notice.is_none()
                && self.acknowledgement.is_none()
                && self.notice_focus.contains_focused(window, cx))
                || (self.data.warnings.is_empty() && self.warnings_focus.is_focused(window)))
        {
            self.focus.focus(window, cx);
        }
        self.sync_dialog_focus(modal, window, cx);
        self.sync_refresh_timer(cx);
        self.schedule_release_check(cx);
        let preview = self.guide.is_some() && !self.ui.guide_completed;
        let c = self.c;
        let content = match self.page {
            Page::Home if preview || (self.loading && self.data.collected_at == 0) => {
                self.loading_view(preview)
            }
            Page::Home => self.dashboard(window, cx),
            Page::Trace => self.trace_view(cx),
            Page::Hosts => self.hosts_view(cx),
            Page::Sources => self.source_view(cx),
            Page::Calendar => self.calendar_view(cx),
            Page::Graph => self.graph_view(window, cx),
            Page::Settings => self.settings(window, cx),
            _ => self.list_view(cx),
        };
        // Sibling views share a switch. Keep both targets stationary even
        // when the new heading is longer or the data pane is still arriving.
        let paired = matches!(
            self.page,
            Page::Services | Page::Hosts | Page::Timeline | Page::Trace
        );
        let page = stack()
            .flex_1()
            .w_full()
            .overflow_hidden()
            .gap(px(spacing.gap))
            .px(px(spacing.side))
            .pt(px(spacing.top))
            .pb(px(design::PAGE_PADDING_BOTTOM))
            .child(
                line()
                    .w_full()
                    .gap_2()
                    .flex_shrink_0()
                    .child(
                        strong(self.page.label(self.en()), design::HEADING, c.text)
                            .when(paired, |el| {
                                el.w(px(if self.en() { 154. } else { 114. }))
                                    .flex_shrink_0()
                                    .mr_1()
                            })
                            .whitespace_nowrap(),
                    )
                    .when(!paired && self.page != Page::Graph, |el| el.child(spacer()))
                    .when(!preview && self.page == Page::Settings, |el| {
                        el.child(self.preference_status())
                    })
                    .when(!preview, |el| el.children(self.toolbar(cx))),
            )
            .child(self.motion.transition(content));
        stack()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(c.bg)
            .text_color(c.text)
            .font(design::font())
            .text_size(px(design::BODY))
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key))
            .child(self.header(window, cx))
            .child(self.navigation(layout.stacked_navigation, window, cx))
            .child(page)
            .when(!preview, |el| el.child(self.footer(cx)))
            .when(preview, |el| el.child(div().h(px(design::FOOTER_HEIGHT))))
            .when(modal, |v| {
                v.child(
                    stack()
                        .absolute()
                        .inset_0()
                        .when(self.dialog.is_some(), |el| self.with_dialog(el, window, cx))
                        .when_some(self.guide.as_ref(), |el, tour| {
                            el.child(self.guide_overlay(tour, cx))
                        })
                        .children(self.quick.clone())
                        .focus_trap("modal", &self.dialog_focus),
                )
            })
            .when(self.can_lookup(), |el| el.child(self.app_drop_zone(cx)))
    }
}

#[cfg(test)]
mod header_tests {
    use super::*;

    #[test]
    fn only_a_confirmed_relaunch_skips_the_original_window() {
        assert_eq!(
            startup_request(false, || panic!("unexpected prompt")),
            ControlFlow::Continue(Elevation::Skipped)
        );
        assert!(startup_request(true, || Elevation::Launched).is_break());
        for outcome in [
            Elevation::Cancelled,
            Elevation::Denied,
            Elevation::Failed,
            Elevation::UnknownElevation,
            Elevation::AlreadyElevated,
            Elevation::Skipped,
        ] {
            assert_eq!(
                startup_request(true, || outcome),
                ControlFlow::Continue(outcome)
            );
        }
    }

    #[test]
    fn startup_fallback_explains_permissions_and_keeps_settings_details() {
        let details = "interface.toml\n\nAccess denied";
        for outcome in [Elevation::Cancelled, Elevation::Denied, Elevation::Failed] {
            for (lang, phrase) in [
                (Language::Zh, "普通权限"),
                (Language::En, "without admin rights"),
            ] {
                let notice = elevation_notice(outcome, lang, Some(details.into())).unwrap();
                assert!(notice_summary(&notice).contains(phrase));
                assert!(notice.ends_with(details));
            }
        }
        assert_eq!(
            elevation_notice(Elevation::Skipped, Language::En, Some(details.into())).as_deref(),
            Some(details)
        );
    }

    #[test]
    fn footer_only_offers_details_for_reported_limitations() {
        use gpui::{Element, accesskit::Node};

        let c = design::palette(false, Accent::Azure);
        assert!(limitations_entry(0, false, c).is_none());
        for (count, en, label) in [
            (1, false, "1 项数据受限"),
            (1, true, "1 data limitation"),
            (2, true, "2 data limitations"),
        ] {
            let entry = limitations_entry(count, en, c).unwrap();
            let mut node = Node::new(entry.a11y_role().unwrap());
            entry.write_a11y_info(&mut node);
            assert_eq!(node.role(), gpui::Role::Button);
            assert_eq!(node.label(), Some(label));
            assert!(node.description().is_some());
        }
    }

    #[test]
    fn padding_keeps_the_search_choice_until_the_next_word() {
        assert!(same_search("", " "));
        assert!(same_search("svchost.exe", "svchost.exe "));
        assert!(same_search(" 计划任务　", "计划任务"));
        assert!(!same_search("Windows ", "Windows Audio"));
        assert!(!same_search("Windows Audio", "WindowsAudio"));
    }

    #[test]
    fn startup_notices_name_the_settings_file_and_preserve_read_errors() {
        let parse = toml::from_str::<Preferences>("not_valid_toml").unwrap_err();
        let error = anyhow::Error::new(parse).context("config.toml".to_owned());
        let message = settings_load_notice("config.toml", &error, Language::Zh);
        assert_eq!(
            notice_summary(&message),
            "无法读取 config.toml，已使用默认设置"
        );
        assert!(message.ends_with(&format!("\n\n{error:#}")));
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied).into();
        for file in ["config.toml", "interface.toml", "appearance.toml"] {
            let message = settings_load_notice(file, &denied, Language::En);
            assert_eq!(
                notice_summary(&message),
                format!("Cannot read {file}. Using defaults.")
            );
            assert!(message.ends_with(&format!("\n\n{denied:#}")));
        }
    }

    #[test]
    fn invalid_refresh_interval_explains_the_manual_fallback() {
        let error = anyhow::Error::new(settings::InvalidRefreshInterval);
        for (language, expected) in [(Language::Zh, "手动刷新"), (Language::En, "manual refresh")]
        {
            let message = settings_load_notice("config.toml", &error, language);
            assert!(notice_summary(&message).contains(expected));
            assert!(message.ends_with("Invalid refresh_seconds"));
        }
    }

    #[test]
    fn static_diagnostics_are_not_refresh_validation_errors() {
        let error = anyhow::anyhow!("Invalid refresh_seconds");
        let message = settings_load_notice("config.toml", &error, Language::Zh);
        assert_eq!(
            notice_summary(&message),
            "无法读取 config.toml，已使用默认设置"
        );
    }

    #[test]
    fn search_hints_leave_room_for_the_shortcut_in_both_languages() {
        // The 302 px compact field leaves about 216 px after the search icon,
        // padding and Ctrl F. Guard the copy budget, then check actual font rendering on Windows.
        let pages = NAV.into_iter().chain([
            Page::Search,
            Page::Settings,
            Page::Trace,
            Page::Hosts,
            Page::Sources,
        ]);
        for page in pages {
            for en in [false, true] {
                for browsing in [false, true] {
                    let hint = page.search_hint(en, browsing);
                    let units: usize = hint.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum();
                    assert!(units <= 28, "compact search hint too long: {hint}");
                }
            }
        }
    }
}
