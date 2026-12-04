mod config;
mod kenjo;
mod set;
mod shift;
mod time;

use std::io::{IsTerminal, Read};

use clap::{Parser, Subcommand};

use config::Config;
use kenjo::Client;
use set::{SetAction, Want, plan_set};
use shift::{format_row, format_table, sort_shifts, to_json};
use time::{parse_date, parse_range, parse_span};

#[derive(Parser)]
#[command(name = "kenjo", version, about = "Read and set your Kenjo attendance shifts")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Save a Kenjo access token read from stdin, e.g. `pbpaste | kenjo login`
    #[command(after_help = kenjo::LOGIN_STEPS)]
    Login,
    /// List shifts for a month (2026-11), a day (2026-12-02) or a range (FROM TO)
    Shifts {
        #[arg(required = true, num_args = 1..=2, value_name = "RANGE")]
        range: Vec<String>,
        /// Print JSON instead of a table
        #[arg(long)]
        json: bool,
    },
    /// Set a day's shift: create it, or change only what differs
    Set {
        /// The day, YYYY-MM-DD
        date: String,
        /// Start and end, e.g. 07:30-16:10
        span: String,
        /// A break, e.g. 12:00-12:30 (repeat for several)
        #[arg(long = "break", value_name = "SPAN", conflicts_with = "no_break")]
        breaks: Vec<String>,
        /// Remove all breaks
        #[arg(long)]
        no_break: bool,
        /// Attendance category, e.g. Office or Home-Office
        #[arg(long)]
        location: Option<String>,
        /// Print the request instead of sending it
        #[arg(long)]
        dry_run: bool,
    },
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<(), String> {
    match cli.cmd {
        Cmd::Login => login(),
        Cmd::Shifts { range, json } => shifts(&range, json),
        Cmd::Set { date, span, breaks, no_break, location, dry_run } => {
            set(&date, &span, &breaks, no_break, location, dry_run)
        }
    }
}

fn login() -> Result<(), String> {
    if std::io::stdin().is_terminal() {
        eprintln!("Paste the token, then press Ctrl-D:");
    }
    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).map_err(|e| format!("could not read stdin: {e}"))?;
    let token = kenjo::clean_token(&input)?;
    let (user_id, email) = Client::new(&token).me()?;
    let valid = kenjo::token_expiry(&token).map(|exp| kenjo::fmt_remaining(exp - now()));
    config::save_to(&config::path()?, &Config { token, user_id })?;
    match valid {
        Some(v) => println!("Signed in as {email}; token valid for {v}"),
        None => println!("Signed in as {email}"),
    }
    Ok(())
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// Loads the saved login; fails if the token has expired, warns if it expires soon.
fn load_config() -> Result<Config, String> {
    let cfg = config::load_from(&config::path()?)?;
    if let Some(warning) = kenjo::check_expiry(&cfg.token, now())? {
        eprintln!("warning: {warning}");
    }
    Ok(cfg)
}

fn shifts(range: &[String], json: bool) -> Result<(), String> {
    let (from, to) = parse_range(range)?;
    let cfg = load_config()?;
    let client = Client::new(&cfg.token);
    let mut list = client.shifts(&cfg.user_id, from, to)?;
    let cats = client.categories()?;
    sort_shifts(&mut list);
    if json {
        println!("{:#}", to_json(&list, &cats));
    } else if list.is_empty() {
        println!("no shifts from {from} to {to}");
    } else {
        print!("{}", format_table(&list, &cats));
    }
    Ok(())
}

fn set(date: &str, span: &str, breaks: &[String], no_break: bool, location: Option<String>, dry_run: bool) -> Result<(), String> {
    let date = parse_date(date)?;
    let (start, end) = parse_span(span)?;
    let breaks = if no_break {
        Some(vec![])
    } else if breaks.is_empty() {
        None
    } else {
        Some(breaks.iter().map(|b| parse_span(b)).collect::<Result<Vec<_>, _>>()?)
    };
    let want = Want { date, start, end, breaks, location };

    let cfg = load_config()?;
    let client = Client::new(&cfg.token);
    let existing = client.shifts(&cfg.user_id, date, date)?;
    let cats = client.categories()?;

    match plan_set(&existing, &want, &cats, &cfg.user_id)? {
        SetAction::Nothing { id } => {
            let s = existing.iter().find(|s| s.id == id).expect("plan_set returns an existing id");
            println!("unchanged: {}", format_row(s, &cats));
        }
        SetAction::Ambiguous(list) => {
            let rows: Vec<String> = list.iter().map(|s| format!("  {}", format_row(s, &cats))).collect();
            return Err(format!("{date} has {} shifts; set only edits days with one:\n{}", list.len(), rows.join("\n")));
        }
        SetAction::Create(body) if dry_run => println!("POST /user-attendance-db\n{body:#}"),
        SetAction::Update { id, body } if dry_run => println!("PUT /user-attendance-db/{id}\n{body:#}"),
        SetAction::Create(body) => {
            let created = client.create(&body)?;
            println!("created: {}", format_row(&client.shift(&created.id)?, &cats));
        }
        SetAction::Update { id, body } => {
            client.update(&id, &body)?;
            println!("updated: {}", format_row(&client.shift(&id)?, &cats));
        }
    }
    Ok(())
}
