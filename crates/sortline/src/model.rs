//! The classifier's model: weighted words and word pairs, with one linear model per intent.
//!
//! Training is ridge regression, solved with conjugate gradients. It starts from zero
//! and runs a fixed number of steps in a fixed order, so it is deterministic.

use std::collections::{HashMap, HashSet};

use crate::{
    text::{NEGATED, NUMBER, Text, Token},
    typo::Typos,
};

// Tuned on the development splits of CLINC150 and BANKING77, and on half of LogHub's systems.
/// Weight of a common word, relative to a telling one.
const COMMON: f64 = 0.7;
/// Weight of a word pair, relative to a single word.
const PAIR: f64 = 0.6;
/// Weight of a corrected typo, relative to the word itself.
const TYPO: f64 = 0.5;
/// Weight of a related word, such as "scrap" where the examples say "cancel".
const RELATED: f64 = 0.8;
/// Up to this many examples per intent, related words count in full. With more, a word that no
/// example has is ever more likely to mean something else, and the thesaurus fades out.
const FEW_EXAMPLES: f64 = 5.0;
/// Unknown words that count against a message at most. Without a limit, long texts match nothing.
const MAX_UNKNOWN: f64 = 2.0;
/// Regularisation: higher trusts single examples less.
const RIDGE: f64 = 1.0;
/// Solver steps. More does not improve accuracy.
const STEPS: usize = 8;
/// Weights below this are dropped, which keeps the model small and routing fast.
const PRUNE: f64 = 0.02;

/// An analysed phrase from the configuration.
pub(crate) struct Phrase {
    pub text: Text,
    pub intent: usize,
    /// Whether the phrase is an example of the intent, or counts against it.
    pub example: bool,
    /// Whether it is from the user. The engine's own phrases only count for the very same words.
    pub given: bool,
}

/// A weighted feature of a text, and the token it starts at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Feature {
    pub id: u32,
    pub value: f64,
    pub token: usize,
}

#[derive(Debug)]
pub(crate) struct Model {
    words: HashMap<String, u32>,
    pairs: HashMap<(u32, u32), u32>,
    typos: Typos,
    /// Group of the thesaurus, to the known words in it.
    related: HashMap<u16, Vec<u32>>,
    /// How much related words count, from 0 to 1.
    trust: f64,
    /// How telling each feature is: high when few intents use it.
    weights: Vec<f64>,
    /// The weight of a word that no intent uses.
    unknown_weight: f64,
    /// Per feature: the intents it speaks for (positive) or against (negative).
    linear: Vec<Vec<(u32, f32)>>,
    /// Per intent: the average score of its own examples.
    scale: Vec<f64>,
}

impl Model {
    pub fn train(phrases: &[Phrase], intents: usize) -> Self {
        let given = phrases.iter().filter(|phrase| phrase.given).count();
        let mut model = Self {
            words: HashMap::new(),
            pairs: HashMap::new(),
            typos: Typos::default(),
            related: HashMap::new(),
            trust: (FEW_EXAMPLES * intents as f64 / given.max(1) as f64).min(1.0),
            weights: Vec::new(),
            unknown_weight: 1.0 + (intents as f64).ln(),
            linear: Vec::new(),
            scale: Vec::new(),
        };
        model.learn_features(phrases, intents);
        let rows: Vec<Vec<Feature>> = phrases
            .iter()
            .map(|phrase| model.features(&phrase.text.tokens))
            .collect();
        model.fit(&rows, phrases, intents);
        model
    }

    /// Raw score per intent, where 1 is as good as the intent's own examples.
    pub fn scores(&self, features: &[Feature]) -> Vec<f64> {
        let mut scores = vec![0.0; self.scale.len()];
        self.add_scores(features, &mut scores);
        for (score, scale) in scores.iter_mut().zip(&self.scale) {
            *score = if *scale > 0.0 { *score / scale } else { 0.0 };
        }
        scores
    }

    /// How much each of the text's tokens speaks for the intent.
    pub fn contributions(&self, features: &[Feature], tokens: usize, intent: usize) -> Vec<f64> {
        let mut tokens = vec![0.0; tokens];
        for feature in features {
            let weight = self.linear[feature.id as usize]
                .iter()
                .find(|(i, _)| *i as usize == intent)
                .map_or(0.0, |(_, w)| f64::from(*w));
            tokens[feature.token] += feature.value * weight;
        }
        tokens
    }

    fn add_scores(&self, features: &[Feature], scores: &mut [f64]) {
        for feature in features {
            for &(intent, weight) in &self.linear[feature.id as usize] {
                scores[intent as usize] += feature.value * f64::from(weight);
            }
        }
    }

    /// Numbers all words and pairs, and weighs each by how few intents use it.
    fn learn_features(&mut self, phrases: &[Phrase], intents: usize) {
        // Per feature: how many intents have it in their examples, and the last one, so none counts twice.
        let mut usage: Vec<(u32, usize)> = Vec::new();
        // The engine's own phrases already say it in other words, so theirs have no related words.
        let built_in: HashSet<&str> = phrases
            .iter()
            .filter(|phrase| !phrase.given)
            .flat_map(|phrase| phrase.text.tokens.iter().map(|token| &*token.term))
            .collect();
        for phrase in phrases {
            let text = &phrase.text;
            let mut count = |id: Option<u32>| {
                let next = usage.len() as u32;
                let id = id.unwrap_or(next);
                if id == next {
                    usage.push((u32::from(phrase.example), phrase.intent));
                } else if phrase.example && usage[id as usize].1 != phrase.intent {
                    usage[id as usize] = (usage[id as usize].0 + 1, phrase.intent);
                }
                id
            };
            let mut previous = None;
            let mut groups: Vec<u16> = Vec::new();
            for token in &text.tokens {
                let known = self.words.get(&token.term).copied();
                let id = count(known);
                if known.is_none() {
                    self.words.insert(token.term.clone(), id);
                    if phrase.given {
                        self.typos.insert(&token.term, id);
                    }
                }
                if let Some(previous) = previous {
                    let pair = (previous, id);
                    let pair_id = count(self.pairs.get(&pair).copied());
                    self.pairs.insert(pair, pair_id);
                }
                if let Some(literal) = &token.literal {
                    let id = count(self.words.get(literal).copied());
                    self.words.insert(literal.clone(), id);
                }
                previous = Some(id);
                // A phrase of the thesaurus is known by each of its telling words.
                if !token.covered {
                    groups.clear();
                }
                if !token.negated {
                    groups.extend(&token.related);
                }
                if !token.common && !built_in.contains(&*token.term) {
                    for group in groups.iter().copied() {
                        let known = self.related.entry(group).or_default();
                        if !known.contains(&id) {
                            known.push(id);
                        }
                    }
                }
            }
        }
        let intents = intents as f64;
        self.weights = usage
            .iter()
            .map(|(used_by, _)| 1.0 + (intents / f64::from((*used_by).max(1))).ln().max(0.0))
            .collect();
    }

    /// The known word for a term, with the strength and direction of the match.
    fn lookup(&self, term: &str) -> Option<(u32, f64)> {
        if let Some(&id) = self.words.get(term) {
            return Some((id, 1.0));
        }
        if let Some(positive) = term.strip_prefix(NEGATED) {
            // "not refund" speaks against whatever "refund" speaks for.
            return self.lookup(positive).map(|(id, strength)| (id, -strength));
        }
        self.typos.find(term).map(|id| (id, TYPO))
    }

    /// Whether an example has this very word.
    pub fn has(&self, token: &Token) -> bool {
        self.words.contains_key(&token.term)
    }

    /// Whether an example has the word, or one close to it.
    pub fn knows(&self, token: &Token) -> bool {
        self.lookup(&token.term).is_some() || !self.related_words(token).is_empty()
    }

    /// The known words that share a group of the thesaurus with the token.
    fn related_words(&self, token: &Token) -> Vec<u32> {
        let mut related = Vec::new();
        for id in token
            .related
            .iter()
            .filter_map(|g| self.related.get(g))
            .flatten()
        {
            if !related.contains(id) {
                related.push(*id);
            }
        }
        related
    }

    /// The tokens as a unit vector over known features. Unknown words only add length.
    pub fn features(&self, tokens: &[Token]) -> Vec<Feature> {
        let mut features: Vec<Feature> = Vec::with_capacity(tokens.len() * 2);
        let mut length = 0.0;
        let mut previous: Option<(u32, bool)> = None;
        for (i, token) in tokens.iter().enumerate() {
            let common = if token.common { COMMON } else { 1.0 };
            // A number that examples mention, such as a status code, counts by itself too.
            if let Some(&id) = token.literal.as_ref().and_then(|l| self.words.get(l)) {
                let value = self.weights[id as usize];
                push(
                    &mut features,
                    Feature {
                        id,
                        value,
                        token: i,
                    },
                );
            }
            let known = self.lookup(&token.term);
            // The thesaurus is for words that the examples lack. A typo is no word it knows.
            if token.common || known.is_none_or(|(_, strength)| strength.abs() < 1.0) {
                let related = self.related_words(token);
                let direction = if token.negated { -1.0 } else { 1.0 };
                let strength = RELATED * self.trust * direction;
                for &id in &related {
                    let value = self.weights[id as usize] * strength;
                    push(
                        &mut features,
                        Feature {
                            id,
                            value,
                            token: i,
                        },
                    );
                }
                if !related.is_empty() && known.is_none() {
                    previous = None;
                    length += self.unknown_weight.powi(2) * (1.0 - self.trust);
                    continue;
                }
            }
            let Some((id, strength)) = known else {
                previous = None;
                if token.covered {
                    continue;
                }
                if token.term == NUMBER {
                    // A number says nothing against an intent.
                    continue;
                }
                length += (self.unknown_weight * common).powi(2);
                continue;
            };
            let value = self.weights[id as usize] * common * strength;
            push(
                &mut features,
                Feature {
                    id,
                    value,
                    token: i,
                },
            );
            if let Some((before, before_common)) = previous {
                if let Some(&pair) = self.pairs.get(&(before, id)) {
                    let common = if token.common && before_common {
                        COMMON
                    } else {
                        1.0
                    };
                    let value = self.weights[pair as usize] * PAIR * common;
                    push(
                        &mut features,
                        Feature {
                            id: pair,
                            value,
                            token: i - 1,
                        },
                    );
                }
            }
            previous = (strength > 0.0).then_some((id, token.common));
        }
        length = length.min(MAX_UNKNOWN * self.unknown_weight.powi(2));
        length += features.iter().map(|f| f.value * f.value).sum::<f64>();
        let length = length.sqrt();
        for feature in &mut features {
            feature.value /= length;
        }
        features
    }

    fn fit(&mut self, rows: &[Vec<Feature>], phrases: &[Phrase], intents: usize) {
        let mut solver = Solver::new(rows, self.weights.len());
        self.linear = vec![Vec::new(); self.weights.len()];
        for intent in 0..intents {
            // A counter-example says nothing about the other intents.
            let target = |row: usize| {
                let phrase: &Phrase = &phrases[row];
                let own = phrase.intent == intent;
                (own || phrase.example).then_some(own && phrase.example)
            };
            for (id, weight) in solver.solve(target).iter().enumerate() {
                if weight.abs() >= PRUNE {
                    self.linear[id].push((intent as u32, *weight as f32));
                }
            }
        }
        let mut totals = vec![(0.0, 0.0); intents];
        let mut scores = vec![0.0; intents];
        for (row, phrase) in rows.iter().zip(phrases) {
            if phrase.example && phrase.given {
                scores.fill(0.0);
                self.add_scores(row, &mut scores);
                totals[phrase.intent].0 += scores[phrase.intent];
                totals[phrase.intent].1 += 1.0;
            }
        }
        self.scale = totals
            .iter()
            .map(|(sum, n)| if *n > 0.0 { sum / n } else { 0.0 })
            .collect();
    }
}

/// Adds a feature. One that repeats counts once, at its strongest.
pub(crate) fn push(features: &mut Vec<Feature>, feature: Feature) {
    match features.iter_mut().find(|known| known.id == feature.id) {
        Some(known) if feature.value.abs() > known.value.abs() => known.value = feature.value,
        Some(_) => {}
        None => features.push(feature),
    }
}

/// Conjugate gradients on the regularised least-squares problem. Buffers are reused per intent.
pub(crate) struct Solver<'a> {
    rows: &'a [Vec<Feature>],
    used: Vec<bool>,
    solution: Vec<f64>,
    gradient: Vec<f64>,
    direction: Vec<f64>,
    residual: Vec<f64>,
    projected: Vec<f64>,
}

impl<'a> Solver<'a> {
    pub fn new(rows: &'a [Vec<Feature>], features: usize) -> Self {
        Self {
            rows,
            used: vec![true; rows.len()],
            solution: vec![0.0; features],
            gradient: vec![0.0; features],
            direction: vec![0.0; features],
            residual: vec![0.0; rows.len()],
            projected: vec![0.0; rows.len()],
        }
    }

    /// Weights that score rows of the target near 1 and others near 0. Rows without one are left out.
    pub fn solve(&mut self, target: impl Fn(usize) -> Option<bool>) -> &[f64] {
        self.solution.fill(0.0);
        for row in 0..self.rows.len() {
            let target = target(row);
            self.used[row] = target.is_some();
            self.residual[row] = f64::from(u8::from(target == Some(true)));
        }
        self.update_gradient();
        self.direction.copy_from_slice(&self.gradient);
        let mut size = squared(&self.gradient);
        for _ in 0..STEPS {
            if size < 1e-12 {
                break;
            }
            for ((projected, row), used) in self.projected.iter_mut().zip(self.rows).zip(&self.used)
            {
                if !used {
                    *projected = 0.0;
                    continue;
                }
                *projected = row
                    .iter()
                    .map(|f| f.value * self.direction[f.id as usize])
                    .sum();
            }
            let step = size / (squared(&self.projected) + RIDGE * squared(&self.direction));
            add(&mut self.solution, step, &self.direction);
            add(&mut self.residual, -step, &self.projected);
            self.update_gradient();
            let next = squared(&self.gradient);
            for (direction, gradient) in self.direction.iter_mut().zip(&self.gradient) {
                *direction = gradient + next / size * *direction;
            }
            size = next;
        }
        &self.solution
    }

    fn update_gradient(&mut self) {
        for (gradient, solution) in self.gradient.iter_mut().zip(&self.solution) {
            *gradient = -RIDGE * solution;
        }
        for (row, residual) in self.rows.iter().zip(&self.residual) {
            for feature in row {
                self.gradient[feature.id as usize] += feature.value * residual;
            }
        }
    }
}

fn squared(values: &[f64]) -> f64 {
    values.iter().map(|x| x * x).sum()
}

fn add(target: &mut [f64], factor: f64, values: &[f64]) {
    for (target, value) in target.iter_mut().zip(values) {
        *target += factor * value;
    }
}
