use crate::model::SlatId;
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
    let alphabet = HINT_ALPHABET.as_bytes();
    if count <= alphabet.len() {
        let mut out = Vec::with_capacity(count);
        for &b in &alphabet[..count] {
            let mut s = String::with_capacity(1);
            s.push(b as char);
            out.push(s);
        }
        return out;
    }

    let mut leaves: VecDeque<String> = VecDeque::with_capacity(count + alphabet.len());
    for &b in alphabet {
        let mut s = String::with_capacity(1);
        s.push(b as char);
        leaves.push_back(s);
    }

    while leaves.len() < count {
        let Some(prefix) = leaves.pop_front() else {
            break;
        };
        let next_cap = prefix.len() + 1;
        for &b in alphabet {
            let mut next = String::with_capacity(next_cap);
            next.push_str(&prefix);
            next.push(b as char);
            leaves.push_back(next);
        }
    }

    let mut out = Vec::with_capacity(count);
    out.extend(leaves.into_iter().take(count));
    out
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
        let typed = self.typed.as_str();
        let mut first_match: Option<&HintEntry> = None;
        let mut match_count = 0usize;
        for entry in &self.entries {
            if entry.label.starts_with(typed) {
                match_count += 1;
                if match_count == 1 {
                    first_match = Some(entry);
                } else {
                    break;
                }
            }
        }

        if match_count == 0 {
            self.typed.pop();
            return HintStep::NoMatch;
        }
        if match_count == 1
            && let Some(entry) = first_match
            && entry.label == self.typed
        {
            return HintStep::Matched(entry.target.clone());
        }
        HintStep::Pending
    }

    /// Deletes the last typed character, returning `true` if a character was removed.
    pub fn backspace(&mut self) -> bool {
        self.typed.pop().is_some()
    }

    /// Iterates over all currently matching `(entry, matched_prefix_len)` pairs without allocating.
    pub fn iter_visible(&self) -> impl Iterator<Item = (&HintEntry, usize)> {
        let prefix = self.typed.as_str();
        let prefix_len = prefix.len();
        self.entries
            .iter()
            .filter(move |e| e.label.starts_with(prefix))
            .map(move |e| (e, prefix_len))
    }

    /// Returns all currently matching `(entry, matched_prefix_len)` pairs.
    pub fn visible_entries(&self) -> Vec<(&HintEntry, usize)> {
        self.iter_visible().collect()
    }
}

/// Pair of a Slat ID and its assigned prefix-free hint label for Space Overview.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverviewHintEntry {
    pub slat_id: SlatId,
    pub label: String,
}

/// Outcome of feeding a character into [`OverviewHintSession`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverviewHintStep {
    Pending,
    Matched(SlatId),
    NoMatch,
}

/// Incremental Slat-keyed Hint matching session used inside Space Overview.
#[derive(Debug, Clone, Default)]
pub struct OverviewHintSession {
    pub entries: Vec<OverviewHintEntry>,
    pub typed: String,
}

impl OverviewHintSession {
    pub fn new(slat_ids: &[SlatId]) -> Self {
        let labels = generate_hint_labels(slat_ids.len());
        let entries = slat_ids
            .iter()
            .copied()
            .zip(labels)
            .map(|(slat_id, label)| OverviewHintEntry { slat_id, label })
            .collect();
        Self {
            entries,
            typed: String::new(),
        }
    }

    /// Appends a character from [`HINT_ALPHABET`] and checks for an exact match.
    ///
    /// Characters outside [`HINT_ALPHABET`] are ignored without mutating `typed`.
    pub fn push_char(&mut self, ch: char) -> OverviewHintStep {
        let lower = ch.to_ascii_lowercase();
        if !HINT_ALPHABET.contains(lower) {
            return OverviewHintStep::Pending;
        }
        self.typed.push(lower);
        let typed = self.typed.as_str();
        let mut first_match: Option<&OverviewHintEntry> = None;
        let mut match_count = 0usize;
        for entry in &self.entries {
            if entry.label.starts_with(typed) {
                match_count += 1;
                if match_count == 1 {
                    first_match = Some(entry);
                } else {
                    break;
                }
            }
        }

        if match_count == 0 {
            self.typed.pop();
            return OverviewHintStep::NoMatch;
        }
        if match_count == 1
            && let Some(entry) = first_match
            && entry.label == self.typed
        {
            return OverviewHintStep::Matched(entry.slat_id);
        }
        OverviewHintStep::Pending
    }

    /// Deletes the last typed character, returning `true` if a character was removed.
    pub fn backspace(&mut self) -> bool {
        self.typed.pop().is_some()
    }

    /// Clears the active typed prefix.
    pub fn clear_typed(&mut self) {
        self.typed.clear();
    }

    /// Returns `(entry, matches_current_prefix, matched_prefix_len)` for `slat_id`.
    pub fn entry_for(&self, slat_id: SlatId) -> Option<(&OverviewHintEntry, bool, usize)> {
        let entry = self.entries.iter().find(|e| e.slat_id == slat_id)?;
        let matches = entry.label.starts_with(&self.typed);
        let matched_len = if matches { self.typed.len() } else { 0 };
        Some((entry, matches, matched_len))
    }

    /// O(1) indexed lookup when `entries` aligns with `space.slats`, falling back to `entry_for`.
    pub fn entry_at(
        &self,
        index: usize,
        slat_id: SlatId,
    ) -> Option<(&OverviewHintEntry, bool, usize)> {
        let entry = self
            .entries
            .get(index)
            .filter(|e| e.slat_id == slat_id)
            .or_else(|| self.entries.iter().find(|e| e.slat_id == slat_id))?;
        let matches = entry.label.starts_with(&self.typed);
        let matched_len = if matches { self.typed.len() } else { 0 };
        Some((entry, matches, matched_len))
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

    #[test]
    fn overview_hint_session_covers_single_and_multi_char_labels() {
        // 0 Slats
        let mut empty = OverviewHintSession::new(&[]);
        assert!(empty.entries.is_empty());
        assert_eq!(empty.push_char('s'), OverviewHintStep::NoMatch);
        assert!(empty.typed.is_empty());

        // 1 Slat
        let mut single = OverviewHintSession::new(&[SlatId(42)]);
        assert_eq!(single.entries.len(), 1);
        let lbl = single.entries[0].label.clone();
        assert_eq!(
            single.push_char(lbl.chars().next().unwrap()),
            OverviewHintStep::Matched(SlatId(42))
        );

        // 14 Slats (all 1-char labels, exact match on first keystroke)
        let ids_14: Vec<SlatId> = (1..=14).map(SlatId).collect();
        let mut s14 = OverviewHintSession::new(&ids_14);
        assert!(s14.entries.iter().all(|e| e.label.len() == 1));
        assert_eq!(s14.push_char('x'), OverviewHintStep::Pending);
        assert!(s14.typed.is_empty());
        let first_ch = s14.entries[5].label.chars().next().unwrap();
        assert_eq!(
            s14.push_char(first_ch.to_ascii_uppercase()),
            OverviewHintStep::Matched(SlatId(6))
        );

        // 20 Slats (multi-char prefix, backspace, clear, no-match safety)
        let ids_20: Vec<SlatId> = (1..=20).map(SlatId).collect();
        let mut s20 = OverviewHintSession::new(&ids_20);
        let target_id = SlatId(18);
        let target_label = s20
            .entries
            .iter()
            .find(|e| e.slat_id == target_id)
            .unwrap()
            .label
            .clone();
        assert!(target_label.len() >= 2);
        let mut chars = target_label.chars();
        let p0 = chars.next().unwrap();
        assert_eq!(s20.push_char(p0), OverviewHintStep::Pending);
        let (_, matched, matched_len) = s20.entry_for(target_id).unwrap();
        assert!(matched);
        assert_eq!(matched_len, 1);

        // Non-matching alphabet char leaves typed prefix intact.
        let mut bad_char = None;
        for c in HINT_ALPHABET.chars() {
            let candidate = format!("{p0}{c}");
            if !s20.entries.iter().any(|e| e.label.starts_with(&candidate)) {
                bad_char = Some(c);
                break;
            }
        }
        if let Some(bc) = bad_char {
            assert_eq!(s20.push_char(bc), OverviewHintStep::NoMatch);
            assert_eq!(s20.typed, p0.to_string());
        }

        // Backspace & clear
        assert!(s20.backspace());
        assert!(s20.typed.is_empty());
        assert!(!s20.backspace());

        assert_eq!(s20.push_char(p0), OverviewHintStep::Pending);
        s20.clear_typed();
        assert!(s20.typed.is_empty());

        let mut step = OverviewHintStep::Pending;
        for c in target_label.chars() {
            step = s20.push_char(c);
        }
        assert_eq!(step, OverviewHintStep::Matched(target_id));
    }
}
