use winordo::{
    launch::{Catalog, Match, Source, program},
    model::*,
};

fn exec(path: &str) -> Program {
    Program {
        path: path.into(),
        kind: "Exec".into(),
        ..Default::default()
    }
}

fn data() -> Inventory {
    let event = Event {
        at: 32,
        target: Some(Target::Task(r"\Updates".into())),
        label: "Updates".into(),
        kind: EventKind::Executed,
        detail: String::new(),
        event_id: 129,
        record_id: 12,
        instance: Some("a".into()),
        code: None,
        process_id: Some(42),
        image: Some(r"C:\Tools\agent.exe".into()),
        task_log: true,
    };
    Inventory {
        services: vec![
            Service {
                name: "Shared".into(),
                command: r"C:\Windows\System32\svchost.exe".into(),
                file: r"C:\Tools\agent.dll".into(),
                ..Default::default()
            },
            Service {
                name: "Disabled".into(),
                file: r"D:\Other\agent.exe".into(),
                startup: Some(Startup::Disabled),
                ..Default::default()
            },
        ],
        tasks: vec![
            Task {
                path: r"\Updates".into(),
                actions: vec![
                    exec(r"D:\Other\agent.exe"),
                    exec(r"C:\Tools\agent.exe"),
                    exec(r"C:\Tools\agent.exe"),
                ],
                ..Default::default()
            },
            Task {
                path: r"\Unknown".into(),
                actions: vec![exec(r"%USERPROFILE%\agent.exe")],
                ..Default::default()
            },
            Task {
                path: r"\Relative".into(),
                actions: vec![exec("agent.exe")],
                ..Default::default()
            },
            Task {
                path: r"\Other".into(),
                actions: vec![Program {
                    kind: "Exec".into(),
                    path: r"%windir%\tool.exe".into(),
                    args: r"C:\Tools\agent.exe".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        events: vec![
            event.clone(),
            Event {
                event_id: 200,
                record_id: 13,
                ..event.clone()
            },
            Event {
                event_id: 0,
                ..event
            },
        ],
        ..Default::default()
    }
}

#[test]
fn prioritizes_logged_images_and_groups_repeated_task_actions_without_counting_runs() {
    let index = Catalog::build(&data(), r"C:\Windows", str::to_string);
    let r = index.find(r#""c:/TOOLS/Agent.exe""#).unwrap();
    assert!(r.full_path);
    assert_eq!(r.exact, 3);
    assert_eq!(r.hits.len(), 6);
    assert_eq!(r.hits[0].source, Source::Log(0));
    assert_eq!(r.hits[1].source, Source::Log(1));
    assert_eq!(r.hits[2].source, Source::Task(0));
    assert_eq!(r.visible(2, true), [2]);
    assert!(r.visible(1, true).is_empty());
    assert!(r.hits[3..5].iter().all(|h| h.relation == Match::NameOnly));
    assert_eq!(r.hits[5].relation, Match::DifferentPath);
}

#[test]
fn a_filename_never_confirms_a_path_and_an_argument_is_not_a_program() {
    let index = Catalog::build(&data(), r"C:\Windows", str::to_string);
    let r = index.find("AGENT.exe").unwrap();
    assert!(!r.full_path);
    assert_eq!(r.exact, 0);
    assert!(r.hits.iter().all(|hit| hit.relation == Match::NameOnly));
    assert!(!r.hits.iter().any(|h| h.source == Source::Task(3)));
    let other = index.find(r"c:\Windows\tool.exe").unwrap();
    assert_eq!(other.exact, 1);
    assert_eq!(other.hits[0].source, Source::Task(3));
    assert_eq!(index.find(r"C:\Other\AGENT.exe").unwrap().exact, 0);
}

#[test]
fn distinguishes_a_service_module_from_the_executable_and_never_opens_either() {
    let index = Catalog::build(&data(), "", str::to_string);
    let module = index.find(r"c:\tools\agent.dll").unwrap();
    assert_eq!(module.exact, 1);
    assert!(module.hits[0].module);
    let host = index.find("svchost.exe").unwrap();
    assert_eq!(host.hits.len(), 1);
    assert!(!host.hits[0].module);
    assert_eq!(host.hits[0].source, module.hits[0].source);
}

#[test]
fn accepts_single_local_program_names_but_rejects_unresolved_or_remote_queries() {
    for s in [
        "",
        ".exe",
        r"\\server\share\tool.exe",
        r"C:foo.exe",
        r"dir\tool.exe",
        r"C:\..\tool.exe",
        r"%temp%\run.exe",
        r#""C:\Dir\a.exe" b.exe"#,
        "run.exe /quiet",
        "a.txt",
        "*.exe",
        "test.exe\nx.exe",
    ] {
        assert_eq!(program(s), None, "{s}");
    }
    assert!(program(r"D:\安装 目录\文件.exe").is_some());
    assert!(program("Long name.exe").is_some());
}

#[test]
fn running_references_exclude_inactive_services_tasks_and_log_records() {
    let mut d = data();
    d.services.push(Service {
        name: "Live".into(),
        file: r"C:\Tools\agent.exe".into(),
        state: State::Running,
        ..Default::default()
    });
    let catalog = Catalog::build(&d, "", str::to_string);
    let result = catalog.find(r"D:\Other\agent.exe").unwrap();
    assert!(result.running(&d, true).is_empty());
    let active = result.running(&d, false);
    assert_eq!(active.len(), 1);
    assert_eq!(result.hits[active[0]].source, Source::Service(2));
}
