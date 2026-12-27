//! Takes values out of messages by the words around them.

use sortline::{Extractor, ExtractorConfig, ExtractorError, Value, ValueKind};

/// Examples, a message, and what to find in it.
type Case<'a, T> = (&'a [&'a str], &'a str, Option<T>);

fn extractor(kind: ValueKind, examples: &[&str]) -> Extractor {
    Extractor::new(ExtractorConfig::new(kind, examples.iter().copied())).unwrap()
}

#[test]
fn takes_the_number_that_the_examples_describe() {
    let amount: &[&str] = &[
        "a refund of {25} euros",
        "I paid {25}",
        "charged {25} dollars",
    ];
    let people: &[&str] = &["a table for {4}", "{4} people", "we are with {4}"];
    let testcases: &[Case<'_, (f64, &str)>] = &[
        (amount, "I want a refund of 40 euros", Some((40.0, "40"))),
        (
            amount,
            "I paid €1,250.50 for order 8812",
            Some((1250.5, "€1,250.50")),
        ),
        (
            amount,
            "order 8812 on 12/05/2026: you charged 12,50 euro",
            Some((12.5, "12,50")),
        ),
        (
            amount,
            "Why was I charged $1.250,00 twice?",
            Some((1250.0, "$1.250,00")),
        ),
        (amount, "please refund the 30 euros", Some((30.0, "30"))),
        (amount, "I paid 5k for this", Some((5000.0, "5k"))),
        (
            amount,
            "I paid two hundred and ten euros",
            Some((210.0, "two hundred and ten")),
        ),
        (amount, "where is order 8812", None),
        (amount, "my phone is 555-0199, call at 10:30", None),
        (amount, "I want a refund", None),
        (
            people,
            "Can I book a table for six at 19:30?",
            Some((6.0, "six")),
        ),
        (
            people,
            "Dinner on the 5th, we will be 12 people",
            Some((12.0, "12")),
        ),
        (
            people,
            "a table for twenty-five",
            Some((25.0, "twenty-five")),
        ),
        (
            &["temperature"],
            "temperature: -3.5 at sensor 12",
            Some((-3.5, "-3.5")),
        ),
        (&["weighs"], "Parcel 7 weighs 25kg", Some((25.0, "25kg"))),
        (
            &["disk usage"],
            "host 12 disk usage=93% on /dev/sda1",
            Some((93.0, "93%")),
        ),
    ];
    for (examples, message, expected) in testcases {
        let found = extractor(ValueKind::Number, examples).extract(message);
        let found = found
            .as_ref()
            .map(|found| (&found.value, found.text.as_str()));
        let expected = expected.map(|(value, text)| (Value::Number(value), text));
        let expected = expected.as_ref().map(|(value, text)| (value, *text));
        assert_eq!(found, expected, "{message}");
    }
}

#[test]
fn takes_the_text_that_the_examples_describe() {
    let order: &[&str] = &["my order number is {A-1043}", "order {A-1043}"];
    let name: &[&str] = &["my name is {Anna de Vries}", "this is {Anna} speaking"];
    let testcases: &[Case<'_, &str>] = &[
        (
            order,
            "Where is order B-2291? I ordered on 12/05/2026",
            Some("B-2291"),
        ),
        (
            order,
            "Hi,\n\nOrder number:\nB-2291\n\nThanks",
            Some("B-2291"),
        ),
        (order, "the ordr number is b2291.", Some("b2291")),
        (
            order,
            "Invoice INV-9 belongs to order no. 77120",
            Some("77120"),
        ),
        (order, "I want to order something", None),
        (order, "It is solved.\n\n> my order number is B-2291", None),
        (
            name,
            "Hello, my name is Jan van der Berg and I need help",
            Some("Jan van der Berg"),
        ),
        (name, "hi, my name is Maria", Some("Maria")),
        (name, "What is my name?", None),
        (&["I am {Anna}"], "I am waiting for my parcel", None),
        (&["my name is {anna}"], "my name is maria", Some("maria")),
        (
            &["email address is {a@b.com}"],
            "My email address is kim.lee@example.org.",
            Some("kim.lee@example.org"),
        ),
        (
            &["flight to {}", "travel to {}"],
            "Book a flight to New York for Monday",
            Some("New York"),
        ),
        (
            &["the error is {}"],
            "The error is \"disk is full\" again",
            Some("disk is full"),
        ),
        (
            &["request_id"],
            "ERROR timeout request_id=9f3a-11 host=db1",
            Some("9f3a-11"),
        ),
    ];
    for (examples, message, expected) in testcases {
        let found = extractor(ValueKind::Text, examples).extract(message);
        let found = found.map(|found| found.text);
        assert_eq!(found.as_deref(), *expected, "{message}");
    }
}

#[test]
fn needs_the_confidence_that_was_asked_for() {
    let mut config = ExtractorConfig::new(ValueKind::Number, ["a refund of {25} euros"]);
    let message = "refund 30 euros";
    let found = Extractor::new(config.clone())
        .unwrap()
        .extract(message)
        .unwrap();
    assert!(found.confidence < 0.9, "{}", found.confidence);
    config.threshold = 0.9;
    assert_eq!(Extractor::new(config).unwrap().extract(message), None);
}

#[test]
fn knows_the_synonyms_of_the_user() {
    let mut config = ExtractorConfig::new(ValueKind::Text, ["order {A-1}"]);
    let message = "about my bestelling B-22";
    assert_eq!(
        Extractor::new(config.clone()).unwrap().extract(message),
        None
    );
    config.synonyms = vec![vec!["order".into(), "bestelling".into()]];
    let found = Extractor::new(config).unwrap().extract(message).unwrap();
    assert_eq!(found.value, Value::Text("B-22".into()));
}

#[test]
fn messages_without_the_value_rule_out_what_looks_like_it() {
    let extract = |kind, examples: &[&str], unlike: &[&str], message: &str| {
        let config = ExtractorConfig {
            unlike: unlike.iter().map(|text| (*text).into()).collect(),
            ..ExtractorConfig::new(kind, examples.iter().copied())
        };
        let found = Extractor::new(config).unwrap().extract(message);
        found.map(|found| found.text)
    };
    let city: &[&str] = &["the weather in {Paris}", "is it raining in {New York}"];
    let score: &[&str] = &["I give it {4} out of 5", "{3} out of 5 for this book"];
    let texas: &[&str] = &["the weather in Texas"];
    let shops: &[&str] = &["two out of three shops were closed"];
    let testcases = [
        // The words around it are the same, so the text itself is ruled out.
        (
            ValueKind::Text,
            city,
            texas,
            "is it raining in texas",
            Some("texas"),
            None,
        ),
        (
            ValueKind::Text,
            city,
            texas,
            "is it raining in Texas",
            Some("Texas"),
            None,
        ),
        (
            ValueKind::Text,
            city,
            texas,
            "is it raining in Boston",
            Some("Boston"),
            Some("Boston"),
        ),
        (
            ValueKind::Number,
            score,
            shops,
            "I give it 2 out of 5",
            Some("2"),
            Some("2"),
        ),
    ];
    for (kind, examples, unlike, message, without, with) in testcases {
        assert_eq!(
            extract(kind, examples, &[], message).as_deref(),
            without,
            "{message}"
        );
        assert_eq!(
            extract(kind, examples, unlike, message).as_deref(),
            with,
            "{message}"
        );
    }
}

#[test]
fn rejects_unusable_examples() {
    let config =
        |examples: &[&str]| ExtractorConfig::new(ValueKind::Number, examples.iter().copied());
    let mut threshold = config(&["paid {5}"]);
    threshold.threshold = 1.5;
    let testcases = [
        (config(&[]), ExtractorError::NoExamples),
        (threshold, ExtractorError::InvalidThreshold),
        (
            config(&["from {1} to {2}"]),
            ExtractorError::Braces("from {1} to {2}".into()),
        ),
        (
            config(&["paid {5"]),
            ExtractorError::Braces("paid {5".into()),
        ),
        (
            config(&["paid }5{"]),
            ExtractorError::Braces("paid }5{".into()),
        ),
        (config(&["{5}"]), ExtractorError::NoClue("{5}".into())),
        (
            config(&["paid {a lot}"]),
            ExtractorError::NotANumber("paid {a lot}".into()),
        ),
    ];
    for (config, expected) in testcases {
        assert_eq!(Extractor::new(config).unwrap_err(), expected);
    }
}
