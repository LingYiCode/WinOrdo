use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize)]
pub enum Startup {
    Automatic,
    Delayed,
    #[default]
    Manual,
    Disabled,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize)]
pub enum State {
    Running,
    Stopped,
    Paused,
    Starting,
    Stopping,
    Pausing,
    Resuming,
    Queued,
    Ready,
    Disabled,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub enum Availability {
    Present,
    Missing,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
pub enum Origin {
    Windows,
    ThirdParty,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Service {
    pub name: String,
    pub display: String,
    pub state: State,
    pub startup: Option<Startup>,
    pub can_stop: bool,
    pub can_pause: bool,
    pub pid: Option<u32>,
    pub description: String,
    pub command: String,
    pub file: String,
    pub vendor: String,
    pub product: String,
    pub account: String,
    pub origin: Origin,
    pub availability: Availability,
    pub dependencies: Vec<String>,
    pub group: String,
    pub config_error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    pub kind: String,
    pub path: String,
    pub args: String,
    pub directory: String,
    pub availability: Availability,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trigger {
    pub kind: String,
    pub start: String,
    pub repeat: String,
    pub enabled: bool,
    pub schedule: String,
}

#[derive(Clone, Debug, Default)]
pub struct Task {
    pub path: String,
    pub state: State,
    pub enabled: Option<bool>,
    pub author: String,
    pub description: String,
    pub principal: String,
    pub actions: Vec<Program>,
    pub triggers: Vec<Trigger>,
    pub last: Option<i64>,
    pub next: Option<i64>,
    pub result: Option<u32>,
    pub xml: Option<String>,
    pub config_error: Option<String>,
}

impl Task {
    pub fn name(&self) -> &str {
        self.path.rsplit('\\').next().unwrap_or(&self.path)
    }

    /// A scheduler status is not an application's exit code. Never count a
    /// never-run or currently running task as a success or failure.
    pub fn outcome(&self) -> Outcome {
        if self.last.is_none() || matches!(self.state, State::Running | State::Queued) {
            return Outcome::Unknown;
        }
        result_outcome(self.result)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Success,
    Failure,
    Unknown,
}

pub fn result_outcome(code: Option<u32>) -> Outcome {
    match code {
        Some(0) => Outcome::Success,
        None | Some(0x41300..=0x413ff) => Outcome::Unknown,
        Some(_) => Outcome::Failure,
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Hash, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(tag = "kind", content = "name", rename_all = "snake_case")]
pub enum Target {
    Service(String),
    Task(String),
}

impl Target {
    pub fn name(&self) -> &str {
        match self {
            Self::Service(name) | Self::Task(name) => name,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EventKind {
    Triggered,
    Started,
    Stopped,
    Completed,
    Failed,
    Changed,
    Executed,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub at: i64,
    pub target: Option<Target>,
    pub label: String,
    pub kind: EventKind,
    pub detail: String,
    pub event_id: u32,
    pub record_id: u64,
    pub instance: Option<String>,
    pub code: Option<u32>,
    /// Process created by Task Scheduler (event 129). Excludes the engine PID.
    pub process_id: Option<u32>,
    /// Event 129 Path or event 200 ActionName. Never taken from the current configuration.
    pub image: Option<String>,
    pub task_log: bool,
}

impl Event {
    pub fn run_key(&self) -> Option<(String, String)> {
        let Target::Task(path) = self.target.as_ref()? else {
            return None;
        };
        let instance = self.instance.as_ref()?.trim().trim_matches(['{', '}']);
        if !self.task_log
            || self.event_id == 0
            || instance.is_empty()
            || instance == "00000000-0000-0000-0000-000000000000"
        {
            return None;
        }
        Some((path.to_lowercase(), instance.to_ascii_lowercase()))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Inventory {
    pub services: Vec<Service>,
    /// Referenced SCM objects outside SERVICE_WIN32, e.g. HTTP.sys.
    /// Visible only in dependency analysis, never service operation targets.
    pub supporting: Vec<Service>,
    pub tasks: Vec<Task>,
    pub events: Vec<Event>,
    pub warnings: Vec<String>,
    pub collected_at: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Resource {
    pub birth: Option<u64>,
    pub image: Option<std::sync::Arc<str>>,
    pub cpu_percent: Option<f32>,
    pub working_set: Option<u64>,
}

pub type Resources = HashMap<u32, Resource>;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Occurrence {
    pub at: i64,
    pub path: String,
    pub planned: bool,
    pub failed: bool,
}

pub fn local_time(at: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp(at, 0).map(|d| d.with_timezone(&Local))
}

pub fn timestamp(at: Option<i64>, format: &str) -> String {
    at.and_then(local_time)
        .map(|d| d.format(format).to_string())
        .unwrap_or_else(|| "—".into())
}
