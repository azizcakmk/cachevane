//! Data sent to the web UI. Plain, flat structs turned into JSON by serde.
//!
//! `rename_all = "camelCase"` makes `rule_id` arrive as `ruleId`, the usual
//! JavaScript style.

use cachevane_core::Item;
use cachevane_core::clean::{Method, Outcome};
use cachevane_core::drives::{DiskChange, Space};
use cachevane_core::log::Totals;
use cachevane_core::rules::Kind;
use serde::Serialize;
use std::time::SystemTime;

/// One scan result row.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemView {
    /// Position in the backend's result list. The UI only ever sends these
    /// ids back, never paths.
    pub id: usize,
    pub rule_id: String,
    pub name: String,
    pub category: String,
    pub safety: &'static str,
    /// "project" (inside a project folder) or "global" (a tool's cache).
    pub kind: &'static str,
    pub description: String,
    pub verified: bool,
    pub report_only: bool,
    /// Number of files/folders deleted for partial rules (0 = whole folder).
    pub entry_count: usize,
    pub path: String,
    pub size: u64,
    pub age_days: Option<u64>,
}

impl ItemView {
    pub fn new(id: usize, item: &Item) -> Self {
        ItemView {
            id,
            rule_id: item.rule.id.clone(),
            name: item.rule.name.clone(),
            category: item.rule.category.clone(),
            safety: item.rule.safety.as_str(),
            kind: match item.rule.kind {
                Kind::Project => "project",
                Kind::Global => "global",
            },
            description: item.rule.description.clone(),
            verified: item.rule.verified,
            report_only: item.rule.report_only,
            entry_count: item.entries.len(),
            path: item.path.display().to_string(),
            size: item.size,
            age_days: item.modified.and_then(days_since),
        }
    }
}

fn days_since(time: SystemTime) -> Option<u64> {
    let elapsed = SystemTime::now().duration_since(time).ok()?;
    Some(elapsed.as_secs() / 86_400)
}

/// Answer of the `scan` command.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResponse {
    /// Changes on every scan; `clean` must send the one it is acting on.
    pub generation: u64,
    pub items: Vec<ItemView>,
    pub errors: usize,
    pub tracked_skipped: usize,
    pub elapsed_ms: u64,
    /// Size and free space of the scanned disks.
    pub disk: Option<DiskView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskView {
    pub total: u64,
    pub free: u64,
}

impl From<Space> for DiskView {
    fn from(space: Space) -> Self {
        DiskView {
            total: space.total,
            free: space.free,
        }
    }
}

/// What Cachevane has cleaned so far (from the local log).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HistoryView {
    pub freed: u64,
    pub cleaned: usize,
}

impl From<Totals> for HistoryView {
    fn from(totals: Totals) -> Self {
        HistoryView {
            freed: totals.freed,
            cleaned: totals.cleaned,
        }
    }
}

/// Progress message sent while scanning (event "scan-progress").
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub message: String,
    pub found: usize,
    pub found_size: u64,
}

/// Answer of the `load_rules` command.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RulesInfo {
    pub count: usize,
    pub warnings: Vec<String>,
}

/// How one selected item would be cleaned.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewRow {
    pub id: usize,
    /// "permanent", "trash", "command" or "blocked".
    pub how: &'static str,
    pub command: Option<String>,
    /// Apps that must be closed first.
    pub blocked_by: Vec<String>,
}

/// What happened to one item.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutcomeView {
    pub id: usize,
    pub name: String,
    pub path: String,
    pub freed: u64,
    pub how: String,
    pub skipped: Option<String>,
    pub errors: Vec<String>,
}

impl OutcomeView {
    pub fn new(id: usize, name: &str, outcome: &Outcome) -> Self {
        let how = match (&outcome.command, outcome.method) {
            (Some(command), _) => format!("ran `{command}`"),
            (None, Method::Trash) => "moved to trash".to_string(),
            (None, Method::Permanent) => "deleted".to_string(),
        };
        OutcomeView {
            id,
            name: name.to_string(),
            path: outcome.path.display().to_string(),
            freed: outcome.freed,
            how,
            skipped: outcome.skipped.clone(),
            errors: outcome.errors.clone(),
        }
    }
}

/// Answer of the `clean` command.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanReport {
    pub outcomes: Vec<OutcomeView>,
    pub freed: u64,
    pub elapsed_ms: u64,
    pub log_path: Option<String>,
    /// Free space of each affected disk before and after cleaning.
    pub disks: Vec<DiskChangeView>,
}

/// One disk's free space before and after cleaning.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiskChangeView {
    /// Where the disk is mounted: `C:\`, `/`.
    pub name: String,
    pub total: u64,
    pub free_before: u64,
    pub free_after: u64,
}

impl From<DiskChange> for DiskChangeView {
    fn from(change: DiskChange) -> Self {
        DiskChangeView {
            name: change.mount.display().to_string(),
            total: change.total,
            free_before: change.free_before,
            free_after: change.free_after,
        }
    }
}

/// Progress message sent while cleaning (event "clean-progress").
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CleanProgress {
    /// Items finished so far.
    pub done: usize,
    pub total: usize,
    pub freed: u64,
    /// The folder being cleaned now.
    pub current: String,
}
