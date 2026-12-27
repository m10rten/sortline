//! Turns text into tokens: normalised, stemmed, with synonyms and negation applied.

use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
    ops::Range,
};

use crate::{english, stem::stem, thesaurus::RELATED};

/// Marks a term as negated. Not a letter, so it cannot clash with a word.
pub(crate) const NEGATED: char = '!';

/// How many meaningful words a negation reaches.
const NEGATION_REACH: usize = 3;

/// Longer numbers are ids or timestamps. Shorter ones can mean something, such as a status code.
const MAX_NUMBER: usize = 5;

/// Stands for any short number, next to its value.
pub(crate) const NUMBER: &str = "#";

/// A normalised word of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Token {
    /// Stem or canonical synonym. Starts with `!` when negated.
    pub term: String,
    /// The number as written, when `term` is the placeholder for it.
    pub literal: Option<String>,
    /// Grammar or politeness: counts little.
    pub common: bool,
    /// Groups of the thesaurus that the word is in, or a phrase that starts here.
    pub related: Vec<u16>,
    /// Part of a phrase in the thesaurus that started at an earlier word.
    pub covered: bool,
    /// Whether what `related` stands for is negated.
    pub negated: bool,
    /// Indexes of the original words this token stands for.
    pub words: (usize, usize),
    pub ends_sentence: bool,
}

/// A text after normalisation.
#[derive(Debug, Default)]
pub(crate) struct Text {
    /// Lower-cased words as written, for explanations.
    pub words: Vec<String>,
    pub tokens: Vec<Token>,
}

impl Text {
    /// The terms in order, with numbers as written. Two texts with equal terms mean the same to the engine.
    pub fn normalized(&self) -> String {
        normalized(&self.tokens)
    }

    /// Where each sentence starts and ends in the tokens. At least one, which can be empty.
    pub fn sentences(&self) -> Vec<Range<usize>> {
        let mut sentences = Vec::new();
        let mut start = 0;
        for (i, token) in self.tokens.iter().enumerate() {
            if token.ends_sentence {
                sentences.push(start..i + 1);
                start = i + 1;
            }
        }
        if start < self.tokens.len() || sentences.is_empty() {
            sentences.push(start..self.tokens.len());
        }
        sentences
    }
}

/// See [`Text::normalized`].
pub(crate) fn normalized(tokens: &[Token]) -> String {
    let terms: Vec<&str> = tokens
        .iter()
        .map(|token| token.literal.as_ref().unwrap_or(&token.term).as_str())
        .collect();
    terms.join(" ")
}

/// Language processing with fixed English knowledge plus the caller's synonyms.
#[derive(Debug)]
pub(crate) struct Analyzer {
    common: HashSet<&'static str>,
    contractions: HashMap<&'static str, &'static str>,
    /// First stem of a phrase, to the phrases starting with it, longest first.
    synonyms: HashMap<String, Vec<(Vec<String>, String)>>,
    /// Term to its groups in the thesaurus.
    related_words: HashMap<String, Vec<u16>>,
    /// First stem of a phrase in the thesaurus, to the phrases starting with it, longest first.
    related_phrases: HashMap<String, Vec<(Vec<String>, u16)>>,
}

/// One word before synonyms and negation.
struct Raw {
    stem: String,
    number: bool,
    common: bool,
    negator: bool,
    stop: bool,
    ends_sentence: bool,
    after_answer: bool,
    hedge: bool,
    word: usize,
}

impl Analyzer {
    pub fn new<S: AsRef<str>>(custom: &[Vec<S>]) -> Self {
        let mut analyzer = Self {
            common: english::COMMON.split_whitespace().collect(),
            contractions: english::CONTRACTIONS.iter().copied().collect(),
            synonyms: HashMap::new(),
            related_words: HashMap::new(),
            related_phrases: HashMap::new(),
        };
        // The caller's groups come first, so they win over built-in ones.
        for group in custom {
            analyzer.add_group(group.iter().map(AsRef::as_ref));
        }
        for group in english::SYNONYMS {
            analyzer.add_group(group.iter().copied());
        }
        for phrases in analyzer.synonyms.values_mut() {
            phrases.sort_by_key(|(phrase, _)| std::cmp::Reverse(phrase.len()));
        }
        for (group, members) in (0..).zip(RELATED) {
            for member in members.split(", ") {
                analyzer.add_related(group, member);
            }
        }
        for phrases in analyzer.related_phrases.values_mut() {
            phrases.sort_by_key(|(phrase, _)| std::cmp::Reverse(phrase.len()));
        }
        analyzer
    }

    fn add_related(&mut self, group: u16, member: &str) {
        let (_, raw) = self.split(member);
        let (term, len) = self.canonical(&raw);
        if len == raw.len() {
            let term = term.unwrap_or(&raw[0].stem).to_owned();
            let groups = self.related_words.entry(term).or_default();
            if !groups.contains(&group) {
                groups.push(group);
            }
        } else {
            let phrase: Vec<String> = raw.into_iter().map(|raw| raw.stem).collect();
            let phrases = self.related_phrases.entry(phrase[0].clone()).or_default();
            phrases.push((phrase, group));
        }
    }

    /// The groups of the longest thesaurus phrase at the start of `raw`, and how many words it covers.
    fn related_phrase(&self, raw: &[Raw]) -> Option<(Vec<u16>, usize)> {
        let phrases = self.related_phrases.get(&raw[0].stem)?;
        let (first, len) = phrases
            .iter()
            .find_map(|(phrase, _)| Some((phrase, phrase_length(phrase, raw)?)))?;
        let same = phrases.iter().filter(|(phrase, _)| phrase == first);
        Some((same.map(|(_, group)| *group).collect(), len))
    }

    fn add_group<'a>(&mut self, group: impl Iterator<Item = &'a str>) {
        let phrases: Vec<Vec<String>> = group
            .map(|phrase| {
                self.split(phrase)
                    .1
                    .into_iter()
                    .map(|raw| raw.stem)
                    .collect()
            })
            .filter(|phrase: &Vec<String>| !phrase.is_empty())
            .collect();
        // Join the existing groups of the phrases that are already known.
        let known: Vec<String> = phrases
            .iter()
            .filter_map(|phrase| {
                let (_, canonical) = self
                    .synonyms
                    .get(&phrase[0])?
                    .iter()
                    .find(|(p, _)| p == phrase)?;
                Some(canonical.clone())
            })
            .collect();
        let first = known.first().cloned();
        let Some(canonical) = first.or_else(|| phrases.first().map(|phrase| phrase.join("_")))
        else {
            return;
        };
        for (_, joined) in self.synonyms.values_mut().flatten() {
            if known.contains(joined) {
                joined.clone_from(&canonical);
            }
        }
        for phrase in phrases {
            let entry = self.synonyms.entry(phrase[0].clone()).or_default();
            if !entry.iter().any(|(p, _)| *p == phrase) {
                entry.push((phrase, canonical.clone()));
            }
        }
    }

    /// Reads a phrase word by word from now on, not as one of its synonyms.
    pub fn forget(&mut self, phrase: &str) {
        let words: Vec<String> = self
            .split(phrase)
            .1
            .into_iter()
            .map(|raw| raw.stem)
            .collect();
        if let Some(phrases) = self.synonyms.get_mut(&words[0]) {
            phrases.retain(|(phrase, _)| *phrase != words);
        }
    }

    /// Analyses a message, without the messages it quotes.
    pub fn message(&self, text: &str) -> Text {
        let (words, raw) = self.split(&without_quotes(text));
        Text {
            words,
            tokens: self.tokens(&raw),
        }
    }

    /// Analyses an example, dropping a description such as "user wants to".
    pub fn example(&self, text: &str) -> Text {
        self.message(strip_description(text))
    }

    /// Analyses words that are not a message on their own.
    pub fn words(&self, text: &str) -> Vec<Token> {
        self.tokens(&self.split(text).1)
    }

    /// Splits into words, expands contractions and stems.
    fn split(&self, text: &str) -> (Vec<String>, Vec<Raw>) {
        let text = text.replace(['\u{2019}', '\u{2018}', '`'], "'");
        let (mut words, mut raw) = (Vec::new(), Vec::<Raw>::new());
        let is_word = |c: char| c.is_alphanumeric() || c == '\'';
        let mut rest = text.as_str();
        let mut joined = false;
        while !rest.is_empty() {
            let end = rest.find(|c| !is_word(c)).unwrap_or(rest.len());
            let word = rest[..end].trim_matches('\'');
            let after = &rest[end..];
            let is_value = is_id(word) || (has_digit(word) && (joined || joins_number(after)));
            joined = is_value && joins_number(after);
            // The value of an id, address or date differs per message, so it is no evidence.
            if !word.is_empty() && !is_value {
                for name in split_name(word) {
                    for part in self.expand(&name.to_lowercase()).split_whitespace() {
                        raw.push(self.raw(part, words.len()));
                    }
                }
            }
            if !word.is_empty() {
                words.push(word.to_lowercase());
            }
            let gap = rest[end..].find(is_word).map_or(rest.len(), |i| end + i);
            if ends_clause(&rest[end..gap]) {
                if let Some(last) = raw.last_mut() {
                    last.stop = true;
                    last.ends_sentence |= ends_sentence(&rest[end..gap], &rest[gap..]);
                }
            }
            rest = &rest[gap..];
        }
        (words, raw)
    }

    fn expand(&self, word: &str) -> String {
        if let Some(full) = self.contractions.get(word) {
            return (*full).to_owned();
        }
        for (ending, full) in english::ENDINGS {
            if let Some(start) = word.strip_suffix(ending) {
                return format!("{start}{full}");
            }
        }
        word.replace('\'', "")
    }

    fn raw(&self, word: &str, index: usize) -> Raw {
        let number = has_digit(word);
        Raw {
            stem: if number { word.to_owned() } else { stem(word) },
            number,
            common: number || self.common.contains(word),
            negator: english::NEGATORS.contains(&word),
            stop: english::NEGATION_STOPS.contains(&word),
            ends_sentence: false,
            after_answer: english::AFTER_ANSWER.contains(&word),
            hedge: english::HEDGES.contains(&word),
            word: index,
        }
    }

    fn tokens(&self, raw: &[Raw]) -> Vec<Token> {
        let mut tokens = Vec::with_capacity(raw.len());
        let (mut reach, mut i, mut covered) = (0, 0, 0);
        while i < raw.len() {
            let (term, len) = self.canonical(&raw[i..]);
            let matched = &raw[i..i + len];
            let replaced = term.is_some();
            let number = !replaced && raw[i].number;
            let term = match term {
                Some(term) => term,
                None if number => NUMBER,
                None => &raw[i].stem,
            };
            let common = !replaced && raw[i].common;
            let negator = !replaced && raw[i].negator;
            let negated = reach > 0 && !common && !negator;
            let phrase = self.related_phrase(&raw[i..]);
            let in_phrase = phrase.is_some();
            let phrase_negated = in_phrase && reach > 0;
            let phrase_end = phrase.as_ref().map_or(0, |(_, len)| i + len);
            let related = match phrase {
                Some((groups, _)) => groups,
                None if common || negator || number => Vec::new(),
                None => self.related_words.get(term).cloned().unwrap_or_default(),
            };
            tokens.push(Token {
                related,
                covered: i < covered,
                negated: negated || phrase_negated,
                term: if negated {
                    format!("{NEGATED}{term}")
                } else {
                    term.to_owned()
                },
                literal: number.then(|| raw[i].stem.clone()),
                common: common || negator,
                words: (raw[i].word, matched[len - 1].word),
                ends_sentence: matched.iter().any(|raw| raw.ends_sentence),
            });
            covered = covered.max(phrase_end);
            if negator && in_phrase {
                // "not respond" is one meaning, not the negation of "respond".
                reach = 0;
            } else if negator {
                let answer =
                    raw[i].stem == "no" && raw.get(i + 1).is_some_and(|next| next.after_answer);
                reach = if answer { 0 } else { NEGATION_REACH };
            } else if negated {
                reach -= 1;
            }
            if matched.iter().any(|raw| raw.stop) {
                reach = 0;
            }
            i += len;
        }
        tokens
    }

    /// The canonical synonym at the start of `raw`, and how many words it covers.
    fn canonical(&self, raw: &[Raw]) -> (Option<&str>, usize) {
        let phrases = self
            .synonyms
            .get(&raw[0].stem)
            .map_or(&[][..], Vec::as_slice);
        for (phrase, canonical) in phrases {
            if let Some(len) = phrase_length(phrase, raw) {
                return (Some(canonical), len);
            }
        }
        (None, 1)
    }
}

/// How many words `phrase` covers at the start of `raw`, if it is there.
fn phrase_length(phrase: &[String], raw: &[Raw]) -> Option<usize> {
    let hedges = if phrase[0] == "not" && !raw[0].stop {
        let after = &raw[1..];
        after
            .iter()
            .take_while(|raw| raw.hedge && !raw.stop)
            .count()
    } else {
        0
    };
    let fits = |skipped: usize| {
        let words = raw[..1].iter().chain(&raw[1 + skipped..]);
        raw.len() >= phrase.len() + skipped
            && phrase
                .iter()
                .zip(words)
                .all(|(stem, raw)| *stem == raw.stem)
    };
    // Without skipping first, because a phrase can contain such a word itself.
    [0, hedges]
        .into_iter()
        .find(|&skipped| fits(skipped))
        .map(|skipped| phrase.len() + skipped)
}

/// Whether what stands between two words separates them. A lone hyphen joins, as in "e-mail".
fn ends_clause(gap: &str) -> bool {
    const MARKS: &[char] = &[
        '.', ',', ';', ':', '!', '?', '\n', '(', ')', '[', ']', '\u{2013}', '\u{2014}',
    ];
    gap.contains(MARKS) || (gap != "-" && gap.contains('-'))
}

/// The sentences of a text as written, each cut in front of words that contrast, such as "but".
/// Together they are the whole text.
pub(crate) fn clauses(text: &str) -> Vec<Vec<&str>> {
    let is_word = |c: char| c.is_alphanumeric() || matches!(c, '\'' | '\u{2019}');
    let (mut sentences, mut clauses) = (Vec::new(), Vec::new());
    let (mut start, mut at) = (0, 0);
    while let Some(word) = text[at..].find(is_word).map(|i| at + i) {
        let end = text[word..]
            .find(|c| !is_word(c))
            .map_or(text.len(), |i| word + i);
        let gap = &text[at..word];
        let ends = at > 0 && ends_sentence(gap, &text[word..]);
        let contrasts = at > 0 && english::CONTRASTS.contains(&&*text[word..end].to_lowercase());
        if ends || contrasts {
            // A mark in front of the word is its own, as in a list.
            let space = gap.rfind('\n').or_else(|| gap.rfind(char::is_whitespace));
            let cut = at + space.unwrap_or(gap.len());
            clauses.push(&text[start..cut]);
            start = cut;
        }
        if ends {
            sentences.push(std::mem::take(&mut clauses));
        }
        at = end;
    }
    clauses.push(&text[start..]);
    sentences.push(clauses);
    sentences
}

/// Whether what stands between two words ends a sentence. A line break in front of a small letter
/// only wraps the line, unless the line starts with a mark, as in a list.
fn ends_sentence(gap: &str, next: &str) -> bool {
    let marked = gap
        .find(['.', '!', '?'])
        .is_some_and(|mark| gap[mark..].contains(char::is_whitespace));
    let breaks = gap.matches('\n').count();
    let wraps = gap.ends_with(char::is_whitespace) && next.starts_with(char::is_lowercase);
    let item = gap
        .rsplit('\n')
        .next()
        .is_some_and(|line| !line.trim().is_empty());
    marked || breaks > 1 || (breaks == 1 && (item || !wraps))
}

/// Leaves out what a reply by email quotes: lines that start with `>`, and everything below the
/// header of an earlier message. A text that has nothing else stays whole.
pub(crate) fn without_quotes(text: &str) -> Cow<'_, str> {
    if !text.contains('\n') {
        return text.into();
    }
    let has_words = |line: &str| line.contains(char::is_alphanumeric);
    let is_quote = |line: &str| line.trim_start().starts_with('>');
    let lines: Vec<&str> = text.lines().collect();
    let last_quote = lines.iter().rposition(|line| is_quote(line));
    let mut own: Vec<&str> = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        let header = quote_header(&lines[i..]);
        if header > 0 {
            if last_quote.is_some_and(|last| last > i) {
                i += header;
                continue;
            }
            if own.iter().any(|line| has_words(line)) {
                break;
            }
        }
        if !is_quote(lines[i]) {
            own.push(lines[i]);
        }
        i += 1;
    }
    if own.len() == lines.len() || !own.iter().any(|line| has_words(line)) {
        return text.into();
    }
    own.join("\n").into()
}

/// How many lines at the start introduce a quoted message, such as "On Monday, Ann wrote:".
fn quote_header(lines: &[&str]) -> usize {
    let first = lines[0].trim();
    let next = lines.get(1).map_or("", |line| line.trim());
    if first.starts_with("On ") {
        if first.ends_with("wrote:") {
            return 1;
        }
        if next.ends_with("wrote:") {
            return 2;
        }
    }
    let title = first.trim_matches('-').trim();
    let original = first.starts_with("--") && title.eq_ignore_ascii_case("original message");
    let fields = ["Sent:", "Date:", "To:"];
    let headers = first.starts_with("From:") && fields.iter().any(|f| next.starts_with(f));
    usize::from(original || headers)
}

fn has_digit(word: &str) -> bool {
    word.bytes().any(|b| b.is_ascii_digit())
}

/// A long number or a hash. Not a name with a number at the end, such as "covid19".
fn is_id(word: &str) -> bool {
    let name = word.trim_end_matches(|c: char| c.is_ascii_digit());
    word.len() > MAX_NUMBER && has_digit(word) && (name.is_empty() || has_digit(name))
}

/// Whether a number continues after one separator, as in addresses, dates and times.
fn joins_number(after: &str) -> bool {
    let Some(next) = after.strip_prefix(['.', ':', '-', '/', ',']) else {
        return false;
    };
    let end = next
        .find(|c: char| !c.is_alphanumeric())
        .unwrap_or(next.len());
    has_digit(&next[..end])
}

/// Splits a name from code, such as `NullPointerException` or `getUserById`.
/// Names of two parts stay whole, because most are brands, such as `PayPal`.
fn split_name(word: &str) -> Vec<&str> {
    let chars: Vec<(usize, char)> = word.char_indices().collect();
    let mut parts = Vec::new();
    let mut start = 0;
    for i in 1..chars.len() {
        let (at, c) = chars[i];
        let after_lower = chars[i - 1].1.is_lowercase();
        let before_lower = chars
            .get(i + 1)
            .is_some_and(|(_, next)| next.is_lowercase());
        // The second case ends an abbreviation: "SQL|Timeout".
        if c.is_uppercase() && (after_lower || (chars[i - 1].1.is_uppercase() && before_lower)) {
            parts.push(&word[start..at]);
            start = at;
        }
    }
    parts.push(&word[start..]);
    let is_code = parts.len() > 2 || english::CODE_ENDINGS.contains(&&word[start..]);
    if is_code { parts } else { vec![word] }
}

/// Removes "user wants to" and the like from the start of an example.
fn strip_description(text: &str) -> &str {
    let trimmed = text.trim_start();
    let rest = ["the ", "a "]
        .iter()
        .find_map(|article| strip_prefix(trimmed, article))
        .unwrap_or(trimmed);
    let Some(rest) = english::SUBJECTS
        .iter()
        .find_map(|subject| strip_word(rest, subject))
    else {
        return text;
    };
    english::DESCRIPTION_VERBS
        .iter()
        .find_map(|verb| strip_word(rest, verb))
        .unwrap_or(text)
}

fn strip_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// Like `strip_prefix`, but only up to the end of a word.
fn strip_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let rest = strip_prefix(text, word)?;
    (!rest.starts_with(char::is_alphanumeric)).then(|| rest.trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terms(text: &str) -> String {
        Analyzer::new::<&str>(&[]).example(text).normalized()
    }

    #[test]
    fn normalises() {
        let testcases = [
            ("user says hello", "hello"),
            ("The customer wants to cancel", "cancel"),
            ("user settings", "user set"),
            ("Hey!", "hello"),
            ("give me my MONEY back", "give me my refund"),
            ("I don\u{2019}t want a refund", "i do not want a !refund"),
            ("not a refund, a replacement", "not a !refund a replac"),
            ("order 1042", "order 1042"),
            ("NullPointerException", "null_pointer except"),
            ("SQLTimeoutException", "sql timeout except"),
            ("getUserById", "get user by id"),
            ("PayPal on my iPhone", "paypal on my iphon"),
            ("can't connect", "fail connect"),
            ("website not seem working", "websit broken"),
            ("not really working", "broken"),
            ("not to be working", "broken"),
            ("the site", "the websit"),
            ("the page stopped working", "the page broken"),
            ("not really, working on it", "not realli work on it"),
            ("not seem interested", "not !seem !interest"),
            ("nobody can log in", "fail login"),
            ("no one could log in", "fail login"),
            ("no we want a refund", "no we want a refund"),
            ("there is no refund", "there is no !refund"),
            ("req-9f86d081 took 31 ms", "request took 31 ms"),
            ("2026-11-02T08:20:11.002Z exit code 13", "exit code 13"),
            ("10.0.4.17:6379 refused", "refus"),
            ("covid19 test", "covid19 test"),
            ("user says", ""),
            ("?!", ""),
        ];
        for (text, expected) in testcases {
            assert_eq!(terms(text), expected, "{text}");
        }
    }

    #[test]
    fn custom_synonyms_join_built_in_groups() {
        let analyzer = Analyzer::new(&[
            vec!["hello", "ahoy"],
            vec!["plan", "membership tier"],
            // Each joins the built-in group of "login", so they are one group.
            vec!["login", "portal"],
            vec!["sign in", "enter"],
        ]);
        let testcases = [
            ("ahoy", "hi"),
            ("my membership tier", "my plan"),
            ("sign in", "log on"),
            ("enter", "portal"),
        ];
        for (a, b) in testcases {
            let normalized = |text| analyzer.message(text).normalized();
            assert_eq!(normalized(a), normalized(b));
        }
    }
}
