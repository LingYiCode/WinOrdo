//! Opt-in is local to this Windows profile, independent of portable UI settings.
use crate::settings::{read_settings, write_settings};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, env, ffi::OsString, path::PathBuf};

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

fn ordinary_start(mut args: impl Iterator<Item = OsString>, elevated: Option<bool>) -> bool {
    // Never retry a marked launch, elevate a file drop or affect --no-activate tests.
    args.next().is_none() && elevated == Some(false)
}

/// Decide whether to ask Windows. This function never starts a process.
pub fn should_request() -> bool {
    ordinary_start(env::args_os().skip(1), super::updates::elevated()) && preferred()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_an_ordinary_known_unelevated_launch_is_eligible() {
        assert!(ordinary_start(std::iter::empty(), Some(false)));
        for level in [None, Some(true)] {
            assert!(!ordinary_start(std::iter::empty(), level));
        }
        for arg in [
            "--no-activate",
            "--uac-requested",
            r"C:\Tool.exe",
            "--unknown",
        ] {
            assert!(!ordinary_start(std::iter::once(arg.into()), Some(false)));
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
