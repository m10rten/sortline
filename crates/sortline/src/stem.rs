//! Porter stemmer (Porter, 1980), so "cancelling" and "cancelled" meet at "cancel".

/// Longer than any English word. The rules take time by the square of the length.
const MAX_LENGTH: usize = 64;

/// Stems a lower-case word. Words with non-ASCII letters are returned unchanged.
pub(crate) fn stem(word: &str) -> String {
    if !(3..=MAX_LENGTH).contains(&word.len()) || !word.bytes().all(|b| b.is_ascii_lowercase()) {
        return word.to_owned();
    }
    let mut w = Word(word.as_bytes().to_vec());
    w.plurals();
    w.past_tense();
    if w.ends("y") && w.has_vowel(w.0.len() - 1) {
        *w.0.last_mut().expect("non-empty") = b'i';
    }
    w.first_rule(STEP_2, 0);
    w.first_rule(STEP_3, 0);
    w.long_suffixes();
    w.final_letters();
    w.0.into_iter().map(char::from).collect()
}

const STEP_2: &[(&str, &str)] = &[
    ("ational", "ate"),
    ("tional", "tion"),
    ("enci", "ence"),
    ("anci", "ance"),
    ("izer", "ize"),
    ("abli", "able"),
    ("alli", "al"),
    ("entli", "ent"),
    ("eli", "e"),
    ("ousli", "ous"),
    ("ization", "ize"),
    ("ation", "ate"),
    ("ator", "ate"),
    ("alism", "al"),
    ("iveness", "ive"),
    ("fulness", "ful"),
    ("ousness", "ous"),
    ("aliti", "al"),
    ("iviti", "ive"),
    ("biliti", "ble"),
];

const STEP_3: &[(&str, &str)] = &[
    ("icate", "ic"),
    ("ative", ""),
    ("alize", "al"),
    ("iciti", "ic"),
    ("ical", "ic"),
    ("ful", ""),
    ("ness", ""),
];

const STEP_4: &[&str] = &[
    "ement", "ance", "ence", "able", "ible", "ment", "ant", "ent", "ion", "ism", "ate", "iti",
    "ous", "ive", "ize", "al", "er", "ic", "ou",
];

struct Word(Vec<u8>);

impl Word {
    fn ends(&self, suffix: &str) -> bool {
        self.0.ends_with(suffix.as_bytes())
    }

    fn is_consonant(&self, i: usize) -> bool {
        match self.0[i] {
            b'a' | b'e' | b'i' | b'o' | b'u' => false,
            b'y' => i == 0 || !self.is_consonant(i - 1),
            _ => true,
        }
    }

    fn has_vowel(&self, end: usize) -> bool {
        (0..end).any(|i| !self.is_consonant(i))
    }

    /// Number of vowel-consonant sequences before `end`: Porter's "measure".
    fn measure(&self, end: usize) -> usize {
        (1..end)
            .filter(|&i| self.is_consonant(i) && !self.is_consonant(i - 1))
            .count()
    }

    fn double_consonant(&self) -> bool {
        let n = self.0.len();
        n >= 2 && self.0[n - 1] == self.0[n - 2] && self.is_consonant(n - 1)
    }

    /// Consonant-vowel-consonant before `end`, last one not w, x or y: "hop", not "snow".
    fn short_syllable(&self, end: usize) -> bool {
        end >= 3
            && self.is_consonant(end - 1)
            && !self.is_consonant(end - 2)
            && self.is_consonant(end - 3)
            && !matches!(self.0[end - 1], b'w' | b'x' | b'y')
    }

    fn replace(&mut self, suffix_len: usize, with: &str) {
        self.0.truncate(self.0.len() - suffix_len);
        self.0.extend_from_slice(with.as_bytes());
    }

    fn first_rule(&mut self, rules: &[(&str, &str)], min_measure: usize) {
        if let Some((suffix, with)) = rules.iter().find(|(suffix, _)| self.ends(suffix)) {
            if self.measure(self.0.len() - suffix.len()) > min_measure {
                self.replace(suffix.len(), with);
            }
        }
    }

    fn plurals(&mut self) {
        if self.ends("sses") || self.ends("ies") {
            self.replace(2, "");
        } else if self.ends("s") && !self.ends("ss") {
            self.replace(1, "");
        }
    }

    fn past_tense(&mut self) {
        let n = self.0.len();
        if self.ends("eed") {
            if self.measure(n - 3) > 0 {
                self.replace(1, "");
            }
            return;
        }
        if self.ends("ed") && self.has_vowel(n - 2) {
            self.replace(2, "");
        } else if self.ends("ing") && self.has_vowel(n - 3) {
            self.replace(3, "");
        } else {
            return;
        }
        let n = self.0.len();
        if self.ends("at") || self.ends("bl") || self.ends("iz") {
            self.replace(0, "e");
        } else if self.double_consonant() && !matches!(self.0[n - 1], b'l' | b's' | b'z') {
            self.replace(1, "");
        } else if self.measure(n) == 1 && self.short_syllable(n) {
            self.replace(0, "e");
        }
    }

    fn long_suffixes(&mut self) {
        let Some(suffix) = STEP_4.iter().find(|suffix| self.ends(suffix)) else {
            return;
        };
        let end = self.0.len() - suffix.len();
        let allowed = *suffix != "ion" || (end > 0 && matches!(self.0[end - 1], b's' | b't'));
        if allowed && self.measure(end) > 1 {
            self.replace(suffix.len(), "");
        }
    }

    fn final_letters(&mut self) {
        if self.ends("e") {
            let end = self.0.len() - 1;
            let m = self.measure(end);
            if m > 1 || (m == 1 && !self.short_syllable(end)) {
                self.replace(1, "");
            }
        }
        // Porter only shortens "ll" in long words. Doing it always joins "cancelled" and "cancel".
        if self.ends("ll") && self.measure(self.0.len()) > 1 {
            self.replace(1, "");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::stem;

    #[test]
    fn joins_word_forms() {
        let testcases: &[&[&str]] = &[
            &["cancel", "cancels", "cancelled", "cancelling", "canceling"],
            &["order", "orders", "ordered", "ordering"],
            &["refund", "refunds", "refunded"],
            &["delivery", "deliveries"],
            &["activate", "activated", "activating", "activation"],
            &["hop", "hopping", "hopped"],
        ];
        for forms in testcases {
            for form in *forms {
                assert_eq!(stem(form), stem(forms[0]), "{form}");
            }
        }
    }

    #[test]
    fn keeps_different_words_apart() {
        let testcases = [("hope", "hop"), ("sing", "sin"), ("order", "ordinary")];
        for (a, b) in testcases {
            assert_ne!(stem(a), stem(b), "{a} / {b}");
        }
        assert_eq!(stem("café"), "café");
    }
}
