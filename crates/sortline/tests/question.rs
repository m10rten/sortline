//! Questions with labels. Only the public API.

use sortline::{Intent, LabelClash, Question, QuestionConfig, QuestionError};

type Labels<'a> = &'a [(&'a str, &'a [&'a str])];
/// Label and text.
type Parts<'a> = &'a [(Option<&'a str>, &'a str)];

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

#[test]
fn reads_a_full_email() {
    let solved = Question::new(config(&[
        (
            "yes",
            &[
                "it works again",
                "the problem is solved",
                "thanks, that fixed it",
            ],
        ),
        (
            "no",
            &[
                "it still does not work",
                "the problem is back",
                "that did not help",
            ],
        ),
    ]))
    .unwrap();
    let testcases = [
        (
            "the answer is in the middle",
            "Hello support team,\n\nSorry for the late response, I was out of the office for most \
             of last week.\n\nI followed the steps in your message: I cleared the cache and \
             installed the latest version. The problem is solved now, so you can close this \
             ticket.\n\nOne of my colleagues may contact you about a different subject later this \
             month.\n\nBest regards,\nBob Jansen\nFinance Manager",
            Some("yes"),
        ),
        (
            "the lines are wrapped",
            "Dear Sam,\n\nI removed the app, restarted my phone and installed it again\nfrom the \
             store. Unfortunately that did not\nhelp. I see the same white screen as before.\n\n\
             Kind regards,\nDee",
            Some("no"),
        ),
        (
            "loose words of many sentences are no answer",
            "Hello,\n\nWe are moving to a new office in March. Could you tell me how I change the \
             address on our account, and whether the invoices will show the new address from that \
             date?\n\nThank you in advance,\nQuinten",
            None,
        ),
        (
            "a quoted message is not the sender's",
            "Great, that fixed it.\n\nEli\n\nOn Mon, 14 Dec 2026 at 09:12, Support \
             <help@example.com>\nwrote:\n> Hi Eli,\n> Sorry to hear it still does not work.\n",
            Some("yes"),
        ),
        (
            "a reply below the quote counts",
            "On Mon, 14 Dec 2026, Support wrote:\n> Is the problem solved?\n\nIt still doesn't work.",
            Some("no"),
        ),
        (
            "a quoted message without marks",
            "Who can I call about our contract?\n\nZoe\n\n-----Original Message-----\n\
             From: Support\nSent: Monday\n\nGood to hear the problem is solved.",
            None,
        ),
        (
            "a quoted message that starts with its headers",
            "I will do that tonight.\n\nFrom: Support\nSent: Monday\nTo: Yara\n\n\
             Sorry to hear that did not help.",
            None,
        ),
        ("only a quote", "> the problem is solved", Some("yes")),
        (
            "two sentences that need each other",
            "The problem? Solved!",
            Some("yes"),
        ),
    ];
    for (name, message, expected) in testcases {
        let answer = solved.classify(message);
        assert_eq!(answer.label, expected, "{name}: {answer:?}");
    }
    let (_, email, _) = testcases[0];
    let terms = &solved.classify(email).scores[0].terms;
    assert!(terms.contains(&"solved".to_owned()), "{terms:?}");
}

#[test]
fn splits_a_message_about_several_labels() {
    let topic = Question::new(config(&[
        ("login", &["I can not log in", "the login page"]),
        (
            "export",
            &["the export of my report", "the exported file is empty"],
        ),
    ]))
    .unwrap();
    let testcases: [(&str, Parts<'_>); 8] = [
        (
            "Hi Sam,\n\nThe login page works. I tried it twice. The export of my report fails.",
            &[
                (None, "Hi Sam,"),
                (Some("login"), "The login page works. I tried it twice."),
                (Some("export"), "The export of my report fails."),
            ],
        ),
        (
            "The login page works, but the export of my report fails.",
            &[
                (Some("login"), "The login page works,"),
                (Some("export"), "but the export of my report fails."),
            ],
        ),
        (
            "- the login page: fine\n- the export of my report: empty",
            &[
                (Some("login"), "- the login page: fine"),
                (Some("export"), "- the export of my report: empty"),
            ],
        ),
        (
            "The login page fails. However, I can\u{2019}t log in at home either.",
            &[(
                Some("login"),
                "The login page fails. However, I can\u{2019}t log in at home either.",
            )],
        ),
        (
            "It works! Now the export of my report.",
            &[
                (None, "It works!"),
                (Some("export"), "Now the export of my report."),
            ],
        ),
        (
            "The login page works.\n\nOn Monday, Support wrote:\n> And the export of my report?",
            &[(Some("login"), "The login page works.")],
        ),
        ("Hello. Any vacancies?", &[(None, "Hello. Any vacancies?")]),
        ("", &[(None, "")]),
    ];
    for (message, expected) in testcases {
        let parts = topic.split(message);
        let found: Vec<_> = parts
            .iter()
            .map(|part| (part.answer.label, part.text.as_str()))
            .collect();
        assert_eq!(found, expected, "{message:?}");
        for part in &parts {
            assert_eq!(part.answer, topic.classify(&part.text));
        }
    }
}

#[test]
fn clues_tell_what_the_question_is_about() {
    let solved = |clues: &[&str]| {
        Question::new(QuestionConfig {
            labels: vec![
                (
                    "yes".into(),
                    Intent::new(["it works again", "the problem is solved", "that fixed it"]),
                ),
                (
                    "no".into(),
                    Intent::new(["it still does not work", "the problem is back"]),
                ),
            ],
            exclusive: true,
            clues: clues.iter().map(|&clue| clue.into()).collect(),
            ..QuestionConfig::default()
        })
    };
    let mixed = "Hi,\n\nThe problem with the invoices is solved, thanks. The lamp still does not work.\n\nAnna";
    let next = "I looked at the invoice. It is solved now. The lamp is another story.";
    let testcases: &[(&[&str], &str, Option<&str>)] = &[
        (&[], mixed, None),
        (&["invoice"], mixed, Some("yes")),
        (&["lamp"], mixed, Some("no")),
        (&["lamp", "invoice"], mixed, None),
        (&["chair"], mixed, None),
        (&["invoice"], next, Some("yes")),
        (&["lamp"], next, None),
        (
            &["invoice"],
            "The lamp still does not work, but the invoice is solved",
            Some("yes"),
        ),
        (
            &["desk lamp"],
            "The desk is solved. The desk lamp still does not work",
            Some("no"),
        ),
        (
            &["lamp"],
            "It is solved\n\n> the lamp still does not work",
            None,
        ),
        (
            &["lamp"],
            "I plugged in the lamp but the heater still does not work",
            None,
        ),
    ];
    for (clues, message, expected) in testcases {
        let question = solved(clues).unwrap();
        assert_eq!(
            question.classify(message).label,
            *expected,
            "{clues:?} {message}"
        );
    }
    assert_eq!(
        solved(&["?"]).unwrap_err(),
        QuestionError::EmptyClue("?".into())
    );
}

#[test]
fn opposite_outcomes_are_known_in_other_words() {
    let outcome: Labels<'_> = &[
        ("yes", &["it works again", "the problem is solved"]),
        ("no", &["it still does not work", "the problem is back"]),
    ];
    let info: Labels<'_> = &[
        (
            "yes",
            &["which details are missing", "what do you need from me"],
        ),
        (
            "no",
            &["here is my order number", "I have attached the invoice"],
        ),
    ];
    let testcases = [
        (outcome, "the export crashes", Some("no")),
        (outcome, "the export was restored", Some("yes")),
        (outcome, "the export is on the second floor", None),
        // Only one side speaks of trouble, so these are no outcomes.
        (info, "the export crashes", None),
        (info, "the export was restored", None),
    ];
    for (labels, message, expected) in testcases {
        let config = QuestionConfig {
            exclusive: true,
            ..config(labels)
        };
        let answer = Question::new(config)
            .unwrap()
            .classify(message)
            .label
            .map(String::from);
        assert_eq!(answer.as_deref(), expected, "{message}");
    }
}

#[test]
fn exclusive_labels_can_contradict() {
    let labels: Labels<'_> = &[
        ("yes", &["it works again", "the problem is solved"]),
        ("no", &["it still does not work", "that did not help"]),
    ];
    let any = Question::new(config(labels)).unwrap();
    let exclusive = Question::new(QuestionConfig {
        exclusive: true,
        ..config(labels)
    })
    .unwrap();
    let both = "The login works again. The export still does not work.";
    assert!(any.classify(both).label.is_some());
    let answer = exclusive.classify(both);
    assert_eq!((answer.label, answer.confidence), (None, 0.0), "{answer:?}");
    assert!(answer.scores.iter().all(|score| score.confidence >= 0.5));
    assert_eq!(exclusive.classify("it works again").label, Some("yes"));
}
