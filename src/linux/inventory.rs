//! Target systemd 249+ (Ubuntu 22.04 or later). The C-locale tables avoid
//! depending on newer versions of systemctl that support JSON for listings.
use super::{Scope, systemctl};
use anyhow::{Result, bail};
use chrono::NaiveDateTime;
use serde::Serialize;
use std::{collections::BTreeMap, time::Duration};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Kind {
    Service,
    Timer,
}

#[derive(Clone, Debug, Serialize)]
pub struct Unit {
    pub name: String,
    pub description: String,
    pub kind: Kind,
    pub active: String,
    pub sub: String,
    pub load: String,
    pub enabled: String,
    /// UTC Unix seconds, when systemd knows the next/previous occurrence.
    pub next: Option<i64>,
    pub last: Option<i64>,
    pub triggers: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Inventory {
    pub units: Vec<Unit>,
    pub warnings: Vec<String>,
}

type Units = BTreeMap<String, Unit>;

fn entry<'a>(units: &'a mut Units, name: &str) -> Option<&'a mut Unit> {
    let kind = match name.rsplit_once('.')?.1 {
        "service" => Kind::Service,
        "timer" => Kind::Timer,
        _ => return None,
    };
    Some(units.entry(name.into()).or_insert_with(|| Unit {
        name: name.into(),
        description: String::new(),
        kind,
        active: "unknown".into(),
        sub: "unknown".into(),
        load: "unknown".into(),
        enabled: "unknown".into(),
        next: None,
        last: None,
        triggers: Vec::new(),
    }))
}

// Ignore column padding, preserving spaces inside the free-form description.
fn columns<const N: usize>(row: &str) -> Option<([&str; N], &str)> {
    let mut rest = row.trim();
    let mut fields = [""; N];
    for field in &mut fields {
        if rest.is_empty() {
            return None;
        }
        let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        *field = &rest[..end];
        rest = rest[end..].trim_start();
    }
    Some((fields, rest))
}

fn runtime(units: &mut Units, row: &str) -> Option<()> {
    let ([name, load, active, sub], description) = columns(row)?;
    let unit = entry(units, name)?;
    unit.description = description.into();
    unit.load = load.into();
    unit.active = active.into();
    unit.sub = sub.into();
    Some(())
}

fn unit_file(units: &mut Units, row: &str, online: bool) -> Option<()> {
    // Older releases omit the preset column. It is never the current state.
    let ([name, state], _) = columns(row)?;
    let unit = entry(units, name)?;
    unit.enabled = state.into();
    if online && unit.load == "unknown" {
        unit.load = "unloaded".into();
    }
    Some(())
}

fn timestamp(fields: &[&str]) -> Option<i64> {
    let time = format!("{} {}", fields[0], fields[1]);
    Some(
        NaiveDateTime::parse_from_str(&time, "%F %T")
            .ok()?
            .and_utc()
            .timestamp(),
    )
}

fn timer(units: &mut Units, row: &str) -> Option<()> {
    // list-timers combines monotonic and wall-clock schedules. The relative
    // LEFT/PASSED columns have variable lengths, so locate UTC dates instead.
    let fields: Vec<_> = row.split_whitespace().collect();
    let index = fields.iter().position(|f| f.ends_with(".timer"))?;
    let mut dates = fields[..index].windows(3).filter(|t| t[2] == "UTC");
    let next = match fields[0] {
        "-" | "n/a" => None,
        _ => Some(timestamp(dates.next()?)?),
    };
    let last = match dates.next() {
        Some(time) => Some(timestamp(time)?),
        None => None,
    };
    let unit = entry(units, fields[index])?;
    unit.next = next;
    unit.last = last;
    unit.triggers = fields[index + 1..]
        .iter()
        .flat_map(|name| name.split(','))
        .filter(|name| name.contains('.'))
        .map(String::from)
        .collect();
    Some(())
}

fn read_rows(
    command: &str,
    output: Result<String>,
    warnings: &mut Vec<String>,
    mut merge: impl FnMut(&str) -> Option<()>,
) -> bool {
    let text = match output {
        Ok(text) => text,
        Err(error) => {
            warnings.push(format!("{error:#}"));
            return false;
        }
    };
    let skipped = text
        .lines()
        .filter(|row| !row.trim().is_empty() && merge(row).is_none())
        .count();
    if skipped != 0 {
        warnings.push(format!(
            "systemctl {command}: skipped {skipped} unrecognized rows"
        ));
    }
    skipped == 0
}

fn collect(mut list: impl FnMut(&str) -> Result<String>) -> Result<Inventory> {
    let mut units = Units::new();
    let mut warnings = Vec::new();
    let online = read_rows("list-units", list("list-units"), &mut warnings, |row| {
        runtime(&mut units, row)
    });
    let timers = units.values().any(|u| u.kind == Kind::Timer);
    read_rows(
        "list-unit-files",
        list("list-unit-files"),
        &mut warnings,
        |row| unit_file(&mut units, row, online),
    );
    if units.is_empty() && !warnings.is_empty() {
        bail!("{}", warnings.join("\n"));
    }
    if timers {
        read_rows("list-timers", list("list-timers"), &mut warnings, |row| {
            timer(&mut units, row)
        });
    }
    Ok(Inventory {
        units: units.into_values().collect(),
        warnings,
    })
}

/// Read the manager and the installed unit files in at most three subprocesses.
/// If only file enumeration succeeds, runtime state stays unknown.
pub fn inventory(scope: Scope) -> Result<Inventory> {
    collect(|command| {
        let mut args = vec![command, "--all", "--plain", "--no-legend"];
        if command != "list-timers" {
            args.push("--type=service,timer");
        }
        systemctl(scope, &args, Duration::from_secs(8))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combines_loaded_units_with_installed_files_without_per_unit_calls() {
        let mut calls = Vec::new();
        let data = collect(|command| {
            calls.push(command.to_owned());
            let rows = match command {
                "list-units" => {
                    "job@42.service loaded active running My  job\n\
                                 run.timer  loaded active waiting A timer\n"
                }
                "list-unit-files" => {
                    "run.timer enabled disabled\n\
                                      job@.service static\n\
                                      alias.service alias -\n"
                }
                "list-timers" => {
                    "Mon 2024-01-01 00:00:00 UTC 1min 2s left \
                                  Sun 2023-12-31 23:59:01 UTC 1 day ago run.timer job@42.service"
                }
                _ => panic!("unexpected command"),
            };
            Ok(rows.into())
        })
        .unwrap();
        assert_eq!(calls, ["list-units", "list-unit-files", "list-timers"]);
        assert!(data.warnings.is_empty());
        assert_eq!(data.units.len(), 4);
        let alias = &data.units[0];
        assert_eq!(alias.enabled, "alias");
        let template = &data.units[1];
        assert_eq!(template.name, "job@.service");
        assert_eq!(template.load, "unloaded");
        assert_eq!(template.enabled, "static");
        let service = &data.units[2];
        assert_eq!(service.kind, Kind::Service);
        assert_eq!(service.description, "My  job");
        assert_eq!(service.sub, "running");
        assert_eq!(service.enabled, "unknown");
        let timer = &data.units[3];
        assert_eq!(timer.kind, Kind::Timer);
        assert_eq!(timer.enabled, "enabled");
        assert_eq!(timer.active, "active");
        assert_eq!(timer.next, Some(1_704_067_200));
        assert_eq!(timer.last, Some(1_704_067_141));
        assert_eq!(timer.triggers, ["job@42.service"]);
    }

    #[test]
    fn handles_timers_missing_either_or_both_timestamps() {
        let mut units = Units::new();
        timer(
            &mut units,
            "- - Mon 2024-01-01 00:00:00 UTC 1 day ago a.timer a.service",
        )
        .unwrap();
        timer(
            &mut units,
            "Mon 2024-01-01 00:00:00 UTC 3 weeks 2 days - - b.timer b.service",
        )
        .unwrap();
        timer(&mut units, "n/a n/a n/a n/a c.timer -").unwrap();
        assert_eq!(units["a.timer"].next, None);
        assert_eq!(units["a.timer"].last, Some(1_704_067_200));
        assert_eq!(units["b.timer"].next, Some(1_704_067_200));
        assert_eq!(units["b.timer"].last, None);
        assert_eq!(units["c.timer"].next, None);
        assert_eq!(units["c.timer"].last, None);
        assert!(units["c.timer"].triggers.is_empty());
    }

    #[test]
    fn missing_manager_keeps_installed_units_without_claiming_they_are_inactive() {
        let data = collect(|command| match command {
            "list-units" => bail!("Failed to connect to bus"),
            "list-unit-files" => Ok("installed.timer disabled enabled".into()),
            _ => panic!("offline inventory cannot fetch timer details"),
        })
        .unwrap();
        assert_eq!(data.warnings, ["Failed to connect to bus"]);
        assert_eq!(data.units[0].active, "unknown");
        assert_eq!(data.units[0].load, "unknown");
        assert_eq!(data.units[0].enabled, "disabled");
    }

    #[test]
    fn preserves_known_state_when_files_and_timer_queries_fail() {
        let data = collect(|command| match command {
            "list-units" => Ok("bad row\nfailed.timer loaded failed failed Description".into()),
            _ => bail!("{command} timed out"),
        })
        .unwrap();
        assert_eq!(data.units.len(), 1);
        assert_eq!(data.units[0].active, "failed");
        assert_eq!(data.warnings.len(), 3);
        assert!(data.warnings[0].contains("skipped 1"));
        assert!(data.warnings[2].contains("list-timers timed out"));
    }

    #[test]
    fn reports_an_unavailable_manager_separately_from_an_empty_inventory() {
        let error = collect(|command| bail!("{command}: no bus")).unwrap_err();
        assert!(error.to_string().contains("list-units: no bus"));
        assert!(error.to_string().contains("list-unit-files: no bus"));
        let empty = collect(|_| Ok(String::new())).unwrap();
        assert!(empty.units.is_empty());
        assert!(empty.warnings.is_empty());
    }
}
