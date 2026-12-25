use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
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

pub(crate) fn read_settings<T: serde::de::DeserializeOwned + Default>(
    dir: &Path,
    name: &str,
) -> Result<T> {
    match fs::read_to_string(dir.join(name)) {
        Ok(text) => toml::from_str(&text).with_context(|| name.to_owned()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        Err(e) => Err(e.into()),
    }
}

pub(crate) fn write_settings(dir: &Path, name: &str, value: &impl Serialize) -> Result<()> {
    fs::create_dir_all(dir)?;
    let temp = dir.join(format!(".{name}-{}.tmp", std::process::id()));
    fs::write(&temp, toml::to_string_pretty(value)?)?;
    if let Err(error) = fs::rename(&temp, dir.join(name)) {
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

impl Preferences {
    pub fn load(dir: &Path) -> Result<Self> {
        let prefs: Self = read_settings(dir, "config.toml")?;
        ensure!(
            REFRESH_INTERVALS.contains(&prefs.refresh_seconds),
            "Invalid refresh_seconds"
        );
        Ok(prefs)
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        ensure!(
            REFRESH_INTERVALS.contains(&self.refresh_seconds),
            "Invalid refresh_seconds"
        );
        write_settings(dir, "config.toml", self)
    }
}

pub fn data_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe
        .parent()
        .context("Missing executable directory")?
        .join("winordo-data"))
}
