//! Link evidence conservatively. Event timestamps have one-second precision.
//! A window's owner can be a terminal host and need not be the process which
//! requested that window. Even a path and PID match is not a causal verdict.
use crate::model::{Event, Inventory, Target};
use std::cmp::Reverse;
use std::collections::HashMap;

pub const MAX_VISIBLE_MS: u32 = 5_000;
pub const NEAR_SECONDS: u64 = 5;
pub const MAX_FLASHES: usize = 100;
const MAX_OPEN: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Owner {
    pub pid: u32,
    pub image: Option<String>,
    pub console: bool,
}

impl Owner {
    pub fn display_name(&self) -> Option<&str> {
        self.image
            .as_deref()?
            .rsplit(['\\', '/'])
            .next()
            .filter(|s| !s.is_empty())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flash {
    pub at_ms: i64,
    pub elapsed_ms: u32,
    pub owner: Owner,
}

#[derive(Default)]
pub struct Pairs {
    open: HashMap<usize, (u32, i64, Owner)>,
}

impl Pairs {
    /// WinEvent timestamps are 32-bit milliseconds since boot. Wrapping
    /// subtraction also works across the 49.7-day GetTickCount boundary.
    pub fn show(&mut self, hwnd: usize, tick: u32, at_ms: i64, owner: Owner) {
        self.open
            .retain(|_, (start, _, _)| tick.wrapping_sub(*start) <= MAX_VISIBLE_MS);
        if let Some((_, _, old)) = self.open.get(&hwnd)
            && old.pid == owner.pid
        {
            return;
        }
        if self.open.len() < MAX_OPEN || self.open.contains_key(&hwnd) {
            self.open.insert(hwnd, (tick, at_ms, owner));
        }
    }

    pub fn close(&mut self, hwnd: usize, tick: u32) -> Option<Flash> {
        let (start, at_ms, owner) = self.open.remove(&hwnd)?;
        let elapsed_ms = tick.wrapping_sub(start);
        (elapsed_ms <= MAX_VISIBLE_MS).then_some(Flash {
            at_ms,
            elapsed_ms,
            owner,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Evidence {
    TimeOnly,
    ConfiguredPath,
    LoggedPath,
    ProcessId,
    ProcessAndPath,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Candidate {
    /// An index into Inventory.events. Kept only for this inventory generation.
    pub event: usize,
    pub evidence: Evidence,
}

fn absolute(value: &str) -> Option<String> {
    let path = value.trim().trim_matches('"').replace('/', r"\");
    let raw = path.as_bytes();
    (raw.len() > 3 && raw[0].is_ascii_alphabetic() && &raw[1..3] == b":\\" && !path.contains('%'))
        .then(|| path.to_lowercase())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    Service(usize),
    Task(usize),
}

/// Built on the inventory worker. Event numbers are valid only for that
/// inventory. Reuse the same instance grouping for filtering and displaying
/// evidence so a frame never needs to rescan a full task or event list.
#[derive(Default)]
pub struct EventIndex {
    targets: Vec<Option<Link>>,
    runs: Vec<Option<usize>>,
    groups: Vec<Run>,
}

#[derive(Default)]
struct Run {
    rows: Vec<usize>,
    logged_image: bool,
}

impl EventIndex {
    pub fn build(data: &Inventory) -> Self {
        let services: HashMap<_, _> = data
            .services
            .iter()
            .enumerate()
            .map(|(i, s)| (s.name.to_lowercase(), Link::Service(i)))
            .collect();
        let tasks: HashMap<_, _> = data
            .tasks
            .iter()
            .enumerate()
            .map(|(i, t)| (t.path.to_lowercase(), Link::Task(i)))
            .collect();
        let mut index = Self::default();
        let mut runs = HashMap::new();
        for (i, e) in data.events.iter().enumerate() {
            let link = e
                .target
                .as_ref()
                .and_then(|t| match t {
                    Target::Task(path) => tasks.get(&path.to_lowercase()),
                    Target::Service(name) => services.get(&name.to_lowercase()),
                })
                .copied();
            index.targets.push(link);
            let group = e.run_key().map(|key| {
                let j = *runs.entry(key).or_insert_with(|| {
                    index.groups.push(Run::default());
                    index.groups.len() - 1
                });
                let group = &mut index.groups[j];
                group.rows.push(i);
                group.logged_image |= e.image.as_deref().and_then(absolute).is_some();
                j
            });
            index.runs.push(group);
        }
        for group in &mut index.groups {
            group
                .rows
                .sort_unstable_by_key(|&i| (data.events[i].at, data.events[i].record_id));
        }
        index
    }

    pub fn link(&self, event: usize) -> Option<Link> {
        self.targets.get(event).copied().flatten()
    }

    fn group(&self, event: usize) -> Option<&Run> {
        self.groups.get(self.runs.get(event).copied().flatten()?)
    }

    pub fn related(&self, event: usize) -> &[usize] {
        self.group(event).map_or(&[], |r| r.rows.as_slice())
    }

    /// A multi-action task can start more than one program. Show the exact
    /// matched launch record before falling back to another action of the run.
    pub fn program<'a>(&self, data: &'a Inventory, event: usize) -> Option<&'a Event> {
        std::iter::once(event)
            .chain(self.related(event).iter().copied())
            .filter_map(|i| data.events.get(i))
            .find(|e| e.image.is_some() || e.process_id.is_some())
    }

    fn compare(&self, data: &Inventory, i: usize, owner: &Owner, actual: Option<&str>) -> Evidence {
        let event = &data.events[i];
        let recorded = event.image.as_deref().and_then(absolute);
        let process = event.task_log
            && event.event_id == 129
            && event.process_id == Some(owner.pid)
            && owner.pid != 0;
        if let (Some(logged), Some(observed)) = (recorded.as_deref(), actual) {
            return if logged != observed {
                // A reused PID cannot outweigh conflicting image paths.
                Evidence::TimeOnly
            } else if process {
                Evidence::ProcessAndPath
            } else {
                Evidence::LoggedPath
            };
        }
        if process {
            return Evidence::ProcessId;
        }
        let Some(observed) = actual else {
            return Evidence::TimeOnly;
        };
        // An edited configuration must not outweigh the historical program
        // recorded for another event of this same execution.
        if self.group(i).is_some_and(|run| run.logged_image) {
            return Evidence::TimeOnly;
        }
        let same = |path: &str| absolute(path).as_deref() == Some(observed);
        let configured = match self.link(i) {
            Some(Link::Task(j)) => data
                .tasks
                .get(j)
                .is_some_and(|t| t.actions.iter().any(|a| a.kind == "Exec" && same(&a.path))),
            Some(Link::Service(j)) => data.services.get(j).is_some_and(|s| same(&s.file)),
            None => false,
        };
        if configured {
            Evidence::ConfiguredPath
        } else {
            Evidence::TimeOnly
        }
    }

    /// Results are sorted by direct evidence, distance and recency. Multiple
    /// records collapse only with the same task path AND scheduler instance.
    /// With no observed window the user is reviewing history, never a detected flash.
    pub fn candidates(
        &self,
        data: &Inventory,
        flash: Option<&Flash>,
        since: i64,
    ) -> Vec<Candidate> {
        let image = flash
            .and_then(|f| f.owner.image.as_deref())
            .and_then(absolute);
        let center = flash
            .map(|f| f.at_ms.div_euclid(1000))
            .unwrap_or(data.collected_at);
        let mut rows: Vec<_> = data
            .events
            .iter()
            .enumerate()
            .filter_map(|(event, e)| {
                let evidence = if let Some(flash) = flash {
                    if e.at.abs_diff(center) > NEAR_SECONDS {
                        return None;
                    }
                    self.compare(data, event, &flash.owner, image.as_deref())
                } else if e.at < since || e.at > center {
                    return None;
                } else {
                    Evidence::TimeOnly
                };
                Some(Candidate { event, evidence })
            })
            .collect();
        rows.sort_by_key(|r| {
            let e = &data.events[r.event];
            (
                Reverse(r.evidence),
                e.at.abs_diff(center),
                Reverse((e.at, e.record_id)),
            )
        });
        let mut seen = std::collections::HashSet::new();
        rows.retain(|r| {
            self.runs
                .get(r.event)
                .copied()
                .flatten()
                .is_none_or(|key| seen.insert(key))
        });
        rows
    }
}
