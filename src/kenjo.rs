use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use ureq::{Body, RequestBuilder, http::Response};

use crate::shift::{Category, Shift};
use crate::time::Date;
use crate::timeoff::{Policy, Preview, Request};

const BASE: &str = "https://api.kenjo.io";
// Kenjo's API rejects requests without the web app's Origin (see openapi.yaml).
const ORIGIN: &str = "https://app.kenjo.io";

pub struct Client {
    agent: ureq::Agent,
    token: String,
}

pub fn api_error(status: u16, body: &str) -> String {
    // Kenjo sends errors as a bare JSON string.
    let msg = serde_json::from_str::<String>(body).unwrap_or_else(|_| body.to_string());
    if status == 401 {
        return format!("Kenjo rejected the token ({msg}).\n{LOGIN_STEPS}");
    }
    format!("Kenjo error {status}: {msg}")
}

/// A usable token on the clipboard: well-formed and not expired (tokens without `exp` are left to Kenjo).
pub fn token_from_clipboard(text: &str, now: i64) -> Option<String> {
    let token = clean_token(text).ok()?;
    match token_expiry(&token) {
        Some(exp) if exp <= now => None,
        _ => Some(token),
    }
}

/// Accepts a pasted token (optionally prefixed with "Bearer ") and checks it looks like a JWT.
pub fn clean_token(input: &str) -> Result<String, String> {
    let t = input.trim();
    let t = t.strip_prefix("Bearer ").unwrap_or(t).trim();
    let parts: Vec<&str> = t.split('.').collect();
    let base64url = |p: &&str| {
        !p.is_empty()
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if t.starts_with("eyJ") && parts.len() == 3 && parts.iter().all(base64url) {
        Ok(t.to_string())
    } else {
        Err(format!(
            "that doesn't look like a Kenjo token (one line starting with eyJ, three parts separated by dots).\n{LOGIN_STEPS}"
        ))
    }
}

pub const APP_URL: &str = "https://app.kenjo.io";

macro_rules! console_lines {
    () => {
        "    r = await (await fetch('https://api.kenjo.io/auth/cookie',{credentials:'include'})).json(); r.access_token ? 'token ready' : r
    copy(r.access_token)"
    };
}

/// The two lines to run in the browser console on app.kenjo.io; `copy()` must be its own line.
pub const CONSOLE_LINES: &str = console_lines!();

pub const LOGIN_STEPS: &str = concat!(
    "To log in, run `kenjo login`: it opens Kenjo in your browser and waits for the token you copy there.
In the browser's developer console (Cmd+Option+I, Console tab) run these two lines, one at a time
(if the browser warns about pasting, type `allow pasting` first):
",
    console_lines!(),
    "
A token lasts 48 h from your last Kenjo sign-in; sign out and back in first to get all 48 h.
Scripts can pass the token on stdin instead: pbpaste | kenjo login"
);

const WARN_BELOW_SECS: i64 = 4 * 3600;

fn base64url_decode(s: &str) -> Option<Vec<u8>> {
    let (mut out, mut buf, mut bits) = (Vec::new(), 0u32, 0u32);
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'-' => 62,
            b'_' => 63,
            b'=' => continue,
            _ => return None,
        } as u32;
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// The token's `exp` claim (unix seconds), read without checking the signature.
pub fn token_expiry(token: &str) -> Option<i64> {
    let payload = base64url_decode(token.split('.').nth(1)?)?;
    serde_json::from_slice::<Value>(&payload).ok()?["exp"].as_i64()
}

pub fn fmt_remaining(secs: i64) -> String {
    match secs {
        ..=0 => "expired".into(),
        3600.. => format!("{} h", secs / 3600),
        _ => format!("{} min", (secs / 60).max(1)),
    }
}

/// Err when the token has expired, Ok(Some(warning)) when it expires soon.
pub fn check_expiry(token: &str, now: i64) -> Result<Option<String>, String> {
    let Some(exp) = token_expiry(token) else {
        return Ok(None);
    };
    let left = exp - now;
    if left <= 0 {
        return Err(format!("your Kenjo token has expired.\n{LOGIN_STEPS}"));
    }
    if left < WARN_BELOW_SECS {
        return Ok(Some(format!(
            "your Kenjo token expires in {}; log in again soon with kenjo login",
            fmt_remaining(left)
        )));
    }
    Ok(None)
}

fn parse<T: DeserializeOwned>(text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|e| format!("unexpected answer from Kenjo: {e}"))
}

impl Client {
    pub fn new(token: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(std::time::Duration::from_secs(30)))
            .build()
            .into();
        Client {
            agent,
            token: token.to_string(),
        }
    }

    fn headers<B>(&self, r: RequestBuilder<B>) -> RequestBuilder<B> {
        r.header("Authorization", format!("Bearer {}", self.token))
            .header("Origin", ORIGIN)
            .header("Accept", "application/json")
    }

    // Any 2xx is success: a write that worked must never look failed and invite a retry.
    fn read(res: Result<Response<Body>, ureq::Error>) -> Result<String, String> {
        let mut res = res.map_err(|e| format!("could not reach Kenjo: {e}"))?;
        let status = res.status().as_u16();
        let text = res
            .body_mut()
            .read_to_string()
            .map_err(|e| format!("could not read Kenjo's answer: {e}"))?;
        if !(200..300).contains(&status) {
            return Err(api_error(status, &text));
        }
        Ok(text)
    }

    fn get(&self, path: &str) -> Result<String, String> {
        Self::read(self.headers(self.agent.get(format!("{BASE}{path}"))).call())
    }

    fn post(&self, path: &str, body: &Value) -> Result<String, String> {
        Self::read(
            self.headers(self.agent.post(format!("{BASE}{path}")))
                .send_json(body),
        )
    }

    fn put(&self, path: &str, body: &Value) -> Result<String, String> {
        Self::read(
            self.headers(self.agent.put(format!("{BASE}{path}")))
                .send_json(body),
        )
    }

    /// Minutes Kenjo expects per day, after time off and public holidays.
    pub fn expected_time(&self, user: &str, from: Date, to: Date) -> Result<Value, String> {
        parse(&self.get(&format!(
            "/controller/user-attendance/attendance-summary/expected-time/{user}/{from}/{to}/true"
        ))?)
    }

    /// Any call, for exploring the API (`kenjo api`).
    pub fn raw(&self, method: &str, path: &str, body: Option<&Value>) -> Result<String, String> {
        let empty = json!({});
        let body = body.unwrap_or(&empty);
        match method {
            "GET" => self.get(path),
            "POST" => self.post(path, body),
            "PUT" => self.put(path, body),
            "DELETE" => Self::read(
                self.headers(self.agent.delete(format!("{BASE}{path}")))
                    .call(),
            ),
            _ => Err(format!("unsupported method {method}")),
        }
    }

    /// Returns the signed-in user's (id, email).
    pub fn me(&self) -> Result<(String, String), String> {
        let v: Value = parse(&self.get("/user-account-db/user-accounts/me")?)?;
        match (v["_id"].as_str(), v["email"].as_str()) {
            (Some(id), email) => Ok((id.to_string(), email.unwrap_or("?").to_string())),
            _ => Err("unexpected answer from Kenjo: no user id".into()),
        }
    }

    pub fn shifts(&self, user: &str, from: Date, to: Date) -> Result<Vec<Shift>, String> {
        let q = json!({
            "_userId": user,
            "date": {"$gte": format!("{from}T00:00:00.000Z"), "$lte": format!("{to}T23:59:59.999Z")},
            "_deleted": false,
        });
        parse(&self.post("/user-attendance-db/find", &q)?)
    }

    pub fn shift(&self, id: &str) -> Result<Shift, String> {
        let found: Vec<Shift> =
            parse(&self.post("/user-attendance-db/find", &json!({"_id": id}))?)?;
        found
            .into_iter()
            .next()
            .ok_or_else(|| format!("shift {id} not found after saving"))
    }

    pub fn categories(&self) -> Result<Vec<Category>, String> {
        parse(&self.get("/attendance-category-db/all")?)
    }

    pub fn create(&self, body: &Value) -> Result<Shift, String> {
        parse(&self.post("/user-attendance-db", body)?)
    }

    pub fn update(&self, id: &str, body: &Value) -> Result<(), String> {
        self.put(&format!("/user-attendance-db/{id}"), body)
            .map(|_| ())
    }

    pub fn policies(&self, user: &str) -> Result<Vec<Policy>, String> {
        parse(&self.get(&format!(
            "/controller/time-off-user-policy/policies-assigned/{user}"
        ))?)
    }

    pub fn requests(&self, user: &str) -> Result<Vec<Request>, String> {
        parse(&self.post("/time-off-request-db/find", &json!({"_userId": user}))?)
    }

    /// Kenjo's calculation for a request body, without sending the request.
    pub fn preview_request(&self, body: &Value) -> Result<Preview, String> {
        let mut q = body.clone();
        if let Some(o) = q.as_object_mut() {
            o.remove("description");
        }
        parse(&self.post("/controller/time-off-user-request/pre-request", &q)?)
    }

    /// Ok(None): Kenjo accepted the request but its answer couldn't be read.
    pub fn create_request(&self, body: &Value) -> Result<Option<Request>, String> {
        Ok(crate::timeoff::parse_created(
            &self.post("/time-off-request-db", body)?,
        ))
    }

    pub fn cancel_request(&self, id: &str, note: &str) -> Result<(), String> {
        self.put(
            &format!("/time-off-request-db/{id}/cancel"),
            &json!({"description": note}),
        )
        .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unauthorized_says_how_to_log_in_again() {
        let e = api_error(
            401,
            "\"PROGRAMMING ERROR: The received JWT token has not a valid format.\"",
        );
        assert!(e.contains("pbpaste | kenjo login"), "{e}");
        assert!(
            e.contains("The received JWT token has not a valid format."),
            "{e}"
        );
    }

    #[test]
    fn other_errors_show_status_and_unquoted_message() {
        assert_eq!(
            api_error(400, "\"Not allowed by CORS from undefined\""),
            "Kenjo error 400: Not allowed by CORS from undefined"
        );
    }

    #[test]
    fn token_is_trimmed_and_bearer_stripped() {
        assert_eq!(
            clean_token("  Bearer eyJhbGc.eyJzdWI.c2ln-_x\n").unwrap(),
            "eyJhbGc.eyJzdWI.c2ln-_x"
        );
    }

    #[test]
    fn rejects_text_that_is_not_a_token() {
        for bad in [
            "Paste this:\nfetch('x')…",
            "pbpaste | kenjo login",
            "eyJa.b",
            "",
        ] {
            let e = clean_token(bad).unwrap_err();
            assert!(e.contains("eyJ"), "{bad:?} → {e}");
        }
    }

    // Payload {"sub":"U1","exp":1765000000}
    const JWT: &str = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJVMSIsImV4cCI6MTc2NTAwMDAwMH0.c2ln";
    const EXP: i64 = 1_765_000_000;

    #[test]
    fn reads_expiry_from_token() {
        assert_eq!(token_expiry(JWT), Some(EXP));
        assert_eq!(token_expiry("not.a.token"), None);
    }

    #[test]
    fn formats_time_left() {
        assert_eq!(fmt_remaining(23 * 3600 + 100), "23 h");
        assert_eq!(fmt_remaining(45 * 60), "45 min");
        assert_eq!(fmt_remaining(0), "expired");
    }

    #[test]
    fn fresh_token_passes_quietly() {
        assert_eq!(check_expiry(JWT, EXP - 10 * 3600), Ok(None));
    }

    #[test]
    fn token_close_to_expiry_warns() {
        let w = check_expiry(JWT, EXP - 45 * 60).unwrap().unwrap();
        assert!(w.contains("45 min") && w.contains("kenjo login"), "{w}");
    }

    #[test]
    fn expired_token_fails_with_login_steps() {
        let e = check_expiry(JWT, EXP + 1).unwrap_err();
        assert!(
            e.contains("expired") && e.contains("copy(r.access_token)"),
            "{e}"
        );
    }

    #[test]
    fn undecodable_token_is_left_to_kenjo() {
        assert_eq!(check_expiry("eyJa.b.c", 0), Ok(None));
    }

    #[test]
    fn login_errors_show_the_console_steps() {
        assert!(api_error(401, "\"x\"").contains("copy(r.access_token)"));
        assert!(
            clean_token("nope")
                .unwrap_err()
                .contains("copy(r.access_token)")
        );
    }

    #[test]
    fn non_string_error_body_is_shown_as_is() {
        assert_eq!(
            api_error(500, "{\"oops\":1}"),
            "Kenjo error 500: {\"oops\":1}"
        );
    }

    #[test]
    fn clipboard_token_is_taken_only_while_valid() {
        assert_eq!(
            token_from_clipboard(&format!("{JWT}\n"), EXP - 60),
            Some(JWT.to_string())
        );
        assert_eq!(token_from_clipboard(JWT, EXP + 1), None);
        assert_eq!(token_from_clipboard("pbpaste | kenjo login", 0), None);
        assert_eq!(token_from_clipboard("", 0), None);
    }
}
