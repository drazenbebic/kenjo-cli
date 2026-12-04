# kenjo-cli: design

Short design, 2026-12-04. API reference: [`openapi.yaml`](../../../openapi.yaml).

## Why

Entering Kenjo attendance through the web UI is slow and error-prone: in the
November 2026 timesheet run, fields garbled minutes, a reload wiped a pasted
day, and Kenjo signed out mid-run. A CLI on Kenjo's internal API replaces
that typing, first for the user's own timesheet skill, later possibly for
colleagues.

## Goals

- Read the shifts of a date range, for people and for scripts.
- Set a day's shift (start, end, breaks, location) in one command.
- Safe to re-run: setting a day to what it already is sends nothing.

## Non-goals (v1)

- Sharing or packaging for colleagues. Built so it can be shared later, but
  only after someone at the company OKs the Origin workaround.
- Deleting shifts (the web UI does it), clock-in/out, time off, approvals,
  hours owed (`expected-time`, a likely v2 for the timesheet skill).
- Editing days with more than one shift (rare; the command refuses).
- Switching the timesheet skill over. That's a follow-up once this works.

## Anti-goals

- Never write anything a command didn't ask for, or touch any day except the
  one named.
- Never print the token or send it anywhere except api.kenjo.io.

## Constraints

- Kenjo's internal API only works with `Origin: https://app.kenjo.io`
  (tested). Every request sends it.
- Auth is a 48 h Bearer token the user copies from a signed-in browser.
- Writes send `interface: "api"`, so Kenjo's audit log shows they came from
  the API.

## Approaches

| Option | Trade-off |
|---|---|
| TypeScript on Node 24, no dependencies | Least code; sharing needs Node and a build step |
| Go | Single binary, standard library covers everything; a language the user doesn't use |
| Python, no dependencies | Matches the timesheet scripts; clumsiest to package |
| **Rust (picked)** | Single binary that's easy to share later; the user already writes Rust. Needs four crates and roughly twice the code |

## Design

Crate `kenjo-cli`, binary `kenjo`, in `~/RustroverProjects/kenjo-cli`.
Crates: `clap` (derive), `ureq` (blocking HTTP with JSON), `serde`,
`serde_json`. Date math (days in a month) is a few lines of our own code.

### Commands

```
pbpaste | kenjo login
kenjo shifts 2026-11            # a month
kenjo shifts 2026-12-02         # a day
kenjo shifts 2026-11-01 2026-11-15
kenjo shifts 2026-11 --json
kenjo set 2026-12-03 07:30-16:10 --break 12:00-12:30 --location Office
kenjo set 2026-12-03 07:30-16:10 --dry-run
```

- **login** reads the token from stdin, checks it with `GET .../me`, and saves
  `{token, userId}` to `~/.config/kenjo/config.json` with mode 0600. Prints
  the signed-in email.
- **shifts** lists live shifts (`_deleted: false`), sorted by date and start.
  A table by default; `--json` gives
  `[{id, date, start, end, breaks: [{start, end}], minutes, location}]`.
  Times are `HH:MM`; `end` is null for an open shift.

  ```
  Wed 2026-12-02  08:05-16:50  break 12:00-12:45  8h00  Home-Office
  Thu 2026-12-03  07:30-16:10  break 12:00-12:30  8h10  Office
                                              total 16h10
  ```
- **set** targets one day:
  - no shift that day: create it;
  - one shift: update only the fields that differ, and send nothing if none
    do;
  - more than one: refuse and list them.

  Options left out stay as they are on update. `--break` can repeat;
  `--no-break` clears breaks; `breakTime` is always sent as their sum.
  `--location` matches a category name case-insensitively and lists valid
  names if it doesn't match. After writing, it reads the shift back and
  prints it. `--dry-run` prints the request instead of sending it.

### Errors

Kenjo answers errors with a bare JSON string; print it with the HTTP status.
401 says to run `kenjo login` again (the token lasts 48 h). Non-zero exit on
any failure.

### Tests

Unit tests for time parsing/formatting, range parsing (month ends, leap
years), and the set diff (create body, update body, nothing to send). No
automated tests against the live API; the first real run is checked by hand
against the web UI.

## Left to the builder

Module layout, table formatting details, `clap` help texts.
