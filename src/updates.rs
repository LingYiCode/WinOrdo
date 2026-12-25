//! Stable release discovery. Only a validated version and a check time are cached.
use crate::settings::{read_settings, write_settings};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::LazyLock, time::Duration};

pub const PROJECT: &str = env!("CARGO_PKG_REPOSITORY");
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const OPTIONS: &str = "updates.toml";
const STARTUP_DELAY: u64 = 60;
const DAILY: u64 = 24 * 60 * 60;
const RETRY: u64 = 6 * 60 * 60;

pub static CURRENT: LazyLock<Version> =
    LazyLock::new(|| Version::parse(VERSION).expect("Cargo package version is a valid semver"));

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    Network,
    Timeout,
    SecureConnection,
    Limited,
    Unavailable,
    InvalidResponse,
}

pub type Check = Result<Version, Failure>;

fn stable(version: &Version) -> bool {
    version.pre.is_empty() && version.build.is_empty()
}

/// GitHub's "latest" link points at the selected full release. The redirect
/// itself is never followed, displayed, stored or passed to a browser.
pub fn parse_latest(status: u32, location: &str) -> Check {
    match status {
        301 | 302 | 303 | 307 | 308 => {}
        403 | 429 => return Err(Failure::Limited),
        404 | 500..=599 => return Err(Failure::Unavailable),
        _ => return Err(Failure::InvalidResponse),
    }
    let project = PROJECT
        .strip_prefix("https://github.com")
        .ok_or(Failure::InvalidResponse)?;
    let path = location
        .strip_prefix("https://github.com")
        .unwrap_or(location);
    path.strip_prefix(project)
        .and_then(|s| s.strip_prefix("/releases/tag/v"))
        .and_then(|number| Version::parse(number).ok())
        .filter(stable)
        .ok_or(Failure::InvalidResponse)
}

/// Only build links on this repository, even for a cached result.
pub fn release_url(version: &Version) -> String {
    format!("{PROJECT}/releases/tag/v{version}")
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Updates {
    pub automatic: bool,
    pub checked_at: Option<i64>,
    pub latest: Option<Version>,
    pub failure: Option<Failure>,
}

impl Default for Updates {
    fn default() -> Self {
        Self {
            automatic: true,
            checked_at: None,
            latest: None,
            failure: None,
        }
    }
}

impl Updates {
    pub fn load(dir: &Path) -> anyhow::Result<Self> {
        let mut state: Self = read_settings(dir, OPTIONS)?;
        // Discard only an inconsistent cache. Keep an explicit opt-out.
        if state.checked_at.is_none_or(|t| t <= 0)
            || state.latest.as_ref().is_some_and(|v| !stable(v))
            || (state.latest.is_none() && state.failure.is_none())
        {
            state = Self {
                automatic: state.automatic,
                ..Self::default()
            };
        }
        Ok(state)
    }

    pub fn save(&self, dir: &Path) -> anyhow::Result<()> {
        write_settings(dir, OPTIONS, self)
    }

    pub fn record(&mut self, now: i64, check: Check) {
        self.checked_at = Some(now);
        // Keep a known upgrade visible if a later request fails.
        match check {
            Ok(version) => {
                self.latest = Some(version);
                self.failure = None;
            }
            Err(error) => self.failure = Some(error),
        }
    }

    pub fn available(&self) -> Option<&Version> {
        self.latest.as_ref().filter(|v| *v > &*CURRENT)
    }

    /// Runs once per scheduled check, including after a restart. Clock rollback
    /// must not suppress all further checks or trigger repeated requests.
    pub fn delay(&self, now: i64, tour_complete: bool) -> Option<Duration> {
        if !self.automatic || !tour_complete {
            return None;
        }
        let interval = if self.failure.is_some() { RETRY } else { DAILY };
        let left = self
            .checked_at
            .filter(|at| *at <= now)
            .map_or(0, |at| interval.saturating_sub(now.abs_diff(at)));
        Some(Duration::from_secs(left.max(STARTUP_DELAY)))
    }
}
