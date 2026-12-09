//! DevSweep command line tool. It only reads arguments and calls the core library.

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use devsweep_core::{format_size, loader, scan_projects};
use std::path::{Path, PathBuf};

// `#[derive(Parser)]` → clap generates the argument parsing code from this struct.
// `///` comments become the help text of `devsweep --help`.

/// Finds and cleans developer caches and dependency folders.
#[derive(Parser)]
#[command(name = "devsweep", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Lists project folders (node_modules, target, vendor…) under a folder. Deletes nothing.
    Scan {
        /// Folder to scan
        path: PathBuf,
    },
}

// `Result<()>` → on error, anyhow prints the message and exits with an error code.
fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::Scan { path } => scan(&path),
    }
}

fn scan(path: &Path) -> Result<()> {
    if !path.is_dir() {
        bail!("folder not found: {}", path.display());
    }

    let loaded = loader::load_rules()?;
    println!("Scanning {}\n", path.display());
    let result = scan_projects(path, &loaded.rules);

    if result.items.is_empty() {
        println!("Nothing to clean.");
    }

    let mut total: u64 = 0;
    for item in &result.items {
        // {:>10} → right-align in 10 characters so sizes line up.
        println!(
            "{:>10}   {:<22} {}",
            format_size(item.size),
            item.rule.name,
            item.path.display()
        );
        total += item.size;
    }

    println!(
        "\nTotal: {} items, {}",
        result.items.len(),
        format_size(total)
    );
    if result.errors > 0 {
        println!("({} folders could not be read)", result.errors);
    }

    Ok(())
}
