//! Native systemd adapter. Commands always target the requested manager.
mod inventory;
mod operations;

pub use inventory::{Inventory, Kind, Unit, inventory};
pub use operations::{Action, apply, details};

use anyhow::{Context, Result, bail};
use serde::Serialize;
use std::{
    io::{self, Read},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum Scope {
    System,
    User,
}

impl Scope {
    pub fn flag(self) -> &'static str {
        match self {
            Self::System => "--system",
            Self::User => "--user",
        }
    }
}

fn drain(mut pipe: impl Read + Send + 'static) -> thread::JoinHandle<io::Result<String>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        pipe.read_to_end(&mut bytes)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    })
}

/// Never invoke a shell or prompt for credentials.
fn systemctl(scope: Scope, args: &[&str], timeout: Duration) -> Result<String> {
    run(Command::new("systemctl"), scope, args, timeout)
}

fn run(mut program: Command, scope: Scope, args: &[&str], timeout: Duration) -> Result<String> {
    let command = format!(
        "systemctl {} {}",
        scope.flag(),
        args.first().copied().unwrap_or("")
    );
    let mut child = program
        .args([scope.flag(), "--no-pager", "--no-ask-password", "--full"])
        .args(args)
        .env("LC_ALL", "C")
        .env("TZ", "UTC")
        .env("SYSTEMD_COLORS", "0")
        .env("SYSTEMD_URLIFY", "0")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("Cannot start {command}"))?;
    // Drain both pipes while the process runs. Keep the deadline in force
    // even if a helper outlives systemctl and retains an inherited pipe.
    let out = drain(child.stdout.take().expect("piped stdout"));
    let err = drain(child.stderr.take().expect("piped stderr"));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()?
            && out.is_finished()
            && err.is_finished()
        {
            break status;
        }
        if start.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            bail!(
                "{command} timed out after {} seconds",
                timeout.as_secs_f32()
            );
        }
        thread::sleep(Duration::from_millis(10));
    };
    let stderr = err.join().expect("systemctl stderr reader")?;
    if !status.success() {
        bail!("{command} failed ({status}): {}", stderr.trim());
    }
    Ok(out.join().expect("systemctl stdout reader")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake(script: &str) -> Command {
        let mut program = Command::new("/bin/sh");
        program.args(["-c", script, "systemctl"]);
        program
    }

    #[test]
    fn missing_executable_is_reported_with_the_requested_scope_and_command() {
        let mut program = Command::new("systemctl");
        program.env("PATH", "/dev/null");
        let error = run(
            program,
            Scope::System,
            &["list-units"],
            Duration::from_secs(1),
        )
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Cannot start systemctl --system list-units")
        );
    }

    #[test]
    fn returns_bus_diagnostics_instead_of_accepting_partial_stdout() {
        let program = fake("echo partial; echo 'Failed to connect to bus' >&2; exit 1");
        let error = run(
            program,
            Scope::User,
            &["list-units"],
            Duration::from_secs(2),
        )
        .unwrap_err();
        let message = error.to_string();
        assert!(message.contains("--user list-units"));
        assert!(message.contains("Failed to connect to bus"));
        assert!(!message.contains("partial"));
    }

    #[test]
    fn stops_a_stalled_client_at_the_deadline() {
        let start = Instant::now();
        let error = run(
            fake("exec /bin/sleep 10"),
            Scope::System,
            &["list-units"],
            Duration::from_millis(50),
        )
        .unwrap_err();
        assert!(error.to_string().contains("timed out"));
        assert!(start.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn captures_large_listings_and_applies_noninteractive_options() {
        let program = fake(
            r#"echo "$LC_ALL $TZ $@"; head -c 262144 /dev/zero >&2; head -c 262144 /dev/zero"#,
        );
        let output = run(
            program,
            Scope::User,
            &["list-units"],
            Duration::from_secs(5),
        )
        .unwrap();
        let prefix = "C UTC --user --no-pager --no-ask-password --full list-units\n";
        assert!(output.starts_with(prefix));
        assert_eq!(output.len(), prefix.len() + 262144);
    }
}
