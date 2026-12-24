use clap::{Arg, ArgAction, ArgMatches, Command};
use std::error::Error;
use std::ffi::OsString;
use std::fmt;

pub mod linux;
pub mod windows;

pub type ScheduleResult<T> = Result<T, Box<dyn Error>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntervalUnit {
    Minutes,
    Hours,
    Days,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub amount: u32,
    pub unit: IntervalUnit,
}

impl Interval {
    pub fn to_iso8601(self) -> String {
        match self.unit {
            IntervalUnit::Minutes => format!("PT{}M", self.amount),
            IntervalUnit::Hours => format!("PT{}H", self.amount),
            IntervalUnit::Days => format!("P{}D", self.amount),
        }
    }

    pub fn to_systemd(self) -> String {
        match self.unit {
            IntervalUnit::Minutes => format!("{}m", self.amount),
            IntervalUnit::Hours => format!("{}h", self.amount),
            IntervalUnit::Days => format!("{}d", self.amount),
        }
    }
}

impl fmt::Display for Interval {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_systemd())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleTrigger {
    Daily { hour: u8, minute: u8 },
    Every(Interval),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduleConfig {
    pub trigger: ScheduleTrigger,
    pub on_logon: bool,
    pub args: Vec<String>,
}

/// Parses a 24-hour `HH:MM` wall-clock time.
pub fn parse_daily_time(input: &str) -> Result<(u8, u8), String> {
    let trimmed = input.trim();
    let Some((h_str, m_str)) = trimmed.split_once(':') else {
        return Err(format!("Invalid time '{input}': expected HH:MM (24-hour)"));
    };
    if h_str.len() != 2
        || m_str.len() != 2
        || !h_str.bytes().all(|b| b.is_ascii_digit())
        || !m_str.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(format!("Invalid time '{input}': expected HH:MM (24-hour)"));
    }
    let hour: u8 = h_str
        .parse()
        .map_err(|_| format!("Invalid hour in '{input}'"))?;
    let minute: u8 = m_str
        .parse()
        .map_err(|_| format!("Invalid minute in '{input}'"))?;
    if hour > 23 || minute > 59 {
        return Err(format!(
            "Invalid time '{input}': hour must be 00-23 and minute 00-59"
        ));
    }
    Ok((hour, minute))
}

/// Parses a recurring duration such as `30m`, `2h`, or `1d`.
pub fn parse_interval(input: &str) -> Result<Interval, String> {
    let trimmed = input.trim();
    if trimmed.len() < 2 {
        return Err(format!(
            "Invalid duration '{input}': expected <number><m|h|d> (e.g. 30m, 2h, 1d)"
        ));
    }
    let (num_str, unit_str) = trimmed.split_at(trimmed.len() - 1);
    if !num_str.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "Invalid duration '{input}': expected a positive integer followed by m, h, or d"
        ));
    }
    let amount: u32 = num_str
        .parse()
        .map_err(|_| format!("Invalid duration '{input}': number out of range"))?;
    if amount == 0 {
        return Err(format!("Invalid duration '{input}': must be at least 1"));
    }
    let unit = match unit_str.to_ascii_lowercase().as_str() {
        "m" => {
            if amount > 44_640 {
                return Err(format!(
                    "Invalid duration '{input}': maximum minute interval is 44640m (31 days)"
                ));
            }
            IntervalUnit::Minutes
        }
        "h" => {
            if amount > 744 {
                return Err(format!(
                    "Invalid duration '{input}': maximum hour interval is 744h (31 days)"
                ));
            }
            IntervalUnit::Hours
        }
        "d" => {
            if amount > 31 {
                return Err(format!(
                    "Invalid duration '{input}': maximum day interval is 31d"
                ));
            }
            IntervalUnit::Days
        }
        _ => {
            return Err(format!(
                "Invalid duration '{input}': unit must be m (minutes), h (hours), or d (days)"
            ));
        }
    };
    Ok(Interval { amount, unit })
}

/// Validates arguments forwarded after `--` against the root CLI definition.
pub fn validate_forwarded_args(root_cli: &Command, raw_args: &[String]) -> Result<Vec<String>, String> {
    let mut normalized: Vec<String> = if raw_args.is_empty() {
        vec!["apod".to_owned()]
    } else {
        raw_args.to_vec()
    };

    if let Some(first) = normalized.first_mut() {
        if first == "-a" {
            *first = "apod".to_owned();
        } else if first == "-n" {
            *first = "nasa_image".to_owned();
        }
    }

    let mut argv: Vec<OsString> = Vec::with_capacity(normalized.len() + 1);
    argv.push(OsString::from("nasa-wallpaper"));
    argv.extend(normalized.iter().map(OsString::from));

    let matches = root_cli
        .clone()
        .try_get_matches_from(argv)
        .map_err(|err| format!("Invalid forwarded arguments: {err}"))?;

    match matches.subcommand_name() {
        Some("apod" | "nasa_image") => Ok(normalized),
        Some("schedule") => {
            Err("Cannot schedule the 'schedule' subcommand recursively.".to_owned())
        }
        Some(other) => Err(format!(
            "Subcommand '{other}' cannot be scheduled; use 'apod' or 'nasa_image'."
        )),
        None => Err("Missing wallpaper subcommand; specify 'apod' or 'nasa_image'.".to_owned()),
    }
}

/// Builds the `schedule` subcommand definition.
pub fn command() -> Command {
    Command::new("schedule")
        .about("Manage automatic periodic wallpaper refreshes")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(
            Command::new("install")
                .about("Install or update the scheduled wallpaper refresh")
                .arg(
                    Arg::new("daily")
                        .long("daily")
                        .value_name("HH:MM")
                        .conflicts_with("every")
                        .help("Run daily at the given local time (24-hour HH:MM, default 09:00)"),
                )
                .arg(
                    Arg::new("every")
                        .long("every")
                        .value_name("DURATION")
                        .conflicts_with("daily")
                        .help("Run on a recurring interval (e.g. 30m, 2h, 1d)"),
                )
                .arg(
                    Arg::new("on_logon")
                        .long("on-logon")
                        .alias("on-login")
                        .action(ArgAction::SetTrue)
                        .help("Also refresh shortly after user logon/login"),
                )
                .arg(
                    Arg::new("args")
                        .value_name("ARGS")
                        .num_args(0..)
                        .trailing_var_arg(true)
                        .allow_hyphen_values(true)
                        .help("Arguments forwarded to nasa-wallpaper (defaults to 'apod')"),
                ),
        )
        .subcommand(
            Command::new("status")
                .about("Show the current scheduled wallpaper refresh status"),
        )
        .subcommand(
            Command::new("uninstall")
                .about("Remove the scheduled wallpaper refresh"),
        )
        .subcommand(
            Command::new("run")
                .hide(true)
                .about("Internal runner used by scheduled tasks to capture logs")
                .arg(
                    Arg::new("args")
                        .value_name("ARGS")
                        .num_args(1..)
                        .trailing_var_arg(true)
                        .allow_hyphen_values(true),
                ),
        )
}

/// Dispatches a parsed `schedule` subcommand.
pub fn dispatch(matches: &ArgMatches, root_cli: &Command) -> ScheduleResult<()> {
    match matches.subcommand() {
        Some(("install", sub)) => {
            let trigger = if let Some(every) = sub.get_one::<String>("every") {
                ScheduleTrigger::Every(parse_interval(every)?)
            } else {
                let daily = sub
                    .get_one::<String>("daily")
                    .map(String::as_str)
                    .unwrap_or("09:00");
                let (hour, minute) = parse_daily_time(daily)?;
                ScheduleTrigger::Daily { hour, minute }
            };
            let on_logon = sub.get_flag("on_logon");
            let raw_args: Vec<String> = sub
                .get_many::<String>("args")
                .map(|vals| vals.cloned().collect())
                .unwrap_or_default();
            let args = validate_forwarded_args(root_cli, &raw_args)?;
            let config = ScheduleConfig {
                trigger,
                on_logon,
                args,
            };
            install(&config)
        }
        Some(("status", _)) => status(),
        Some(("uninstall", _)) => uninstall(),
        Some(("run", sub)) => {
            let raw_args: Vec<String> = sub
                .get_many::<String>("args")
                .map(|vals| vals.cloned().collect())
                .unwrap_or_default();
            let args = validate_forwarded_args(root_cli, &raw_args)?;
            run_logged(&args)
        }
        _ => Ok(()),
    }
}

fn install(config: &ScheduleConfig) -> ScheduleResult<()> {
    #[cfg(target_os = "windows")]
    {
        windows::install(config)
    }
    #[cfg(target_os = "linux")]
    {
        linux::install(config)
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        let _ = config;
        Err("Automated scheduling is currently supported on Windows (Task Scheduler) and Linux (systemd --user).".into())
    }
}

fn status() -> ScheduleResult<()> {
    #[cfg(target_os = "windows")]
    {
        windows::status()
    }
    #[cfg(target_os = "linux")]
    {
        linux::status()
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err("Automated scheduling is currently supported on Windows (Task Scheduler) and Linux (systemd --user).".into())
    }
}

fn uninstall() -> ScheduleResult<()> {
    #[cfg(target_os = "windows")]
    {
        windows::uninstall()
    }
    #[cfg(target_os = "linux")]
    {
        linux::uninstall()
    }
    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    {
        Err("Automated scheduling is currently supported on Windows (Task Scheduler) and Linux (systemd --user).".into())
    }
}

fn run_logged(args: &[String]) -> ScheduleResult<()> {
    #[cfg(target_os = "windows")]
    {
        windows::run_logged(args)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let exe = std::env::current_exe()?;
        let status = std::process::Command::new(exe).args(args).status()?;
        if !status.success() {
            return Err(format!("Scheduled command exited with {status}").into());
        }
        Ok(())
    }
}

/// Checks whether an executable path looks like a temporary or Cargo debug build directory.
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
pub fn is_ephemeral_exe_path(path: &std::path::Path) -> bool {
    let lower = path.to_string_lossy().to_ascii_lowercase();
    if lower.contains("\\target\\debug\\") || lower.contains("/target/debug/") {
        return true;
    }
    let temp = std::env::temp_dir()
        .to_string_lossy()
        .to_ascii_lowercase();
    !temp.is_empty() && lower.starts_with(&temp)
}
