//! Cachevane command line tool. It only reads arguments, calls the core
//! library and prints results; all the logic lives in `cachevane-core`.

mod output;

use anyhow::{Result, bail};
use cachevane_core::clean::{CleanOptions, Cleaner};
use cachevane_core::filter::{self, Filter};
use cachevane_core::process::RunningProcesses;
use cachevane_core::rules::Safety;
use cachevane_core::vars::Vars;
use cachevane_core::{Item, ScanResult, drives, loader, log, scan_global, scan_projects};
use clap::{Args, Parser, Subcommand, ValueEnum};
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

// `#[derive(Parser)]` → clap generates the argument parsing code from these structs.
// `///` comments become the help text of `cachevane --help`.

/// Finds and cleans developer caches and dependency folders. Works fully offline.
#[derive(Parser)]
#[command(name = "cachevane", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Lists what can be cleaned. Deletes nothing.
    Scan(ScanArgs),
    /// Shows a preview, asks, then cleans. Only `safe` items unless --level is given.
    Clean(CleanArgs),
    /// Lists all known rules.
    Rules,
}

/// What to scan and how to filter it. Shared by `scan` and `clean`.
#[derive(Args)]
struct ScanArgs {
    /// Folders to search for projects (node_modules, target, vendor …)
    paths: Vec<PathBuf>,

    /// Also look at global caches (npm, Composer, VS Code, AI tools …)
    #[arg(long)]
    global: bool,

    /// Global caches + projects on every fixed local disk
    #[arg(long)]
    all: bool,

    /// Only projects not touched for at least DAYS days
    #[arg(long, value_name = "DAYS")]
    older_than: Option<u64>,

    /// Only items at least this big, e.g. 500MB, 2GB (plain numbers are MB)
    #[arg(long, value_name = "SIZE", value_parser = parse_size)]
    min_size: Option<u64>,

    /// Highest safety level to include [scan: danger, clean: safe]
    #[arg(long, value_enum)]
    level: Option<Level>,

    /// Only these rules (repeatable), see `cachevane rules`
    #[arg(long = "rule", value_name = "ID")]
    rules: Vec<String>,
}

/// Options of `cachevane clean`.
#[derive(Args)]
struct CleanArgs {
    #[command(flatten)]
    scan: ScanArgs,

    /// Only show what would be deleted
    #[arg(long)]
    dry_run: bool,

    /// Move everything to the trash instead of deleting permanently
    /// (`danger` items always go to the trash)
    #[arg(long)]
    trash: bool,

    /// Do not ask for confirmation (`danger` items still ask)
    #[arg(long, short)]
    yes: bool,

    /// Skip tool commands (npm cache clean, composer clear-cache …) and delete the folders directly
    #[arg(long)]
    no_commands: bool,
}

/// `--level` values. clap's `ValueEnum` turns them into `safe` / `caution` / `danger`.
#[derive(Clone, Copy, ValueEnum)]
enum Level {
    Safe,
    Caution,
    Danger,
}

impl Level {
    fn to_safety(self) -> Safety {
        match self {
            Level::Safe => Safety::Safe,
            Level::Caution => Safety::Caution,
            Level::Danger => Safety::Danger,
        }
    }
}

// `Result<()>` → on error, anyhow prints the message and exits with an error code.
fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::Scan(args) => {
            let result = collect(&args, Safety::Danger)?;
            output::print_items(&result);
            Ok(())
        }
        Command::Clean(args) => run_clean(&args),
        Command::Rules => {
            let loaded = loader::load_rules()?;
            output::print_warnings(&loaded.warnings);
            output::print_rules(&loaded.rules);
            Ok(())
        }
    }
}

/// Runs the scans asked for in `args` and applies the filters.
/// `default_level` is used when `--level` is not given.
fn collect(args: &ScanArgs, default_level: Safety) -> Result<ScanResult> {
    if args.paths.is_empty() && !args.global && !args.all {
        bail!("nothing to scan: give a folder, --global or --all (see `cachevane scan --help`)");
    }
    for path in &args.paths {
        if !path.is_dir() {
            bail!("folder not found: {}", path.display());
        }
    }

    let loaded = loader::load_rules()?;
    output::print_warnings(&loaded.warnings);

    // Rebuilding the path from its parts gives it the OS separator
    // ("C:/a/b" → "C:\a\b" on Windows) so printed paths look consistent.
    let mut roots: Vec<PathBuf> = args
        .paths
        .iter()
        .map(|p| p.components().collect())
        .collect();
    if args.all {
        roots.extend(drives::local_disk_roots());
    }

    let started = Instant::now();
    let mut result = ScanResult::default();
    if args.global || args.all {
        eprintln!("Scanning global caches …");
        result.merge(scan_global(&loaded.rules, &Vars::from_system()));
    }
    for root in &roots {
        eprintln!("Scanning {} …", root.display());
        result.merge(scan_projects(root, &loaded.rules));
    }
    eprintln!("Scanned in {}.", output::format_duration(started.elapsed()));
    eprintln!();

    let filter = Filter {
        older_than_days: args.older_than,
        min_size: args.min_size,
        max_safety: args.level.map_or(default_level, Level::to_safety),
        rule_ids: args.rules.clone(),
    };
    let items: Vec<Item> = filter::apply(std::mem::take(&mut result.items), &filter);
    result.items = items;
    Ok(result)
}

/// `cachevane clean`: scan, preview, confirm, clean, log.
fn run_clean(args: &CleanArgs) -> Result<()> {
    let result = collect(&args.scan, Safety::Safe)?;
    let items: Vec<Item> = result
        .items
        .into_iter()
        .filter(|item| !item.rule.report_only)
        .collect();
    if items.is_empty() {
        println!("Nothing to clean.");
        return Ok(());
    }

    let options = CleanOptions {
        prefer_trash: args.trash,
        skip_commands: args.no_commands,
    };
    let mut cleaner = Cleaner::new(options, RunningProcesses::snapshot());
    output::print_preview(&items, &cleaner);

    if args.dry_run {
        println!(
            "
Dry run: nothing was deleted."
        );
        return Ok(());
    }

    let ready: Vec<&Item> = items
        .iter()
        .filter(|item| cleaner.blocking_apps(item).is_empty())
        .collect();
    if ready.is_empty() {
        println!(
            "
Nothing can be cleaned right now: close the apps listed above first."
        );
        return Ok(());
    }
    if !confirm(&ready, args.yes)? {
        println!("Cancelled. Nothing was deleted.");
        return Ok(());
    }

    println!();
    // Free space before cleaning, to show what the disks really gained.
    let paths: Vec<PathBuf> = ready.iter().map(|item| item.path.clone()).collect();
    let disks_before = drives::disks_of(&paths);
    let started = Instant::now();
    let mut outcomes = Vec::new();
    let mut log_path = None;
    let mut log_failed = false;
    for item in ready {
        let outcome = cleaner.clean(item);
        output::print_outcome(&outcome);
        // Logged right away, so the log is complete even if Cachevane is stopped midway.
        match log::append(std::slice::from_ref(&outcome)) {
            Ok(path) => log_path = Some(path),
            Err(e) if !log_failed => {
                eprintln!("warning: could not write the log: {e:#}");
                log_failed = true;
            }
            Err(_) => {}
        }
        outcomes.push(outcome);
    }
    output::print_clean_summary(&outcomes, started.elapsed());
    output::print_disk_changes(&drives::compare(&disks_before, &drives::disks_of(&paths)));
    if let Some(path) = log_path {
        println!("Log: {}", path.display());
    }
    Ok(())
}

/// Asks before deleting. `danger` items always need the word "delete" typed,
/// even with --yes, because they may hold the user's own data.
fn confirm(items: &[&Item], yes: bool) -> Result<bool> {
    let danger: Vec<&&Item> = items
        .iter()
        .filter(|item| item.rule.safety == Safety::Danger)
        .collect();
    if !danger.is_empty() {
        println!(
            "
These may contain your own data. They will be moved to the trash:"
        );
        for item in danger {
            println!("  {} - {}", item.rule.name, item.path.display());
            println!("    {}", item.rule.description);
        }
        return Ok(ask("Type \"delete\" to continue: ")? == "delete");
    }
    if yes {
        return Ok(true);
    }
    let total: u64 = items.iter().map(|item| item.size).sum();
    let question = format!(
        "
Clean {} items ({})? [y/N] ",
        items.len(),
        cachevane_core::format_size(total)
    );
    let answer = ask(&question)?.to_lowercase();
    Ok(answer == "y" || answer == "yes")
}

/// Prints `prompt` and reads one line. End of input counts as "no answer".
fn ask(prompt: &str) -> Result<String> {
    print!("{prompt}");
    std::io::stdout().flush()?;
    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;
    Ok(line.trim().to_string())
}

/// "500MB" → bytes. Units: B, KB, MB, GB, TB (1024 based). No unit = MB.
fn parse_size(text: &str) -> Result<u64, String> {
    let text = text.trim().to_uppercase();
    let split = text
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let number: f64 = number
        .parse()
        .map_err(|_| format!("not a size: \"{text}\" (try 500MB or 2GB)"))?;
    let multiplier: u64 = match unit.trim() {
        "B" => 1,
        "KB" | "K" => 1024,
        "" | "MB" | "M" => 1024 * 1024,
        "GB" | "G" => 1024 * 1024 * 1024,
        "TB" | "T" => 1024 * 1024 * 1024 * 1024,
        other => return Err(format!("unknown unit \"{other}\" (use KB, MB, GB)")),
    };
    Ok((number * multiplier as f64) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sizes() {
        assert_eq!(parse_size("500"), Ok(500 * 1024 * 1024));
        assert_eq!(parse_size("500MB"), Ok(500 * 1024 * 1024));
        assert_eq!(parse_size("1.5gb"), Ok(1536 * 1024 * 1024));
        assert_eq!(parse_size("10 KB"), Ok(10 * 1024));
        assert!(parse_size("abc").is_err());
        assert!(parse_size("5PB").is_err());
    }

    #[test]
    fn cli_definition_is_valid() {
        // clap checks the whole argument definition for mistakes.
        use clap::CommandFactory;
        Cli::command().debug_assert();
    }
}
