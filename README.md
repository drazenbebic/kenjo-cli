# kenjo

Read and set your own Kenjo attendance shifts, and request time off, from the
terminal.

It talks to Kenjo's **internal** web API (the one app.kenjo.io uses), not the
official public API, so Kenjo can break it without notice. For personal use
only until someone at the company has OK'd it: the API only answers requests
that claim to come from app.kenjo.io, and `kenjo` sends that claim. Details:
[`openapi.yaml`](openapi.yaml).

## Install

```bash
cargo build --release
ln -s "$PWD/target/release/kenjo" ~/.cargo/bin/kenjo   # or any folder on your PATH
```

The link follows later `cargo build --release` runs.

## Log in

Kenjo signs you in with Google in the browser, so `kenjo` borrows the token
from your browser session. A token lasts **48 h from your last Kenjo sign-in**
(not from when you copy it) and can't be renewed, so you repeat this when it
runs out. Sign out of Kenjo and back in first to get all 48 h.

1. Open https://app.kenjo.io in your browser, signed in.
2. Open the developer console (Cmd+Option+I, Console tab) and run these two
   lines, one at a time. If the browser warns about pasting, type
   `allow pasting` first.
   ```js
   r = await (await fetch('https://api.kenjo.io/auth/cookie',{credentials:'include'})).json(); r.access_token ? 'token ready' : r
   ```
   ```js
   copy(r.access_token)
   ```
3. In the terminal, before copying or screenshotting anything else (both
   replace the clipboard):
   ```bash
   pbpaste | kenjo login
   ```
   It prints `Signed in as …; token valid for 23 h`.

`kenjo login --help` shows these steps too. Every command warns when the token
has less than 4 h left, and stops with these steps once it has expired.

The token is saved in `~/.config/kenjo/config.json`, readable only by you.

## Use

```bash
kenjo shifts 2026-11                  # a month
kenjo shifts 2026-12-02               # a day
kenjo shifts 2026-11-01 2026-11-15    # a range
kenjo shifts 2026-11 --json           # for scripts

kenjo set 2026-12-03 07:30-16:10 --break 12:00-12:30 --location Office --dry-run
kenjo set 2026-12-03 07:30-16:10 --break 12:00-12:30 --location Office
```

`set` creates the day's shift, or changes only what differs; running it again
with the same values sends nothing. Options you leave out stay as they are
(`--no-break` removes breaks). Days with more than one shift are refused.
`--dry-run` prints the request instead of sending it.

Every change shows up in the shift's history in Kenjo as coming from the API.
Deleting shifts isn't supported; use the web app.

## Time off

```bash
kenjo requests 2026                                    # your requests in a year, month, day or range
kenjo request 2027-02-15 --type urlaub --dry-run       # preview only
kenjo request 2027-02-15 --type urlaub                 # one day
kenjo request 2027-02-15 2027-02-19 --type urlaub --note "Ski trip"
kenjo request 2027-02-15 --type urlaub --half morning  # or afternoon
kenjo cancel 2027-02-15 --note "plans changed"         # the request starting that day
```

`--type` is the time-off type as your company named it in Kenjo, ignoring
case; a wrong name lists yours. Only day-based types work, not hourly ones.

`request` first shows Kenjo's preview (days used, balance left) and refuses
weekends, public holidays and overlaps with an existing request. It then asks
`Submit? [y/N]`: **a submitted request notifies your approver.** `cancel` asks
the same way and then shows the status Kenjo reports. Outside a terminal, both
need `--yes`.
