use winordo::{
    interaction::{Guide, QuickSearch, Visits, inventory_highlights, move_selection},
    settings::{Accent, Appearance, Interface, Language, Preferences},
};

#[test]
fn inventory_matches_merge_overlaps_without_splitting_graphemes() {
    let matched = |text: &str, query: &str| {
        inventory_highlights(text, query)
            .into_iter()
            .map(|range| text[range].to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(matched("WinOrdo WIN", "win ord win"), ["WinOrd", "WIN"]);
    assert_eq!(matched("网络连接服务", "网络 络连接"), ["网络连接"]);
    assert_eq!(
        matched("İ / 服务 E\u{301} 👩‍💻", "i 服务 e 💻"),
        ["İ", "服务", "E\u{301}", "👩‍💻"]
    );
    assert!(matched("Service", "  ").is_empty());
    assert!(matched("Service", "other").is_empty());
}

#[test]
fn appearance_changes_leave_earlier_preference_files_intact() {
    let dir = std::env::temp_dir().join(format!(
        "winordo-appearance-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    assert_eq!(Appearance::load(&dir).unwrap(), Appearance::default());
    let ui = Interface {
        guide_completed: true,
        dense_rows: true,
        ..Default::default()
    };
    ui.save(&dir).unwrap();
    let settings = Appearance {
        accent: Accent::Lagoon,
        large_rows: true,
    };
    settings.save(&dir).unwrap();
    assert_eq!(Appearance::load(&dir).unwrap(), settings);
    assert_eq!(Interface::load(&dir).unwrap(), ui);
    std::fs::write(dir.join("appearance.toml"), "accent = 'invalid'").unwrap();
    assert!(Appearance::load(&dir).is_err());
    assert_eq!(Interface::load(&dir).unwrap(), ui);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn visits_restore_previous_views_and_discard_abandoned_forward_branch() {
    let mut trail = Visits::default();
    assert_eq!(trail.go(0, false), None);
    trail.push(1);
    trail.push(2);
    assert_eq!(trail.go(3, false), Some(2));
    assert_eq!(trail.go(2, false), Some(1));
    assert_eq!(trail.go(1, true), Some(2));
    trail.push(2);
    assert!(!trail.available(true));
    assert_eq!(trail.go(4, false), Some(2));
}

#[test]
fn keyboard_selection_stays_inside_the_visible_results() {
    assert_eq!(move_selection(0, 0, 1), 0);
    assert_eq!(move_selection(0, 4, -1), 0);
    assert_eq!(move_selection(7, 2, 1), 1);
    assert_eq!(move_selection(2, 4, 1), 3);
}

#[test]
fn quick_jump_prefers_exact_names_and_handles_unicode_and_empty_queries() {
    let mut search = QuickSearch::default();
    let entries = [
        ("Print Spooler", "Spooler"),
        ("执行日历", "Calendar"),
        ("计划任务", "Scheduled tasks"),
        ("Spooler service", "Spooler2"),
    ];
    assert_eq!(search.rank(entries, "sPoOleR", 1), [0]);
    assert_eq!(search.rank(entries, "clnr", 3), [1]);
    assert_eq!(search.rank(entries, "计任", 3), [2]);
    assert_eq!(search.rank(entries, "", 2), [0, 1]);
    assert!(search.rank(entries, "unmatched value", 12).is_empty());
    assert!(search.rank(entries, "a", 0).is_empty());
    assert!(search.rank(entries, &"x".repeat(5000), 5).is_empty());
}

#[test]
fn quick_jump_matches_unicode_paths_and_highlights_the_original_separators() {
    let mut search = QuickSearch::default();
    let path = r"\工具\Beta组\同步Sync";
    let entries = [
        ("同步Sync", r"\工具\Beta组\同步Sync备份"),
        ("同步Sync", path),
        ("同步Sync", r"\工具\其他组\同步Sync"),
        ("清理", r"\清理"),
    ];
    assert_eq!(search.rank(entries, path, 4), [1, 0]);
    let marks = search.highlights(path);
    assert_eq!(marks.len(), 1);
    assert_eq!(&path[marks[0].clone()], path);
    assert_eq!(search.rank(entries, r"\清理", 4), [3]);
    let root = entries[3].1;
    let marks = search.highlights(root);
    assert_eq!(marks.len(), 1);
    assert_eq!(&root[marks[0].clone()], root);
    let query = r"Beta组\同步";
    assert_eq!(search.rank([entries[1], entries[2]], query, 2), [0]);
    let ranges = search.highlights(path);
    assert_eq!(ranges.len(), 1);
    assert_eq!(&path[ranges[0].clone()], query);
}

#[test]
fn quick_jump_keeps_literal_spaces_and_independent_words_in_unicode_path_queries() {
    let mut search = QuickSearch::default();
    let entries = [("A", r"\测试组\Daily Sync"), ("B", r"\测试组\DailySync")];
    assert_eq!(search.rank(entries, r"Daily\ Sync  测试组\", 2), [0]);
    assert_eq!(search.rank(entries, r"\测试组\Daily Sync", 2)[0], 0);
}

#[test]
fn tour_can_go_back_and_finishes_only_after_the_safety_step() {
    let first = Guide::default();
    assert_eq!(first.previous(), first);
    let last = first.next().unwrap().next().unwrap();
    assert_eq!(last, Guide::Safety);
    assert_eq!(last.previous().previous(), first);
    assert!(last.next().is_none());
}

#[test]
fn completing_the_first_run_preserves_existing_portable_preferences() {
    let dir = std::env::temp_dir().join(format!(
        "winordo-first-run-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    std::fs::create_dir(&dir).unwrap();
    let prefs = Preferences {
        language: Language::En,
        ..Preferences::default()
    };
    prefs.save(&dir).unwrap();
    let mut ui = Interface::load(&dir).unwrap();
    assert!(!ui.guide_completed);
    ui.guide_completed = true;
    assert_eq!(ui.reduced_motion, None);
    ui.reduced_motion = Some(false);
    ui.save(&dir).unwrap();
    assert_eq!(Interface::load(&dir).unwrap().reduced_motion, Some(false));
    ui.reduced_motion = Some(true);
    ui.dense_rows = true;
    ui.save(&dir).unwrap();
    assert_eq!(Interface::load(&dir).unwrap(), ui);
    assert_eq!(Preferences::load(&dir).unwrap(), prefs);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn highlight_ranges_respect_grapheme_clusters_and_reset_with_the_query() {
    let mut search = QuickSearch::default();
    let value = "💻计划任务 e\u{301}vent";
    let entries = [(value, "Scheduled tasks")];
    assert_eq!(search.rank(entries, "计划 e", 5), [0]);
    let marks: Vec<_> = search
        .highlights(value)
        .into_iter()
        .map(|r| &value[r])
        .collect();
    assert_eq!(marks, ["计划", "e\u{301}"]);
    assert!(search.highlights("Scheduled tasks").is_empty());
    search.rank(entries, "", 5);
    assert!(search.highlights(value).is_empty());
}

#[test]
fn symptom_queries_match_read_only_views_and_leave_paths_alone() {
    use winordo::interaction::Symptom;
    for (query, page) in [
        ("刚才有个黑框一闪而过", Symptom::Popup),
        ("电脑突然卡了一下", Symptom::Slowdown),
        ("HIGH CPU", Symptom::Slowdown),
        ("这个服务能不能停", Symptom::Impact),
        ("软件关了又开", Symptom::Relaunch),
        ("怎么还在反复启动", Symptom::Relaunch),
        ("App keeps restarting", Symptom::Relaunch),
        ("开机自动运行", Symptom::Startup),
        ("上次任务执行失败", Symptom::Failure),
    ] {
        assert_eq!(Symptom::recognize(query), Some(page));
    }
    for name in [
        r"C:\popup.exe",
        r"\开机\任务",
        "Spooler",
        "Windows",
        "cpusvc",
        "",
    ] {
        assert_eq!(Symptom::recognize(name), None);
    }
}
