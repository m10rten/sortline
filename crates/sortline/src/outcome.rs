//! Whether examples tell that something fails or works, and other words that tell the same.

use std::collections::HashSet;

use crate::{
    Intent, english,
    text::{Analyzer, NEGATED},
};

/// Teaches two opposites how else people say it, when one tells what fails and the other what
/// works. Other examples stay as they are. `against` can be empty.
pub(crate) fn extend(analyzer: &Analyzer, examples: &mut Intent, against: &mut Intent) {
    let terms = |phrases: &[&str]| -> HashSet<String> {
        let words = phrases.iter().map(|phrase| analyzer.words(phrase));
        let single = words.filter(|words| words.len() == 1).flatten();
        single.map(|token| token.term).collect()
    };
    let (fails, works) = (terms(english::FAILS), terms(english::WORKS));
    // Above zero when most phrases tell that something fails, below when most tell that it works.
    let tells = |phrases: &[String]| {
        let tells = |phrase: &String| {
            let words = analyzer.message(phrase).tokens;
            let score = words.iter().map(|word| {
                let (term, sign) = match word.term.strip_prefix(NEGATED) {
                    Some(term) => (term, -1),
                    None => (&*word.term, 1),
                };
                sign * (i32::from(fails.contains(term)) - i32::from(works.contains(term)))
            });
            score.sum::<i32>().signum()
        };
        let sum: i32 = phrases.iter().map(tells).sum();
        if 3 * sum.unsigned_abs() as usize >= phrases.len() {
            sum.signum()
        } else {
            0
        }
    };
    let (own, other) = (tells(&examples.examples), tells(&against.examples));
    if own == 0 || own == other || (other == 0 && !against.examples.is_empty()) {
        return;
    }
    let (own, other) = if own > 0 {
        (english::FAILS, english::WORKS)
    } else {
        (english::WORKS, english::FAILS)
    };
    examples.built_in = own;
    against.built_in = other;
}
