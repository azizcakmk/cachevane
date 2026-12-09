//! DevSweep command line tool. It only reads arguments, calls the core
//! library and prints results; all the logic lives in `devsweep-core`.

mod output;

use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand, ValueEnum};
use devsweep_core::filter::{self, Filter};
use devsweep_core::rules::Safety;
use devsweep_core::vars::Vars;
use devsweep_core::{Item, ScanResult, drives, loader, scan_global, scan_projects};
use std::path::PathBuf;

// `#[derive(Parser)]` → clap generates the argument parsing code from these structs.
// `///` comments become the help text of `devsweep --help`.

/// Finds and cleans developer caches and dependency folders. Works fully offline.
#[derive(Parser)]
#[command(name = "devsweep", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Lists what can be cleaned. Deletes nothing.
    Scan(ScanArgs),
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

    /// Highest safety level to include
    #[arg(long, value_enum, default_value_t = Level::Danger)]
    level: Level,

    /// Only these rules (repeatable), see `devsweep rules`
    #[arg(long = "rule", value_name = "ID")]
    rules: Vec<String>,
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
            let result = collect(&args)?;
            output::print_items(&result);
            Ok(())
        }
        Command::Rules => {
            let loaded = loader::load_rules()?;
            output::print_warnings(&loaded.warnings);
            output::print_rules(&loaded.rules);
            Ok(())
        }
    }
}

/// Runs the scans asked for in `args` and applies the filters.
fn collect(args: &ScanArgs) -> Result<ScanResult> {
    if args.paths.is_empty() && !args.global && !args.all {
        bail!("nothing to scan: give a folder, --global or --all (see `devsweep scan --help`)");
    }
    for path in &args.paths {
        if !path.is_dir() {
            bail!("folder not found: {}", path.display());
        }
    }

    let loaded = loader::load_rules()?;
    output::print_warnings(&loaded.warnings);

    let mut roots = args.paths.clone();
    if args.all {
        roots.extend(drives::local_disk_roots());
    }

    let mut result = ScanResult::default();
    if args.global || args.all {
        eprintln!("Scanning global caches …");
        result.merge(scan_global(&loaded.rules, &Vars::from_system()));
    }
    for root in &roots {
        eprintln!("Scanning {} …", root.display());
        result.merge(scan_projects(root, &loaded.rules));
    }
    eprintln!();

    let filter = Filter {
        older_than_days: args.older_than,
        min_size: args.min_size,
        max_safety: args.level.to_safety(),
        rule_ids: args.rules.clone(),
    };
    let items: Vec<Item> = filter::apply(std::mem::take(&mut result.items), &filter);
    result.items = items;
    Ok(result)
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
