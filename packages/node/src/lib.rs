//! Lets JavaScript create routers, questions and extractors, and use them on messages. Its only caller is `index.ts`, which has
//! the public interface and checks what users pass.

use napi::{
    Error, Result, Status,
    bindgen_prelude::{Either, Either4},
};
use napi_derive::napi;
use sortline::{
    Condition, Config, Extractor, Field, Input, Intent, Question, Route, Router, Subjects, Value,
    ValueKind, and, field, not, or,
};

/// `None` is null.
#[napi]
pub type FieldValue = Option<Either4<String, f64, bool, Composite>>;

/// A date or a list. Without either, some other object.
#[napi(object)]
pub struct Composite {
    /// Milliseconds since the Unix epoch.
    pub date: Option<f64>,
    pub list: Option<Vec<FieldValue>>,
}

#[napi(object)]
pub struct RouterConfig {
    pub routes: Vec<RouteConfig>,
    pub fallback: Option<String>,
    pub threshold: Option<f64>,
    pub synonyms: Option<Vec<Vec<String>>>,
    /// The fields that rules read, in the order in which `route` receives their values.
    pub paths: Vec<String>,
}

#[napi(object)]
pub struct RouteConfig {
    pub name: String,
    pub when: Option<ConditionConfig>,
    pub priority: Option<f64>,
    pub threshold: Option<f64>,
    pub routes: Option<Vec<RouteConfig>>,
}

#[napi(object)]
pub struct ConditionConfig {
    /// `and`, `or`, `not`, `intent`, or a field operator.
    pub kind: String,
    /// For `and`, `or` and `not`.
    pub conditions: Option<Vec<ConditionConfig>>,
    /// For `intent`.
    pub examples: Option<Vec<String>>,
    pub unlike: Option<Vec<String>>,
    pub threshold: Option<f64>,
    /// For field operators.
    pub path: Option<String>,
    pub values: Option<Vec<FieldValue>>,
    pub case_sensitive: Option<bool>,
    pub label: Option<String>,
}

#[napi(object, use_nullable = true)]
pub struct Decision {
    pub matched: bool,
    pub route: Option<String>,
    pub confidence: f64,
    pub candidates: Vec<Candidate>,
}

#[napi(object)]
pub struct Candidate {
    pub route: String,
    pub matched: bool,
    pub confidence: f64,
    pub evidence: Vec<Evidence>,
}

#[napi(object)]
pub struct Evidence {
    pub condition: String,
    pub matched: bool,
    pub confidence: f64,
    pub terms: Vec<String>,
}

#[napi]
pub struct NativeRouter {
    router: Router,
    paths: Vec<String>,
}

#[napi]
impl NativeRouter {
    #[napi(constructor, catch_unwind)]
    pub fn new(config: RouterConfig) -> Result<Self> {
        let defaults = Config::default();
        let router = Router::new(Config {
            routes: routes(config.routes)?,
            fallback: config.fallback,
            threshold: config.threshold.unwrap_or(defaults.threshold),
            synonyms: config.synonyms.unwrap_or_default(),
        })
        .map_err(|error| invalid(error.to_string()))?;
        Ok(Self {
            router,
            paths: config.paths,
        })
    }

    #[napi(catch_unwind)]
    pub fn route(&self, text: String, values: Vec<FieldValue>) -> Decision {
        let input = self
            .paths
            .iter()
            .zip(values)
            .fold(Input::new(text), |input, (path, value)| {
                input.with(path, to_value(value))
            });
        let decision = self.router.route(&input);
        Decision {
            matched: decision.matched,
            route: decision.route.map(str::to_owned),
            confidence: decision.confidence,
            candidates: decision.candidates.into_iter().map(candidate).collect(),
        }
    }
}

#[napi(object)]
pub struct QuestionConfig {
    pub labels: Vec<LabelConfig>,
    pub threshold: Option<f64>,
    pub exclusive: Option<bool>,
    pub clues: Option<Vec<String>>,
    pub synonyms: Option<Vec<Vec<String>>>,
}

#[napi(object)]
pub struct LabelConfig {
    pub name: String,
    pub examples: Vec<String>,
}

#[napi(object)]
pub struct Answer {
    pub label: Option<String>,
    pub confidence: f64,
    pub scores: Vec<Score>,
}

#[napi(object)]
pub struct Part {
    pub text: String,
    pub answer: Answer,
}

#[napi(object)]
pub struct Score {
    pub label: String,
    pub confidence: f64,
    pub terms: Vec<String>,
}

#[napi]
pub struct NativeQuestion {
    question: Question,
}

#[napi]
impl NativeQuestion {
    #[napi(constructor, catch_unwind)]
    pub fn new(config: QuestionConfig) -> Result<Self> {
        let defaults = sortline::QuestionConfig::default();
        let labels = config.labels.into_iter();
        let question = Question::new(sortline::QuestionConfig {
            labels: labels
                .map(|label| (label.name, Intent::new(label.examples)))
                .collect(),
            threshold: config.threshold.unwrap_or(defaults.threshold),
            exclusive: config.exclusive.unwrap_or(defaults.exclusive),
            clues: config.clues.unwrap_or_default(),
            synonyms: config.synonyms.unwrap_or_default(),
        })
        .map_err(|error| invalid(error.to_string()))?;
        Ok(Self { question })
    }

    #[napi(catch_unwind)]
    pub fn classify(&self, text: String) -> Answer {
        self.question.classify(&text).into()
    }

    #[napi(catch_unwind)]
    pub fn split(&self, text: String) -> Vec<Part> {
        let parts = self.question.split(&text).into_iter();
        parts
            .map(|part| Part {
                text: part.text,
                answer: part.answer.into(),
            })
            .collect()
    }
}

impl From<sortline::Answer<'_>> for Answer {
    fn from(answer: sortline::Answer<'_>) -> Self {
        let scores = answer.scores.into_iter();
        Self {
            label: answer.label.map(str::to_owned),
            confidence: answer.confidence,
            scores: scores
                .map(|score| Score {
                    label: score.label.to_owned(),
                    confidence: score.confidence,
                    terms: score.terms,
                })
                .collect(),
        }
    }
}

#[napi(object)]
pub struct ExtractorConfig {
    /// Takes a number, or else text.
    pub number: bool,
    pub examples: Vec<String>,
    pub threshold: Option<f64>,
    pub unlike: Option<Vec<String>>,
    pub synonyms: Option<Vec<Vec<String>>>,
}

#[napi(object)]
pub struct Extracted {
    pub value: Either<String, f64>,
    pub text: String,
    pub confidence: f64,
}

#[napi]
pub struct NativeExtractor {
    extractor: Extractor,
}

#[napi]
impl NativeExtractor {
    #[napi(constructor, catch_unwind)]
    pub fn new(config: ExtractorConfig) -> Result<Self> {
        let kind = if config.number {
            ValueKind::Number
        } else {
            ValueKind::Text
        };
        let defaults = sortline::ExtractorConfig::new(kind, config.examples);
        let extractor = Extractor::new(sortline::ExtractorConfig {
            threshold: config.threshold.unwrap_or(defaults.threshold),
            unlike: config.unlike.unwrap_or_default(),
            synonyms: config.synonyms.unwrap_or_default(),
            ..defaults
        })
        .map_err(|error| invalid(error.to_string()))?;
        Ok(Self { extractor })
    }

    #[napi(catch_unwind)]
    pub fn extract(&self, text: String) -> Option<Extracted> {
        let found = self.extractor.extract(&text)?;
        Some(Extracted {
            value: match found.value {
                Value::Number(number) => Either::B(number),
                _ => Either::A(found.text.clone()),
            },
            text: found.text,
            confidence: found.confidence,
        })
    }
}

#[napi(object)]
pub struct SubjectsConfig {
    pub examples: Vec<String>,
    pub unlike: Option<Vec<String>>,
    pub threshold: Option<f64>,
    pub synonyms: Option<Vec<Vec<String>>>,
}

#[napi(object)]
pub struct Subject {
    pub name: String,
    pub text: String,
    pub confidence: f64,
}

#[napi]
pub struct NativeSubjects {
    subjects: Subjects,
}

#[napi]
impl NativeSubjects {
    #[napi(constructor, catch_unwind)]
    pub fn new(config: SubjectsConfig) -> Result<Self> {
        let defaults = sortline::SubjectsConfig::new(config.examples);
        let subjects = Subjects::new(sortline::SubjectsConfig {
            unlike: config.unlike.unwrap_or_default(),
            threshold: config.threshold.unwrap_or(defaults.threshold),
            synonyms: config.synonyms.unwrap_or_default(),
            ..defaults
        })
        .map_err(|error| invalid(error.to_string()))?;
        Ok(Self { subjects })
    }

    #[napi(catch_unwind)]
    pub fn find(&self, text: String) -> Vec<Subject> {
        let found = self.subjects.find(&text).into_iter();
        let subject = |found: sortline::Subject| Subject {
            name: found.name,
            text: found.text,
            confidence: found.confidence,
        };
        found.map(subject).collect()
    }
}

fn candidate(candidate: sortline::Candidate<'_>) -> Candidate {
    Candidate {
        route: candidate.route.to_owned(),
        matched: candidate.matched,
        confidence: candidate.confidence,
        evidence: candidate
            .evidence
            .into_iter()
            .map(|evidence| Evidence {
                condition: evidence.condition.to_owned(),
                matched: evidence.matched,
                confidence: evidence.confidence,
                terms: evidence.terms,
            })
            .collect(),
    }
}

fn invalid(reason: impl Into<String>) -> Error {
    Error::new(Status::InvalidArg, reason.into())
}

fn to_value(value: FieldValue) -> Value {
    match value {
        None => Value::Null,
        Some(Either4::A(text)) => Value::Text(text),
        Some(Either4::B(number)) => Value::Number(number),
        Some(Either4::C(flag)) => Value::Bool(flag),
        Some(Either4::D(Composite { date: Some(at), .. })) => Value::Date(at),
        Some(Either4::D(Composite {
            list: Some(items), ..
        })) => Value::List(items.into_iter().map(to_value).collect()),
        Some(Either4::D(_)) => Value::Other,
    }
}

fn routes(configs: Vec<RouteConfig>) -> Result<Vec<Route>> {
    configs
        .into_iter()
        .map(|config| {
            let mut route = Route::new(config.name)
                .priority(config.priority.unwrap_or_default())
                .routes(routes(config.routes.unwrap_or_default())?);
            if let Some(threshold) = config.threshold {
                route = route.threshold(threshold);
            }
            if let Some(when) = config.when {
                route = route.when(condition(when)?);
            }
            Ok(route)
        })
        .collect()
}

fn condition(config: ConditionConfig) -> Result<Condition> {
    let conditions = config
        .conditions
        .unwrap_or_default()
        .into_iter()
        .map(condition)
        .collect::<Result<Vec<Condition>>>()?;
    let result = match config.kind.as_str() {
        "and" => and(conditions),
        "or" => or(conditions),
        "not" => not(conditions
            .into_iter()
            .next()
            .ok_or_else(|| invalid("not() needs a condition."))?),
        "intent" => {
            let intent = Intent::new(config.examples.unwrap_or_default())
                .unlike(config.unlike.unwrap_or_default());
            match config.threshold {
                Some(threshold) => intent.threshold(threshold),
                None => intent.into(),
            }
        }
        operator => {
            let mut field = field(config.path.unwrap_or_default());
            if config.case_sensitive == Some(true) {
                field = field.case_sensitive();
            }
            let values = config.values.unwrap_or_default().into_iter();
            check(field, operator, values.map(to_value).collect())?
        }
    };
    Ok(match config.label {
        Some(label) => result.labelled(label),
        None => result,
    })
}

fn check(field: Field, operator: &str, values: Vec<Value>) -> Result<Condition> {
    if operator == "in" {
        return Ok(field.is_in(values));
    }
    if operator == "notIn" {
        return Ok(field.not_in(values));
    }
    let mut values = values.into_iter();
    Ok(match (operator, values.next(), values.next()) {
        ("eq", Some(value), None) => field.eq(value),
        ("ne", Some(value), None) => field.ne(value),
        ("gt", Some(min), None) => field.gt(min),
        ("gte", Some(min), None) => field.gte(min),
        ("lt", Some(max), None) => field.lt(max),
        ("lte", Some(max), None) => field.lte(max),
        ("between", Some(min), Some(max)) => field.between(min, max),
        ("like", Some(Value::Text(pattern)), None) => field.like(pattern),
        ("contains", Some(value), None) => field.contains(value),
        ("startsWith", Some(Value::Text(start)), None) => field.starts_with(start),
        ("endsWith", Some(Value::Text(end)), None) => field.ends_with(end),
        ("isNull", None, None) => field.is_null(),
        ("isNotNull", None, None) => field.is_not_null(),
        _ => return Err(invalid(format!("{operator}() does not take these values."))),
    })
}
