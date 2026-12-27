//! Linux desktop. The systemd manager is never queried on the UI thread.
mod cli;
#[path = "../ui/common.rs"]
mod common;
// Windows uses additional generated constants for its tour and animations.
#[allow(dead_code)]
#[path = "../ui/design.rs"]
mod design;
#[path = "../ui/feedback.rs"]
mod feedback;
mod view;

use anyhow::Result;
pub(super) use cli::run;
use cli::{Filter, Options};
use common::*;
use gpui::{
    Bounds, Context, Div, Entity, FocusHandle, Focusable, ScrollStrategy, UniformListScrollHandle,
    Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};
use gpui_kit::component::{
    self, Theme as KitTheme, ThemeMode, TitleBar,
    input::{InputEvent, InputState},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use winordo::{
    linux::{self, Action, Kind, Scope, Unit},
    settings::{Accent, Language, Preferences, Theme},
};

const LOGO: &[u8] = include_bytes!("../../assets/winordo.png");
type Cx<'a> = Context<'a, Desktop>;

fn desktop(options: Options) -> Result<()> {
    let failure = std::rc::Rc::new(std::cell::RefCell::new(None));
    let open_error = failure.clone();
    gpui_kit::application()
        .with_assets(view::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let work = cx
                .primary_display()
                .map(|screen| screen.visible_bounds().size)
                .unwrap_or(size(px(1280.), px(800.)));
            let initial = size(
                (work.width - px(48.)).min(px(1152.)),
                (work.height - px(48.)).min(px(760.)),
            );
            let window = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, initial, cx))),
                window_min_size: Some(size(
                    px(820.).min(initial.width),
                    px(530.).min(initial.height),
                )),
                app_id: Some("winordo".to_string()),
                icon: image::load_from_memory_with_format(LOGO, image::ImageFormat::Png)
                    .ok()
                    .map(|image| Arc::new(image.into_rgba8())),
                ..TitleBar::window_options()
            };
            let opened = gpui_kit::open_window(window, cx, move |w, cx| {
                w.set_window_title("WinOrdo · systemd");
                cx.new(|cx| Desktop::new(options, w, cx))
            });
            cx.spawn(async move |cx| {
                if let Err(error) = opened.await {
                    *open_error.borrow_mut() = Some(error);
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });
    failure.take().map_or(Ok(()), Err)
}

fn config_dir() -> Option<PathBuf> {
    let absolute = |key| {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    absolute("XDG_CONFIG_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".config")))
        .map(|dir| dir.join("winordo"))
}

fn system_language() -> Language {
    let chinese = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|key| std::env::var(key).ok().filter(|v| !v.is_empty()))
        .is_some_and(|v| v.starts_with("zh"));
    if chinese { Language::Zh } else { Language::En }
}

fn preferences(dir: Option<&Path>, language: Language) -> (Preferences, Option<Feedback>) {
    let defaults = Preferences {
        language,
        ..Preferences::default()
    };
    let Some(dir) = dir else {
        return (defaults, None);
    };
    // A missing file is normal on first launch. A parser diagnostic can
    // contain the original TOML line, so pass only the failure category on.
    match dir.join("config.toml").try_exists() {
        Ok(false) => return (defaults, None),
        Ok(true) => {
            if let Ok(prefs) = Preferences::load(dir) {
                return (prefs, None);
            }
        }
        Err(_) => {}
    }
    (defaults, Some(Feedback::Settings(SettingsIssue::Read)))
}

fn save_preferences(dir: Option<&Path>, prefs: &Preferences, feedback: &mut Option<Feedback>) {
    let Some(dir) = dir else {
        *feedback = Some(Feedback::Settings(SettingsIssue::NoDirectory));
        return;
    };
    if prefs.save(dir).is_err() {
        *feedback = Some(Feedback::Settings(SettingsIssue::Write));
    } else if matches!(feedback, Some(Feedback::Settings(_))) {
        *feedback = None;
    }
}

struct Change {
    scope: Scope,
    kind: Kind,
    name: String,
    action: Action,
}

enum SettingsIssue {
    Read,
    Write,
    NoDirectory,
}

enum Feedback {
    Applied(Change),
    Failed(Change, String),
    Settings(SettingsIssue),
}

#[derive(Default)]
struct Results {
    rows: Vec<usize>,
    services: usize,
    timers: usize,
    failed: usize,
}

impl Results {
    // Each count predicts the rows visible after choosing that filter. Search
    // affects every count, while kind and failure constrain one another.
    fn matching(units: &[Unit], filter: &Filter) -> Self {
        let search = Filter {
            query: filter.query.clone(),
            ..Filter::default()
        };
        let mut result = Self::default();
        for (index, unit) in units.iter().enumerate() {
            if !search.matches(unit) {
                continue;
            }
            let kind_matches = filter.kind.is_none_or(|kind| kind == unit.kind);
            let failed = unit.active == "failed";
            if kind_matches && failed {
                result.failed += 1;
            }
            if filter.failed && !failed {
                continue;
            }
            match unit.kind {
                Kind::Service => result.services += 1,
                Kind::Timer => result.timers += 1,
            }
            if kind_matches {
                result.rows.push(index);
            }
        }
        result
    }

    fn refreshed_row(&self, units: &[Unit], selected: Option<(&str, usize)>) -> Option<usize> {
        let last = self.rows.len().checked_sub(1)?;
        let Some((name, row)) = selected else {
            return Some(0);
        };
        Some(
            self.rows
                .iter()
                .position(|&i| units[i].name == name)
                .unwrap_or(row.min(last)),
        )
    }
}

fn property_reading_key(key: &gpui::Keystroke, editing: bool) -> bool {
    !editing
        && !key.modifiers.modified()
        && matches!(key.key.as_str(), "pageup" | "pagedown" | "home" | "end")
}

struct Desktop {
    dir: Option<PathBuf>,
    prefs: Preferences,
    colors: Colors,
    focus: FocusHandle,
    theme_focus: FocusHandle,
    search: Entity<InputState>,
    scope: Scope,
    filter: Filter,
    units: Vec<Unit>,
    results: Results,
    selected: Option<usize>,
    copied_unit: Option<gpui::Task<()>>,
    hot_button: Option<&'static str>,
    scroll: UniformListScrollHandle,
    detail_scroll: gpui::ScrollHandle,
    loading: bool,
    busy: bool,
    confirmation: Option<Change>,
    about_return: Option<FocusHandle>,
    confirmation_scroll: gpui::ScrollHandle,
    dialog_focus: FocusHandle,
    cancel_focus: FocusHandle,
    confirm_focus: FocusHandle,
    generation: u64,
    detail_generation: u64,
    detail: Option<Result<String, String>>,
    warning: String,
    feedback: Option<Feedback>,
    updated: Option<i64>,
}

impl Desktop {
    fn new(options: Options, window: &mut Window, cx: &mut Cx) -> Self {
        let dir = config_dir();
        let (prefs, feedback) = preferences(dir.as_deref(), system_language());
        let search = cx.new(|cx| InputState::new(window, cx));
        search.update(cx, |input, cx| input.set_value(options.query, window, cx));
        cx.subscribe(&search, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                let query = input.read(cx).value().trim().to_lowercase();
                if query != this.filter.query {
                    this.filter.query = query;
                    this.filter_rows(cx);
                }
            }
        })
        .detach();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |this, _| !this.busy).unwrap_or(true)
        });
        cx.observe_window_appearance(window, |this, window, cx| {
            if this.prefs.theme == Theme::System {
                this.theme(window, cx);
            }
        })
        .detach();
        let mut this = Self {
            dir,
            prefs,
            focus,
            theme_focus: cx.focus_handle().tab_stop(true),
            search,
            colors: design::palette(false, Accent::Azure),
            scope: options.scope,
            filter: options.filter,
            units: Vec::new(),
            results: Results::default(),
            selected: None,
            copied_unit: None,
            hot_button: None,
            scroll: UniformListScrollHandle::new(),
            detail_scroll: gpui::ScrollHandle::new(),
            loading: false,
            busy: false,
            confirmation: None,
            about_return: None,
            confirmation_scroll: gpui::ScrollHandle::new(),
            dialog_focus: cx.focus_handle(),
            cancel_focus: cx.focus_handle().tab_stop(true),
            confirm_focus: cx.focus_handle().tab_stop(true),
            generation: 0,
            detail_generation: 0,
            detail: None,
            warning: String::new(),
            feedback,
            updated: None,
        };
        this.theme(window, cx);
        this.localize(window, cx);
        this.refresh(cx);
        this
    }

    fn t(&self, zh: &'static str, en: &'static str) -> &'static str {
        if self.prefs.language == Language::Zh {
            zh
        } else {
            en
        }
    }

    fn theme(&mut self, window: &mut Window, cx: &mut Cx) {
        let mode = match self.prefs.theme {
            Theme::System => window.appearance().into(),
            Theme::Light => ThemeMode::Light,
            Theme::Dark => ThemeMode::Dark,
        };
        self.colors = design::palette(mode.is_dark(), Accent::Azure);
        KitTheme::change(mode, Some(window), cx);
        let c = self.colors;
        KitTheme::update(cx, |theme| {
            theme.font_size = px(design::BODY);
            theme.radius = px(design::RADIUS_CONTROL);
            theme.colors.input = c.line;
            theme.colors.foreground = c.text;
            theme.colors.background = c.surface;
            theme.colors.primary = c.primary;
            theme.colors.muted_foreground = c.muted;
        });
        cx.notify();
    }

    fn localize(&self, window: &mut Window, cx: &mut Cx) {
        component::set_locale(self.t("zh-CN", "en"));
        let hint = self.t("搜索名称或描述", "Search units");
        self.search
            .update(cx, |input, cx| input.set_placeholder(hint, window, cx));
    }

    fn save(&mut self) {
        save_preferences(self.dir.as_deref(), &self.prefs, &mut self.feedback);
    }

    fn filter_rows(&mut self, cx: &mut Cx) {
        self.results = Results::matching(&self.units, &self.filter);
        self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
        self.select(self.results.rows.first().copied(), cx);
        cx.notify();
    }

    fn reset_filters(&mut self, window: &mut Window, cx: &mut Cx) {
        self.search
            .update(cx, |input, cx| input.set_value("", window, cx));
        self.filter = Filter::default();
        self.focus.focus(window, cx);
        self.filter_rows(cx);
    }

    fn selected_unit(&self) -> Option<&Unit> {
        self.selected.and_then(|idx| self.units.get(idx))
    }

    fn copy_unit(&mut self, cx: &mut Cx) {
        let Some(unit) = self.selected_unit() else {
            return;
        };
        if self.confirmation.is_some() {
            return;
        }
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(unit.name.clone()));
        // Replacing the task restarts the checkmark without touching operation feedback.
        let wait = cx.background_executor().timer(Duration::from_millis(1600));
        self.copied_unit = Some(cx.spawn(async move |weak, cx| {
            wait.await;
            let _ = weak.update(cx, |this, cx| {
                this.copied_unit = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn select(&mut self, next: Option<usize>, cx: &mut Cx) {
        if self.selected == next {
            return;
        }
        self.selected = next;
        self.copied_unit = None;
        self.detail_generation += 1;
        self.detail_scroll.set_offset(Default::default());
        self.detail = None;
        cx.notify();
        let Some(unit) = self.selected_unit() else {
            return;
        };
        let name = unit.name.clone();
        let generation = self.detail_generation;
        let scope = self.scope;
        let executor = cx.background_executor().clone();
        cx.spawn(async move |weak, cx| {
            // A rapid series of key presses should trigger only the final query.
            executor.timer(Duration::from_millis(160)).await;
            if weak.update(cx, |s, _| s.detail_generation).ok() != Some(generation) {
                return;
            }
            let result = cx
                .background_spawn(async move { linux::details(scope, &name) })
                .await;
            let _ = weak.update(cx, |this, cx| {
                if this.detail_generation == generation {
                    this.detail = Some(result.map_err(|e| format!("{e:#}")));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn scope(&mut self, scope: Scope, cx: &mut Cx) {
        if self.busy || self.confirmation.is_some() || self.scope == scope {
            return;
        }
        self.scope = scope;
        self.units.clear();
        self.results = Results::default();
        self.warning.clear();
        self.feedback = None;
        self.updated = None;
        self.select(None, cx);
        self.refresh(cx);
    }

    fn refresh(&mut self, cx: &mut Cx) {
        if self.busy || self.confirmation.is_some() {
            return;
        }
        self.loading = true;
        self.generation += 1;
        let generation = self.generation;
        let scope = self.scope;
        let task = cx.background_spawn(async move { linux::inventory(scope) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |this, cx| {
                if this.generation != generation {
                    return;
                }
                this.loading = false;
                let units = match result {
                    Ok(data) => {
                        this.warning = data.warnings.join("\n");
                        this.updated = Some(chrono::Local::now().timestamp());
                        data.units
                    }
                    Err(error) => {
                        this.warning = format!("{error:#}");
                        this.updated = None;
                        Vec::new()
                    }
                };
                let results = Results::matching(&units, &this.filter);
                let selected = this.selected.and_then(|index| {
                    let row = this.results.rows.iter().position(|&i| i == index)?;
                    Some((this.units.get(index)?.name.as_str(), row))
                });
                let row = results.refreshed_row(&units, selected);
                this.select(None, cx);
                this.units = units;
                this.results = results;
                if let Some(row) = row {
                    this.select(Some(this.results.rows[row]), cx);
                    this.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn open_about(&mut self, window: &mut Window, cx: &mut Cx) {
        if self.confirmation.is_some() || self.about_return.is_some() {
            return;
        }
        self.about_return = Some(window.focused(cx).unwrap_or_else(|| self.focus.clone()));
        self.cancel_focus.focus(window, cx);
        cx.notify();
    }

    fn close_about(&mut self, window: &mut Window, cx: &mut Cx) {
        let Some(previous) = self.about_return.take() else {
            return;
        };
        // An in-flight refresh can remove the original selection or action.
        if previous.is_rendered(window) && self.focus.contains(&previous, window) {
            previous.focus(window, cx);
        } else {
            self.focus.focus(window, cx);
        }
        cx.notify();
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Cx) {
        self.confirmation = None;
        self.focus.focus(window, cx);
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Cx) {
        let Some(change) = self.confirmation.take() else {
            return;
        };
        self.focus.focus(window, cx);
        if self.busy
            || self.loading
            || self.scope != change.scope
            || self.selected_unit().is_none_or(|u| u.name != change.name)
        {
            return;
        }
        self.busy = true;
        self.feedback = None;
        let task = cx.background_spawn(async move {
            match linux::apply(change.scope, &change.name, change.action) {
                Ok(()) => Feedback::Applied(change),
                Err(error) => Feedback::Failed(change, format!("{error:#}")),
            }
        });
        cx.spawn(async move |weak, cx| {
            let feedback = task.await;
            let _ = weak.update(cx, |this, cx| {
                this.busy = false;
                this.feedback = Some(feedback);
                this.refresh(cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn key(&mut self, e: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Cx) {
        let key = &e.keystroke;
        if self.confirmation.is_some() {
            match key.key.as_str() {
                // The native focus trap handles Tab and Shift+Tab before key events.
                "enter" | "space" if !e.is_held && self.confirm_focus.is_focused(window) => {
                    self.confirm(window, cx)
                }
                "enter" | "space" if !e.is_held => self.cancel(window, cx),
                "escape" => self.cancel(window, cx),
                _ => {
                    scroll_dialog_body(&self.confirmation_scroll, &key.key);
                }
            }
            window.prevent_default();
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if self.about_return.is_some() {
            if !e.is_held && matches!(key.key.as_str(), "escape" | "enter" | "space") {
                self.close_about(window, cx);
            }
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        match key.key.as_str() {
            "," | "comma" if key.modifiers == gpui::Modifiers::control() => {
                if !e.is_held {
                    self.theme_focus.focus(window, cx);
                }
            }
            "9" if key.modifiers == gpui::Modifiers::control() && !e.is_held => {
                self.open_about(window, cx);
            }
            "c" if key.modifiers == gpui::Modifiers::control()
                && !e.is_held
                && !self.search.focus_handle(cx).is_focused(window) =>
            {
                self.copy_unit(cx);
            }
            "f" if key.modifiers.control => self.search.update(cx, |input, cx| {
                input.focus(window, cx);
                input.select_all(window, cx);
            }),
            "q" if key.modifiers.control && !self.busy => window.remove_window(),
            "f5" if !self.loading && !self.busy => {
                self.feedback = None;
                self.refresh(cx);
            }
            "escape" => {
                self.search
                    .update(cx, |input, cx| input.set_value("", window, cx));
                // A programmatic clear does not emit InputEvent::Change.
                if !self.filter.query.is_empty() {
                    self.filter.query.clear();
                    self.filter_rows(cx);
                }
                self.focus.focus(window, cx);
            }
            "up" | "down" if !self.results.rows.is_empty() => {
                let current = self
                    .selected
                    .and_then(|idx| self.results.rows.iter().position(|&v| v == idx))
                    .unwrap_or(0);
                let row = if key.key == "up" {
                    current.saturating_sub(1)
                } else {
                    (current + 1).min(self.results.rows.len() - 1)
                };
                self.select(Some(self.results.rows[row]), cx);
                self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
            }
            _ if property_reading_key(key, self.search.focus_handle(cx).is_focused(window)) => {
                scroll_dialog_body(&self.detail_scroll, &key.key);
                cx.notify();
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn property_paging_preserves_search_editing_and_unit_navigation() {
        for name in ["pageup", "pagedown", "home", "end"] {
            let mut key = gpui::Keystroke::parse(name).unwrap();
            assert!(property_reading_key(&key, false));
            assert!(!property_reading_key(&key, true));
            key.modifiers.shift = true;
            assert!(!property_reading_key(&key, false));
        }
        for name in ["up", "down", "tab", "enter"] {
            assert!(!property_reading_key(
                &gpui::Keystroke::parse(name).unwrap(),
                false
            ));
        }
    }

    #[test]
    fn settings_fallback_warns_only_on_errors_and_save_preserves_action_feedback() {
        use std::fs;
        let dir = std::env::temp_dir().join(format!(
            "winordo-linux-prefs-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("config.toml");
        let (defaults, feedback) = preferences(Some(&dir), Language::En);
        assert_eq!(defaults.language, Language::En);
        assert!(feedback.is_none());

        fs::write(&path, "private_option = 'test-only-value'").unwrap();
        let (prefs, mut feedback) = preferences(Some(&dir), Language::En);
        assert_eq!(prefs, defaults);
        assert!(matches!(
            feedback,
            Some(Feedback::Settings(SettingsIssue::Read))
        ));
        fs::remove_file(&path).unwrap();
        save_preferences(Some(&dir), &prefs, &mut feedback);
        assert!(feedback.is_none());
        let (saved, notice) = preferences(Some(&dir), Language::Zh);
        assert_eq!(saved, prefs);
        assert!(notice.is_none());

        save_preferences(None, &prefs, &mut feedback);
        assert!(matches!(
            feedback,
            Some(Feedback::Settings(SettingsIssue::NoDirectory))
        ));
        save_preferences(Some(&path), &prefs, &mut feedback);
        assert!(matches!(
            feedback,
            Some(Feedback::Settings(SettingsIssue::Write))
        ));
        save_preferences(Some(&dir), &prefs, &mut feedback);
        assert!(feedback.is_none());
        feedback = Some(Feedback::Applied(Change {
            scope: Scope::User,
            kind: Kind::Service,
            name: "example.service".into(),
            action: Action::Start,
        }));
        save_preferences(Some(&dir), &prefs, &mut feedback);
        assert!(matches!(feedback, Some(Feedback::Applied(_))));
        fs::remove_dir_all(dir).unwrap();
    }

    fn example(name: &str, kind: Kind, active: &str) -> Unit {
        Unit {
            name: name.to_owned(),
            description: "Daily backup".into(),
            kind,
            active: active.into(),
            sub: "waiting".into(),
            load: "loaded".into(),
            enabled: "enabled".into(),
            next: None,
            last: None,
            triggers: Vec::new(),
        }
    }

    #[test]
    fn refresh_keeps_the_unit_or_the_nearest_filtered_row() {
        let units = [
            example("a.service", Kind::Service, "failed"),
            example("b.service", Kind::Service, "active"),
            example("c.service", Kind::Service, "failed"),
            example("d.service", Kind::Service, "failed"),
        ];
        let filter = Filter {
            failed: true,
            ..Filter::default()
        };
        let results = Results::matching(&units, &filter);
        let refresh = |name, row| results.refreshed_row(&units, Some((name, row)));
        assert_eq!(refresh("c.service", 2), Some(1));
        assert_eq!(refresh("b.service", 1), Some(1));
        assert_eq!(refresh("gone.service", 3), Some(2));
        assert_eq!(results.refreshed_row(&units, None), Some(0));
        let empty = Results::default();
        assert_eq!(empty.refreshed_row(&[], Some(("a.service", 0))), None);
    }

    #[test]
    fn inspector_only_hides_values_already_in_the_summary() {
        let mut unit = example("backup.timer", Kind::Timer, "active");
        unit.triggers.push("backup.service".into());
        unit.next = Some(1_798_365_600);
        assert!(view::repeated_field(&unit, "Id", "backup.timer"));
        assert!(view::repeated_field(&unit, "Triggers", "backup.service"));
        assert!(view::repeated_field(
            &unit,
            "NextElapseUSecRealtime",
            "Sun 2026-12-27 10:00:00 UTC"
        ));
        assert!(!view::repeated_field(&unit, "Id", "real.timer"));
        assert!(!view::repeated_field(&unit, "ActiveState", "failed"));
        assert!(!view::repeated_field(&unit, "Requires", "backup.service"));
        assert!(!view::repeated_field(
            &unit,
            "NextElapseUSecRealtime",
            "Sun 2026-12-27 10:05:00 UTC"
        ));
    }

    #[test]
    fn filter_counts_predict_the_next_selection_with_a_search() {
        let units = [
            example("alpha.service", Kind::Service, "active"),
            example("alpha.timer", Kind::Timer, "failed"),
            example("beta.service", Kind::Service, "failed"),
        ];
        for kind in [None, Some(Kind::Service), Some(Kind::Timer)] {
            for failed in [false, true] {
                for query in ["", "alpha", "backup", "missing"] {
                    let filter = Filter {
                        kind,
                        failed,
                        query: query.into(),
                    };
                    let result = Results::matching(&units, &filter);
                    let matching = |kind, failed| {
                        let f = Filter {
                            kind,
                            failed,
                            query: query.into(),
                        };
                        units
                            .iter()
                            .enumerate()
                            .filter_map(|(i, unit)| f.matches(unit).then_some(i))
                            .collect::<Vec<_>>()
                    };
                    assert_eq!(result.rows, matching(kind, failed));
                    assert_eq!(result.services, matching(Some(Kind::Service), failed).len());
                    assert_eq!(result.timers, matching(Some(Kind::Timer), failed).len());
                    assert_eq!(result.failed, matching(kind, true).len());
                }
            }
        }
    }
}
