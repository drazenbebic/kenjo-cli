use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub y: i32,
    pub m: u32,
    pub d: u32,
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.y, self.m, self.d)
    }
}

/// Splits `s` on `sep` into exactly `n` all-digit parts of the given widths.
fn digits(s: &str, sep: char, widths: &[usize]) -> Option<Vec<u32>> {
    let parts: Vec<&str> = s.split(sep).collect();
    if parts.len() != widths.len() {
        return None;
    }
    parts
        .iter()
        .zip(widths)
        .map(|(p, &w)| {
            (p.len() == w && p.bytes().all(|b| b.is_ascii_digit()))
                .then(|| p.parse().ok())
                .flatten()
        })
        .collect()
}

pub fn parse_date(s: &str) -> Result<Date, String> {
    let bad = || format!("invalid date {s:?}, expected YYYY-MM-DD");
    let p = digits(s, '-', &[4, 2, 2]).ok_or_else(bad)?;
    let (y, m, d) = (p[0] as i32, p[1], p[2]);
    if !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
        return Err(bad());
    }
    Ok(Date { y, m, d })
}

pub fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

pub fn weekday_short(d: Date) -> &'static str {
    // Sakamoto's method; 0 = Sunday.
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if d.m < 3 { d.y - 1 } else { d.y };
    let w = (y + y / 4 - y / 100 + y / 400 + T[d.m as usize - 1] + d.d as i32).rem_euclid(7);
    ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][w as usize]
}

pub fn parse_range(args: &[String]) -> Result<(Date, Date), String> {
    let (from, to) = match args {
        [one] if one.len() == 4 => {
            let y = digits(one, '-', &[4])
                .ok_or_else(|| format!("invalid year {one:?}, expected YYYY"))?[0]
                as i32;
            (Date { y, m: 1, d: 1 }, Date { y, m: 12, d: 31 })
        }
        [one] if one.len() == 7 => {
            let p = digits(one, '-', &[4, 2])
                .ok_or_else(|| format!("invalid month {one:?}, expected YYYY-MM"))?;
            let (y, m) = (p[0] as i32, p[1]);
            if !(1..=12).contains(&m) {
                return Err(format!("invalid month {one:?}, expected YYYY-MM"));
            }
            (
                Date { y, m, d: 1 },
                Date {
                    y,
                    m,
                    d: days_in_month(y, m),
                },
            )
        }
        [one] => {
            let d = parse_date(one)?;
            (d, d)
        }
        [a, b] => (parse_date(a)?, parse_date(b)?),
        _ => return Err("expected YYYY-MM, YYYY-MM-DD, or two dates FROM TO".into()),
    };
    if to < from {
        return Err(format!("{to} is before {from}"));
    }
    Ok((from, to))
}

pub fn parse_hhmm(s: &str) -> Result<u16, String> {
    match digits(s, ':', &[2, 2]) {
        Some(p) if p[0] < 24 && p[1] < 60 => Ok((p[0] * 60 + p[1]) as u16),
        _ => Err(format!(
            "invalid time {s:?}, expected HH:MM between 00:00 and 23:59"
        )),
    }
}

pub fn fmt_hhmm(min: u16) -> String {
    format!("{:02}:{:02}", min / 60, min % 60)
}

pub fn fmt_duration(min: i64) -> String {
    format!("{}h{:02}", min / 60, min % 60)
}

pub fn parse_span(s: &str) -> Result<(u16, u16), String> {
    let (a, b) = s
        .split_once('-')
        .ok_or_else(|| format!("invalid span {s:?}, expected HH:MM-HH:MM"))?;
    let (start, end) = (parse_hhmm(a)?, parse_hhmm(b)?);
    if end <= start {
        return Err(format!("invalid span {s:?}: end must be after start"));
    }
    Ok((start, end))
}

/// The calendar date `days` days after 1970-01-01.
pub fn date_from_unix_days(days: i64) -> Date {
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    Date {
        y: y as i32,
        m: m as u32,
        d: d as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(a: &[&str]) -> Vec<String> {
        a.iter().map(|x| x.to_string()).collect()
    }

    fn d(x: &str) -> Date {
        parse_date(x).unwrap()
    }

    #[test]
    fn days_in_month_handles_leap_years() {
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2028, 2), 29);
        assert_eq!(days_in_month(2100, 2), 28);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(2026, 11), 30);
        assert_eq!(days_in_month(2026, 12), 31);
    }

    #[test]
    fn weekday_names() {
        assert_eq!(weekday_short(d("2026-12-02")), "Wed");
        assert_eq!(weekday_short(d("2026-11-30")), "Mon");
    }

    #[test]
    fn date_displays_as_iso() {
        assert_eq!(d("2026-03-05").to_string(), "2026-03-05");
    }

    #[test]
    fn parse_date_rejects_impossible_days() {
        assert!(parse_date("2026-02-30").is_err());
        assert!(parse_date("2026-13-01").is_err());
        assert!(parse_date("2026-11").is_err());
    }

    #[test]
    fn range_from_month_day_or_pair() {
        assert_eq!(
            parse_range(&s(&["2026-11"])).unwrap(),
            (d("2026-11-01"), d("2026-11-30"))
        );
        assert_eq!(
            parse_range(&s(&["2026-12-02"])).unwrap(),
            (d("2026-12-02"), d("2026-12-02"))
        );
        assert_eq!(
            parse_range(&s(&["2026-11-01", "2026-11-15"])).unwrap(),
            (d("2026-11-01"), d("2026-11-15"))
        );
    }

    #[test]
    fn range_from_a_year() {
        assert_eq!(
            parse_range(&s(&["2026"])).unwrap(),
            (d("2026-01-01"), d("2026-12-31"))
        );
        assert!(parse_range(&s(&["20x6"])).is_err());
    }

    #[test]
    fn range_rejects_backwards_and_bad_arity() {
        assert!(parse_range(&s(&["2026-11-15", "2026-11-01"])).is_err());
        assert!(parse_range(&s(&[])).is_err());
        assert!(parse_range(&s(&["2026-11-01", "2026-11-02", "2026-11-03"])).is_err());
    }

    #[test]
    fn hhmm_parses_strictly() {
        assert_eq!(parse_hhmm("08:05").unwrap(), 485);
        assert_eq!(parse_hhmm("00:00").unwrap(), 0);
        assert_eq!(parse_hhmm("23:59").unwrap(), 1439);
        assert!(parse_hhmm("7:5").unwrap_err().contains("7:5"));
        assert!(parse_hhmm("24:00").is_err());
        assert!(parse_hhmm("12:60").is_err());
    }

    #[test]
    fn formats_times_and_durations() {
        assert_eq!(fmt_hhmm(450), "07:30");
        assert_eq!(fmt_duration(480), "8h00");
        assert_eq!(fmt_duration(30), "0h30");
        assert_eq!(fmt_duration(9725), "162h05");
    }

    #[test]
    fn span_needs_end_after_start() {
        assert_eq!(parse_span("07:30-16:10").unwrap(), (450, 970));
        assert!(
            parse_span("16:10-07:30")
                .unwrap_err()
                .contains("16:10-07:30")
        );
        assert!(parse_span("08:00").is_err());
    }

    #[test]
    fn dates_from_unix_days() {
        assert_eq!(date_from_unix_days(0), d("1970-01-01"));
        assert_eq!(date_from_unix_days(20796), d("2026-12-09"));
        assert_eq!(date_from_unix_days(21243), d("2028-02-29"));
    }
}
