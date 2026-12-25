//! Task Scheduler 2.0. All COM objects are destroyed before their apartment.
use super::{Apartment, files::availability};
use crate::{
    changes::{Action, Config, Plan},
    model::*,
    task_xml,
};
use anyhow::{Context, Result, bail, ensure};
use chrono::{Datelike, Local, NaiveDate, TimeZone, Timelike};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, SYSTEMTIME},
        System::{
            Com::*,
            TaskScheduler::*,
            Variant::{VARIANT, VariantTimeToSystemTime},
        },
    },
    core::BSTR,
};

struct Scheduler {
    server: ITaskService,
    _apartment: Apartment,
}
impl Scheduler {
    fn connect() -> Result<Self> {
        unsafe {
            let apartment = Apartment::new(COINIT_MULTITHREADED)?;
            let server: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let empty = VARIANT::default();
            server.Connect(&empty, &empty, &empty, &empty)?;
            Ok(Self {
                server,
                _apartment: apartment,
            })
        }
    }
    fn folder(&self, path: &str) -> Result<(ITaskFolder, BSTR)> {
        task_xml::validate_name(path)?;
        let (dir, name) = path.rsplit_once('\\').context("Missing folder")?;
        let dir = if dir.is_empty() { r"\" } else { dir };
        Ok((
            unsafe { self.server.GetFolder(&BSTR::from(dir)) }?,
            BSTR::from(name),
        ))
    }
}

fn unix(time: &SYSTEMTIME) -> Option<i64> {
    let day = NaiveDate::from_ymd_opt(time.wYear as i32, time.wMonth as u32, time.wDay as u32)?;
    let wall = day.and_hms_opt(time.wHour as u32, time.wMinute as u32, time.wSecond as u32)?;
    Local
        .from_local_datetime(&wall)
        .single()
        .map(|d| d.timestamp())
}

fn date(value: f64) -> Option<i64> {
    let mut stamp = SYSTEMTIME::default();
    if value <= 0. || unsafe { VariantTimeToSystemTime(value, &mut stamp) } == 0 {
        return None;
    }
    unix(&stamp)
}

fn system_time(at: i64) -> Result<SYSTEMTIME> {
    let t = local_time(at).context("Invalid date")?;
    Ok(SYSTEMTIME {
        wYear: t.year() as u16,
        wMonth: t.month() as u16,
        wDay: t.day() as u16,
        wHour: t.hour() as u16,
        wMinute: t.minute() as u16,
        wSecond: t.second() as u16,
        ..Default::default()
    })
}

fn state(value: TASK_STATE) -> State {
    match value {
        TASK_STATE_RUNNING => State::Running,
        TASK_STATE_DISABLED => State::Disabled,
        TASK_STATE_READY => State::Ready,
        TASK_STATE_QUEUED => State::Queued,
        _ => State::Unknown,
    }
}

fn task(r: &IRegisteredTask) -> Result<Task> {
    let mut t = unsafe {
        Task {
            path: r.Path()?.to_string(),
            enabled: r.Enabled().ok().map(|v| v.as_bool()),
            state: r.State().map(state).unwrap_or_default(),
            result: r.LastTaskResult().ok().map(|n| n as u32),
            last: r.LastRunTime().ok().and_then(date),
            next: r.NextRunTime().ok().and_then(date),
            ..Task::default()
        }
    };
    if t.result == Some(0x41303) {
        t.last = None;
    }
    if t.enabled == Some(false) {
        t.next = None;
    }
    match unsafe { r.Xml() } {
        Ok(raw) => {
            let xml = raw.to_string();
            if let Err(e) = task_xml::populate(&mut t, &xml) {
                t.config_error = Some(e.to_string());
            }
            t.xml = Some(xml);
            for a in &mut t.actions {
                if a.kind == "Exec" {
                    a.availability = availability(&a.path);
                }
            }
        }
        Err(e) => t.config_error = Some(e.to_string()),
    }
    Ok(t)
}

pub fn enumerate() -> Result<(Vec<Task>, Vec<String>)> {
    let api = Scheduler::connect()?;
    let mut tasks = vec![];
    let mut warnings = vec![];
    let mut folders = vec![unsafe { api.server.GetFolder(&BSTR::from(r"\")) }?];
    while let Some(folder) = folders.pop() {
        let path = unsafe { folder.Path() }.unwrap_or_default().to_string();
        let scan = || -> Result<Vec<Result<Task>>> {
            let items = unsafe { folder.GetTasks(TASK_ENUM_HIDDEN.0)? };
            let count = unsafe { items.Count()? };
            Ok((1..=count)
                .map(|i| {
                    let entry = unsafe { items.get_Item(&VARIANT::from(i))? };
                    task(&entry)
                })
                .collect())
        };
        match scan() {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        Ok(t) => tasks.push(t),
                        Err(e) => warnings.push(format!("{path} · {e:#}")),
                    }
                }
            }
            Err(e) => warnings.push(format!("{path} · {e:#}")),
        }
        let descend = || -> Result<_> {
            let sub = unsafe { folder.GetFolders(0)? };
            let n = unsafe { sub.Count()? };
            Ok((1..=n)
                .map(|i| unsafe { sub.get_Item(&VARIANT::from(i)) })
                .collect::<Vec<_>>())
        };
        match descend() {
            Ok(subs) => {
                for sub in subs {
                    match sub {
                        Ok(f) => folders.push(f),
                        Err(e) => warnings.push(format!("{path} · {e}")),
                    }
                }
            }
            Err(e) => warnings.push(format!("{path} · {e:#}")),
        }
    }
    tasks.sort_by_cached_key(|t| t.name().to_lowercase());
    Ok((tasks, warnings))
}

pub fn read(path: &str) -> Result<Option<Task>> {
    let api = Scheduler::connect()?;
    let (folder, name) = api.folder(path)?;
    match unsafe { folder.GetTask(&name) } {
        Ok(t) => Ok(Some(task(&t)?)),
        Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Validate through the native scheduler parser without registering a task.
pub fn validate(xml: &str) -> Result<()> {
    task_xml::validate_registration(xml)?;
    let api = Scheduler::connect()?;
    let def = unsafe { api.server.NewTask(0)? };
    unsafe {
        def.SetXmlText(&BSTR::from(xml))?;
    }
    Ok(())
}

pub(super) fn apply(plan: &Plan) -> Result<()> {
    let api = Scheduler::connect()?;
    let (folder, name) = api.folder(plan.before().target.name())?;
    unsafe {
        let empty = VARIANT::default();
        match plan.action() {
            Action::RunTask => {
                folder.GetTask(&name)?.Run(&empty)?;
            }
            Action::StopTask => folder.GetTask(&name)?.Stop(0)?,
            Action::Enable(enabled) => folder.GetTask(&name)?.SetEnabled((*enabled).into())?,
            Action::DeleteTask => folder.DeleteTask(&name, 0)?,
            Action::WriteTask(xml) => {
                let def = api.server.NewTask(0)?;
                def.SetXmlText(&BSTR::from(xml))?;
                let principal = def.Principal()?;
                let mut login = TASK_LOGON_NONE;
                principal.LogonType(&mut login)?;
                ensure!(
                    !matches!(
                        login,
                        TASK_LOGON_PASSWORD | TASK_LOGON_INTERACTIVE_TOKEN_OR_PASSWORD
                    ),
                    "A saved password cannot be restored"
                );
                // Separate create/update to avoid overwriting a concurrently
                // created task. Do not fire registration triggers on restore.
                let flags = if plan.before().config == Config::Absent {
                    TASK_CREATE
                } else {
                    TASK_UPDATE
                };
                folder.RegisterTaskDefinition(
                    &name,
                    &def,
                    flags.0 | TASK_IGNORE_REGISTRATION_TRIGGERS.0,
                    &empty,
                    &empty,
                    login,
                    &empty,
                )?;
            }
            _ => bail!("Not a task operation"),
        }
    }
    Ok(())
}

#[derive(Default)]
pub struct Schedule {
    pub rows: Vec<Occurrence>,
    pub limited: usize,
    pub unavailable: usize,
}

/// Time windows are half open. The scheduler can return a full page even
/// when many more runs fall inside the requested interval.
const PAGE_SIZE: u32 = 256;
const PER_TASK: usize = 8192;
const PER_VIEW: usize = 65536;

fn pages(
    mut from: i64,
    to: i64,
    capacity: usize,
    mut fetch: impl FnMut(i64) -> Result<Vec<i64>>,
) -> Result<(Vec<i64>, bool)> {
    let mut result = Vec::new();
    while from < to {
        let mut page = fetch(from)?;
        let full = page.len() >= PAGE_SIZE as usize;
        page.sort_unstable();
        page.dedup();
        page.retain(|t| (from..to).contains(t));
        let last = page.last().copied();
        let free = capacity - result.len();
        if page.len() > free {
            result.extend(page.into_iter().take(free));
            return Ok((result, true));
        }
        result.extend(page);
        if !full {
            break;
        }
        let Some(last) = last else {
            return Ok((result, true));
        };
        from = last + 1;
    }
    Ok((result, false))
}

fn run_page(task: &IRegisteredTask, from: i64, end: &SYSTEMTIME) -> Result<Vec<i64>> {
    let start = system_time(from)?;
    let mut n = PAGE_SIZE;
    let mut ptr = std::ptr::null_mut();
    // COM owns the allocation until GetRunTimes returns. Free it even if it
    // came back with an unsuccessful HRESULT or unusable local timestamps.
    let result = unsafe { task.GetRunTimes(&start, end, &mut n, &mut ptr) };
    if ptr.is_null() {
        result?;
        ensure!(n == 0, "Missing scheduler time array");
        return Ok(Vec::new());
    }
    let stamps = unsafe {
        let stamps = if result.is_ok() && n <= PAGE_SIZE {
            std::slice::from_raw_parts(ptr, n as usize)
                .iter()
                .map(unix)
                .collect::<Option<Vec<_>>>()
        } else {
            None
        };
        CoTaskMemFree(Some(ptr.cast()));
        stamps
    };
    result?;
    stamps.context("Invalid or ambiguous local run time")
}

pub fn runs(paths: &[String], from: i64, to: i64) -> Result<Schedule> {
    ensure!(
        to > from && to.saturating_sub(from) <= 50 * 86400,
        "Invalid schedule range"
    );
    let api = Scheduler::connect()?;
    let mut schedule = Schedule::default();
    let end = system_time(to)?;
    for path in paths {
        let free = (PER_VIEW - schedule.rows.len()).min(PER_TASK);
        if free == 0 {
            schedule.limited += 1;
            continue;
        }
        let fetch = || -> Result<_> {
            let (folder, name) = api.folder(path)?;
            let task = unsafe { folder.GetTask(&name)? };
            if !unsafe { task.Enabled()?.as_bool() } {
                return Ok((Vec::new(), false));
            }
            pages(from, to, free, |at| run_page(&task, at, &end))
        };
        match fetch() {
            Ok((times, limited)) => {
                schedule.limited += usize::from(limited);
                schedule.rows.extend(times.into_iter().map(|at| Occurrence {
                    at,
                    path: path.clone(),
                    planned: true,
                    failed: false,
                }));
            }
            Err(_) => schedule.unavailable += 1,
        }
    }
    schedule.rows.sort_unstable();
    Ok(schedule)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_page_of_high_frequency_runs_without_boundary_duplicates() {
        let page = |t| Ok((t..=920).take(PAGE_SIZE as usize).collect::<Vec<_>>());
        let (times, limited) = pages(100, 920, 900, page).unwrap();
        assert_eq!(times, (100..920).collect::<Vec<_>>());
        assert!(!limited);
        let (times, limited) = pages(100, 920, 512, page).unwrap();
        assert_eq!(times, (100..612).collect::<Vec<_>>());
        assert!(limited);
    }

    #[test]
    fn breaks_out_if_scheduler_repeats_a_page() {
        let (times, limited) = pages(1, 999, 8192, |_| Ok(vec![1; 256])).unwrap();
        assert_eq!(times, [1]);
        assert!(limited);
    }
}

#[cfg(test)]
mod validation {
    use super::*;
    use crate::task_xml::{Template, definition, verify_write};

    #[test]
    fn scheduler_normalization_roundtrips_the_reviewed_commands_and_triggers() {
        let api = Scheduler::connect().unwrap();
        for template in [
            Template::Once,
            Template::Daily,
            Template::Weekly,
            Template::Logon,
        ] {
            let xml = definition(
                template,
                r"C:\Windows\notepad.exe",
                "\"A & B\"",
                "2030-01-12 15:25",
            )
            .unwrap();
            let normalized = unsafe {
                let d = api.server.NewTask(0).unwrap();
                d.SetXmlText(&BSTR::from(&xml)).unwrap();
                let mut mode = TASK_LOGON_NONE;
                d.Principal().unwrap().LogonType(&mut mode).unwrap();
                assert_eq!(mode, TASK_LOGON_INTERACTIVE_TOKEN);
                let mut output = BSTR::new();
                d.XmlText(&mut output).unwrap();
                output.to_string()
            };
            if let Err(e) = verify_write(&xml, &normalized, true) {
                panic!("{template:?} validation: {e}. Normalized template {normalized}");
            }
        }
    }
}
