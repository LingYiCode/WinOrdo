use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Zh,
    En,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub theme: Theme,
    pub language: Language,
    /// Zero means manual refresh. Process sampling runs separately.
    pub refresh_seconds: u64,
}

/// Keep the original portable config readable by 0.1. A user can roll back
/// the executable without losing their language, theme or refresh settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Interface {
    pub guide_completed: bool,
    /// None inherits Windows. Some(false) enables animations in this application only.
    pub reduced_motion: Option<bool>,
    pub dense_rows: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Accent {
    #[default]
    Azure,
    Iris,
    Lagoon,
    Berry,
}

/// Earlier versions reject unknown fields in their settings. Keep these
/// visual options separate so a rollback preserves the tour and preferences.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Appearance {
    pub accent: Accent,
    pub large_rows: bool,
}

pub(crate) fn read_settings<T: DeserializeOwned + Default>(dir: &Path, name: &str) -> Result<T> {
    match fs::read_to_string(dir.join(name)) {
        Ok(text) => toml::from_str(&text).with_context(|| name.to_owned()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.into()),
    }
}

fn backup_invalid(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let mut create = fs::OpenOptions::new();
    create.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        create.mode(0o600);
    }
    let mut path = dir.join(format!("{name}.invalid.bak"));
    let mut number = 0;
    let mut file = loop {
        match create.open(&path) {
            Ok(file) => break file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists && path.is_file() => {
                number += 1;
                path.set_file_name(format!("{name}.invalid.{number}.bak"));
            }
            Err(e) => return Err(e),
        }
    };
    if let Err(error) = file.write_all(bytes).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(error);
    }
    Ok(())
}

pub(crate) fn write_settings<T: Serialize + DeserializeOwned>(
    dir: &Path,
    name: &str,
    value: &T,
) -> Result<()> {
    write_validated_settings(dir, name, value, |_| Ok(()))
}

fn write_validated_settings<T: Serialize + DeserializeOwned>(
    dir: &Path,
    name: &str,
    value: &T,
    validate: fn(&T) -> Result<()>,
) -> Result<()> {
    validate(value)?;
    let contents = toml::to_string_pretty(value)?;
    fs::create_dir_all(dir)?;
    let path = dir.join(name);
    // Check the file at save time. A newer version may have added unsupported fields.
    match fs::read(&path) {
        Ok(bytes) => {
            if !toml::from_slice::<T>(&bytes).is_ok_and(|old| validate(&old).is_ok()) {
                backup_invalid(dir, name, &bytes)
                    .with_context(|| format!("Cannot back up invalid {name}"))?;
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound && !path.is_symlink() => {}
        Err(e) => return Err(e).with_context(|| format!("Cannot read {name} before saving")),
    }
    let temp = dir.join(format!(".{name}-{}.tmp", std::process::id()));
    fs::write(&temp, contents)?;
    if let Err(error) = fs::rename(&temp, path) {
        let _ = fs::remove_file(temp);
        return Err(error.into());
    }
    Ok(())
}

impl Appearance {
    pub fn load(dir: &Path) -> Result<Self> {
        read_settings(dir, "appearance.toml")
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        write_settings(dir, "appearance.toml", self)
    }
}

impl Interface {
    pub fn load(dir: &Path) -> Result<Self> {
        read_settings(dir, "interface.toml")
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        write_settings(dir, "interface.toml", self)
    }
}

pub const REFRESH_INTERVALS: [u64; 5] = [0, 15, 30, 60, 120];

#[derive(Debug)]
pub struct InvalidRefreshInterval;

impl std::fmt::Display for InvalidRefreshInterval {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Invalid refresh_seconds")
    }
}

impl std::error::Error for InvalidRefreshInterval {}

impl Preferences {
    fn validate(&self) -> Result<()> {
        ensure!(
            REFRESH_INTERVALS.contains(&self.refresh_seconds),
            InvalidRefreshInterval
        );
        Ok(())
    }

    pub fn load(dir: &Path) -> Result<Self> {
        let prefs: Self = read_settings(dir, "config.toml")?;
        prefs.validate()?;
        Ok(prefs)
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        write_validated_settings(dir, "config.toml", self, Self::validate)
    }
}

pub fn data_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe
        .parent()
        .context("Missing executable directory")?
        .join("winordo-data"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_refresh_interval_retains_its_type_and_diagnostic() {
        let prefs = Preferences {
            refresh_seconds: 1,
            ..Default::default()
        };
        let error = prefs.validate().unwrap_err();
        assert!(error.is::<InvalidRefreshInterval>());
        assert_eq!(error.to_string(), "Invalid refresh_seconds");
    }
}
