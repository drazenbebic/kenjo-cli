//! `kenjo gaps` and `kenjo balance`: compare shifts with the time Kenjo expects
//! (after time off and public holidays, from the expected-time endpoint).

use serde_json::Value;

use crate::shift::Shift;
use crate::time::{fmt_duration, fmt_hhmm, parse_date, weekday_short};

/// Minutes Kenjo expects to be worked on a day.
#[derive(Debug, Clone, PartialEq)]
pub struct Required {
    pub day: String,
    pub minutes: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Balance {
    pub worked: i64,
    pub required_so_far: i64,
    pub required_total: i64,
}

/// Reads `requiredByDate` from the expected-time response, sorted by day.
pub fn parse_required(v: &Value) -> Result<Vec<Required>, String> {
    let days = v["requiredByDate"]
        .as_object()
        .ok_or("unexpected answer from Kenjo: no requiredByDate")?;
    let mut out: Vec<Required> = days
        .iter()
        .map(|(day, x)| Required {
            day: day.clone(),
            minutes: x["minutes"].as_i64().unwrap_or(0),
        })
        .collect();
    out.sort_by(|a, b| a.day.cmp(&b.day));
    Ok(out)
}

fn label(day: &str) -> String {
    let weekday = parse_date(day).map(weekday_short).unwrap_or("???");
    format!("{weekday} {day}")
}

/// One line per day before `today` that needs attention: no shift on a workday, or a shift without an end.
pub fn find_gaps(required: &[Required], shifts: &[Shift], today: &str) -> Vec<String> {
    let mut out = Vec::new();
    for r in required.iter().filter(|r| r.day.as_str() < today) {
        let on_day: Vec<&Shift> = shifts.iter().filter(|s| s.day() == r.day).collect();
        if on_day.is_empty() && r.minutes > 0 {
            out.push(format!(
                "{}  missing ({} required)",
                label(&r.day),
                fmt_duration(r.minutes)
            ));
        }
        for s in on_day.iter().filter(|s| s.end_time.is_none()) {
            let since = s.start_time.map(fmt_hhmm).unwrap_or_else(|| "?".into());
            out.push(format!(
                "{}  open shift since {since}, no end time",
                label(&r.day)
            ));
        }
    }
    out
}

/// Worked and required minutes for days before `today`, and required minutes for the whole range.
pub fn balance(required: &[Required], shifts: &[Shift], today: &str) -> Balance {
    let before = |day: &str| day < today;
    Balance {
        worked: shifts
            .iter()
            .filter(|s| before(&s.day()))
            .filter_map(Shift::minutes)
            .sum(),
        required_so_far: required
            .iter()
            .filter(|r| before(&r.day))
            .map(|r| r.minutes)
            .sum(),
        required_total: required.iter().map(|r| r.minutes).sum(),
    }
}

pub fn fmt_signed(min: i64) -> String {
    let sign = if min < 0 { '-' } else { '+' };
    format!("{sign}{}", fmt_duration(min.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shift::tests::shift;
    use serde_json::json;

    fn expected() -> Value {
        json!({
            "requiredSoFar": 0,
            "requiredByDate": {
                "2027-03-03": {"minutes": 462, "grossMinutes": 462},
                "2027-03-01": {"minutes": 0, "grossMinutes": 462, "timeOffs": [{"_timeOffTypeName": "Vacation", "status": "Processed"}]},
                "2027-03-02": {"minutes": 462, "grossMinutes": 462},
                "2027-03-04": {"minutes": 231, "grossMinutes": 462},
                "2027-03-05": {"minutes": 0, "grossMinutes": 462, "bankHolidays": {"holidayName": "Some Holiday"}},
                "2027-03-06": {"minutes": 0, "grossMinutes": 0},
                "2027-03-08": {"minutes": 462, "grossMinutes": 462}
            }
        })
    }

    #[test]
    fn required_is_read_and_sorted() {
        let r = parse_required(&expected()).unwrap();
        assert_eq!(
            r.first(),
            Some(&Required {
                day: "2027-03-01".into(),
                minutes: 0
            })
        );
        assert_eq!(
            r[1],
            Required {
                day: "2027-03-02".into(),
                minutes: 462
            }
        );
        assert_eq!(r.len(), 7);
        assert!(parse_required(&json!({"nothing": 1})).is_err());
    }

    fn shifts() -> Vec<Shift> {
        vec![
            shift("A", "2027-03-02", 480, Some(972), &[(720, 750)], None), // 7h42
            shift("B", "2027-03-04", 450, None, &[], None),                // open
            shift("C", "2027-03-06", 600, Some(660), &[], None),           // Saturday, 1h
            shift("D", "2027-03-08", 480, Some(972), &[(720, 750)], None), // today, not counted yet
        ]
    }

    #[test]
    fn gaps_list_missing_workdays_and_open_shifts_before_today() {
        let gaps = find_gaps(
            &parse_required(&expected()).unwrap(),
            &shifts(),
            "2027-03-08",
        );
        assert_eq!(gaps.len(), 2, "{gaps:?}");
        assert!(
            gaps[0].starts_with("Wed 2027-03-03")
                && gaps[0].contains("missing")
                && gaps[0].contains("7h42"),
            "{gaps:?}"
        );
        assert!(
            gaps[1].starts_with("Thu 2027-03-04")
                && gaps[1].contains("open")
                && gaps[1].contains("07:30"),
            "{gaps:?}"
        );
    }

    #[test]
    fn days_off_holidays_and_weekends_are_not_gaps() {
        let gaps = find_gaps(&parse_required(&expected()).unwrap(), &[], "2027-03-08");
        let days: Vec<&str> = gaps.iter().map(|g| &g[4..14]).collect();
        assert_eq!(days, ["2027-03-02", "2027-03-03", "2027-03-04"]);
    }

    #[test]
    fn balance_counts_days_before_today() {
        let b = balance(
            &parse_required(&expected()).unwrap(),
            &shifts(),
            "2027-03-08",
        );
        // worked: A 462 + C 60 (B is open, D is today); required before today: 462 + 462 + 231
        assert_eq!(
            b,
            Balance {
                worked: 522,
                required_so_far: 1155,
                required_total: 1617
            }
        );
    }

    #[test]
    fn signed_durations() {
        assert_eq!(fmt_signed(65), "+1h05");
        assert_eq!(fmt_signed(-90), "-1h30");
        assert_eq!(fmt_signed(0), "+0h00");
    }
}
