//! Cleaning: deletes what a scan found, after every safety check.

use crate::process::RunningProcesses;
use crate::rules::Safety;
use crate::safety;
use crate::scan::Item;
use crate::size::dir_size;
use anyhow::{Result, bail};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// How something is deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// Gone for good; the disk space is freed right away.
    Permanent,
    /// Moved to the Recycle Bin / Trash; space is freed when it is emptied.
    Trash,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Permanent => "permanent",
            Method::Trash => "trash",
        }
    }
}

/// Picks the method: `danger` items ALWAYS go to the trash, whatever the user
/// chose. Others are deleted permanently unless the user prefers the trash
/// (the trash does not free space and is very slow for many small files).
pub fn method_for(safety: Safety, prefer_trash: bool) -> Method {
    if safety == Safety::Danger || prefer_trash {
        Method::Trash
    } else {
        Method::Permanent
    }
}

/// User choices for a clean run.
#[derive(Debug, Clone, Default)]
pub struct CleanOptions {
    /// Move everything to the trash instead of deleting permanently.
    pub prefer_trash: bool,
    /// Never run a rule's `clean_command`; delete the folder instead.
    pub skip_commands: bool,
}

/// What happened to one item.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub rule_id: String,
    pub path: PathBuf,
    pub method: Method,
    /// Bytes freed (or moved to the trash).
    pub freed: u64,
    /// The rule's clean command, if it was used instead of deleting.
    pub command: Option<String>,
    /// Why nothing was done, if the item was skipped as a whole.
    pub skipped: Option<String>,
    /// Problems with single files or folders (in use, permission …).
    pub errors: Vec<String>,
}

/// Cleans items one by one. Keeps state that is shared during one run.
pub struct Cleaner {
    options: CleanOptions,
    processes: RunningProcesses,
    /// Commands already run in this session and whether they worked.
    /// Several items can share one command (Composer's three cache folders).
    commands_run: HashMap<String, bool>,
}

impl Cleaner {
    pub fn new(options: CleanOptions, processes: RunningProcesses) -> Self {
        Cleaner {
            options,
            processes,
            commands_run: HashMap::new(),
        }
    }

    /// The command that will be run instead of deleting `item`, if any.
    /// Commands delete permanently, so they are not used when the trash is wanted.
    pub fn command_for(&self, item: &Item) -> Option<String> {
        if self.options.skip_commands || item.is_partial() || self.method(item) != Method::Permanent
        {
            return None;
        }
        item.rule.clean_command.clone()
    }

    /// Apps that must be closed before `item` can be cleaned but are running.
    pub fn blocking_apps(&self, item: &Item) -> Vec<String> {
        self.processes.running_of(&item.rule.requires_closed)
    }

    /// The method that will be used for `item`.
    pub fn method(&self, item: &Item) -> Method {
        method_for(item.rule.safety, self.options.prefer_trash)
    }

    /// Cleans one item. Never panics; problems end up in the outcome.
    pub fn clean(&mut self, item: &Item) -> Outcome {
        let mut outcome = Outcome {
            rule_id: item.rule.id.clone(),
            path: item.path.clone(),
            method: self.method(item),
            freed: 0,
            command: None,
            skipped: None,
            errors: Vec::new(),
        };

        if item.rule.report_only {
            outcome.skipped = Some("report only, never deleted".into());
            return outcome;
        }
        let running = self.blocking_apps(item);
        if !running.is_empty() {
            outcome.skipped = Some(format!("close {} first", running.join(", ")));
            return outcome;
        }

        // The tool's own clean command is preferred when there is one.
        if let Some(command) = self.command_for(item) {
            let worked = match self.commands_run.get(&command) {
                Some(result) => *result,
                None => {
                    let result = run_command(&command);
                    if let Err(e) = &result {
                        outcome.errors.push(format!(
                            "`{command}` failed ({e:#}), deleting the folder instead"
                        ));
                    }
                    self.commands_run.insert(command.clone(), result.is_ok());
                    result.is_ok()
                }
            };
            if worked {
                let left = if item.path.exists() {
                    dir_size(&item.path)
                } else {
                    0
                };
                outcome.freed = item.size.saturating_sub(left);
                outcome.command = Some(command);
                return outcome;
            }
        }

        // What to delete: the listed entries, or the whole folder.
        let targets: Vec<(&Path, u64)> = if item.is_partial() {
            item.entries
                .iter()
                .map(|e| (e.path.as_path(), e.size))
                .collect()
        } else {
            vec![(item.path.as_path(), item.size)]
        };

        for (target, size) in targets {
            if let Err(e) = safety::check_deletable(target, &item.root) {
                outcome.errors.push(format!("{e:#}"));
                continue;
            }
            match delete(target, outcome.method) {
                Ok(()) => outcome.freed += size,
                Err(e) => {
                    // Partly deleted (e.g. a file in use): count what is gone.
                    if target.exists() {
                        outcome.freed += size.saturating_sub(dir_size(target));
                    } else {
                        outcome.freed += size;
                    }
                    outcome.errors.push(format!("{}: {e:#}", target.display()));
                }
            }
        }
        outcome
    }
}

/// Runs a rule's clean command through the system shell.
fn run_command(command: &str) -> Result<()> {
    let mut shell = if cfg!(windows) {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", command]);
        cmd
    } else {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", command]);
        cmd
    };
    crate::git::hide_console_window(&mut shell);

    let output = shell.output()?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let first_line = stderr.lines().next().unwrap_or("").trim();
        bail!("exit code {:?} {first_line}", output.status.code());
    }
    Ok(())
}

/// Deletes one file or folder with the given method.
fn delete(path: &Path, method: Method) -> Result<()> {
    match method {
        Method::Trash => trash::delete(path)?,
        Method::Permanent => {
            // remove_dir_all does not follow links inside the folder; it
            // removes the link itself.
            if std::fs::symlink_metadata(path)?.is_dir() {
                std::fs::remove_dir_all(path)?;
            } else {
                std::fs::remove_file(path)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::parse_rules;
    use crate::scan::Entry;
    use std::fs;

    const RULES: &str = r#"
[[rule]]
id = "deps"
name = "deps"
category = "Test"
kind = "project"
safety = "safe"
dir_name = "node_modules"
description = "x"

[[rule]]
id = "editor-cache"
name = "editor cache"
category = "Test"
kind = "global"
safety = "safe"
paths.windows = ["{home}/c"]
paths.unix = ["{home}/c"]
requires_closed = ["Code.exe"]
description = "x"

[[rule]]
id = "with-command"
name = "with command"
category = "Test"
kind = "global"
safety = "safe"
paths.windows = ["{home}/w"]
paths.unix = ["{home}/w"]
clean_command = "exit 0"
description = "x"

[[rule]]
id = "failing-command"
name = "failing command"
category = "Test"
kind = "global"
safety = "safe"
paths.windows = ["{home}/f"]
paths.unix = ["{home}/f"]
clean_command = "exit 3"
description = "x"

[[rule]]
id = "disk"
name = "disk"
category = "Test"
kind = "global"
safety = "danger"
paths.windows = ["{home}/d"]
paths.unix = ["{home}/d"]
report_only = true
description = "x"

[[rule]]
id = "logs"
name = "logs"
category = "Test"
kind = "global"
safety = "safe"
paths.windows = ["{home}/l"]
paths.unix = ["{home}/l"]
contents_only = true
description = "x"
"#;

    fn rule(id: &str) -> crate::rules::Rule {
        parse_rules(RULES, "test")
            .unwrap()
            .into_iter()
            .find(|r| r.id == id)
            .unwrap()
    }

    fn item(id: &str, path: PathBuf, root: PathBuf, size: u64, entries: Vec<Entry>) -> Item {
        Item {
            rule: rule(id),
            path,
            root,
            entries,
            size,
            modified: None,
        }
    }

    fn cleaner(running: &[&str]) -> Cleaner {
        Cleaner::new(
            CleanOptions::default(),
            RunningProcesses::from_names(running),
        )
    }

    #[test]
    fn danger_always_goes_to_trash() {
        assert_eq!(method_for(Safety::Danger, false), Method::Trash);
        assert_eq!(method_for(Safety::Safe, false), Method::Permanent);
        assert_eq!(method_for(Safety::Caution, true), Method::Trash);
    }

    #[test]
    fn deletes_whole_folder_permanently() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("app/node_modules");
        fs::create_dir_all(target.join("pkg")).unwrap();
        fs::write(target.join("pkg/index.js"), vec![0u8; 40]).unwrap();
        let it = item("deps", target.clone(), dir.path().to_path_buf(), 40, vec![]);

        let outcome = cleaner(&[]).clean(&it);

        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        assert_eq!(outcome.freed, 40);
        assert!(!target.exists());
        assert!(dir.path().join("app").exists()); // parent untouched
    }

    #[test]
    fn deletes_read_only_files() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("app/node_modules");
        fs::create_dir_all(&target).unwrap();
        let file = target.join("locked.js");
        fs::write(&file, "x").unwrap();
        let mut perms = fs::metadata(&file).unwrap().permissions();
        perms.set_readonly(true);
        fs::set_permissions(&file, perms).unwrap();
        let it = item("deps", target.clone(), dir.path().to_path_buf(), 1, vec![]);

        let outcome = cleaner(&[]).clean(&it);

        assert!(outcome.errors.is_empty(), "{:?}", outcome.errors);
        assert!(!target.exists());
    }

    #[test]
    fn deletes_only_entries_of_partial_items() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("l");
        fs::create_dir_all(&logs).unwrap();
        fs::write(logs.join("old.log"), vec![0u8; 10]).unwrap();
        fs::write(logs.join(".gitignore"), "*").unwrap();
        let entries = vec![Entry {
            path: logs.join("old.log"),
            size: 10,
            modified: None,
        }];
        let it = item("logs", logs.clone(), logs.clone(), 10, entries);

        let outcome = cleaner(&[]).clean(&it);

        assert_eq!(outcome.freed, 10);
        assert!(!logs.join("old.log").exists());
        assert!(logs.join(".gitignore").exists());
        assert!(logs.exists()); // the folder itself stays
    }

    #[test]
    fn refuses_targets_outside_root() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("allowed");
        let outside = dir.path().join("elsewhere/node_modules");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&outside).unwrap();
        let it = item("deps", outside.clone(), root, 1, vec![]);

        let outcome = cleaner(&[]).clean(&it);

        assert_eq!(outcome.freed, 0);
        assert_eq!(outcome.errors.len(), 1);
        assert!(outside.exists());
    }

    #[test]
    fn skips_when_app_is_running() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("c");
        fs::create_dir_all(&cache).unwrap();
        let it = item("editor-cache", cache.clone(), cache.clone(), 1, vec![]);

        let outcome = cleaner(&["Code.exe"]).clean(&it);

        assert!(outcome.skipped.unwrap().contains("Code.exe"));
        assert!(cache.exists());
    }

    #[test]
    fn prefers_clean_command() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("w");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("a"), vec![0u8; 5]).unwrap();
        let it = item("with-command", cache.clone(), cache.clone(), 5, vec![]);

        let outcome = cleaner(&[]).clean(&it);

        assert_eq!(outcome.command.as_deref(), Some("exit 0"));
        assert!(cache.exists()); // the command ran, the folder was not deleted
        assert_eq!(outcome.freed, 0); // "exit 0" removes nothing
    }

    #[test]
    fn failing_command_falls_back_to_delete() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("f");
        fs::create_dir_all(&cache).unwrap();
        fs::write(cache.join("a"), vec![0u8; 5]).unwrap();
        let it = item("failing-command", cache.clone(), cache.clone(), 5, vec![]);

        let outcome = cleaner(&[]).clean(&it);

        assert!(outcome.command.is_none());
        assert_eq!(outcome.errors.len(), 1);
        assert_eq!(outcome.freed, 5);
        assert!(!cache.exists());
    }

    #[test]
    fn no_command_when_trash_is_preferred() {
        let options = CleanOptions {
            prefer_trash: true,
            ..Default::default()
        };
        let cleaner = Cleaner::new(options, RunningProcesses::from_names(&[]));
        let it = item(
            "with-command",
            PathBuf::from("/x"),
            PathBuf::from("/x"),
            1,
            vec![],
        );
        assert!(cleaner.command_for(&it).is_none());
    }

    #[test]
    fn never_deletes_report_only() {
        let dir = tempfile::tempdir().unwrap();
        let disk = dir.path().join("d");
        fs::create_dir_all(&disk).unwrap();
        let it = item("disk", disk.clone(), disk.clone(), 1, vec![]);

        let outcome = cleaner(&[]).clean(&it);

        assert!(outcome.skipped.is_some());
        assert!(disk.exists());
    }
}
