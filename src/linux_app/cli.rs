//! Read-only terminal access shares the same inventory and filters as GPUI.
use anyhow::{Result, bail, ensure};
use std::io::Write;
use winordo::linux::{self, Kind, Scope, Unit};

const VERSION: &str = concat!("WinOrdo ", env!("CARGO_PKG_VERSION"));
const HELP: &str = "Linux · systemd services and timers

Usage: winordo [--system | --user] [--services | --timers] [--failed]
               [--search TEXT] [--list | --json]

  --system     Inspect the system manager (default)
  --user       Inspect the current user's manager
  --services   Show services only
  --timers     Show timers only
  --failed     Show failed units only
  --search     Match a name or description
  --list       Print the inventory without opening a window
  --json       Print the inventory and warnings as JSON (implies --list)
  --help       Show this help
  --version    Show the program version

Start without --list or --json for the desktop interface. Terminal access is read-only.";

#[derive(Debug, Default, PartialEq)]
pub(super) struct Filter {
    pub kind: Option<Kind>,
    pub failed: bool,
    pub query: String,
}

impl Filter {
    pub fn matches(&self, unit: &Unit) -> bool {
        self.kind.is_none_or(|kind| unit.kind == kind)
            && (!self.failed || unit.active == "failed")
            && (self.query.is_empty()
                || unit.name.to_lowercase().contains(&self.query)
                || unit.description.to_lowercase().contains(&self.query))
    }
}

#[derive(Debug)]
pub(super) struct Options {
    pub scope: Scope,
    pub filter: Filter,
    pub query: String,
    list: bool,
    json: bool,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Option<Options>> {
    let mut scope = None;
    let mut filter = Filter::default();
    let mut query = String::new();
    let mut list = false;
    let mut json = false;
    while let Some(flag) = args.next() {
        match flag.as_str() {
            "-h" | "--help" => {
                println!("{VERSION}\n{HELP}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("{VERSION}");
                return Ok(None);
            }
            "--system" | "--user" => {
                ensure!(scope.is_none(), "Choose either --user or --system");
                scope = Some(if flag == "--user" {
                    Scope::User
                } else {
                    Scope::System
                });
            }
            "--services" | "--timers" => {
                ensure!(
                    filter.kind.is_none(),
                    "Choose either --services or --timers"
                );
                filter.kind = Some(if flag == "--services" {
                    Kind::Service
                } else {
                    Kind::Timer
                });
            }
            "--failed" => filter.failed = true,
            "--search" => {
                query = args
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("Expected text after --search"))?;
                filter.query = query.trim().to_lowercase();
            }
            "--list" => list = true,
            "--json" => json = true,
            _ => bail!("Unknown option {flag:?}. Try winordo --help."),
        }
    }
    Ok(Some(Options {
        scope: scope.unwrap_or(Scope::System),
        filter,
        query,
        list: list || json,
        json,
    }))
}

pub(crate) fn run() -> Result<()> {
    let args = std::env::args_os()
        .skip(1)
        .map(|s| {
            s.into_string()
                .map_err(|_| anyhow::anyhow!("Expected UTF-8 arguments"))
        })
        .collect::<Result<Vec<_>>>()?;
    let Some(options) = parse(args.into_iter())? else {
        return Ok(());
    };
    if !options.list {
        ensure!(
            std::env::var_os("DISPLAY").is_some_and(|s| !s.is_empty())
                || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|s| !s.is_empty()),
            "No graphical display. Use winordo --list or winordo --json."
        );
        return super::desktop(options);
    }
    let mut data = linux::inventory(options.scope)?;
    data.units.retain(|unit| options.filter.matches(unit));
    let mut out = std::io::stdout().lock();
    if options.json {
        serde_json::to_writer(&mut out, &data)?;
        writeln!(out)?;
    } else {
        writeln!(
            out,
            "UNIT\tACTIVE\tSUB\tUNIT FILE\tNEXT (LOCAL)\tDESCRIPTION"
        )?;
        for unit in &data.units {
            writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}",
                unit.name,
                unit.active,
                unit.sub,
                unit.enabled,
                winordo::model::timestamp(unit.next, "%F %T"),
                unit.description
            )?;
        }
        for warning in data.warnings {
            eprintln!("WinOrdo: {warning}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(values: &[&str]) -> Result<Options> {
        Ok(parse(values.iter().map(|s| s.to_string()))?.unwrap())
    }

    #[test]
    fn default_is_the_system_desktop_and_json_never_opens_a_window() {
        let default = flags(&[]).unwrap();
        assert_eq!(default.scope, Scope::System);
        assert!(!default.list);
        let opts = flags(&[
            "--json", "--user", "--timers", "--failed", "--search", " Daily ",
        ])
        .unwrap();
        assert!(opts.list && opts.json);
        assert_eq!(opts.scope, Scope::User);
        assert_eq!(
            opts.filter,
            Filter {
                kind: Some(Kind::Timer),
                failed: true,
                query: "daily".into()
            }
        );
    }

    #[test]
    fn terminal_rejects_conflicting_scopes_and_mutating_commands() {
        for args in [
            &["--system", "--user"][..],
            &["--services", "--timers"],
            &["--search"],
            &["stop", "sshd.service"],
        ] {
            assert!(flags(args).is_err());
        }
    }
}
