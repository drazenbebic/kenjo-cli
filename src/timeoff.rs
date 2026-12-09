use serde::Deserialize;
use serde_json::{Value, json};

use crate::time::Date;

/// A time-off type assigned to the user (`policies-assigned`).
#[derive(Deserialize, Clone, Debug)]
pub struct Policy {
    pub id: String,
    pub name: String,
    /// "Day" or "Hour".
    #[serde(rename = "type")]
    pub kind: String,
}

/// A time-off request (`time-off-request-db/find`).
#[derive(Deserialize, Clone, Debug)]
pub struct Request {
    #[serde(rename = "_id")]
    pub id: String,
    #[serde(rename = "_userId")]
    pub user_id: Option<String>,
    #[serde(rename = "_policyName")]
    pub policy_name: Option<String>,
    pub from: String,
    pub to: String,
    #[serde(rename = "partOfDayFrom")]
    pub part_from: Option<String>,
    #[serde(rename = "partOfDayTo")]
    pub part_to: Option<String>,
    pub status: String,
    #[serde(rename = "workingTime")]
    pub working_time: Option<f64>,
}

/// Kenjo's calculation for a request before it is sent (`pre-request`).
#[derive(Deserialize, Clone, Debug, Default)]
pub struct Preview {
    pub conflict: Option<bool>,
    #[serde(rename = "conflictType")]
    pub conflict_type: Option<String>,
    #[serde(rename = "workingTime")]
    pub working_time: Option<f64>,
    #[serde(rename = "workingTimeCurrentCycle")]
    pub current_cycle: Option<f64>,
    #[serde(rename = "newAvailable")]
    pub new_available: Option<f64>,
    #[serde(rename = "nextCycleWorkingTime")]
    pub next_cycle: Option<f64>,
    #[serde(rename = "nextCycleAvailable")]
    pub next_available: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, clap::ValueEnum)]
pub enum Half {
    Morning,
    Afternoon,
}

const START: &str = "StartOfDay";
const HALF: &str = "HalfOfDay";
const END: &str = "EndOfDay";
const FINISHED: [&str; 4] = [
    "Cancelled",
    "CancelledAfterProcessed",
    "Declined",
    "Expired",
];

impl Request {
    pub fn start_day(&self) -> String {
        self.from.chars().take(10).collect()
    }

    pub fn end_day(&self) -> String {
        self.to.chars().take(10).collect()
    }
}

fn half_label(from: Option<&str>, to: Option<&str>, same_day: bool) -> String {
    if same_day {
        return match (from, to) {
            (Some(START), Some(HALF)) => " (morning)",
            (Some(HALF), Some(END)) => " (afternoon)",
            _ => "",
        }
        .into();
    }
    let mut edges = Vec::new();
    if from == Some(HALF) {
        edges.push("from afternoon");
    }
    if to == Some(HALF) {
        edges.push("until noon");
    }
    if edges.is_empty() {
        String::new()
    } else {
        format!(" ({})", edges.join(", "))
    }
}

fn span(from: &str, to: &str) -> String {
    if from == to {
        from.to_string()
    } else {
        format!("{from} to {to}")
    }
}

pub fn resolve_policy<'a>(policies: &'a [Policy], name: &str) -> Result<&'a Policy, String> {
    match policies.iter().find(|p| p.name.eq_ignore_ascii_case(name)) {
        Some(p) if p.kind == "Hour" => Err(format!(
            "{} is counted in hours; kenjo only requests day-based time off",
            p.name
        )),
        Some(p) => Ok(p),
        None => {
            let names: Vec<&str> = policies.iter().map(|p| p.name.as_str()).collect();
            Err(format!(
                "unknown type {name:?}; choose one of: {}",
                names.join(", ")
            ))
        }
    }
}

pub fn request_body(
    user: &str,
    policy: &Policy,
    from: Date,
    to: Date,
    half: Option<Half>,
    note: Option<&str>,
) -> Result<Value, String> {
    if to < from {
        return Err(format!("{to} is before {from}"));
    }
    if half.is_some() && from != to {
        return Err("--half only works for a single day".into());
    }
    let (part_from, part_to) = match half {
        None => (START, END),
        Some(Half::Morning) => (START, HALF),
        Some(Half::Afternoon) => (HALF, END),
    };
    Ok(json!({
        "_userId": user,
        "_policyId": policy.id,
        "from": format!("{from}T00:00:00.000Z"),
        "to": format!("{to}T00:00:00.000Z"),
        "partOfDayFrom": part_from,
        "partOfDayTo": part_to,
        "description": note.unwrap_or(""),
    }))
}

pub fn fmt_days(days: f64) -> String {
    if days == 1.0 {
        return "1 day".into();
    }
    if days.fract() == 0.0 {
        format!("{} days", days as i64)
    } else {
        format!("{days} days")
    }
}

pub fn preview_line(
    policy: &Policy,
    from: Date,
    to: Date,
    half: Option<Half>,
    p: &Preview,
) -> Result<String, String> {
    let (from, to) = (from.to_string(), to.to_string());
    let dates = span(&from, &to);
    if p.conflict == Some(true) {
        let kind = p.conflict_type.as_deref().unwrap_or("unknown");
        return Err(if kind.contains("NonWorkingTime") {
            format!(
                "{dates} has no working days (weekend or public holiday), so there is nothing to request"
            )
        } else if kind.contains("Overlap") {
            format!("{dates} overlaps an existing request; see kenjo requests {from} {to}")
        } else {
            format!("Kenjo won't accept a request for {dates} ({kind})")
        });
    }
    let days = p.working_time.unwrap_or(0.0);
    if days <= 0.0 {
        return Err(format!(
            "{dates} has no working days, so there is nothing to request"
        ));
    }
    let label = match half {
        Some(Half::Morning) => " (morning)",
        Some(Half::Afternoon) => " (afternoon)",
        None => "",
    };
    let mut line = format!("{} {dates}{label}: uses {}", policy.name, fmt_days(days));
    if p.current_cycle.unwrap_or(0.0) > 0.0
        && let Some(left) = p.new_available
    {
        line += &format!("; {} left this cycle", fmt_days(left));
    }
    if p.next_cycle.unwrap_or(0.0) > 0.0
        && let Some(left) = p.next_available
    {
        line += &format!("; {} left next cycle", fmt_days(left));
    }
    Ok(line)
}

pub fn overlapping(requests: &[Request], from: Date, to: Date) -> Vec<Request> {
    let (from, to) = (from.to_string(), to.to_string());
    let mut out: Vec<Request> = requests
        .iter()
        .filter(|r| r.start_day() <= to && r.end_day() >= from)
        .cloned()
        .collect();
    out.sort_by(|a, b| a.from.cmp(&b.from));
    out
}

pub fn format_requests(requests: &[Request]) -> String {
    let mut sorted = requests.to_vec();
    sorted.sort_by(|a, b| a.from.cmp(&b.from));
    let width = sorted
        .iter()
        .map(|r| r.policy_name.as_deref().unwrap_or("?").len())
        .max()
        .unwrap_or(0);
    sorted
        .iter()
        .map(|r| {
            let (start, end) = (r.start_day(), r.end_day());
            let dates = span(&start, &end)
                + &half_label(r.part_from.as_deref(), r.part_to.as_deref(), start == end);
            let name = r.policy_name.as_deref().unwrap_or("?");
            let days = r.working_time.map(fmt_days).unwrap_or_else(|| "?".into());
            format!("{dates:<24}  {name:<width$}  {days:<9}  {}\n", r.status)
        })
        .collect()
}

pub fn find_cancelable(requests: &[Request], day: Date) -> Result<&Request, String> {
    let day = day.to_string();
    let live: Vec<&Request> = requests
        .iter()
        .filter(|r| r.start_day() == day && !FINISHED.contains(&r.status.as_str()))
        .collect();
    match live.as_slice() {
        [] => Err(format!(
            "no live request starts on {day}; see kenjo requests {day}"
        )),
        [one] => Ok(one),
        many => {
            let list: Vec<Request> = many.iter().map(|r| (*r).clone()).collect();
            Err(format!(
                "{day} has {} live requests; cancel the right one in the web app:\n{}",
                many.len(),
                format_requests(&list)
            ))
        }
    }
}

/// Only the user's own requests (a guard in case Kenjo ignores the `_userId` filter).
pub fn own(requests: Vec<Request>, user: &str) -> Vec<Request> {
    requests
        .into_iter()
        .filter(|r| r.user_id.as_deref() == Some(user))
        .collect()
}

/// The created request, if Kenjo's answer can be read; None means "sent, but the answer was unexpected".
pub fn parse_created(text: &str) -> Option<Request> {
    serde_json::from_str(text).ok()
}

/// What to tell the user after a cancel, based on a fresh read of their requests.
pub fn cancel_outcome(requests: &[Request], id: &str) -> String {
    match requests.iter().find(|r| r.id == id) {
        None => "cancelled; Kenjo no longer lists the request".into(),
        Some(r) => {
            let row = format_requests(std::slice::from_ref(r));
            if FINISHED.contains(&r.status.as_str()) {
                format!("cancelled: {}", row.trim_end())
            } else {
                format!(
                    "cancel sent, but Kenjo still shows it as {} (it may need your approver first):\n{}",
                    r.status,
                    row.trim_end()
                )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::parse_date;

    fn d(s: &str) -> Date {
        parse_date(s).unwrap()
    }

    fn policies() -> Vec<Policy> {
        serde_json::from_value(json!([
            {"id": "P_VAC", "name": "Urlaub", "type": "Day", "timeOffTypeId": "T1"},
            {"id": "P_SICK", "name": "Krankheit", "type": "Day", "timeOffTypeId": "T2"},
            {"id": "P_DOC", "name": "Arztbesuch", "type": "Hour", "timeOffTypeId": "T3"}
        ]))
        .unwrap()
    }

    fn req(
        id: &str,
        from: &str,
        to: &str,
        parts: (&str, &str),
        status: &str,
        days: f64,
    ) -> Request {
        serde_json::from_value(json!({
            "_id": id, "_policyName": "Urlaub", "_policyId": "P_VAC", "_userId": "U1",
            "from": format!("{from}T00:00:00.000Z"), "to": format!("{to}T23:59:59.999Z"),
            "partOfDayFrom": parts.0, "partOfDayTo": parts.1,
            "status": status, "workingTime": days, "duration": 1, "description": ""
        }))
        .unwrap()
    }

    const FULL: (&str, &str) = ("StartOfDay", "EndOfDay");

    #[test]
    fn policy_matches_ignoring_case() {
        assert_eq!(resolve_policy(&policies(), "urlaub").unwrap().id, "P_VAC");
    }

    #[test]
    fn unknown_policy_lists_types() {
        let e = resolve_policy(&policies(), "vacation").unwrap_err();
        assert!(e.contains("Urlaub") && e.contains("Krankheit"), "{e}");
    }

    #[test]
    fn hour_based_policy_is_refused() {
        let e = resolve_policy(&policies(), "arztbesuch").unwrap_err();
        assert!(e.contains("hours"), "{e}");
    }

    #[test]
    fn full_day_body() {
        let p = &policies()[0];
        let b = request_body(
            "U1",
            p,
            d("2027-02-15"),
            d("2027-02-19"),
            None,
            Some("Ski trip"),
        )
        .unwrap();
        assert_eq!(
            b,
            json!({"_userId": "U1", "_policyId": "P_VAC", "from": "2027-02-15T00:00:00.000Z", "to": "2027-02-19T00:00:00.000Z",
                   "partOfDayFrom": "StartOfDay", "partOfDayTo": "EndOfDay", "description": "Ski trip"})
        );
    }

    #[test]
    fn half_day_bodies() {
        let p = &policies()[0];
        let m = request_body(
            "U1",
            p,
            d("2027-02-15"),
            d("2027-02-15"),
            Some(Half::Morning),
            None,
        )
        .unwrap();
        assert_eq!(
            (m["partOfDayFrom"].as_str(), m["partOfDayTo"].as_str()),
            (Some("StartOfDay"), Some("HalfOfDay"))
        );
        assert_eq!(m["description"], json!(""));
        let a = request_body(
            "U1",
            p,
            d("2027-02-15"),
            d("2027-02-15"),
            Some(Half::Afternoon),
            None,
        )
        .unwrap();
        assert_eq!(
            (a["partOfDayFrom"].as_str(), a["partOfDayTo"].as_str()),
            (Some("HalfOfDay"), Some("EndOfDay"))
        );
    }

    #[test]
    fn half_day_needs_a_single_day() {
        let p = &policies()[0];
        let e = request_body(
            "U1",
            p,
            d("2027-02-15"),
            d("2027-02-16"),
            Some(Half::Morning),
            None,
        )
        .unwrap_err();
        assert!(e.contains("--half"), "{e}");
    }

    #[test]
    fn backwards_range_is_refused() {
        assert!(
            request_body(
                "U1",
                &policies()[0],
                d("2027-02-16"),
                d("2027-02-15"),
                None,
                None
            )
            .is_err()
        );
    }

    #[test]
    fn days_read_naturally() {
        assert_eq!(fmt_days(1.0), "1 day");
        assert_eq!(fmt_days(0.5), "0.5 days");
        assert_eq!(fmt_days(10.0), "10 days");
    }

    fn preview(json: Value) -> Preview {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn preview_in_next_cycle_shows_next_balance() {
        let p = preview(
            json!({"conflict": false, "workingTime": 1, "workingTimeCurrentCycle": 0, "newAvailable": 3,
                               "nextCycleWorkingTime": 1, "nextCycleAvailable": 24}),
        );
        let line =
            preview_line(&policies()[0], d("2027-02-15"), d("2027-02-15"), None, &p).unwrap();
        assert!(
            line.contains("Urlaub") && line.contains("2027-02-15") && line.contains("1 day"),
            "{line}"
        );
        assert!(
            line.contains("24 days left next cycle") && !line.contains("this cycle"),
            "{line}"
        );
    }

    #[test]
    fn preview_in_current_cycle_shows_current_balance() {
        let p = preview(
            json!({"conflict": false, "workingTime": 0.5, "workingTimeCurrentCycle": 0.5, "newAvailable": 2.5,
                               "nextCycleWorkingTime": 0, "nextCycleAvailable": 25}),
        );
        let line = preview_line(
            &policies()[0],
            d("2026-12-18"),
            d("2026-12-18"),
            Some(Half::Morning),
            &p,
        )
        .unwrap();
        assert!(
            line.contains("(morning)")
                && line.contains("0.5 days")
                && line.contains("2.5 days left this cycle"),
            "{line}"
        );
        assert!(!line.contains("next cycle"), "{line}");
    }

    #[test]
    fn overlap_conflict_is_refused() {
        let p = preview(json!({"conflict": true, "conflictType": "RequestConflictOverlapRequest"}));
        assert!(
            preview_line(&policies()[0], d("2027-03-04"), d("2027-03-04"), None, &p)
                .unwrap_err()
                .contains("overlaps")
        );
    }

    #[test]
    fn weekend_or_holiday_conflict_says_no_working_days() {
        let p = preview(json!({"conflict": true, "conflictType": "RequestConflictNonWorkingTime"}));
        let e =
            preview_line(&policies()[0], d("2027-02-13"), d("2027-02-14"), None, &p).unwrap_err();
        assert!(
            e.contains("no working days") && !e.contains("overlaps"),
            "{e}"
        );
    }

    #[test]
    fn other_conflicts_name_kenjos_reason() {
        let p =
            preview(json!({"conflict": true, "conflictType": "RequestConflictRestrictionEvent"}));
        let e =
            preview_line(&policies()[0], d("2027-08-02"), d("2027-08-02"), None, &p).unwrap_err();
        assert!(
            e.contains("RequestConflictRestrictionEvent") && !e.contains("overlaps"),
            "{e}"
        );
    }

    #[test]
    fn no_working_days_is_refused() {
        let p = preview(json!({"conflict": false, "workingTime": 0}));
        let e =
            preview_line(&policies()[0], d("2027-02-13"), d("2027-02-14"), None, &p).unwrap_err();
        assert!(e.contains("no working days"), "{e}");
    }

    fn sample() -> Vec<Request> {
        vec![
            req("R3", "2027-07-19", "2027-07-30", FULL, "Pending", 10.0),
            req("R1", "2027-01-15", "2027-01-15", FULL, "Processed", 1.0),
            req(
                "R2",
                "2027-03-04",
                "2027-03-04",
                ("StartOfDay", "HalfOfDay"),
                "Pending",
                0.5,
            ),
            req("R0", "2027-03-04", "2027-03-04", FULL, "Cancelled", 1.0),
        ]
    }

    #[test]
    fn overlapping_keeps_requests_touching_the_range_sorted() {
        let ids: Vec<String> = overlapping(&sample(), d("2027-03-01"), d("2027-07-31"))
            .into_iter()
            .map(|r| r.id)
            .collect();
        // sorted by start; requests starting the same day keep Kenjo's order
        assert_eq!(ids, ["R2", "R0", "R3"]);
        assert_eq!(
            overlapping(&sample(), d("2027-07-25"), d("2027-07-25")).len(),
            1
        );
    }

    #[test]
    fn request_rows() {
        let out = format_requests(&sample());
        assert!(
            out.contains("2027-07-19 to 2027-07-30")
                && out.contains("10 days")
                && out.contains("Pending"),
            "{out}"
        );
        let half = out.lines().find(|l| l.contains("0.5 days")).unwrap();
        assert!(
            half.contains("2027-03-04") && half.contains("(morning)"),
            "{out}"
        );
    }

    #[test]
    fn cancel_finds_the_live_request_on_that_day() {
        assert_eq!(
            find_cancelable(&sample(), d("2027-03-04")).unwrap().id,
            "R2"
        );
    }

    #[test]
    fn cancel_refuses_missing_or_ambiguous() {
        assert!(
            find_cancelable(&sample(), d("2027-03-05"))
                .unwrap_err()
                .contains("2027-03-05")
        );
        let mut two = sample();
        two.push(req("R4", "2027-07-19", "2027-07-19", FULL, "Approved", 1.0));
        let e = find_cancelable(&two, d("2027-07-19")).unwrap_err();
        assert!(
            e.contains("2027-07-19 to 2027-07-30") && e.contains("Approved"),
            "{e}"
        );
    }

    #[test]
    fn multi_day_half_edges_are_labelled_per_edge() {
        let from_afternoon = req(
            "A",
            "2027-03-04",
            "2027-03-09",
            ("HalfOfDay", "EndOfDay"),
            "Pending",
            3.5,
        );
        let until_noon = req(
            "B",
            "2027-04-12",
            "2027-04-14",
            ("StartOfDay", "HalfOfDay"),
            "Pending",
            2.5,
        );
        let both = req(
            "C",
            "2027-03-01",
            "2027-03-03",
            ("HalfOfDay", "HalfOfDay"),
            "Pending",
            2.0,
        );
        let out = format_requests(&[from_afternoon, until_noon, both]);
        let row = |d: &str| out.lines().find(|l| l.starts_with(d)).unwrap().to_string();
        assert!(
            row("2027-03-04").contains("from afternoon")
                && !row("2027-03-04").contains("(afternoon)"),
            "{out}"
        );
        assert!(
            row("2027-04-12").contains("until noon") && !row("2027-04-12").contains("(morning)"),
            "{out}"
        );
        assert!(
            row("2027-03-01").contains("from afternoon")
                && row("2027-03-01").contains("until noon"),
            "{out}"
        );
    }

    #[test]
    fn keeps_only_own_requests() {
        let mut list = sample();
        let mut other = req("X", "2027-03-04", "2027-03-04", FULL, "Approved", 1.0);
        other.user_id = Some("SOMEONE_ELSE".into());
        list.push(other);
        let ids: Vec<String> = own(list, "U1").into_iter().map(|r| r.id).collect();
        assert!(!ids.contains(&"X".to_string()) && ids.len() == 4, "{ids:?}");
    }

    #[test]
    fn created_answer_is_read_when_possible() {
        let doc = serde_json::to_string(&json!({"_id": "N1", "_userId": "U1", "_policyName": "Urlaub", "from": "2027-02-15T00:00:00.000Z",
            "to": "2027-02-15T23:59:59.999Z", "partOfDayFrom": "StartOfDay", "partOfDayTo": "EndOfDay", "status": "Pending", "workingTime": 1}))
        .unwrap();
        assert_eq!(parse_created(&doc).unwrap().id, "N1");
        assert!(parse_created("{}").is_none());
        assert!(parse_created("").is_none());
    }

    #[test]
    fn cancel_outcome_reports_what_kenjo_now_shows() {
        let mut list = sample();
        list[2].status = "Cancelled".into(); // R2
        assert!(
            cancel_outcome(&list, "R2").starts_with("cancelled: 2027-03-04"),
            "{}",
            cancel_outcome(&list, "R2")
        );
        let still = cancel_outcome(&sample(), "R2");
        assert!(
            still.contains("still") && still.contains("Pending"),
            "{still}"
        );
        assert!(cancel_outcome(&sample(), "GONE").contains("no longer lists"));
    }
}
