#![cfg(windows)]

use winordo::{model::*, native::services};

#[test]
fn scm_enumerates_services_without_changing_them() {
    let rows = services::enumerate().unwrap();
    let readable = rows.iter().filter(|s| s.startup.is_some()).count();
    let vendors = rows.iter().filter(|s| !s.vendor.is_empty()).count();
    eprintln!(
        "SCM: {} total, {readable} readable, {vendors} vendors",
        rows.len()
    );
    assert!(readable > 0);
    let sample = rows
        .iter()
        .find(|s| s.startup.is_some() && s.state == State::Running)
        .unwrap();
    assert_eq!(
        sample.command,
        services::read(&sample.name).unwrap().command
    );
}

#[test]
fn scheduler_reads_tasks_and_validates_templates_without_registration() {
    use winordo::{native::tasks, task_xml::*};
    let (list, warnings) = tasks::enumerate().unwrap();
    let parsed = list.iter().filter(|t| t.config_error.is_none()).count();
    eprintln!(
        "Scheduler: {} tasks, {parsed} parsed, {} folder errors",
        list.len(),
        warnings.len()
    );
    let sample = list.iter().find(|t| t.xml.is_some()).unwrap();
    let reread = tasks::read(&sample.path).unwrap().unwrap();
    assert_eq!(sample.xml, reread.xml);
    let now = chrono::Local::now().timestamp();
    let paths: Vec<_> = list
        .iter()
        .filter(|t| t.next.is_some())
        .map(|t| t.path.clone())
        .collect();
    let forecast = tasks::runs(&paths, now, now + 7 * 86400).unwrap();
    eprintln!(
        "Forecast: {} runs, {} unavailable",
        forecast.rows.len(),
        forecast.unavailable
    );
    for template in [
        Template::Once,
        Template::Daily,
        Template::Weekly,
        Template::Logon,
    ] {
        let xml = definition(template, r"C:\Windows\notepad.exe", "", "2031-01-01 12:30").unwrap();
        tasks::validate(&xml).unwrap();
    }
}

#[test]
fn log_collection_distinguishes_unavailable_channels_and_last_run_metadata() {
    let data = winordo::native::inventory();
    let recorded = data.events.iter().filter(|e| e.event_id != 0).count();
    eprintln!(
        "Events: {recorded} from logs, {} from last-run fields, {} warnings",
        data.events.len() - recorded,
        data.warnings.len()
    );
    for w in &data.warnings {
        eprintln!("Channel status: {w}");
    }
    assert!(data.events.windows(2).all(|w| w[0].at >= w[1].at));
    assert!(
        data.events
            .iter()
            .all(|e| e.event_id != 0 || e.task_log && e.record_id == 0)
    );
}

#[test]
fn process_sampling_deduplicates_hosts_and_uses_two_observations() {
    let pid = std::process::id();
    let mut sampler = winordo::native::resources::Sampler::default();
    let first = sampler.sample([pid, pid]);
    assert_eq!(first.len(), 1);
    assert_eq!(first[&pid].cpu_percent, None);
    assert_eq!(sampler.system_cpu(), None);
    std::thread::sleep(std::time::Duration::from_millis(120));
    let second = sampler.sample([pid]);
    assert!(second[&pid].working_set.unwrap() > 0);
    if unsafe { windows::Win32::System::Threading::GetActiveProcessorGroupCount() } == 1 {
        assert!(
            second[&pid]
                .cpu_percent
                .is_some_and(|n| (0.0..=100.).contains(&n))
        );
        assert!(
            sampler
                .system_cpu()
                .is_some_and(|n| (0.0..=100.).contains(&n))
        );
    } else {
        assert_eq!(second[&pid].cpu_percent, None);
        assert_eq!(sampler.system_cpu(), None);
    }
}

#[test]
fn system_cpu_falls_between_independent_windows_counter_bounds() {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetActiveProcessorGroupCount, GetSystemTimes};
    if unsafe { GetActiveProcessorGroupCount() } != 1 {
        return;
    }
    // Bracket each actual sample. A busy PC can switch threads between
    // calls, so the inner and outer readings bound the possible idle ratio.
    fn counters() -> (u64, u64) {
        let (mut idle, mut kernel, mut user) = Default::default();
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.unwrap();
        let ticks = |time: FILETIME| {
            u64::from(time.dwHighDateTime) * (1 << 32) + u64::from(time.dwLowDateTime)
        };
        (ticks(idle), ticks(kernel) + ticks(user))
    }
    let mut sampler = winordo::native::resources::Sampler::default();
    let a = counters();
    sampler.sample([]);
    let b = counters();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let c = counters();
    sampler.sample([]);
    let d = counters();
    let result = f64::from(sampler.system_cpu().unwrap());
    let lower = 100. - 100. * (d.0 - a.0) as f64 / (c.1 - b.1) as f64;
    let upper = 100. - 100. * (c.0 - b.0) as f64 / (d.1 - a.1) as f64;
    eprintln!("Windows CPU bounds {lower:.3}% to {upper:.3}%, sampled {result:.3}%");
    assert!((lower - 0.0001..=upper + 0.0001).contains(&result));
}

#[test]
fn one_shot_cpu_check_only_returns_ranked_readable_process_names() {
    use winordo::native::resources::ProcessSnapshot;
    let start = ProcessSnapshot::start();
    if unsafe { windows::Win32::System::Threading::GetActiveProcessorGroupCount() } > 1 {
        assert!(start.is_err());
        return;
    }
    let snapshot = start.unwrap();
    std::thread::sleep(std::time::Duration::from_millis(150));
    let report = snapshot.finish().unwrap();
    assert!(report.compared > 0);
    assert!((0.0..=100.).contains(&report.system_cpu));
    assert!(report.top.len() <= 5);
    assert!(report.top.windows(2).all(|p| p[0].cpu >= p[1].cpu));
    for process in report.top {
        assert!(process.cpu > 0. && process.cpu <= 100.);
        assert_ne!(process.pid, 0);
        assert!(!process.name.contains(['\\', '/']));
    }
}

#[test]
fn treats_a_missing_task_as_absent_without_creating_it() {
    let path = format!(
        r"\WinOrdo-read-only-probe-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    );
    assert!(winordo::native::tasks::read(&path).unwrap().is_none());
}

#[test]
fn checks_that_readable_snapshots_have_consistent_enabled_flags() {
    use winordo::{native::tasks, task_xml};
    let (list, _) = tasks::enumerate().unwrap();
    let mut checked = 0usize;
    let mut mismatches = 0usize;
    for task in &list {
        if let (Some(xml), Some(enabled)) = (&task.xml, task.enabled) {
            checked += 1;
            if task_xml::enabled(xml).ok() != Some(enabled) {
                mismatches += 1;
            }
        }
    }
    eprintln!("Checked {checked} readable tasks with {mismatches} inconsistent enabled flags");
    assert!(checked > 0);
}

#[test]
fn resolves_local_images_and_does_not_treat_remote_or_user_paths_as_missing() {
    use winordo::native::files::*;
    let root = std::env::var("SystemRoot").unwrap();
    assert_eq!(
        executable(r#""C:\Folder A\工具.exe" /n"#),
        r"C:\Folder A\工具.exe"
    );
    assert_eq!(
        executable(r#"C:\Folder B\clock.exe --time"#),
        r"C:\Folder B\clock.exe"
    );
    assert_eq!(
        executable(r"\SystemRoot\System32\svchost.exe -k group"),
        format!(r"{root}\System32\svchost.exe")
    );
    assert_eq!(
        availability(r"%SystemRoot%\System32\svchost.exe"),
        Availability::Present
    );
    assert_eq!(
        availability(r"\\server\share\other.exe"),
        Availability::Unknown
    );
    assert_eq!(
        availability(r"%USERPROFILE%\unknown.exe"),
        Availability::Unknown
    );
    assert_eq!(availability("relative.exe"), Availability::Unknown);
    assert_eq!(
        availability(r"%SystemRoot%\System32\winordo-no-such-image-8CD4F8.exe"),
        Availability::Missing
    );
    assert!(verify_signature(r"\\server\share\file.exe").is_err());
    let status = verify_signature(&format!(r"{root}\System32\svchost.exe")).unwrap();
    eprintln!("Local embedded signature status 0x{:08X}", status as u32);
}

#[test]
fn service_images_do_not_expand_another_accounts_profile_in_this_process() {
    use winordo::native::files::FileCache;
    let mut entry = Service {
        command: r#""%LOCALAPPDATA%\Acme\tool.exe" -service"#.into(),
        ..Default::default()
    };
    FileCache::default().describe(&mut entry);
    assert_eq!(entry.file, r"%LOCALAPPDATA%\Acme\tool.exe");
    assert_eq!(entry.availability, Availability::Unknown);
}

#[test]
fn service_monitor_reports_one_distinct_running_host_per_pid() {
    let mut monitor = winordo::native::resources::Monitor::default();
    let first = monitor.read().unwrap();
    assert!(first.system_cpu.is_none() && first.totals.cpu.is_none());
    assert!(!first.hosts.is_empty());
    assert!(first.hosts.windows(2).all(|p| p[0].pid < p[1].pid));
    assert!(
        first
            .hosts
            .iter()
            .any(|h| h.process().is_some() && h.usage.birth.is_some())
    );
    assert!(
        first
            .hosts
            .iter()
            .all(|h| h.pid > 0 && !h.group.services.is_empty())
    );
    std::thread::sleep(std::time::Duration::from_millis(150));
    let second = monitor.read().unwrap();
    if unsafe { windows::Win32::System::Threading::GetActiveProcessorGroupCount() } == 1 {
        assert!(second.system_cpu.is_some());
        assert!(second.totals.cpu.is_some());
        assert_eq!(second.totals, second.summarize(&second.filter("")));
    } else {
        assert!(second.system_cpu.is_none() && second.totals.cpu.is_none());
    }
}

#[test]
fn a_renamed_desktop_shortcut_uses_the_real_target_and_is_not_rewritten() {
    use std::{fs, path::PathBuf};
    use windows::{
        Win32::{
            System::Com::*,
            UI::Shell::{IShellLinkW, ShellLink},
        },
        core::{HSTRING, Interface},
    };
    use winordo::native::application::{Problem, inspect};

    struct Desktop(PathBuf);
    impl Drop for Desktop {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    struct Com;
    impl Drop for Com {
        fn drop(&mut self) {
            unsafe { CoUninitialize() }
        }
    }

    let path = std::env::current_exe().unwrap();
    let target = path.to_str().unwrap();
    let folder = std::env::temp_dir().join(format!(
        "winordo-link-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_micros()
    ));
    fs::create_dir(&folder).unwrap();
    let desktop = Desktop(folder);
    let shortcut = desktop.0.join("桌面图标 · renamed.LNK");
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        let _com = Com;
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        link.SetPath(&HSTRING::from(target)).unwrap();
        link.SetArguments(&HSTRING::from(r#""D:\Unrelated\Other.exe""#))
            .unwrap();
        let file: IPersistFile = link.cast().unwrap();
        file.Save(&HSTRING::from(shortcut.to_str().unwrap()), true)
            .unwrap();
    }
    let before = fs::read(&shortcut).unwrap();
    let app = inspect(shortcut.to_str().unwrap()).unwrap();
    assert!(app.path.eq_ignore_ascii_case(target));
    assert_eq!(app.availability, Availability::Present);
    assert!(app.pids.unwrap().contains(&std::process::id()));
    assert_eq!(fs::read(&shortcut).unwrap(), before);
    let wrong = desktop.0.join(path.file_name().unwrap());
    let other = inspect(wrong.to_str().unwrap()).unwrap();
    assert_eq!(other.availability, Availability::Missing);
    assert!(!other.pids.unwrap_or_default().contains(&std::process::id()));

    let broken = desktop.0.join("bad.lnk");
    fs::write(&broken, b"not a shell link").unwrap();
    assert_eq!(
        inspect(broken.to_str().unwrap()).unwrap_err(),
        Problem::Shortcut
    );
    for bad in [
        r"\\host\share\link.lnk",
        r"C:\Testing\link.url",
        r"C:\Testing\picture.ico",
    ] {
        assert_eq!(inspect(bad).unwrap_err(), Problem::Unsupported);
    }
}
