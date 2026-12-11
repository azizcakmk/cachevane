//! Commands the web UI can call with `invoke("name", { ... })`.
//!
//! Security model: the UI can choose folders to SCAN, but it can never name a
//! path to DELETE. It only sends ids of items the backend found itself, and
//! every deletion still goes through the core's safety checks.

use crate::view::{
    CleanProgress, CleanReport, HistoryView, ItemView, OutcomeView, PreviewRow, RulesInfo,
    ScanProgress, ScanResponse,
};
use cachevane_core::clean::{CleanOptions, Cleaner, Method};
use cachevane_core::process::RunningProcesses;
use cachevane_core::rules::{Rule, Safety};
use cachevane_core::vars::Vars;
use cachevane_core::{Item, ScanResult, drives, loader, log, scan_global, scan_projects};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;
use tauri::{AppHandle, Emitter, State};

/// State shared by all commands.
#[derive(Default)]
pub struct AppState {
    scan: Mutex<ScanState>,
}

/// The latest scan. `None` marks items that were cleaned since.
#[derive(Default)]
struct ScanState {
    generation: u64,
    items: Vec<Option<Item>>,
}

/// What the UI asks to scan.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanRequest {
    paths: Vec<String>,
    global: bool,
    all: bool,
}

/// Cleaning choices from the UI.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CleanChoices {
    prefer_trash: bool,
    skip_commands: bool,
}

impl CleanChoices {
    fn options(&self) -> CleanOptions {
        CleanOptions {
            prefer_trash: self.prefer_trash,
            skip_commands: self.skip_commands,
        }
    }
}

/// Number of rules and problems in the user's own rule files.
#[tauri::command]
pub fn load_rules() -> Result<RulesInfo, String> {
    let loaded = loader::load_rules().map_err(|e| format!("{e:#}"))?;
    Ok(RulesInfo {
        count: loaded.rules.len(),
        warnings: loaded.warnings,
    })
}

/// Scans and stores the results. Runs on a background thread so the window
/// stays responsive; sends "scan-progress" events while it works.
#[tauri::command]
pub async fn scan(
    app: AppHandle,
    state: State<'_, AppState>,
    request: ScanRequest,
) -> Result<ScanResponse, String> {
    let started = Instant::now();
    let worker_app = app.clone();
    let (result, disk_paths) =
        tauri::async_runtime::spawn_blocking(move || run_scan(&worker_app, &request))
            .await
            .map_err(|e| e.to_string())??;
    let disk = drives::space_of(&disk_paths).map(Into::into);

    let mut scan = state.scan.lock().map_err(|e| e.to_string())?;
    scan.generation += 1;
    let items: Vec<ItemView> = result
        .items
        .iter()
        .enumerate()
        .map(|(id, item)| ItemView::new(id, item))
        .collect();
    scan.items = result.items.into_iter().map(Some).collect();

    Ok(ScanResponse {
        generation: scan.generation,
        items,
        errors: result.errors,
        tracked_skipped: result.tracked_skipped,
        elapsed_ms: started.elapsed().as_millis() as u64,
        disk,
    })
}

/// Space freed and items cleaned so far, from the local log.
#[tauri::command]
pub fn history() -> HistoryView {
    log::totals().into()
}

/// Scans and returns the results plus the paths whose disks were scanned.
fn run_scan(app: &AppHandle, request: &ScanRequest) -> Result<(ScanResult, Vec<PathBuf>), String> {
    let rules: Vec<Rule> = loader::load_rules().map_err(|e| format!("{e:#}"))?.rules;

    let mut roots: Vec<PathBuf> = Vec::new();
    for path in &request.paths {
        let path = PathBuf::from(path);
        if !path.is_dir() {
            return Err(format!("folder not found: {}", path.display()));
        }
        roots.push(path);
    }
    if request.all {
        roots.extend(drives::local_disk_roots());
    }

    let mut result = ScanResult::default();
    let progress = |message: String, result: &ScanResult| {
        // A failed event only means the window is gone; scanning can go on.
        let _ = app.emit(
            "scan-progress",
            ScanProgress {
                message,
                found: result.items.len(),
                found_size: result.items.iter().map(|i| i.size).sum(),
            },
        );
    };

    if request.global || request.all {
        progress("Scanning global caches…".into(), &result);
        result.merge(scan_global(&rules, &Vars::from_system()));
    }
    for root in &roots {
        progress(format!("Scanning {}…", root.display()), &result);
        result.merge(scan_projects(root, &rules));
    }
    progress("Done".into(), &result);

    let mut disk_paths = roots;
    if request.global
        && let Some(home) = dirs_home()
    {
        disk_paths.push(home);
    }
    Ok((result, disk_paths))
}

/// Takes the items with these ids from the latest scan.
/// Fails if the UI is looking at an older scan.
fn selected_items(
    state: &State<'_, AppState>,
    generation: u64,
    ids: &[usize],
) -> Result<Vec<(usize, Item)>, String> {
    let scan = state.scan.lock().map_err(|e| e.to_string())?;
    if scan.generation != generation {
        return Err("These results are outdated. Please scan again.".into());
    }
    let mut items = Vec::new();
    for &id in ids {
        match scan.items.get(id) {
            Some(Some(item)) => items.push((id, item.clone())),
            Some(None) => {} // already cleaned
            None => return Err(format!("unknown item {id}")),
        }
    }
    Ok(items)
}

/// How each selected item would be cleaned. Deletes nothing.
#[tauri::command]
pub fn preview(
    state: State<'_, AppState>,
    generation: u64,
    ids: Vec<usize>,
    choices: CleanChoices,
) -> Result<Vec<PreviewRow>, String> {
    let items = selected_items(&state, generation, &ids)?;
    let cleaner = Cleaner::new(choices.options(), RunningProcesses::snapshot());

    Ok(items
        .iter()
        .map(|(id, item)| {
            let blocked_by = cleaner.blocking_apps(item);
            let command = cleaner.command_for(item);
            let how = if !blocked_by.is_empty() {
                "blocked"
            } else if command.is_some() {
                "command"
            } else {
                match cleaner.method(item) {
                    Method::Permanent => "permanent",
                    Method::Trash => "trash",
                }
            };
            PreviewRow {
                id: *id,
                how,
                command,
                blocked_by,
            }
        })
        .collect())
}

/// Cleans the selected items. `danger` items are refused unless the UI
/// confirms that the user typed the confirmation word.
#[tauri::command]
pub async fn clean(
    app: AppHandle,
    state: State<'_, AppState>,
    generation: u64,
    ids: Vec<usize>,
    choices: CleanChoices,
    confirm_danger: bool,
) -> Result<CleanReport, String> {
    let items = selected_items(&state, generation, &ids)?;
    let needs_confirmation = items
        .iter()
        .any(|(_, item)| item.rule.safety == Safety::Danger);
    if needs_confirmation && !confirm_danger {
        return Err("Items that may hold your data need an explicit confirmation.".into());
    }

    let options = choices.options();
    // Free space before cleaning, to show what the disks really gained.
    let paths: Vec<PathBuf> = items.iter().map(|(_, item)| item.path.clone()).collect();
    let disks_before = drives::disks_of(&paths);
    let started = Instant::now();
    let (outcomes, log_path) = tauri::async_runtime::spawn_blocking(move || {
        let mut cleaner = Cleaner::new(options, RunningProcesses::snapshot());
        let total = items.len();
        let mut freed = 0;
        let mut log_path = None;
        let mut outcomes = Vec::with_capacity(total);
        for (done, (id, item)) in items.into_iter().enumerate() {
            let _ = app.emit(
                "clean-progress",
                CleanProgress {
                    done,
                    total,
                    freed,
                    current: item.path.display().to_string(),
                },
            );
            let outcome = cleaner.clean(&item);
            freed += outcome.freed;
            // Logged right away, so the log is complete even if the app is closed midway.
            if let Ok(path) = log::append(std::slice::from_ref(&outcome)) {
                log_path = Some(path.display().to_string());
            }
            outcomes.push((id, item.rule.name.clone(), outcome));
        }
        (outcomes, log_path)
    })
    .await
    .map_err(|e| e.to_string())?;

    // Forget items that are gone, so they cannot be selected again.
    {
        let mut scan = state.scan.lock().map_err(|e| e.to_string())?;
        if scan.generation == generation {
            for (id, _, outcome) in &outcomes {
                if outcome.skipped.is_none()
                    && outcome.errors.is_empty()
                    && let Some(slot) = scan.items.get_mut(*id)
                {
                    *slot = None;
                }
            }
        }
    }

    Ok(CleanReport {
        freed: outcomes.iter().map(|(_, _, o)| o.freed).sum(),
        elapsed_ms: started.elapsed().as_millis() as u64,
        outcomes: outcomes
            .iter()
            .map(|(id, name, outcome)| OutcomeView::new(*id, name, outcome))
            .collect(),
        log_path,
        disks: drives::compare(&disks_before, &drives::disks_of(&paths))
            .into_iter()
            .map(Into::into)
            .collect(),
    })
}

/// The user's home folder (where most global caches live).
fn dirs_home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}
