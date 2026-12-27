//! Finds what a message says something about, such as everything it reports as broken.

use std::{fmt, ops::Range};

use crate::{
    Classifier, DEFAULT_THRESHOLD, Error, Intent, english, outcome,
    text::{Analyzer, Token, clauses, without_quotes},
};

/// Stands for every word that negates.
const NOT: &str = "not";

/// What to look for.
#[derive(Clone, Debug)]
pub struct SubjectsConfig {
    /// Phrases that say it, with the subject in braces: `"{checkout} is failing"`.
    pub examples: Vec<String>,
    /// Phrases that look similar but mean something else: `"{checkout} works again"`.
    pub unlike: Vec<String>,
    /// The confidence a clause needs, from 0 to 1.
    pub threshold: f64,
    /// Extra groups of words or phrases that mean the same.
    pub synonyms: Vec<Vec<String>>,
}

impl SubjectsConfig {
    /// Looks for what these phrases say.
    pub fn new<S: Into<String>>(examples: impl IntoIterator<Item = S>) -> Self {
        Self {
            examples: examples.into_iter().map(Into::into).collect(),
            unlike: Vec::new(),
            threshold: DEFAULT_THRESHOLD,
            synonyms: Vec::new(),
        }
    }
}

/// Why subjects cannot be found with a configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum SubjectsError {
    /// There are no examples.
    NoExamples,
    /// This phrase has more than one subject, or a brace without its pair.
    InvalidBraces(String),
    /// This phrase has no words next to the subject.
    NoWords(String),
    /// The threshold is not between 0 and 1.
    InvalidThreshold,
}

impl fmt::Display for SubjectsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoExamples => write!(f, "Finding subjects needs at least one example."),
            Self::InvalidBraces(phrase) => {
                write!(f, "Example {phrase:?} must have one subject in braces.")
            }
            Self::NoWords(phrase) => {
                write!(f, "Example {phrase:?} has no words next to the subject.")
            }
            Self::InvalidThreshold => write!(f, "The threshold must be between 0 and 1."),
        }
    }
}

impl std::error::Error for SubjectsError {}

/// Something that a message says what the examples say.
#[derive(Clone, Debug, PartialEq)]
pub struct Subject {
    /// Its name as written, such as "checkout", or the whole clause when it has no name.
    pub name: String,
    /// The clause that says it.
    pub text: String,
    /// How well the clause fits the examples, from 0 to 1.
    pub confidence: f64,
}

/// Finds everything that a message says the same about, without knowing the subjects.
///
/// ```
/// use sortline::{Subjects, SubjectsConfig};
///
/// let issues = Subjects::new(SubjectsConfig::new(["{search} is failing", "{the app} times out"]))?;
///
/// let found = issues.find("checkout failing and site timeout");
/// assert_eq!(found[0].name, "checkout");
/// assert_eq!(found[1].name, "site");
/// # Ok::<(), sortline::SubjectsError>(())
/// ```
#[derive(Debug)]
pub struct Subjects {
    classifier: Classifier,
    threshold: f64,
}

/// A word of a clause.
struct Word {
    start: usize,
    end: usize,
    kind: Kind,
    /// Which token has it. An id has none.
    token: Option<usize>,
    /// A mark stands in front of it.
    apart: bool,
}

/// What a word does in a clause.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Can be part of a name.
    Name,
    /// "I" and "we": what the clause is about comes later.
    Person,
    /// "It" and "this": what the clause is about came earlier.
    Reference,
    /// Puts what follows in second place, such as "since" and "with".
    Preposition,
    /// "The" and "my".
    Joint,
    /// Any other word: a verb, or one that speaks for the examples.
    Other,
}

impl Subjects {
    /// Learns the examples.
    ///
    /// # Errors
    ///
    /// When there are no examples, or one is unusable.
    pub fn new(config: SubjectsConfig) -> Result<Self, SubjectsError> {
        if config.examples.is_empty() {
            return Err(SubjectsError::NoExamples);
        }
        if !(0.0..=1.0).contains(&config.threshold) {
            return Err(SubjectsError::InvalidThreshold);
        }
        let without_subjects = |phrases: &[String]| -> Result<Vec<String>, SubjectsError> {
            phrases.iter().map(|text| without_subject(text)).collect()
        };
        let mut examples = without_subjects(&config.examples)?;
        let analyzer = Analyzer::new(&config.synonyms);
        let mut negates = false;
        for i in 0..examples.len() {
            let text = analyzer.message(&examples[i]);
            let telling = |token: &&Token| !token.common || is_negator(token);
            let words = text.tokens.iter().filter(telling);
            let words: Vec<_> = words
                .map(|t| text.words[t.words.0..=t.words.1].join(" "))
                .collect();
            negates |= text.tokens.iter().any(|token| token.negated);
            // Grammar differs per message: "is stuck", "has been stuck", "got stuck".
            if !words.is_empty() && words.len() < text.tokens.len() {
                examples.push(words.join(" "));
            }
        }
        if negates {
            // From "never arrived" it follows that "will not pair" says the same.
            examples.push(NOT.to_owned());
        }
        let unlike = without_subjects(&config.unlike)?;
        let mut intent = Intent::new(examples).unlike(unlike);
        let mut opposite = Intent::default();
        outcome::extend(&analyzer, &mut intent, &mut opposite);
        let intent = intent.unlike(opposite.built_in.iter().copied());
        let classifier =
            Classifier::with_analyzer(&[intent], analyzer.into()).map_err(|error| match error {
                Error::NoExamples(_) => SubjectsError::NoExamples,
                Error::EmptyPhrase { phrase, .. } => SubjectsError::NoWords(phrase),
            })?;
        Ok(Self {
            classifier,
            threshold: config.threshold,
        })
    }

    /// The subjects in the order of the message, each once.
    #[must_use]
    pub fn find(&self, message: &str) -> Vec<Subject> {
        let message = &*without_quotes(message);
        let mut found: Vec<Subject> = Vec::new();
        let mut add = |name: &str, text: &str, confidence: f64| {
            if !found
                .iter()
                .any(|known| known.name.eq_ignore_ascii_case(name))
            {
                found.push(Subject {
                    name: name.to_owned(),
                    text: text.trim().to_owned(),
                    confidence,
                });
            }
        };
        // What "it" stands for, and where the clause that names it starts.
        let mut last: Option<(&str, usize)> = None;
        for sentence in clauses(message) {
            // Names that wait for a verb: "checkout, search and login are failing".
            let mut listed: Vec<(&str, usize)> = Vec::new();
            for (piece, joined) in sentence.into_iter().flat_map(pieces) {
                let words = self.words(piece);
                let name = name(&words);
                let confidence = self.confidence(piece, &words, name.as_ref());
                let start = piece.as_ptr() as usize - message.as_ptr() as usize;
                let mut telling = words.iter().filter(|word| word.kind != Kind::Joint);
                let refers = telling
                    .next()
                    .is_some_and(|word| word.kind == Kind::Reference);
                let bare = name.as_ref().is_some_and(|name| {
                    words.iter().filter(|word| word.kind != Kind::Joint).count() == name.len()
                });
                let named = name.map(|name| {
                    (
                        &piece[words[name.start].start..words[name.end - 1].end],
                        start,
                    )
                });
                let subject = if refers {
                    last.or(named)
                } else {
                    named.or(last)
                };
                let (subject, from) = subject.unwrap_or((piece.trim(), start));
                let end = start + piece.len();
                if confidence >= self.threshold && confidence > 0.0 {
                    for (name, from) in listed.drain(..).filter(|_| joined && !refers) {
                        add(name, &message[from..end], confidence);
                    }
                    add(subject, &message[from..end], confidence);
                }
                if bare {
                    listed.push((subject, start));
                } else {
                    listed.clear();
                }
                last = Some((subject, from));
            }
        }
        found
    }

    /// How well a clause without its name fits the examples.
    fn confidence(&self, piece: &str, words: &[Word], name: Option<&Range<usize>>) -> f64 {
        let mut text = self.classifier.analyzer.message(piece);
        let thing = !words.iter().any(|word| word.kind == Kind::Person);
        let model = &self.classifier.model;
        text.tokens.retain(|token| {
            if name.is_some_and(|name| name.contains(&token.words.0)) {
                return false;
            }
            if is_negator(token) {
                return thing;
            }
            // Words that no example has say nothing: a clause tells more than its problem.
            // Of "will not pair", the "not" tells enough.
            model.knows(token)
        });
        for token in &mut text.tokens {
            if is_negator(token) {
                token.term = NOT.to_owned();
            }
        }
        let features = model.features(&text.tokens);
        let mut speaks = model
            .contributions(&features, text.tokens.len(), 0)
            .into_iter();
        // Grammar is no evidence against: "has arrived" says nothing about "has not moved".
        text.tokens
            .retain(|token| speaks.next().is_none_or(|speaks| speaks >= 0.0) || !token.common);
        let features = model.features(&text.tokens);
        let speaks = model.contributions(&features, text.tokens.len(), 0);
        let telling = text.tokens.iter().zip(speaks).any(|(token, speaks)| {
            let negates = is_negator(token);
            speaks > 0.0 && (!token.common || negates)
        });
        if telling {
            model.scores(&features)[0].clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    fn words(&self, piece: &str) -> Vec<Word> {
        let text = self.classifier.analyzer.message(piece);
        let model = &self.classifier.model;
        let speaks = model.contributions(&model.features(&text.tokens), text.tokens.len(), 0);
        let mut words = Vec::new();
        let mut at = 0;
        while let Some(start) = piece[at..].find(is_word).map(|i| at + i) {
            let end = piece[start..]
                .find(|c| !is_word(c))
                .map_or(piece.len(), |i| start + i);
            words.push(Word {
                start,
                end,
                kind: english::part_of_speech(&piece[start..end].to_lowercase()),
                token: None,
                apart: at > 0 && !matches!(&piece[at..start], " " | "-" | "/" | "\n" | "_" | "."),
            });
            at = end;
        }
        // "The returns portal" has no verb.
        for i in 1..words.len().saturating_sub(1) {
            let between = words[i - 1].kind == Kind::Joint && words[i + 1].kind == Kind::Name;
            if words[i].kind == Kind::Other && between {
                words[i].kind = Kind::Name;
            }
        }
        let count = words.len();
        for (i, (token, speaks)) in text.tokens.iter().zip(speaks).enumerate() {
            // A related word can be part of the name, when what follows tells more: "the deliveries
            // have stopped".
            let next = words.get(token.words.1 + 1).map(|word| word.kind);
            let first = token.words.0 == 0 || words[token.words.0 - 1].kind != Kind::Name;
            let grammar = text.tokens.get(i + 1).is_some_and(|next| next.common);
            let goes_on =
                next == Some(Kind::Other) || grammar || (first && next == Some(Kind::Name));
            let in_name = goes_on
                && !token.common
                && !token.negated
                && !model.has(token)
                && text.tokens[i + 1..].iter().any(|token| {
                    !token.common && (model.has(token) || first && model.knows(token))
                });
            if in_name {
                continue;
            }
            let last = token.words.1.min(count.saturating_sub(1));
            for word in &mut words[token.words.0..=last] {
                word.token = Some(i);
                if word.kind == Kind::Name && (token.common || token.negated || speaks > 0.0) {
                    word.kind = Kind::Other;
                }
            }
        }
        // "Invoice 2024-118" is a name, a date in front of a log line is none.
        for i in 0..words.len() {
            let named = i > 0 && words[i - 1].kind == Kind::Name && !words[i].apart;
            if !named && !piece[words[i].start..words[i].end].contains(char::is_alphabetic) {
                words[i].kind = Kind::Other;
            }
        }
        words
    }
}

fn is_negator(token: &Token) -> bool {
    english::NEGATORS.contains(&&*token.term)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '\'' | '\u{2019}')
}

/// The words that name what a clause is about: the first name that stands on its own, as in
/// "on Monday the export failed", or what "I" and "we" do something with.
fn name(words: &[Word]) -> Option<Range<usize>> {
    let mut names: Vec<(Range<usize>, bool)> = Vec::new();
    let mut from = 0;
    let (mut person, mut behind) = (false, false);
    while from < words.len() {
        match words[from].kind {
            Kind::Name => {
                let mut to = from + 1;
                let joined =
                    |to: usize| words[to].token.is_some() && words[to].token == words[to - 1].token;
                while to < words.len()
                    && (joined(to) || words[to].kind == Kind::Name && !words[to].apart)
                {
                    to += 1;
                }
                let mut start = from;
                if person && (to == from + 1 || words[from].token != words[from + 1].token) {
                    // The verb: "I can not open the dashboard".
                    start = from + 1;
                }
                if start < to {
                    names.push((start..to, behind));
                } else {
                    names.push((from..to, true));
                }
                (person, behind) = (false, false);
                from = to;
                continue;
            }
            Kind::Person => person = true,
            Kind::Preposition => behind = true,
            Kind::Other | Kind::Reference => behind = false,
            // Behind "the" comes a name, not the verb.
            Kind::Joint => person = false,
        }
        from += 1;
    }
    let own = names.iter().position(|(_, behind)| !behind).unwrap_or(0);
    (!names.is_empty()).then(|| names.swap_remove(own).0)
}

/// Cuts a clause where another thing can start: at a comma, "and" or "also". Tells which pieces
/// follow such a word.
fn pieces(clause: &str) -> Vec<(&str, bool)> {
    let mut pieces = Vec::new();
    let (mut start, mut at, mut joined) = (0, 0, false);
    while let Some(word) = clause[at..].find(is_word).map(|i| at + i) {
        let end = clause[word..]
            .find(|c| !is_word(c))
            .map_or(clause.len(), |i| word + i);
        let gap = &clause[at..word];
        let marked = at > 0
            && gap.contains([',', ';', ':', '(', ')', '\u{2013}', '\u{2014}'])
            && gap.contains(char::is_whitespace);
        let joins = english::JOINS.contains(&&*clause[word..end].to_lowercase());
        if marked || joins {
            pieces.push((&clause[start..at], joined));
            (start, joined) = if joins { (end, true) } else { (word, false) };
        }
        at = end;
    }
    pieces.push((&clause[start..], joined));
    pieces.retain(|(piece, _)| piece.contains(char::is_alphanumeric));
    pieces
}

/// The phrase without its subject.
fn without_subject(phrase: &str) -> Result<String, SubjectsError> {
    let invalid = || SubjectsError::InvalidBraces(phrase.to_owned());
    let text = match phrase.split_once('{') {
        None => phrase.to_owned(),
        Some((before, rest)) => {
            let (_, after) = rest.split_once('}').ok_or_else(invalid)?;
            format!("{before} {after}")
        }
    };
    if text.contains(['{', '}']) {
        return Err(invalid());
    }
    if !text.contains(char::is_alphanumeric) {
        return Err(SubjectsError::NoWords(phrase.to_owned()));
    }
    Ok(text)
}
