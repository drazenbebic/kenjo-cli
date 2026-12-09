use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Config {
    pub token: String,
    #[serde(rename = "userId")]
    pub user_id: String,
}

pub fn path() -> Result<PathBuf, String> {
    path_from(std::env::var_os("HOME"))
}

// Without HOME the path would be relative, putting the token in the current directory.
pub fn path_from(home: Option<std::ffi::OsString>) -> Result<PathBuf, String> {
    match home {
        Some(h) if !h.is_empty() => Ok(PathBuf::from(h).join(".config/kenjo/config.json")),
        _ => Err("HOME is not set, so there is nowhere safe to keep the token".into()),
    }
}

// shortcut: Unix file modes only (macOS/Linux); Windows support needs another way to keep the token private.
pub fn save_to(p: &Path, c: &Config) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};

    let fail = |e: std::io::Error| format!("could not save {}: {e}", p.display());
    if let Some(dir) = p.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)
            .map_err(fail)?;
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(p)
        .map_err(fail)?;
    // mode() only applies to new files; tighten an existing one too.
    f.set_permissions(std::fs::Permissions::from_mode(0o600))
        .map_err(fail)?;
    let json = serde_json::to_string_pretty(c).map_err(|e| e.to_string())?;
    f.write_all(json.as_bytes()).map_err(fail)
}

pub fn load_from(p: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(p).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("not logged in.\n{}", crate::kenjo::LOGIN_STEPS),
        _ => format!("could not read {}: {e}", p.display()),
    })?;
    serde_json::from_str(&text).map_err(|e| {
        format!(
            "{} is invalid ({e}).\n{}",
            p.display(),
            crate::kenjo::LOGIN_STEPS
        )
    })
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("kenjo-cli-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("kenjo").join("config.json")
    }

    #[test]
    fn round_trips_with_private_permissions() {
        let p = temp("roundtrip");
        let c = Config {
            token: "a.b.c".into(),
            user_id: "U1".into(),
        };
        save_to(&p, &c).unwrap();
        assert_eq!(load_from(&p).unwrap(), c);
        assert_eq!(
            std::fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            std::fs::metadata(p.parent().unwrap())
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
    }

    #[test]
    fn config_lives_under_home() {
        assert_eq!(
            path_from(Some("/Users/x".into())).unwrap(),
            PathBuf::from("/Users/x/.config/kenjo/config.json")
        );
    }

    #[test]
    fn missing_home_is_an_error() {
        assert!(path_from(None).unwrap_err().contains("HOME"));
        assert!(path_from(Some("".into())).unwrap_err().contains("HOME"));
    }

    #[test]
    fn missing_file_says_how_to_log_in() {
        let e = load_from(&temp("missing")).unwrap_err();
        assert!(e.contains("pbpaste | kenjo login"), "{e}");
    }
}
