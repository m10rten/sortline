//! Questions with labels. Only the public API.

use sortline::{Intent, LabelClash, Question, QuestionConfig, QuestionError};

type Labels<'a> = &'a [(&'a str, &'a [&'a str])];

const TEAMS: Labels<'_> = &[
    (
        "billing",
        &["wrong charge on my invoice", "payment problem"],
    ),
    ("shipping", &["where is my parcel", "the box was empty"]),
    ("tech", &["the product does not work", "I get an error"]),
];

fn config(labels: Labels<'_>) -> QuestionConfig {
    let labels = labels.iter();
    QuestionConfig {
        labels: labels
            .map(|(label, examples)| ((*label).to_owned(), Intent::new(examples.iter().copied())))
            .collect(),
        ..QuestionConfig::default()
    }
}

#[test]
fn chooses_the_label_that_fits() {
    let team = Question::new(config(TEAMS)).unwrap();
    let testcases = [
        ("where is my parcel", Some("shipping")),
        (
            "The box arrived empty and I want my money back",
            Some("shipping"),
        ),
        ("there is a wrong charge on the invoice", Some("billing")),
        ("the product stopped working", Some("tech")),
        ("hello", None),
        ("", None),
    ];
    for (message, expected) in testcases {
        let answer = team.classify(message);
        assert_eq!(answer.label, expected, "{message}: {answer:?}");
        let [best, others @ ..] = answer.scores.as_slice() else {
            panic!("{message}: no scores");
        };
        assert_eq!(others.len(), TEAMS.len() - 1, "{message}");
        assert!(others.is_sorted_by(|a, b| a.confidence >= b.confidence));
        assert!(
            others
                .iter()
                .all(|other| other.confidence <= best.confidence)
        );
        let expected = expected.map_or(0.0, |_| best.confidence);
        assert!(
            (answer.confidence - expected).abs() < f64::EPSILON,
            "{message}"
        );
    }
    let answer = team.classify("the box was empty");
    assert!(
        answer.scores[0].terms.contains(&"box".to_owned()),
        "{answer:?}"
    );
}

#[test]
fn threshold_and_synonyms_change_the_answer() {
    let message = "The box arrived empty and I want my money back";
    let strict = Question::new(QuestionConfig {
        threshold: 0.9,
        ..config(TEAMS)
    })
    .unwrap();
    assert_eq!(strict.classify(message).label, None);
    assert_eq!(strict.classify("payment problem").label, Some("billing"));

    let labels: Labels<'_> = &[
        ("stock", &["the zorp is gone"]),
        ("other", &["good morning"]),
    ];
    let plain = Question::new(config(labels)).unwrap();
    let taught = Question::new(QuestionConfig {
        synonyms: vec![vec!["zorp".into(), "blicket".into()]],
        ..config(labels)
    })
    .unwrap();
    let score = |question: &Question| question.classify("the blicket is gone").scores[0].confidence;
    assert!(score(&taught) > score(&plain));
}

#[test]
fn rejects_unusable_labels() {
    let clash = |a: &str, b: &str, example: &str| LabelClash {
        labels: (a.into(), b.into()),
        example: example.into(),
    };
    let testcases: Vec<(Labels<'_>, f64, QuestionError)> = vec![
        (&[], 0.5, QuestionError::NoLabels),
        (&[("", &["hello"])], 0.5, QuestionError::EmptyLabel),
        (
            &[("a", &["hello"]), ("a", &["cancel my order"])],
            0.5,
            QuestionError::DuplicateLabel("a".into()),
        ),
        (
            &[("a", &["hello"]), ("b", &[])],
            0.5,
            QuestionError::NoExamples("b".into()),
        ),
        (
            &[("a", &["hello"]), ("b", &["user says"])],
            0.5,
            QuestionError::EmptyPhrase {
                label: "b".into(),
                phrase: "user says".into(),
            },
        ),
        (TEAMS, 1.1, QuestionError::InvalidThreshold),
        (TEAMS, f64::NAN, QuestionError::InvalidThreshold),
        (
            &[
                ("a", &["hello", "cancel my order"]),
                ("b", &["cancel my order"]),
                ("c", &["where is my parcel"]),
                ("d", &["hello"]),
            ],
            0.5,
            QuestionError::Clashes(vec![
                clash("a", "b", "cancel my order"),
                clash("a", "d", "hello"),
            ]),
        ),
    ];
    for (labels, threshold, expected) in testcases {
        let result = Question::new(QuestionConfig {
            threshold,
            ..config(labels)
        });
        assert_eq!(result.err(), Some(expected));
    }
}
