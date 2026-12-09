use serde_json::{Value, json};

use crate::shift::{Category, Shift};
use crate::time::{Date, fmt_hhmm};

pub struct Want {
    pub date: Date,
    pub start: u16,
    pub end: u16,
    /// None = leave breaks as they are; Some(empty) = clear them (`--no-break`).
    pub breaks: Option<Vec<(u16, u16)>>,
    pub location: Option<String>,
}

#[derive(Debug)]
pub enum SetAction {
    Create(Value),
    Update { id: String, body: Value },
    Nothing { id: String },
    Ambiguous(Vec<Shift>),
}

fn breaks_json(breaks: &[(u16, u16)]) -> (Value, u16) {
    let list: Vec<Value> = breaks
        .iter()
        .map(|(s, e)| json!({"start": s, "end": e}))
        .collect();
    (Value::Array(list), breaks.iter().map(|(s, e)| e - s).sum())
}

fn span(s: u16, e: u16) -> String {
    format!("{}-{}", fmt_hhmm(s), fmt_hhmm(e))
}

pub fn plan_set(
    existing: &[Shift],
    want: &Want,
    cats: &[Category],
    user_id: &str,
) -> Result<SetAction, String> {
    let shift_span = span(want.start, want.end);
    // Sorted so the order they were typed in doesn't matter (Kenjo keeps them sorted).
    let wanted_breaks: Option<Vec<(u16, u16)>> = want.breaks.as_ref().map(|b| {
        let mut b = b.clone();
        b.sort();
        b
    });
    let wanted = wanted_breaks.as_deref().unwrap_or_default();
    for &(s, e) in wanted {
        if s >= e || s < want.start || e > want.end {
            return Err(format!(
                "break {} must lie within the shift {shift_span}",
                span(s, e)
            ));
        }
    }
    for w in wanted.windows(2) {
        if w[1].0 < w[0].1 {
            return Err(format!(
                "breaks {} and {} overlap",
                span(w[0].0, w[0].1),
                span(w[1].0, w[1].1)
            ));
        }
    }
    let category = match &want.location {
        None => None,
        Some(name) => Some(
            cats.iter()
                .find(|c| c.name.eq_ignore_ascii_case(name))
                .map(|c| c.id.clone())
                .ok_or_else(|| {
                    let names: Vec<&str> = cats.iter().map(|c| c.name.as_str()).collect();
                    format!(
                        "unknown location {name:?}; choose one of: {}",
                        names.join(", ")
                    )
                })?,
        ),
    };

    let mut body = serde_json::Map::new();
    match existing {
        [] => {
            let (breaks, break_time) = breaks_json(wanted);
            body.insert("_userId".into(), json!(user_id));
            body.insert("date".into(), json!(format!("{}T00:00:00.000Z", want.date)));
            body.insert("startTime".into(), json!(want.start));
            body.insert("endTime".into(), json!(want.end));
            body.insert("breaks".into(), breaks);
            body.insert("breakTime".into(), json!(break_time));
            if let Some(id) = category {
                body.insert("attendanceCategoryId".into(), json!(id));
            }
            body.insert("interface".into(), json!("api"));
            Ok(SetAction::Create(Value::Object(body)))
        }
        [s] => {
            if s.start_time != Some(want.start) {
                body.insert("startTime".into(), json!(want.start));
            }
            if s.end_time != Some(want.end) {
                body.insert("endTime".into(), json!(want.end));
            }
            if wanted_breaks.is_some() {
                let mut current: Vec<(u16, Option<u16>)> =
                    s.breaks.iter().map(|b| (b.start, b.end)).collect();
                current.sort();
                let wanted_opt: Vec<(u16, Option<u16>)> =
                    wanted.iter().map(|&(a, b)| (a, Some(b))).collect();
                if current != wanted_opt {
                    let (breaks, break_time) = breaks_json(wanted);
                    body.insert("breaks".into(), breaks);
                    body.insert("breakTime".into(), json!(break_time));
                }
            } else {
                // Kept breaks must still fit a changed start or end.
                for b in &s.breaks {
                    let end = b.end.unwrap_or(b.start);
                    if b.start < want.start || end > want.end {
                        return Err(format!(
                            "the existing break {}-{} lies outside {shift_span}; pass --break to replace it or --no-break to remove it",
                            fmt_hhmm(b.start),
                            b.end.map(fmt_hhmm).unwrap_or_else(|| "open".into())
                        ));
                    }
                }
            }
            if let Some(id) = category
                && s.category_id.as_deref() != Some(id.as_str())
            {
                body.insert("attendanceCategoryId".into(), json!(id));
            }
            if body.is_empty() {
                return Ok(SetAction::Nothing { id: s.id.clone() });
            }
            body.insert("interface".into(), json!("api"));
            Ok(SetAction::Update {
                id: s.id.clone(),
                body: Value::Object(body),
            })
        }
        many => Ok(SetAction::Ambiguous(many.to_vec())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shift::tests::{cats, shift};
    use crate::time::{parse_date, parse_span};

    fn want(date: &str, span: &str, breaks: Option<&[&str]>, location: Option<&str>) -> Want {
        let (start, end) = parse_span(span).unwrap();
        Want {
            date: parse_date(date).unwrap(),
            start,
            end,
            breaks: breaks.map(|b| b.iter().map(|s| parse_span(s).unwrap()).collect()),
            location: location.map(str::to_string),
        }
    }

    fn body(a: SetAction) -> Value {
        match a {
            SetAction::Create(b) | SetAction::Update { body: b, .. } => b,
            other => panic!("expected a write, got {other:?}"),
        }
    }

    #[test]
    fn creates_full_shift() {
        let a = plan_set(
            &[],
            &want(
                "2026-12-04",
                "06:00-07:00",
                Some(&["06:30-06:40"]),
                Some("home-office"),
            ),
            &cats(),
            "U1",
        )
        .unwrap();
        assert!(matches!(a, SetAction::Create(_)));
        assert_eq!(
            body(a),
            json!({"_userId": "U1", "date": "2026-12-04T00:00:00.000Z", "startTime": 360, "endTime": 420,
                   "breaks": [{"start": 390, "end": 400}], "breakTime": 10, "attendanceCategoryId": "C_HOME", "interface": "api"})
        );
    }

    #[test]
    fn creates_without_breaks_or_location() {
        let b = body(
            plan_set(
                &[],
                &want("2026-12-04", "06:00-07:00", None, None),
                &cats(),
                "U1",
            )
            .unwrap(),
        );
        assert_eq!(b["breaks"], json!([]));
        assert_eq!(b["breakTime"], json!(0));
        assert!(b.get("attendanceCategoryId").is_none());
    }

    #[test]
    fn closes_open_shift_with_only_end_time() {
        let open = shift("S3", "2026-12-03", 450, None, &[], Some("C_OFFICE"));
        let a = plan_set(
            &[open],
            &want("2026-12-03", "07:30-16:10", None, None),
            &cats(),
            "U1",
        )
        .unwrap();
        assert!(matches!(&a, SetAction::Update { id, .. } if id == "S3"));
        assert_eq!(body(a), json!({"endTime": 970, "interface": "api"}));
    }

    #[test]
    fn adds_breaks_with_break_time() {
        let s = shift("S3", "2026-12-03", 450, Some(970), &[], None);
        let b = body(
            plan_set(
                &[s],
                &want("2026-12-03", "07:30-16:10", Some(&["12:00-12:30"]), None),
                &cats(),
                "U1",
            )
            .unwrap(),
        );
        assert_eq!(
            b,
            json!({"breaks": [{"start": 720, "end": 750}], "breakTime": 30, "interface": "api"})
        );
    }

    #[test]
    fn leaves_breaks_alone_when_not_given() {
        let s = shift("S3", "2026-12-03", 450, Some(970), &[(720, 750)], None);
        let b = body(
            plan_set(
                &[s],
                &want("2026-12-03", "07:15-16:10", None, None),
                &cats(),
                "U1",
            )
            .unwrap(),
        );
        assert_eq!(b, json!({"startTime": 435, "interface": "api"}));
    }

    #[test]
    fn no_break_clears_breaks() {
        let s = shift("S3", "2026-12-03", 450, Some(970), &[(720, 750)], None);
        let b = body(
            plan_set(
                &[s],
                &want("2026-12-03", "07:30-16:10", Some(&[]), None),
                &cats(),
                "U1",
            )
            .unwrap(),
        );
        assert_eq!(b, json!({"breaks": [], "breakTime": 0, "interface": "api"}));
    }

    #[test]
    fn changes_location_only() {
        let s = shift(
            "S3",
            "2026-12-03",
            450,
            Some(970),
            &[(720, 750)],
            Some("C_HOME"),
        );
        let b = body(
            plan_set(
                &[s],
                &want("2026-12-03", "07:30-16:10", None, Some("OFFICE")),
                &cats(),
                "U1",
            )
            .unwrap(),
        );
        assert_eq!(
            b,
            json!({"attendanceCategoryId": "C_OFFICE", "interface": "api"})
        );
    }

    #[test]
    fn same_values_send_nothing() {
        let s = shift(
            "S3",
            "2026-12-03",
            450,
            Some(970),
            &[(720, 750)],
            Some("C_OFFICE"),
        );
        let a = plan_set(
            &[s],
            &want(
                "2026-12-03",
                "07:30-16:10",
                Some(&["12:00-12:30"]),
                Some("Office"),
            ),
            &cats(),
            "U1",
        )
        .unwrap();
        assert!(matches!(a, SetAction::Nothing { id } if id == "S3"));
    }

    #[test]
    fn two_shifts_are_ambiguous() {
        let a = shift("A", "2026-11-19", 510, Some(1020), &[(720, 750)], None);
        let b = shift("B", "2026-11-19", 1170, Some(1185), &[], None);
        let r = plan_set(
            &[a, b],
            &want("2026-11-19", "08:30-17:00", None, None),
            &cats(),
            "U1",
        )
        .unwrap();
        assert!(matches!(r, SetAction::Ambiguous(v) if v.len() == 2));
    }

    #[test]
    fn rejects_break_outside_shift() {
        let e = plan_set(
            &[],
            &want("2026-12-03", "07:30-16:10", Some(&["18:00-18:30"]), None),
            &cats(),
            "U1",
        )
        .unwrap_err();
        assert!(e.contains("18:00-18:30"), "{e}");
    }

    #[test]
    fn rejects_kept_break_outside_new_span() {
        let s = shift("S3", "2026-12-03", 450, Some(970), &[(720, 750)], None);
        let e = plan_set(
            &[s],
            &want("2026-12-03", "07:30-11:45", None, None),
            &cats(),
            "U1",
        )
        .unwrap_err();
        assert!(
            e.contains("12:00-12:30") && e.contains("--break") && e.contains("--no-break"),
            "{e}"
        );
    }

    #[test]
    fn rejects_overlapping_breaks() {
        let w = want(
            "2026-12-03",
            "07:30-16:10",
            Some(&["12:15-12:45", "12:00-12:30"]),
            None,
        );
        let e = plan_set(&[], &w, &cats(), "U1").unwrap_err();
        assert!(
            e.contains("12:00-12:30") && e.contains("12:15-12:45"),
            "{e}"
        );
    }

    #[test]
    fn break_order_does_not_matter() {
        let s = shift(
            "S3",
            "2026-12-03",
            450,
            Some(970),
            &[(720, 750), (900, 915)],
            None,
        );
        let w = want(
            "2026-12-03",
            "07:30-16:10",
            Some(&["15:00-15:15", "12:00-12:30"]),
            None,
        );
        assert!(matches!(
            plan_set(&[s], &w, &cats(), "U1").unwrap(),
            SetAction::Nothing { .. }
        ));
    }

    #[test]
    fn unknown_location_lists_names() {
        let e = plan_set(
            &[],
            &want("2026-12-03", "07:30-16:10", None, Some("Ofice")),
            &cats(),
            "U1",
        )
        .unwrap_err();
        assert!(e.contains("Office") && e.contains("Home-Office"), "{e}");
    }
}
