use semver::Version;
use std::{fs, time::Duration};
use winordo::updates::{CURRENT, Failure, PROJECT, Updates, parse_latest, release_url};

#[test]
fn checks_only_the_official_repository_and_full_release_tags() {
    let expected = Version::new(0, 2, 10);
    assert_eq!(
        parse_latest(302, &release_url(&expected)),
        Ok(expected.clone())
    );
    assert_eq!(
        parse_latest(307, "/LingYiCode/WinOrdo/releases/tag/v0.2.10"),
        Ok(expected)
    );
    for location in [
        "http://github.com/LingYiCode/WinOrdo/releases/tag/v9.9.9",
        "https://github.com.example.org/LingYiCode/WinOrdo/releases/tag/v9.9.9",
        "https://github.com/LingYiCode/Other/releases/tag/v9.9.9",
        "https://github.com/SomeoneElse/WinOrdo/releases/tag/v9.9.9",
        "//github.com/LingYiCode/WinOrdo/releases/tag/v9.9.9",
        "/LingYiCode/WinOrdo/releases/tag/v0.2.6-beta.1",
        "/LingYiCode/WinOrdo/releases/tag/v0.2.6+custom",
        "/LingYiCode/WinOrdo/releases/tag/v0.2.6/extra",
        "/LingYiCode/WinOrdo/releases/tag/v0.2.6?redirect=1",
        "/LingYiCode/WinOrdo/releases/tag/v00.02.06",
        "/LingYiCode/WinOrdo/releases/tag/v0.2",
        "/LingYiCode/WinOrdo/releases",
        "",
    ] {
        assert_eq!(
            parse_latest(302, location),
            Err(Failure::InvalidResponse),
            "{location}"
        );
    }
}

#[test]
fn blocked_or_unexpected_responses_are_not_reported_as_up_to_date() {
    let release = format!("{PROJECT}/releases/tag/v{}", *CURRENT);
    assert_eq!(parse_latest(200, &release), Err(Failure::InvalidResponse));
    assert_eq!(parse_latest(429, ""), Err(Failure::Limited));
    assert_eq!(parse_latest(403, ""), Err(Failure::Limited));
    assert_eq!(parse_latest(503, ""), Err(Failure::Unavailable));
}

#[test]
fn guide_and_opt_out_prevent_automatic_requests_but_allow_manual_results() {
    let mut state = Updates::default();
    assert_eq!(state.delay(10_000, false), None);
    assert_eq!(state.delay(10_000, true), Some(Duration::from_secs(60)));
    state.automatic = false;
    state.record(10_000, Ok(CURRENT.clone()));
    assert_eq!(state.delay(100_000, true), None);
    assert!(state.available().is_none());
    assert_eq!(state.latest.as_ref(), Some(&*CURRENT));
}

#[test]
fn checks_resume_from_completion_and_back_off_after_a_failure() {
    let mut state = Updates::default();
    state.record(100, Ok(CURRENT.clone()));
    assert_eq!(
        state.delay(220, true),
        Some(Duration::from_secs(86400 - 120))
    );
    state.record(240, Err(Failure::Network));
    assert_eq!(state.delay(241, true), Some(Duration::from_secs(21600 - 1)));
    assert_eq!(state.delay(22000, true), Some(Duration::from_secs(60)));
    assert_eq!(state.delay(1, true), Some(Duration::from_secs(60)));
    state.record(24000, Ok(CURRENT.clone()));
    assert_eq!(state.failure, None);
    assert_eq!(state.delay(24000, true), Some(Duration::from_secs(86400)));
}

#[test]
fn successful_checks_replace_old_results_while_failure_keeps_a_known_upgrade() {
    let mut state = Updates::default();
    let future = Version::new(CURRENT.major, CURRENT.minor, CURRENT.patch + 10);
    state.record(10, Ok(future.clone()));
    assert_eq!(state.available(), Some(&future));
    state.record(20, Err(Failure::Timeout));
    assert_eq!(state.available(), Some(&future));
    assert_eq!(state.failure, Some(Failure::Timeout));
    state.record(30, Ok(CURRENT.clone()));
    assert!(state.available().is_none());
    state.record(40, Ok(Version::new(0, 0, 0)));
    assert!(state.available().is_none());
}

#[test]
fn update_settings_survive_restart_without_changing_other_preferences() {
    let dir = std::env::temp_dir().join(format!("winordo-update-test-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    assert_eq!(Updates::load(&dir).unwrap(), Updates::default());
    let mut state = Updates {
        automatic: false,
        ..Updates::default()
    };
    state.record(100, Ok(CURRENT.clone()));
    state.save(&dir).unwrap();
    assert_eq!(Updates::load(&dir).unwrap(), state);
    assert!(!dir.join("config.toml").exists());
    fs::write(
        dir.join("updates.toml"),
        "automatic = false\nlatest = \"9.0.0-beta.1\"\nchecked_at = 10",
    )
    .unwrap();
    let cleaned = Updates::load(&dir).unwrap();
    assert!(!cleaned.automatic);
    assert!(cleaned.latest.is_none());
    fs::write(dir.join("updates.toml"), "automatic = 1\n").unwrap();
    assert!(Updates::load(&dir).is_err());
    fs::remove_file(dir.join("updates.toml")).unwrap();
    fs::remove_dir(dir).unwrap();
}

#[cfg(windows)]
#[test]
#[ignore = "contacts GitHub using Windows HTTPS"]
fn github_redirect_reports_a_stable_winordo_release() {
    let release = winordo::native::updates::latest().expect("GitHub latest release");
    eprintln!("Latest stable release v{release}");
    assert!(release.pre.is_empty() && release.build.is_empty());
}
