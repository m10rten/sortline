//! Language-based intent classification, without LLMs or embeddings.
//!
//! ```
//! use sortline::{Config, Input, Intent, Route, Router, field};
//!
//! let router = Router::new(Config {
//!     routes: vec![
//!         Route::new("greeting").when(Intent::new(["user says hello", "good morning"])),
//!         Route::new("refund").when(Intent::new(["I want a refund", "give me my money back"])),
//!         Route::new("error").when(field("level").eq("error")).routes([
//!             Route::new("user").when(Intent::new(["wrong password", "invalid email"])),
//!             Route::new("system").when(Intent::new(["out of memory", "disk full"])),
//!         ]),
//!     ],
//!     fallback: Some("human".into()),
//!     ..Config::default()
//! })?;
//!
//! let decision = router.route(&"can i get my money back please".into());
//! assert_eq!(decision.route, Some("refund"));
//!
//! let line = Input::new("java.lang.OutOfMemoryError").with("level", "error");
//! assert_eq!(router.route(&line).route, Some("error.system"));
//! # Ok::<(), sortline::ConfigError>(())
//! ```
//!
//! A [`Router`] decides where a message goes. A [`Question`] tells one fact about it.
//! An [`Extractor`] takes a value out of it, such as an amount. [`Subjects`] finds everything it
//! says the same about, such as all that is broken.

mod clash;
mod condition;
mod english;
mod extract;
mod model;
mod outcome;
mod question;
mod router;
mod stem;
mod subject;
mod text;
mod thesaurus;
mod typo;

use std::{collections::HashMap, fmt, ops::Range, sync::Arc};

pub use crate::{
    clash::Clash,
    condition::{Condition, Field, Input, Value, and, field, not, or},
    extract::{Extracted, Extractor, ExtractorConfig, ExtractorError, ValueKind},
    question::{Answer, LabelClash, Part, Question, QuestionConfig, QuestionError, Score},
    router::{Candidate, Config, ConfigError, Decision, Evidence, Route, Router},
    subject::{Subject, Subjects, SubjectsConfig, SubjectsError},
};
use crate::{
    model::{Feature, Model, Phrase},
    text::{Analyzer, Text, normalized},
};

/// The confidence from which a message is taken to express an intent, unless you choose another.
///
/// Measured on CLINC150 as the balance between routing messages and stopping unrelated ones.
pub const DEFAULT_THRESHOLD: f64 = 0.5;

/// A meaning to recognise, described by example phrases.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Intent {
    examples: Vec<String>,
    unlike: Vec<String>,
    /// What the engine knows to express it as well.
    built_in: &'static [&'static str],
}

impl Intent {
    /// An intent with phrases that express it.
    pub fn new<S: Into<String>>(examples: impl IntoIterator<Item = S>) -> Self {
        Self {
            examples: examples.into_iter().map(Into::into).collect(),
            unlike: Vec::new(),
            built_in: &[],
        }
    }

    /// Adds phrases that look similar but mean something else.
    #[must_use]
    pub fn unlike<S: Into<String>>(mut self, phrases: impl IntoIterator<Item = S>) -> Self {
        self.unlike.extend(phrases.into_iter().map(Into::into));
        self
    }

    /// Requires this confidence to match, instead of the threshold of its route or router.
    pub fn threshold(self, threshold: f64) -> Condition {
        Condition::intent(self, Some(threshold))
    }
}

/// Why a classifier could not be created.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The intent at this index has no examples.
    NoExamples(usize),
    /// A phrase has no words left after normalisation, such as "user says".
    EmptyPhrase {
        /// Index of the intent.
        intent: usize,
        /// The phrase as given.
        phrase: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoExamples(intent) => write!(f, "intent {intent} has no examples"),
            Self::EmptyPhrase { intent, phrase } => {
                write!(f, "intent {intent} has a phrase without words: {phrase:?}")
            }
        }
    }
}

impl std::error::Error for Error {}

/// What a phrase from the configuration literally says about an intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Known {
    Example(usize),
    Unlike(usize),
}

/// A text's confidence per intent, and the passage that led to it.
pub(crate) struct Scores {
    pub confidence: Vec<f64>,
    passages: Vec<Passage>,
    /// Per intent: index of its best passage.
    best: Vec<usize>,
}

/// One or more sentences in a row.
struct Passage {
    tokens: Range<usize>,
    features: Vec<Feature>,
}

/// Scores messages against a fixed set of intents.
///
/// All learning happens in the constructor. Afterwards it is immutable and can be shared
/// between threads.
#[derive(Debug)]
pub struct Classifier {
    analyzer: Arc<Analyzer>,
    model: Model,
    known: HashMap<String, Vec<Known>>,
    intents: usize,
    /// Sentences in the longest example, or 2 if that is more.
    longest: usize,
}

impl Classifier {
    /// Learns the intents, using the built-in English synonyms.
    ///
    /// # Errors
    ///
    /// When an intent has no examples or a phrase has no words.
    pub fn new(intents: &[Intent]) -> Result<Self, Error> {
        Self::with_synonyms::<&str>(intents, &[])
    }

    /// Like [`Classifier::new`], with extra groups of words or phrases that mean the same.
    ///
    /// # Errors
    ///
    /// When an intent has no examples or a phrase has no words.
    pub fn with_synonyms<S: AsRef<str>>(
        intents: &[Intent],
        synonyms: &[Vec<S>],
    ) -> Result<Self, Error> {
        Self::with_analyzer(intents, Arc::new(Analyzer::new(synonyms)))
    }

    pub(crate) fn with_analyzer(
        intents: &[Intent],
        analyzer: Arc<Analyzer>,
    ) -> Result<Self, Error> {
        let mut known: HashMap<String, Vec<Known>> = HashMap::new();
        let (mut examples, mut unlike) = (Vec::<Phrase>::new(), Vec::<Phrase>::new());
        for (index, intent) in intents.iter().enumerate() {
            if intent.examples.is_empty() {
                return Err(Error::NoExamples(index));
            }
            let analyse = |phrase: &String| {
                let text = analyzer.example(phrase);
                if text.tokens.is_empty() {
                    return Err(Error::EmptyPhrase {
                        intent: index,
                        phrase: phrase.clone(),
                    });
                }
                Ok(text)
            };
            for phrase in &intent.examples {
                let text = analyse(phrase)?;
                let normalized = text.normalized();
                // What reads as a description can be the message itself: "client requests timed out".
                let literal = analyzer.message(phrase).normalized();
                if literal != normalized {
                    known
                        .entry(literal)
                        .or_default()
                        .push(Known::Example(index));
                }
                known
                    .entry(normalized)
                    .or_default()
                    .push(Known::Example(index));
                examples.push(Phrase {
                    text,
                    intent: index,
                    example: true,
                    given: true,
                });
            }
            for phrase in intent.built_in {
                examples.push(Phrase {
                    text: analyzer.message(phrase),
                    intent: index,
                    example: true,
                    given: false,
                });
            }
            for phrase in &intent.unlike {
                let text = analyse(phrase)?;
                known
                    .entry(text.normalized())
                    .or_default()
                    .push(Known::Unlike(index));
                unlike.push(Phrase {
                    text,
                    intent: index,
                    example: false,
                    given: true,
                });
            }
        }
        // A counter-example that is another intent's example already counts against this one.
        unlike.retain(|phrase| {
            let known = &known[&phrase.text.normalized()];
            !known.iter().any(|known| matches!(known, Known::Example(_)))
        });
        examples.append(&mut unlike);
        let longest = examples.iter().map(|phrase| phrase.text.sentences().len());
        let longest = longest.max().map_or(2, |longest| longest.max(2));
        let model = Model::train(&examples, intents.len());
        Ok(Self {
            analyzer,
            model,
            known,
            intents: intents.len(),
            longest,
        })
    }

    /// The confidence per intent, from 0 to 1, in the order the intents were given.
    ///
    /// Intents are scored separately, so the values do not add up to 1.
    #[must_use]
    pub fn classify(&self, message: &str) -> Vec<f64> {
        self.score(&self.analyzer.message(message)).confidence
    }

    /// Scores every pair of neighbouring sentences and keeps the best per intent. Taken as a whole,
    /// a long text has loose words for any intent, and hides the sentence that has one.
    pub(crate) fn score(&self, text: &Text) -> Scores {
        let sentences = text.sentences();
        let mut sizes = [2, self.longest]
            .map(|size| size.min(sentences.len()))
            .to_vec();
        sizes.dedup();
        let mut scores = Scores {
            confidence: vec![0.0; self.intents],
            passages: Vec::new(),
            best: vec![0; self.intents],
        };
        for passage in sizes.iter().flat_map(|size| sentences.windows(*size)) {
            let tokens = passage[0].start..passage[passage.len() - 1].end;
            let features = self.model.features(&text.tokens[tokens.clone()]);
            let mut confidence = self.model.scores(&features);
            self.apply_known(&normalized(&text.tokens[tokens.clone()]), &mut confidence);
            for (intent, value) in confidence.into_iter().enumerate() {
                if value > scores.confidence[intent] {
                    scores.confidence[intent] = value.min(1.0);
                    scores.best[intent] = scores.passages.len();
                }
            }
            scores.passages.push(Passage { tokens, features });
        }
        self.apply_known(&text.normalized(), &mut scores.confidence);
        scores
    }

    /// A text that equals a phrase from the configuration is certain.
    fn apply_known(&self, normalized: &str, confidence: &mut [f64]) {
        for known in self.known.get(normalized).into_iter().flatten() {
            match *known {
                Known::Example(intent) => confidence[intent] = 1.0,
                Known::Unlike(intent) => confidence[intent] = 0.0,
            }
        }
    }

    /// Whether the text says the same as one of the intent's examples.
    pub(crate) fn is_example(&self, text: &Text, intent: usize) -> bool {
        self.known
            .get(&text.normalized())
            .is_some_and(|known| known.contains(&Known::Example(intent)))
    }

    /// The words of the message that speak for an intent, strongest first.
    #[must_use]
    pub fn explain(&self, message: &str, intent: usize) -> Vec<String> {
        let text = self.analyzer.message(message);
        self.terms(&text, &self.score(&text), intent)
    }

    pub(crate) fn terms(&self, text: &Text, scores: &Scores, intent: usize) -> Vec<String> {
        let Passage { tokens, features } = &scores.passages[scores.best[intent]];
        let tokens = &text.tokens[tokens.clone()];
        let mut terms: Vec<(f64, String)> = self
            .model
            .contributions(features, tokens.len(), intent)
            .into_iter()
            .zip(tokens)
            .filter(|(value, _)| *value > 0.0)
            .map(|(value, token)| {
                let (first, last) = token.words;
                (value, text.words[first..=last].join(" "))
            })
            .collect();
        terms.sort_by(|a, b| b.0.total_cmp(&a.0));
        terms.into_iter().map(|(_, words)| words).collect()
    }
}
