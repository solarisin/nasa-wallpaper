#![cfg_attr(not(target_os = "windows"), allow(dead_code))]

#[cfg(target_os = "windows")]
use super::{is_ephemeral_exe_path, ScheduleResult};
use super::{ScheduleConfig, ScheduleTrigger};
use std::path::{Path, PathBuf};

pub const TASK_NAME: &str = r"\nasa-wallpaper\Refresh";
const CONHOST_PATH: &str = r"C:\Windows\System32\conhost.exe";
#[cfg(target_os = "windows")]
const MAX_LOG_BYTES: u64 = 256 * 1024;
#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Escapes special XML characters in text nodes.
pub fn xml_escape(input: &str) -> String {
    let mut escaped = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

/// Quotes a single argument according to Windows `CommandLineToArgvW` rules.
pub fn quote_windows_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.chars().any(|c| matches!(c, ' ' | '\t' | '\n' | '\r' | '"')) {
        return arg.to_owned();
    }
    let mut out = String::with_capacity(arg.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    out
}

/// Formats the `<Arguments>` value passed to `conhost.exe --headless`.
pub fn format_conhost_arguments(exe_path: &Path, forwarded_args: &[String]) -> String {
    let mut parts = Vec::with_capacity(forwarded_args.len() + 4);
    parts.push("--headless".to_owned());
    parts.push(quote_windows_arg(&exe_path.to_string_lossy()));
    parts.push("schedule".to_owned());
    parts.push("run".to_owned());
    parts.push("--".to_owned());
    for arg in forwarded_args {
        parts.push(quote_windows_arg(arg));
    }
    parts.join(" ")
}

/// Renders a Windows Task Scheduler 1.2 XML definition for the given schedule configuration.
pub fn render_task_xml(
    exe_path: &Path,
    config: &ScheduleConfig,
    user_id: Option<&str>,
) -> String {
    let mut triggers = String::new();
    match config.trigger {
        ScheduleTrigger::Daily { hour, minute } => {
            triggers.push_str(&format!(
                "    <CalendarTrigger>\r\n\
                 \x20     <StartBoundary>2026-01-01T{hour:02}:{minute:02}:00</StartBoundary>\r\n\
                 \x20     <Enabled>true</Enabled>\r\n\
                 \x20     <ScheduleByDay>\r\n\
                 \x20       <DaysInterval>1</DaysInterval>\r\n\
                 \x20     </ScheduleByDay>\r\n\
                 \x20   </CalendarTrigger>\r\n"
            ));
        }
        ScheduleTrigger::Every(interval) => {
            let iso = interval.to_iso8601();
            triggers.push_str(&format!(
                "    <TimeTrigger>\r\n\
                 \x20     <Repetition>\r\n\
                 \x20       <Interval>{iso}</Interval>\r\n\
                 \x20       <StopAtDurationEnd>false</StopAtDurationEnd>\r\n\
                 \x20     </Repetition>\r\n\
                 \x20     <StartBoundary>2026-01-01T00:00:00</StartBoundary>\r\n\
                 \x20     <Enabled>true</Enabled>\r\n\
                 \x20   </TimeTrigger>\r\n"
            ));
        }
    }

    if config.on_logon {
        triggers.push_str("    <LogonTrigger>\r\n      <Enabled>true</Enabled>\r\n");
        if let Some(uid) = user_id.filter(|u| !u.trim().is_empty()) {
            triggers.push_str(&format!("      <UserId>{}</UserId>\r\n", xml_escape(uid)));
        }
        triggers.push_str("      <Delay>PT45S</Delay>\r\n    </LogonTrigger>\r\n");
    }

    let principal_user = user_id
        .filter(|u| !u.trim().is_empty())
        .map(|u| format!("      <UserId>{}</UserId>\r\n", xml_escape(u)))
        .unwrap_or_default();

    let arguments = format_conhost_arguments(exe_path, &config.args);
    let escaped_command = xml_escape(CONHOST_PATH);
    let escaped_arguments = xml_escape(&arguments);

    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n\
         <Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\r\n\
         \x20 <RegistrationInfo>\r\n\
         \x20   <Description>Refresh desktop wallpaper with nasa-wallpaper</Description>\r\n\
         \x20 </RegistrationInfo>\r\n\
         \x20 <Triggers>\r\n\
         {triggers}\
         \x20 </Triggers>\r\n\
         \x20 <Principals>\r\n\
         \x20   <Principal id=\"Author\">\r\n\
         {principal_user}\
         \x20     <LogonType>InteractiveToken</LogonType>\r\n\
         \x20     <RunLevel>LeastPrivilege</RunLevel>\r\n\
         \x20   </Principal>\r\n\
         \x20 </Principals>\r\n\
         \x20 <Settings>\r\n\
         \x20   <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>\r\n\
         \x20   <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>\r\n\
         \x20   <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>\r\n\
         \x20   <AllowHardTerminate>true</AllowHardTerminate>\r\n\
         \x20   <StartWhenAvailable>true</StartWhenAvailable>\r\n\
         \x20   <RunOnlyIfNetworkAvailable>true</RunOnlyIfNetworkAvailable>\r\n\
         \x20   <IdleSettings>\r\n\
         \x20     <StopOnIdleEnd>false</StopOnIdleEnd>\r\n\
         \x20     <RestartOnIdle>false</RestartOnIdle>\r\n\
         \x20   </IdleSettings>\r\n\
         \x20   <AllowStartOnDemand>true</AllowStartOnDemand>\r\n\
         \x20   <Enabled>true</Enabled>\r\n\
         \x20   <Hidden>false</Hidden>\r\n\
         \x20   <RunOnlyIfIdle>false</RunOnlyIfIdle>\r\n\
         \x20   <WakeToRun>false</WakeToRun>\r\n\
         \x20   <ExecutionTimeLimit>PT5M</ExecutionTimeLimit>\r\n\
         \x20   <Priority>7</Priority>\r\n\
         \x20 </Settings>\r\n\
         \x20 <Actions Context=\"Author\">\r\n\
         \x20   <Exec>\r\n\
         \x20     <Command>{escaped_command}</Command>\r\n\
         \x20     <Arguments>{escaped_arguments}</Arguments>\r\n\
         \x20   </Exec>\r\n\
         \x20 </Actions>\r\n\
         </Task>\r\n"
    )
}

/// Encodes a UTF-8 string into UTF-16LE bytes with a BOM for `schtasks /XML`.
pub fn encode_utf16le_with_bom(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len() * 2 + 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    for unit in text.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes
}

/// Returns the schedule log file path (`%LOCALAPPDATA%\nasa-wallpaper\schedule.log`).
pub fn schedule_log_path() -> PathBuf {
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(local_app_data)
            .join("nasa-wallpaper")
            .join("schedule.log");
    }
    std::env::temp_dir()
        .join("nasa-wallpaper")
        .join("schedule.log")
}

#[cfg(target_os = "windows")]
fn current_windows_user_id() -> Option<String> {
    let user = std::env::var("USERNAME").ok().filter(|v| !v.is_empty())?;
    match std::env::var("USERDOMAIN").ok().filter(|v| !v.is_empty()) {
        Some(domain) => Some(format!("{domain}\\{user}")),
        None => Some(user),
    }
}

#[cfg(target_os = "windows")]
pub fn install(config: &ScheduleConfig) -> ScheduleResult<()> {
    install_task(TASK_NAME, config)
}

#[cfg(target_os = "windows")]
pub fn install_task(task_name: &str, config: &ScheduleConfig) -> ScheduleResult<()> {
    use rand::RngExt;
    use std::fs;
    use std::process::{self, Command};

    let exe_path = std::env::current_exe()?;
    if is_ephemeral_exe_path(&exe_path) {
        eprintln!(
            "Warning: scheduling binary from a temporary or debug path ({}). Move nasa-wallpaper.exe to a permanent location and re-run install.",
            exe_path.display()
        );
    }

    let user_id = current_windows_user_id();
    let xml = render_task_xml(&exe_path, config, user_id.as_deref());
    let xml_bytes = encode_utf16le_with_bom(&xml);

    let tmp_xml = std::env::temp_dir().join(format!(
        "nasa-wallpaper-task-{}-{:016x}.xml",
        process::id(),
        rand::rng().random::<u64>()
    ));
    fs::write(&tmp_xml, xml_bytes)?;

    let output = Command::new("schtasks.exe")
        .args(["/Create", "/TN", task_name, "/XML"])
        .arg(&tmp_xml)
        .arg("/F")
        .output();
    let _ = fs::remove_file(&tmp_xml);

    let output = output.map_err(|err| format!("Failed to invoke schtasks.exe: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        return Err(format!(
            "schtasks /Create failed ({}): {}{}",
            output.status,
            stderr.trim(),
            if stdout.trim().is_empty() {
                String::new()
            } else {
                format!(" {}", stdout.trim())
            }
        )
        .into());
    }

    println!("Scheduled task '{task_name}' installed.");
    match config.trigger {
        ScheduleTrigger::Daily { hour, minute } => {
            println!("Schedule: daily at {hour:02}:{minute:02} local time");
        }
        ScheduleTrigger::Every(interval) => {
            println!("Schedule: every {interval}");
        }
    }
    if config.on_logon {
        println!("Logon trigger: enabled (45s delay)");
    }
    println!("Command: {} {}", exe_path.display(), config.args.join(" "));
    println!("Log file: {}", schedule_log_path().display());
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn status() -> ScheduleResult<()> {
    let report = query_status(TASK_NAME)?;
    print!("{report}");
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn query_status(task_name: &str) -> ScheduleResult<String> {
    use std::fs;
    use std::process::Command;

    let mut out = String::new();
    let output = Command::new("schtasks.exe")
        .args(["/Query", "/TN", task_name, "/FO", "LIST", "/V"])
        .output()
        .map_err(|err| format!("Failed to invoke schtasks.exe: {err}"))?;

    if !output.status.success() {
        out.push_str(&format!("Status: Not installed ({task_name})\n"));
        return Ok(out);
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    out.push_str(&format!("Task: {task_name}\n"));
    for line in stdout.lines() {
        let trimmed = line.trim();
        for prefix in [
            "Status:",
            "Scheduled Task State:",
            "Next Run Time:",
            "Last Run Time:",
            "Last Result:",
            "Schedule Type:",
            "Start Time:",
            "Task To Run:",
        ] {
            if trimmed.starts_with(prefix) {
                out.push_str(trimmed);
                out.push('\n');
                break;
            }
        }
    }

    let log_path = schedule_log_path();
    out.push_str(&format!("Log file: {}\n", log_path.display()));
    if let Ok(content) = fs::read_to_string(&log_path) {
        let lines: Vec<&str> = content.lines().collect();
        let start = lines.len().saturating_sub(10);
        if !lines[start..].is_empty() {
            out.push_str("Recent log entries:\n");
            for line in &lines[start..] {
                out.push_str("  ");
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    Ok(out)
}

#[cfg(target_os = "windows")]
pub fn uninstall() -> ScheduleResult<()> {
    uninstall_task(TASK_NAME)
}

#[cfg(target_os = "windows")]
pub fn uninstall_task(task_name: &str) -> ScheduleResult<()> {
    use std::process::Command;

    let check = Command::new("schtasks.exe")
        .args(["/Query", "/TN", task_name])
        .output()
        .map_err(|err| format!("Failed to invoke schtasks.exe: {err}"))?;

    if !check.status.success() {
        println!("Scheduled task '{task_name}' is not installed.");
        return Ok(());
    }

    let output = Command::new("schtasks.exe")
        .args(["/Delete", "/TN", task_name, "/F"])
        .output()
        .map_err(|err| format!("Failed to invoke schtasks.exe: {err}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("schtasks /Delete failed: {}", stderr.trim()).into());
    }

    println!("Scheduled task '{task_name}' removed.");
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn run_logged(args: &[String]) -> ScheduleResult<()> {
    use chrono::Local;
    use std::fs::{self, OpenOptions};
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    let exe_path = std::env::current_exe()?;
    let output = Command::new(&exe_path)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;

    let log_path = schedule_log_path();
    if let Some(parent) = log_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(&log_path) {
        if meta.len() > MAX_LOG_BYTES {
            let _ = fs::write(&log_path, "");
        }
    }

    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&log_path) {
        let timestamp = Local::now().format("%Y-%m-%d %H:%M:%S");
        let code = output
            .status
            .code()
            .map(|c| c.to_string())
            .unwrap_or_else(|| "terminated".to_owned());
        let _ = writeln!(
            file,
            "[{timestamp}] args=\"{}\" exit={code}",
            args.join(" ")
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        for line in stdout.lines() {
            let _ = writeln!(file, "  stdout: {line}");
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        for line in stderr.lines() {
            let _ = writeln!(file, "  stderr: {line}");
        }
    }

    if !output.status.success() {
        return Err(format!("Scheduled wallpaper refresh exited with {}", output.status).into());
    }
    Ok(())
}

