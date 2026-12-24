#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use super::{Interval, IntervalUnit, ScheduleConfig, ScheduleTrigger};
#[cfg(target_os = "linux")]
use super::{is_ephemeral_exe_path, ScheduleResult};
use std::path::{Path, PathBuf};

pub const SERVICE_NAME: &str = "nasa-wallpaper.service";
pub const TIMER_NAME: &str = "nasa-wallpaper.timer";

/// Resolves `${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user`.
pub fn systemd_user_dir_from(xdg_config_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    if let Some(xdg) = xdg_config_home.filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("systemd").join("user"));
    }
    home.filter(|v| !v.is_empty())
        .map(|h| PathBuf::from(h).join(".config").join("systemd").join("user"))
}

#[cfg(target_os = "linux")]
fn systemd_user_dir() -> ScheduleResult<PathBuf> {
    let xdg = std::env::var("XDG_CONFIG_HOME").ok();
    let home = std::env::var("HOME").ok();
    systemd_user_dir_from(xdg.as_deref(), home.as_deref())
        .ok_or_else(|| "Could not determine XDG_CONFIG_HOME or HOME for systemd user units.".into())
}

/// Escapes a single argument for a systemd `ExecStart=` command line.
pub fn escape_systemd_arg(arg: &str) -> String {
    let needs_quotes = arg.is_empty()
        || arg
            .chars()
            .any(|c| c.is_whitespace() || matches!(c, '"' | '\'' | '\\' | '$' | ';' | '&' | '|' | '<' | '>'));

    let mut out = String::with_capacity(arg.len() + 4);
    if needs_quotes {
        out.push('"');
    }
    for ch in arg.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '%' => out.push_str("%%"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            _ => out.push(ch),
        }
    }
    if needs_quotes {
        out.push('"');
    }
    out
}

/// Renders the `ExecStart=` command line for `nasa-wallpaper.service`.
pub fn format_exec_start(exe_path: &Path, forwarded_args: &[String]) -> String {
    let mut parts = Vec::with_capacity(forwarded_args.len() + 1);
    parts.push(escape_systemd_arg(&exe_path.to_string_lossy()));
    for arg in forwarded_args {
        parts.push(escape_systemd_arg(arg));
    }
    parts.join(" ")
}

/// Renders `nasa-wallpaper.service`.
pub fn render_service_unit(exe_path: &Path, config: &ScheduleConfig) -> String {
    let exec_start = format_exec_start(exe_path, &config.args);
    format!(
        "[Unit]\n\
         Description=Refresh desktop wallpaper with nasa-wallpaper\n\
         After=graphical-session.target network-online.target\n\
         Wants=network-online.target\n\
         \n\
         [Service]\n\
         Type=oneshot\n\
         ExecStart={exec_start}\n"
    )
}

/// Renders `nasa-wallpaper.timer`.
pub fn render_timer_unit(config: &ScheduleConfig) -> String {
    let mut timer = String::from(
        "[Unit]\n\
         Description=Periodic nasa-wallpaper refresh timer\n\
         \n\
         [Timer]\n",
    );

    match config.trigger {
        ScheduleTrigger::Daily { hour, minute } => {
            timer.push_str(&format!("OnCalendar=*-*-* {hour:02}:{minute:02}:00\n"));
        }
        ScheduleTrigger::Every(interval) => {
            timer.push_str("OnActiveSec=1m\n");
            timer.push_str(&format!("OnUnitActiveSec={}\n", interval.to_systemd()));
        }
    }

    if config.on_logon {
        timer.push_str("OnStartupSec=1m\n");
    }

    timer.push_str("Persistent=true\nRandomizedDelaySec=5m\n\n[Install]\nWantedBy=timers.target\n");
    timer
}

/// Generates a fallback `crontab` line for non-systemd Linux environments.
pub fn format_crontab_fallback(exe_path: &Path, config: &ScheduleConfig) -> String {
    let schedule = match config.trigger {
        ScheduleTrigger::Daily { hour, minute } => format!("{minute} {hour} * * *"),
        ScheduleTrigger::Every(Interval { amount, unit }) => match unit {
            IntervalUnit::Minutes => format!("*/{amount} * * * *"),
            IntervalUnit::Hours => format!("0 */{amount} * * *"),
            IntervalUnit::Days => format!("0 9 */{amount} * *"),
        },
    };
    let mut cmd_parts = Vec::with_capacity(config.args.len() + 1);
    cmd_parts.push(shell_quote(&exe_path.to_string_lossy()));
    for arg in &config.args {
        cmd_parts.push(shell_quote(arg));
    }
    format!(
        "{schedule} DISPLAY=:0 DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$(id -u)/bus {}",
        cmd_parts.join(" ")
    )
}

fn shell_quote(arg: &str) -> String {
    if !arg.is_empty()
        && arg
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ':' | '='))
    {
        return arg.to_owned();
    }
    format!("'{}'", arg.replace('\'', "'\\''"))
}

#[cfg(target_os = "linux")]
fn check_systemctl_user_available() -> Result<(), String> {
    use std::process::Command;

    let output = Command::new("systemctl")
        .args(["--user", "show-environment"])
        .output()
        .map_err(|err| format!("systemctl is not available ({err})"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "systemd --user is unavailable ({}): {}",
            output.status,
            stderr.trim()
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn install(config: &ScheduleConfig) -> ScheduleResult<()> {
    use std::fs;
    use std::process::Command;

    let raw_exe = std::env::current_exe()?;
    let exe_path = fs::canonicalize(&raw_exe).unwrap_or(raw_exe);
    if is_ephemeral_exe_path(&exe_path) {
        eprintln!(
            "Warning: scheduling binary from a temporary or debug path ({}). Move nasa-wallpaper to a permanent location and re-run install.",
            exe_path.display()
        );
    }

    if let Err(reason) = check_systemctl_user_available() {
        let cron_line = format_crontab_fallback(&exe_path, config);
        return Err(format!(
            "{reason}.\n\nIf you are on a non-systemd Linux environment, you can add this line via `crontab -e`:\n  {cron_line}"
        )
        .into());
    }

    let unit_dir = systemd_user_dir()?;
    fs::create_dir_all(&unit_dir)?;

    let service_path = unit_dir.join(SERVICE_NAME);
    let timer_path = unit_dir.join(TIMER_NAME);

    fs::write(&service_path, render_service_unit(&exe_path, config))?;
    fs::write(&timer_path, render_timer_unit(config))?;

    let reload = Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .output()?;
    if !reload.status.success() {
        let stderr = String::from_utf8_lossy(&reload.stderr);
        return Err(format!("systemctl --user daemon-reload failed: {}", stderr.trim()).into());
    }

    let enable = Command::new("systemctl")
        .args(["--user", "enable", "--now", TIMER_NAME])
        .output()?;
    if !enable.status.success() {
        let stderr = String::from_utf8_lossy(&enable.stderr);
        return Err(format!(
            "systemctl --user enable --now {TIMER_NAME} failed: {}",
            stderr.trim()
        )
        .into());
    }

    println!("Installed systemd user units:");
    println!("  Service: {}", service_path.display());
    println!("  Timer:   {}", timer_path.display());
    println!("  Command: {}", format_exec_start(&exe_path, &config.args));
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn status() -> ScheduleResult<()> {
    use std::fs;
    use std::process::Command;

    let unit_dir = systemd_user_dir()?;
    let service_path = unit_dir.join(SERVICE_NAME);
    let timer_path = unit_dir.join(TIMER_NAME);

    if !service_path.exists() && !timer_path.exists() {
        println!("Status: Not installed ({})", unit_dir.display());
        return Ok(());
    }

    println!("Service unit: {} (exists={})", service_path.display(), service_path.exists());
    println!("Timer unit:   {} (exists={})", timer_path.display(), timer_path.exists());

    if let Ok(content) = fs::read_to_string(&service_path) {
        if let Some(exec_line) = content.lines().find(|l| l.starts_with("ExecStart=")) {
            println!("Configured:   {exec_line}");
        }
    }

    if let Ok(output) = Command::new("systemctl")
        .args(["--user", "list-timers", TIMER_NAME, "--all", "--no-pager"])
        .output()
    {
        if output.status.success() {
            println!("\n{}", String::from_utf8_lossy(&output.stdout).trim_end());
        }
    }

    if let Ok(output) = Command::new("journalctl")
        .args(["--user", "-u", SERVICE_NAME, "-n", "5", "--no-pager"])
        .output()
    {
        if output.status.success() {
            let logs = String::from_utf8_lossy(&output.stdout);
            if !logs.trim().is_empty() {
                println!("\nRecent logs:\n{}", logs.trim_end());
            }
        }
    }

    Ok(())
}

#[cfg(target_os = "linux")]
pub fn uninstall() -> ScheduleResult<()> {
    use std::fs;
    use std::process::Command;

    let _ = Command::new("systemctl")
        .args(["--user", "disable", "--now", TIMER_NAME])
        .output();

    let unit_dir = systemd_user_dir()?;
    let service_path = unit_dir.join(SERVICE_NAME);
    let timer_path = unit_dir.join(TIMER_NAME);

    let mut removed = false;
    if service_path.exists() {
        fs::remove_file(&service_path)?;
        removed = true;
    }
    if timer_path.exists() {
        fs::remove_file(&timer_path)?;
        removed = true;
    }

    let _ = Command::new("systemctl")
        .args(["--user", "daemon-reload"])
        .output();

    if removed {
        println!("Removed systemd user timer and service units.");
    } else {
        println!("Scheduled systemd user units were not installed.");
    }
    Ok(())
}
