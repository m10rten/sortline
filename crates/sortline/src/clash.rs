//! Finds sibling routes that claim the same intent without anything that separates them.
//!
//! When it cannot prove that two rules exclude each other, it assumes they overlap.

use std::fmt;

use crate::{
    Classifier, Intent,
    condition::{Range, Rule, Test, Value},
    router::Check,
    text::Text,
};

/// Intents overlap when one in this many examples of one matches the other. A single example
/// among many says little, and would make every added example a risk.
const CLASH_SHARE: usize = 10;

/// Conditions that expand to more alternatives are compared on their intents alone.
const MAX_ALTERNATIVES: usize = 256;

/// Two routes of which nothing decides which one wins, or of which one can never win.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Clash {
    /// Both routes match this example and no rule separates them.
    Overlap {
        /// Full names of the routes, in declaration order.
        routes: (String, String),
        /// An example phrase that both match.
        example: String,
    },
    /// The route never wins, because a route with a higher priority always matches too.
    Unreachable {
        /// Full name of the route that never wins.
        route: String,
        /// Full name of the route that wins instead.
        winner: String,
    },
}

impl fmt::Display for Clash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Overlap {
                routes: (a, b),
                example,
            } => write!(
                f,
                "Routes {a:?} and {b:?} clash: both match {example:?} and no rule separates them."
            ),
            Self::Unreachable { route, winner } => write!(
                f,
                "Route {route:?} can never win: {winner:?} has a higher priority and matches whenever it does."
            ),
        }
    }
}

/// A route as clash detection sees it.
pub(crate) struct Claim<'a> {
    pub name: &'a str,
    pub priority: f64,
    alternatives: Vec<Vec<Literal<'a>>>,
    /// Whether the alternatives are the whole condition, and not its intents alone.
    complete: bool,
}

/// One requirement: an intent or field check that must match, or must not.
#[derive(Clone, Copy)]
struct Literal<'a> {
    positive: bool,
    atom: Atom<'a>,
}

#[derive(Clone, Copy)]
enum Atom<'a> {
    Intent { index: usize, threshold: f64 },
    Rule(&'a Rule),
}

impl<'a> Claim<'a> {
    pub fn new(name: &'a str, priority: f64, check: &'a Check) -> Self {
        let expanded = expand(check, true);
        let complete = expanded.is_some();
        let alternatives = expanded.unwrap_or_else(|| {
            let mut intents = Vec::new();
            collect_intents(check, true, &mut intents);
            intents.into_iter().map(|literal| vec![literal]).collect()
        });
        Self {
            name,
            priority,
            alternatives,
            complete,
        }
    }
}

/// Gives a phrase that both intents match, each intent being an index and a threshold.
pub(crate) fn shared_example<'a>(
    intents: &'a [Intent],
    classifier: &'a Classifier,
) -> impl Fn((usize, f64), (usize, f64)) -> Option<&'a str> {
    // Per intent and example: the example's text and its confidence for every intent.
    let scores: Vec<Vec<(Text, Vec<f64>)>> = intents
        .iter()
        .map(|intent| {
            let examples = intent.examples.iter();
            examples
                .map(|example| {
                    let text = classifier.analyzer.example(example);
                    let confidence = classifier.score(&text).confidence;
                    (text, confidence)
                })
                .collect()
        })
        .collect();
    let matching = move |from: usize, (to, threshold): (usize, f64)| {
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
    move |a, b| matching(a.0, b).or_else(|| matching(b.0, a))
}

/// Finds all clashes between siblings. `shared_example` gives a phrase that both intents match,
/// each intent being an index and a threshold.
pub(crate) fn find<'a>(
    claims: &[Claim<'a>],
    shared_example: impl Fn((usize, f64), (usize, f64)) -> Option<&'a str>,
) -> Vec<Clash> {
    let mut clashes = Vec::new();
    for (i, a) in claims.iter().enumerate() {
        for b in &claims[i + 1..] {
            let Some(example) = overlap(a, b, &shared_example) else {
                continue;
            };
            if a.priority == b.priority {
                clashes.push(Clash::Overlap {
                    routes: (a.name.to_owned(), b.name.to_owned()),
                    example: example.to_owned(),
                });
                continue;
            }
            let (winner, route) = if a.priority > b.priority {
                (a, b)
            } else {
                (b, a)
            };
            if covers(winner, route) {
                clashes.push(Clash::Unreachable {
                    route: route.name.to_owned(),
                    winner: winner.name.to_owned(),
                });
            }
        }
    }
    clashes
}

fn overlap<'a>(
    a: &Claim<'a>,
    b: &Claim<'a>,
    shared_example: &impl Fn((usize, f64), (usize, f64)) -> Option<&'a str>,
) -> Option<&'a str> {
    for x in &a.alternatives {
        for y in &b.alternatives {
            let example = intents(x)
                .find_map(|first| intents(y).find_map(|second| shared_example(first, second)));
            if example.is_some() && !excludes(x, y) {
                return example;
            }
        }
    }
    None
}

fn intents<'l>(literals: &'l [Literal<'_>]) -> impl Iterator<Item = (usize, f64)> + 'l {
    literals.iter().filter_map(|literal| match literal.atom {
        Atom::Intent { index, threshold } if literal.positive => Some((index, threshold)),
        _ => None,
    })
}

/// Whether the winner matches whenever the other route does.
fn covers(winner: &Claim<'_>, route: &Claim<'_>) -> bool {
    winner.complete
        && route.complete
        && route.alternatives.iter().all(|x| {
            winner.alternatives.iter().any(|y| {
                y.iter()
                    .all(|needed| x.iter().any(|given| implies(given, needed)))
            })
        })
}

/// All ways to satisfy the check, each a list of literals. `None` when there are too many.
fn expand(check: &Check, positive: bool) -> Option<Vec<Vec<Literal<'_>>>> {
    let (checks, all) = match check {
        Check::Not(inner) => return expand(inner, !positive),
        Check::Intent {
            index, threshold, ..
        } => {
            let atom = Atom::Intent {
                index: *index,
                threshold: *threshold,
            };
            return Some(vec![vec![Literal { positive, atom }]]);
        }
        Check::Rule(rule) => {
            return Some(vec![vec![Literal {
                positive: positive != rule.negated,
                atom: Atom::Rule(rule),
            }]]);
        }
        Check::And(checks) => (checks, positive),
        Check::Or(checks) => (checks, !positive),
    };
    let mut alternatives = if all { vec![Vec::new()] } else { Vec::new() };
    for check in checks {
        let options = expand(check, positive)?;
        if all {
            if alternatives.len() * options.len() > MAX_ALTERNATIVES {
                return None;
            }
            alternatives = alternatives
                .iter()
                .flat_map(|before| {
                    options
                        .iter()
                        .map(move |option| [&before[..], option].concat())
                })
                .collect();
        } else {
            alternatives.extend(options);
        }
    }
    (alternatives.len() <= MAX_ALTERNATIVES).then_some(alternatives)
}

fn collect_intents<'a>(check: &'a Check, positive: bool, found: &mut Vec<Literal<'a>>) {
    match check {
        Check::Intent {
            index, threshold, ..
        } if positive => found.push(Literal {
            positive,
            atom: Atom::Intent {
                index: *index,
                threshold: *threshold,
            },
        }),
        Check::Intent { .. } | Check::Rule(_) => {}
        Check::And(checks) | Check::Or(checks) => {
            for check in checks {
                collect_intents(check, positive, found);
            }
        }
        Check::Not(inner) => collect_intents(inner, !positive, found),
    }
}

/// Whether no input satisfies both lists.
fn excludes(x: &[Literal<'_>], y: &[Literal<'_>]) -> bool {
    let literals = [x, y].concat();
    literals.iter().enumerate().any(|(i, a)| {
        let conflicts = literals[i + 1..].iter().any(|b| contradicts(a, b));
        conflicts || no_value_left(a, &literals)
    })
}

/// Whether two requirements can never hold together.
fn contradicts(a: &Literal<'_>, b: &Literal<'_>) -> bool {
    match (a.positive, b.positive) {
        (true, true) => match (a.atom, b.atom) {
            (Atom::Rule(a), Atom::Rule(b)) => a.path == b.path && disjoint(&a.test, &b.test),
            _ => false,
        },
        (true, false) => implies(
            a,
            &Literal {
                positive: true,
                ..*b
            },
        ),
        (false, true) => implies(
            b,
            &Literal {
                positive: true,
                ..*a
            },
        ),
        (false, false) => false,
    }
}

/// For `eq` and `in`: whether every allowed value fails another check on the same field.
fn no_value_left(literal: &Literal<'_>, literals: &[Literal<'_>]) -> bool {
    let Atom::Rule(rule) = literal.atom else {
        return false;
    };
    let Test::In(values) = &rule.test else {
        return false;
    };
    let fails = |value: &Value| {
        literals.iter().any(|other| match other.atom {
            Atom::Rule(check) => {
                // Without case, "a" also stands for "A", which a case-sensitive check may accept.
                let comparable =
                    check.case_sensitive == rule.case_sensitive || !matches!(value, Value::Text(_));
                check.path == rule.path && comparable && check.test.matches(value) != other.positive
            }
            Atom::Intent { .. } => false,
        })
    };
    literal.positive && values.iter().all(fails)
}

/// Whether no value passes both tests, judged by the type of value they accept.
fn disjoint(a: &Test, b: &Test) -> bool {
    if let (Test::Range(a), Test::Range(b)) = (a, b) {
        return a.date != b.date || !a.overlaps(b);
    }
    let accepts = |test: &Test| match test {
        // Checked value by value in `no_value_left`.
        Test::In(_) => ["null", "number", "date", "text", "list"].to_vec(),
        Test::Null => vec!["null"],
        Test::Range(range) => vec![if range.date { "date" } else { "number" }],
        Test::Contains(Value::Text(_)) => vec!["text", "list"],
        Test::Contains(_) => vec!["list"],
        Test::Like(_) | Test::StartsWith(_) | Test::EndsWith(_) => vec!["text"],
    };
    let other = accepts(b);
    accepts(a).iter().all(|kind| !other.contains(kind))
}

/// Whether the second requirement holds whenever the first does.
fn implies(given: &Literal<'_>, needed: &Literal<'_>) -> bool {
    match (given.positive, needed.positive) {
        (true, true) => match (given.atom, needed.atom) {
            (
                Atom::Intent {
                    index: a,
                    threshold: high,
                },
                Atom::Intent {
                    index: b,
                    threshold: low,
                },
            ) => a == b && high >= low,
            (Atom::Rule(a), Atom::Rule(b)) => {
                a.path == b.path
                    && a.case_sensitive == b.case_sensitive
                    && match (&a.test, &b.test) {
                        (Test::In(values), test) => values.iter().all(|v| test.matches(v)),
                        (Test::Range(a), Test::Range(b)) => a.date == b.date && a.is_within(b),
                        (a, b) => a == b,
                    }
            }
            _ => false,
        },
        (false, false) => implies(
            &Literal {
                positive: true,
                ..*needed
            },
            &Literal {
                positive: true,
                ..*given
            },
        ),
        (true, false) => contradicts(
            given,
            &Literal {
                positive: true,
                ..*needed
            },
        ),
        (false, true) => false,
    }
}

impl Range {
    fn overlaps(&self, other: &Self) -> bool {
        let (min, min_closed) = if self.min > other.min || (self.min == other.min && !self.closed.0)
        {
            (self.min, self.closed.0)
        } else {
            (other.min, other.closed.0)
        };
        let (max, max_closed) = if self.max < other.max || (self.max == other.max && !self.closed.1)
        {
            (self.max, self.closed.1)
        } else {
            (other.max, other.closed.1)
        };
        min < max || (min == max && min_closed && max_closed)
    }

    fn is_within(&self, outer: &Self) -> bool {
        let above =
            self.min > outer.min || (self.min == outer.min && (outer.closed.0 || !self.closed.0));
        let below =
            self.max < outer.max || (self.max == outer.max && (outer.closed.1 || !self.closed.1));
        above && below
    }
}
