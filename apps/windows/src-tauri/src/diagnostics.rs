//! Diagnostic log for finding the cause of a problem afterwards (T25.8).
//!
//! It stays on this computer and is never sent anywhere. Every line passes [`redact`].

use chrono::Local;
use std::fmt::Display;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

const LOG_FILE: &str = "diagnostics.log";
const PREVIOUS_LOG_FILE: &str = "diagnostics.old.log";
const MAX_LOG_BYTES: u64 = 256 * 1024;
const MAX_MESSAGE_CHARS: usize = 1_000;
/// Shortest run of characters that is treated as a secret when it contains a digit. Account and
/// organization ids are longer, HTTP codes and dates are shorter.
const MIN_SECRET_CHARS: usize = 20;

static LOG: OnceLock<DiagnosticLog> = OnceLock::new();

struct DiagnosticLog {
    dir: PathBuf,
    home: Option<String>,
    write_lock: Mutex<()>,
}

impl DiagnosticLog {
    fn new(dir: &Path, home: Option<&Path>) -> Self {
        Self {
            dir: dir.to_path_buf(),
            home: home.map(|h| h.display().to_string()),
            write_lock: Mutex::new(()),
        }
    }

    fn path(&self) -> PathBuf {
        self.dir.join(LOG_FILE)
    }

    fn write(&self, message: &str) -> std::io::Result<()> {
        let line = format!(
            "{} {}\n",
            Local::now().format("%Y-%m-%d %H:%M:%S"),
            redact(message, self.home.as_deref())
        );
        let _guard = self
            .write_lock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let path = self.path();
        if fs::metadata(&path).is_ok_and(|meta| meta.len() > MAX_LOG_BYTES) {
            fs::rename(&path, self.dir.join(PREVIOUS_LOG_FILE))?;
        }
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?
            .write_all(line.as_bytes())
    }
}

/// Starts the log in `dir` and also records panics, which a release build shows nowhere.
pub fn init(dir: &Path, home: Option<&Path>) {
    if LOG.set(DiagnosticLog::new(dir, home)).is_err() {
        return;
    }
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log(info);
        default_hook(info);
    }));
}

/// Adds one line. A log that cannot be written must not disturb the app.
pub fn log(message: impl Display) {
    let message = message.to_string();
    if let Some(log) = LOG.get() {
        let _ = log.write(&message);
    }
    if cfg!(debug_assertions) {
        eprintln!("[UsagePulse] {}", redact(&message, None));
    }
}

/// The current log file, once the log was started.
pub fn log_path() -> Option<PathBuf> {
    LOG.get().map(DiagnosticLog::path)
}

/// Makes one short line without tokens, ids, e-mail addresses and the name in the home folder.
fn redact(message: &str, home: Option<&str>) -> String {
    let text = match home {
        Some(home) if !home.is_empty() => message.replace(home, "~"),
        _ => message.to_string(),
    };
    let mut line = String::new();
    let mut word = String::new();
    for c in text.chars().take(MAX_MESSAGE_CHARS) {
        if c.is_ascii_alphanumeric() || "-_+=%.@".contains(c) {
            word.push(c);
        } else {
            push_redacted(&mut line, &word);
            word.clear();
            line.push(if c.is_control() { ' ' } else { c });
        }
    }
    push_redacted(&mut line, &word);
    line
}

fn push_redacted(line: &mut String, word: &str) {
    if word.contains('@') {
        line.push_str("[email]");
        return;
    }
    for (index, part) in word.split('.').enumerate() {
        if index > 0 {
            line.push('.');
        }
        let is_long = part.len() >= MIN_SECRET_CHARS && part.contains(|c: char| c.is_ascii_digit());
        line.push_str(if is_long || part.contains("sk-ant-") {
            "[hidden]"
        } else {
            part
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn hides_secrets_ids_and_personal_data_but_keeps_the_cause() {
        let hidden = |message: &str| redact(message, Some("C:\\Users\\someone"));
        for secret in [
            "sk-ant-sid01-abc",
            "ya29.a0AfB_byC1234567890abcdefgh",
            "1//0gAbCdEfGh1234567890-abcdef",
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0",
            "3f2b8c1e-5a77-4c3e-9d10-8a6b1c2d3e4f",
            "someone@example.com",
        ] {
            let line = hidden(&format!("request \"{secret}\" failed"));
            assert!(line.starts_with("request \"") && line.ends_with("\" failed"), "{line}");
            assert!(line.contains("[hidden]") || line.contains("[email]"), "{line}");
            let longest = secret.split(['.', '/', '@']).max_by_key(|p| p.len()).unwrap();
            assert!(!line.contains(longest), "{line}");
        }
        assert_eq!(
            hidden("snapshots.json write failed: C:\\Users\\someone\\a.tmp\r\n(os error 5) HTTP 503"),
            "snapshots.json write failed: ~\\a.tmp  (os error 5) HTTP 503"
        );
        assert_eq!(hidden(&"가".repeat(3_000)).chars().count(), MAX_MESSAGE_CHARS);
    }

    #[test]
    fn appends_lines_and_keeps_one_previous_file() {
        let dir = tempdir().unwrap();
        let log = DiagnosticLog::new(dir.path(), None);
        log.write("first").unwrap();
        log.write("second").unwrap();
        let text = fs::read_to_string(log.path()).unwrap();
        assert_eq!(text.lines().count(), 2);
        assert!(text.lines().last().unwrap().ends_with(" second"));

        for round in ["old", "newer"] {
            fs::write(log.path(), round.repeat(MAX_LOG_BYTES as usize)).unwrap();
            log.write("after the limit").unwrap();
            assert_eq!(fs::read_to_string(log.path()).unwrap().lines().count(), 1);
            let previous = fs::read_to_string(dir.path().join(PREVIOUS_LOG_FILE)).unwrap();
            assert!(previous.starts_with(round));
        }
    }
}
