//! Finds the known word behind a small typo.

use std::collections::HashMap;

/// Shorter words have too many neighbours one letter away.
const MIN_LENGTH: usize = 4;

/// Known words, indexed by every spelling with one letter removed.
/// Two words at most one edit or swap apart share such a spelling.
#[derive(Debug, Default)]
pub(crate) struct Typos {
    deletions: HashMap<String, Vec<u32>>,
    words: HashMap<u32, String>,
    /// Letters in the longest known word.
    longest: usize,
}

impl Typos {
    pub fn insert(&mut self, word: &str, id: u32) {
        let is_word = word.chars().all(char::is_alphanumeric);
        let length = word.chars().count();
        if is_word && length >= MIN_LENGTH {
            self.longest = self.longest.max(length);
            self.words.insert(id, word.to_owned());
            for key in deletions(word) {
                let ids = self.deletions.entry(key).or_default();
                if ids.last() != Some(&id) {
                    ids.push(id);
                }
            }
        }
    }

    /// The known word one edit away. Nothing when several qualify, since guessing misroutes.
    pub fn find(&self, word: &str) -> Option<u32> {
        // The upper limit also keeps a huge word from costing time by the square of its length.
        if !(MIN_LENGTH..=self.longest + 1).contains(&word.chars().count()) {
            return None;
        }
        let mut found = None;
        for key in deletions(word) {
            for &id in self.deletions.get(&key).into_iter().flatten() {
                if found != Some(id) && one_edit_apart(word, &self.words[&id]) {
                    if found.is_some() {
                        return None;
                    }
                    found = Some(id);
                }
            }
        }
        found
    }
}

/// The word itself and every version with one letter removed.
fn deletions(word: &str) -> impl Iterator<Item = String> {
    let removed = word.char_indices().map(|(i, c)| {
        let mut key = String::with_capacity(word.len());
        key.push_str(&word[..i]);
        key.push_str(&word[i + c.len_utf8()..]);
        key
    });
    std::iter::once(word.to_owned()).chain(removed)
}

/// One insertion, deletion, substitution or swap of neighbours, not in the first letter.
fn one_edit_apart(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if start == 0 {
        return false;
    }
    let (a, b) = (&a[start..], &b[start..]);
    match (a, b) {
        ([a0, a1, a_rest @ ..], [b0, b1, b_rest @ ..])
            if a0 == b1 && a1 == b0 && a_rest == b_rest =>
        {
            true
        }
        _ => {
            (!a.is_empty() && a[1..] == *b)
                || (!b.is_empty() && *a == b[1..])
                || (!a.is_empty() && !b.is_empty() && a[1..] == b[1..])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_only_unambiguous_neighbours() {
        let words = ["cancel", "order", "track", "trace", "deliveri"];
        let mut typos = Typos::default();
        for (id, word) in (0..).zip(words) {
            typos.insert(word, id);
        }
        let testcases = [
            ("cancle", Some("cancel")),
            ("ordr", Some("order")),
            ("oder", Some("order")),
            ("orders", Some("order")),
            ("delivri", Some("deliveri")),
            ("trac", None),
            ("border", None),
            ("ord", None),
            ("banana", None),
        ];
        for (word, expected) in testcases {
            let found = typos.find(word).map(|id| words[id as usize]);
            assert_eq!(found, expected, "{word}");
        }
    }
}
