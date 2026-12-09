//! "Is the app still running?" checks for rules with `requires_closed`.
//! Deleting a cache while its app runs can crash the app or fail half way.

use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System};

/// Names of the processes running at one moment.
pub struct RunningProcesses {
    names: Vec<String>,
}

impl RunningProcesses {
    /// Takes a snapshot of the running processes.
    pub fn snapshot() -> Self {
        let refresh = RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing());
        let names = match System::new_with_specifics(refresh) {
            Ok(mut system) => {
                system.refresh_processes(ProcessesToUpdate::All, true);
                system
                    .processes()
                    .values()
                    .map(|p| p.name().to_string_lossy().to_string())
                    .collect()
            }
            Err(_) => Vec::new(),
        };
        RunningProcesses { names }
    }

    /// A fixed list, for tests.
    pub fn from_names(names: &[&str]) -> Self {
        RunningProcesses {
            names: names.iter().map(|n| n.to_string()).collect(),
        }
    }

    /// Which of `wanted` are running? Case-insensitive, and `Code` also
    /// matches `Code.exe`.
    pub fn running_of(&self, wanted: &[String]) -> Vec<String> {
        let mut found: Vec<String> = wanted
            .iter()
            .filter(|w| self.names.iter().any(|n| same_program(n, w)))
            .cloned()
            .collect();
        found.dedup();
        found
    }
}

fn same_program(process: &str, wanted: &str) -> bool {
    let strip = |s: &str| {
        let lower = s.to_lowercase();
        lower
            .strip_suffix(".exe")
            .map(str::to_string)
            .unwrap_or(lower)
    };
    strip(process) == strip(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_with_or_without_exe() {
        let running = RunningProcesses::from_names(&["Code.exe", "explorer.exe"]);
        let wanted = vec!["Code".to_string(), "Cursor.exe".to_string()];
        assert_eq!(running.running_of(&wanted), vec!["Code".to_string()]);
    }

    #[test]
    fn snapshot_sees_this_test_process() {
        let me = std::env::current_exe().unwrap();
        let name = me.file_name().unwrap().to_string_lossy().to_string();
        let running = RunningProcesses::snapshot();
        assert_eq!(running.running_of(std::slice::from_ref(&name)), vec![name]);
    }
}
