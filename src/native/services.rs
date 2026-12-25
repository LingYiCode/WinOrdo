use super::files::FileCache;
use crate::{changes::Action, model::*};
use anyhow::{Context, Result, bail, ensure};
use std::{
    mem::size_of,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{Foundation::ERROR_MORE_DATA, System::Services::*},
    core::{HSTRING, PCWSTR, PWSTR},
};

struct Handle(SC_HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn manager(access: u32) -> Result<Handle> {
    Ok(Handle(unsafe {
        OpenSCManagerW(None, None, SC_MANAGER_CONNECT | access)
    }?))
}

fn open(scm: &Handle, name: &str, access: u32) -> Result<Handle> {
    Ok(Handle(unsafe {
        OpenServiceW(scm.0, &HSTRING::from(name), access)
    }?))
}

fn state(status: SERVICE_STATUS_CURRENT_STATE) -> State {
    match status {
        SERVICE_STOPPED => State::Stopped,
        SERVICE_RUNNING => State::Running,
        SERVICE_PAUSED => State::Paused,
        SERVICE_START_PENDING => State::Starting,
        SERVICE_STOP_PENDING => State::Stopping,
        SERVICE_PAUSE_PENDING => State::Pausing,
        SERVICE_CONTINUE_PENDING => State::Resuming,
        _ => State::Unknown,
    }
}

fn status(h: &Handle) -> Result<SERVICE_STATUS_PROCESS> {
    let mut buf = SERVICE_STATUS_PROCESS::default();
    let mut n = 0;
    // The Win32 output parameter is a SERVICE_STATUS_PROCESS for this level.
    unsafe {
        let bytes = std::slice::from_raw_parts_mut(
            (&raw mut buf).cast(),
            size_of::<SERVICE_STATUS_PROCESS>(),
        );
        QueryServiceStatusEx(h.0, SC_STATUS_PROCESS_INFO, Some(bytes), &mut n)?;
    }
    Ok(buf)
}

fn from_status(name: String, display: String, raw: SERVICE_STATUS_PROCESS) -> Service {
    Service {
        name,
        display,
        state: state(raw.dwCurrentState),
        pid: (raw.dwProcessId != 0).then_some(raw.dwProcessId),
        can_stop: raw.dwControlsAccepted & SERVICE_ACCEPT_STOP != 0,
        can_pause: raw.dwControlsAccepted & SERVICE_ACCEPT_PAUSE_CONTINUE != 0,
        ..Service::default()
    }
}

// Win32 returns NUL-terminated pointers into the aligned query buffer. Copy
// every string while the owning buffer is still in scope.
unsafe fn text(p: PWSTR) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { p.to_string() }.unwrap_or_default()
    }
}

fn bytes(buf: &mut [usize]) -> &mut [u8] {
    unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr().cast(), std::mem::size_of_val(buf)) }
}

fn read_config(h: &Handle, service: &mut Service) -> Result<()> {
    let mut raw = [0usize; 1024];
    let ptr = raw.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>();
    let mut n = 0;
    unsafe {
        QueryServiceConfigW(h.0, Some(ptr), size_of_val(&raw) as u32, &mut n)?;
        let config = &*ptr;
        service.command = text(config.lpBinaryPathName);
        service.account = text(config.lpServiceStartName);
        service.group = text(config.lpLoadOrderGroup);
        if !config.lpDependencies.is_null() {
            let mut ptr = config.lpDependencies.0;
            let end = raw.as_ptr_range().end.cast::<u16>();
            while ptr.cast_const() < end && *ptr != 0 {
                let item = PCWSTR(ptr);
                let word = item.as_wide();
                service.dependencies.push(String::from_utf16_lossy(word));
                ptr = ptr.add(word.len() + 1);
            }
        }
        service.startup = match config.dwStartType {
            SERVICE_AUTO_START => {
                let mut info = [0usize; 1];
                QueryServiceConfig2W(
                    h.0,
                    SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
                    Some(bytes(&mut info)),
                    &mut n,
                )?;
                let flag = (*info.as_ptr().cast::<SERVICE_DELAYED_AUTO_START_INFO>())
                    .fDelayedAutostart
                    .as_bool();
                Some(if flag {
                    Startup::Delayed
                } else {
                    Startup::Automatic
                })
            }
            SERVICE_DEMAND_START => Some(Startup::Manual),
            SERVICE_DISABLED => Some(Startup::Disabled),
            _ => None,
        };
        let mut description = [0usize; 1024];
        if QueryServiceConfig2W(
            h.0,
            SERVICE_CONFIG_DESCRIPTION,
            Some(bytes(&mut description)),
            &mut n,
        )
        .is_ok()
        {
            let p = (*description.as_ptr().cast::<SERVICE_DESCRIPTIONW>()).lpDescription;
            service.description = text(p);
        }
    }
    Ok(())
}

pub fn enumerate() -> Result<Vec<Service>> {
    enumerate_with_config(true)
}

/// Cheap membership refresh for the process table, without opening each
/// service, reading its registry values or resolving version resources.
pub(super) fn current_services() -> Result<Vec<Service>> {
    enumerate_with_config(false)
}

fn enumerate_with_config(config: bool) -> Result<Vec<Service>> {
    let scm = manager(SC_MANAGER_ENUMERATE_SERVICE)?;
    let mut all = Vec::new();
    let mut resume = 0;
    let mut buf = vec![0usize; 256 * 1024 / size_of::<usize>()];
    let mut cache = FileCache::default();
    loop {
        let (mut needed, mut count) = (0, 0);
        let result = unsafe {
            EnumServicesStatusExW(
                scm.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                Some(bytes(&mut buf)),
                &mut needed,
                &mut count,
                Some(&mut resume),
                None,
            )
        };
        if let Err(ref error) = result
            && error.code() != ERROR_MORE_DATA.to_hresult()
        {
            return Err(error.clone().into());
        }
        let entries = unsafe {
            std::slice::from_raw_parts(
                buf.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),
                count as usize,
            )
        };
        for e in entries {
            let mut service = unsafe {
                from_status(
                    text(e.lpServiceName),
                    text(e.lpDisplayName),
                    e.ServiceStatusProcess,
                )
            };
            if !config {
                if service.pid.is_some() {
                    all.push(service);
                }
                continue;
            }
            if let Err(error) = open(&scm, &service.name, SERVICE_QUERY_CONFIG)
                .and_then(|h| read_config(&h, &mut service))
            {
                service.config_error = Some(format!("{error:#}"));
            }
            if !service.command.is_empty() {
                cache.describe(&mut service);
            }
            all.push(service);
        }
        if result.is_ok() {
            break;
        }
        ensure!(count > 0, "SCM enumeration made no progress");
    }
    all.sort_by_cached_key(|s| s.display.to_lowercase());
    Ok(all)
}

pub fn read(name: &str) -> Result<Service> {
    let h = open(
        &manager(0)?,
        name,
        SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS,
    )?;
    let mut service = from_status(name.into(), String::new(), status(&h)?);
    read_config(&h, &mut service)?;
    Ok(service)
}

/// Explicit dependencies may include kernel drivers. Query only objects
/// reached from the visible services and never make them actionable.
pub(super) fn supporting(rows: &[Service]) -> Vec<Service> {
    let mut seen: std::collections::HashSet<_> =
        rows.iter().map(|s| s.name.to_lowercase()).collect();
    let mut todo: Vec<_> = rows
        .iter()
        .flat_map(|s| s.dependencies.iter().cloned())
        .collect();
    let mut supporting = Vec::new();
    let mut queried = 0;
    while let Some(name) = todo.pop() {
        if name.starts_with('+') || !seen.insert(name.to_lowercase()) {
            continue;
        }
        if queried >= 256 {
            break;
        }
        queried += 1;
        if let Ok(dependency) = read(&name) {
            todo.extend(dependency.dependencies.iter().cloned());
            supporting.push(dependency);
        }
    }
    supporting
}

fn wait(h: &Handle, want: State) -> Result<()> {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        let s = status(h)?;
        let current = state(s.dwCurrentState);
        if current == want {
            return Ok(());
        }
        if current == State::Stopped && want == State::Running {
            bail!("Service stopped, Windows error {}", s.dwWin32ExitCode);
        }
        ensure!(
            Instant::now() < until,
            "Timed out waiting for {want:?}. Refresh to verify the final state."
        );
        thread::sleep(Duration::from_millis(200));
    }
}

fn startup(h: &Handle, mode: Startup) -> Result<()> {
    let kind = match mode {
        Startup::Automatic | Startup::Delayed => SERVICE_AUTO_START,
        Startup::Manual => SERVICE_DEMAND_START,
        Startup::Disabled => SERVICE_DISABLED,
    };
    unsafe {
        ChangeServiceConfigW(
            h.0,
            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
            kind,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            None,
            None,
            None,
            None,
            None,
            None,
            None,
        )?;
        if kind == SERVICE_AUTO_START {
            let flag = SERVICE_DELAYED_AUTO_START_INFO {
                fDelayedAutostart: (mode == Startup::Delayed).into(),
            };
            ChangeServiceConfig2W(
                h.0,
                SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
                Some((&raw const flag).cast()),
            )?;
        }
    }
    Ok(())
}

pub(super) fn apply(name: &str, action: &Action, original: Startup) -> Result<()> {
    let rights = match action {
        Action::Startup(_) => SERVICE_CHANGE_CONFIG,
        Action::Pause | Action::Resume => SERVICE_PAUSE_CONTINUE,
        Action::Stop => SERVICE_STOP,
        Action::Restart => SERVICE_STOP | SERVICE_START,
        Action::Start => SERVICE_START,
        _ => bail!("Not a service operation"),
    };
    let h = open(&manager(0)?, name, rights | SERVICE_QUERY_STATUS)?;
    if let Action::Startup(next) = action {
        if let Err(e) = startup(&h, *next) {
            if let Err(undo) = startup(&h, original) {
                bail!("{e:#}. Rollback failed: {undo:#}");
            }
            return Err(e).context("Startup change failed, original configuration restored");
        }
        return Ok(());
    }
    let mut result = SERVICE_STATUS::default();
    let mut control = |op, want| -> Result<()> {
        unsafe {
            ControlService(h.0, op, &mut result)?;
        }
        wait(&h, want)
    };
    // Never stop dependent services implicitly. SCM rejects the operation if
    // an active dependency makes it unsafe.
    if matches!(action, Action::Stop | Action::Restart) {
        control(SERVICE_CONTROL_STOP, State::Stopped)?;
    }
    if matches!(action, Action::Start | Action::Restart) {
        unsafe {
            StartServiceW(h.0, None)?;
        }
        wait(&h, State::Running)?;
    }
    if matches!(action, Action::Pause) {
        control(SERVICE_CONTROL_PAUSE, State::Paused)?;
    }
    if matches!(action, Action::Resume) {
        control(SERVICE_CONTROL_CONTINUE, State::Running)?;
    }
    Ok(())
}
