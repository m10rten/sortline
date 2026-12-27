//! Questions about a message, each with a classifier of its own.

use std::{collections::HashSet, fmt};

use crate::{
    Classifier, DEFAULT_THRESHOLD, Error, Intent, clash,
    text::{clauses, without_quotes},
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
    /// Extra groups of words or phrases that mean the same.
    pub synonyms: Vec<Vec<String>>,
}

impl Default for QuestionConfig {
    fn default() -> Self {
        Self {
            labels: Vec::new(),
            threshold: DEFAULT_THRESHOLD,
            exclusive: false,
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
        let (labels, intents): (Vec<String>, Vec<Intent>) = config.labels.into_iter().unzip();
        let mut names = HashSet::new();
        for label in &labels {
            if label.is_empty() {
                return Err(QuestionError::EmptyLabel);
            }
            if !names.insert(label) {
                return Err(QuestionError::DuplicateLabel(label.clone()));
            }
        }
        let classifier =
            Classifier::with_synonyms(&intents, &config.synonyms).map_err(|error| match error {
                Error::NoExamples(index) => QuestionError::NoExamples(labels[index].clone()),
                Error::EmptyPhrase { intent, phrase } => QuestionError::EmptyPhrase {
                    label: labels[intent].clone(),
                    phrase,
                },
            })?;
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
    #[must_use]
    pub fn classify(&self, message: &str) -> Answer<'_> {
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
