use winordo::{
    model::{Resource, Resources, Service},
    usage::{Field, History, POINTS},
};

fn service(n: &str, pid: u32) -> Service {
    Service {
        name: n.into(),
        display: format!("System {n}"),
        pid: Some(pid),
        ..Default::default()
    }
}
fn sample(birth: u64, cpu: f32) -> Resources {
    [(
        7,
        Resource {
            birth: Some(birth),
            image: Some(r"C:\folder\app.exe".into()),
            cpu_percent: Some(cpu),
            working_set: Some(100),
        },
    )]
    .into()
}

#[test]
fn counts_shared_hosts_once_and_searches_all_of_their_services() {
    let mut history = History::default();
    let frame = history.capture(
        60,
        &[service("a", 7), service("b", 7), service("x", 0)],
        sample(10, 1.5),
    );
    assert_eq!(frame.hosts.len(), 1);
    assert_eq!(frame.totals.cpu, Some(1.5));
    assert_eq!(frame.totals.memory, Some(100));
    assert_eq!(frame.totals.shared, 1);
    assert_eq!(frame.filter("system"), [0]);
    assert_eq!(frame.filter("app.exe 7 b"), [0]);
    assert_eq!(frame.host(7).unwrap().process(), Some("app.exe"));
    assert!(frame.host(7).unwrap().has_service("B"));
}

#[test]
fn inventory_links_only_to_a_process_still_hosting_that_service() {
    let mut history = History::default();
    let old = history.capture(30, &[service("old", 7)], sample(10, 1.));
    let new = history.capture(33, &[service("new", 7)], sample(11, 2.));
    assert!(old.service_host(7, "OLD").is_some());
    assert!(new.service_host(7, "old").is_none());
    assert!(new.service_host(8, "new").is_none());
}

#[test]
fn pid_reuse_and_resume_do_not_inherit_the_previous_trend() {
    let mut history = History::default();
    let group = [service("a", 7)];
    history.capture(60, &group, sample(10, 30.));
    let next = history.capture(63, &group, sample(10, 5.));
    assert_eq!(next.hosts[0].peak, Some(30.));
    let reused = history.capture(66, &group, sample(11, 1.));
    assert_eq!(reused.hosts[0].trend.len(), 1);
    assert_eq!(reused.hosts[0].peak, Some(1.));
    let resumed = history.capture(86, &group, sample(11, 0.5));
    assert_eq!(resumed.hosts[0].peak, Some(0.5));
}

#[test]
fn inaccessible_usage_is_always_sorted_last_and_excluded_from_totals() {
    let mut history = History::default();
    let frame = history.capture(
        60,
        &[service("private", 2), service("two", 7)],
        sample(10, 0.),
    );
    assert_eq!(frame.totals.unavailable, 1);
    for field in [Field::Memory, Field::Cpu, Field::Process, Field::Trend] {
        for desc in [true, false] {
            assert!(frame.hosts[0].compare(&frame.hosts[1], field, desc).is_gt());
        }
    }
    assert_eq!(frame.totals.memory, Some(100));
}

#[test]
fn repeated_samples_keep_only_the_last_minute() {
    let mut history = History::default();
    let group = [service("a", 7)];
    for i in 0..POINTS {
        history.capture(i as i64 * 3, &group, sample(10, (POINTS - i) as f32));
    }
    let next = history.capture(60, &group, sample(10, 0.));
    assert_eq!(next.hosts[0].trend.len(), POINTS);
    assert_eq!(next.hosts[0].peak, Some((POINTS - 1) as f32));
}

#[test]
fn review_keeps_the_original_values_and_stops_at_an_interruption() {
    use std::{collections::VecDeque, sync::Arc};
    use winordo::usage::remember;
    let mut history = History::default();
    let mut recent = VecDeque::new();
    for i in 0..70 {
        let svc = if i == 69 { "new" } else { "old" };
        remember(
            &mut recent,
            Arc::new(history.capture(3 * i, &[service(svc, 7)], sample(11, i as f32))),
        );
    }
    assert_eq!(recent.len(), 60);
    assert_eq!(recent[0].hosts[0].peak, Some(10.));
    assert_eq!(recent[0].hosts[0].group.names, "old");
    assert_eq!(recent[59].hosts[0].group.names, "new");
    assert!(Arc::ptr_eq(
        &recent[2].hosts[0].group,
        &recent[3].hosts[0].group
    ));
    remember(
        &mut recent,
        Arc::new(history.capture(230, &[service("new", 7)], sample(11, 0.5))),
    );
    assert_eq!(recent.len(), 1);
}

#[test]
fn review_limits_the_combined_size_on_machines_with_many_services() {
    use std::{collections::VecDeque, sync::Arc};
    use winordo::usage::remember;
    let mut history = History::default();
    let mut recent = VecDeque::new();
    let services: Vec<_> = (1..=500).map(|i| service("worker", i)).collect();
    for i in 0..30 {
        remember(
            &mut recent,
            Arc::new(history.capture(3 * i, &services, Resources::default())),
        );
    }
    assert_eq!(recent.len(), 24);
}

#[test]
fn table_totals_counts_and_bar_ranges_follow_the_filtered_hosts() {
    let mut history = History::default();
    let mut samples = sample(1, 2.0);
    samples.insert(
        11,
        Resource {
            cpu_percent: Some(9.),
            working_set: Some(990),
            ..Default::default()
        },
    );
    let services = [
        service("dns", 7),
        service("rpc", 7),
        service("other", 11),
        service("unknown", 14),
    ];
    let frame = history.capture(60, &services, samples);
    let selected = frame.summarize(&frame.filter("dns"));
    assert_eq!((selected.cpu, selected.memory), (Some(2.), Some(100)));
    assert_eq!((selected.shared, selected.unavailable), (1, 0));
    assert_eq!((selected.max_cpu, selected.max_memory), (2., 100));
    assert_eq!(frame.summarize(&frame.filter("")), frame.totals);
    assert_eq!((frame.totals.max_cpu, frame.totals.max_memory), (9., 990));
    let unknown = frame.summarize(&frame.filter("unknown"));
    assert_eq!(
        (unknown.cpu, unknown.memory, unknown.unavailable),
        (None, None, 1)
    );
    assert_eq!(frame.summarize(&[]), Default::default());
}

use std::sync::Arc;
use winordo::usage::{Frame, Measure, Review, TimeSpan};

fn selection(frames: Vec<Frame>) -> Review {
    let mut r = Review::new(frames.into_iter().map(Arc::new).collect(), 0).unwrap();
    r.all();
    r
}

#[test]
fn system_service_and_filtered_cpu_are_three_independent_readings() {
    let mut history = History::default();
    let mut readings = sample(100, 0.75);
    readings.insert(
        8,
        Resource {
            birth: Some(200),
            cpu_percent: Some(0.2),
            ..Default::default()
        },
    );
    let mut frame = history.capture(
        3,
        &[service("dns", 7), service("rpc", 7), service("spooler", 8)],
        readings,
    );
    frame.system_cpu = Some(37.);
    assert_eq!(frame.summarize(&frame.filter("dns")).cpu, Some(0.75));
    assert_eq!(frame.summarize(&frame.filter("no match")).cpu, None);
    assert_eq!(frame.totals.shared, 1);
    assert_eq!(frame.totals.cpu, Some(0.95));
    assert_eq!(Measure::SystemCpu.value(&frame), Some(37.));
    assert!(frame.host_instance(7, 100).unwrap().has_service("dns"));
    assert!(frame.host_instance(7, 101).is_none());
    assert!(frame.host_instance(8, 100).is_none());
    assert!(frame.host_instance(10, 200).is_none());
}

#[test]
fn independent_peaks_and_means_survive_reversed_selection_and_missing_values() {
    let mut history = History::default();
    let mut r = selection(
        [
            (Some(80.), Some(3.)),
            (Some(37.), Some(1.)),
            (None, None),
            (Some(24.), Some(5.)),
            (Some(0.), Some(0.)),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (system, cpu))| {
            let mut resources = sample(i as u64 + 1, 0.);
            let row = resources.get_mut(&7).unwrap();
            row.cpu_percent = cpu;
            row.working_set = Some((i as u64 + 1) * 1_048_576);
            let mut frame = history.capture(i as i64 * 3, &[service("svc", 7)], resources);
            frame.system_cpu = system;
            frame
        })
        .collect(),
    );
    r.select(4, false);
    r.select(1, true);
    let r = r.bookmark().restore(r.series()).unwrap();
    assert_eq!(r.peak_for(Measure::SystemCpu), Some(1));
    assert_eq!(r.peak_for(Measure::ServiceCpu), Some(3));
    assert_eq!(r.peak_for(Measure::ServiceMemory), Some(4));
    assert_eq!(r.mean(Measure::SystemCpu), Some(61. / 3.));
    assert_eq!(r.mean(Measure::ServiceCpu), Some(2.));
    assert_eq!(r.mean(Measure::ServiceMemory), Some(3.5));
    let empty = Review::new(r.series(), 2).unwrap();
    assert_eq!(empty.mean(Measure::SystemCpu), None);
    assert_eq!(empty.peak_for(Measure::SystemCpu), None);
    assert_eq!(empty.mean(Measure::ServiceCpu), None);
}

#[test]
fn backwards_selection_and_keyboard_extension_use_the_same_inclusive_samples() {
    let mut h = History::default();
    let mut r = selection(
        (0..5)
            .map(|i| h.capture(i * 3, &[service("a", 7)], sample(1, i as f32)))
            .collect(),
    );
    r.select(3, false);
    r.select(1, true);
    assert_eq!(r.indices(), (1, 3));
    assert_eq!(r.span(), TimeSpan { start: 3, end: 9 });
    assert_eq!(r.peak(false), Some(3));
    assert!(r.step(-1, true));
    assert!(!r.step(-1, true));
    assert_eq!(r.indices(), (0, 3));
    r.step(1, false);
    assert_eq!(r.indices(), (4, 4));
    r.step(-1, true);
    assert_eq!(r.indices(), (3, 4));
    assert_eq!(r.peak(true), Some(4));
}

#[test]
fn changing_membership_and_pid_reuse_never_share_a_range_average() {
    let mut h = History::default();
    let f = selection(vec![
        h.capture(1, &[service("a", 7)], sample(10, 3.)),
        h.capture(4, &[service("a", 7), service("b", 7)], sample(10, 7.)),
        h.capture(7, &[service("a", 7)], sample(11, 1.)),
        h.capture(10, &[service("a", 7)], sample(11, 3.)),
        h.capture(13, &[service("c", 8)], Resources::default()),
    ]);
    let r = f.summarize();
    assert_eq!(r.hosts.len(), 3);
    assert_eq!(r.unknown, 1);
    assert_eq!(r.hosts[0].usage.cpu_percent, Some(3.));
    assert_eq!(r.hosts[1].usage.cpu_percent, Some(7.));
    assert_eq!(r.hosts[1].group.services.len(), 2);
    assert_eq!(r.hosts[2].usage.cpu_percent, Some(2.));
    assert_eq!(r.hosts[2].peak, Some(3.));
    assert_eq!(r.coverage[2].cpu_peak_at, Some(10));
    assert_eq!(r.coverage[2].memory_peak, Some((100, 10)));
    assert!(r.hosts[1].matches("b"));
    assert_eq!(r.hosts[0].trend, [Some(3.), None, None, None, None]);
}

#[test]
fn unreadable_samples_leave_gaps_but_a_real_zero_counts_towards_the_mean() {
    let mut h = History::default();
    let mut missing = sample(10, 55.);
    missing.get_mut(&7).unwrap().cpu_percent = None;
    let mut no_mem = sample(10, 0.);
    no_mem.get_mut(&7).unwrap().working_set = None;
    let g = [service("a", 7)];
    h.capture(3, &g, sample(10, 90.));
    let f = selection(vec![
        h.capture(6, &g, sample(10, 4.)),
        h.capture(9, &g, missing),
        h.capture(12, &g, no_mem),
    ]);
    let r = f.summarize();
    assert_eq!(r.hosts[0].usage.cpu_percent, Some(2.));
    assert_eq!(r.hosts[0].usage.working_set, Some(100));
    assert_eq!(r.hosts[0].trend, [Some(4.), None, Some(0.)]);
    assert_eq!(r.hosts[0].peak, Some(4.));
    assert_eq!(r.coverage[0].cpu, 2);
    assert_eq!(r.coverage[0].memory, 2);
}

#[test]
fn event_lookup_uses_five_seconds_around_a_point_and_exact_bounds_for_a_range() {
    let p = TimeSpan { start: 80, end: 80 }.for_events();
    assert!(p.contains(75) && p.contains(85));
    assert!(!p.contains(74) && !p.contains(86));
    let r = TimeSpan { start: 20, end: 23 };
    assert_eq!(r.for_events(), r);
    assert!(!r.contains(19) && !r.contains(24));
}

#[test]
fn review_rejects_invalid_endpoints_and_disconnected_runs() {
    assert!(Review::new(Arc::from([]), 0).is_none());
    let f = |at| {
        Arc::new(Frame {
            at,
            ..Default::default()
        })
    };
    assert!(Review::new(Arc::from([f(5)]), 1).is_none());
    for last in [12, 21] {
        assert!(Review::new(Arc::from([f(13), f(last)]), 0).is_none());
    }
}

#[test]
fn history_restores_endpoints_and_direction_even_after_the_buffer_moves() {
    let frames: Vec<_> = (0..6)
        .map(|at| {
            Arc::new(Frame {
                at,
                ..Default::default()
            })
        })
        .collect();
    let mut r = Review::new(frames[..5].to_vec().into(), 4).unwrap();
    r.select(2, true);
    let mark = r.bookmark();
    let mut restored = mark.restore(frames[1..].to_vec().into()).unwrap();
    assert_eq!(restored.span(), TimeSpan { start: 2, end: 4 });
    restored.step(-1, true);
    assert_eq!(restored.span(), TimeSpan { start: 1, end: 4 });
    assert!(mark.restore(frames[3..].to_vec().into()).is_none());
}

#[test]
fn navigation_neither_pins_old_data_nor_reuses_a_different_frame_at_the_same_time() {
    let f = Arc::new(Frame::default());
    let holder = Arc::downgrade(&f);
    let mark = Review::new(Arc::from([f]), 0).unwrap().bookmark();
    assert!(holder.upgrade().is_none());
    assert!(
        mark.restore(Arc::from([Arc::new(Frame::default())]))
            .is_none()
    );
}

#[test]
fn a_large_wall_clock_jump_clears_the_ring_without_overflowing() {
    let mut samples = Default::default();
    for at in [i64::MIN, i64::MAX, i64::MIN] {
        winordo::usage::remember(
            &mut samples,
            Arc::new(Frame {
                at,
                ..Default::default()
            }),
        );
        assert_eq!(samples.len(), 1);
    }
}
