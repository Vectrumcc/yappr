//! Starting with the desktop, through a systemd user service.

use crate::subprocess;
use anyhow::{Context, Result, bail};
use std::{path::PathBuf, process::Command, time::Duration};

pub const UNIT: &str = "yappr.service";

fn systemctl(arguments: &[&str]) -> std::io::Result<subprocess::Output> {
    let mut command = Command::new("systemctl");
    command.arg("--user").args(arguments);
    subprocess::run(command, None, Duration::from_secs(5))
}

pub fn is_enabled() -> bool {
    systemctl(&["is-enabled", "--quiet", UNIT]).is_ok_and(|o| o.status.success())
}

/// Takes effect at the next login. The running process is left alone.
pub fn set_enabled(on: bool) -> Result<()> {
    let verb = if on { "enable" } else { "disable" };
    let output = systemctl(&[verb, UNIT]).context("systemctl can't run")?;
    if !output.status.success() {
        bail!("starting at login can't be changed: {}", output.complaint());
    }
    Ok(())
}

/// Starts the service if it is installed.
pub fn start() -> bool {
    systemctl(&["start", UNIT]).is_ok_and(|o| o.status.success())
}

fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".config")))
}

/// The old app started from an autostart entry. Whoever used that wants the
/// new one started too.
pub fn replace_old_autostart() {
    let Some(entry) = config_home().map(|c| c.join("autostart/yappr.desktop")) else {
        return;
    };
    let Ok(text) = std::fs::read_to_string(&entry) else {
        return;
    };
    if !text
        .lines()
        .any(|l| l.starts_with("Exec=") && l.contains("yappr"))
    {
        return;
    }
    // Only once there is something to replace it with.
    match set_enabled(true) {
        Ok(()) => match std::fs::remove_file(&entry) {
            Ok(()) => log::info!("the systemd service replaces the old autostart entry"),
            Err(e) => log::warn!("the old autostart entry can't be removed: {e}"),
        },
        Err(e) => log::warn!("the old autostart entry stays for now: {e:#}"),
    }
}
