use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::time::{fmt_duration, fmt_hhmm, parse_date, weekday_short};

#[derive(Deserialize, Clone, Debug)]
pub struct Break {
    pub start: u16,
    pub end: Option<u16>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Shift {
    #[serde(rename = "_id")]
    pub id: String,
    pub date: String,
    #[serde(rename = "startTime")]
    pub start_time: Option<u16>,
    #[serde(rename = "endTime")]
    pub end_time: Option<u16>,
    #[serde(rename = "breakTime", default, deserialize_with = "null_as_default")]
    pub break_time: u16,
    #[serde(default, deserialize_with = "null_as_default")]
    pub breaks: Vec<Break>,
    #[serde(rename = "attendanceCategoryId")]
    pub category_id: Option<String>,
}

/// `#[serde(default)]` only covers a missing field; Kenjo may also send `null`.
fn null_as_default<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(
    d: D,
) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

#[derive(Deserialize, Clone, Debug)]
pub struct Category {
    #[serde(rename = "_id")]
    pub id: String,
    pub name: String,
}

impl Shift {
    pub fn day(&self) -> String {
        self.date.chars().take(10).collect()
    }

    pub fn minutes(&self) -> Option<i64> {
        Some(self.end_time? as i64 - self.start_time? as i64 - self.break_time as i64)
    }
}

pub fn sort_shifts(v: &mut [Shift]) {
    v.sort_by(|a, b| (&a.date, a.start_time).cmp(&(&b.date, b.start_time)));
}

fn location<'a>(s: &Shift, cats: &'a [Category]) -> Option<&'a str> {
    let id = s.category_id.as_deref()?;
    cats.iter().find(|c| c.id == id).map(|c| c.name.as_str())
}

fn opt_hhmm(t: Option<u16>) -> Option<String> {
    t.map(fmt_hhmm)
}

// Column widths: "Wed 2026-12-02" 14, span 11, single break 17, duration 4.
const ROW_TO_DURATION_END: usize = 14 + 2 + 11 + 2 + 17 + 2 + 4;

pub fn format_table(shifts: &[Shift], cats: &[Category]) -> String {
    let mut out = String::new();
    for s in shifts {
        out += &format_row(s, cats);
        out += "\n";
    }
    let total: i64 = shifts.iter().filter_map(Shift::minutes).sum();
    out += &format!(
        "{:>ROW_TO_DURATION_END$}\n",
        format!("total {}", fmt_duration(total))
    );
    out
}

pub fn format_row(s: &Shift, cats: &[Category]) -> String {
    let day = s.day();
    let weekday = parse_date(&day).map(weekday_short).unwrap_or("???");
    let span = format!(
        "{}-{}",
        opt_hhmm(s.start_time).unwrap_or_else(|| "--:--".into()),
        opt_hhmm(s.end_time).unwrap_or_else(|| "open".into())
    );
    let breaks = if s.breaks.is_empty() {
        "no break".to_string()
    } else {
        let list: Vec<String> = s
            .breaks
            .iter()
            .map(|b| {
                format!(
                    "{}-{}",
                    fmt_hhmm(b.start),
                    opt_hhmm(b.end).unwrap_or_else(|| "open".into())
                )
            })
            .collect();
        format!("break {}", list.join(", "))
    };
    let duration = s
        .minutes()
        .map(fmt_duration)
        .unwrap_or_else(|| "open".into());
    let loc = location(s, cats).unwrap_or("");
    format!("{weekday} {day}  {span:<11}  {breaks:<17}  {duration:>4}  {loc}")
        .trim_end()
        .to_string()
}

pub fn to_json(shifts: &[Shift], cats: &[Category]) -> Value {
    shifts
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "date": s.day(),
                "start": opt_hhmm(s.start_time),
                "end": opt_hhmm(s.end_time),
                "breaks": s.breaks.iter().map(|b| json!({"start": fmt_hhmm(b.start), "end": opt_hhmm(b.end)})).collect::<Vec<_>>(),
                "minutes": s.minutes(),
                "location": location(s, cats),
            })
        })
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn cats() -> Vec<Category> {
        serde_json::from_value(json!([
            {"_id": "C_HOME", "name": "Home-Office", "color": "#7b61ff", "isActive": true},
            {"_id": "C_OFFICE", "name": "Office", "color": "#ff9f40", "isActive": true}
        ]))
        .unwrap()
    }

    /// A shift as the API returns it; `end` None = open shift.
    pub fn shift(
        id: &str,
        day: &str,
        start: u16,
        end: Option<u16>,
        breaks: &[(u16, u16)],
        cat: Option<&str>,
    ) -> Shift {
        let mut v = json!({
            "_id": id,
            "date": format!("{day}T00:00:00.000Z"),
            "startTime": start,
            "breakTime": breaks.iter().map(|(s, e)| e - s).sum::<u16>(),
            "paidBreakTime": 0,
            "breaks": breaks.iter().map(|(s, e)| json!({"start": s, "end": e, "autoDeducted": false, "_id": "B"})).collect::<Vec<_>>(),
            "_userId": "U1",
            "_deleted": false,
            "_approved": false,
            "_changesTracking": [],
        });
        if let Some(e) = end {
            v["endTime"] = json!(e);
        }
        if let Some(c) = cat {
            v["attendanceCategoryId"] = json!(c);
        }
        serde_json::from_value(v).unwrap()
    }

    fn dec2() -> Shift {
        shift(
            "S2",
            "2026-12-02",
            485,
            Some(1010),
            &[(720, 765)],
            Some("C_HOME"),
        )
    }

    #[test]
    fn table_row() {
        let out = format_table(&[dec2()], &cats());
        assert!(
            out.contains("Wed 2026-12-02  08:05-16:50  break 12:00-12:45  8h00  Home-Office"),
            "{out}"
        );
    }

    #[test]
    fn table_no_break() {
        let out = format_table(
            &[shift("S", "2026-12-02", 485, Some(800), &[], None)],
            &cats(),
        );
        assert!(out.contains("no break"), "{out}");
    }

    #[test]
    fn table_open_shift() {
        let open = shift("S3", "2026-12-03", 450, None, &[], Some("C_OFFICE"));
        let out = format_table(&[dec2(), open], &cats());
        let row = out.lines().find(|l| l.contains("2026-12-03")).unwrap();
        assert!(row.contains("07:30-open"), "{out}");
        assert!(row.contains("  open  "), "{out}");
        assert!(out.lines().last().unwrap().ends_with("total 8h00"), "{out}");
    }

    #[test]
    fn table_total() {
        let dec3 = shift(
            "S3",
            "2026-12-03",
            450,
            Some(970),
            &[(720, 750)],
            Some("C_OFFICE"),
        );
        let out = format_table(&[dec2(), dec3], &cats());
        assert!(
            out.lines().last().unwrap().ends_with("total 16h10"),
            "{out}"
        );
    }

    #[test]
    fn json_shape() {
        let open = shift("S3", "2026-12-03", 450, None, &[], Some("C_UNKNOWN"));
        let v = to_json(&[dec2(), open], &cats());
        assert_eq!(
            v[0],
            json!({"id": "S2", "date": "2026-12-02", "start": "08:05", "end": "16:50",
                   "breaks": [{"start": "12:00", "end": "12:45"}], "minutes": 480, "location": "Home-Office"})
        );
        assert_eq!(v[1]["end"], Value::Null);
        assert_eq!(v[1]["minutes"], Value::Null);
        assert_eq!(v[1]["location"], Value::Null);
    }

    #[test]
    fn null_break_fields_count_as_empty() {
        let s: Shift = serde_json::from_value(json!({
            "_id": "S", "date": "2026-12-03T00:00:00.000Z", "startTime": 450, "endTime": 970,
            "breakTime": null, "breaks": null, "attendanceCategoryId": null
        }))
        .unwrap();
        assert_eq!(s.minutes(), Some(520));
        assert!(s.breaks.is_empty());
    }

    #[test]
    fn sorts_by_date_then_start() {
        let mut v = vec![
            shift("late", "2026-11-19", 1170, Some(1185), &[], None),
            shift("next", "2026-11-20", 455, Some(955), &[], None),
            shift("early", "2026-11-19", 510, Some(1020), &[], None),
        ];
        sort_shifts(&mut v);
        assert_eq!(
            v.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(),
            ["early", "late", "next"]
        );
    }
}
