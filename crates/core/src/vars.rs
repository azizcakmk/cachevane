//! Kural dosyalarındaki yol değişkenlerini (`{home}`, `{appdata}` …) gerçek yollara çevirir.
//!
//! Yollar kurallarda her zaman `/` ile yazılır ve `PathBuf` ile parça parça
//! birleştirilir; böylece Windows'ta `\`, diğerlerinde `/` kullanılır.

use crate::wildcard;
use anyhow::{Result, bail};
use std::path::PathBuf;

/// Kural dosyalarında kullanılabilecek değişkenler.
pub const KNOWN_VARS: [&str; 5] = ["home", "appdata", "localappdata", "temp", "cache"];

/// Değişkenlerin bu makinedeki karşılıkları.
#[derive(Debug, Clone, Default)]
pub struct Vars {
    pub home: Option<PathBuf>,
    /// Windows: `%APPDATA%` (Roaming). macOS: `~/Library/Application Support`. Linux: `~/.config`.
    pub appdata: Option<PathBuf>,
    /// Windows: `%LOCALAPPDATA%`. macOS: `~/Library/Application Support`. Linux: `~/.local/share`.
    pub localappdata: Option<PathBuf>,
    pub temp: Option<PathBuf>,
    /// Windows: `%LOCALAPPDATA%`. macOS: `~/Library/Caches`. Linux: `~/.cache`.
    pub cache: Option<PathBuf>,
}

impl Vars {
    /// Değerleri işletim sisteminden okur.
    pub fn from_system() -> Self {
        Vars {
            home: dirs::home_dir(),
            appdata: dirs::config_dir(),
            localappdata: dirs::data_local_dir(),
            temp: Some(std::env::temp_dir()),
            cache: dirs::cache_dir(),
        }
    }

    fn get(&self, name: &str) -> Option<&PathBuf> {
        match name {
            "home" => self.home.as_ref(),
            "appdata" => self.appdata.as_ref(),
            "localappdata" => self.localappdata.as_ref(),
            "temp" => self.temp.as_ref(),
            "cache" => self.cache.as_ref(),
            _ => None,
        }
    }

    /// Bir yol şablonunu gerçek yollara çevirir.
    ///
    /// `*` içeren parçalar diskteki klasörlerle eşleştirilir, bu yüzden sonuç
    /// birden fazla yol olabilir: `{localappdata}/JetBrains/*/caches` →
    /// `.../JetBrains/IntelliJIdea2024.3/caches`, `.../JetBrains/Rider2024.2/caches`.
    /// Var olmayan yollar da dönebilir; varlık kontrolü çağıranın işi.
    pub fn resolve(&self, template: &str) -> Vec<PathBuf> {
        let mut segments = template.split('/').filter(|s| !s.is_empty());

        // İlk parça her zaman bir değişken: "{home}".
        let Some(first) = segments.next() else {
            return Vec::new();
        };
        let Some(var_name) = var_name(first) else {
            return Vec::new();
        };
        let Some(base) = self.get(var_name) else {
            return Vec::new();
        };

        let mut current: Vec<PathBuf> = vec![base.clone()];
        for segment in segments {
            if wildcard::has_wildcard(segment) {
                current = current
                    .iter()
                    .flat_map(|dir| matching_subdirs(dir, segment))
                    .collect();
            } else {
                for path in &mut current {
                    path.push(segment);
                }
            }
        }
        current
    }
}

/// "{home}" → Some("home"). Değişken değilse None.
fn var_name(segment: &str) -> Option<&str> {
    segment.strip_prefix('{')?.strip_suffix('}')
}

/// `dir` içindeki, `pattern` desenine uyan alt klasörler (symlink'ler hariç).
fn matching_subdirs(dir: &PathBuf, pattern: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut result: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| wildcard::matches(pattern, &e.file_name().to_string_lossy()))
        .map(|e| e.path())
        .collect();
    result.sort();
    result
}

/// Şablonun geçerli olup olmadığını kontrol eder (kural dosyası yüklenirken).
///
/// Kurallar:
/// - İlk parça bilinen bir değişken olmalı (`{home}` …). Sabit yollar (`C:/...`) yasak;
///   kurallar her makinede çalışmalı.
/// - Başka hiçbir parçada `{`, `}`, `..` olamaz (kök dışına çıkma engeli).
pub fn check_template(template: &str) -> Result<()> {
    let mut segments = template.split('/');
    let first = segments.next().unwrap_or_default();

    match var_name(first) {
        Some(name) if KNOWN_VARS.contains(&name) => {}
        Some(name) => bail!("bilinmeyen değişken {{{name}}} (geçerli: {KNOWN_VARS:?})"),
        None => bail!("yol bir değişkenle başlamalı, ör. {{home}}/...: \"{template}\""),
    }

    for segment in segments {
        if segment.contains('{') || segment.contains('}') {
            bail!("değişken sadece yolun başında olabilir: \"{template}\"");
        }
        if segment == ".." {
            bail!("yolda \"..\" kullanılamaz: \"{template}\"");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn vars_with_home(home: PathBuf) -> Vars {
        Vars {
            home: Some(home),
            ..Default::default()
        }
    }

    #[test]
    fn resolves_plain_path() {
        let vars = vars_with_home(PathBuf::from("/h"));
        let expected: PathBuf = ["/h", ".npm", "_cacache"].iter().collect();
        assert_eq!(vars.resolve("{home}/.npm/_cacache"), vec![expected]);
    }

    #[test]
    fn missing_variable_gives_nothing() {
        let vars = vars_with_home(PathBuf::from("/h"));
        assert!(vars.resolve("{appdata}/Claude/Cache").is_empty());
    }

    #[test]
    fn resolves_wildcard_segments() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("JetBrains/IntelliJIdea2024.3/caches")).unwrap();
        fs::create_dir_all(dir.path().join("JetBrains/Rider2024.2/caches")).unwrap();
        fs::write(dir.path().join("JetBrains/notes.txt"), "").unwrap(); // dosya, eşleşmemeli

        let vars = vars_with_home(dir.path().to_path_buf());
        let found = vars.resolve("{home}/JetBrains/*/caches");

        assert_eq!(found.len(), 2);
        assert!(found[0].ends_with("IntelliJIdea2024.3/caches"));
        assert!(found[1].ends_with("Rider2024.2/caches"));
    }

    #[test]
    fn validates_templates() {
        assert!(check_template("{home}/.npm").is_ok());
        assert!(check_template("{localappdata}/JetBrains/*/caches").is_ok());
        assert!(check_template("{nope}/x").is_err());
        assert!(check_template("C:/Windows").is_err());
        assert!(check_template("{home}/../etc").is_err());
        assert!(check_template("{home}/{temp}").is_err());
    }
}
