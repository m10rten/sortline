//! Finds what messages report, without knowing the subjects.

use sortline::{Subjects, SubjectsConfig, SubjectsError};

const EXAMPLES: [&str; 8] = [
    "{checkout} is failing",
    "{the site} times out",
    "I can not open {the dashboard}",
    "{the app} crashes",
    "{the total} is wrong",
    "{the parcel} never arrived",
    "{the report} is slow",
    "{the connection} keeps dropping",
];

#[test]
fn finds_every_subject() {
    let issues = Subjects::new(SubjectsConfig {
        unlike: vec!["{it} works again".into(), "thank you".into()],
        ..SubjectsConfig::new(EXAMPLES)
    })
    .unwrap();
    let testcases: &[(&str, &[&str])] = &[
        ("checkout failing and site timeout", &["checkout", "site"]),
        (
            "Checkout, search and login are failing",
            &["Checkout", "search", "login"],
        ),
        ("We can't open the returns portal.", &["returns portal"]),
        (
            "Since Monday the nightly export crashes.",
            &["nightly export"],
        ),
        ("The scanner won't pair with my laptop.", &["scanner"]),
        (
            "I opened the invoice page and it crashed",
            &["invoice page"],
        ),
        ("The printer crashes. The printer is slow.", &["printer"]),
        ("invoice 2024-118 is wrong", &["invoice 2024-118"]),
        (
            "2026-01-02 10:11:12 billing-worker crashed",
            &["billing-worker"],
        ),
        (
            "Thanks!\n\nOn Monday Ann wrote:\n> the export is failing",
            &[],
        ),
        ("The search works again, thank you", &[]),
        // In words that no example has.
        ("payments are being declined", &["payments"]),
        ("the backup was restored", &[]),
        ("I did not change my address", &[]),
        ("Do you ship to Norway?", &[]),
        ("", &[]),
    ];
    for (message, expected) in testcases {
        let found = issues.find(message);
        let names: Vec<&str> = found.iter().map(|found| found.name.as_str()).collect();
        assert_eq!(names, *expected, "{message}");
    }
}

#[test]
fn text_is_the_part_that_says_it() {
    let issues = Subjects::new(SubjectsConfig::new(EXAMPLES)).unwrap();
    let found = issues.find("Hi. The billing page crashes, and the search is slow.");
    let texts: Vec<&str> = found.iter().map(|found| found.text.as_str()).collect();
    assert_eq!(texts, ["The billing page crashes", "the search is slow."]);
}

#[test]
fn rejects_unusable_examples() {
    let testcases: [(&[&str], SubjectsError); 3] = [
        (&[], SubjectsError::NoExamples),
        (
            &["{a} and {b} fail"],
            SubjectsError::InvalidBraces("{a} and {b} fail".into()),
        ),
        (&["{checkout}"], SubjectsError::NoWords("{checkout}".into())),
    ];
    for (examples, expected) in testcases {
        let config = SubjectsConfig::new(examples.iter().copied());
        assert_eq!(Subjects::new(config).unwrap_err(), expected);
    }
}
