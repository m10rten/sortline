//! Takes a value out of a message, by the words around it.

use std::{
    collections::{HashMap, HashSet},
    fmt,
};

use crate::{
    DEFAULT_THRESHOLD, Value, english,
    model::{Feature, Solver, push},
    text::{Analyzer, without_quotes},
    typo::Typos,
};

// Tuned on training rows of the SNIPS dataset, and on messages that no measurement uses.
/// Words around a value that count, on each side.
const REACH: usize = 6;
/// Weight of a corrected typo.
const TYPO: f64 = 0.7;
/// Weight of a related word, such as "billed" where the examples say "charged".
const RELATED: f64 = 0.8;
/// How much a word that no example has there counts against a value.
const UNKNOWN: f64 = 0.15;
/// What is left of a word behind another one, or behind a comma or line break.
const DISTANCE: f64 = 0.5;
/// The same, behind a common word.
const COMMON_DISTANCE: f64 = 0.65;
/// What is left of the score of a value that stops halfway a name, or runs on over a clue.
const PARTIAL: f64 = 0.7;
/// How much all messages without the value count together, next to the examples.
const UNLIKE: f64 = 0.25;
/// Words in a value at most, unless it is in quotes.
const LONGEST: usize = 8;

/// What kind of value to take.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueKind {
    /// A number, in digits or in English words.
    Number,
    /// A name, an id, or other words as written.
    Text,
}

/// How to recognise a value.
#[derive(Clone, Debug)]
pub struct ExtractorConfig {
    /// What kind of value to take.
    pub kind: ValueKind,
    /// Phrases with the value in braces, such as "my order number is {A-1043}", or only the words
    /// that stand next to it, such as "order number".
    pub examples: Vec<String>,
    /// Messages without the value, such as "weather in Texas" when it is a city. Text that would be
    /// found in them is never the value.
    pub unlike: Vec<String>,
    /// The confidence a value needs, from 0 to 1.
    pub threshold: f64,
    /// Extra groups of words or phrases that mean the same.
    pub synonyms: Vec<Vec<String>>,
}

impl ExtractorConfig {
    /// The default options.
    pub fn new<S: Into<String>>(kind: ValueKind, examples: impl IntoIterator<Item = S>) -> Self {
        Self {
            kind,
            examples: examples.into_iter().map(Into::into).collect(),
            unlike: Vec::new(),
            threshold: DEFAULT_THRESHOLD,
            synonyms: Vec::new(),
        }
    }
}

/// Why an extractor could not be created.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ExtractorError {
    /// There are no examples.
    NoExamples,
    /// The threshold is not between 0 and 1.
    InvalidThreshold,
    /// This example has a brace too many or too few.
    Braces(String),
    /// This example has no words next to the value.
    NoClue(String),
    /// The value in this example is not a number.
    NotANumber(String),
}

impl fmt::Display for ExtractorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoExamples => write!(f, "A value needs at least one example."),
            Self::InvalidThreshold => write!(f, "The threshold must be between 0 and 1."),
            Self::Braces(example) => {
                write!(f, "Example {example:?} must have one value in braces.")
            }
            Self::NoClue(example) => {
                write!(f, "Example {example:?} has no words next to the value.")
            }
            Self::NotANumber(example) => {
                write!(f, "Example {example:?} has a value that is not a number.")
            }
        }
    }
}

impl std::error::Error for ExtractorError {}

/// A value from a message.
#[derive(Clone, Debug, PartialEq)]
pub struct Extracted {
    /// A [`Value::Number`] or [`Value::Text`].
    pub value: Value,
    /// The value as written, such as "1,250".
    pub text: String,
    /// How well the words around it fit the examples, from 0 to 1.
    pub confidence: f64,
}

/// Takes one value out of a message, such as an amount or an order number.
///
/// ```
/// use sortline::{Extractor, ExtractorConfig, Value, ValueKind};
///
/// let amount = Extractor::new(ExtractorConfig::new(
///     ValueKind::Number,
///     ["a refund of {25} euros", "I paid {25}"],
/// ))?;
///
/// let found = amount.extract("I paid €1,250 for order 88").unwrap();
/// assert_eq!(found.value, Value::Number(1250.0));
/// assert_eq!(amount.extract("where is order 88"), None);
/// # Ok::<(), sortline::ExtractorError>(())
/// ```
#[derive(Debug)]
pub struct Extractor {
    kind: ValueKind,
    analyzer: Analyzer,
    threshold: f64,
    shape: Shape,
    terms: HashMap<String, u32>,
    typos: Typos,
    /// Group of the thesaurus, to the first known term in it.
    related: HashMap<u16, u32>,
    /// A word on a side of the value, to its feature.
    features: HashMap<(Side, u32), u32>,
    /// Per feature: how much it speaks for a value.
    weights: Vec<f64>,
    /// How much unknown words in front of and behind a value count: less when few examples have
    /// words there.
    doubt: [f64; 2],
    /// The average score of the values in the examples.
    scale: f64,
    /// Text that is another kind of value, in lower case.
    excluded: HashSet<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Side {
    Before,
    After,
}

/// What the values of the examples look like together.
#[derive(Debug, Default)]
struct Shape {
    /// One is not given, so any value that stands out will do.
    unknown: bool,
    email: bool,
    /// One has a digit, such as an id.
    code: bool,
    /// One is no more than a digit or two, such as "12".
    short: bool,
    /// One is in words.
    words: bool,
    /// One is in words without a capital.
    lower: bool,
    /// Words in the longest.
    longest: usize,
}

/// A word that can tell where a value is.
#[derive(Clone, Copy, Debug)]
struct Clue {
    /// None when no example has it.
    term: Option<u32>,
    weight: f64,
    common: bool,
}

/// The clues on one side of a value.
#[derive(Clone, Debug, Default)]
struct Surroundings {
    features: Vec<Feature>,
    unknown: f64,
}

/// A word of the message, or something that is written as one, such as "A-1043".
struct Chunk<'a> {
    start: usize,
    end: usize,
    word: &'a str,
    clues: Vec<Clue>,
    before: Gap,
}

/// What stands in front of a chunk.
#[derive(Clone, Copy, PartialEq)]
enum Gap {
    Space,
    /// A colon or "=", which points at a value.
    Colon,
    /// A comma, line break or bracket.
    Break,
    /// The end of a sentence, or the start of the text.
    Stop,
}

/// Chunks `from..to` as a value.
#[derive(Clone)]
struct Candidate {
    from: usize,
    to: usize,
    value: Value,
    text: (usize, usize),
    /// What is written against it, such as "€" or "kg".
    attached: Vec<Clue>,
    /// How much it looks like a whole value, from 0 to 1.
    fit: f64,
}

impl Extractor {
    /// Learns the examples.
    ///
    /// # Errors
    ///
    /// When there are no examples, or when one has no clue about where the value is.
    pub fn new(config: ExtractorConfig) -> Result<Self, ExtractorError> {
        if config.examples.is_empty() {
            return Err(ExtractorError::NoExamples);
        }
        if !(0.0..=1.0).contains(&config.threshold) {
            return Err(ExtractorError::InvalidThreshold);
        }
        let mut extractor = Self {
            kind: config.kind,
            analyzer: Analyzer::new(&config.synonyms),
            threshold: config.threshold,
            shape: Shape::default(),
            terms: HashMap::new(),
            typos: Typos::default(),
            related: HashMap::new(),
            features: HashMap::new(),
            weights: Vec::new(),
            doubt: [0.0; 2],
            scale: 0.0,
            excluded: HashSet::new(),
        };
        let mut samples = Vec::new();
        for example in &config.examples {
            extractor.read(example, &mut samples)?;
        }
        extractor.fit(&samples, &config.unlike);
        if config.kind == ValueKind::Text {
            for message in &config.unlike {
                while let Some(found) = extractor.extract(message) {
                    extractor.excluded.insert(found.text.to_lowercase());
                }
            }
        }
        Ok(extractor)
    }

    /// Reads an example as a sentence, and where the value is in it.
    fn read(
        &mut self,
        example: &str,
        samples: &mut Vec<(String, usize, usize)>,
    ) -> Result<(), ExtractorError> {
        let found = match example.split(['{', '}']).collect::<Vec<_>>()[..] {
            // Only words: the value stands on either side of them, but mostly behind.
            [_] => vec![(example, "", ""), (example, "", ""), ("", "", example)],
            [before, value, after] if example.find('{') < example.find('}') => {
                vec![(before, value.trim(), after)]
            }
            _ => return Err(ExtractorError::Braces(example.to_owned())),
        };
        for (before, value, after) in found {
            let value = if self.chunks(value).is_empty() {
                ""
            } else {
                value
            };
            let is_number = || self.numbers(&self.chunks(value)).len() == 1;
            if self.kind == ValueKind::Number && !value.is_empty() && !is_number() {
                return Err(ExtractorError::NotANumber(example.to_owned()));
            }
            self.shape.add(value);
            // Any number can stand in for a value that is not given.
            let (value, space) = if value.is_empty() {
                ("0", " ")
            } else {
                (value, "")
            };
            let start = before.len() + space.len();
            let text = format!("{before}{space}{value}{space}{after}");
            let mut has_clue = false;
            for around in [before, after] {
                for token in self.analyzer.words(&clue_text(around)) {
                    has_clue |= token.literal.is_none();
                    let next = self.terms.len() as u32;
                    let id = *self.terms.entry(token.term.clone()).or_insert(next);
                    if id == next && !token.common {
                        self.typos.insert(&token.term, id);
                        for group in token.related {
                            self.related.entry(group).or_insert(id);
                        }
                    }
                }
            }
            if !has_clue {
                return Err(ExtractorError::NoClue(example.to_owned()));
            }
            samples.push((text, start, start + value.len()));
        }
        Ok(())
    }

    /// Learns which words tell a value from the other words in the examples.
    fn fit(&mut self, samples: &[(String, usize, usize)], unlike: &[String]) {
        let mut rows = Vec::new();
        let samples: Vec<_> = samples
            .iter()
            .map(|(text, start, end)| {
                let chunks = self.chunks(text);
                let from = chunks.iter().take_while(|c| c.end <= *start).count();
                let to = chunks.iter().take_while(|c| c.start < *end).count();
                (chunks, from, to.max(from + 1))
            })
            .collect();
        for (chunks, from, to) in &samples {
            for (side, clues) in [
                (Side::Before, self.before(chunks, *from)),
                (
                    Side::After,
                    self.after(chunks, *to, &self.attached(&chunks[*from..*to])),
                ),
            ] {
                if !clues.is_empty() {
                    self.doubt[side as usize] += UNKNOWN / samples.len() as f64;
                }
                for term in clues.iter().filter_map(|clue| clue.term) {
                    let next = self.features.len() as u32;
                    self.features.entry((side, term)).or_insert(next);
                }
            }
        }
        let mut row =
            |chunks: &[Chunk<'_>], from: usize, to: usize, is_value: bool, weight: f64| {
                let attached = self.attached(&chunks[from..to]);
                let before = self.surroundings(Side::Before, &self.before(chunks, from));
                let after = self.surroundings(Side::After, &self.after(chunks, to, &attached));
                let length = Surroundings::length(&before, &after);
                let mut row = before.features;
                row.extend(after.features);
                for feature in &mut row {
                    feature.value *= weight / length;
                }
                rows.push((row, is_value));
            };
        for (chunks, from, to) in &samples {
            row(chunks, *from, *to, true, 1.0);
            for other in (0..chunks.len()).filter(|at| !(*from..*to).contains(at)) {
                row(chunks, other, other + 1, false, 1.0);
            }
        }
        // Many messages without the value must not outweigh a few examples.
        let weight = (UNLIKE * samples.len() as f64 / unlike.len().max(1) as f64)
            .sqrt()
            .min(1.0);
        for message in unlike {
            let chunks = self.chunks(message);
            for other in 0..chunks.len() {
                row(&chunks, other, other + 1, false, weight);
            }
        }
        let (rows, is_value): (Vec<Vec<Feature>>, Vec<bool>) = rows.into_iter().unzip();
        let mut solver = Solver::new(&rows, self.features.len());
        self.weights = solver.solve(|row| Some(is_value[row])).to_vec();
        let own = rows
            .iter()
            .zip(&is_value)
            .filter(|(_, is_value)| **is_value);
        let scores: Vec<f64> = own.map(|(row, _)| self.sum(row)).collect();
        self.scale = scores.iter().sum::<f64>() / scores.len() as f64;
    }

    /// The value that fits the examples best, if any reaches the threshold. The first of equals.
    #[must_use]
    pub fn extract(&self, message: &str) -> Option<Extracted> {
        let text = without_quotes(message);
        let chunks = self.chunks(&text);
        let candidates = match self.kind {
            ValueKind::Number => self.numbers(&chunks),
            ValueKind::Text => self.texts(&text, &chunks),
        };
        let score = |clues: &Surroundings| self.sum(&clues.features) / self.scale;
        let before: Vec<_> = (0..chunks.len())
            .map(|at| self.surroundings(Side::Before, &self.before(&chunks, at)))
            .map(|clues| (score(&clues), clues))
            .collect();
        let after: Vec<_> = (0..=chunks.len())
            .map(|at| self.surroundings(Side::After, &self.after(&chunks, at, &[])))
            .map(|clues| (score(&clues), clues))
            .collect();
        let mut best: Option<(f64, f64, Candidate)> = None;
        for candidate in candidates {
            let (start, end) = candidate.text;
            if !self.excluded.is_empty() && self.excluded.contains(&text[start..end].to_lowercase())
            {
                continue;
            }
            let (left, before) = &before[candidate.from];
            let attached;
            let (right, after) = if candidate.attached.is_empty() {
                &after[candidate.to]
            } else {
                let clues = self.after(&chunks, candidate.to, &candidate.attached);
                let clues = self.surroundings(Side::After, &clues);
                attached = (score(&clues), clues);
                &attached
            };
            let score = (left + right) / Surroundings::length(before, after);
            let score = score * candidate.fit;
            // Of equals, a value behind the words is more likely: "parcel 7 weighs 25 kg".
            let better = best.as_ref().is_none_or(|(top, first, _)| {
                score > *top + 1e-9 || (score > *top - 1e-9 && *left > *first + 1e-9)
            });
            if score >= self.threshold && score > 0.0 && better {
                best = Some((score, *left, candidate));
            }
        }
        best.map(|(confidence, _, candidate)| Extracted {
            value: candidate.value,
            text: text[candidate.text.0..candidate.text.1].to_owned(),
            confidence: confidence.min(1.0),
        })
    }

    fn sum(&self, features: &[Feature]) -> f64 {
        let scores = features
            .iter()
            .map(|f| f.value * self.weights[f.id as usize]);
        scores.sum()
    }

    /// The clues in front of chunk `at`, the nearest first.
    fn before(&self, chunks: &[Chunk<'_>], at: usize) -> Vec<Clue> {
        let far = (0..at)
            .rev()
            .map(|i| (chunks[i].clues.iter().rev(), chunks[i + 1].before));
        self.outwards(far, &[])
    }

    /// The clues from chunk `at` on, behind what is written against the value.
    fn after(&self, chunks: &[Chunk<'_>], at: usize, attached: &[Clue]) -> Vec<Clue> {
        let far = chunks[at..]
            .iter()
            .map(|chunk| (chunk.clues.iter(), chunk.before));
        self.outwards(far, attached)
    }

    fn outwards<'c>(
        &self,
        far: impl Iterator<Item = (impl Iterator<Item = &'c Clue>, Gap)>,
        attached: &[Clue],
    ) -> Vec<Clue> {
        // A unit that no example has says nothing against the value.
        let known = attached.iter().filter(|clue| clue.term.is_some());
        let mut near: Vec<Clue> = known.copied().collect();
        let mut left = 1.0;
        for (clues, gap) in far.take(REACH) {
            match gap {
                Gap::Stop => break,
                Gap::Break => left *= DISTANCE,
                Gap::Space | Gap::Colon => {}
            }
            let mut none = true;
            for clue in clues {
                near.push(Clue {
                    weight: clue.weight * left,
                    ..*clue
                });
                left *= if clue.common {
                    COMMON_DISTANCE
                } else {
                    DISTANCE
                };
                none = false;
            }
            if none {
                left *= DISTANCE;
            }
        }
        near
    }

    fn surroundings(&self, side: Side, clues: &[Clue]) -> Surroundings {
        let mut found = Surroundings::default();
        for clue in clues {
            let id = clue.term.and_then(|term| self.features.get(&(side, term)));
            match id {
                Some(&id) => push(
                    &mut found.features,
                    Feature {
                        id,
                        value: clue.weight,
                        token: 0,
                    },
                ),
                None => found.unknown += clue.weight.powi(2) * self.doubt[side as usize],
            }
        }
        found
    }

    /// What is written against a number, such as "€" or "kg".
    fn attached(&self, chunks: &[Chunk<'_>]) -> Vec<Clue> {
        match (self.kind, self.numbers(chunks).pop()) {
            (ValueKind::Number, Some(number)) => number.attached,
            _ => Vec::new(),
        }
    }

    fn chunks<'a>(&self, text: &'a str) -> Vec<Chunk<'a>> {
        let mut chunks: Vec<Chunk<'a>> = Vec::new();
        let mut last = 0;
        for (start, end) in spans(text) {
            let word = &text[start..end];
            let before = match chunks.last() {
                None => Gap::Stop,
                Some(previous) => gap(previous.word, &text[last..start]),
            };
            chunks.push(Chunk {
                start,
                end,
                word,
                clues: self.clues(word),
                before,
            });
            last = end;
        }
        chunks
    }

    fn clues(&self, word: &str) -> Vec<Clue> {
        let tokens = self.analyzer.words(&clue_text(word)).into_iter();
        tokens
            .filter(|token| token.literal.is_none())
            .map(|token| {
                let mut weight = 1.0;
                let mut term = self.terms.get(&token.term).copied();
                if term.is_none() && !token.common {
                    let related = || token.related.iter().find_map(|g| self.related.get(g));
                    if let Some(id) = self.typos.find(&token.term) {
                        (term, weight) = (Some(id), TYPO);
                    } else if let Some(id) = related() {
                        (term, weight) = (Some(*id), RELATED);
                    }
                }
                Clue {
                    term,
                    weight,
                    common: token.common,
                }
            })
            .collect()
    }

    fn numbers(&self, chunks: &[Chunk<'_>]) -> Vec<Candidate> {
        let mut numbers = Vec::new();
        let mut from = 0;
        while from < chunks.len() {
            let chunk = &chunks[from];
            let found = digits(chunk.word)
                .map(|number| (number, from + 1))
                .or_else(|| {
                    spelled(&chunks[from..]).map(|(value, len)| (value.into(), from + len))
                });
            let Some((mut number, mut to)) = found else {
                from += 1;
                continue;
            };
            let next = chunks.get(to).filter(|next| next.before == Gap::Space);
            let scale = next.and_then(|next| scale(&next.word.to_lowercase()));
            if let Some(scale) = scale {
                number.value *= scale;
                to += 1;
            }
            let end = chunks[to - 1].end;
            let mut attached = self.clues(number.unit);
            attached.extend(number.symbol.into_iter().flat_map(|name| self.clues(name)));
            // "EUR 5" says the same as "5 EUR".
            let currency =
                |chunk: &Chunk<'_>| is_currency(chunk.word) && digits(chunk.word).is_none();
            let before = from.checked_sub(1).filter(|_| chunk.before == Gap::Space);
            let before = before.filter(|at| attached.is_empty() && currency(&chunks[*at]));
            if let Some(at) = before {
                attached = self.clues(chunks[at].word);
            }
            numbers.push(Candidate {
                from: before.unwrap_or(from),
                to,
                value: Value::Number(number.value),
                text: (chunk.start, end),
                attached,
                fit: 1.0,
            });
            from = to;
        }
        numbers
    }

    /// Every stretch of the text that looks like the values of the examples.
    fn texts(&self, text: &str, chunks: &[Chunk<'_>]) -> Vec<Candidate> {
        let shape = &self.shape;
        // Without any capitals, a name has none either.
        let casual = !text.contains(char::is_uppercase);
        let mut found = Vec::new();
        let mut add = |from: usize, to: usize, end: usize, fit: f64| {
            let start = chunks[from].start;
            found.push(Candidate {
                from,
                to,
                value: Value::Text(text[start..end].to_owned()),
                text: (start, end),
                attached: Vec::new(),
                fit,
            });
        };
        let is_name = |chunk: &Chunk<'_>| {
            let date = english::DATES.contains(&&*chunk.word.to_lowercase());
            let pronoun = chunk.word.split(['\'', '\u{2019}']).next() == Some("I");
            starts_with_capital(chunk.word) && !has_digit(chunk.word) && !date && !pronoun
        };
        // A capital in the middle of a sentence is part of a name, as in "The Water Club".
        let in_name =
            |chunk: &Chunk<'_>| is_name(chunk) && matches!(chunk.before, Gap::Space | Gap::Colon);
        // A word that can be at the start or end of a value.
        let is_edge = |chunk: &Chunk<'_>| {
            let known = |clue: &Clue| clue.term.is_some() || clue.common;
            in_name(chunk) || !chunk.clues.iter().all(known)
        };
        // A word that rather tells where a value is than that it is part of one.
        let is_clue = |chunk: &Chunk<'_>| {
            let telling = |clue: &Clue| clue.term.is_some() && !clue.common;
            !is_name(chunk) && chunk.clues.iter().any(telling)
        };
        for (from, chunk) in chunks.iter().enumerate() {
            let quote = text[..chunk.start]
                .chars()
                .next_back()
                .and_then(closing_quote);
            if let Some(quote) = quote.filter(|_| shape.words || shape.unknown) {
                if let Some(len) = text[chunk.start..].find(quote) {
                    let end = chunk.start + len;
                    let words = chunks[from..].iter().take_while(|c| c.end <= end).count();
                    if words > 0 {
                        add(from, from + words, end, 1.0);
                        continue;
                    }
                }
            }
            if chunk.word.contains('@') {
                if shape.email || shape.unknown {
                    add(from, from + 1, chunk.end, 1.0);
                }
                continue;
            }
            if has_digit(chunk.word)
                && (shape.code || shape.unknown)
                && (!shape.code || shape.short || !is_short(chunk.word))
            {
                add(from, from + 1, chunk.end, 1.0);
            }
            let lower = shape.lower || (shape.words && casual);
            let capital = is_name(chunk);
            let stands_out = shape.unknown && matches!(chunk.before, Gap::Space | Gap::Colon);
            if !is_edge(chunk)
                || !(if capital {
                    shape.words || stands_out
                } else {
                    lower
                })
            {
                continue;
            }
            let part_of_name = |at: usize| {
                let next = chunks.get(at)?;
                let joined = next.before == Gap::Space;
                (joined && is_name(next) && is_edge(next)).then_some(())
            };
            let half = |at: usize| part_of_name(at).is_some();
            let starts_halfway = capital
                && from > 0
                && chunk.before == Gap::Space
                && is_name(&chunks[from - 1])
                && is_edge(&chunks[from - 1]);
            let mut to = from;
            while let Some(last) = chunks
                .get(to)
                .filter(|c| to == from || c.before == Gap::Space)
            {
                to += 1;
                let len = to - from;
                if len > LONGEST {
                    break;
                }
                let particle = english::NAME_PARTICLES.contains(&last.word);
                if !(is_name(last) || lower || (capital && particle)) {
                    break;
                }
                let short = len <= shape.longest.max(if shape.lower { 4 } else { 1 });
                if !is_edge(last) || !(is_name(last) || lower && short) {
                    continue;
                }
                let particles = chunks[to..]
                    .iter()
                    .take(2)
                    .take_while(|c| {
                        c.before == Gap::Space && english::NAME_PARTICLES.contains(&c.word)
                    })
                    .count();
                let halfway =
                    is_name(last) && (half(to) || (particles > 0 && half(to + particles)));
                let runs_on = chunks[from..to].iter().any(is_clue);
                let doubts = [halfway, starts_halfway, runs_on];
                let doubts = doubts.iter().filter(|doubt| **doubt).count();
                let fit = PARTIAL.powi(doubts as i32);
                add(from, to, last.end, fit);
            }
        }
        found
    }
}

impl Surroundings {
    fn length(before: &Self, after: &Self) -> f64 {
        let features = before.features.iter().chain(&after.features);
        let known: f64 = features.map(|f| f.value * f.value).sum();
        (known + before.unknown + after.unknown)
            .sqrt()
            .max(f64::MIN_POSITIVE)
    }
}

impl Shape {
    fn add(&mut self, value: &str) {
        self.longest = self.longest.max(value.split_whitespace().count());
        if value.is_empty() {
            self.unknown = true;
        } else if value.contains('@') {
            self.email = true;
        } else if has_digit(value) {
            self.code = true;
            self.short |= is_short(value);
        } else {
            self.words = true;
            self.lower |= !value.contains(char::is_uppercase);
        }
    }
}

/// The text with each word that has a better known equal replaced by that.
fn clue_text(text: &str) -> String {
    let mut clues = String::with_capacity(text.len());
    for (start, end) in spans(text) {
        let word = &text[start..end];
        let lower = word.to_lowercase();
        let mut chars = word.chars();
        let name = match (chars.next().and_then(symbol), chars.next()) {
            (Some(name), None) => name,
            _ => &lower,
        };
        let same = english::SAME_CLUES
            .iter()
            .find(|(words, _)| words.contains(&name));
        clues.push_str(same.map_or(word, |(_, clue)| clue));
        clues.push(' ');
    }
    clues
}

/// A number in digits, with what is written against it.
struct Number<'a> {
    value: f64,
    symbol: Option<&'static str>,
    unit: &'a str,
}

impl From<f64> for Number<'_> {
    fn from(value: f64) -> Self {
        Self {
            value,
            symbol: None,
            unit: "",
        }
    }
}

/// Reads "25", "-3.5", "€1,250.00", "12,50", "25kg" and "5k". Not dates, versions or ordinals.
fn digits(word: &str) -> Option<Number<'_>> {
    let (mut symbol, mut negative, mut rest) = (None, false, word);
    while let Some(first) = rest.chars().next().filter(|c| !c.is_ascii_digit()) {
        match (first, self::symbol(first)) {
            ('-', _) if !negative => negative = true,
            ('+' | '#', _) => {}
            (_, Some(name)) if symbol.is_none() => symbol = Some(name),
            _ => return None,
        }
        rest = &rest[first.len_utf8()..];
    }
    let is_part = |c: char| c.is_ascii_digit() || c == '.' || c == ',';
    let (number, unit) = rest.split_at(rest.find(|c| !is_part(c)).unwrap_or(rest.len()));
    // A phone number or a code, not an amount.
    if number.len() > 1 && number.starts_with('0') && number.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let mut value: f64 = decimal(number)?.parse().ok()?;
    let mut unit = match unit.chars().next() {
        Some(first) if unit.chars().count() == 1 => self::symbol(first).unwrap_or(unit),
        _ => unit,
    };
    if matches!(unit, "k" | "K") {
        (value, unit) = (value * 1000.0, "");
    }
    let ordinal = matches!(unit, "st" | "nd" | "rd" | "th");
    if ordinal || !unit.chars().all(char::is_alphabetic) {
        return None;
    }
    let value = if negative { -value } else { value };
    Some(Number {
        value,
        symbol,
        unit,
    })
}

/// The number with only a decimal point. The last mark is that point, unless it groups thousands.
fn decimal(number: &str) -> Option<String> {
    let marks: Vec<char> = number.chars().filter(|c| !c.is_ascii_digit()).collect();
    let mut groups: Vec<&str> = number.split(['.', ',']).collect();
    let last = marks.last().copied();
    let mixed = marks.iter().any(|mark| Some(*mark) != last);
    let thousands = groups.last().is_some_and(|group| group.len() == 3) && groups[0].len() <= 3;
    let grouped = !mixed && (marks.len() > 1 || (last == Some(',') && thousands));
    let fraction = if last.is_some() && !grouped {
        groups.pop()?
    } else {
        ""
    };
    let (first, others) = groups.split_first()?;
    let valid = !first.is_empty()
        && (others.is_empty() || first.len() <= 3)
        && others.iter().all(|group| group.len() == 3)
        && (last.is_none() || grouped || !fraction.is_empty());
    valid.then(|| format!("{}.{fraction}0", groups.concat()))
}

/// Reads "two", "twenty-five" and "two hundred and ten", and tells how many chunks that takes.
fn spelled(chunks: &[Chunk<'_>]) -> Option<(f64, usize)> {
    let (mut value, mut limit, mut len) = (0.0, 100.0, 0);
    let mut at = 0;
    while let Some(chunk) = chunks.get(at) {
        if at > 0 && chunk.before != Gap::Space {
            break;
        }
        let word = chunk.word.to_lowercase();
        if word == "and" && limit == 100.0 && at > 0 && at == len {
            at += 1;
            continue;
        }
        if word == "hundred" && value > 0.0 && value < 10.0 {
            (value, limit) = (value * 100.0, 100.0);
        } else {
            for part in word.split('-') {
                let part = english::NUMBERS.iter().find(|(name, _)| *name == part);
                let Some((_, part)) = part.filter(|(_, part)| *part < limit) else {
                    return (len > 0).then_some((value, len));
                };
                value += part;
                limit = if *part >= 20.0 { 10.0 } else { 0.0 };
            }
        }
        at += 1;
        len = at;
    }
    (len > 0).then_some((value, len))
}

fn scale(word: &str) -> Option<f64> {
    match word {
        "thousand" => Some(1e3),
        "million" => Some(1e6),
        _ => None,
    }
}

/// The name of a symbol that people also write as a word.
fn symbol(c: char) -> Option<&'static str> {
    match c {
        '€' => Some("euro"),
        '$' => Some("dollar"),
        '£' => Some("pound"),
        '%' => Some("percent"),
        _ => None,
    }
}

fn is_currency(word: &str) -> bool {
    let (words, _) = english::SAME_CLUES[0];
    words.contains(&&*word.to_lowercase())
}

fn closing_quote(opening: char) -> Option<char> {
    match opening {
        '"' => Some('"'),
        '\u{201c}' => Some('\u{201d}'),
        _ => None,
    }
}

fn is_short(word: &str) -> bool {
    word.len() <= 2 && word.chars().all(|c| c.is_ascii_digit())
}

fn has_digit(word: &str) -> bool {
    word.contains(|c: char| c.is_ascii_digit())
}

fn starts_with_capital(word: &str) -> bool {
    word.starts_with(char::is_uppercase)
}

/// Where each chunk starts and ends. A mark inside an id, number, address or time does not end it.
fn spans(text: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = 0;
    let mut previous = ' ';
    let mut chars = text.char_indices().peekable();
    let mut push = |start: usize, end: usize| {
        let word = &text[start..end];
        let opens = |c: char| c.is_alphanumeric() || matches!(c, '-' | '+') || symbol(c).is_some();
        let closes = |c: char| c.is_alphanumeric() || symbol(c).is_some();
        let from = word.find(opens).map(|at| start + at);
        let last = word.char_indices().rfind(|(_, c)| closes(*c));
        if let (Some(from), Some((at, c))) = (from, last) {
            let to = start + at + c.len_utf8();
            if from < to {
                spans.push((from, to));
            }
        }
    };
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map_or(' ', |(_, next)| *next);
        let splits = match c {
            '=' | '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\u{201c}' | '\u{201d}' => true,
            ';' => true,
            ',' => !(previous.is_ascii_digit() && next.is_ascii_digit()),
            ':' => (previous.is_alphabetic() || !next.is_ascii_digit()) && next != '/',
            c => c.is_whitespace(),
        };
        if splits {
            push(start, at);
            start = at + c.len_utf8();
        }
        previous = c;
    }
    push(start, text.len());
    spans
}

fn gap(previous: &str, gap: &str) -> Gap {
    let ends = gap
        .find(['.', '!', '?'])
        .is_some_and(|mark| gap[mark..].contains(char::is_whitespace));
    let short = english::ABBREVIATIONS.contains(&&*previous.to_lowercase());
    if ends && !(short && gap.starts_with('.')) {
        Gap::Stop
    } else if gap.contains([':', '=']) {
        Gap::Colon
    } else if gap.contains([',', ';', '\n', '(', ')', '[', ']']) {
        Gap::Break
    } else {
        Gap::Space
    }
}
