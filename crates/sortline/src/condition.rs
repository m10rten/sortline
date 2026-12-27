//! What a route can require of an input: intents, field checks, and their combinations.

use std::{collections::HashMap, fmt::Write, time::SystemTime};

use crate::Intent;

/// A value of an input field.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Value {
    /// Absent. A field that is not in the input is null too.
    Null,
    /// True or false.
    Bool(bool),
    /// Any number.
    Number(f64),
    /// Text.
    Text(String),
    /// Milliseconds since the Unix epoch.
    Date(f64),
    /// Several values, for `contains`.
    List(Vec<Value>),
    /// Something that is present but that no operator can compare.
    Other,
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Number(value)
    }
}

impl From<i32> for Value {
    fn from(value: i32) -> Self {
        Self::Number(value.into())
    }
}

impl From<SystemTime> for Value {
    fn from(value: SystemTime) -> Self {
        Self::Date(match value.duration_since(SystemTime::UNIX_EPOCH) {
            Ok(after) => after.as_secs_f64() * 1000.0,
            Err(before) => before.duration().as_secs_f64() * -1000.0,
        })
    }
}

impl<T: Into<Value>> From<Vec<T>> for Value {
    fn from(values: Vec<T>) -> Self {
        Self::List(values.into_iter().map(Into::into).collect())
    }
}

impl Value {
    fn fold_case(&self) -> Self {
        match self {
            Self::Text(text) => Self::Text(text.to_lowercase()),
            Self::List(values) => Self::List(values.iter().map(Self::fold_case).collect()),
            other => other.clone(),
        }
    }

    fn describe(&self) -> String {
        match self {
            Self::Null => "null".into(),
            Self::Bool(value) => value.to_string(),
            Self::Number(value) => value.to_string(),
            Self::Text(value) => format!("{value:?}"),
            Self::Date(value) => format!("Date({value})"),
            Self::List(values) => describe_all(values),
            Self::Other => "object".into(),
        }
    }
}

fn describe_all(values: &[Value]) -> String {
    let values: Vec<String> = values.iter().map(Value::describe).collect();
    format!("[{}]", values.join(", "))
}

/// A message, plus any fields that rules look at.
#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    fields: HashMap<String, Value>,
}

impl Input {
    /// An input with a text, which intents classify. Rules can read it as the field `text`.
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            fields: HashMap::from([("text".to_owned(), Value::Text(text.into()))]),
        }
    }

    /// Sets a field. Use the same path as in the rules, such as `customer.plan`.
    #[must_use]
    pub fn with(mut self, path: impl Into<String>, value: impl Into<Value>) -> Self {
        self.fields.insert(path.into(), value.into());
        self
    }

    pub(crate) fn text(&self) -> &str {
        match self.fields.get("text") {
            Some(Value::Text(text)) => text,
            _ => "",
        }
    }
}

impl From<&str> for Input {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

/// Something an input matches or not, with a confidence.
#[derive(Clone, Debug)]
pub struct Condition(pub(crate) Node);

#[derive(Clone, Debug)]
pub(crate) enum Node {
    Intent(Intent, Option<f64>),
    Rule(Rule),
    And(Vec<Node>),
    Or(Vec<Node>),
    Not(Box<Node>),
}

impl Condition {
    pub(crate) fn intent(intent: Intent, threshold: Option<f64>) -> Self {
        Self(Node::Intent(intent, threshold))
    }

    /// Shows this in evidence instead of the description of a field check.
    #[must_use]
    pub fn labelled(mut self, label: impl Into<String>) -> Self {
        if let Node::Rule(rule) = &mut self.0 {
            rule.label = label.into();
        }
        self
    }
}

impl From<Intent> for Condition {
    fn from(intent: Intent) -> Self {
        Self::intent(intent, None)
    }
}

/// Matches when every condition matches.
pub fn and(conditions: impl IntoIterator<Item = Condition>) -> Condition {
    Condition(Node::And(conditions.into_iter().map(|c| c.0).collect()))
}

/// Matches when at least one condition matches.
pub fn or(conditions: impl IntoIterator<Item = Condition>) -> Condition {
    Condition(Node::Or(conditions.into_iter().map(|c| c.0).collect()))
}

/// Matches when the condition does not.
#[must_use]
pub fn not(condition: Condition) -> Condition {
    Condition(Node::Not(Box::new(condition.0)))
}

/// A check on one field.
#[derive(Clone, Debug)]
pub(crate) struct Rule {
    pub path: String,
    pub test: Test,
    pub negated: bool,
    pub case_sensitive: bool,
    pub label: String,
}

/// Operands are lower case already, unless the rule is case-sensitive.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Test {
    Null,
    In(Vec<Value>),
    Range(Range),
    Like(Vec<Wildcard>),
    Contains(Value),
    StartsWith(String),
    EndsWith(String),
}

/// An interval of numbers or of dates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Range {
    pub date: bool,
    pub min: f64,
    pub max: f64,
    /// Whether the interval includes `min` and `max`.
    pub closed: (bool, bool),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Wildcard {
    Char(char),
    One,
    Many,
}

impl Rule {
    pub fn matches(&self, input: &Input) -> bool {
        let value = input.fields.get(&self.path).unwrap_or(&Value::Null);
        let textual = matches!(value, Value::Text(_) | Value::List(_));
        let matched = if textual && !self.case_sensitive {
            self.test.matches(&value.fold_case())
        } else {
            self.test.matches(value)
        };
        matched != self.negated
    }
}

impl Test {
    pub fn matches(&self, value: &Value) -> bool {
        match (self, value) {
            (Self::Null, Value::Null) => true,
            (Self::In(values), value) => values.contains(value),
            (Self::Range(range), Value::Number(value)) => !range.date && range.contains(*value),
            (Self::Range(range), Value::Date(value)) => range.date && range.contains(*value),
            (Self::Like(pattern), Value::Text(text)) => like(pattern, text),
            (Self::Contains(Value::Text(part)), Value::Text(text)) => text.contains(part),
            (Self::Contains(item), Value::List(values)) => values.contains(item),
            (Self::StartsWith(start), Value::Text(text)) => text.starts_with(start),
            (Self::EndsWith(end), Value::Text(text)) => text.ends_with(end),
            _ => false,
        }
    }
}

impl Range {
    fn contains(&self, value: f64) -> bool {
        let above = value > self.min || (self.closed.0 && value == self.min);
        let below = value < self.max || (self.closed.1 && value == self.max);
        above && below
    }
}

/// SQL `LIKE`. On a mismatch it goes back to the last `%` only, so it cannot blow up.
fn like(pattern: &[Wildcard], text: &str) -> bool {
    let text: Vec<char> = text.chars().collect();
    let (mut p, mut t) = (0, 0);
    let mut retry = None;
    while t < text.len() {
        match pattern.get(p) {
            Some(Wildcard::Many) => {
                retry = Some((p + 1, t));
                p += 1;
            }
            Some(Wildcard::One) => (p, t) = (p + 1, t + 1),
            Some(Wildcard::Char(c)) if *c == text[t] => (p, t) = (p + 1, t + 1),
            _ => {
                let Some((after, from)) = retry else {
                    return false;
                };
                retry = Some((after, from + 1));
                (p, t) = (after, from + 1);
            }
        }
    }
    pattern[p..].iter().all(|w| *w == Wildcard::Many)
}

fn wildcards(pattern: &str) -> Vec<Wildcard> {
    let mut chars = pattern.chars();
    let mut wildcards = Vec::new();
    while let Some(c) = chars.next() {
        wildcards.push(match c {
            '%' => Wildcard::Many,
            '_' => Wildcard::One,
            '\\' => Wildcard::Char(chars.next().unwrap_or('\\')),
            c => Wildcard::Char(c),
        });
    }
    wildcards
}

/// A field of the input, to check with one of the operators.
#[derive(Clone, Debug)]
pub struct Field {
    path: String,
    case_sensitive: bool,
}

/// Selects a field by its path, such as `customer.plan`.
pub fn field(path: impl Into<String>) -> Field {
    Field {
        path: path.into(),
        case_sensitive: false,
    }
}

/// A type mismatch never matches and never fails.
impl Field {
    /// Makes text operators distinguish upper and lower case.
    #[must_use]
    pub fn case_sensitive(mut self) -> Self {
        self.case_sensitive = true;
        self
    }

    /// Equals the value.
    pub fn eq(self, value: impl Into<Value>) -> Condition {
        let value = self.operand(value);
        let label = value.describe();
        self.rule("eq", &label, Test::In(vec![value]), false)
    }

    /// Does not equal the value. Matches a missing field.
    pub fn ne(self, value: impl Into<Value>) -> Condition {
        let value = self.operand(value);
        let label = value.describe();
        self.rule("ne", &label, Test::In(vec![value]), true)
    }

    /// Equals one of the values.
    pub fn is_in<V: Into<Value>>(self, values: impl IntoIterator<Item = V>) -> Condition {
        let values: Vec<Value> = values.into_iter().map(|v| self.operand(v)).collect();
        self.rule("in", &describe_all(&values), Test::In(values), false)
    }

    /// Equals none of the values. Matches a missing field.
    pub fn not_in<V: Into<Value>>(self, values: impl IntoIterator<Item = V>) -> Condition {
        let values: Vec<Value> = values.into_iter().map(|v| self.operand(v)).collect();
        self.rule("notIn", &describe_all(&values), Test::In(values), true)
    }

    /// Greater than a number or date.
    pub fn gt(self, min: impl Into<Value>) -> Condition {
        self.range("gt", Some((min.into(), false)), None)
    }

    /// Greater than or equal to a number or date.
    pub fn gte(self, min: impl Into<Value>) -> Condition {
        self.range("gte", Some((min.into(), true)), None)
    }

    /// Less than a number or date.
    pub fn lt(self, max: impl Into<Value>) -> Condition {
        self.range("lt", None, Some((max.into(), false)))
    }

    /// Less than or equal to a number or date.
    pub fn lte(self, max: impl Into<Value>) -> Condition {
        self.range("lte", None, Some((max.into(), true)))
    }

    /// Between two numbers or two dates, both included.
    pub fn between(self, min: impl Into<Value>, max: impl Into<Value>) -> Condition {
        self.range(
            "between",
            Some((min.into(), true)),
            Some((max.into(), true)),
        )
    }

    /// Matches an SQL pattern: `%` is any text, `_` one character, `\` escapes them.
    pub fn like(self, pattern: impl Into<String>) -> Condition {
        let pattern = self.text(pattern);
        self.rule(
            "like",
            &format!("{pattern:?}"),
            Test::Like(wildcards(&pattern)),
            false,
        )
    }

    /// Text that contains this text, or a list that contains this value.
    pub fn contains(self, value: impl Into<Value>) -> Condition {
        let value = self.operand(value);
        let label = value.describe();
        self.rule("contains", &label, Test::Contains(value), false)
    }

    /// Text that starts with this.
    pub fn starts_with(self, start: impl Into<String>) -> Condition {
        let start = self.text(start);
        self.rule(
            "startsWith",
            &format!("{start:?}"),
            Test::StartsWith(start.clone()),
            false,
        )
    }

    /// Text that ends with this.
    pub fn ends_with(self, end: impl Into<String>) -> Condition {
        let end = self.text(end);
        self.rule(
            "endsWith",
            &format!("{end:?}"),
            Test::EndsWith(end.clone()),
            false,
        )
    }

    /// Missing or null.
    pub fn is_null(self) -> Condition {
        self.rule("isNull", "", Test::Null, false)
    }

    /// Present and not null.
    pub fn is_not_null(self) -> Condition {
        self.rule("isNotNull", "", Test::Null, true)
    }

    fn operand(&self, value: impl Into<Value>) -> Value {
        let value = value.into();
        if self.case_sensitive {
            value
        } else {
            value.fold_case()
        }
    }

    fn text(&self, text: impl Into<String>) -> String {
        let text = text.into();
        if self.case_sensitive {
            text
        } else {
            text.to_lowercase()
        }
    }

    /// Bounds that are not both numbers or both dates give a range that contains nothing.
    fn range(
        self,
        operator: &str,
        min: Option<(Value, bool)>,
        max: Option<(Value, bool)>,
    ) -> Condition {
        let mut label = String::new();
        let mut dates = Vec::new();
        let mut bound = |bound: Option<(Value, bool)>, open_end: f64| match bound {
            None => (open_end, true),
            Some((value, closed)) => {
                let separator = if label.is_empty() { "" } else { ", " };
                let _ = write!(label, "{separator}{}", value.describe());
                dates.push(matches!(value, Value::Date(_)));
                match value {
                    Value::Number(at) | Value::Date(at) => (at, closed),
                    _ => (f64::NAN, closed),
                }
            }
        };
        let (min, max) = (bound(min, f64::NEG_INFINITY), bound(max, f64::INFINITY));
        let mixed = dates.iter().any(|date| *date != dates[0]);
        let range = Range {
            date: dates[0],
            min: if mixed { f64::NAN } else { min.0 },
            max: max.0,
            closed: (min.1, max.1),
        };
        self.rule(operator, &label, Test::Range(range), false)
    }

    fn rule(self, operator: &str, operand: &str, test: Test, negated: bool) -> Condition {
        let options = if self.case_sensitive {
            ", { caseSensitive: true }"
        } else {
            ""
        };
        Condition(Node::Rule(Rule {
            label: format!("field({:?}).{operator}({operand}{options})", self.path),
            path: self.path,
            test,
            negated,
            case_sensitive: self.case_sensitive,
        }))
    }
}
