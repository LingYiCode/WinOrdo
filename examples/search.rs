//! Benchmarks the local index and the quick jump matcher separately from
//! Windows inventory reads, keyboard dispatch, list layout and presentation.
#[cfg(windows)]
fn main() {
    use std::{hint::black_box, time::Instant};
    use winordo::{
        analysis::{matches_query, search_event, search_service, search_task},
        interaction::QuickSearch,
        native,
    };

    fn measure(name: &str, rows: usize, terms: &[&str], mut run: impl FnMut(&str)) {
        let mut latencies = Vec::with_capacity(240);
        for i in 0..240 {
            let now = Instant::now();
            run(black_box(terms[i % terms.len()]));
            latencies.push(now.elapsed().as_secs_f64() * 1000.);
        }
        latencies.sort_by(f64::total_cmp);
        println!(
            "{name}, {rows} rows | p50 {:.3} ms | p95 {:.3} ms | max {:.3} ms",
            latencies[latencies.len() / 2],
            latencies[latencies.len() * 95 / 100],
            latencies.last().unwrap()
        );
    }

    let data = native::inventory();
    let rows = data
        .services
        .iter()
        .map(search_service)
        .chain(data.tasks.iter().map(search_task))
        .collect::<Vec<_>>();
    let terms = [
        "Windows",
        "任务",
        "update",
        "network service",
        "microsoft windows",
        "NoSuchEntry92818",
    ];
    assert!(!rows.is_empty(), "The Windows inventory is empty.");
    for repeat in [1, 10000_usize.div_ceil(rows.len())] {
        measure("List", rows.len() * repeat, &terms, |term| {
            let query = term.to_lowercase();
            let hits: Vec<usize> = rows
                .iter()
                .cycle()
                .take(rows.len() * repeat)
                .enumerate()
                .filter_map(|(i, s)| matches_query(s, &query).then_some(i))
                .collect();
            black_box(hits);
        });
    }
    let labels: Vec<_> = data
        .services
        .iter()
        .map(|s| (s.display.as_str(), s.name.as_str()))
        .chain(data.tasks.iter().map(|t| (t.name(), t.path.as_str())))
        .collect();
    let mut search = QuickSearch::default();
    measure("Jump with highlights", labels.len(), &terms, |term| {
        let results = search.rank(labels.iter().copied(), term, 48);
        for i in results {
            let (title, alias) = labels[i];
            black_box((search.highlights(title), search.highlights(alias)));
        }
    });
    if !data.events.is_empty() {
        let events: Vec<_> = data.events.iter().map(search_event).collect();
        let keywords = [
            "Windows",
            "update",
            "上次失败",
            "task",
            "107",
            "UnknownEvent486",
        ];
        let repeat = 2000_usize.div_ceil(events.len());
        let len = repeat * events.len();
        measure("Timeline, rebuild text", len, &keywords, |term| {
            let query = term.to_lowercase();
            let hits: Vec<_> = data
                .events
                .iter()
                .cycle()
                .take(len)
                .enumerate()
                .filter_map(|(i, e)| matches_query(&search_event(e), &query).then_some(i))
                .collect();
            black_box(hits);
        });
        measure("Timeline, indexed", len, &keywords, |term| {
            let query = term.to_lowercase();
            let hits: Vec<_> = events
                .iter()
                .cycle()
                .take(len)
                .enumerate()
                .filter_map(|(i, e)| matches_query(e, &query).then_some(i))
                .collect();
            black_box(hits);
        });
    }
}
#[cfg(not(windows))]
fn main() {
    eprintln!("The search benchmark requires a local Windows inventory.");
}
