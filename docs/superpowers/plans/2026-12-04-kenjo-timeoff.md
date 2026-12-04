# kenjo time-off Implementation Plan

> Executed natively, test-first. Spec: `docs/superpowers/specs/2026-12-04-kenjo-timeoff-design.md`.

**Goal:** `kenjo requests`, `kenjo request`, `kenjo cancel` for day-based time off.

## Global Constraints

- No new dependencies. Same headers, `Result<T, String>` errors and login checks as the shift commands.
- Request dates go out as `YYYY-MM-DDT00:00:00.000Z` for both `from` and `to`.
- Nothing is sent without the preview and a yes (prompt or `--yes`).

## Review Focus

1. Request in next year's cycle: the balance shown must be the next cycle's (`nextCycleAvailable`), not this year's.
2. `--half` with a range, or on an hour-based type: refused before any call.
3. A range with only weekends/holidays (0 working days): refused.
4. Non-terminal stdin without `--yes`: refused, nothing sent.
5. `cancel` on a day with no live request, or with two: refused with the list.

### Task 1: `src/timeoff.rs` pure logic

- `Policy {id, name, kind}` (from `policies-assigned`), `Request` (from `time-off-request-db/find`), `Preview` (from `pre-request`), `Half {Morning, Afternoon}`.
- `resolve_policy(&[Policy], &str) -> Result<&Policy, String>`; `request_body(user, &Policy, Date, Date, Option<Half>, Option<&str>) -> Result<Value, String>`; `preview_line(&Policy, Date, Date, Option<Half>, &Preview) -> Result<String, String>`; `format_requests(&[Request]) -> String`; `overlapping(&[Request], Date, Date) -> Vec<Request>`; `find_cancelable(&[Request], Date) -> Result<&Request, String>`.
- `time::parse_range` also accepts a year (`2026`).
- Tests for each, including every Review Focus item that is pure logic (1, 2, 3, 5).

### Task 2: client and commands

- `Client::{policies, requests, pre_request, create_request, cancel_request}`.
- `main.rs`: `requests`, `request`, `cancel`, a `confirm(question, yes) -> Result<bool, String>` helper (Review Focus 4, tested).

### Task 3: live check

One real request chosen by the user; read back with `kenjo requests`.
