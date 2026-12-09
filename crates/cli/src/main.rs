//! DevSweep komut satırı aracı. Sadece argümanları okur ve core'u çağırır.

use anyhow::{Result, bail};
use clap::{Parser, Subcommand};
use devsweep_core::{find_node_modules, format_size};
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
    /// Klasör altındaki node_modules klasörlerini bulur ve boyutlarını listeler (hiçbir şey silmez).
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

    println!("Taranıyor: {}\n", path.display());
    let result = find_node_modules(path);

    if result.found.is_empty() {
        println!("Hiç node_modules bulunamadı.");
    }

    let mut total: u64 = 0;
    for item in &result.found {
        // {:>10} → 10 karakter genişliğinde sağa yasla, boyutlar alt alta hizalı dursun.
        println!("{:>10}   {}", format_size(item.size), item.path.display());
        total += item.size;
    }

    println!(
        "\nToplam: {} klasör, {}",
        result.found.len(),
        format_size(total)
    );
    if result.errors > 0 {
        println!("({} klasöre erişilemedi)", result.errors);
    }

    Ok(())
}
