//! Exercise the complete confirmation, durability and restoration path with a
//! private database and a memory-only backend. No live system writes.
use anyhow::{Result, bail};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
use winordo::{
    changes::{Action, Backend, Bundle, ChangeBatch, Config, Permit, Plan, Snapshot},
    model::*,
    settings::{Appearance, Interface, Language, Preferences, REFRESH_INTERVALS, Theme},
    store::Store,
    task_xml::{self, Template},
    updates::Updates,
};

fn service() -> Inventory {
    Inventory {
        services: vec![Service {
            name: "Clock".into(),
            startup: Some(Startup::Manual),
            state: State::Running,
            can_stop: true,
            can_pause: true,
            command: r"C:\Apps\clock.exe".into(),
            account: "LocalService".into(),
            ..Default::default()
        }],
        ..Default::default()
    }
}
fn target() -> Target {
    Target::Service("Clock".into())
}
fn task_path() -> Target {
    Target::Task(r"\Utilities\Clock".into())
}
fn xml() -> String {
    task_xml::definition(
        Template::Daily,
        r"C:\Apps\clock.exe",
        "--report",
        "2030-01-01 12:30",
    )
    .unwrap()
}
fn task(xml: String) -> Inventory {
    let enabled = task_xml::enabled(&xml).unwrap();
    Inventory {
        tasks: vec![Task {
            path: task_path().name().into(),
            enabled: Some(enabled),
            state: if enabled {
                State::Ready
            } else {
                State::Disabled
            },
            xml: Some(xml),
            ..Default::default()
        }],
        ..Default::default()
    }
}
fn disabled(xml: &str) -> String {
    xml.replace(
        "<Enabled>true</Enabled></Settings>",
        "<Enabled>false</Enabled></Settings>",
    )
}

struct Temporary(PathBuf);
impl Temporary {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "winordo-test-{}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let dir = std::env::temp_dir().join(name);
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Memory {
    current: Config,
    state: State,
    attempted: usize,
    read_count: usize,
    fail: bool,
    after: Option<Config>,
    watch: Option<PathBuf>,
}
impl Memory {
    fn new(p: &Plan) -> Self {
        Self {
            current: p.before().config.clone(),
            state: p.state(),
            attempted: 0,
            read_count: 0,
            fail: false,
            after: None,
            watch: None,
        }
    }
}
impl Backend for Memory {
    fn read(&mut self, _: &Target) -> Result<(Config, State)> {
        self.read_count += 1;
        Ok((self.current.clone(), self.state))
    }
    fn apply(&mut self, permit: Permit<'_>) -> Result<()> {
        self.attempted += 1;
        let p = permit.plan();
        if let Some(dir) = &self.watch {
            let first = Store::open(dir)?.recent(1)?.pop().unwrap();
            assert_eq!(first.status, "pending");
            assert_eq!(&first.before, p.before());
            assert!(first.after.is_none());
        }
        if self.fail {
            bail!("Access denied by test backend");
        }
        if let Some(cfg) = self.after.take() {
            self.current = cfg;
            return Ok(());
        }
        match (p.action(), &mut self.current) {
            (Action::Startup(want), Config::Service { startup, .. }) => *startup = *want,
            (Action::WriteTask(xml), _) => {
                self.current = Config::Task {
                    enabled: task_xml::enabled(xml)?,
                    xml: xml.clone(),
                }
            }
            (Action::DeleteTask, _) => self.current = Config::Absent,
            (Action::Enable(false), Config::Task { enabled, xml }) => {
                *enabled = false;
                *xml = disabled(xml);
            }
            _ => {}
        }
        Ok(())
    }
}

#[test]
fn review_alone_never_writes_and_confirmation_commits_backup_before_apply() {
    let dir = Temporary::new();
    let mut db = Store::open(&dir.0).unwrap();
    let p = Plan::prepare(&service(), &target(), Action::Startup(Startup::Delayed)).unwrap();
    let mut platform = Memory::new(&p);
    platform.watch = Some(dir.0.clone());
    let before = p.before().clone();
    assert!(db.recent(10).unwrap().is_empty());
    let confirmed = p.confirm();
    assert_eq!(platform.attempted, 0);
    confirmed.execute(&mut platform, &mut db).unwrap();
    assert_eq!((platform.attempted, platform.read_count), (1, 2));
    drop(db);
    let rows = Store::open(&dir.0).unwrap().recent(10).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, "applied");
    assert_eq!(rows[0].before, before);
    assert_eq!(rows[0].after, Some(platform.current));
}

#[test]
fn sqlite_backup_failure_blocks_the_backend_entirely() {
    let dir = Temporary::new();
    let mut db = Store::open(&dir.0).unwrap();
    rusqlite::Connection::open(dir.0.join("history.sqlite3")).unwrap().execute_batch(
        "CREATE TRIGGER reject_backup BEFORE INSERT ON history BEGIN SELECT RAISE(ABORT, 'simulated disk error'); END;"
    ).unwrap();
    let p = Plan::prepare(&service(), &target(), Action::Stop).unwrap();
    let mut platform = Memory::new(&p);
    assert!(p.confirm().execute(&mut platform, &mut db).is_err());
    assert_eq!((platform.read_count, platform.attempted), (0, 0));
}

#[test]
fn blocks_a_stale_account_or_changed_running_state() {
    let mut db = Store::memory().unwrap();
    for changed_state in [true, false] {
        let p = Plan::prepare(&service(), &target(), Action::Restart).unwrap();
        let mut platform = Memory::new(&p);
        if changed_state {
            platform.state = State::Stopped;
        } else if let Config::Service { account, .. } = &mut platform.current {
            account.push('X');
        }
        assert!(p.confirm().execute(&mut platform, &mut db).is_err());
        assert_eq!(platform.attempted, 0);
    }
    let rows = db.recent(10).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|r| r.status == "failed" && r.after.is_none() && !r.message.is_empty())
    );
}

#[test]
fn records_denials_without_claiming_an_operation_succeeded() {
    let mut db = Store::memory().unwrap();
    let p = Plan::prepare(&service(), &target(), Action::Stop).unwrap();
    let mut platform = Memory::new(&p);
    platform.fail = true;
    assert!(p.confirm().execute(&mut platform, &mut db).is_err());
    let row = db.recent(1).unwrap().pop().unwrap();
    assert_eq!(row.status, "failed");
    assert!(row.message.contains("Access denied"));
    assert_eq!(platform.attempted, 1);
}

#[test]
fn refuses_to_start_disabled_services_or_send_unsupported_controls() {
    let mut data = service();
    let alt = Target::Service("clock".into());
    assert!(Plan::prepare(&data, &alt, Action::Pause).is_ok());
    data.services[0].can_pause = false;
    data.services[0].can_stop = false;
    for op in [
        Action::Pause,
        Action::Stop,
        Action::Restart,
        Action::RunTask,
        Action::DeleteTask,
    ] {
        assert!(Plan::prepare(&data, &alt, op).is_err());
    }
    let s = &mut data.services[0];
    s.can_stop = true;
    s.startup = Some(Startup::Disabled);
    assert!(Plan::prepare(&data, &alt, Action::Restart).is_err());
    data.services[0].state = State::Stopped;
    assert!(Plan::prepare(&data, &alt, Action::Start).is_err());
}

#[test]
fn restores_only_startup_type_for_the_same_service() {
    let mut data = service();
    let saved = Snapshot::service(&data.services[0]).unwrap();
    assert!(Plan::restore(&data, &saved).is_err());
    data.services[0].startup = Some(Startup::Automatic);
    let p = Plan::restore(&data, &saved).unwrap();
    assert!(p.restoring());
    assert_eq!(p.action(), &Action::Startup(Startup::Manual));
    let mut db = Store::memory().unwrap();
    let mut platform = Memory::new(&p);
    p.confirm().execute(&mut platform, &mut db).unwrap();
    assert_eq!(platform.current, saved.config);
    assert!(db.recent(1).unwrap()[0].restoring);
    data.services[0].command.push_str(" --changed");
    assert!(Plan::restore(&data, &saved).is_err());
}

#[test]
fn undoing_creation_requires_a_matching_successful_registration() {
    let mut db = Store::memory().unwrap();
    let p = Plan::prepare(
        &Inventory::default(),
        &task_path(),
        Action::WriteTask(xml()),
    )
    .unwrap();
    let mut platform = Memory::new(&p);
    p.confirm().execute(&mut platform, &mut db).unwrap();
    let mut created = db.recent(1).unwrap().pop().unwrap();
    let current = task(xml());
    assert!(Plan::restore(&current, &created.before).is_err());
    let undo = Plan::restore_record(&current, &created).unwrap();
    assert_eq!(undo.action(), &Action::DeleteTask);
    let changed = task(xml().replace("report", "summary"));
    assert!(Plan::restore_record(&changed, &created).is_err());
    created.status = "saved".into();
    assert!(Plan::restore_record(&current, &created).is_err());
    let mut platform = Memory::new(&undo);
    undo.confirm().execute(&mut platform, &mut db).unwrap();
    assert_eq!(platform.current, Config::Absent);
    let deleted = db.recent(1).unwrap().pop().unwrap();
    assert_eq!(
        Plan::restore_record(&Inventory::default(), &deleted)
            .unwrap()
            .action(),
        &Action::WriteTask(xml())
    );
}

#[test]
fn restores_a_toggle_without_reregistering_its_task() {
    let enabled = task(xml());
    let current = task(disabled(&xml()));
    let old = Snapshot::task(&enabled.tasks[0]).unwrap();
    let p = Plan::restore(&current, &old).unwrap();
    assert_eq!(p.action(), &Action::Enable(true));
    let changed = task(disabled(&xml()).replace("report", "summary"));
    assert!(matches!(
        Plan::restore(&changed, &old).unwrap().action(),
        Action::WriteTask(_)
    ));
    let p = Plan::prepare(&enabled, &task_path(), Action::Enable(false)).unwrap();
    let mut db = Store::memory().unwrap();
    let mut platform = Memory::new(&p);
    p.confirm().execute(&mut platform, &mut db).unwrap();
    assert_eq!(
        platform.current,
        Snapshot::task(&current.tasks[0]).unwrap().config
    );
}

#[test]
fn task_registration_requires_matching_readback_and_preserves_discrepancy() {
    let mut db = Store::memory().unwrap();
    let p = Plan::prepare(
        &Inventory::default(),
        &task_path(),
        Action::WriteTask(xml()),
    )
    .unwrap();
    let mut platform = Memory::new(&p);
    platform.after = Some(Config::Task {
        xml: xml().replace("report", "summary"),
        enabled: true,
    });
    assert!(p.confirm().execute(&mut platform, &mut db).is_err());
    let record = db.recent(1).unwrap().pop().unwrap();
    assert_eq!(record.status, "failed");
    assert_eq!(record.after, Some(platform.current));
}

#[test]
fn refuses_queued_running_or_unreadable_tasks_before_replacement() {
    let mut current = task(xml());
    for state in [State::Queued, State::Running, State::Unknown] {
        current.tasks[0].state = state;
        for action in [
            Action::DeleteTask,
            Action::RunTask,
            Action::WriteTask(xml().replace("report", "summary")),
        ] {
            assert!(Plan::prepare(&current, &task_path(), action).is_err());
        }
    }
    current.tasks[0].xml = None;
    assert!(Plan::prepare(&current, &task_path(), Action::Enable(false)).is_err());
}

#[test]
fn invalid_snapshots_roll_back_the_whole_import() {
    let mut db = Store::memory().unwrap();
    let first = Snapshot::service(&service().services[0]).unwrap();
    let bad = Snapshot {
        target: task_path(),
        config: Config::Task {
            xml: xml(),
            enabled: false,
        },
    };
    assert!(db.save(&[first.clone(), bad], true).is_err());
    assert!(db.recent(10).unwrap().is_empty());
    let valid = Snapshot::task(&task(xml()).tasks[0]).unwrap();
    let bundle = Bundle {
        version: 1,
        entries: vec![first.clone(), valid],
    };
    let bytes = serde_json::to_vec_pretty(&bundle).unwrap();
    let parsed = Bundle::parse(&bytes).unwrap();
    db.save(&parsed.entries, true).unwrap();
    assert_eq!(db.recent(10).unwrap().len(), 2);
    let mut repeated = first.clone();
    repeated.target = Target::Service("CLOCK".into());
    let dup = Bundle {
        version: 1,
        entries: vec![first, repeated],
    };
    assert!(Bundle::parse(&serde_json::to_vec(&dup).unwrap()).is_err());
    assert!(Bundle::parse(br#"{"version":2,"entries":[]}"#).is_err());
}

#[test]
fn portable_preferences_round_trip_and_reject_invalid_refresh_intervals() {
    let dir = Temporary::new();
    assert_eq!(Preferences::load(&dir.0).unwrap(), Preferences::default());
    assert_eq!(REFRESH_INTERVALS, [0, 15, 30, 60, 120]);
    for refresh_seconds in REFRESH_INTERVALS {
        let prefs = Preferences {
            language: Language::En,
            theme: Theme::Dark,
            refresh_seconds,
        };
        prefs.save(&dir.0).unwrap();
        assert_eq!(Preferences::load(&dir.0).unwrap(), prefs);
        let invalid = Preferences {
            refresh_seconds: 1,
            ..prefs.clone()
        };
        assert!(invalid.save(&dir.0).is_err());
        assert_eq!(Preferences::load(&dir.0).unwrap(), prefs);
    }
    Preferences::default().save(&dir.0).unwrap();
    assert_eq!(Preferences::load(&dir.0).unwrap(), Preferences::default());
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 1);
    fs::write(dir.0.join("config.toml"), "refresh_seconds = 1").unwrap();
    assert!(Preferences::load(&dir.0).is_err());
}

#[test]
fn saving_preferences_leaves_existing_temporary_files_untouched() {
    let dir = Temporary::new();
    let stem = format!(".config.toml-{}", std::process::id());
    let old = dir.0.join(format!("{stem}.tmp"));
    let numbered = dir.0.join(format!("{stem}.1.tmp"));
    fs::write(&old, b"first").unwrap();
    fs::write(&numbered, b"second").unwrap();
    let prefs = Preferences::default();
    prefs.save(&dir.0).unwrap();
    assert_eq!(Preferences::load(&dir.0).unwrap(), prefs);
    assert_eq!(fs::read(&old).unwrap(), b"first");
    assert_eq!(fs::read(&numbered).unwrap(), b"second");
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 3);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = dir.0.join("config.toml").metadata().unwrap().permissions();
        assert_eq!(permissions.mode() & 0o077, 0);
    }
}

#[cfg(windows)]
#[test]
fn read_only_preferences_keep_the_original_without_new_temporary_files() {
    let dir = Temporary::new();
    let path = dir.0.join("config.toml");
    let old = dir
        .0
        .join(format!(".config.toml-{}.tmp", std::process::id()));
    fs::write(&old, b"existing").unwrap();
    let original = b"theme = 'dark'";
    fs::write(&path, original).unwrap();
    let permissions = path.metadata().unwrap().permissions();
    let mut protected = permissions.clone();
    protected.set_readonly(true);
    fs::set_permissions(&path, protected).unwrap();
    let result = Preferences::default().save(&dir.0);
    fs::set_permissions(&path, permissions).unwrap();
    assert!(result.is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(fs::read(&old).unwrap(), b"existing");
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 2);
}

#[test]
fn saving_replacement_settings_preserves_each_rejected_file_byte_for_byte() {
    let dir = Temporary::new();
    let originals: [(&str, &[u8]); 4] = [
        ("config.toml", b"# manual edit\r\nrefresh_seconds = 1\r\n"),
        ("interface.toml", b"future_setting = true"),
        ("appearance.toml", b"accent = '\xff'"),
        ("updates.toml", b"automatic = false\n["),
    ];
    for (name, bytes) in originals {
        fs::write(dir.0.join(name), bytes).unwrap();
    }
    Preferences::default().save(&dir.0).unwrap();
    Interface::default().save(&dir.0).unwrap();
    Appearance::default().save(&dir.0).unwrap();
    Updates::default().save(&dir.0).unwrap();
    let newer = b"theme = 'light'\nfuture_setting = 42";
    fs::write(dir.0.join("config.toml"), newer).unwrap();
    let prefs = Preferences {
        theme: Theme::Dark,
        ..Default::default()
    };
    prefs.save(&dir.0).unwrap();
    assert_eq!(Preferences::load(&dir.0).unwrap(), prefs);
    assert_eq!(
        fs::read(dir.0.join("config.toml.invalid.1.bak")).unwrap(),
        newer
    );
    for (name, bytes) in originals {
        let backup = dir.0.join(format!("{name}.invalid.bak"));
        assert_eq!(fs::read(&backup).unwrap(), bytes);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(backup.metadata().unwrap().permissions().mode() & 0o077, 0);
        }
    }
}

#[test]
fn a_failed_read_or_backup_prevents_settings_replacement() {
    let dir = Temporary::new();
    let path = dir.0.join("config.toml");
    let prefs = Preferences::default();
    fs::create_dir(&path).unwrap();
    assert!(prefs.save(&dir.0).is_err());
    assert!(path.is_dir());
    fs::remove_dir(&path).unwrap();

    let original = b"\xff\xfe";
    fs::write(&path, original).unwrap();
    fs::create_dir(dir.0.join("config.toml.invalid.bak")).unwrap();
    assert!(prefs.save(&dir.0).is_err());
    assert_eq!(fs::read(&path).unwrap(), original);
}

#[test]
fn history_pages_never_split_a_batch_or_conflate_same_second_snapshots() {
    let mut db = Store::memory().unwrap();
    let a = Snapshot::service(&service().services[0]).unwrap();
    let b = Snapshot::task(&task(xml()).tasks[0]).unwrap();
    db.save(std::slice::from_ref(&a), false).unwrap();
    db.save(&[a, b], true).unwrap();
    let (newer, older) = db.page(None, 1).unwrap();
    assert_eq!(newer.len(), 2);
    assert!(older);
    assert_eq!(newer[0].batch, newer[1].batch);
    let (prev, older) = db.page(Some(newer[1].id), 1).unwrap();
    assert_eq!(prev.len(), 1);
    assert!(!older);
    assert_ne!(newer[1].batch, prev[0].batch);
}

#[test]
fn groups_confirmed_backups_without_splitting_interleaved_windows() {
    let dir = Temporary::new();
    let mut first = Store::open(&dir.0).unwrap();
    let mut second = Store::open(&dir.0).unwrap();
    let saved = Snapshot::service(&service().services[0]).unwrap();
    first.save(&[saved], false).unwrap();
    let mut a = ChangeBatch::new(&mut first);
    let mut b = ChangeBatch::new(&mut second);
    let apply = |group: &mut ChangeBatch<'_>, name: &str, deny: bool| {
        let mut data = service();
        data.services[0].name = name.to_owned();
        let p = Plan::prepare(
            &data,
            &Target::Service(name.into()),
            Action::Startup(Startup::Delayed),
        )
        .unwrap();
        let mut platform = Memory::new(&p);
        platform.watch = Some(dir.0.clone());
        platform.fail = deny;
        assert_eq!(p.confirm().execute_in(&mut platform, group).is_err(), deny);
    };
    apply(&mut a, "One", false);
    apply(&mut b, "Two", false);
    apply(&mut a, "Three", true);
    apply(&mut b, "Four", false);
    let (rows, older) = first.page(None, 1).unwrap();
    assert_eq!(rows.len(), 4);
    assert!(older);
    assert_eq!(rows[1].status, "failed");
    assert_eq!(rows[0].batch, Some(rows[2].id));
    assert_eq!(rows[2].batch, rows[0].batch);
    assert_eq!(rows[1].batch, Some(rows[3].id));
    assert_eq!(rows[3].batch, rows[1].batch);
    assert_eq!(first.page(Some(rows[3].id), 1).unwrap().0.len(), 1);
}

#[test]
fn flags_unexpected_command_changes_when_toggling_a_task() {
    let mut db = Store::memory().unwrap();
    let p = Plan::prepare(&task(xml()), &task_path(), Action::Enable(false)).unwrap();
    let mut platform = Memory::new(&p);
    platform.after = Some(Config::Task {
        enabled: false,
        xml: disabled(&xml()).replace("report", "unexpected"),
    });
    assert!(p.confirm().execute(&mut platform, &mut db).is_err());
    let record = db.recent(1).unwrap().pop().unwrap();
    assert_eq!(record.status, "failed");
    assert_eq!(record.after, Some(platform.current));
}

#[test]
fn exports_the_actual_task_after_a_successful_creation() {
    let mut db = Store::memory().unwrap();
    let p = Plan::prepare(
        &Inventory::default(),
        &task_path(),
        Action::WriteTask(xml()),
    )
    .unwrap();
    let mut platform = Memory::new(&p);
    p.confirm().execute(&mut platform, &mut db).unwrap();
    let row = &db.recent(1).unwrap()[0];
    assert_eq!(row.before.config, Config::Absent);
    assert_eq!(row.export_snapshot().unwrap().config, platform.current);
}
