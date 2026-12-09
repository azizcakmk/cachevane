//! Filters for scan results: age, size, safety level and rule ids.

use crate::rules::{Kind, Safety};
use crate::scan::Item;
use std::time::{Duration, SystemTime};

/// What to keep. `Filter::default()` keeps everything.
#[derive(Debug, Clone)]
pub struct Filter {
    /// Only projects not touched for at least this many days. For partial items
    /// (e.g. session files) only entries older than this are kept. Global caches
    /// have no age and are not affected.
    pub older_than_days: Option<u64>,
    /// Only items at least this big (bytes).
    pub min_size: Option<u64>,
    /// Highest safety level to include (Safe < Caution < Danger).
    pub max_safety: Safety,
    /// Only these rule ids (empty = all rules).
    pub rule_ids: Vec<String>,
}

impl Default for Filter {
    fn default() -> Self {
        Filter {
            older_than_days: None,
            min_size: None,
            max_safety: Safety::Danger,
            rule_ids: Vec::new(),
        }
    }
}

/// Applies `filter` and returns the items that pass.
pub fn apply(items: Vec<Item>, filter: &Filter) -> Vec<Item> {
    let mut kept = Vec::new();
    for mut item in items {
        if item.rule.safety > filter.max_safety {
            continue;
        }
        if !filter.rule_ids.is_empty() && !filter.rule_ids.contains(&item.rule.id) {
            continue;
        }
        if let Some(days) = filter.older_than_days {
            let min_age = Duration::from_secs(days * 24 * 60 * 60);
            if item.is_partial() {
                item.entries.retain(|e| is_older(e.modified, min_age));
                item.size = item.entries.iter().map(|e| e.size).sum();
                item.modified = item.entries.iter().filter_map(|e| e.modified).max();
                if item.entries.is_empty() {
                    continue;
                }
            } else if item.rule.kind == Kind::Project && !is_older(item.modified, min_age) {
                continue;
            }
        }
        if filter.min_size.is_some_and(|min| item.size < min) {
            continue;
        }
        kept.push(item);
    }
    kept
}

/// Is `modified` at least `min_age` ago? (Unknown date: no, to be safe.)
fn is_older(modified: Option<SystemTime>, min_age: Duration) -> bool {
    let Some(modified) = modified else {
        return false;
    };
    SystemTime::now()
        .duration_since(modified)
        .is_ok_and(|age| age >= min_age)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::parse_rules;
    use crate::scan::Entry;
    use std::path::PathBuf;

    const RULES: &str = r#"
[[rule]]
id = "proj"
name = "proj"
category = "Test"
kind = "project"
safety = "safe"
dir_name = "node_modules"
description = "x"

[[rule]]
id = "cache"
name = "cache"
category = "Test"
kind = "global"
safety = "caution"
paths.windows = ["{home}/c"]
paths.unix = ["{home}/c"]
description = "x"

[[rule]]
id = "sessions"
name = "sessions"
category = "Test"
kind = "global"
safety = "danger"
paths.windows = ["{home}/s"]
paths.unix = ["{home}/s"]
files = ["*.jsonl"]
description = "x"
"#;

    fn days_ago(days: u64) -> Option<SystemTime> {
        Some(SystemTime::now() - Duration::from_secs(days * 24 * 60 * 60))
    }

    fn items() -> Vec<Item> {
        let rules = parse_rules(RULES, "test").unwrap();
        let item = |index: usize, size: u64, modified, entries| Item {
            rule: rules[index].clone(),
            path: PathBuf::from(format!("/x/{index}")),
            root: PathBuf::from("/x"),
            entries,
            size,
            modified,
        };
        let entry = |size: u64, days: u64| Entry {
            path: PathBuf::from(format!("/x/2/{days}.jsonl")),
            size,
            modified: days_ago(days),
        };
        vec![
            item(0, 100, days_ago(200), vec![]), // old project
            item(0, 50, days_ago(5), vec![]),    // recent project
            item(1, 1000, None, vec![]),         // global cache, no age
            item(2, 30, days_ago(1), vec![entry(10, 1), entry(20, 120)]),
        ]
    }

    #[test]
    fn default_keeps_everything() {
        assert_eq!(apply(items(), &Filter::default()).len(), 4);
    }

    #[test]
    fn safety_limit() {
        let filter = Filter {
            max_safety: Safety::Safe,
            ..Default::default()
        };
        let kept = apply(items(), &filter);
        assert_eq!(kept.len(), 2);
        assert!(kept.iter().all(|i| i.rule.safety == Safety::Safe));
    }

    #[test]
    fn older_than() {
        let filter = Filter {
            older_than_days: Some(90),
            ..Default::default()
        };
        let kept = apply(items(), &filter);
        // old project + global cache + sessions with only the old entry
        assert_eq!(kept.len(), 3);
        let sessions = kept.iter().find(|i| i.rule.id == "sessions").unwrap();
        assert_eq!(sessions.entries.len(), 1);
        assert_eq!(sessions.size, 20);
    }

    #[test]
    fn min_size_and_rule_ids() {
        let filter = Filter {
            min_size: Some(60),
            rule_ids: vec!["proj".into()],
            ..Default::default()
        };
        let kept = apply(items(), &filter);
        assert_eq!(kept.len(), 1);
        assert_eq!(kept[0].size, 100);
    }
}
