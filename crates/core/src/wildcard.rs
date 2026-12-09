//! Simple `*` pattern matching: `*.csproj`, `*.jsonl`, `IntelliJIdea*`.
//!
//! Only `*` ("any number of characters") is supported. Rule files do not
//! need `?` or `[abc]`, and keeping it small keeps it easy to trust.

/// Does the file/folder `name` match `pattern`?
///
/// File names are case-insensitive on Windows, so matching is too.
pub fn matches(pattern: &str, name: &str) -> bool {
    if cfg!(windows) {
        matches_exact(&pattern.to_lowercase(), &name.to_lowercase())
    } else {
        matches_exact(pattern, name)
    }
}

/// Does the pattern contain `*`? (If not it is a plain name and there is
/// no need to list a folder to find it.)
pub fn has_wildcard(pattern: &str) -> bool {
    pattern.contains('*')
}

fn matches_exact(pattern: &str, name: &str) -> bool {
    // Split the pattern at each `*`: "a*b*c" → ["a", "b", "c"].
    let parts: Vec<&str> = pattern.split('*').collect();

    // No `*` at all: must be equal.
    if parts.len() == 1 {
        return pattern == name;
    }

    let first = parts[0];
    let last = parts[parts.len() - 1];

    // The first part must be at the start, the last part at the end.
    if !name.starts_with(first) || !name.ends_with(last) {
        return false;
    }
    // ...without overlapping ("a*a" must not match "a").
    if first.len() + last.len() > name.len() {
        return false;
    }

    // The middle parts must appear in order, in the region between them.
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
