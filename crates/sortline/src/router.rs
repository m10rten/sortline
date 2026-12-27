//! Routes inputs through levels of conditions, each with a classifier of its own.

use std::{collections::HashSet, fmt, sync::Arc};

use crate::{
    Clash, Classifier, Condition, DEFAULT_THRESHOLD, Error, Input, Intent, Scores,
    clash::{self, Claim},
    condition::{Node, Rule},
    text::{Analyzer, Text},
};

/// How many examples an intent shows in evidence.
const SHOWN_EXAMPLES: usize = 3;

/// Intents overlap when one in this many examples of one matches the other. A single example
/// among many says little, and would make every added example a risk.
const CLASH_SHARE: usize = 10;

/// A named destination, with the condition that leads to it.
#[derive(Clone, Debug)]
pub struct Route {
    name: String,
    when: Option<Condition>,
    priority: f64,
    threshold: Option<f64>,
    routes: Vec<Route>,
}

impl Route {
    /// A route. It needs [`when`](Self::when), [`routes`](Self::routes), or both.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            when: None,
            priority: 0.0,
            threshold: None,
            routes: Vec::new(),
        }
    }

    /// Sets when an input takes this route.
    ///
    /// Without it, the route learns from the examples of its subroutes.
    #[must_use]
    pub fn when(mut self, condition: impl Into<Condition>) -> Self {
        self.when = Some(condition.into());
        self
    }

    /// Wins over matching siblings with a lower priority. The default is 0.
    #[must_use]
    pub fn priority(mut self, priority: impl Into<f64>) -> Self {
        self.priority = priority.into();
        self
    }

    /// The confidence that intents of this route need to match, instead of the router's threshold.
    ///
    /// It does not apply to subroutes, nor to an intent with a threshold of its own.
    #[must_use]
    pub fn threshold(mut self, threshold: f64) -> Self {
        self.threshold = Some(threshold);
        self
    }

    /// Adds subroutes, to choose from once an input takes this route.
    #[must_use]
    pub fn routes(mut self, routes: impl IntoIterator<Item = Route>) -> Self {
        self.routes.extend(routes);
        self
    }
}

/// What a [`Router`] is made of.
#[derive(Clone, Debug)]
pub struct Config {
    /// At least one route.
    pub routes: Vec<Route>,
    /// The name to return when no route matches.
    pub fallback: Option<String>,
    /// The confidence an intent needs to match.
    pub threshold: f64,
    /// Groups of words or phrases that mean the same, added to the built-in ones.
    pub synonyms: Vec<Vec<String>>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            routes: Vec::new(),
            fallback: None,
            threshold: DEFAULT_THRESHOLD,
            synonyms: Vec::new(),
        }
    }
}

/// Why a router could not be created. Routes are given by full name, such as `error.user`.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum ConfigError {
    /// There are no routes.
    NoRoutes,
    /// A name is empty or contains a dot.
    InvalidName(String),
    /// Two siblings, or a route and the fallback, have this name.
    DuplicateName(String),
    /// The route has no condition, and no subroutes with examples to learn from.
    NoCondition(String),
    /// An `and`, an `or`, a list of values or an intent of this route is empty.
    Empty(String),
    /// A phrase of this route has no words, such as "user says".
    EmptyPhrase {
        /// Full name of the route.
        route: String,
        /// The phrase as given.
        phrase: String,
    },
    /// A threshold is not between 0 and 1. The route is missing for the router's own.
    InvalidThreshold(Option<String>),
    /// The priority of this route is not a finite number.
    InvalidPriority(String),
    /// Routes that overlap or can never win. All of them, on every level.
    Clashes(Vec<Clash>),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoRoutes => write!(f, "A router needs at least one route."),
            Self::InvalidName(name) => {
                write!(f, "Route name {name:?} is empty or contains a dot.")
            }
            Self::DuplicateName(name) => write!(f, "Route name {name:?} is used twice."),
            Self::NoCondition(route) => write!(
                f,
                "Route {route:?} needs a condition, or subroutes that all have an intent to learn from."
            ),
            Self::Empty(route) => write!(
                f,
                "Route {route:?} has an intent without examples, or an empty list of conditions or values."
            ),
            Self::EmptyPhrase { route, phrase } => {
                write!(f, "Route {route:?} has a phrase without words: {phrase:?}.")
            }
            Self::InvalidThreshold(None) => write!(f, "The threshold must be between 0 and 1."),
            Self::InvalidThreshold(Some(route)) => {
                write!(f, "A threshold of route {route:?} must be between 0 and 1.")
            }
            Self::InvalidPriority(route) => {
                write!(
                    f,
                    "The priority of route {route:?} must be a finite number."
                )
            }
            Self::Clashes(clashes) => {
                let lines: Vec<String> = clashes.iter().map(ToString::to_string).collect();
                write!(f, "{}", lines.join("\n"))
            }
        }
    }
}

impl std::error::Error for ConfigError {}

/// Where an input goes, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Decision<'a> {
    /// Whether a route matched. If not, `route` is the fallback.
    pub matched: bool,
    /// Full name of the deepest matching route, such as `error.user`, or the fallback.
    pub route: Option<&'a str>,
    /// The lowest confidence on the way to the route, or 0 for the fallback.
    pub confidence: f64,
    /// The routes of every level that was looked at, level by level. Within a level the matched
    /// ones come first, in winning order, then the others by confidence.
    pub candidates: Vec<Candidate<'a>>,
}

/// How one route scored.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate<'a> {
    /// Full name of the route.
    pub route: &'a str,
    /// Whether its own condition matched.
    pub matched: bool,
    /// The confidence of its own condition.
    pub confidence: f64,
    /// Its intents and field checks, in declaration order.
    pub evidence: Vec<Evidence<'a>>,
}

/// How one intent or field check scored.
#[derive(Clone, Debug, PartialEq)]
pub struct Evidence<'a> {
    /// A description for logs.
    pub condition: &'a str,
    /// Whether it matched.
    pub matched: bool,
    /// The score of an intent. For a field check 1 or 0.
    pub confidence: f64,
    /// The words that speak for an intent, strongest first.
    pub terms: Vec<String>,
}

/// Decides which route an input takes.
///
/// All learning happens in the constructor. Afterwards it is immutable and can be shared
/// between threads.
#[derive(Debug)]
pub struct Router {
    level: Level,
    fallback: Option<String>,
    analyzer: Arc<Analyzer>,
}

/// Sibling routes. Their intents compete in one classifier.
#[derive(Debug)]
struct Level {
    /// `None` when no route has an intent.
    classifier: Option<Classifier>,
    routes: Vec<Compiled>,
}

#[derive(Debug)]
struct Compiled {
    name: String,
    check: Check,
    priority: f64,
    level: Option<Level>,
}

/// A condition, with its intents replaced by their index in the level's classifier.
#[derive(Debug)]
pub(crate) enum Check {
    Intent {
        index: usize,
        threshold: f64,
        label: String,
    },
    Rule(Rule),
    And(Vec<Check>),
    Or(Vec<Check>),
    Not(Box<Check>),
}

impl Router {
    /// Checks the routes and learns their intents.
    ///
    /// # Errors
    ///
    /// When a route is incomplete, or when routes clash.
    pub fn new(config: Config) -> Result<Self, ConfigError> {
        if config.routes.is_empty() {
            return Err(ConfigError::NoRoutes);
        }
        if !(0.0..=1.0).contains(&config.threshold) {
            return Err(ConfigError::InvalidThreshold(None));
        }
        let fallback = config.fallback;
        if let Some(name) = &fallback {
            check_name(
                name,
                &mut config.routes.iter().map(|r| r.name.as_str()).collect(),
            )?;
        }
        let analyzer = Arc::new(Analyzer::new(&config.synonyms));
        let mut compiler = Compiler {
            analyzer: &analyzer,
            threshold: config.threshold,
            clashes: Vec::new(),
        };
        let level = compiler.level(config.routes, "")?;
        if !compiler.clashes.is_empty() {
            return Err(ConfigError::Clashes(compiler.clashes));
        }
        Ok(Self {
            level,
            fallback,
            analyzer,
        })
    }

    /// Picks the best route, then the best of its subroutes, and so on.
    ///
    /// It stops at a route of which no subroute matches.
    #[must_use]
    pub fn route(&self, input: &Input) -> Decision<'_> {
        let text = self.analyzer.message(input.text());
        let mut decision = Decision {
            matched: false,
            route: self.fallback.as_deref(),
            confidence: 0.0,
            candidates: Vec::new(),
        };
        let mut next = Some(&self.level);
        while let Some(level) = next {
            let candidates = level.evaluate(input, &text);
            next = None;
            if let Some((route, best)) = candidates.first().filter(|(_, best)| best.matched) {
                decision.confidence = if decision.matched {
                    best.confidence.min(decision.confidence)
                } else {
                    best.confidence
                };
                decision.matched = true;
                decision.route = Some(best.route);
                next = route.level.as_ref();
            }
            let candidates = candidates.into_iter().map(|(_, candidate)| candidate);
            decision.candidates.extend(candidates);
        }
        decision
    }
}

impl Level {
    /// All routes with their score, the winner first.
    fn evaluate(&self, input: &Input, text: &Text) -> Vec<(&Compiled, Candidate<'_>)> {
        let evaluation = Evaluation {
            input,
            text,
            intents: self.classifier.as_ref().map(|c| (c, c.score(text))),
        };
        let mut candidates: Vec<(&Compiled, Candidate<'_>)> = self
            .routes
            .iter()
            .map(|route| {
                let mut evidence = Vec::new();
                let (matched, confidence) = evaluation.check(&route.check, &mut evidence);
                let candidate = Candidate {
                    route: &route.name,
                    matched,
                    confidence,
                    evidence,
                };
                (route, candidate)
            })
            .collect();
        candidates.sort_by(|(a, x), (b, y)| {
            let by_priority = if x.matched && y.matched {
                b.priority.total_cmp(&a.priority)
            } else {
                y.matched.cmp(&x.matched)
            };
            by_priority.then(y.confidence.total_cmp(&x.confidence))
        });
        candidates
    }
}

/// One input against one level.
struct Evaluation<'i, 'l> {
    input: &'i Input,
    text: &'i Text,
    intents: Option<(&'l Classifier, Scores)>,
}

impl Evaluation<'_, '_> {
    /// Whether the check matches and how confident that is. Adds what it saw to the evidence.
    fn check<'a>(&self, check: &'a Check, evidence: &mut Vec<Evidence<'a>>) -> (bool, f64) {
        let mut all = |checks: &'a [Check]| -> Vec<(bool, f64)> {
            checks.iter().map(|c| self.check(c, evidence)).collect()
        };
        match check {
            Check::And(checks) => {
                let results = all(checks);
                let matched = results.iter().all(|(matched, _)| *matched);
                let lowest = results
                    .iter()
                    .filter(|(one, _)| matched || !one)
                    .fold(1.0, |lowest: f64, (_, confidence)| lowest.min(*confidence));
                (matched, lowest)
            }
            Check::Or(checks) => {
                let results = all(checks);
                let matched = results.iter().any(|(matched, _)| *matched);
                let highest = results
                    .iter()
                    .filter(|(one, _)| *one || !matched)
                    .fold(0.0, |highest: f64, (_, confidence)| {
                        highest.max(*confidence)
                    });
                (matched, highest)
            }
            Check::Not(inner) => {
                let (matched, confidence) = self.check(inner, evidence);
                (!matched, 1.0 - confidence)
            }
            Check::Rule(rule) => {
                let matched = rule.matches(self.input);
                let confidence = f64::from(u8::from(matched));
                evidence.push(Evidence {
                    condition: &rule.label,
                    matched,
                    confidence,
                    terms: Vec::new(),
                });
                (matched, confidence)
            }
            Check::Intent {
                index,
                threshold,
                label,
            } => {
                let (confidence, terms) = self.intents.as_ref().map_or_else(
                    || (0.0, Vec::new()),
                    |(classifier, scores)| {
                        let confidence = scores.confidence[*index];
                        let terms = if confidence > 0.0 {
                            classifier.terms(self.text, &scores.features, *index)
                        } else {
                            Vec::new()
                        };
                        (confidence, terms)
                    },
                );
                let matched = confidence >= *threshold;
                evidence.push(Evidence {
                    condition: label,
                    matched,
                    confidence,
                    terms,
                });
                (matched, confidence)
            }
        }
    }
}

fn check_name<'a>(name: &'a str, taken: &mut HashSet<&'a str>) -> Result<(), ConfigError> {
    if name.is_empty() || name.contains('.') {
        return Err(ConfigError::InvalidName(name.to_owned()));
    }
    if !taken.insert(name) {
        return Err(ConfigError::DuplicateName(name.to_owned()));
    }
    Ok(())
}

/// Turns configuration into levels, and gathers clashes on the way.
struct Compiler<'a> {
    analyzer: &'a Arc<Analyzer>,
    threshold: f64,
    clashes: Vec<Clash>,
}

impl Compiler<'_> {
    fn level(&mut self, routes: Vec<Route>, parent: &str) -> Result<Level, ConfigError> {
        let mut names = HashSet::new();
        for route in &routes {
            check_name(&route.name, &mut names)?;
        }
        let mut intents: Vec<Intent> = Vec::new();
        // The route that defines each intent, for errors.
        let mut owners: Vec<String> = Vec::new();
        let mut compiled = Vec::with_capacity(routes.len());
        for route in routes {
            let name = format!("{parent}{}", route.name);
            if !route.priority.is_finite() {
                return Err(ConfigError::InvalidPriority(name));
            }
            let threshold = route.threshold.unwrap_or(self.threshold);
            if !(0.0..=1.0).contains(&threshold) {
                return Err(ConfigError::InvalidThreshold(Some(name)));
            }
            let learned = learned_intent(&route.routes);
            let level = if route.routes.is_empty() {
                None
            } else {
                Some(self.level(route.routes, &format!("{name}."))?)
            };
            let check = match (route.when, learned) {
                (Some(Condition(node)), _) => self.check(node, &name, threshold, &mut intents)?,
                (None, Some(intent)) => Check::Intent {
                    index: position(&mut intents, intent),
                    threshold,
                    label: "intents of its routes".to_owned(),
                },
                (None, None) => return Err(ConfigError::NoCondition(name)),
            };
            owners.resize(intents.len(), name.clone());
            compiled.push(Compiled {
                name,
                check,
                priority: route.priority,
                level,
            });
        }
        let classifier = if intents.is_empty() {
            None
        } else {
            let classifier = Classifier::with_analyzer(&intents, Arc::clone(self.analyzer));
            Some(classifier.map_err(|error| match error {
                Error::NoExamples(intent) => ConfigError::Empty(owners[intent].clone()),
                Error::EmptyPhrase { intent, phrase } => ConfigError::EmptyPhrase {
                    route: owners[intent].clone(),
                    phrase,
                },
            })?)
        };
        if let Some(classifier) = &classifier {
            self.find_clashes(&compiled, &intents, classifier);
        }
        Ok(Level {
            classifier,
            routes: compiled,
        })
    }

    fn check(
        &self,
        node: Node,
        route: &str,
        default_threshold: f64,
        intents: &mut Vec<Intent>,
    ) -> Result<Check, ConfigError> {
        let empty = || Err(ConfigError::Empty(route.to_owned()));
        let mut all = |nodes: Vec<Node>| -> Result<Vec<Check>, ConfigError> {
            if nodes.is_empty() {
                return Err(ConfigError::Empty(route.to_owned()));
            }
            nodes
                .into_iter()
                .map(|node| self.check(node, route, default_threshold, intents))
                .collect()
        };
        Ok(match node {
            Node::And(nodes) => Check::And(all(nodes)?),
            Node::Or(nodes) => Check::Or(all(nodes)?),
            Node::Not(node) => Check::Not(Box::new(self.check(
                *node,
                route,
                default_threshold,
                intents,
            )?)),
            Node::Rule(rule) => {
                if matches!(&rule.test, crate::condition::Test::In(values) if values.is_empty()) {
                    return empty();
                }
                Check::Rule(rule)
            }
            Node::Intent(intent, threshold) => {
                let threshold = threshold.unwrap_or(default_threshold);
                if !(0.0..=1.0).contains(&threshold) {
                    return Err(ConfigError::InvalidThreshold(Some(route.to_owned())));
                }
                Check::Intent {
                    label: describe(&intent),
                    index: position(intents, intent),
                    threshold,
                }
            }
        })
    }

    fn find_clashes(&mut self, routes: &[Compiled], intents: &[Intent], classifier: &Classifier) {
        // Per intent and example: the example's text and its confidence for every intent.
        let scores: Vec<Vec<(Text, Vec<f64>)>> = intents
            .iter()
            .map(|intent| {
                let texts = intent.examples.iter().map(|e| self.analyzer.example(e));
                texts
                    .map(|text| {
                        let confidence = classifier.score(&text).confidence;
                        (text, confidence)
                    })
                    .collect()
            })
            .collect();
        let matching = |from: usize, (to, threshold): (usize, f64)| {
            let examples = &intents[from].examples;
            if let Some(same) = scores[from]
                .iter()
                .position(|(text, _)| classifier.is_example(text, to))
            {
                return Some(examples[same].as_str());
            }
            let mut matching = (0..examples.len()).filter(|i| scores[from][*i].1[to] >= threshold);
            let first = matching.next()?;
            let count = 1 + matching.count();
            (count * CLASH_SHARE >= examples.len()).then(|| examples[first].as_str())
        };
        let claims: Vec<Claim<'_>> = routes
            .iter()
            .map(|route| Claim::new(&route.name, route.priority, &route.check))
            .collect();
        self.clashes.extend(clash::find(&claims, |a, b| {
            matching(a.0, b).or_else(|| matching(b.0, a))
        }));
    }
}

/// The intent's index in the list. Equal intents are one, so they do not compete.
fn position(intents: &mut Vec<Intent>, intent: Intent) -> usize {
    intents
        .iter()
        .position(|known| *known == intent)
        .unwrap_or_else(|| {
            intents.push(intent);
            intents.len() - 1
        })
}

/// One intent with the examples of all routes. `None` when a route has none.
fn learned_intent(routes: &[Route]) -> Option<Intent> {
    let mut examples = Vec::new();
    for route in routes {
        let before = examples.len();
        if let Some(Condition(node)) = &route.when {
            collect_examples(node, &mut examples);
        }
        if let Some(intent) = learned_intent(&route.routes) {
            examples.extend(intent.examples);
        }
        if examples.len() == before {
            return None;
        }
    }
    let mut seen = HashSet::new();
    examples.retain(|example| seen.insert(example.clone()));
    (!examples.is_empty()).then(|| Intent::new(examples))
}

/// The examples of intents that the condition wants to match.
fn collect_examples(node: &Node, examples: &mut Vec<String>) {
    match node {
        Node::Intent(intent, _) => examples.extend_from_slice(&intent.examples),
        Node::And(nodes) | Node::Or(nodes) => {
            for node in nodes {
                collect_examples(node, examples);
            }
        }
        Node::Rule(_) | Node::Not(_) => {}
    }
}

fn describe(intent: &Intent) -> String {
    let mut examples: Vec<String> = intent
        .examples
        .iter()
        .take(SHOWN_EXAMPLES)
        .map(|example| format!("{example:?}"))
        .collect();
    if intent.examples.len() > SHOWN_EXAMPLES {
        examples.push("…".to_owned());
    }
    format!("intent.like({})", examples.join(", "))
}
