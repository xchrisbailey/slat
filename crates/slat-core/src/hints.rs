use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// Home-row hint alphabet used for prefix-free hint labels.
pub const HINT_ALPHABET: &str = "sadfjklewcmpgh";

/// Target DOM geometry reported by the isolated-world script in `slat-engine`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HintTarget {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub tag: String,
}

/// Pair of a target element and its assigned prefix-free hint label.
#[derive(Debug, Clone, PartialEq)]
pub struct HintEntry {
    pub target: HintTarget,
    pub label: String,
}

/// Outcome of feeding a character into `HintSession`.
#[derive(Debug, Clone, PartialEq)]
pub enum HintStep {
    Pending,
    Matched(HintTarget),
    NoMatch,
}

/// Generates `count` unique, strictly prefix-free labels using [`HINT_ALPHABET`].
///
/// Uses a Kraft-optimal breadth-first trie expansion so no label is ever a prefix of
/// another label, enabling instant activation on exact match.
pub fn generate_hint_labels(count: usize) -> Vec<String> {
    if count == 0 {
        return Vec::new();
    }
    let alphabet: Vec<char> = HINT_ALPHABET.chars().collect();
    let mut leaves: VecDeque<String> = alphabet.iter().map(|c| c.to_string()).collect();

    while leaves.len() < count {
        let Some(prefix) = leaves.pop_front() else {
            break;
        };
        for &ch in &alphabet {
            let mut next = String::with_capacity(prefix.len() + 1);
            next.push_str(&prefix);
            next.push(ch);
            leaves.push_back(next);
        }
    }

    leaves.into_iter().take(count).collect()
}

/// Incremental Hint mode matching session.
#[derive(Debug, Clone)]
pub struct HintSession {
    pub new_slat: bool,
    pub entries: Vec<HintEntry>,
    pub typed: String,
}

impl HintSession {
    pub fn new(targets: Vec<HintTarget>, new_slat: bool) -> Self {
        let labels = generate_hint_labels(targets.len());
        let entries = targets
            .into_iter()
            .zip(labels)
            .map(|(target, label)| HintEntry { target, label })
            .collect();
        Self {
            new_slat,
            entries,
            typed: String::new(),
        }
    }

    /// Appends a character to the typed prefix and checks for an exact match.
    pub fn push_char(&mut self, ch: char) -> HintStep {
        let lower = ch.to_ascii_lowercase();
        if !HINT_ALPHABET.contains(lower) {
            return HintStep::Pending;
        }
        self.typed.push(lower);
        let matches: Vec<&HintEntry> = self
            .entries
            .iter()
            .filter(|e| e.label.starts_with(&self.typed))
            .collect();

        if matches.is_empty() {
            self.typed.pop();
            return HintStep::NoMatch;
        }
        if matches.len() == 1 && matches[0].label == self.typed {
            return HintStep::Matched(matches[0].target.clone());
        }
        HintStep::Pending
    }

    /// Deletes the last typed character, returning `true` if a character was removed.
    pub fn backspace(&mut self) -> bool {
        self.typed.pop().is_some()
    }

    /// Returns all currently matching `(entry, matched_prefix_len)` pairs.
    pub fn visible_entries(&self) -> Vec<(&HintEntry, usize)> {
        let prefix_len = self.typed.len();
        self.entries
            .iter()
            .filter(|e| e.label.starts_with(&self.typed))
            .map(|e| (e, prefix_len))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;
    use tear_pbt::r#gen as pbt_gen;
    use tear_pbt::prelude::*;

    #[test]
    fn hint_labels_are_unique_and_prefix_free_pbt() {
        property(pbt_gen::usize_range(1..=500), |_cx, count| {
            let labels = generate_hint_labels(count);
            prop_assert_eq!(labels.len(), count);
            let unique: HashSet<&str> = labels.iter().map(String::as_str).collect();
            prop_assert_eq!(unique.len(), count);

            for (i, a) in labels.iter().enumerate() {
                prop_assert!(a.chars().all(|c| HINT_ALPHABET.contains(c)));
                for (j, b) in labels.iter().enumerate() {
                    if i != j {
                        prop_assert!(!b.starts_with(a), "{a} is a prefix of {b}");
                    }
                }
            }
        })
        .check();
    }

    #[test]
    fn hint_session_filters_backspaces_and_matches() {
        let targets: Vec<HintTarget> = (1..=20)
            .map(|id| HintTarget {
                id,
                x: id as f32 * 10.0,
                y: 20.0,
                width: 40.0,
                height: 16.0,
                tag: "a".to_string(),
            })
            .collect();
        let mut session = HintSession::new(targets, true);
        assert_eq!(session.visible_entries().len(), 20);

        let target_label = session.entries[15].label.clone();
        let expected_id = session.entries[15].target.id;

        let mut chars = target_label.chars();
        let first = chars.next().unwrap();
        assert_eq!(session.push_char(first), HintStep::Pending);
        assert!(!session.visible_entries().is_empty());
        assert!(session.backspace());
        assert_eq!(session.visible_entries().len(), 20);

        let mut result = HintStep::Pending;
        for c in target_label.chars() {
            result = session.push_char(c);
        }
        match result {
            HintStep::Matched(target) => assert_eq!(target.id, expected_id),
            other => panic!("expected Matched, got {other:?}"),
        }
    }
}
