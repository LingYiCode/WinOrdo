//! A selection holds the samples visible at pointer-down. A background poll or
//! a full ring buffer must not move an endpoint under the user's pointer.
use super::{Frame, Host, Measure};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimeSpan {
    pub start: i64,
    pub end: i64,
}

impl TimeSpan {
    pub fn contains(self, at: i64) -> bool {
        (self.start..=self.end).contains(&at)
    }

    /// Window events and log entries are not synchronized with the sampler.
    /// The UI shows the exact bounds, including this margin for a single point.
    pub fn for_events(self) -> Self {
        if self.start == self.end {
            Self {
                start: self.start.saturating_sub(5),
                end: self.end.saturating_add(5),
            }
        } else {
            self
        }
    }
}

#[derive(Debug, Clone)]
pub struct Review {
    frames: Arc<[Arc<Frame>]>,
    anchor: usize,
    cursor: usize,
}

/// Back/forward history must never keep old process samples alive. Weak
/// identities also prevent a later sample at the same wall time from matching.
pub struct ReviewMark {
    anchor: Weak<Frame>,
    cursor: Weak<Frame>,
}

impl ReviewMark {
    pub fn restore(&self, frames: Arc<[Arc<Frame>]>) -> Option<Review> {
        let find = |mark: &Weak<Frame>| {
            frames
                .iter()
                .position(|frame| std::ptr::eq(Arc::as_ptr(frame), mark.as_ptr()))
        };
        let anchor = find(&self.anchor)?;
        let cursor = find(&self.cursor)?;
        let mut restored = Review::new(frames, anchor)?;
        restored.select(cursor, true);
        Some(restored)
    }
}

impl Review {
    pub fn bookmark(&self) -> ReviewMark {
        ReviewMark {
            anchor: Arc::downgrade(&self.frames[self.anchor]),
            cursor: Arc::downgrade(&self.frames[self.cursor]),
        }
    }

    /// Accept a single contiguous run. Never draw a line across sleep or a
    /// backwards clock adjustment, including when called outside the sampler.
    pub fn new(frames: Arc<[Arc<Frame>]>, index: usize) -> Option<Self> {
        if index >= frames.len()
            || frames
                .windows(2)
                .any(|p| !(0..=7).contains(&p[1].at.saturating_sub(p[0].at)))
        {
            return None;
        }
        Some(Self {
            frames,
            anchor: index,
            cursor: index,
        })
    }

    pub fn series(&self) -> Arc<[Arc<Frame>]> {
        self.frames.clone()
    }

    pub fn indices(&self) -> (usize, usize) {
        (self.anchor.min(self.cursor), self.anchor.max(self.cursor))
    }

    pub fn span(&self) -> TimeSpan {
        let (a, b) = self.indices();
        TimeSpan {
            start: self.frames[a].at,
            end: self.frames[b].at,
        }
    }

    pub fn select(&mut self, index: usize, extend: bool) -> bool {
        let previous = (self.anchor, self.cursor);
        self.cursor = index.min(self.frames.len() - 1);
        if !extend {
            self.anchor = self.cursor;
        }
        previous != (self.anchor, self.cursor)
    }

    pub fn step(&mut self, by: isize, extend: bool) -> bool {
        let (lo, hi) = self.indices();
        let from = if extend {
            self.cursor
        } else if by < 0 {
            lo
        } else {
            hi
        };
        self.select(from.saturating_add_signed(by), extend)
    }

    pub fn all(&mut self) {
        self.anchor = 0;
        self.cursor = self.frames.len() - 1;
    }

    pub fn selected(&self) -> &[Arc<Frame>] {
        let (a, b) = self.indices();
        &self.frames[a..=b]
    }

    pub fn peak(&self, memory: bool) -> Option<usize> {
        self.peak_for(if memory {
            Measure::ServiceMemory
        } else {
            Measure::ServiceCpu
        })
    }

    /// Aggregate the totals at each instant. Adding per-host averages would
    /// double-count processes that started and stopped within the selection.
    pub fn mean(&self, measure: Measure) -> Option<f64> {
        let mut count = 0;
        let mut total = 0.;
        for value in self.selected().iter().filter_map(|f| measure.value(f)) {
            count += 1;
            total += value;
        }
        (count > 0).then(|| total / f64::from(count))
    }

    pub fn peak_for(&self, measure: Measure) -> Option<usize> {
        let (from, _) = self.indices();
        self.selected()
            .iter()
            .enumerate()
            .filter_map(|(i, f)| Some((i + from, measure.value(f)?)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    }

    /// A row represents a process instance with the exact same service
    /// membership. A stopped host remains visible. No missing reading is a zero.
    pub fn summarize(&self) -> Report {
        let selected = self.selected();
        let mut indices = HashMap::new();
        let mut rows = Vec::new();
        let mut unknown = 0;
        for (i, frame) in selected.iter().enumerate() {
            for host in &frame.hosts {
                let Some(birth) = host.usage.birth else {
                    unknown += 1;
                    continue;
                };
                let key = (host.pid, birth, &host.group.services);
                let index = *indices.entry(key).or_insert_with(|| {
                    rows.push(Accumulator::new(host, selected.len()));
                    rows.len() - 1
                });
                rows[index].add(i, host, frame.at);
            }
        }
        let (hosts, coverage) = rows.into_iter().map(Accumulator::finish).unzip();
        Report {
            hosts,
            coverage,
            unknown,
        }
    }
}

/// Per-row means have different denominators. They may be ranked, never
/// summed to obtain a system total.
#[derive(Debug)]
pub struct Report {
    pub hosts: Vec<Host>,
    pub coverage: Vec<Coverage>,
    /// Number of host observations for which process identity was unavailable.
    pub unknown: usize,
}

#[derive(Debug, Default)]
pub struct Coverage {
    pub cpu: usize,
    pub memory: usize,
    pub cpu_peak_at: Option<i64>,
    pub memory_peak: Option<(u64, i64)>,
}

struct Accumulator {
    host: Host,
    coverage: Coverage,
    cpu: f64,
    memory: u128,
}

impl Accumulator {
    fn new(h: &Host, len: usize) -> Self {
        Self {
            host: Host {
                pid: h.pid,
                usage: h.usage.clone(),
                group: h.group.clone(),
                trend: vec![None; len].into(),
                peak: None,
            },
            coverage: Coverage::default(),
            cpu: 0.,
            memory: 0,
        }
    }

    fn add(&mut self, i: usize, h: &Host, at: i64) {
        if self.host.usage.image.is_none() && h.usage.image.is_some() {
            self.host.usage.image.clone_from(&h.usage.image);
            self.host.group = h.group.clone();
        }
        if let Some(cpu) = h.usage.cpu_percent {
            self.coverage.cpu += 1;
            self.cpu += f64::from(cpu);
            self.host.trend[i] = Some(cpu);
            if self.host.peak.is_none_or(|peak| cpu >= peak) {
                self.host.peak = Some(cpu);
                self.coverage.cpu_peak_at = Some(at);
            }
        }
        if let Some(bytes) = h.usage.working_set {
            self.coverage.memory += 1;
            self.memory += u128::from(bytes);
            if self
                .coverage
                .memory_peak
                .is_none_or(|(peak, _)| bytes >= peak)
            {
                self.coverage.memory_peak = Some((bytes, at));
            }
        }
    }

    fn finish(mut self) -> (Host, Coverage) {
        let seen = &self.coverage;
        self.host.usage.cpu_percent = (seen.cpu > 0).then(|| (self.cpu / seen.cpu as f64) as f32);
        self.host.usage.working_set =
            (seen.memory > 0).then(|| (self.memory / seen.memory as u128) as u64);
        (self.host, self.coverage)
    }
}
