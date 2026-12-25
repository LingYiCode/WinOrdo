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

impl Interface {
    pub fn load(dir: &Path) -> Result<Self> {
        match fs::read_to_string(dir.join("interface.toml")) {
            Ok(text) => toml::from_str(&text).context("interface.toml"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        let temp = dir.join(format!(".interface-{}.tmp", std::process::id()));
        fs::write(&temp, toml::to_string_pretty(self)?)?;
        fs::rename(temp, dir.join("interface.toml"))?;
        Ok(())
    }
}

pub const REFRESH_INTERVALS: [u64; 5] = [0, 15, 30, 60, 120];

impl Preferences {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("config.toml");
        let data = match fs::read_to_string(&path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let prefs: Self = toml::from_str(&data).context("config.toml")?;
        ensure!(
            REFRESH_INTERVALS.contains(&prefs.refresh_seconds),
            "Invalid refresh_seconds"
        );
        Ok(prefs)
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        ensure!(
            REFRESH_INTERVALS.contains(&self.refresh_seconds),
            "Invalid refresh_seconds"
        );
        let temp = dir.join(format!(".config-{}.tmp", std::process::id()));
        fs::write(&temp, toml::to_string_pretty(self)?)?;
        fs::rename(temp, dir.join("config.toml"))?;
        Ok(())
    }
}

pub fn data_dir() -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    Ok(exe
        .parent()
        .context("Missing executable directory")?
        .join("winordo-data"))
}
