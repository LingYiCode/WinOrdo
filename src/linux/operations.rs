//! Read a single systemd unit and apply a user-confirmed operation to its exact name.
use super::{Scope, systemctl};
use anyhow::{Context, Result, ensure};
use std::time::Duration;

const READ_TIMEOUT: Duration = Duration::from_secs(8);
const ACTION_TIMEOUT: Duration = Duration::from_secs(30);
const TEMPLATE_HINT: &str = "这是单元模板，请选择具体实例 / Select an instance of this template";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Start,
    Stop,
    Restart,
    Enable,
    Disable,
}

impl Action {
    fn verb(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
            Self::Enable => "enable",
            Self::Disable => "disable",
        }
    }
}

// systemctl expands globs itself, including after "--". Accept only literal
// service and timer names, preserving systemd's \xHH escapes as written.
fn unit_prefix(name: &str) -> Result<&str> {
    const INVALID: &str = "请选择一个有效的服务或定时器 / Select a single service or timer";
    let prefix = name
        .strip_suffix(".service")
        .or_else(|| name.strip_suffix(".timer"))
        .context(INVALID)?;
    ensure!(
        name.len() <= 255 && !prefix.is_empty() && !prefix.starts_with(['-', '.', '@']),
        INVALID
    );
    let mut bytes = prefix.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'\\' {
            ensure!(
                bytes.next() == Some(b'x')
                    && bytes.next().is_some_and(|b| b.is_ascii_hexdigit())
                    && bytes.next().is_some_and(|b| b.is_ascii_hexdigit()),
                INVALID
            );
        } else {
            ensure!(
                byte.is_ascii_alphanumeric() || b":-_.@".contains(&byte),
                INVALID
            );
        }
    }
    Ok(prefix)
}

// Keep command lines, environment, credentials and journal text out of the
// request itself. The same allowlist controls display order and output.
const FIELDS: &[&str] = &[
    "Id",
    "Description",
    "LoadState",
    "ActiveState",
    "SubState",
    "UnitFileState",
    "Result",
    "MainPID",
    "ActiveEnterTimestamp",
    "StateChangeTimestamp",
    "FragmentPath",
    "DropInPaths",
    "Names",
    "Unit",
    "Triggers",
    "TriggeredBy",
    "LastTriggerUSec",
    "NextElapseUSecRealtime",
    "NextElapseUSecMonotonic",
    "TimersCalendar",
    "TimersMonotonic",
    "Requires",
    "Wants",
    "RequiredBy",
    "WantedBy",
    "After",
    "Before",
    "Conflicts",
];

/// Reject missing or ambiguous state before a write. Timer schedules may
/// contain repeated fields, so check uniqueness only for scalar properties.
fn scalar<'a>(output: &'a str, key: &str) -> Result<&'a str> {
    let mut values = output
        .lines()
        .filter_map(|line| line.split_once('='))
        .filter_map(|(k, v)| (k == key).then_some(v));
    let value = values
        .next()
        .with_context(|| format!("systemctl: missing {key}"))?;
    ensure!(values.next().is_none(), "systemctl: ambiguous {key}");
    Ok(value)
}

// Only the second column is the state. The optional third column is the preset.
fn listed_state<'a>(files: &'a str, name: &str) -> Option<&'a str> {
    let mut rows = files
        .lines()
        .map(str::split_ascii_whitespace)
        .filter_map(|mut row| (row.next()? == name).then_some(row));
    let state = rows.next()?.next()?;
    rows.next().is_none().then_some(state)
}

pub fn details(scope: Scope, name: &str) -> Result<String> {
    details_with(scope, name, systemctl)
}

fn details_with(
    scope: Scope,
    name: &str,
    run: impl FnOnce(Scope, &[&str], Duration) -> Result<String>,
) -> Result<String> {
    if unit_prefix(name)?.ends_with('@') {
        // A bare template has no runtime object for "show" to inspect.
        let files = run(
            scope,
            &["list-unit-files", "--no-legend", "--", name],
            READ_TIMEOUT,
        )?;
        let state = listed_state(&files, name).context("未找到模板 / Template not found")?;
        return Ok(format!(
            "Id={name}\nUnitFileState={state}\n\n{TEMPLATE_HINT}"
        ));
    }
    let properties = format!("--property={}", FIELDS.join(","));
    let output = run(scope, &["show", &properties, "--", name], READ_TIMEOUT)?;
    ensure!(!scalar(&output, "Id")?.is_empty(), "systemctl: missing Id");
    ensure!(
        scalar(&output, "LoadState")? != "not-found",
        "未找到单元 / Unit not found: {name}"
    );
    let mut lines = Vec::new();
    for line in output.lines() {
        if let Some((key, value)) = line.split_once('=')
            && !value.is_empty()
            && value != "[not set]"
            && let Some(index) = FIELDS.iter().position(|&field| field == key)
        {
            lines.push((index, line));
        }
    }
    lines.sort_by_key(|&(index, _)| index);
    Ok(lines
        .into_iter()
        .map(|(_, line)| line)
        .collect::<Vec<_>>()
        .join("\n"))
}

pub fn apply(scope: Scope, name: &str, action: Action) -> Result<()> {
    apply_with(scope, name, action, systemctl)
}

fn apply_with(
    scope: Scope,
    name: &str,
    action: Action,
    mut run: impl FnMut(Scope, &[&str], Duration) -> Result<String>,
) -> Result<()> {
    ensure!(!unit_prefix(name)?.ends_with('@'), TEMPLATE_HINT);
    // Refresh state after confirmation. In particular, show resolves aliases
    // to another Id, which the user must select directly before changing it.
    let output = run(
        scope,
        &[
            "show",
            "--property=Id,LoadState,UnitFileState,CanStart,CanStop,RefuseManualStart,RefuseManualStop",
            "--",
            name,
        ],
        READ_TIMEOUT,
    )?;
    let id = scalar(&output, "Id")?;
    ensure!(
        id == name,
        "请选择真实单元 / Select the resolved unit: {id}"
    );
    let load = scalar(&output, "LoadState")?;
    ensure!(
        load == "loaded",
        "无法更改此单元 / Cannot modify unit: LoadState={load}"
    );
    let state = scalar(&output, "UnitFileState")?;
    ensure!(
        !matches!(state, "masked" | "masked-runtime"),
        "单元已屏蔽 / Unit is masked"
    );
    if matches!(action, Action::Start | Action::Restart) {
        ensure!(
            scalar(&output, "CanStart")? == "yes" && scalar(&output, "RefuseManualStart")? == "no",
            "禁止手动启动 / Manual start is not allowed"
        );
    }
    if matches!(action, Action::Stop | Action::Restart) {
        ensure!(
            scalar(&output, "CanStop")? == "yes" && scalar(&output, "RefuseManualStop")? == "no",
            "禁止手动停止 / Manual stop is not allowed"
        );
    }
    // Persistent actions must not silently cross into runtime enablement or
    // remove linked units after someone else has already disabled this unit.
    let transition = match action {
        Action::Enable => Some(("disabled", "enabled")),
        Action::Disable => Some(("enabled", "disabled")),
        _ => None,
    };
    if let Some((from, _)) = transition {
        ensure!(
            state == from,
            "无法更改启用状态 / Cannot change enablement: UnitFileState={state}"
        );
    }
    // Never add --now or retry a write. A timed-out client may have already
    // submitted the job to systemd.
    run(scope, &[action.verb(), "--", name], ACTION_TIMEOUT)?;
    if let Some((_, expected)) = transition {
        // A successful --user disable can leave the unit enabled globally.
        let unconfirmed = format!(
            "命令已返回，未确认启用状态 / Command returned, enablement unconfirmed: {name}"
        );
        let files = run(
            scope,
            &["list-unit-files", "--no-legend", "--", name],
            READ_TIMEOUT,
        )
        .with_context(|| unconfirmed.clone())?;
        let actual = listed_state(&files, name).unwrap_or("unknown");
        ensure!(actual == expected, "{unconfirmed} (UnitFileState={actual})");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;

    const NAME: &str = r"sync@my\x2ddrive.service";
    const READY: &str = "LoadState=loaded\nUnitFileState=disabled\nCanStart=yes\n\
                         CanStop=yes\nRefuseManualStart=no\nRefuseManualStop=no";

    #[test]
    fn rejects_paths_patterns_and_invalid_names_before_invoking_systemctl() {
        for name in [
            "",
            ".service",
            "user",
            "a.socket",
            "/tmp/a.service",
            "../a.timer",
            "--global.service",
            "-x.service",
            "a.service b.service",
            "a\nb.timer",
            "a;id.timer",
            "a*.service",
            "a?.timer",
            "a[12].service",
            "@one.service",
            r"a\x.service",
            r"a\xfg.timer",
            r"a\folder.service",
            &format!("{}.service", "a".repeat(248)),
        ] {
            assert!(details_with(Scope::User, name, |_, _, _| panic!("{name}")).is_err());
            assert!(
                apply_with(Scope::System, name, Action::Start, |_, _, _| panic!(
                    "{name}"
                ))
                .is_err()
            );
        }
        assert!(unit_prefix(&format!("{}.service", "a".repeat(247))).is_ok());
    }

    #[test]
    fn templates_show_file_state_but_cannot_target_a_default_instance() {
        let name = "worker@.service";
        let text = details_with(Scope::User, name, |scope, args, _| {
            assert_eq!(scope, Scope::User);
            assert_eq!(args, ["list-unit-files", "--no-legend", "--", name]);
            Ok("worker@.service disabled enabled\n".into())
        })
        .unwrap();
        assert!(text.contains("UnitFileState=disabled"));
        assert!(text.contains(TEMPLATE_HINT));
        for action in [Action::Enable, Action::Start, Action::Disable] {
            assert!(apply_with(Scope::User, name, action, |_, _, _| panic!()).is_err());
        }
    }

    #[test]
    fn details_include_schedule_and_relationships_without_commands_or_environment() {
        let text = details_with(Scope::System, "sample.timer", |scope, args, limit| {
            assert_eq!(scope, Scope::System);
            assert_eq!(limit, READ_TIMEOUT);
            assert_eq!(args[0], "show");
            assert_eq!(&args[2..], ["--", "sample.timer"]);
            for private in ["Environment", "ExecStart", "Credential"] {
                assert!(!args[1].contains(private));
            }
            Ok(
                "Id=sample.timer\nLoadState=loaded\nTriggers=sample.service\n\
                Description=Nightly job A=B\nExecStart=secret\nEnvironment=S=secret\n\
                Wants=\nTimersCalendar=first\nTimersCalendar=second\n"
                    .into(),
            )
        })
        .unwrap();
        assert_eq!(
            text,
            "Id=sample.timer\nDescription=Nightly job A=B\nLoadState=loaded\n\
             Triggers=sample.service\nTimersCalendar=first\nTimersCalendar=second"
        );
        assert!(
            details_with(Scope::User, "old.timer", |_, _, _| {
                Ok("Id=old.timer\nLoadState=not-found\n".into())
            })
            .is_err()
        );
    }

    #[test]
    fn each_action_targets_one_literal_instance_in_the_selected_scope_without_now() {
        for scope in [Scope::System, Scope::User] {
            for (action, verb, expected) in [
                (Action::Start, "start", None),
                (Action::Stop, "stop", None),
                (Action::Restart, "restart", None),
                (Action::Enable, "enable", Some("enabled")),
                (Action::Disable, "disable", Some("disabled")),
            ] {
                let mut calls = 0;
                apply_with(scope, NAME, action, |requested, args, limit| {
                    assert_eq!(requested, scope);
                    calls += 1;
                    if calls == 1 {
                        assert_eq!(args[0], "show");
                        assert_eq!(&args[2..], ["--", NAME]);
                        assert_eq!(limit, READ_TIMEOUT);
                        let mut output = format!("Id={NAME}\n{READY}");
                        if action == Action::Disable {
                            output = output.replace("disabled", "enabled");
                        }
                        return Ok(output);
                    }
                    if calls == 3 {
                        assert_eq!(args, ["list-unit-files", "--no-legend", "--", NAME]);
                        assert_eq!(limit, READ_TIMEOUT);
                        return Ok(format!("{NAME} {}\n", expected.unwrap()));
                    }
                    assert_eq!(args, [verb, "--", NAME]);
                    assert_eq!(limit, ACTION_TIMEOUT);
                    Ok(String::new())
                })
                .unwrap();
                assert_eq!(calls, if expected.is_some() { 3 } else { 2 });
            }
        }
    }

    #[test]
    fn failed_preflight_never_issues_a_write() {
        let normal = format!("Id={NAME}\n{READY}");
        for (action, output) in [
            (Action::Start, normal.replace(NAME, "other.service")),
            (Action::Stop, format!("{normal}\nId=other.service")),
            (Action::Enable, normal.replace("loaded", "not-found")),
            (Action::Start, normal.replace("loaded", "masked")),
            (Action::Enable, normal.replace("disabled", "masked-runtime")),
            (Action::Disable, normal.replace("disabled", "static")),
            (Action::Enable, normal.replace("disabled", "enabled")),
            (Action::Disable, normal.clone()),
            (
                Action::Enable,
                normal.replace("disabled", "enabled-runtime"),
            ),
            (
                Action::Disable,
                normal.replace("disabled", "enabled-runtime"),
            ),
            (
                Action::Restart,
                normal.replace("CanStart=yes", "CanStart=no"),
            ),
            (Action::Restart, normal.replace("CanStop=yes", "CanStop=no")),
            (
                Action::Start,
                normal.replace("RefuseManualStart=no", "RefuseManualStart=yes"),
            ),
            (
                Action::Stop,
                normal.replace("RefuseManualStop=no", "RefuseManualStop=yes"),
            ),
            (Action::Restart, String::new()),
        ] {
            let result = apply_with(Scope::System, NAME, action, |_, args, _| {
                assert_eq!(args[0], "show");
                Ok(output.clone())
            });
            assert!(result.is_err(), "{action:?}: {output}");
        }
    }

    #[test]
    fn unconfirmed_enablement_is_reported_without_repeating_the_write() {
        for listing in [
            Ok(format!("{NAME} enabled disabled")),
            Ok(format!("{NAME} enabled-runtime disabled")),
            Ok("other.service disabled".into()),
            Ok(format!("{NAME} disabled\n{NAME} enabled")),
            Ok(String::new()),
            Err("timed out"),
        ] {
            let mut calls = 0;
            let result = apply_with(Scope::User, NAME, Action::Disable, |_, args, _| {
                calls += 1;
                match calls {
                    1 => Ok(format!(
                        "Id={NAME}\nLoadState=loaded\nUnitFileState=enabled"
                    )),
                    2 => {
                        assert_eq!(args, ["disable", "--", NAME]);
                        Ok(String::new())
                    }
                    3 => {
                        assert_eq!(args, ["list-unit-files", "--no-legend", "--", NAME]);
                        listing.clone().map_err(anyhow::Error::msg)
                    }
                    _ => panic!("unexpected retry"),
                }
            });
            let message = format!("{:#}", result.unwrap_err());
            assert!(message.contains("enablement unconfirmed"));
            if let Err(error) = listing {
                assert!(message.contains(error));
            }
            assert_eq!(calls, 3);
        }
    }

    #[test]
    fn failed_commands_are_reported_without_retries_or_elevation() {
        for (fail_at, error) in [
            (1, "manager unavailable"),
            (2, "access denied"),
            (2, "timed out"),
        ] {
            let mut calls = 0;
            let result = apply_with(Scope::System, NAME, Action::Start, |_, _, _| {
                calls += 1;
                if calls == fail_at {
                    bail!("{error}");
                }
                Ok(format!("Id={NAME}\n{READY}"))
            });
            assert_eq!(result.unwrap_err().to_string(), error);
            assert_eq!(calls, fail_at);
        }
    }
}
