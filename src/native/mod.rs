//! Windows handles stay on their creating worker thread.
pub mod application;
pub mod elevation;
pub mod events;
pub mod files;
pub mod flashes;
pub mod resources;
pub mod services;
pub mod tasks;
pub mod updates;
use crate::{changes::*, model::*};
use anyhow::{Result, bail};
use windows::Win32::System::Com::{COINIT, CoInitializeEx, CoUninitialize};

// Balance S_OK and S_FALSE on the calling thread, after all interfaces drop.
struct Apartment(std::marker::PhantomData<*mut ()>);
impl Apartment {
    fn new(mode: COINIT) -> Result<Self> {
        unsafe { CoInitializeEx(None, mode).ok()? };
        Ok(Self(std::marker::PhantomData))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub fn inventory() -> Inventory {
    let mut data = Inventory {
        collected_at: chrono::Local::now().timestamp(),
        ..Default::default()
    };
    match services::enumerate() {
        Ok(rows) => {
            data.supporting = services::supporting(&rows);
            data.services = rows;
        }
        Err(e) => data.warnings.push(format!("SCM · {e:#}")),
    }
    match tasks::enumerate() {
        Ok((rows, errors)) => {
            data.tasks = rows;
            data.warnings.extend(errors);
        }
        Err(e) => data.warnings.push(format!("Task Scheduler · {e:#}")),
    }
    events::collect(&mut data);
    data
}

pub struct Windows;
impl Backend for Windows {
    fn read(&mut self, target: &Target) -> Result<(Config, State)> {
        match target {
            Target::Service(name) => {
                let s = services::read(name)?;
                Ok((Snapshot::service(&s)?.config, s.state))
            }
            Target::Task(path) => match tasks::read(path)? {
                Some(t) => Ok((Snapshot::task(&t)?.config, t.state)),
                None => Ok((Config::Absent, State::Unknown)),
            },
        }
    }
    fn apply(&mut self, permit: Permit<'_>) -> Result<()> {
        let plan = permit.plan();
        match &plan.before().target {
            Target::Service(name) => {
                let Config::Service { startup, .. } = plan.before().config else {
                    bail!("Invalid service snapshot");
                };
                services::apply(name, plan.action(), startup)
            }
            Target::Task(_) => tasks::apply(plan),
        }
    }
}
