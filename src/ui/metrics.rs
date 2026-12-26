//! Opt-in instrumentation for the isolated window test. This module, the
//! profiler and the file writer are absent from normal portable builds.
use gpui::Window;
use serde_json::json;
use std::{cell::RefCell, fs::File, path::Path, time::Instant};

pub(super) fn enabled() -> bool {
    std::env::var_os("WINORDO_FRAME_METRICS").as_deref() == Some(std::ffi::OsStr::new("1"))
}

#[derive(Default)]
struct Transitions {
    current: usize,
    completed: usize,
    frames: usize,
    between: usize,
    done: bool,
    previous: Option<Instant>,
    intervals_us: Vec<u128>,
}
thread_local! {
    static PAGES:RefCell<Transitions>=RefCell::default();
    static SETTINGS:RefCell<Transitions>=RefCell::default();
    static SETTINGS_KEYS:RefCell<Transitions>=RefCell::default();
    static GUIDE:RefCell<Transitions>=RefCell::default();
    static BRANCHES:RefCell<Transitions>=RefCell::default();
}

impl Transitions {
    fn sample(&mut self, start: bool, progress: f32) {
        if start {
            self.current += 1;
            self.done = false;
            self.previous = None;
        }
        if self.done || self.current == 0 {
            return;
        }
        self.frames += 1;
        let now = Instant::now();
        if let Some(prev) = self.previous.replace(now)
            && self.intervals_us.len() < 16384
        {
            self.intervals_us.push(now.duration_since(prev).as_micros());
        }
        if progress >= 1. {
            self.completed += 1;
            self.done = true;
        } else if progress > 0. {
            self.between += 1;
        }
    }

    fn intervals(&mut self) -> (usize, Option<f64>, Option<f64>) {
        let values = &mut self.intervals_us;
        values.sort_unstable();
        // Only consecutive frames in the same transition are timed.
        let quantile = |percent: usize| {
            let rank = (values.len() * percent).div_ceil(100usize);
            values
                .get(rank.saturating_sub(1))
                .map(|us| *us as f64 / 1000.)
        };
        (values.len(), quantile(50), quantile(95))
    }

    fn summary(&mut self) -> serde_json::Value {
        let (_, p50, p95) = self.intervals();
        json!({
            "Started":self.current,
            "Completed":self.completed,
            "Frames":self.frames,
            "IntermediateFrames":self.between,
            "IntervalP50Ms":p50,
            "IntervalP95Ms":p95,
        })
    }
}

pub(super) fn page(seq: usize, progress: f32) {
    PAGES.with_borrow_mut(|v| {
        v.sample(v.current != seq, progress);
        v.current = seq;
    });
}

pub(super) fn settings(seq: usize, progress: f32, keyboard: bool) {
    thread_local! {
        static PREVIOUS: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
    }
    let first = PREVIOUS.with(|previous| previous.replace(Some(seq)) != Some(seq));
    let channel = if keyboard { &SETTINGS_KEYS } else { &SETTINGS };
    channel.with_borrow_mut(|v| v.sample(first, progress));
}

pub(super) fn guide(first: bool, progress: f32) {
    GUIDE.with_borrow_mut(|v| v.sample(first, progress));
}

pub(super) fn branch(first: bool, progress: f32) {
    BRANCHES.with_borrow_mut(|v| v.sample(first, progress));
}

pub(super) fn report(window: &Window, dir: &Path) {
    if !enabled() {
        return;
    }
    let intervals = PAGES.with_borrow_mut(Transitions::intervals);
    let input = window.input_latency_snapshot();
    let frame = window.frame_duration_snapshot();
    let milliseconds = |n: u64| (n as f64 / 1000.).round() / 1000.;
    let report = json!({
        "Settings":SETTINGS.with_borrow_mut(Transitions::summary),
        "SettingsKeys":SETTINGS_KEYS.with_borrow_mut(Transitions::summary),
        "Guide":GUIDE.with_borrow_mut(Transitions::summary),
        "Branches":BRANCHES.with_borrow_mut(Transitions::summary),
        "PageChanges":PAGES.with_borrow(|v|v.current),
        "CompletedChanges":PAGES.with_borrow(|v|v.completed),
        "TransitionFrames":PAGES.with_borrow(|v|v.frames),
        "IntermediateFrames":PAGES.with_borrow(|v|v.between),
        "InputFrames": input.latency_histogram.len(),
        "MidDrawInputsDropped":input.mid_draw_events_dropped,
        "InputToPresentP50Ms":milliseconds(input.latency_histogram.value_at_quantile(0.50)),
        "InputToPresentP95Ms":milliseconds(input.latency_histogram.value_at_quantile(0.95)),
        "DrawFrames":frame.draw_duration_histogram.len(),
        "DrawP50Ms":milliseconds(frame.draw_duration_histogram.value_at_quantile(0.50)),
        "DrawP95Ms":milliseconds(frame.draw_duration_histogram.value_at_quantile(0.95)),
        "DirtyToPresentP95Ms":milliseconds(frame.dirty_to_present_histogram.value_at_quantile(0.95)),
        "TransitionIntervals":intervals.0,
        "TransitionIntervalP50Ms":intervals.1,
        "TransitionIntervalP95Ms":intervals.2,
    });
    if let Ok(file) = File::create_new(dir.join("frame-metrics.json")) {
        let _ = serde_json::to_writer(file, &report);
    }
}
