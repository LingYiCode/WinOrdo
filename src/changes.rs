//! Mutations cross one boundary. Render the plan, request explicit user
//! confirmation, then commit that exact plan against freshly read state.
use crate::{
    model::*,
    store::{Record, Store},
    task_xml,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Config {
    Service {
        startup: Startup,
        command: String,
        account: String,
    },
    Task {
        enabled: bool,
        xml: String,
    },
    Absent,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub target: Target,
    pub config: Config,
}

impl Snapshot {
    pub fn check(&self) -> Result<()> {
        match (&self.target, &self.config) {
            (Target::Service(name), Config::Service { .. }) => {
                ensure!(
                    !name.is_empty()
                        && !name.contains(['\0', '/', '\\'])
                        && name.encode_utf16().count() <= 256,
                    "Invalid service name"
                );
            }
            (Target::Task(path), Config::Task { xml, enabled }) => {
                task_xml::validate_name(path)?;
                ensure!(
                    task_xml::enabled(xml)? == *enabled,
                    "Task XML and enabled state disagree"
                );
            }
            (Target::Task(path), Config::Absent) => task_xml::validate_name(path)?,
            _ => bail!("Snapshot type mismatch"),
        }
        Ok(())
    }

    pub fn service(s: &Service) -> Result<Self> {
        Ok(Self {
            target: Target::Service(s.name.clone()),
            config: Config::Service {
                startup: s.startup.context("Service configuration unavailable")?,
                command: s.command.clone(),
                account: s.account.clone(),
            },
        })
    }

    pub fn task(t: &Task) -> Result<Self> {
        Ok(Self {
            target: Target::Task(t.path.clone()),
            config: Config::Task {
                enabled: t.enabled.context("Task enabled state unavailable")?,
                xml: t.xml.clone().context("Task definition unavailable")?,
            },
        })
    }

    pub fn from_inventory(data: &Inventory, target: &Target) -> Result<Self> {
        match target {
            Target::Service(name) => Self::service(
                data.services
                    .iter()
                    .find(|s| s.name.eq_ignore_ascii_case(name))
                    .context("Service unavailable")?,
            ),
            Target::Task(path) => match data
                .tasks
                .iter()
                .find(|t| t.path.eq_ignore_ascii_case(path))
            {
                Some(t) => Self::task(t),
                None => Ok(Self {
                    target: target.clone(),
                    config: Config::Absent,
                }),
            },
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    pub version: u32,
    pub entries: Vec<Snapshot>,
}

impl Bundle {
    pub fn parse(data: &[u8]) -> Result<Self> {
        ensure!(data.len() <= 64 * 1024 * 1024, "Bundle exceeds 64 MiB");
        let bundle: Self = serde_json::from_slice(data)?;
        ensure!(
            bundle.version == 1 && (1..=10_000).contains(&bundle.entries.len()),
            "Invalid backup format"
        );
        let mut seen = HashSet::new();
        for item in &bundle.entries {
            item.check()?;
            ensure!(
                seen.insert(item.target.name().to_lowercase()),
                "Duplicate target"
            );
        }
        Ok(bundle)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
    Pause,
    Resume,
    Restart,
    Startup(Startup),
    RunTask,
    StopTask,
    Enable(bool),
    WriteTask(String),
    DeleteTask,
}

impl Action {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Pause => "pause",
            Self::Resume => "resume",
            Self::Restart => "restart",
            Self::Startup(_) => "startup",
            Self::RunTask => "run_task",
            Self::StopTask => "stop_task",
            Self::Enable(true) => "enable",
            Self::Enable(false) => "disable",
            Self::WriteTask(_) => "register",
            Self::DeleteTask => "delete",
        }
    }

    pub fn is_control(&self) -> bool {
        matches!(
            self,
            Self::Start
                | Self::Stop
                | Self::Pause
                | Self::Resume
                | Self::Restart
                | Self::RunTask
                | Self::StopTask
        )
    }
}

#[derive(Clone, Debug)]
pub struct Plan {
    before: Snapshot,
    state: State,
    action: Action,
    restoring: bool,
}

impl Plan {
    pub fn prepare(data: &Inventory, target: &Target, action: Action) -> Result<Self> {
        let before = Snapshot::from_inventory(data, target)?;
        before.check()?;
        let state = match target {
            Target::Service(name) => data
                .services
                .iter()
                .find(|s| s.name.eq_ignore_ascii_case(name))
                .map(|s| s.state),
            Target::Task(name) => data
                .tasks
                .iter()
                .find(|t| t.path.eq_ignore_ascii_case(name))
                .map(|t| t.state),
        }
        .unwrap_or_default();
        if matches!(action, Action::Start | Action::Restart) {
            ensure!(
                !matches!(
                    before.config,
                    Config::Service {
                        startup: Startup::Disabled,
                        ..
                    }
                ),
                "Disabled service cannot start"
            );
        }
        if let Target::Service(name) = &before.target
            && let Some(service) = data.services.iter().find(|s| s.name == *name)
        {
            if matches!(action, Action::Stop | Action::Restart) {
                ensure!(service.can_stop, "Service does not accept stop requests");
            }
            if matches!(action, Action::Pause | Action::Resume) {
                ensure!(
                    service.can_pause,
                    "Service does not accept pause or resume requests"
                );
            }
        }
        match (&before.config, &action) {
            (Config::Service { startup, .. }, Action::Startup(next)) => {
                ensure!(startup != next, "Startup type already set")
            }
            (Config::Service { .. }, Action::Start) => {
                ensure!(state == State::Stopped, "Service is not stopped")
            }
            (Config::Service { .. }, Action::Pause) => {
                ensure!(state == State::Running, "Service is not running")
            }
            (Config::Service { .. }, Action::Resume) => {
                ensure!(state == State::Paused, "Service is not paused")
            }
            (Config::Service { .. }, Action::Stop | Action::Restart) => ensure!(
                matches!(state, State::Paused | State::Running),
                "Service is not active"
            ),
            (Config::Task { enabled, .. }, Action::Enable(next)) => {
                ensure!(enabled != next, "Enabled state already set")
            }
            (Config::Task { enabled, .. }, Action::RunTask) => ensure!(
                *enabled && state == State::Ready,
                "Task is not ready to run"
            ),
            (Config::Task { .. }, Action::StopTask) => {
                ensure!(state == State::Running, "Task is not running")
            }
            (Config::Task { xml, .. }, Action::DeleteTask | Action::WriteTask(_)) => {
                ensure!(
                    matches!(state, State::Ready | State::Disabled),
                    "Stop the task before replacing or deleting it"
                );
                task_xml::validate_registration(xml)?;
            }
            (Config::Absent, Action::WriteTask(_)) => {}
            _ => bail!("Operation does not match the target"),
        }
        if let Action::WriteTask(xml) = &action {
            task_xml::validate_registration(xml)?;
            task_xml::enabled(xml)?;
            if let Config::Task { xml: old, .. } = &before.config {
                ensure!(old != xml, "No changes");
            }
        }
        Ok(Self {
            before,
            state,
            action,
            restoring: false,
        })
    }

    pub fn restore(data: &Inventory, saved: &Snapshot) -> Result<Self> {
        saved.check()?;
        let current = Snapshot::from_inventory(data, &saved.target)?;
        ensure!(current.config != saved.config, "No changes");
        let action = match (&current.config, &saved.config) {
            (
                Config::Service {
                    command, account, ..
                },
                Config::Service {
                    startup,
                    command: old,
                    account: user,
                },
            ) => {
                ensure!(
                    command == old && account == user,
                    "Service identity changed"
                );
                Action::Startup(*startup)
            }
            (_, Config::Absent) => bail!("Only a verified creation record can undo task creation"),
            (
                Config::Task { xml, enabled },
                Config::Task {
                    xml: old,
                    enabled: was,
                },
            ) if enabled != was
                && task_xml::fingerprint(xml, true) == task_xml::fingerprint(old, true) =>
            {
                Action::Enable(*was)
            }
            (_, Config::Task { xml, .. }) => Action::WriteTask(xml.clone()),
            _ => bail!("Restoration target mismatch"),
        };
        let mut plan = Self::prepare(data, &saved.target, action)?;
        plan.restoring = true;
        Ok(plan)
    }

    /// An imported absent marker is never authority to delete a task. Only
    /// undo a successful creation with an unchanged, recorded read-back.
    pub fn restore_record(data: &Inventory, row: &Record) -> Result<Self> {
        if row.before.config != Config::Absent {
            return Self::restore(data, &row.before);
        }
        let current = Snapshot::from_inventory(data, &row.before.target)?;
        ensure!(
            row.status == "applied"
                && row.action == "register"
                && matches!(current.config, Config::Task { .. })
                && row.after.as_ref() == Some(&current.config),
            "Task identity or configuration changed. Automatic removal blocked."
        );
        let mut plan = Self::prepare(data, &row.before.target, Action::DeleteTask)?;
        plan.restoring = true;
        Ok(plan)
    }

    pub fn before(&self) -> &Snapshot {
        &self.before
    }
    pub fn action(&self) -> &Action {
        &self.action
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn restoring(&self) -> bool {
        self.restoring
    }
    pub fn confirm(self) -> Confirmed {
        Confirmed(self)
    }
}

pub struct Confirmed(Plan);

/// A single reviewed group. Each backup commits independently before its
/// corresponding system call, even when the group fails or is cancelled.
pub struct ChangeBatch<'a> {
    store: &'a mut Store,
    first_id: Option<i64>,
}

impl<'a> ChangeBatch<'a> {
    pub fn new(store: &'a mut Store) -> Self {
        Self {
            store,
            first_id: None,
        }
    }
}

/// Issued only after the durable backup and the final read have succeeded.
/// No caller can construct this permit directly or keep it past the write.
pub struct Permit<'a>(&'a Plan);
impl Permit<'_> {
    pub fn plan(&self) -> &Plan {
        self.0
    }
}

pub trait Backend {
    fn read(&mut self, target: &Target) -> Result<(Config, State)>;
    fn apply(&mut self, permit: Permit<'_>) -> Result<()>;
}

impl Confirmed {
    pub fn execute(self, backend: &mut impl Backend, store: &mut Store) -> Result<()> {
        self.execute_in(backend, &mut ChangeBatch::new(store))
    }

    pub fn execute_in(self, backend: &mut impl Backend, batch: &mut ChangeBatch<'_>) -> Result<()> {
        let p = self.0;
        let target = &p.before.target;
        // A committed pending record makes interruption visible even if the
        // process exits immediately after the OS accepts the operation.
        let store = &mut batch.store;
        let id = store.begin(&p.before, p.action.label(), p.restoring, batch.first_id)?;
        batch.first_id.get_or_insert(id);
        let mut observed = None;
        let outcome = (|| -> Result<()> {
            let (current, state) = backend.read(target)?;
            ensure!(
                current == p.before.config,
                "Configuration changed. Refresh and review again."
            );
            if p.action.is_control()
                || matches!(p.action, Action::DeleteTask | Action::WriteTask(_))
            {
                ensure!(state == p.state, "State changed. Refresh and review again.");
            }
            backend.apply(Permit(&p))?;
            let (after, _) = backend
                .read(target)
                .context("Operation submitted, read-back failed")?;
            observed = Some(after);
            match (&p.action, observed.as_ref().unwrap()) {
                (
                    Action::Startup(next),
                    Config::Service {
                        startup,
                        command,
                        account,
                    },
                ) if *next == *startup => {
                    ensure!(
                        matches!(&p.before.config, Config::Service {command: old, account: was, ..} if old == command && was == account),
                        "Service identity changed during the operation"
                    );
                }
                (Action::Enable(want), Config::Task { enabled, xml }) if *want == *enabled => {
                    ensure!(
                        task_xml::enabled(xml)? == *want,
                        "Unexpected XML on read-back"
                    );
                    if let Config::Task { xml: old, .. } = &p.before.config {
                        ensure!(
                            task_xml::fingerprint(old, true) == task_xml::fingerprint(xml, true),
                            "Task definition changed during the operation"
                        );
                    }
                }
                (Action::DeleteTask, Config::Absent) => {}
                (Action::WriteTask(want), Config::Task { xml, enabled }) => {
                    task_xml::verify_write(want, xml, *enabled)?;
                }
                (a, _) if a.is_control() => {}
                _ => bail!("Operation submitted, unexpected configuration on read-back"),
            }
            Ok(())
        })();
        match outcome {
            Ok(()) => store.finish(id, observed.as_ref(), None),
            Err(e) => {
                store.finish(id, observed.as_ref(), Some(&format!("{e:#}")))?;
                Err(e)
            }
        }
    }
}
