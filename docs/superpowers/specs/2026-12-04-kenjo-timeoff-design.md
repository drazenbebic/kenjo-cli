# kenjo time-off requests: design

Short design, approved 2026-12-04. API reference: [`openapi.yaml`](../../../openapi.yaml).

## Why

`kenjo` could enter worked shifts but not time off. Vacation and other leave
had to be requested in the web app.

## Commands

```
kenjo requests 2026                                    # list, by year, month, day or range
kenjo request 2027-02-15 --type urlaub                 # one day
kenjo request 2027-02-15 2027-02-19 --type urlaub --note "Ski trip"
kenjo request 2027-02-15 --type urlaub --half morning  # or afternoon
kenjo request ... --dry-run                            # preview only
kenjo cancel 2027-02-15 --note "plans changed"
```

- `request` previews first with Kenjo's `pre-request` call: working days used,
  balance afterwards (this cycle and/or next), conflicts. A conflict, or a range
  with no working days, stops it. On a terminal it asks `Submit? [y/N]`;
  `--yes` skips the question and is required when stdin is not a terminal.
- `--type` is required (names differ per company), matched ignoring case; a miss
  lists the user's types. Hour-based types are refused.
- `--half` only for a single day: morning = `StartOfDay`→`HalfOfDay`,
  afternoon = `HalfOfDay`→`EndOfDay`.
- `cancel` picks the live request (not Cancelled, CancelledAfterProcessed,
  Declined or Expired) that starts on the given day; several → refuse and list.
  Same y/N question and `--yes`.
- `requests` lists requests overlapping the range: dates, type, days, status.

## Non-goals

Hour-based types, half days at the edges of a multi-day range, repeating
requests, attachments, editing a request (cancel and re-request instead).

## Anti-goals

Never submit or cancel without the preview having been shown and confirmed
(or `--yes`). Never touch a request other than the one named.
