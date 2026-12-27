//! Opt-in is local to this Windows profile, independent of portable UI settings.
use crate::{
    interaction::Symptom,
    settings::{read_settings, write_settings},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    sync::Mutex,
};
use windows::{
    Win32::{
        Foundation::{
            CloseHandle, ERROR_ACCESS_DENIED, ERROR_ACCESS_DISABLED_BY_POLICY, ERROR_CANCELLED,
            ERROR_PRIVILEGE_NOT_HELD, RPC_E_CHANGED_MODE, WIN32_ERROR,
        },
        System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE},
        UI::{
            Shell::{
                SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
                ShellExecuteExW,
            },
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

const FILE: &str = "elevation.toml";

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Consent {
    // These are exact comparison keys, never targets to execute.
    request_uac_for: BTreeSet<String>,
}

struct Installation {
    directory: PathBuf,
    key: String,
}

impl Installation {
    fn current() -> Result<Self> {
        let local = env::var_os("LOCALAPPDATA").context("LOCALAPPDATA unavailable")?;
        Self::new(local.into(), env::current_exe()?)
    }

    fn new(local: PathBuf, exe: PathBuf) -> Result<Self> {
        ensure!(
            local.is_absolute() && exe.is_absolute(),
            "Expected absolute paths"
        );
        Ok(Self {
            directory: local.join("WinOrdo"),
            key: exe
                .into_os_string()
                .into_string()
                .ok()
                .context("Invalid executable path")?,
        })
    }

    fn preferred(&self) -> bool {
        read_settings::<Consent>(&self.directory, FILE)
            .is_ok_and(|consent| consent.request_uac_for.contains(&self.key))
    }

    fn save(self, enabled: bool) -> Result<()> {
        let mut consent = match read_settings::<Consent>(&self.directory, FILE) {
            Ok(value) => value,
            // An explicit opt-in may replace bad TOML. The shared writer backs it up first.
            Err(error) if error.is::<toml::de::Error>() => Consent::default(),
            Err(error) => return Err(error),
        };
        let changed = if enabled {
            consent.request_uac_for.insert(self.key)
        } else {
            consent.request_uac_for.remove(&self.key)
        };
        if changed {
            write_settings(&self.directory, FILE, &consent)?;
        }
        Ok(())
    }
}

/// Reading the preference never creates a directory or requests privileges.
pub fn preferred() -> bool {
    Installation::current().is_ok_and(|installation| installation.preferred())
}

/// Persist only a user-initiated change for this copy of WinOrdo.
pub fn set_preferred(enabled: bool) -> Result<()> {
    Installation::current()?.save(enabled)
}

const MARKER: &str = "--uac-requested";
const GOALS: [(Symptom, &str); 3] = [
    (Symptom::Slowdown, "--goal=slow"),
    (Symptom::Popup, "--goal=flash"),
    (Symptom::Impact, "--goal=impact"),
];

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Launched,
    Cancelled,
    Denied,
    Failed,
    AlreadyElevated,
    UnknownElevation,
    Skipped,
}

static LAST_REQUEST: Mutex<Option<Outcome>> = Mutex::new(None);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Launch {
    Ordinary,
    Requested(Option<Symptom>),
    Other,
}

fn parse_launch(mut args: impl Iterator<Item = OsString>) -> Launch {
    let Some(first) = args.next() else {
        return Launch::Ordinary;
    };
    if first != MARKER {
        return Launch::Other;
    }
    let Some(goal) = args.next() else {
        return Launch::Requested(None);
    };
    if args.next().is_some() {
        return Launch::Other;
    }
    GOALS
        .into_iter()
        .find_map(|(value, flag)| (goal == flag).then_some(Launch::Requested(Some(value))))
        .unwrap_or(Launch::Other)
}

/// A file drop or marked launch can opt in for next time, but never relaunch.
pub fn ordinary_launch() -> bool {
    parse_launch(env::args_os().skip(1)) == Launch::Ordinary
}

fn eligibility(
    args: impl Iterator<Item = OsString>,
    elevated: Option<bool>,
) -> Result<(), Outcome> {
    // Never retry a marked launch, elevate a file drop or affect --no-activate tests.
    if parse_launch(args) != Launch::Ordinary {
        return Err(Outcome::Skipped);
    }
    match elevated {
        Some(false) => Ok(()),
        Some(true) => Err(Outcome::AlreadyElevated),
        None => Err(Outcome::UnknownElevation),
    }
}

/// Decide whether to ask Windows. This function never starts a process.
pub fn should_request() -> bool {
    LAST_REQUEST.try_lock().is_ok_and(|last| last.is_none())
        && eligibility(env::args_os().skip(1), super::updates::elevated()).is_ok()
        && preferred()
}

fn verify_relaunch(
    launch: Launch,
    elevated: impl FnOnce() -> Option<bool>,
) -> Result<Option<Symptom>, Outcome> {
    let Launch::Requested(goal) = launch else {
        return Ok(None);
    };
    match elevated() {
        Some(true) => Ok(goal),
        Some(false) => Err(Outcome::Failed),
        None => Err(Outcome::UnknownElevation),
    }
}

/// A new process alone does not prove elevation, even without a guide goal.
pub fn resumed_goal() -> Result<Option<Symptom>, Outcome> {
    verify_relaunch(
        parse_launch(env::args_os().skip(1)),
        super::updates::elevated,
    )
}

/// Blocks until Windows answers. Call before GPUI starts or from a blocking
/// worker. Only `Launched` allows the original instance to exit.
pub fn request(goal: Option<Symptom>) -> Outcome {
    request_with(
        &LAST_REQUEST,
        env::args_os().skip(1),
        super::updates::elevated(),
        goal,
        launch,
    )
}

fn request_with(
    last: &Mutex<Option<Outcome>>,
    args: impl Iterator<Item = OsString>,
    elevated: Option<bool>,
    goal: Option<Symptom>,
    launch: impl FnOnce(String) -> Outcome,
) -> Outcome {
    if let Err(reason) = eligibility(args, elevated) {
        return reason;
    }
    let mut parameters = MARKER.to_owned();
    if let Some(goal) = goal {
        let Some((_, flag)) = GOALS.iter().find(|(value, _)| *value == goal) else {
            return Outcome::Skipped;
        };
        parameters.push(' ');
        parameters.push_str(flag);
    }
    // Prevent concurrent prompts. An explicit retry after cancellation is allowed.
    let Ok(mut last) = last.try_lock() else {
        return Outcome::Skipped;
    };
    if *last == Some(Outcome::Launched) {
        return Outcome::Skipped;
    }
    let result = launch(parameters);
    *last = Some(result);
    result
}

fn launch(parameters: String) -> Outcome {
    match launch_sta(&parameters) {
        Ok(result) => result,
        // A worker already initialized as MTA cannot switch apartments. No
        // Shell call has been made yet. Only this case needs a fresh thread.
        Err(error)
            if error
                .downcast_ref::<windows::core::Error>()
                .is_some_and(|e| e.code() == RPC_E_CHANGED_MODE) =>
        {
            std::thread::Builder::new()
                .spawn(move || launch_sta(&parameters).unwrap_or(Outcome::Failed))
                .ok()
                .and_then(|worker| worker.join().ok())
                .unwrap_or(Outcome::Failed)
        }
        Err(_) => Outcome::Failed,
    }
}

fn executable_directory(exe: &Path) -> Option<&Path> {
    if !exe.is_absolute() || !exe.extension()?.eq_ignore_ascii_case("exe") {
        return None;
    }
    exe.parent()
}

fn shell_failure(error: &windows::core::Error) -> Outcome {
    match WIN32_ERROR::from_error(error) {
        Some(ERROR_CANCELLED) => Outcome::Cancelled,
        Some(ERROR_ACCESS_DENIED | ERROR_ACCESS_DISABLED_BY_POLICY | ERROR_PRIVILEGE_NOT_HELD) => {
            Outcome::Denied
        }
        _ => Outcome::Failed,
    }
}

fn launch_sta(parameters: &str) -> Result<Outcome> {
    let _sta = super::Apartment::new(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)?;
    let exe = env::current_exe()?;
    let directory = HSTRING::from(executable_directory(&exe).context("Invalid executable path")?);
    let file = HSTRING::from(exe.as_path());
    let parameters = HSTRING::from(parameters);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_NOCLOSEPROCESS | SEE_MASK_FLAG_NO_UI,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: PCWSTR(directory.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // All strings live through this synchronous call. NOCLOSEPROCESS transfers
    // ownership of the process handle to us, but we don't wait for child exit.
    if let Err(error) = unsafe { ShellExecuteExW(&mut info) } {
        return Ok(shell_failure(&error));
    }
    let process = info.hProcess;
    if process.is_invalid() {
        return Ok(Outcome::Failed);
    }
    unsafe {
        let _ = CloseHandle(process);
    }
    Ok(Outcome::Launched)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_an_ordinary_known_unelevated_launch_is_eligible() {
        let last = Mutex::new(None);
        let reject = |_: String| -> Outcome { panic!("unexpected prompt") };
        for (elevated, result) in [
            (None, Outcome::UnknownElevation),
            (Some(true), Outcome::AlreadyElevated),
        ] {
            assert_eq!(
                request_with(&last, std::iter::empty(), elevated, None, reject),
                result
            );
        }
        for arg in [
            "--no-activate",
            "--uac-requested",
            r"C:\Tool.exe",
            "--unknown",
        ] {
            assert_eq!(
                request_with(
                    &last,
                    std::iter::once(arg.into()),
                    Some(false),
                    None,
                    reject
                ),
                Outcome::Skipped
            );
        }
        for goal in [Symptom::Startup, Symptom::Failure, Symptom::Relaunch] {
            assert_eq!(
                request_with(&last, std::iter::empty(), Some(false), Some(goal), reject),
                Outcome::Skipped
            );
        }
        assert!(last.lock().unwrap().is_none());
    }

    #[test]
    fn only_fixed_guide_flags_survive_a_relaunch() {
        for (goal, expected) in [
            (None, "--uac-requested"),
            (Some(Symptom::Slowdown), "--uac-requested --goal=slow"),
            (Some(Symptom::Popup), "--uac-requested --goal=flash"),
            (Some(Symptom::Impact), "--uac-requested --goal=impact"),
        ] {
            let result = request_with(
                &Mutex::new(None),
                std::iter::empty(),
                Some(false),
                goal,
                |args| {
                    assert_eq!(args, expected);
                    let launch = parse_launch(args.split_whitespace().map(OsString::from));
                    assert_eq!(launch, Launch::Requested(goal));
                    assert_eq!(verify_relaunch(launch, || Some(true)), Ok(goal));
                    assert_eq!(
                        verify_relaunch(launch, || Some(false)),
                        Err(Outcome::Failed)
                    );
                    assert_eq!(
                        verify_relaunch(launch, || None),
                        Err(Outcome::UnknownElevation)
                    );
                    Outcome::Launched
                },
            );
            assert_eq!(result, Outcome::Launched);
        }
    }

    #[test]
    fn ordinary_and_unrecognized_arguments_never_imply_a_relaunch() {
        let unexpected = || -> Option<bool> { panic!("unexpected privilege check") };
        let ordinary = parse_launch(std::iter::empty());
        assert_eq!(ordinary, Launch::Ordinary);
        assert_eq!(verify_relaunch(ordinary, unexpected), Ok(None));
        for args in [
            "--no-activate",
            "--no-activate --uac-requested",
            "--goal=slow",
            "--uac-requested --goal=unknown",
            "--uac-requested --goal=slow --no-activate",
            r"--uac-requested C:\Tool.exe",
            r"--uac-requested --goal=impact C:\Tool.exe",
        ] {
            let launch = parse_launch(args.split_whitespace().map(OsString::from));
            assert_eq!(launch, Launch::Other);
            assert_eq!(verify_relaunch(launch, unexpected), Ok(None));
        }
    }

    #[test]
    fn a_cancelled_prompt_can_be_retried_explicitly_without_duplicate_launches() {
        let last = Mutex::new(None);
        let ask = |answer| request_with(&last, std::iter::empty(), Some(false), None, |_| answer);
        {
            let _in_flight = last.lock().unwrap();
            assert_eq!(ask(Outcome::Launched), Outcome::Skipped);
        }
        assert_eq!(ask(Outcome::Cancelled), Outcome::Cancelled);
        assert_eq!(*last.lock().unwrap(), Some(Outcome::Cancelled));
        assert_eq!(ask(Outcome::Launched), Outcome::Launched);
        assert_eq!(ask(Outcome::Launched), Outcome::Skipped);
    }

    #[test]
    fn shell_errors_and_executable_paths_are_checked_without_launching() {
        assert_eq!(shell_failure(&ERROR_CANCELLED.into()), Outcome::Cancelled);
        assert_eq!(shell_failure(&ERROR_ACCESS_DENIED.into()), Outcome::Denied);
        assert_eq!(shell_failure(&WIN32_ERROR(2).into()), Outcome::Failed);
        assert_eq!(
            executable_directory(Path::new(r"C:\程序 A\WinOrdo.EXE")),
            Some(Path::new(r"C:\程序 A"))
        );
        for path in [r"WinOrdo.exe", r"C:WinOrdo.exe", r"C:\WinOrdo.lnk"] {
            assert_eq!(executable_directory(Path::new(path)), None);
        }
    }

    #[test]
    fn consent_is_explicit_and_scoped_to_one_profile_and_executable() -> Result<()> {
        let root = env::temp_dir().join(format!(
            "winordo-elevation-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        fs::create_dir(&root)?;
        let exe = root.join("程序 A/WinOrdo.exe");
        let first = || Installation::new(root.join("user"), exe.clone()).unwrap();
        let other = || Installation::new(root.join("user"), root.join("B/WinOrdo.exe")).unwrap();
        let path = first().directory.join(FILE);
        assert!(!first().preferred());
        first().save(false)?;
        assert!(!first().directory.exists());
        assert!(Installation::new(".".into(), exe.clone()).is_err());
        assert!(Installation::new(root.clone(), "WinOrdo.exe".into()).is_err());

        first().save(true)?;
        assert!(first().preferred());
        assert!(!other().preferred());
        assert!(!Installation::new(root.join("other-user"), exe.clone())?.preferred());
        other().save(true)?;
        first().save(false)?;
        assert!(!first().preferred());
        assert!(other().preferred());

        fs::write(
            &path,
            format!("request_uac_for = ['{}']\nextra = true", exe.display()),
        )?;
        assert!(!first().preferred());
        fs::write(&path, "request_uac_for = [")?;
        assert!(!first().preferred());
        first().save(true)?;
        assert_eq!(
            fs::read_to_string(path.with_extension("toml.invalid.bak"))?,
            "request_uac_for = ["
        );
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
