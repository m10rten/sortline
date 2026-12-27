//! Questions about a message, each with a classifier of its own.

use std::{collections::HashSet, fmt};

use crate::{
    Classifier, DEFAULT_THRESHOLD, Error, Intent, clash, english, outcome,
    subject::Kind,
    text::{Analyzer, Token, clauses, without_quotes},
};

/// The labels that a question chooses from.
#[derive(Clone, Debug)]
pub struct QuestionConfig {
    /// Every possible answer, with examples of messages that it fits.
    pub labels: Vec<(String, Intent)>,
    /// The confidence a label needs, from 0 to 1.
    pub threshold: f64,
    /// Gives no label when more than one reaches the threshold, for labels that contradict each
    /// other, such as "yes" and "no".
    pub exclusive: bool,
    /// Words or phrases that tell what the question is about, such as "invoice". With these, only
    /// what a message says about them counts.
    pub clues: Vec<String>,
    /// Extra groups of words or phrases that mean the same.
    pub synonyms: Vec<Vec<String>>,
}

impl Default for QuestionConfig {
    fn default() -> Self {
        Self {
            labels: Vec::new(),
            threshold: DEFAULT_THRESHOLD,
            exclusive: false,
            clues: Vec::new(),
            synonyms: Vec::new(),
        }
    }
}

/// Why a question could not be created.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum QuestionError {
    /// There are no labels.
    NoLabels,
    /// A label has no name.
    EmptyLabel,
    /// Two labels have this name.
    DuplicateLabel(String),
    /// This label has no examples.
    NoExamples(String),
    /// A phrase of this label has no words, such as "user says".
    EmptyPhrase {
        /// Name of the label.
        label: String,
        /// The phrase as given.
        phrase: String,
    },
    /// This clue has no words.
    EmptyClue(String),
    /// The threshold is not between 0 and 1.
    InvalidThreshold,
    /// Labels that overlap. All of them.
    Clashes(Vec<LabelClash>),
}

/// Two labels that fit the same message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelClash {
    /// Names of the labels, in declaration order.
    pub labels: (String, String),
    /// An example phrase that both match.
    pub example: String,
}

impl fmt::Display for QuestionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoLabels => write!(f, "A question needs at least one label."),
            Self::EmptyLabel => write!(f, "A label needs a name."),
            Self::DuplicateLabel(label) => write!(f, "Label {label:?} is used twice."),
            Self::NoExamples(label) => write!(f, "Label {label:?} has no examples."),
            Self::EmptyPhrase { label, phrase } => {
                write!(f, "Label {label:?} has a phrase without words: {phrase:?}.")
            }
            Self::EmptyClue(clue) => write!(f, "Clue {clue:?} has no words."),
            Self::InvalidThreshold => write!(f, "The threshold must be between 0 and 1."),
            Self::Clashes(clashes) => {
                let lines: Vec<String> = clashes.iter().map(ToString::to_string).collect();
                write!(f, "{}", lines.join("\n"))
            }
        }
    }
}

impl fmt::Display for LabelClash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            labels: (a, b),
            example,
        } = self;
        write!(f, "Labels {a:?} and {b:?} clash: both match {example:?}.")
    }
}

impl std::error::Error for QuestionError {}

/// The label that fits a message, and how every label scored.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer<'a> {
    /// The label with the highest score, or `None` when no label reaches the threshold, or more than one
    /// of an exclusive question.
    pub label: Option<&'a str>,
    /// The score of the label, or 0 without one.
    pub confidence: f64,
    /// Every label, highest score first.
    pub scores: Vec<Score<'a>>,
}

/// How one label scored.
#[derive(Clone, Debug, PartialEq)]
pub struct Score<'a> {
    /// Name of the label.
    pub label: &'a str,
    /// Its score, from 0 to 1.
    pub confidence: f64,
    /// The words that speak for the label, strongest first.
    pub terms: Vec<String>,
}

/// A stretch of a message about one label.
#[derive(Clone, Debug, PartialEq)]
pub struct Part<'a> {
    /// The words as written.
    pub text: String,
    /// What [`Question::classify`] answers for this text.
    pub answer: Answer<'a>,
}

/// Tells which one of its labels fits a message.
///
/// All learning happens in the constructor. Afterwards it is immutable and can be shared
/// between threads.
///
/// ```
/// use sortline::{Intent, Question, QuestionConfig};
///
/// let needs_info = Question::new(QuestionConfig {
///     labels: vec![
///         ("yes".into(), Intent::new(["what do you need from me", "which details are missing"])),
///         ("no".into(), Intent::new(["here is my order number", "I have attached the invoice"])),
///     ],
///     ..QuestionConfig::default()
/// })?;
///
/// assert_eq!(needs_info.classify("which details do you need").label, Some("yes"));
/// assert_eq!(needs_info.classify("hello").label, None);
/// # Ok::<(), sortline::QuestionError>(())
/// ```
#[derive(Debug)]
pub struct Question {
    classifier: Classifier,
    labels: Vec<String>,
    threshold: f64,
    exclusive: bool,
    /// The words of each clue.
    clues: Vec<Vec<Token>>,
}

impl Question {
    /// Checks the labels and learns their examples.
    ///
    /// # Errors
    ///
    /// When a label is incomplete, or when labels clash.
    pub fn new(config: QuestionConfig) -> Result<Self, QuestionError> {
        let threshold = config.threshold;
        if config.labels.is_empty() {
            return Err(QuestionError::NoLabels);
        }
        if !(0.0..=1.0).contains(&threshold) {
            return Err(QuestionError::InvalidThreshold);
        }
        let (labels, mut intents): (Vec<String>, Vec<Intent>) = config.labels.into_iter().unzip();
        let mut names = HashSet::new();
        for label in &labels {
            if label.is_empty() {
                return Err(QuestionError::EmptyLabel);
            }
            if !names.insert(label) {
                return Err(QuestionError::DuplicateLabel(label.clone()));
            }
        }
        let mut analyzer = Analyzer::new(&config.synonyms);
        if let ([yes, no], true) = (&mut intents[..], config.exclusive) {
            outcome::extend(&analyzer, yes, no);
            if !yes.built_in.is_empty() {
                let own: HashSet<String> = config
                    .synonyms
                    .iter()
                    .flatten()
                    .map(|s| s.to_lowercase())
                    .collect();
                for phrase in english::FAILED_BEFORE {
                    if !own.contains(*phrase) {
                        analyzer.forget(phrase);
                    }
                }
            }
        }
        let classifier =
            Classifier::with_analyzer(&intents, analyzer.into()).map_err(|error| match error {
                Error::NoExamples(index) => QuestionError::NoExamples(labels[index].clone()),
                Error::EmptyPhrase { intent, phrase } => QuestionError::EmptyPhrase {
                    label: labels[intent].clone(),
                    phrase,
                },
            })?;
        let mut clues = Vec::new();
        for clue in config.clues {
            let mut words = classifier.analyzer.words(&clue);
            if words.iter().any(|word| !word.common) {
                words.retain(|word| !word.common);
            }
            if words.is_empty() {
                return Err(QuestionError::EmptyClue(clue));
            }
            clues.push(words);
        }
        let shared_example = clash::shared_example(&intents, &classifier);
        let mut clashes = Vec::new();
        for b in 0..labels.len() {
            for a in 0..b {
                if let Some(example) = shared_example((a, threshold), (b, threshold)) {
                    clashes.push(LabelClash {
                        labels: (labels[a].clone(), labels[b].clone()),
                        example: example.to_owned(),
                    });
                }
            }
        }
        if !clashes.is_empty() {
            return Err(QuestionError::Clashes(clashes));
        }
        drop(shared_example);
        Ok(Self {
            classifier,
            labels,
            threshold,
            exclusive: config.exclusive,
            clues,
        })
    }

    /// Cuts a message where it goes on to another label, for a message about more than one thing.
    ///
    /// A sentence that fits no label belongs to the part before it. In front of the first label, it
    /// is a part without one.
    #[must_use]
    pub fn split(&self, message: &str) -> Vec<Part<'_>> {
        let own = without_quotes(message);
        let label = |text: &str| self.classify(text).label;
        let mut parts: Vec<(Option<&str>, String)> = Vec::new();
        for clauses in clauses(&own) {
            let mut pieces: Vec<_> = clauses.iter().map(|text| (label(text), *text)).collect();
            let sentence = clauses.concat();
            if pieces.iter().all(|(label, _)| label.is_none()) {
                pieces = vec![(label(&sentence), &sentence)];
            }
            for (label, text) in pieces {
                match parts.last_mut() {
                    Some((current, part)) if label.is_none() || label == *current => {
                        part.push_str(text);
                    }
                    _ => parts.push((label, text.to_owned())),
                }
            }
        }
        let parts = parts.into_iter().map(|(_, text)| Part {
            answer: self.classify(&text),
            text: text.trim().to_owned(),
        });
        parts.collect()
    }

    /// The label that fits the message best, if any reaches the threshold.
    ///
    /// With clues, it reads the sentences that have one. When these fit no label, it also reads the
    /// sentence after each, unless that names something else: "About the invoice. It is solved."
    #[must_use]
    pub fn classify(&self, message: &str) -> Answer<'_> {
        if self.clues.is_empty() {
            return self.answer(message);
        }
        let own = without_quotes(message);
        let clauses = clauses(&own).concat();
        let has_clue: Vec<bool> = clauses.iter().map(|text| self.has_clue(text)).collect();
        let read = |reads: &dyn Fn(usize) -> bool| {
            let clauses = clauses.iter().enumerate();
            let text: String = clauses
                .filter(|(i, _)| reads(*i))
                .map(|(_, c)| *c)
                .collect();
            self.answer(&text)
        };
        let answer = read(&|i| has_clue[i]);
        if answer.scores[0].confidence >= self.threshold {
            return answer;
        }
        let goes_on: Vec<bool> = clauses.iter().map(|text| !self.names_other(text)).collect();
        read(&|i| has_clue[i] || (i > 0 && has_clue[i - 1] && goes_on[i]))
    }

    /// Whether a sentence starts with something that no label is about: "but the printer jams".
    fn names_other(&self, text: &str) -> bool {
        let text = self.classifier.analyzer.message(text);
        let kind = |word: &String| english::part_of_speech(word);
        let first = text.words.iter().take_while(|w| kind(w) == Kind::Joint);
        let first = first.count();
        let token = text.tokens.iter().find(|token| token.words.0 == first);
        first > 0
            && text.words.get(first).is_some_and(|w| kind(w) == Kind::Name)
            && token.is_some_and(|token| !self.classifier.model.knows(token))
    }

    fn has_clue(&self, text: &str) -> bool {
        let words = self.classifier.analyzer.words(text);
        self.clues.iter().any(|clue| {
            let mut clue = clue.iter();
            clue.all(|part| words.iter().any(|word| word.term == part.term))
        })
    }

    fn answer(&self, message: &str) -> Answer<'_> {
        let text = self.classifier.analyzer.message(message);
        let result = self.classifier.score(&text);
        let mut scores: Vec<Score<'_>> = self
            .labels
            .iter()
            .zip(&result.confidence)
            .enumerate()
            .map(|(index, (label, &confidence))| Score {
                label,
                confidence,
                terms: if confidence > 0.0 {
                    self.classifier.terms(&text, &result, index)
                } else {
                    Vec::new()
                },
            })
            .collect();
        scores.sort_by(|a, b| b.confidence.total_cmp(&a.confidence));
        let fits = |score: &&Score<'_>| score.confidence >= self.threshold;
        let contradicts = self.exclusive && scores.get(1).filter(fits).is_some();
        let best = scores.first().filter(fits).filter(|_| !contradicts);
        Answer {
            label: best.map(|score| score.label),
            confidence: best.map_or(0.0, |score| score.confidence),
            scores,
        }
    }
}
