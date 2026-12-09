//! Basit `*` deseni eşleştirme: `*.csproj`, `*.jsonl`, `IntelliJIdea*` gibi.
//!
//! Sadece `*` desteklenir ("herhangi sayıda karakter"). `?`, `[abc]` gibi
//! şeylere kural dosyalarında ihtiyaç yok; basit tutmak hata riskini azaltır.

/// `name` dosya/klasör adı `pattern` desenine uyuyor mu?
///
/// Windows'ta dosya adları büyük/küçük harf duyarsız olduğu için orada
/// karşılaştırma da duyarsızdır.
pub fn matches(pattern: &str, name: &str) -> bool {
    if cfg!(windows) {
        matches_exact(&pattern.to_lowercase(), &name.to_lowercase())
    } else {
        matches_exact(pattern, name)
    }
}

/// Desen içinde `*` var mı? (Yoksa düz bir isimdir, klasörü listelemeye gerek yok.)
pub fn has_wildcard(pattern: &str) -> bool {
    pattern.contains('*')
}

fn matches_exact(pattern: &str, name: &str) -> bool {
    // Deseni `*` işaretlerinden parçalara ayır: "a*b*c" → ["a", "b", "c"].
    let parts: Vec<&str> = pattern.split('*').collect();

    // Hiç `*` yoksa birebir eşit olmalı.
    if parts.len() == 1 {
        return pattern == name;
    }

    let first = parts[0];
    let last = parts[parts.len() - 1];

    // İlk parça başta, son parça sonda olmalı.
    if !name.starts_with(first) || !name.ends_with(last) {
        return false;
    }
    // Baştaki ve sondaki parçalar üst üste binmemeli ("a*a" deseni "a" ile eşleşmez).
    if first.len() + last.len() > name.len() {
        return false;
    }

    // Aradaki parçalar sırayla, ortadaki bölgede bulunmalı.
    let mut rest = &name[first.len()..name.len() - last.len()];
    for part in &parts[1..parts.len() - 1] {
        match rest.find(part) {
            Some(pos) => rest = &rest[pos + part.len()..],
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_names() {
        assert!(matches("package.json", "package.json"));
        assert!(!matches("package.json", "package.json.bak"));
    }

    #[test]
    fn star_patterns() {
        assert!(matches("*.csproj", "App.csproj"));
        assert!(!matches("*.csproj", "App.csproj.user"));
        assert!(matches("*.jsonl", "abc.jsonl"));
        assert!(matches("IntelliJIdea*", "IntelliJIdea2024.3"));
        assert!(matches("*", "anything"));
        assert!(matches("a*b*c", "a-x-b-y-c"));
        assert!(!matches("a*b*c", "a-x-c-y-b"));
        assert!(!matches("a*a", "a"));
    }

    #[test]
    fn has_wildcard_detects_star() {
        assert!(has_wildcard("*.toml"));
        assert!(!has_wildcard("Cargo.toml"));
    }

    #[cfg(windows)]
    #[test]
    fn case_insensitive_on_windows() {
        assert!(matches("*.csproj", "APP.CSPROJ"));
    }
}
