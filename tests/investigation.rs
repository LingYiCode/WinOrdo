use winordo::{investigation::*, model::*};

fn owner(pid: u32) -> Owner {
    Owner {
        pid,
        image: Some(r"C:\Apps\Tool.exe".into()),
        console: false,
    }
}

fn flash() -> Flash {
    Flash {
        at_ms: 123_456,
        elapsed_ms: 500,
        owner: owner(2020),
    }
}

fn event(at: i64) -> Event {
    Event {
        at,
        target: Some(Target::Task(r"\Job".into())),
        label: r"\Job".into(),
        kind: EventKind::Executed,
        detail: String::new(),
        event_id: 129,
        record_id: 1,
        instance: None,
        code: None,
        process_id: None,
        image: None,
        task_log: true,
    }
}

#[test]
fn closes_only_once_across_windows_tick_rollover() {
    let mut pairs = Pairs::default();
    pairs.show(1, u32::MAX - 10, 90, owner(1));
    pairs.show(1, u32::MAX - 5, 95, owner(1));
    let row = pairs.close(1, 10).unwrap();
    assert_eq!((row.elapsed_ms, row.at_ms, row.owner.pid), (21, 90, 1));
    assert_eq!(pairs.close(1, 11), None);
}

#[test]
fn ignores_unknown_and_long_lived_windows_and_replaces_reused_handles() {
    let mut pairs = Pairs::default();
    assert_eq!(pairs.close(2, 10), None);
    pairs.show(1, 0, 2000, owner(1));
    assert_eq!(pairs.close(1, 5001), None);
    pairs.show(2, 8000, 10000, owner(1));
    pairs.show(2, 8250, 10250, owner(2));
    assert_eq!(pairs.close(2, 13250).unwrap().owner.pid, 2);
}

#[test]
fn prefers_matching_process_and_complete_path_over_timing_or_settings() {
    let mut data = Inventory::default();
    data.tasks.push(Task {
        path: r"\Job".into(),
        actions: vec![Program {
            kind: "Exec".into(),
            path: r"C:/apps/TOOL.EXE".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    let same = Some(r"C:\Apps\Tool.exe".to_string());
    data.events = vec![
        Event {
            process_id: Some(2020),
            image: Some(r"C:\Else\Tool.exe".into()),
            ..event(123)
        },
        Event {
            event_id: 0,
            ..event(122)
        },
        Event {
            process_id: Some(2020),
            ..event(121)
        },
        Event {
            image: same.clone(),
            ..event(120)
        },
        Event {
            image: same.clone(),
            process_id: Some(2020),
            ..event(118)
        },
        Event {
            image: same,
            process_id: Some(2020),
            ..event(117)
        },
    ];
    let matches = EventIndex::build(&data).candidates(&data, Some(&flash()), 0);
    assert_eq!(
        matches
            .iter()
            .map(|r| (r.event, r.evidence))
            .collect::<Vec<_>>(),
        [
            (4, Evidence::ProcessAndPath),
            (2, Evidence::ProcessId),
            (3, Evidence::LoggedPath),
            (1, Evidence::ConfiguredPath),
            (0, Evidence::TimeOnly)
        ]
    );
}

#[test]
fn merges_only_the_same_task_instance_and_keeps_strongest_evidence() {
    let mut first = event(123);
    first.instance = Some("{A}".into());
    let mut paired = first.clone();
    paired.at = 120;
    paired.process_id = Some(2020);
    let mut other = first.clone();
    other.target = Some(Target::Task(r"\Other".into()));
    let data = Inventory {
        events: vec![first, paired, other, event(123), event(123)],
        ..Default::default()
    };
    let hits = EventIndex::build(&data).candidates(&data, Some(&flash()), 0);
    assert_eq!(hits.len(), 4);
    assert_eq!(hits[0].event, 1);
}

#[test]
fn history_keeps_last_run_times_distinct_and_rejects_future_events() {
    let data = Inventory {
        events: vec![event(118), event(119), event(121), event(123)],
        collected_at: 121,
        ..Default::default()
    };
    let hits = EventIndex::build(&data).candidates(&data, None, 119);
    assert_eq!(
        hits,
        vec![
            Candidate {
                event: 2,
                evidence: Evidence::TimeOnly
            },
            Candidate {
                event: 1,
                evidence: Evidence::TimeOnly
            }
        ]
    );
}

#[test]
fn never_matches_a_filename_or_an_engine_pid_alone() {
    let data = Inventory {
        events: vec![Event {
            event_id: 200,
            process_id: Some(2020),
            image: Some("Tool.exe".into()),
            ..event(123)
        }],
        ..Default::default()
    };
    assert_eq!(
        EventIndex::build(&data).candidates(&data, Some(&flash()), 0)[0].evidence,
        Evidence::TimeOnly
    );
}

#[test]
fn a_later_edit_cannot_outweigh_the_program_logged_for_this_run() {
    let mut data = Inventory::default();
    data.tasks.push(Task {
        path: r"\job".into(),
        actions: vec![Program {
            kind: "Exec".into(),
            path: r"C:\Apps\Tool.exe".into(),
            ..Default::default()
        }],
        ..Default::default()
    });
    let mut trigger = event(121);
    trigger.event_id = 118;
    trigger.instance = Some("A".into());
    let launch = Event {
        at: 123,
        image: Some(r"C:\Apps\Other.exe".into()),
        event_id: 200,
        ..trigger.clone()
    };
    data.events = vec![launch, trigger];
    let index = EventIndex::build(&data);
    assert_eq!(index.link(0), Some(Link::Task(0)));
    assert_eq!(index.related(1), [1, 0]);
    let hits = index.candidates(&data, Some(&flash()), 0);
    assert_eq!(
        hits,
        [Candidate {
            event: 0,
            evidence: Evidence::TimeOnly
        }]
    );
}

#[test]
fn the_program_shown_matches_the_observed_action_within_a_multi_action_task() {
    let mut earlier = event(122);
    earlier.instance = Some("A".into());
    earlier.image = Some(r"C:\Apps\First.exe".into());
    let later = Event {
        at: 123,
        image: flash().owner.image,
        process_id: Some(2020),
        ..earlier.clone()
    };
    let data = Inventory {
        events: vec![earlier, later],
        ..Default::default()
    };
    let index = EventIndex::build(&data);
    let hits = index.candidates(&data, Some(&flash()), 0);
    assert_eq!(hits.len(), 1);
    assert_eq!(index.program(&data, hits[0].event), Some(&data.events[1]));
}
