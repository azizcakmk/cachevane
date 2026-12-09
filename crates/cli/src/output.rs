//! Printing scan results and rules as plain text tables.

use devsweep_core::rules::{Rule, Safety};
use devsweep_core::{Item, ScanResult, format_size};
use std::time::SystemTime;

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
            "Report only (shrink by hand, see `devsweep rules`): {}",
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
