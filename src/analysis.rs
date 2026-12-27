use crate::{model::*, task_xml};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

#[derive(Default, Debug)]
pub struct Stats {
    pub running: usize,
    pub stopped: usize,
    pub disabled: usize,
    pub succeeded: usize,
    pub failed: usize,
}

impl Stats {
    pub fn collect(data: &Inventory) -> Self {
        let mut stats = Self::default();
        for s in &data.services {
            stats.running += usize::from(s.state == State::Running);
            stats.stopped += usize::from(s.state == State::Stopped);
            stats.disabled += usize::from(s.startup == Some(Startup::Disabled));
        }
        for t in &data.tasks {
            match t.outcome() {
                Outcome::Success => stats.succeeded += 1,
                Outcome::Failure => stats.failed += 1,
                Outcome::Unknown => {}
            }
        }
        stats
    }
    pub fn success_rate(&self) -> Option<f32> {
        let n = self.succeeded + self.failed;
        (n != 0).then(|| self.succeeded as f32 * 100.0 / n as f32)
    }
}

/// Edges point from the consumer to its prerequisites. A Windows load-order
/// group (+name) is a set of possible dependencies, not an individual service.
#[derive(Default)]
pub struct Graph {
    pub needs: HashMap<String, Vec<String>>,
    pub users: HashMap<String, Vec<String>>,
    pub incomplete: bool,
}

impl Graph {
    pub fn build(services: &[Service]) -> Self {
        Self::with_support(services, &[])
    }

    pub fn with_support(services: &[Service], supporting: &[Service]) -> Self {
        let mut graph = Self::default();
        let mut groups: HashMap<String, Vec<String>> = HashMap::new();
        let mut names = HashMap::new();
        for s in services.iter().chain(supporting) {
            names.insert(s.name.to_lowercase(), s.name.clone());
            if !s.group.is_empty() {
                groups
                    .entry(s.group.to_lowercase())
                    .or_default()
                    .push(s.name.clone());
            }
            graph.incomplete |= s.config_error.is_some();
        }
        for s in services.iter().chain(supporting) {
            let mut needs = BTreeSet::new();
            for d in &s.dependencies {
                if let Some(group) = d.strip_prefix('+') {
                    graph.incomplete = true;
                    if let Some(members) = groups.get(&group.to_lowercase()) {
                        needs.extend(members.iter().filter(|n| **n != s.name).cloned());
                    }
                } else {
                    let key = names.get(&d.to_lowercase());
                    graph.incomplete |= key.is_none();
                    needs.insert(key.unwrap_or(d).clone());
                }
            }
            for d in &needs {
                graph
                    .users
                    .entry(d.clone())
                    .or_default()
                    .push(s.name.clone());
            }
            graph
                .needs
                .insert(s.name.clone(), needs.into_iter().collect());
        }
        graph
    }

    pub fn neighbours(&self, name: &str, reverse: bool) -> &[String] {
        let edges = if reverse { &self.users } else { &self.needs };
        edges.get(name).map(Vec::as_slice).unwrap_or_default()
    }

    pub fn levels(&self, root: &str, reverse: bool, depth: usize) -> Vec<Vec<String>> {
        let mut queue = VecDeque::from([(root.to_owned(), 0)]);
        let mut seen = HashSet::from([root.to_owned()]);
        let mut levels: Vec<Vec<String>> = vec![];
        while let Some((node, level)) = queue.pop_front() {
            if level == levels.len() {
                levels.push(vec![]);
            }
            if level < depth {
                for n in self.neighbours(&node, reverse) {
                    if seen.insert(n.clone()) {
                        queue.push_back((n.clone(), level + 1));
                    }
                }
            }
            levels[level].push(node);
        }
        levels
    }

    pub fn impact(&self, root: &str) -> Vec<String> {
        self.levels(root, true, usize::MAX)
            .into_iter()
            .skip(1)
            .flatten()
            .collect()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Issue {
    MissingFile(String),
    ServiceFailure {
        at: i64,
        event_id: u32,
        count: usize,
    },
    Duplicate(String),
    Frequent(usize),
    ThirdPartyAuto,
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub target: Target,
    pub issue: Issue,
}

pub fn findings(data: &Inventory) -> Vec<Finding> {
    let mut out = vec![];
    let mut failures = HashMap::new();
    for event in &data.events {
        if let Some(Target::Service(name)) = &event.target
            && !event.task_log
            && event.kind == EventKind::Failed
            && (0..86400).contains(&(data.collected_at - event.at))
        {
            let entry =
                failures
                    .entry(name.to_lowercase())
                    .or_insert((event.at, event.event_id, 0));
            entry.2 += 1;
            if event.at > entry.0 {
                (entry.0, entry.1) = (event.at, event.event_id);
            }
        }
    }
    for service in &data.services {
        let target = Target::Service(service.name.clone());
        if let Some(&(at, event_id, count)) = failures.get(&service.name.to_lowercase()) {
            out.push(Finding {
                target: target.clone(),
                issue: Issue::ServiceFailure {
                    at,
                    event_id,
                    count,
                },
            });
        }
        if service.availability == Availability::Missing {
            out.push(Finding {
                target,
                issue: Issue::MissingFile(service.file.clone()),
            });
        } else if service.origin == Origin::ThirdParty
            && matches!(service.startup, Some(Startup::Automatic | Startup::Delayed))
        {
            out.push(Finding {
                target,
                issue: Issue::ThirdPartyAuto,
            });
        }
    }
    let mut fingerprints = HashMap::new();
    let mut counts = HashMap::new();
    for e in &data.events {
        if let Some(Target::Task(name)) = &e.target
            && e.kind == EventKind::Started
            && (0..3600).contains(&(data.collected_at - e.at))
        {
            *counts.entry(name.to_lowercase()).or_insert(0usize) += 1;
        }
    }
    for task in &data.tasks {
        let target = Target::Task(task.path.clone());
        for action in &task.actions {
            if action.availability == Availability::Missing {
                out.push(Finding {
                    target: target.clone(),
                    issue: Issue::MissingFile(action.path.clone()),
                });
            }
        }
        if !task.triggers.is_empty()
            && let Some(key) = task
                .xml
                .as_deref()
                .and_then(|xml| task_xml::fingerprint(xml, false))
        {
            let original = fingerprints.entry(key).or_insert(&task.path);
            if **original != task.path {
                out.push(Finding {
                    target: target.clone(),
                    issue: Issue::Duplicate((*original).clone()),
                });
            }
        }
        if let Some(&n) = counts.get(&task.path.to_lowercase())
            && n >= 12
        {
            out.push(Finding {
                target,
                issue: Issue::Frequent(n),
            });
        }
    }
    out.sort_by_key(|a| match a.issue {
        Issue::MissingFile(_) => 0,
        Issue::ServiceFailure { .. } => 0,
        Issue::Frequent(_) => 1,
        Issue::Duplicate(_) => 2,
        Issue::ThirdPartyAuto => 3,
    });
    out
}

/// Timing alone does not establish causality. Only correlate task events for
/// the same task path and scheduler instance, in record order.
pub fn related_run<'a>(events: &'a [Event], selected: &Event) -> Vec<&'a Event> {
    let Some(key) = selected.run_key() else {
        return vec![];
    };
    let mut rows: Vec<_> = events
        .iter()
        .filter(|e| e.run_key().as_ref() == Some(&key))
        .collect();
    rows.sort_unstable_by_key(|e| (e.at, e.record_id));
    rows
}

/// Prefer actual start events. A last-run timestamp is only a fallback and
/// does not imply success or that we observed every preceding execution.
pub fn calendar(data: &Inventory, planned: &[Occurrence], start: i64, end: i64) -> Vec<Occurrence> {
    let mut rows = BTreeMap::new();
    let inside = |t: i64| (start..end).contains(&t);
    let failed: HashSet<_> = data
        .events
        .iter()
        .filter(|e| e.kind == EventKind::Failed)
        .filter_map(Event::run_key)
        .collect();
    for e in &data.events {
        if let Some(Target::Task(path)) = &e.target
            && e.kind == EventKind::Started
            && inside(e.at)
        {
            rows.insert(
                (e.at, path.to_lowercase()),
                Occurrence {
                    at: e.at,
                    path: path.clone(),
                    planned: false,
                    failed: e.run_key().is_some_and(|key| failed.contains(&key)),
                },
            );
        }
    }
    for t in &data.tasks {
        if let Some(at) = t.last.filter(|&x| inside(x)) {
            let row = rows
                .entry((at, t.path.to_lowercase()))
                .or_insert_with(|| Occurrence {
                    at,
                    path: t.path.clone(),
                    planned: false,
                    failed: t.outcome() == Outcome::Failure,
                });
            row.failed |= t.outcome() == Outcome::Failure;
        }
        if t.enabled == Some(true)
            && let Some(at) = t.next.filter(|&x| inside(x) && x > data.collected_at)
        {
            rows.entry((at, t.path.to_lowercase()))
                .or_insert(Occurrence {
                    at,
                    path: t.path.clone(),
                    planned: true,
                    failed: false,
                });
        }
    }
    for o in planned
        .iter()
        .filter(|o| inside(o.at) && o.at > data.collected_at)
    {
        rows.entry((o.at, o.path.to_lowercase()))
            .or_insert_with(|| o.clone());
    }
    rows.into_values().collect()
}

/// Coincident start minutes are possible contention, not proof of a conflict.
pub fn conflicts(rows: &[Occurrence]) -> BTreeSet<i64> {
    let mut minutes: BTreeMap<i64, HashSet<String>> = BTreeMap::new();
    for o in rows {
        minutes
            .entry(o.at.div_euclid(60))
            .or_default()
            .insert(o.path.to_lowercase());
    }
    minutes
        .into_iter()
        .filter(|(_, paths)| paths.len() > 1)
        .map(|(ts, _)| ts)
        .collect()
}

pub fn matches_query(haystack: &str, query: &str) -> bool {
    query.split_whitespace().all(|word| haystack.contains(word))
}

pub fn search_service(s: &Service) -> String {
    let mut haystack = [
        &s.name,
        &s.display,
        &s.description,
        &s.command,
        &s.vendor,
        &s.account,
        &s.file,
    ]
    .map(String::as_str)
    .join(" ")
    .to_lowercase();
    if let Some(pid) = s.pid {
        use std::fmt::Write;
        let _ = write!(&mut haystack, " pid {pid}");
    }
    haystack
}

pub fn search_task(t: &Task) -> String {
    let mut text = format!("{} {} {} {}", t.path, t.description, t.author, t.principal);
    for a in &t.actions {
        text.push_str(&format!(" {} {} {}", a.kind, a.path, a.args));
    }
    for trigger in &t.triggers {
        text.push_str(&format!(" {} {}", trigger.kind, trigger.schedule));
    }
    text.to_lowercase()
}

/// A chart column and its corresponding timeline filter share the same
/// half-open interval, even when daylight saving time repeats a local hour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ActivityHour {
    pub start: i64,
    pub total: usize,
    pub failed: usize,
}

impl ActivityHour {
    pub fn contains(&self, at: i64) -> bool {
        (0..3600).contains(&at.saturating_sub(self.start))
    }
}

pub fn hourly_activity(events: &[Event], collected_at: i64) -> [ActivityHour; 24] {
    use chrono::Timelike;
    let into_hour = local_time(collected_at)
        .map(|t| t.minute() * 60 + t.second())
        .unwrap_or_default();
    let first = collected_at.saturating_sub(23 * 3600 + into_hour as i64);
    let mut hours = std::array::from_fn(|i| ActivityHour {
        start: first.saturating_add(i as i64 * 3600),
        ..Default::default()
    });
    for event in events {
        let index = event.at.saturating_sub(first).div_euclid(3600);
        if event.at <= collected_at && (0..24).contains(&index) {
            let hour = &mut hours[index as usize];
            hour.total += 1;
            hour.failed += usize::from(event.kind == EventKind::Failed);
        }
    }
    hours
}

pub fn event_titles(event: &Event) -> (&'static str, &'static str) {
    if event.event_id == 0 {
        return if event.kind == EventKind::Failed {
            ("上次失败", "Last run failed")
        } else {
            ("上次运行", "Last run")
        };
    }
    match event.kind {
        EventKind::Triggered => match event.event_id {
            107 => ("定时触发", "Time trigger"),
            108 => ("事件触发", "Event trigger"),
            109 => ("注册触发", "Registration"),
            110 => ("按需启动", "On demand"),
            117 => ("空闲触发", "Idle trigger"),
            118 => ("开机触发", "At startup"),
            119 => ("登录触发", "At logon"),
            120..=123 => ("会话切换", "Session change"),
            124 => ("锁定触发", "Locked"),
            125 => ("解锁触发", "Unlocked"),
            _ => ("已触发", "Triggered"),
        },
        EventKind::Started => ("已启动", "Started"),
        EventKind::Stopped => ("已停止", "Stopped"),
        EventKind::Completed => ("执行完成", "Completed"),
        EventKind::Failed => ("执行失败", "Failed"),
        EventKind::Changed => ("配置变更", "Changed"),
        EventKind::Executed if event.event_id == 129 => ("启动进程", "Process started"),
        EventKind::Executed => ("启动操作", "Action started"),
        EventKind::Other => ("事件记录", "Event"),
    }
}

pub const UNKNOWN_EVENT_TARGET: (&str, &str) = ("未知目标", "Unknown target");
pub const ROOT_TASK_FOLDER: (&str, &str) = (r"\（根目录）", r"\ (Root folder)");
const LAST_RUN_PROPERTY: (&str, &str) = ("任务属性", "Last-run property");

/// Zero identifies a task property, not a Task Scheduler log entry.
pub fn event_source(event: &Event, en: bool) -> String {
    if event.event_id == 0 {
        let (zh, english) = LAST_RUN_PROPERTY;
        return if en { english } else { zh }.to_owned();
    }
    let channel = if event.task_log {
        "Task Scheduler"
    } else {
        "SCM"
    };
    format!("{channel} · ID {}", event.event_id)
}

/// Build once on the inventory worker. Avoid reformatting timestamps, folding
/// text, and allocating event descriptions on every input change.
pub fn search_event(e: &Event) -> String {
    let (zh, en) = event_titles(e);
    let (hint_zh, hint_en) = if e.label.is_empty() {
        UNKNOWN_EVENT_TARGET
    } else if e.task_log
        && matches!(e.label.rsplit_once('\\'), Some(("", name)) if !name.is_empty())
    {
        ROOT_TASK_FOLDER
    } else {
        ("", "")
    };
    let property = if e.event_id == 0 {
        LAST_RUN_PROPERTY.0
    } else {
        ""
    };
    format!(
        "{} {} {} {property} {zh} {en} {hint_zh} {hint_en} {} {} {}",
        e.label,
        e.detail,
        event_source(e, true),
        timestamp(Some(e.at), "%Y-%m-%d %H:%M:%S"),
        e.instance.as_deref().unwrap_or_default(),
        e.target.as_ref().map(Target::name).unwrap_or_default()
    )
    .to_lowercase()
}

/// Prefer an exact SCM name or scheduled task path over incidental matches
/// in command lines, including those of related services.
pub fn search_rank(name: &str, label: &str, lowercase_query: &str) -> u8 {
    if name.eq_ignore_ascii_case(lowercase_query)
        || (!name.is_ascii() && name.to_lowercase() == lowercase_query)
    {
        0
    } else if label.eq_ignore_ascii_case(lowercase_query)
        || (!label.is_ascii() && label.to_lowercase() == lowercase_query)
    {
        1
    } else if name.to_lowercase().starts_with(lowercase_query)
        || label.to_lowercase().starts_with(lowercase_query)
    {
        2
    } else {
        3
    }
}
