mod api;
mod config;
mod kenjo;
mod report;
mod set;
mod shift;
mod time;
mod timeoff;

use std::io::{IsTerminal, Read};

use clap::{Parser, Subcommand};

use config::Config;
use kenjo::Client;
use set::{SetAction, Want, plan_set};
use shift::{format_row, format_table, sort_shifts, to_json};
use time::{parse_date, parse_range, parse_span};

#[derive(Parser)]
#[command(
    name = "kenjo",
    version,
    about = "Read and set your Kenjo attendance shifts and time off"
)]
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
    /// List your time-off requests for a year (2026), month, day or range (FROM TO)
    Requests {
        #[arg(required = true, num_args = 1..=2, value_name = "RANGE")]
        range: Vec<String>,
    },
    /// Request time off (e.g. vacation) for a day or a range; shows Kenjo's preview first
    Request {
        /// First day, YYYY-MM-DD
        from: String,
        /// Last day, YYYY-MM-DD (default: same as FROM)
        to: Option<String>,
        /// Time-off type as named in Kenjo, e.g. Urlaub (ignores case)
        #[arg(long = "type", value_name = "TYPE")]
        kind: String,
        /// Only half of a single day
        #[arg(long, value_enum)]
        half: Option<timeoff::Half>,
        /// Note for the approver
        #[arg(long)]
        note: Option<String>,
        /// Show the preview and the request without sending it
        #[arg(long)]
        dry_run: bool,
        /// Submit without asking (required when not on a terminal)
        #[arg(long)]
        yes: bool,
    },
    /// Cancel the time-off request that starts on a day
    Cancel {
        /// The request's first day, YYYY-MM-DD
        date: String,
        /// Reason sent with the cancellation
        #[arg(long)]
        note: Option<String>,
        /// Cancel without asking (required when not on a terminal)
        #[arg(long)]
        yes: bool,
    },
    /// Workdays before today with no shift, or a shift without an end (default: this month)
    Gaps {
        /// A year, month (2026-12), day or range (FROM TO)
        #[arg(num_args = 0..=2, value_name = "RANGE")]
        range: Vec<String>,
    },
    /// Hours worked against hours required, after time off and holidays (default: this month)
    Balance {
        /// A year, month (2026-12), day or range (FROM TO)
        #[arg(num_args = 0..=2, value_name = "RANGE")]
        range: Vec<String>,
    },
    /// Call any Kenjo API path with the saved login, e.g. `kenjo api GET /attendance-category-db/all`
    #[command(hide = true)]
    Api {
        /// GET, POST, PUT or DELETE
        method: String,
        /// Path on api.kenjo.io; `{me}` is your user id
        path: String,
        /// JSON body; `{me}` is your user id
        body: Option<String>,
        /// Allow calls that can change data (anything but GET and POSTs to …/find or …/pre-request)
        #[arg(long)]
        write: bool,
        /// Show ids instead of {id}
        #[arg(long)]
        show_ids: bool,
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
        Cmd::Set {
            date,
            span,
            breaks,
            no_break,
            location,
            dry_run,
        } => set(&date, &span, &breaks, no_break, location, dry_run),
        Cmd::Requests { range } => requests(&range),
        Cmd::Request {
            from,
            to,
            kind,
            half,
            note,
            dry_run,
            yes,
        } => request(
            &from,
            to.as_deref(),
            &kind,
            half,
            note.as_deref(),
            dry_run,
            yes,
        ),
        Cmd::Cancel { date, note, yes } => cancel(&date, note.as_deref(), yes),
        Cmd::Gaps { range } => gaps(&range),
        Cmd::Balance { range } => balance(&range),
        Cmd::Api {
            method,
            path,
            body,
            write,
            show_ids,
        } => api_call(&method, &path, body.as_deref(), write, show_ids),
    }
}

// shortcut: today's date in UTC, so for the first hour after local midnight it is still yesterday.
fn today() -> time::Date {
    time::date_from_unix_days(now() / 86_400)
}

fn range_or_this_month(range: &[String]) -> Result<(time::Date, time::Date), String> {
    if range.is_empty() {
        let t = today();
        return parse_range(&[format!("{:04}-{:02}", t.y, t.m)]);
    }
    parse_range(range)
}

/// Expected minutes per day and the shifts for a range.
fn required_and_shifts(
    from: time::Date,
    to: time::Date,
) -> Result<(Vec<report::Required>, Vec<shift::Shift>), String> {
    let cfg = load_config()?;
    let client = Client::new(&cfg.token);
    let required = report::parse_required(&client.expected_time(&cfg.user_id, from, to)?)?;
    Ok((required, client.shifts(&cfg.user_id, from, to)?))
}

fn gaps(range: &[String]) -> Result<(), String> {
    let (from, to) = range_or_this_month(range)?;
    let (required, shifts) = required_and_shifts(from, to)?;
    let today = today().to_string();
    let found = report::find_gaps(&required, &shifts, &today);
    if found.is_empty() {
        println!("no gaps from {from} to {to} (checked the days before {today})");
    }
    for g in found {
        println!("{g}");
    }
    Ok(())
}

fn balance(range: &[String]) -> Result<(), String> {
    let (from, to) = range_or_this_month(range)?;
    let (required, shifts) = required_and_shifts(from, to)?;
    let today = today().to_string();
    let b = report::balance(&required, &shifts, &today);
    println!("{from} to {to}, days before {today}:");
    println!("  worked    {}", time::fmt_duration(b.worked));
    println!("  required  {}", time::fmt_duration(b.required_so_far));
    println!(
        "  balance   {}",
        report::fmt_signed(b.worked - b.required_so_far)
    );
    if b.required_total > b.required_so_far {
        println!(
            "  still to work from {today}: {}",
            time::fmt_duration(b.required_total - b.required_so_far)
        );
    }
    Ok(())
}

fn api_call(
    method: &str,
    path: &str,
    body: Option<&str>,
    write: bool,
    show_ids: bool,
) -> Result<(), String> {
    let method = api::parse_method(method)?;
    let cfg = load_config()?;
    let path = api::expand_me(path, &cfg.user_id);
    if !path.starts_with('/') {
        return Err(format!("path must start with /, got {path:?}"));
    }
    if api::needs_write(method, &path) && !write {
        return Err(format!(
            "{method} {path} can change data in Kenjo; pass --write to send it"
        ));
    }
    let body = body
        .map(|b| serde_json::from_str(&api::expand_me(b, &cfg.user_id)))
        .transpose()
        .map_err(|e| format!("body is not valid JSON: {e}"))?;
    let text = Client::new(&cfg.token).raw(method, &path, body.as_ref())?;
    let pretty = serde_json::from_str::<serde_json::Value>(&text)
        .map(|v| format!("{v:#}"))
        .unwrap_or(text);
    println!(
        "{}",
        if show_ids {
            pretty
        } else {
            api::mask_ids(&pretty)
        }
    );
    Ok(())
}

fn login() -> Result<(), String> {
    if !std::io::stdin().is_terminal() {
        let mut input = String::new();
        std::io::stdin()
            .read_to_string(&mut input)
            .map_err(|e| format!("could not read stdin: {e}"))?;
        let token = kenjo::clean_token(&input)?;
        let (user_id, email) = Client::new(&token).me()?;
        println!("Signed in as {email}{}", validity(&token));
        return config::save_to(&config::path()?, &Config { token, user_id });
    }

    if kenjo::token_from_clipboard(&clipboard()?, now()).is_none() {
        println!("Opening {} in your browser.", kenjo::APP_URL);
        let opened = std::process::Command::new("open")
            .arg(kenjo::APP_URL)
            .status();
        if !opened.is_ok_and(|s| s.success()) {
            println!("(Couldn't open it: go to {} yourself.)", kenjo::APP_URL);
        }
        println!(
            "In its developer console (Cmd+Option+I, Console tab) run these two lines, one at a time\n\
             (if the browser warns about pasting, type `allow pasting` first):\n{}\n",
            kenjo::CONSOLE_LINES
        );
        println!("Waiting for the token on your clipboard (Ctrl-C to stop)...");
    }

    let deadline = now() + 600;
    let mut rejected = String::new();
    loop {
        if let Some(token) = kenjo::token_from_clipboard(&clipboard()?, now())
            && token != rejected
        {
            match Client::new(&token).me() {
                Ok((user_id, email)) => {
                    print!(
                        "Signed in as {email}{}. Press ENTER to continue",
                        validity(&token)
                    );
                    std::io::Write::flush(&mut std::io::stdout()).map_err(|e| e.to_string())?;
                    let mut enter = String::new();
                    std::io::stdin()
                        .read_line(&mut enter)
                        .map_err(|e| format!("could not read stdin: {e}"))?;
                    return config::save_to(&config::path()?, &Config { token, user_id });
                }
                Err(e) => {
                    let reason = e.lines().next().unwrap_or("");
                    println!("That token didn't work ({reason}); still waiting for another one...");
                    rejected = token;
                }
            }
        }
        if now() > deadline {
            return Err(
                "no token showed up on the clipboard within 10 minutes; run kenjo login again"
                    .into(),
            );
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

fn validity(token: &str) -> String {
    kenjo::token_expiry(token)
        .map(|exp| format!("; token valid for {}", kenjo::fmt_remaining(exp - now())))
        .unwrap_or_default()
}

fn clipboard() -> Result<String, String> {
    let out = std::process::Command::new("pbpaste").output().map_err(|e| {
        format!("could not read the clipboard with pbpaste ({e}); pass the token on stdin instead: <token> | kenjo login")
    })?;
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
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

fn set(
    date: &str,
    span: &str,
    breaks: &[String],
    no_break: bool,
    location: Option<String>,
    dry_run: bool,
) -> Result<(), String> {
    let date = parse_date(date)?;
    let (start, end) = parse_span(span)?;
    let breaks = if no_break {
        Some(vec![])
    } else if breaks.is_empty() {
        None
    } else {
        Some(
            breaks
                .iter()
                .map(|b| parse_span(b))
                .collect::<Result<Vec<_>, _>>()?,
        )
    };
    let want = Want {
        date,
        start,
        end,
        breaks,
        location,
    };

    let cfg = load_config()?;
    let client = Client::new(&cfg.token);
    let existing = client.shifts(&cfg.user_id, date, date)?;
    let cats = client.categories()?;

    match plan_set(&existing, &want, &cats, &cfg.user_id)? {
        SetAction::Nothing { id } => {
            let s = existing
                .iter()
                .find(|s| s.id == id)
                .expect("plan_set returns an existing id");
            println!("unchanged: {}", format_row(s, &cats));
        }
        SetAction::Ambiguous(list) => {
            let rows: Vec<String> = list
                .iter()
                .map(|s| format!("  {}", format_row(s, &cats)))
                .collect();
            return Err(format!(
                "{date} has {} shifts; set only edits days with one:\n{}",
                list.len(),
                rows.join("\n")
            ));
        }
        SetAction::Create(body) if dry_run => println!("POST /user-attendance-db\n{body:#}"),
        SetAction::Update { id, body } if dry_run => {
            println!("PUT /user-attendance-db/{id}\n{body:#}")
        }
        SetAction::Create(body) => {
            let created = client.create(&body)?;
            println!(
                "created: {}",
                format_row(&client.shift(&created.id)?, &cats)
            );
        }
        SetAction::Update { id, body } => {
            client.update(&id, &body)?;
            println!("updated: {}", format_row(&client.shift(&id)?, &cats));
        }
    }
    Ok(())
}

/// Asks `question` on a terminal; `--yes` skips it, and without a terminal `--yes` is required.
fn confirm(
    question: &str,
    yes: bool,
    interactive: bool,
    answer: impl FnOnce() -> String,
) -> Result<bool, String> {
    if yes {
        return Ok(true);
    }
    if !interactive {
        return Err("not on a terminal, so there is no one to ask: pass --yes to go ahead".into());
    }
    eprint!("{question} [y/N] ");
    let a = answer().trim().to_ascii_lowercase();
    Ok(a == "y" || a == "yes")
}

fn ask(question: &str, yes: bool) -> Result<bool, String> {
    // Both ends must be a terminal, or the question could come without the preview.
    let interactive = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    confirm(question, yes, interactive, || {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        line
    })
}

fn requests(range: &[String]) -> Result<(), String> {
    let (from, to) = parse_range(range)?;
    let cfg = load_config()?;
    let mine = timeoff::own(
        Client::new(&cfg.token).requests(&cfg.user_id)?,
        &cfg.user_id,
    );
    let list = timeoff::overlapping(&mine, from, to);
    if list.is_empty() {
        println!("no time-off requests from {from} to {to}");
    } else {
        print!("{}", timeoff::format_requests(&list));
    }
    Ok(())
}

fn request(
    from: &str,
    to: Option<&str>,
    kind: &str,
    half: Option<timeoff::Half>,
    note: Option<&str>,
    dry_run: bool,
    yes: bool,
) -> Result<(), String> {
    let from = parse_date(from)?;
    let to = to.map(parse_date).transpose()?.unwrap_or(from);
    let cfg = load_config()?;
    let client = Client::new(&cfg.token);
    let policies = client.policies(&cfg.user_id)?;
    let policy = timeoff::resolve_policy(&policies, kind)?;
    let body = timeoff::request_body(&cfg.user_id, policy, from, to, half, note)?;
    let preview = client.preview_request(&body)?;
    println!(
        "{}",
        timeoff::preview_line(policy, from, to, half, &preview)?
    );
    if dry_run {
        println!("POST /time-off-request-db\n{body:#}\nnothing sent (--dry-run)");
        return Ok(());
    }
    if !ask("Submit this request? Your approver will be notified.", yes)? {
        println!("not sent");
        return Ok(());
    }
    let check = format!("check with kenjo requests {from} {to} before trying again");
    match client
        .create_request(&body)
        .map_err(|e| format!("{e}\nThe request may have been sent anyway: {check}"))?
    {
        Some(created) => print!("requested: {}", timeoff::format_requests(&[created])),
        None => println!(
            "requested {from} to {to} ({}), but Kenjo's answer was unexpected: {check}",
            policy.name
        ),
    }
    Ok(())
}

fn cancel(date: &str, note: Option<&str>, yes: bool) -> Result<(), String> {
    let day = parse_date(date)?;
    let cfg = load_config()?;
    let client = Client::new(&cfg.token);
    let all = timeoff::own(client.requests(&cfg.user_id)?, &cfg.user_id);
    let target = timeoff::find_cancelable(&all, day)?;
    print!("{}", timeoff::format_requests(std::slice::from_ref(target)));
    if !ask("Cancel this request?", yes)? {
        println!("not cancelled");
        return Ok(());
    }
    client.cancel_request(&target.id, note.unwrap_or(""))?;
    let fresh = timeoff::own(client.requests(&cfg.user_id)?, &cfg.user_id);
    println!("{}", timeoff::cancel_outcome(&fresh, &target.id));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yes_flag_skips_the_question() {
        assert_eq!(
            confirm("Submit?", true, false, || panic!("must not ask")),
            Ok(true)
        );
    }

    #[test]
    fn no_terminal_needs_yes_flag() {
        let e = confirm("Submit?", false, false, || panic!("must not ask")).unwrap_err();
        assert!(e.contains("--yes"), "{e}");
    }

    #[test]
    fn only_y_or_yes_confirms() {
        assert_eq!(confirm("Submit?", false, true, || "y\n".into()), Ok(true));
        assert_eq!(confirm("Submit?", false, true, || "Yes\n".into()), Ok(true));
        assert_eq!(confirm("Submit?", false, true, || "\n".into()), Ok(false));
        assert_eq!(confirm("Submit?", false, true, || "n\n".into()), Ok(false));
    }
}
