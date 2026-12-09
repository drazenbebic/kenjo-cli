//! Helpers for the hidden `kenjo api` command: raw calls for exploring Kenjo's API.

pub fn parse_method(method: &str) -> Result<&'static str, String> {
    match method.to_ascii_uppercase().as_str() {
        "GET" => Ok("GET"),
        "POST" => Ok("POST"),
        "PUT" => Ok("PUT"),
        "DELETE" => Ok("DELETE"),
        _ => Err(format!(
            "unsupported method {method:?}; use GET, POST, PUT or DELETE"
        )),
    }
}

/// Whether a call can change data. Kenjo reads through GET and through POSTs to `…/find` and `…/pre-request`.
pub fn needs_write(method: &str, path: &str) -> bool {
    let path = path.split('?').next().unwrap_or(path);
    match method {
        "GET" => false,
        "POST" => !(path.ends_with("/find") || path.ends_with("/pre-request")),
        _ => true,
    }
}

/// Replaces `{me}` with the signed-in user's id.
pub fn expand_me(s: &str, user: &str) -> String {
    s.replace("{me}", user)
}

/// Replaces every 24-character lowercase-hex id (Kenjo's ids) with `{id}`.
pub fn mask_ids(text: &str) -> String {
    const LEN: usize = 24;
    let b = text.as_bytes();
    let is_id_char = |c: u8| c.is_ascii_digit() || (b'a'..=b'f').contains(&c);
    let (mut out, mut i) = (String::with_capacity(text.len()), 0);
    while i < b.len() {
        let is_id = (i == 0 || !b[i - 1].is_ascii_alphanumeric())
            && b.len() - i >= LEN
            && b[i..i + LEN].iter().all(|&c| is_id_char(c))
            && b.get(i + LEN).is_none_or(|c| !c.is_ascii_alphanumeric());
        if is_id {
            out.push_str("{id}");
            i += LEN;
        } else {
            let c = text[i..].chars().next().expect("i is on a char boundary");
            out.push(c);
            i += c.len_utf8();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn methods_ignore_case() {
        assert_eq!(parse_method("get"), Ok("GET"));
        assert_eq!(parse_method("Delete"), Ok("DELETE"));
        assert!(parse_method("PATCH").unwrap_err().contains("GET"));
    }

    #[test]
    fn reads_need_no_write_flag() {
        assert!(!needs_write("GET", "/attendance-category-db/all"));
        assert!(!needs_write("POST", "/user-attendance-db/find"));
        assert!(!needs_write(
            "POST",
            "/controller/time-off-user-request/pre-request"
        ));
        assert!(!needs_write("POST", "/time-off-request-db/find?x=1"));
    }

    #[test]
    fn writes_need_the_write_flag() {
        assert!(needs_write("POST", "/time-off-request-db"));
        assert!(needs_write(
            "PUT",
            "/user-attendance-db/64b7f0c2a1e4d9b3c8f10001"
        ));
        assert!(needs_write(
            "DELETE",
            "/user-attendance-db/64b7f0c2a1e4d9b3c8f10001/api"
        ));
        assert!(needs_write("POST", "/user-attendance-db/finder"));
    }

    #[test]
    fn me_becomes_the_user_id() {
        assert_eq!(
            expand_me(
                "/controller/time-off-user-policy/policies-assigned/{me}",
                "U1"
            ),
            "/controller/time-off-user-policy/policies-assigned/U1"
        );
        assert_eq!(
            expand_me(r#"{"_userId":"{me}"}"#, "U1"),
            r#"{"_userId":"U1"}"#
        );
    }

    #[test]
    fn ids_are_masked_but_other_hex_is_not() {
        let text = r##"{"_id": "64b7f0c2a1e4d9b3c8f10001", "color": "#7b61ff", "hash": "64b7f0c2a1e4d9b3c8f10001aa"}"##;
        assert_eq!(
            mask_ids(text),
            r##"{"_id": "{id}", "color": "#7b61ff", "hash": "64b7f0c2a1e4d9b3c8f10001aa"}"##
        );
        assert_eq!(
            mask_ids("/x/64B7F0C2A1E4D9B3C8F10001/y"),
            "/x/64B7F0C2A1E4D9B3C8F10001/y"
        );
    }
}
