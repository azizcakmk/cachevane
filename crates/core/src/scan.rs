//! Tarama: kurallara göre silinebilecek klasörleri/dosyaları bulur. Hiçbir şey silmez.

use crate::rules::{Kind, Rule};
use crate::size::dir_size;
use crate::wildcard;
use jwalk::WalkDir;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Silinecek tek bir parça (dosya veya klasör). `files` ve `contents_only`
/// kurallarında klasörün tamamı yerine bunlar silinir.
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// Taramada bulunan bir öğe: "şu kurala uyan şu klasör, şu kadar yer kaplıyor".
#[derive(Debug, Clone)]
pub struct Item {
    pub rule: Rule,
    /// Bulunan klasör.
    pub path: PathBuf,
    /// Güvenlik sınırı: silinecek her şey bu klasörün içinde olmalı.
    /// Proje kurallarında tarama kökü, global kurallarda kuralın klasörü.
    pub root: PathBuf,
    /// Kısmi silme (`files` / `contents_only`) için silinecek parçalar.
    /// Diğer kurallarda boştur ve klasörün tamamı silinir.
    pub entries: Vec<Entry>,
    /// Silinecek toplam boyut (byte).
    pub size: u64,
    /// Proje kurallarında: projenin kök dosyalarından en yenisinin tarihi
    /// (proje en son ne zaman ellenmiş). Kısmi silmede: en yeni parçanın tarihi.
    pub modified: Option<SystemTime>,
}

impl Item {
    /// Klasörün tamamı değil, sadece `entries` mi silinecek?
    pub fn is_partial(&self) -> bool {
        self.rule.contents_only || !self.rule.files.is_empty()
    }
}

/// Taramanın sonucu.
#[derive(Debug, Default)]
pub struct ScanResult {
    /// Bulunanlar, büyükten küçüğe sıralı.
    pub items: Vec<Item>,
    /// Okunamayan (yetki hatası vb.) klasör sayısı.
    pub errors: usize,
}

impl ScanResult {
    /// Başka bir taramanın sonucunu bununla birleştirir.
    pub fn merge(&mut self, other: ScanResult) {
        self.items.extend(other.items);
        self.errors += other.errors;
        self.sort();
    }

    fn sort(&mut self) {
        self.items.sort_by_key(|item| std::cmp::Reverse(item.size));
    }
}

// ---------------------------------------------------------------------------
// Atlanan klasörler
// ---------------------------------------------------------------------------

/// Her yerde atlanan klasörler.
/// - .git: içinde proje yok; taramayı hızlandırır.
/// - AppData: buradaki node_modules vb. kurulu uygulamalara ait; silinirse
///   uygulama bozulur. Buradaki cache'ler `global` kurallarla bilerek hedeflenir.
const SKIP_ANYWHERE: [&str; 4] = [
    ".git",
    "AppData",
    "$Recycle.Bin",
    "System Volume Information",
];

/// Sadece disk kökünde atlanan sistem klasörleri (C:\Windows, /proc …).
/// Başka bir yerde bu isimde bir klasör (ör. projelerdeki `dev`) normal taranır.
const SKIP_AT_DISK_ROOT: [&str; 25] = [
    // Windows
    "Windows",
    "Program Files",
    "Program Files (x86)",
    "ProgramData",
    "Recovery",
    "PerfLogs",
    // macOS / Linux
    "System",
    "Volumes",
    "private",
    "cores",
    "proc",
    "sys",
    "dev",
    "run",
    "snap",
    "boot",
    "usr",
    "bin",
    "sbin",
    "lib",
    "lib32",
    "lib64",
    "etc",
    "mnt",
    "media",
];

/// Sadece kullanıcı klasöründe (home) atlananlar: araçların global cache'leri.
/// Bunların içindeki node_modules / target vb. projelere değil araçlara ait.
const SKIP_IN_HOME: [&str; 13] = [
    "Library", // macOS uygulama verisi
    ".cargo",
    ".rustup",
    ".npm",
    ".bun",
    ".gradle",
    ".m2",
    ".nuget",
    ".cache",
    ".pub-cache",
    ".conda",
    "miniconda3",
    "anaconda3",
];

/// `parent` içindeki `name` klasörüne girilmemeli mi?
fn should_skip(parent: &Path, name: &str, home: Option<&Path>) -> bool {
    if SKIP_ANYWHERE.contains(&name) {
        return true;
    }
    let parent_is_disk_root = parent.parent().is_none();
    if parent_is_disk_root && SKIP_AT_DISK_ROOT.contains(&name) {
        return true;
    }
    if home == Some(parent) && SKIP_IN_HOME.contains(&name) {
        return true;
    }
    // Editör eklentileri: ~/.vscode/extensions, ~/.cursor/extensions vb.
    // Eklentiler çalışmak için kendi node_modules'lerine ihtiyaç duyar.
    let parent_is_dot_folder = parent
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'));
    name == "extensions" && parent_is_dot_folder
}

// ---------------------------------------------------------------------------
// Proje taraması
// ---------------------------------------------------------------------------

/// `root` altında proje kurallarına uyan klasörleri bulur.
///
/// - Eşleşen bir klasörün içine girilmez (iç içe node_modules iki kez sayılmaz).
/// - Symlink / junction takip edilmez.
/// - Bir klasöre birden fazla kural uyuyorsa listedeki ilki kazanır.
pub fn scan_projects(root: &Path, rules: &[Rule]) -> ScanResult {
    let project_rules: Vec<Rule> = rules
        .iter()
        .filter(|r| r.kind == Kind::Project)
        .cloned()
        .collect();

    // process_read_dir başka thread'lerde çalışır ve kendi kopyalarına sahip olmalı,
    // bu yüzden kurallar ve home klasörü içine taşınır (`move`).
    let walk_rules = project_rules.clone();
    let home = dirs::home_dir();
    let walker = WalkDir::new(root).skip_hidden(false).process_read_dir(
        move |_depth, parent, _state, children| {
            for entry in children.iter_mut().flatten() {
                if !entry.file_type.is_dir() {
                    continue;
                }
                let name = entry.file_name.to_string_lossy();
                if should_skip(parent, &name, home.as_deref())
                    || find_rule(&walk_rules, parent, &name).is_some()
                {
                    entry.read_children = None;
                }
            }
        },
    );

    let mut candidates: Vec<(usize, PathBuf)> = Vec::new();
    let mut errors = 0;
    for entry in walker {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                errors += 1;
                continue;
            }
        };
        // depth 0 = taramanın kökü; kökün kendisi asla aday olmaz.
        if entry.depth() == 0 || !entry.file_type().is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy();
        if let Some(index) = find_rule(&project_rules, entry.parent_path(), &name) {
            candidates.push((index, entry.path()));
        }
    }

    let mut result = ScanResult {
        items: candidates
            .into_iter()
            .map(|(index, path)| project_item(project_rules[index].clone(), path, root))
            .filter(|item| item.size > 0)
            .collect(),
        errors,
    };
    result.sort();
    result
}

/// `parent/name` klasörüne uyan ilk kuralın sırası (index).
fn find_rule(rules: &[Rule], parent: &Path, name: &str) -> Option<usize> {
    rules
        .iter()
        .position(|rule| matches_project_rule(rule, parent, name))
}

/// `parent/name` klasörü bu proje kuralına uyuyor mu?
fn matches_project_rule(rule: &Rule, parent: &Path, name: &str) -> bool {
    let segments = rule.dir_name_segments();
    let Some((last, before)) = segments.split_last() else {
        return false;
    };
    if !wildcard::matches(last, name) {
        return false;
    }

    // "storage/framework/cache" gibi çok parçalı isimlerde üst klasörler de uymalı.
    let mut dir = parent;
    for segment in before.iter().rev() {
        let dir_name = dir.file_name().unwrap_or_default().to_string_lossy();
        if !wildcard::matches(segment, &dir_name) {
            return false;
        }
        match dir.parent() {
            Some(up) => dir = up,
            None => return false,
        }
    }
    // Artık `dir` projenin kök klasörü.
    has_any_marker(dir, &rule.marker) && contains_all(&parent.join(name), &rule.contains)
}

/// `dir` içinde marker dosyalarından en az biri var mı? (Liste boşsa: evet.)
fn has_any_marker(dir: &Path, markers: &[String]) -> bool {
    if markers.is_empty() {
        return true;
    }
    markers.iter().any(|marker| {
        if wildcard::has_wildcard(marker) {
            // "*.csproj" → klasörü listeleyip eşleşen dosya ara.
            std::fs::read_dir(dir).is_ok_and(|entries| {
                entries.flatten().any(|e| {
                    e.file_type().is_ok_and(|t| t.is_file())
                        && wildcard::matches(marker, &e.file_name().to_string_lossy())
                })
            })
        } else {
            dir.join(marker).is_file()
        }
    })
}

/// `dir` içinde istenen dosyaların hepsi var mı?
fn contains_all(dir: &Path, names: &[String]) -> bool {
    names.iter().all(|name| dir.join(name).exists())
}

fn project_item(rule: Rule, path: PathBuf, scan_root: &Path) -> Item {
    // Projenin kökü: dir_name kaç parçaysa o kadar yukarı.
    let levels_up = rule.dir_name_segments().len();
    let project_dir = path.ancestors().nth(levels_up).unwrap_or(&path);
    let modified = newest_file_in(project_dir);

    let (entries, size) = if rule.contents_only {
        let entries = list_contents(&path, &rule);
        let size = entries.iter().map(|e| e.size).sum();
        (entries, size)
    } else {
        (Vec::new(), dir_size(&path))
    };

    Item {
        rule,
        path,
        root: scan_root.to_path_buf(),
        entries,
        size,
        modified,
    }
}

/// `dir` klasöründeki (alt klasörlere inmeden) en yeni dosyanın tarihi.
fn newest_file_in(dir: &Path) -> Option<SystemTime> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| e.metadata().ok()?.modified().ok())
        .max()
}

// ---------------------------------------------------------------------------
// Kısmi silme yardımcıları
// ---------------------------------------------------------------------------

/// `contents_only`: klasörün doğrudan içindekiler (keep ve min_age_days hariç).
fn list_contents(dir: &Path, rule: &Rule) -> Vec<Entry> {
    let Ok(children) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut entries = Vec::new();
    for child in children.flatten() {
        let name = child.file_name().to_string_lossy().to_string();
        if rule
            .keep
            .iter()
            .any(|pattern| wildcard::matches(pattern, &name))
        {
            continue;
        }
        // symlink_metadata: link'in kendisine bak, gösterdiği yere değil.
        let Ok(meta) = std::fs::symlink_metadata(child.path()) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue; // link'lere dokunma
        }
        let modified = meta.modified().ok();
        if is_too_new(modified, rule.min_age_days) {
            continue;
        }
        let size = if meta.is_dir() {
            dir_size(&child.path())
        } else {
            meta.len()
        };
        entries.push(Entry {
            path: child.path(),
            size,
            modified,
        });
    }
    entries
}

/// Son `min_age_days` gün içinde değişmiş mi? (Tarih bilinmiyorsa: evet, dokunma.)
fn is_too_new(modified: Option<SystemTime>, min_age_days: Option<u64>) -> bool {
    let Some(days) = min_age_days else {
        return false;
    };
    let Some(modified) = modified else {
        return true;
    };
    let age = SystemTime::now()
        .duration_since(modified)
        .unwrap_or(Duration::ZERO);
    age < Duration::from_secs(days * 24 * 60 * 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::parse_rules;
    use std::fs;

    const RULES: &str = r#"
[[rule]]
id = "node-modules"
name = "node_modules"
category = "Node.js"
kind = "project"
safety = "safe"
dir_name = "node_modules"
marker = ["package.json"]
description = "x"

[[rule]]
id = "dotnet-bin"
name = "bin"
category = ".NET"
kind = "project"
safety = "safe"
dir_name = "bin"
marker = ["*.csproj"]
description = "x"

[[rule]]
id = "venv"
name = ".venv"
category = "Python"
kind = "project"
safety = "caution"
dir_name = ".venv"
contains = ["pyvenv.cfg"]
description = "x"

[[rule]]
id = "laravel-logs"
name = "logs"
category = "PHP"
kind = "project"
safety = "caution"
dir_name = "storage/logs"
marker = ["artisan"]
contents_only = true
keep = [".gitignore"]
description = "x"
"#;

    fn rules() -> Vec<Rule> {
        parse_rules(RULES, "test").unwrap()
    }

    fn write(path: PathBuf, size: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![0u8; size]).unwrap();
    }

    /// Sahte Node projesi; node_modules yolunu döndürür.
    fn node_project(base: &Path, name: &str, size: usize) -> PathBuf {
        let project = base.join(name);
        write(project.join("package.json"), 2);
        write(project.join("node_modules/lodash/index.js"), size);
        project.join("node_modules")
    }

    #[test]
    fn finds_projects_sorted_by_size() {
        let dir = tempfile::tempdir().unwrap();
        let small = node_project(dir.path(), "small", 10);
        let big = node_project(dir.path(), "deep/nested/big", 1000);

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 2);
        assert_eq!(result.items[0].path, big);
        assert_eq!(result.items[0].size, 1000);
        assert_eq!(result.items[0].rule.id, "node-modules");
        assert_eq!(result.items[1].path, small);
        assert!(result.items[0].modified.is_some());
    }

    #[test]
    fn requires_marker() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path().join("random/node_modules/a.js"), 10);

        assert!(scan_projects(dir.path(), &rules()).items.is_empty());
    }

    #[test]
    fn does_not_count_nested_matches_twice() {
        let dir = tempfile::tempdir().unwrap();
        let outer = node_project(dir.path(), "app", 100);
        write(outer.join("lodash/package.json"), 2);
        write(outer.join("lodash/node_modules/x/a.js"), 50);

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].path, outer);
        assert_eq!(result.items[0].size, 152); // 100 + 2 + 50
    }

    #[test]
    fn skips_appdata_and_editor_extensions() {
        let dir = tempfile::tempdir().unwrap();
        node_project(dir.path(), "AppData/Local/Programs/SomeIDE", 10);
        node_project(dir.path(), ".vscode/extensions/some-ext", 10);
        // Normal bir projedeki "extensions" klasörü atlanmamalı.
        let real = node_project(dir.path(), "myapp/extensions/plugin", 10);

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].path, real);
    }

    #[test]
    fn wildcard_marker() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path().join("api/Api.csproj"), 1);
        write(dir.path().join("api/bin/Debug/api.dll"), 30);
        write(dir.path().join("scripts/bin/tool.sh"), 5); // csproj yok

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 1);
        assert_eq!(result.items[0].rule.id, "dotnet-bin");
    }

    #[test]
    fn contains_check() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path().join("a/.venv/pyvenv.cfg"), 10);
        write(dir.path().join("b/.venv/something.txt"), 10); // pyvenv.cfg yok

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 1);
        assert!(result.items[0].path.starts_with(dir.path().join("a")));
    }

    #[test]
    fn multi_segment_dir_name_with_contents_only_and_keep() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("shop");
        write(app.join("artisan"), 1);
        write(app.join("storage/logs/.gitignore"), 3);
        write(app.join("storage/logs/laravel.log"), 400);
        // artisan olmayan bir projede storage/logs eşleşmemeli
        write(dir.path().join("other/storage/logs/x.log"), 50);

        let result = scan_projects(dir.path(), &rules());

        assert_eq!(result.items.len(), 1);
        let item = &result.items[0];
        assert_eq!(item.path, app.join("storage/logs"));
        assert!(item.is_partial());
        assert_eq!(item.entries.len(), 1); // .gitignore korunur
        assert_eq!(item.size, 400);
    }

    #[test]
    fn too_new_check() {
        let now = Some(SystemTime::now());
        let old = Some(SystemTime::now() - Duration::from_secs(3 * 24 * 60 * 60));
        assert!(!is_too_new(now, None));
        assert!(is_too_new(now, Some(1)));
        assert!(!is_too_new(old, Some(1)));
        assert!(is_too_new(None, Some(1)));
    }
}
