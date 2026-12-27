//! A plain-text log of every run, for support: what setup did, step by
//! step, and why it failed. It goes to `%TEMP%\<app id>-setup.log` (or
//! `--log FILE`), replacing the last run's, and never holds up setup: a log
//! that can't be written is simply skipped.

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

static LOG: Mutex<Option<File>> = Mutex::new(None);
static PATH: Mutex<Option<PathBuf>> = Mutex::new(None);
static STARTED: Mutex<Option<Instant>> = Mutex::new(None);

/// Where this run's log is, once it has started.
pub fn path() -> Option<PathBuf> {
    PATH.lock().ok().and_then(|path| path.clone())
}

/// Where a run's log goes when `--log` doesn't say.
pub fn default_path(app_id: &str) -> PathBuf {
    std::env::temp_dir().join(format!("{}-setup.log", bach_pack::paths::safe_dir_name(app_id)))
}

/// Where an update run's log goes (`--check-update`, `--update`, ...): not
/// the install log's file, because the setup file an update starts writes
/// that one while this log is still open.
pub fn update_path(app_id: &str) -> PathBuf {
    std::env::temp_dir().join(format!("{}-update.log", bach_pack::paths::safe_dir_name(app_id)))
}

/// Where the run before this one left its log: `<name>.previous.log`.
fn previous_path(path: &Path) -> PathBuf {
    path.with_extension("previous.log")
}

/// Starts the log at `path`, with a first line naming the run and the time.
/// The last run's log is kept beside it: whoever starts setup again after a
/// failure would otherwise wipe the lines that say why it failed.
pub fn start(path: &Path, first_line: &str) {
    if path.is_file() {
        let _ = std::fs::rename(path, previous_path(path));
    }
    if let Ok(mut started) = STARTED.lock() {
        *started = Some(Instant::now());
    }
    let Ok(mut file) = File::create(path) else {
        return;
    };
    // A byte order mark, so every editor reads the log as UTF-8.
    let _ = file.write_all("\u{feff}".as_bytes());
    if let Ok(mut log) = LOG.lock() {
        *log = Some(file);
    }
    if let Ok(mut remembered) = PATH.lock() {
        *remembered = Some(path.to_path_buf());
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|time| time.as_secs()).unwrap_or(0);
    line(&format!("{first_line} (started {})", bach_pack::feedsig::format_utc(now)));
}

/// Adds a line, with the seconds since setup's log began.
pub fn line(text: &str) {
    let Ok(mut log) = LOG.lock() else {
        return;
    };
    if let Some(file) = log.as_mut() {
        let since = STARTED.lock().ok().and_then(|started| *started).map_or(0.0, |started| started.elapsed().as_secs_f64());
        let _ = writeln!(file, "[{since:8.2}s] {text}");
        let _ = file.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_land_in_the_file() {
        let path = std::env::temp_dir().join(format!("bach-log-test-{}.log", std::process::id()));
        start(&path, "Installing Hello 1.0");
        line("Copying Hello");
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("Installing Hello 1.0") && text.contains("Copying Hello"), "{text}");
        assert!(text.contains("(started 20") && text.contains("s] Copying Hello"), "{text}");
        start(&path, "A second run");
        let previous = std::fs::read_to_string(previous_path(&path)).unwrap();
        assert!(previous.contains("Copying Hello"), "the last run's log is kept: {previous}");
        *LOG.lock().unwrap() = None;
        std::fs::remove_file(previous_path(&path)).unwrap();
        std::fs::remove_file(path).unwrap();
    }
}
