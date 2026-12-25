//! Process-level service usage. Every row is one host, regardless of how
//! many services share it. All text indexing runs on the polling worker.
mod review;
use crate::{
    analysis::matches_query,
    model::{Resource, Resources, Service},
};
pub use review::{Coverage, Report, Review, ReviewMark, TimeSpan};
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap, VecDeque},
    sync::Arc,
};

pub const POINTS: usize = 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Field {
    Process,
    Pid,
    Cpu,
    #[default]
    Memory,
    Trend,
    Count,
    Services,
}

#[derive(Clone, Debug)]
pub struct Host {
    pub pid: u32,
    pub usage: Resource,
    pub group: Arc<Group>,
    pub trend: VecDeque<Option<f32>>,
    pub peak: Option<f32>,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub services: Vec<String>,
    pub names: String,
    process_key: Option<String>,
    names_key: String,
    search: String,
}

impl Host {
    pub fn matches(&self, query: &str) -> bool {
        matches_query(&self.group.search, query)
    }

    pub fn process(&self) -> Option<&str> {
        self.usage
            .image
            .as_deref()?
            .rsplit(['\\', '/'])
            .next()
            .filter(|s| !s.is_empty())
    }

    pub fn has_service(&self, name: &str) -> bool {
        self.group
            .services
            .iter()
            .any(|v| v.eq_ignore_ascii_case(name))
    }

    pub fn compare(&self, b: &Self, field: Field, descending: bool) -> Ordering {
        let order = match field {
            Field::Pid => maybe(Some(self.pid), Some(b.pid), descending),
            Field::Cpu => maybe(self.usage.cpu_percent, b.usage.cpu_percent, descending),
            Field::Memory => maybe(self.usage.working_set, b.usage.working_set, descending),
            Field::Count => maybe(
                Some(self.group.services.len()),
                Some(b.group.services.len()),
                descending,
            ),
            Field::Process => maybe(
                self.group.process_key.as_ref(),
                b.group.process_key.as_ref(),
                descending,
            ),
            Field::Services => maybe(
                Some(&self.group.names_key),
                Some(&b.group.names_key),
                descending,
            ),
            Field::Trend => maybe(self.peak, b.peak, descending),
        };
        order.then_with(|| self.pid.cmp(&b.pid))
    }
}

fn maybe<T: PartialOrd>(a: Option<T>, b: Option<T>, descending: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => {
            let order = a.partial_cmp(&b).unwrap_or(Ordering::Equal);
            if descending { order.reverse() } else { order }
        }
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (None, None) => Ordering::Equal,
    }
}

#[derive(Debug, Default)]
pub struct Frame {
    pub at: i64,
    /// Whole-machine busy time over the same interval as the process readings.
    /// Always stays with this sample, including in a paused table.
    pub system_cpu: Option<f32>,
    pub hosts: Vec<Host>,
    pub totals: Summary,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Measure {
    SystemCpu,
    #[default]
    ServiceCpu,
    ServiceMemory,
}

impl Measure {
    /// CPU values are shares of machine capacity. Memory is in MiB.
    pub fn value(self, frame: &Frame) -> Option<f64> {
        match self {
            Self::SystemCpu => frame.system_cpu.map(f64::from),
            Self::ServiceCpu => frame.totals.cpu.map(f64::from),
            Self::ServiceMemory => frame.totals.memory.map(|n| n as f64 / 1_048_576.),
        }
    }
}

/// Aggregate over process rows, never per-service values. Empty or
/// unreadable columns have no total, distinct from a measured zero.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct Summary {
    pub cpu: Option<f32>,
    pub memory: Option<u64>,
    pub unavailable: usize,
    pub shared: usize,
    pub max_cpu: f32,
    pub max_memory: u64,
}

impl Summary {
    pub fn for_rows(hosts: &[Host], rows: &[usize]) -> Self {
        let mut totals = Self::default();
        for host in rows.iter().filter_map(|&i| hosts.get(i)) {
            totals.add(&host.usage, host.group.services.len() > 1);
        }
        totals
    }

    fn add(&mut self, usage: &Resource, shared: bool) {
        self.shared += usize::from(shared);
        self.unavailable += usize::from(usage.working_set.is_none() && usage.cpu_percent.is_none());
        if let Some(cpu) = usage.cpu_percent {
            *self.cpu.get_or_insert(0.) += cpu;
            self.max_cpu = self.max_cpu.max(cpu);
        }
        if let Some(mem) = usage.working_set {
            self.memory = Some(self.memory.unwrap_or_default().saturating_add(mem));
            self.max_memory = self.max_memory.max(mem);
        }
    }
}

impl Frame {
    pub fn host(&self, pid: u32) -> Option<&Host> {
        self.hosts
            .binary_search_by_key(&pid, |h| h.pid)
            .ok()
            .map(|i| &self.hosts[i])
    }

    /// A PID from a one-off CPU check can already refer to another process.
    pub fn host_instance(&self, pid: u32, birth: u64) -> Option<&Host> {
        self.host(pid)
            .filter(|host| host.usage.birth == Some(birth))
    }

    /// The service list and process samples refresh independently. Do not link
    /// to a new process that reused the number from an older inventory.
    pub fn service_host(&self, pid: u32, service: &str) -> Option<&Host> {
        self.host(pid).filter(|h| h.has_service(service))
    }

    pub fn summarize(&self, rows: &[usize]) -> Summary {
        Summary::for_rows(&self.hosts, rows)
    }

    pub fn filter(&self, query: &str) -> Vec<usize> {
        self.hosts
            .iter()
            .enumerate()
            .filter_map(|(i, h)| h.matches(query).then_some(i))
            .collect()
    }
}

#[derive(Default)]
pub struct History {
    series: HashMap<(u32, u64), VecDeque<Option<f32>>>,
    groups: HashMap<u32, Arc<Group>>,
    last_at: Option<i64>,
}

impl History {
    /// The most recent 20 polls form a minute at the 3-second interval.
    /// Starting after a long gap or with a new process resets its curve.
    pub fn capture(&mut self, at: i64, services: &[Service], mut samples: Resources) -> Frame {
        if self
            .last_at
            .is_some_and(|last| !(0..=7).contains(&(at - last)))
        {
            self.series.clear();
        }
        self.last_at = Some(at);
        let mut members: BTreeMap<u32, Vec<&Service>> = BTreeMap::new();
        for s in services {
            if let Some(pid) = s.pid.filter(|p| *p != 0) {
                members.entry(pid).or_default().push(s);
            }
        }
        let mut frame = Frame {
            at,
            ..Default::default()
        };
        let mut next = HashMap::new();
        let mut groups = HashMap::new();
        for (pid, group) in members {
            let usage = samples.remove(&pid).unwrap_or_default();
            let key = usage.birth.map(|t| (pid, t));
            let mut trend = key.and_then(|k| self.series.remove(&k)).unwrap_or_default();
            if trend.len() >= POINTS {
                trend.pop_front();
            }
            trend.push_back(usage.cpu_percent);
            if let Some(k) = key {
                next.insert(k, trend.clone());
            }
            let peak = trend.iter().flatten().copied().reduce(f32::max);
            let mut services: Vec<_> = group.iter().map(|s| s.name.clone()).collect();
            services.sort_unstable();
            services.dedup();
            let names = services.join(", ");
            let mut search = format!(
                "pid {pid} {} {names}",
                usage.image.as_deref().unwrap_or_default()
            );
            for svc in group {
                search.push(' ');
                search.push_str(&svc.display);
            }
            frame.totals.add(&usage, services.len() > 1);
            let search = search.to_lowercase();
            let group = self
                .groups
                .remove(&pid)
                .filter(|old| old.search == search && old.services == services)
                .unwrap_or_else(|| {
                    Arc::new(Group {
                        process_key: usage
                            .image
                            .as_deref()
                            .and_then(|s| s.rsplit(['\\', '/']).next())
                            .map(str::to_lowercase),
                        names_key: names.to_lowercase(),
                        services,
                        names,
                        search,
                    })
                });
            groups.insert(pid, group.clone());
            frame.hosts.push(Host {
                pid,
                usage,
                group,
                trend,
                peak,
            });
        }
        self.series = next;
        self.groups = groups;
        frame
    }
}

/// Keep a bounded timeline of immutable frames. Profiles shared between polls
/// avoid copying process names and service descriptions into every frame.
pub fn remember(samples: &mut VecDeque<Arc<Frame>>, frame: Arc<Frame>) {
    if samples
        .back()
        .is_some_and(|last| !(0..=7).contains(&frame.at.saturating_sub(last.at)))
    {
        samples.clear();
    }
    let mut rows = frame.hosts.len() + samples.iter().map(|s| s.hosts.len()).sum::<usize>();
    while samples.len() >= 60 || rows > 12_000 {
        let Some(expired) = samples.pop_front() else {
            break;
        };
        rows -= expired.hosts.len();
    }
    samples.push_back(frame);
}
