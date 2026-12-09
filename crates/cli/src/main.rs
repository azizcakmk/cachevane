//! DevSweep komut satırı aracı. Sadece argümanları okur ve core'u çağırır.

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use devsweep_core::{format_size, loader, scan_projects};
use std::path::{Path, PathBuf};

// `#[derive(Parser)]` → clap bu struct'a bakıp argüman okuma kodunu kendisi üretir.
// `///` yorumları `devsweep --help` çıktısında açıklama olarak görünür.

/// Geliştirici cache ve bağımlılık klasörlerini bulan temizleyici.
#[derive(Parser)]
#[command(name = "devsweep", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Klasör altındaki proje klasörlerini (node_modules, target, vendor…) bulur ve listeler (hiçbir şey silmez).
    Scan {
        /// Taranacak klasör
        path: PathBuf,
    },
}

// `Result<()>` → hata olursa anyhow mesajı yazdırıp programı hata koduyla bitirir.
fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Command::Scan { path } => scan(&path),
    }
}

fn scan(path: &Path) -> Result<()> {
    if !path.is_dir() {
        bail!("Klasör bulunamadı: {}", path.display());
    }

    let loaded = loader::load_rules()?;
    println!("Taranıyor: {}\n", path.display());
    let result = scan_projects(path, &loaded.rules);

    if result.items.is_empty() {
        println!("Temizlenebilecek bir şey bulunamadı.");
    }

    let mut total: u64 = 0;
    for item in &result.items {
        // {:>10} → 10 karakter genişliğinde sağa yasla, boyutlar alt alta hizalı dursun.
        println!(
            "{:>10}   {:<22} {}",
            format_size(item.size),
            item.rule.name,
            item.path.display()
        );
        total += item.size;
    }

    println!(
        "\nToplam: {} klasör, {}",
        result.items.len(),
        format_size(total)
    );
    if result.errors > 0 {
        println!("({} klasöre erişilemedi)", result.errors);
    }

    Ok(())
}
