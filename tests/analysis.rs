use winordo::{
    analysis::*,
    model::*,
    task_xml::{self, Template},
};

fn event(name: &str, at: i64) -> Event {
    Event {
        target: Some(Target::Task(name.into())),
        at,
        label: name.into(),
        kind: EventKind::Started,
        detail: String::new(),
        event_id: 100,
        record_id: at as u64,
        instance: None,
        code: None,
        process_id: None,
        image: None,
        task_log: true,
    }
}
fn service(name: &str, dependencies: &[&str]) -> Service {
    Service {
        name: name.into(),
        dependencies: dependencies.iter().map(|n| n.to_string()).collect(),
        ..Default::default()
    }
}
fn job(name: &str, arg: &str) -> Task {
    let xml = task_xml::definition(
        Template::Daily,
        r"C:\Tools\service.exe",
        arg,
        "2030-12-05 09:15",
    )
    .unwrap();
    let mut t = Task {
        path: name.into(),
        xml: Some(xml.clone()),
        enabled: Some(true),
        state: State::Ready,
        ..Default::default()
    };
    task_xml::populate(&mut t, &xml).unwrap();
    t
}

#[test]
fn excludes_unrun_and_pending_jobs_from_the_success_rate() {
    let mut data = Inventory::default();
    assert_eq!(Stats::collect(&data).success_rate(), None);
    for (last, state, result) in [
        (None, State::Ready, Some(0)),
        (Some(100), State::Ready, Some(0x41303)),
        (Some(100), State::Running, Some(0)),
        (Some(100), State::Queued, Some(1)),
        (Some(100), State::Ready, None),
        (Some(100), State::Disabled, Some(0)),
        (Some(100), State::Ready, Some(0x8007_0002)),
    ] {
        data.tasks.push(Task {
            last,
            state,
            result,
            ..Default::default()
        });
    }
    data.services = vec![
        Service {
            state: State::Running,
            startup: Some(Startup::Disabled),
            ..Default::default()
        },
        Service {
            state: State::Stopped,
            startup: None,
            ..Default::default()
        },
    ];
    let st = Stats::collect(&data);
    assert_eq!((st.running, st.stopped, st.disabled), (1, 1, 1));
    assert_eq!(
        (st.succeeded, st.failed, st.success_rate()),
        (1, 1, Some(50.))
    );
}

#[test]
fn reverse_impact_deduplicates_cycles_and_shared_dependencies() {
    let data = [
        service("A", &["B", "c", "B"]),
        service("B", &["D"]),
        service("C", &["d"]),
        service("D", &["a"]),
        service("Unrelated", &[]),
    ];
    let graph = Graph::build(&data);
    assert_eq!(graph.neighbours("A", false), ["B", "C"]);
    assert_eq!(graph.levels("A", false, 1).len(), 2);
    assert_eq!(graph.impact("D"), ["B", "C", "A"]);
    assert!(!graph.incomplete);
}

#[test]
fn load_groups_and_inaccessible_services_mark_partial_graphs() {
    let mut member = service("Host", &[]);
    member.group = "Drivers".into();
    let graph = Graph::build(&[member, service("Client", &["+drivers", "Missing"])]);
    assert!(graph.incomplete);
    assert_eq!(graph.neighbours("Client", false), ["Host", "Missing"]);
    assert_eq!(graph.impact("Host"), ["Client"]);
}

#[test]
fn calendar_merges_last_run_evidence_and_deduplicates_next_run() {
    let mut t = job(r"\App", "--A");
    t.last = Some(121);
    t.result = Some(1);
    t.next = Some(302);
    let data = Inventory {
        collected_at: 201,
        tasks: vec![t],
        events: vec![event(r"\APP", 121), event(r"\B", 125), event(r"\C", 110)],
        ..Default::default()
    };
    let planned = [199, 302, 350, 400].map(|at| Occurrence {
        path: r"\app".into(),
        at,
        planned: true,
        failed: false,
    });
    let rows = calendar(&data, &planned, 120, 400);
    assert_eq!(
        rows.iter().map(|o| o.at).collect::<Vec<_>>(),
        [121, 125, 302, 350]
    );
    assert!(rows[0].failed && !rows[0].planned);
    assert!(rows[2].planned);
    assert_eq!(conflicts(&rows).into_iter().collect::<Vec<_>>(), [2]);
}

#[test]
fn counts_only_observed_starts_in_the_last_hour() {
    let mut data = Inventory {
        collected_at: 4000,
        tasks: vec![job(r"\A", "--A")],
        ..Default::default()
    };
    data.events = (0..11).map(|i| event(r"\a", 4000 - i * 10)).collect();
    data.events.push(event(r"\A", 400));
    data.events.push(event(r"\A", 4050));
    let mut property = event(r"\A", 3800);
    property.kind = EventKind::Other;
    property.event_id = 0;
    data.events.push(property);
    assert!(findings(&data).is_empty());
    data.events.push(event(r"\a", 3700));
    assert_eq!(findings(&data)[0].issue, Issue::Frequent(12));
}

#[test]
fn duplicate_detection_keeps_case_sensitive_arguments_and_account_information() {
    let mut other = job(r"\D", "--Name");
    other.xml = other.xml.map(|v| v.replace("InteractiveToken", "S4U"));
    let data = Inventory {
        tasks: vec![
            job(r"\A", "--Name"),
            job(r"\B", "--name"),
            job(r"\C", "--Name"),
            other,
        ],
        ..Default::default()
    };
    let issues = findings(&data);
    assert_eq!(issues.len(), 1);
    assert_eq!(issues[0].target, Target::Task(r"\C".into()));
    assert_eq!(issues[0].issue, Issue::Duplicate(r"\A".into()));
}

#[test]
fn recommends_review_only_for_confirmed_missing_paths_or_known_auto_start_vendors() {
    let mut a = job(r"\Missing", "--arg");
    a.actions[0].availability = Availability::Missing;
    let mut third = service("Third", &[]);
    third.origin = Origin::ThirdParty;
    third.startup = Some(Startup::Delayed);
    let mut windows = service("Windows", &[]);
    windows.origin = Origin::Windows;
    windows.startup = Some(Startup::Automatic);
    let data = Inventory {
        services: vec![third, windows, service("Unknown", &[])],
        tasks: vec![a, job(r"\Unknown", "--different")],
        ..Default::default()
    };
    let issues = findings(&data);
    assert_eq!(issues.len(), 2);
    assert!(matches!(issues[0].issue, Issue::MissingFile(_)));
    assert_eq!(issues[1].issue, Issue::ThirdPartyAuto);
}

#[test]
fn searches_across_multiple_fields_and_chinese_text() {
    let mut item = service("Clock", &[]);
    item.display = "后台时钟".into();
    item.vendor = "Example Corp".into();
    let index = search_service(&item);
    assert!(matches_query(&index, " 时钟  corp clock "));
    assert!(!matches_query(&index, "时钟 none"));
    let index = search_task(&job(r"\Daily\Summary", "--日期"));
    assert!(matches_query(&index, "service.exe 日期 summary"));
}

#[test]
fn connects_events_only_when_path_and_instance_match() {
    let mut start = event(r"\A", 121);
    start.instance = Some("{ABC}".into());
    let mut failure = event(r"\a", 140);
    failure.kind = EventKind::Failed;
    failure.event_id = 203;
    failure.instance = Some("abc".into());
    let mut unrelated = failure.clone();
    unrelated.target = Some(Target::Task(r"\B".into()));
    let mut other_run = event(r"\A", 119);
    other_run.instance = Some("def".into());
    let data = Inventory {
        events: vec![
            failure.clone(),
            unrelated,
            start.clone(),
            other_run.clone(),
            event(r"\A", 122),
        ],
        ..Default::default()
    };
    assert_eq!(related_run(&data.events, &start), [&start, &failure]);
    assert_eq!(related_run(&data.events, &other_run), [&other_run]);
    assert!(related_run(&data.events, &event(r"\A", 121)).is_empty());
    let days = calendar(&data, &[], 1, 150);
    assert_eq!(
        days.iter().map(|d| d.failed).collect::<Vec<_>>(),
        [false, true, false]
    );
}

#[test]
fn combines_recent_service_errors_and_leaves_old_ones_out() {
    let failed = |at| Event {
        task_log: false,
        target: Some(Target::Service("a".into())),
        kind: EventKind::Failed,
        event_id: 7031,
        ..event("A", at)
    };
    let data = Inventory {
        collected_at: 100000,
        services: vec![service("A", &[])],
        events: vec![failed(99990), failed(1000), failed(99800)],
        ..Default::default()
    };
    let issues = findings(&data);
    assert_eq!(issues.len(), 1);
    assert_eq!(
        issues[0].issue,
        Issue::ServiceFailure {
            at: 99990,
            event_id: 7031,
            count: 2
        }
    );
}

#[test]
fn follows_driver_dependencies_without_exposing_them_as_manageable_services() {
    let data = Inventory {
        services: vec![service("Spooler", &["http"])],
        supporting: vec![service("HTTP", &[])],
        ..Default::default()
    };
    let graph = Graph::with_support(&data.services, &data.supporting);
    assert_eq!(graph.neighbours("Spooler", false), ["HTTP"]);
    assert!(!graph.incomplete);
    let driver = Target::Service("HTTP".into());
    assert!(winordo::changes::Snapshot::from_inventory(&data, &driver).is_err());
}

#[test]
fn chart_columns_and_timeline_use_the_same_hour_boundaries() {
    let now = 1_768_222_553;
    let empty = hourly_activity(&[], now);
    let first = empty[0].start;
    let tick = empty[23].start;
    let mut failure = event("failure", tick);
    failure.kind = EventKind::Failed;
    let data = [
        event("past", first - 1),
        event("first", first),
        event("before", tick - 1),
        failure,
        event("last", now),
        event("future", now + 1),
    ];
    let chart = hourly_activity(&data, now);
    assert_eq!(chart[0].total, 1);
    assert_eq!(chart[22].total, 1);
    assert_eq!((chart[23].total, chart[23].failed), (2, 1));
    assert!(!chart[22].contains(tick));
    assert!(!chart[23].contains(tick + 3600));
    for hour in chart {
        assert_eq!(
            hour.total,
            data.iter()
                .filter(|e| e.at <= now && hour.contains(e.at))
                .count()
        );
    }
}

#[test]
fn timeline_index_matches_bilingual_titles_and_instance_identifiers() {
    let mut e = event("WinOrdo", 1_768_222_553);
    e.kind = EventKind::Triggered;
    e.event_id = 118;
    e.instance = Some("Unit-486".into());
    let entry = search_event(&e);
    assert!(matches_query(&entry, "开机触发 winordo"));
    assert!(matches_query(&entry, "startup 118 unit-486"));
    assert!(!matches_query(&entry, "logon unit-486"));
    e.event_id = 0;
    assert_eq!(event_titles(&e), ("上次运行", "Last run"));
}

#[test]
fn timeline_search_distinguishes_log_channels_and_unknown_targets() {
    let mut e = event(r"\Jobs\Sync", 1_768_222_553);
    let task = search_event(&e);
    assert!(matches_query(&task, "sync task scheduler id 100"));
    assert!(!matches_query(&task, "scm"));
    assert!(!matches_query(&task, "root folder"));
    assert!(!matches_query(&task, "根目录"));

    e.task_log = false;
    e.event_id = 7040;
    e.kind = EventKind::Changed;
    e.label = "Print service".into();
    e.target = Some(Target::Service("Spooler".into()));
    let service = search_event(&e);
    assert!(matches_query(&service, "scm id 7040 spooler 配置变更"));
    assert!(!matches_query(&service, "task scheduler"));
    assert!(!matches_query(&service, "unknown target"));

    e.label.clear();
    e.target = None;
    let unknown = search_event(&e);
    assert!(matches_query(&unknown, "unknown target scm"));
    assert!(matches_query(&unknown, "未知目标 7040"));
}

#[test]
fn timeline_indexes_root_folder_and_last_run_without_inventing_a_log_id() {
    let mut e = event(r"\Sync", 1_768_222_553);
    assert!(matches_query(&search_event(&e), "root folder scheduler"));
    e.event_id = 0;
    e.kind = EventKind::Failed;
    let property = search_event(&e);
    assert!(matches_query(&property, "last run property root folder"));
    assert!(matches_query(&property, "last-run property sync"));
    assert!(matches_query(&property, "上次失败 任务属性 根目录"));
    for absent in ["id", "scm", "task scheduler", "未知目标"] {
        assert!(!matches_query(&property, absent), "{absent}");
    }
}

#[test]
fn service_search_includes_an_available_process_id_only() {
    let mut svc = service("spooler", &[]);
    assert!(!matches_query(&search_service(&svc), "pid"));
    svc.pid = Some(6372);
    assert!(matches_query(&search_service(&svc), "spooler pid 6372"));
}

#[test]
fn exact_service_name_precedes_a_match_in_a_host_group() {
    let q = "rpcss";
    let mut services = [
        service("DcomLaunch", &[]),
        service("RpcSs", &[]),
        service("RpcSsTest", &[]),
    ];
    services[0].command = "svchost -k rpcss".into();
    assert!(
        services
            .iter()
            .all(|s| matches_query(&search_service(s), q))
    );
    services.sort_by_key(|s| search_rank(&s.name, &s.display, q));
    assert_eq!(
        services.map(|s| s.name),
        ["RpcSs", "RpcSsTest", "DcomLaunch"]
    );
}
