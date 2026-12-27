//! User-level tests: only the public API, with the behaviour SDK.md promises.

use std::time::{Duration, Instant};

use sortline::{Classifier, DEFAULT_THRESHOLD, Error, Intent};

/// The intents a message matches, by index.
fn matches(classifier: &Classifier, message: &str) -> Vec<usize> {
    let confidence = classifier.classify(message);
    (0..confidence.len())
        .filter(|&i| confidence[i] >= DEFAULT_THRESHOLD)
        .collect()
}

fn support_desk() -> Classifier {
    Classifier::new(&[
        Intent::new(["user says hello", "good morning"]),
        Intent::new(["I want a refund", "give me my money back"]),
        Intent::new(["cancel my order", "stop the delivery"]),
        Intent::new(["track my order", "where is my package"]),
    ])
    .expect("valid intents")
}

#[test]
fn routes_support_messages() {
    let [hello, refund, cancel, track] = [0, 1, 2, 3].map(Some);
    let testcases = [
        ("description", "Hello there", hello),
        ("synonym", "Hi", hello),
        ("synonym phrase", "can i get my money back please", refund),
        ("word form", "cancelling both orders", cancel),
        ("typo", "I'd like to cancle my ordr", cancel),
        ("shared word", "can you track an order", track),
        ("negation", "I do not want a refund", None),
        ("negated contraction", "i don't want my money back", None),
        ("negation that ended", "not happy, i want a refund", refund),
        (
            "negation of knowing",
            "I don't know how to cancel my order",
            cancel,
        ),
        (
            "negation before a dash",
            "No - I want to cancel my order",
            cancel,
        ),
        ("no as an answer", "No I want to cancel my order", cancel),
        ("no as a polite answer", "no please cancel my order", cancel),
        (
            "no as an answer to a negation",
            "no I do not want a refund",
            None,
        ),
        ("no before what is refused", "no refund please", None),
        ("unrelated", "what is the capital of France", None),
        ("only common words", "what is it", None),
        ("empty", "", None),
        ("no words", "?!", None),
    ];
    let classifier = support_desk();
    let failures: Vec<String> = testcases
        .iter()
        .filter(|(_, message, expected)| matches(&classifier, message) != Vec::from_iter(*expected))
        .map(|(name, message, expected)| {
            let confidence = classifier.classify(message);
            format!("{name}: {message:?} -> {confidence:.2?}, expected {expected:?}")
        })
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn recognises_loosely_worded_failures() {
    let classifier = Classifier::new(&[Intent::new([
        "the website is down",
        "the page does not work",
        "I cannot log in",
    ])])
    .expect("valid intents");
    let testcases = [
        ("Website not seem working", true),
        ("website doesn't seem to work", true),
        ("the site does not seem to be working", true),
        ("website is not really working today", true),
        ("the page stopped working", true),
        ("I am not working tomorrow", false),
        ("I don't seem to need the website", false),
    ];
    for (message, expected) in testcases {
        let confidence = classifier.classify(message)[0];
        assert_eq!(
            confidence >= DEFAULT_THRESHOLD,
            expected,
            "{message:?} -> {confidence:.2}"
        );
    }
}

/// Three examples per intent, and messages in words that no example has.
#[test]
fn understands_related_words_in_any_domain() {
    let domains = [
        (
            [
                ["cancel my order", "I want to stop my purchase", "cancel it"],
                ["where is my order", "track my package", "has it shipped"],
                [
                    "the product is damaged",
                    "it arrived broken",
                    "it came cracked",
                ],
            ],
            [
                ("scrap the order pls", Some(0)),
                ("my mug is smashed", Some(2)),
                ("do not cancel anything", None),
            ],
        ),
        (
            [
                ["turn on the lights", "switch the lamp on", "lights on"],
                ["play some music", "put on my playlist", "play a song"],
                [
                    "lock the front door",
                    "is the door locked",
                    "secure the house",
                ],
            ],
            [
                ("gimme some tunes", Some(1)),
                ("bolt the back door pls", Some(2)),
                ("what is the capital of France", None),
            ],
        ),
        (
            [
                ["database connection failed", "query timed out", "deadlock"],
                ["login failed for user", "invalid token", "unauthorized"],
                ["no space left on device", "disk is full", "quota exceeded"],
            ],
            [
                ("access denied: API key revoked", Some(1)),
                ("not enough space on the drive", Some(2)),
                ("worker started in 20 ms", None),
            ],
        ),
    ];
    for (intents, testcases) in domains {
        let classifier = Classifier::new(&intents.map(Intent::new)).expect("valid intents");
        for (message, expected) in testcases {
            assert_eq!(
                matches(&classifier, message),
                Vec::from_iter(expected),
                "{message:?} -> {:.2?}",
                classifier.classify(message)
            );
        }
    }
}

/// With many examples, a word that none of them has points to another subject.
#[test]
fn related_words_count_less_with_more_examples() {
    let cancel = ["cancel my order", "cancel it", "please cancel"];
    let few = Classifier::new(&[Intent::new(cancel), Intent::new(["track it"])]);
    let many = Classifier::new(&[
        Intent::new(cancel.iter().cycle().take(60).copied()),
        Intent::new(["track it"]),
    ]);
    let [few, many] = [few, many].map(|c| c.expect("valid intents").classify("scrap it")[0]);
    assert!(few > many, "{few:.2} with few, {many:.2} with many");
}

#[test]
fn literal_examples_are_certain() {
    let classifier = support_desk();
    let testcases = [
        ("hello", 0),
        ("HEY!", 0),
        ("i want a refund.", 1),
        ("track my orders", 3),
    ];
    for (message, intent) in testcases {
        assert_eq!(classifier.classify(message)[intent], 1.0, "{message}");
    }
}

#[test]
fn a_copy_of_an_example_is_certain_when_it_starts_like_a_description() {
    let line = "client requests timed out";
    let others = Intent::new(["disk full", "timed out waiting for lock"]);
    let classifier = Classifier::new(&[Intent::new([line]), others]).expect("valid");
    assert_eq!(classifier.classify(line)[0], 1.0);
}

#[test]
fn unlike_phrases_leave_other_intents_alone() {
    let order = Intent::new(["cancel my order"]);
    let meeting = Intent::new(["reschedule my meeting", "move my meeting"]);
    let message = "please drop my meeting";

    let without = Classifier::new(&[order.clone(), meeting.clone()]).expect("valid");
    let with = Classifier::new(&[order.unlike(["cancel my meeting"]), meeting]).expect("valid");

    assert_eq!(with.classify(message)[1], without.classify(message)[1]);
}

/// Messages come from strangers, so a long one may not cost more than its length explains.
#[test]
fn hostile_messages_take_linear_time() {
    let testcases = [
        ("one long word", "a".repeat(1_000_000)),
        ("a run of y", "y".repeat(1_000_000) + "ize"),
        ("capitals", "aB".repeat(500_000)),
        ("many unknown words", "zebra ".repeat(200_000)),
        ("many known words", "cancel my order ".repeat(60_000)),
        ("negations", "not order ".repeat(100_000)),
        ("numbers", "1.".repeat(500_000)),
        ("punctuation", ".-(".repeat(300_000)),
        ("apostrophes", "a'".repeat(500_000)),
    ];
    let classifier = support_desk();
    for (name, message) in testcases {
        let start = Instant::now();
        let _ = classifier.classify(&message);
        // About ten times what a slow machine needs, and a tenth of what quadratic time takes.
        assert!(start.elapsed() < Duration::from_secs(20), "{name}");
    }
}

#[test]
fn unlike_phrases_stop_lookalikes() {
    let order = Intent::new(["cancel my order", "stop my order"]);
    let hello = Intent::new(["hello"]);
    let message = "please cancel the meeting";

    let without = Classifier::new(&[order.clone(), hello.clone()]).expect("valid");
    let with = Classifier::new(&[order.unlike(["cancel my meeting"]), hello]).expect("valid");

    assert!(with.classify(message)[0] < without.classify(message)[0]);
    assert_eq!(with.classify("cancel my meeting")[0], 0.0);
    assert_eq!(matches(&with, "cancel the order"), [0]);
}

#[test]
fn custom_synonyms_extend_the_vocabulary() {
    let intents = [
        Intent::new(["change my subscription"]),
        Intent::new(["hello"]),
    ];
    let synonyms = [vec!["subscription", "membership"]];
    let message = "change my membership";

    let plain = Classifier::new(&intents).expect("valid");
    let extended = Classifier::with_synonyms(&intents, &synonyms).expect("valid");

    assert!(plain.classify(message)[0] < 1.0);
    assert_eq!(extended.classify(message)[0], 1.0);
}

#[test]
fn explains_with_the_words_of_the_message() {
    let testcases = [
        ("Can I get my MONEY BACK please", 1, "money back"),
        ("please cancle this", 2, "cancle"),
    ];
    let classifier = support_desk();
    for (message, intent, strongest) in testcases {
        let terms = classifier.explain(message, intent);
        assert_eq!(
            terms.first().map(String::as_str),
            Some(strongest),
            "{message}: {terms:?}"
        );
    }
}

#[test]
fn same_configuration_gives_same_scores() {
    let messages = ["hi, where is my order", "stop it", "refund the delivery"];
    let (a, b) = (support_desk(), support_desk());
    for message in messages {
        assert_eq!(a.classify(message), b.classify(message), "{message}");
    }
}

#[test]
fn rejects_unusable_intents() {
    let empty = |phrase: &str| Error::EmptyPhrase {
        intent: 1,
        phrase: phrase.into(),
    };
    let testcases = [
        (Intent::default(), Error::NoExamples(1)),
        (Intent::new(["user says"]), empty("user says")),
        (Intent::new(["hello"]).unlike(["?!"]), empty("?!")),
    ];
    for (intent, expected) in testcases {
        let result = Classifier::new(&[Intent::new(["fine"]), intent]);
        assert_eq!(result.err(), Some(expected));
    }
}
