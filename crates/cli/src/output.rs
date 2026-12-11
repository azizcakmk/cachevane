//! Printing scan results and rules as plain text tables.

use cachevane_core::clean::{Cleaner, Method, Outcome};
use cachevane_core::drives::DiskChange;
use cachevane_core::rules::{Rule, Safety};
use cachevane_core::{Item, ScanResult, format_size};
use std::time::{Duration, SystemTime};

/// Prints problems found in the user's own rule files.
pub fn print_warnings(warnings: &[String]) {
    for warning in warnings {
        eprintln!("warning: {warning}");
    }
}

/// Prints the found items as a table, largest first, with totals.
pub fn print_items(result: &ScanResult) {
    if result.items.is_empty() {
        println!("Nothing to clean.");
    } else {
        println!(
            "{:>10}  {:<8} {:>6}  {:<34} PATH",
            "SIZE", "SAFETY", "AGE", "WHAT"
        );
        for item in &result.items {
            print_item(item);
        }
    }

    println!();
    print_totals(&result.items);
    if result.tracked_skipped > 0 {
        println!(
            "{} matches skipped because git tracks files in them.",
            result.tracked_skipped
        );
    }
    if result.errors > 0 {
        println!("{} folders could not be read.", result.errors);
    }
    if result.items.iter().any(|i| !i.rule.verified) {
        println!("* rule not verified on a real machine yet; paths may differ.");
    }
}

fn print_item(item: &Item) {
    let mut what = item.rule.name.clone();
    if !item.rule.verified {
        what.push_str(" *");
    }
    if item.rule.report_only {
        what.push_str(" (report only)");
    }
    if item.is_partial() {
        what.push_str(&format!(" [{} entries]", item.entries.len()));
    }
    println!(
        "{:>10}  {:<8} {:>6}  {:<34} {}",
        format_size(item.size),
        item.rule.safety.as_str(),
        age(item.modified),
        what,
        item.path.display()
    );
}

/// Totals per safety level, plus what is report only.
fn print_totals(items: &[Item]) {
    let cleanable: Vec<&Item> = items.iter().filter(|i| !i.rule.report_only).collect();
    let total: u64 = cleanable.iter().map(|i| i.size).sum();
    println!(
        "Total cleanable: {} in {} items",
        format_size(total),
        cleanable.len()
    );
    for safety in [Safety::Safe, Safety::Caution, Safety::Danger] {
        let size: u64 = cleanable
            .iter()
            .filter(|i| i.rule.safety == safety)
            .map(|i| i.size)
            .sum();
        if size > 0 {
            println!("  {:<8} {}", safety.as_str(), format_size(size));
        }
    }
    let report_only: u64 = items
        .iter()
        .filter(|i| i.rule.report_only)
        .map(|i| i.size)
        .sum();
    if report_only > 0 {
        println!(
            "Report only (shrink by hand, see `cachevane rules`): {}",
            format_size(report_only)
        );
    }
}

/// "214d" since the date, or "-" when unknown.
fn age(modified: Option<SystemTime>) -> String {
    let Some(modified) = modified else {
        return "-".into();
    };
    match SystemTime::now().duration_since(modified) {
        Ok(elapsed) => format!("{}d", elapsed.as_secs() / 86_400),
        Err(_) => "0d".into(), // date in the future
    }
}

/// Prints every rule grouped by category.
pub fn print_rules(rules: &[Rule]) {
    let mut categories: Vec<&str> = rules.iter().map(|r| r.category.as_str()).collect();
    categories.sort();
    categories.dedup();

    for category in categories {
        println!("{category}");
        for rule in rules.iter().filter(|r| r.category == category) {
            let mut flags = Vec::new();
            if rule.report_only {
                flags.push("report only");
            }
            if !rule.verified {
                flags.push("unverified");
            }
            let flags = if flags.is_empty() {
                String::new()
            } else {
                format!(" ({})", flags.join(", "))
            };
            println!(
                "  {:<28} {:<8} {}{}",
                rule.id,
                rule.safety.as_str(),
                rule.name,
                flags
            );
        }
        println!();
    }
    println!("{} rules. Details and paths: rules/*.toml", rules.len());
}

/// Preview before cleaning: what will happen to each item.
pub fn print_preview(items: &[Item], cleaner: &Cleaner) {
    println!(
        "{:>10}  {:<8} {:<34} {:<26} PATH",
        "SIZE", "SAFETY", "WHAT", "HOW"
    );
    let mut permanent = 0;
    let mut trash = 0;
    let mut blocked = 0;
    for item in items {
        let running = cleaner.blocking_apps(item);
        let how = if !running.is_empty() {
            blocked += item.size;
            format!("blocked: close {}", running.join(", "))
        } else if let Some(command) = cleaner.command_for(item) {
            permanent += item.size;
            format!("run `{command}`")
        } else {
            let method = cleaner.method(item);
            match method {
                Method::Permanent => permanent += item.size,
                Method::Trash => trash += item.size,
            }
            method.as_str().to_string()
        };
        println!(
            "{:>10}  {:<8} {:<34} {:<26} {}",
            format_size(item.size),
            item.rule.safety.as_str(),
            item.rule.name,
            how,
            item.path.display()
        );
    }

    println!();
    println!("Frees right away:   {}", format_size(permanent));
    if trash > 0 {
        println!(
            "Moved to the trash: {} (space is freed when the trash is emptied)",
            format_size(trash)
        );
    }
    if blocked > 0 {
        println!(
            "Blocked:            {} (close the apps above and run again)",
            format_size(blocked)
        );
    }
}

/// One line per cleaned item, plus its problems.
pub fn print_outcome(outcome: &Outcome) {
    if let Some(reason) = &outcome.skipped {
        println!("  skipped  {} ({reason})", outcome.path.display());
        return;
    }
    let how = match &outcome.command {
        Some(command) => format!("ran `{command}`"),
        None => outcome.method.as_str().to_string(),
    };
    println!(
        "{:>10}  {:<12} {}",
        format_size(outcome.freed),
        how,
        outcome.path.display()
    );
    for error in &outcome.errors {
        println!("            ! {error}");
    }
}

/// Totals after cleaning.
pub fn print_clean_summary(outcomes: &[Outcome], elapsed: Duration) {
    let freed: u64 = outcomes.iter().map(|o| o.freed).sum();
    let problems: usize = outcomes.iter().map(|o| o.errors.len()).sum();
    println!();
    println!(
        "Done: {} cleaned in {}.",
        format_size(freed),
        format_duration(elapsed)
    );
    if outcomes
        .iter()
        .any(|o| o.method == Method::Trash && o.freed > 0)
    {
        println!("Items in the trash still use disk space until you empty it.");
    }
    if problems > 0 {
        println!("{problems} files or folders could not be deleted (in use or no permission).");
    }
}

/// Free space of each disk before and after cleaning, e.g.
/// `C:\  74.5 GB → 77.0 GB free  (+2.5 GB)`.
pub fn print_disk_changes(changes: &[DiskChange]) {
    for change in changes {
        println!(
            "{}  {} → {} free  (+{})",
            change.mount.display(),
            format_size(change.free_before),
            format_size(change.free_after),
            format_size(change.gained())
        );
    }
}

/// 850 ms → "0.9 s", 75 s → "1 min 15 s".
pub fn format_duration(elapsed: Duration) -> String {
    let secs = elapsed.as_secs_f64();
    if secs < 60.0 {
        format!("{secs:.1} s")
    } else {
        let whole = elapsed.as_secs();
        format!("{} min {} s", whole / 60, whole % 60)
    }
}
