//! Local clean log: every clean run appends what was deleted, when and how much.
//! The log never leaves the machine.

use crate::clean::Outcome;
use anyhow::{Context, Result};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Where the log lives: `%LOCALAPPDATA%\cachevane\clean.log`,
/// `~/Library/Application Support/cachevane/clean.log`, `~/.local/share/cachevane/clean.log`.
pub fn log_path() -> Option<PathBuf> {
    dirs::data_local_dir().map(|dir| dir.join("cachevane").join("clean.log"))
}

/// Appends one line per outcome to the default log file.
pub fn append(outcomes: &[Outcome]) -> Result<PathBuf> {
    let path = log_path().context("no local data folder on this system")?;
    append_to(&path, outcomes)?;
    Ok(path)
}

/// Appends one tab separated line per outcome to `path`:
/// `time  result  method  bytes  rule  path  details`
pub fn append_to(path: &Path, outcomes: &[Outcome]) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .with_context(|| format!("cannot open {}", path.display()))?;

    let time = humantime::format_rfc3339_seconds(SystemTime::now());
    for outcome in outcomes {
        let (result, method) = if let Some(reason) = &outcome.skipped {
            ("skipped", reason.clone())
        } else if let Some(command) = &outcome.command {
            ("ok", format!("command: {command}"))
        } else if outcome.errors.is_empty() {
            ("ok", outcome.method.as_str().to_string())
        } else {
            ("partial", outcome.method.as_str().to_string())
        };
        // Keep one line per outcome: no tabs or new lines inside fields.
        let details = outcome.errors.join(" | ").replace(['\t', '\n', '\r'], " ");
        writeln!(
            file,
            "{time}\t{result}\t{method}\t{}\t{}\t{}\t{details}",
            outcome.freed,
            outcome.rule_id,
            outcome.path.display()
        )?;
    }
    Ok(())
}

/// Everything Cachevane has cleaned so far, from the log.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Totals {
    /// Bytes freed in total.
    pub freed: u64,
    /// Number of items cleaned (fully or partly).
    pub cleaned: usize,
}

/// Totals from the default log file. No log yet means zero.
pub fn totals() -> Totals {
    log_path()
        .map(|path| totals_from(&path))
        .unwrap_or_default()
}

/// Adds up the `ok` and `partial` lines of a log file.
pub fn totals_from(path: &Path) -> Totals {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Totals::default();
    };
    let mut totals = Totals::default();
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 4 || !matches!(fields[1], "ok" | "partial") {
            continue;
        }
        if let Ok(bytes) = fields[3].parse::<u64>() {
            totals.freed += bytes;
            totals.cleaned += 1;
        }
    }
    totals
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clean::Method;

    #[test]
    fn appends_lines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("logs/clean.log");
        let outcome = Outcome {
            rule_id: "node-modules".into(),
            path: PathBuf::from("/p/node_modules"),
            method: Method::Permanent,
            freed: 1234,
            command: None,
            skipped: None,
            errors: vec![],
        };

        append_to(&path, std::slice::from_ref(&outcome)).unwrap();
        append_to(&path, &[outcome]).unwrap();

        let text = std::fs::read_to_string(&path).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].contains("\tok\tpermanent\t1234\tnode-modules\t"));
    }

    #[test]
    fn totals_add_up_cleaned_items_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clean.log");
        std::fs::write(
            &path,
            "t\tok\tpermanent\t100\tnode-modules\t/a\t\n\
             t\tskipped\tclose Code first\t0\tvscode\t/b\t\n\
             t\tpartial\ttrash\t50\tcargo-target\t/c\tin use\n\
             broken line\n",
        )
        .unwrap();
        assert_eq!(
            totals_from(&path),
            Totals {
                freed: 150,
                cleaned: 2
            }
        );
        assert_eq!(
            totals_from(&dir.path().join("missing.log")),
            Totals::default()
        );
    }
}
