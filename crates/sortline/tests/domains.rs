//! The engine is not tied to one subject: the same defaults serve unrelated domains.

use sortline::{Classifier, DEFAULT_THRESHOLD, Intent};

struct Domain {
    name: &'static str,
    /// Intent name and its examples.
    intents: &'static [(&'static str, &'static [&'static str])],
    testcases: &'static [(&'static str, Expected)],
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Expected {
    Routed(&'static str),
    /// Known limit: the right intent scores highest, but too little of the message is familiar.
    Unsure(&'static str),
    Unrelated,
}
use Expected::{Routed, Unrelated, Unsure};

const DOMAINS: &[Domain] = &[
    Domain {
        name: "healthcare",
        intents: &[
            (
                "appointment",
                &[
                    "book an appointment",
                    "see a doctor this week",
                    "reschedule my appointment",
                    "schedule a check-up",
                ],
            ),
            (
                "prescription",
                &[
                    "renew my prescription",
                    "refill my medication",
                    "I ran out of my pills",
                    "repeat prescription request",
                ],
            ),
            (
                "results",
                &[
                    "are my test results in",
                    "blood test results",
                    "results of my scan",
                    "lab report",
                ],
            ),
        ],
        testcases: &[
            (
                "Can I book an appointment with Dr. Smith for Tuesday?",
                Routed("appointment"),
            ),
            (
                "I need to reschedule, something came up",
                Unsure("appointment"),
            ),
            ("my prescription needs renewing", Routed("prescription")),
            (
                "I'm almost out of pills, can you refill them?",
                Routed("prescription"),
            ),
            (
                "Have the results of my blood test arrived yet?",
                Routed("results"),
            ),
            ("where can I park at the hospital", Unrelated),
        ],
    },
    Domain {
        name: "human resources",
        intents: &[
            (
                "leave",
                &[
                    "request vacation days",
                    "how many days off do I have left",
                    "apply for parental leave",
                    "take a day off",
                ],
            ),
            (
                "payroll",
                &[
                    "my salary is wrong",
                    "where is my payslip",
                    "I did not get paid",
                    "question about my pay",
                ],
            ),
            (
                "sick",
                &[
                    "I am sick today",
                    "calling in sick",
                    "I have the flu and can not work",
                    "report sick leave",
                ],
            ),
        ],
        testcases: &[
            ("I'd like to take two vacation days in May", Routed("leave")),
            ("how many holidays do i have left?", Routed("leave")),
            ("I can't find my payslip for March", Routed("payroll")),
            ("There is a mistake in my salary", Routed("payroll")),
            ("Not feeling well, I'm calling in sick", Routed("sick")),
            ("who won the football match", Unrelated),
        ],
    },
    Domain {
        name: "smart home",
        intents: &[
            (
                "lights-on",
                &[
                    "turn on the lights",
                    "switch the lamp on",
                    "lights on please",
                ],
            ),
            (
                "lights-off",
                &[
                    "turn off the lights",
                    "switch the lamp off",
                    "lights off please",
                ],
            ),
            (
                "heating",
                &[
                    "set the temperature to 20 degrees",
                    "turn up the heating",
                    "make it warmer",
                    "it is cold in here",
                ],
            ),
        ],
        testcases: &[
            ("turn the kitchen lights on", Routed("lights-on")),
            ("Turn off all lights in the bedroom", Routed("lights-off")),
            (
                "set the bedroom temperature to 18 degrees",
                Routed("heating"),
            ),
            ("could you make it a bit warmer", Routed("heating")),
            ("play some jazz", Unrelated),
        ],
    },
    Domain {
        name: "bug tracker",
        intents: &[
            (
                "bug",
                &[
                    "the app crashes when I open it",
                    "button does not work",
                    "unexpected error after update",
                    "page shows a blank screen",
                ],
            ),
            (
                "feature",
                &[
                    "please add dark mode",
                    "it would be nice to have an export",
                    "feature request",
                    "support for more languages",
                ],
            ),
            (
                "docs",
                &[
                    "typo in the readme",
                    "the documentation is outdated",
                    "broken link in the docs",
                    "missing example in the documentation",
                ],
            ),
        ],
        testcases: &[
            ("App crashes on startup since v2.3.1", Unsure("bug")),
            ("Save button is not working in Safari", Routed("bug")),
            ("Feature request: keyboard shortcuts", Routed("feature")),
            ("Please add support for dark mode", Routed("feature")),
            ("Docs: outdated example for getUserById", Routed("docs")),
            ("happy new year everyone", Unrelated),
        ],
    },
    Domain {
        name: "bank statement",
        intents: &[
            (
                "groceries",
                &[
                    "ALBERT HEIJN 1521 AMSTERDAM",
                    "LIDL 382 UTRECHT",
                    "supermarket",
                ],
            ),
            (
                "transport",
                &["SHELL STATION 4471", "NS REIZIGERS UTRECHT", "UBER TRIP"],
            ),
            (
                "salary",
                &[
                    "SALARY JANUARY 2026 ACME BV",
                    "monthly salary payment",
                    "PAYROLL ACME BV",
                ],
            ),
        ],
        testcases: &[
            (
                "ALBERT HEIJN 1077 ROTTERDAM 12-03-2026 18:22",
                Routed("groceries"),
            ),
            ("UBER *TRIP HELP.UBER.COM 9f86d081", Routed("transport")),
            ("SALARY MARCH 2026 ACME BV", Routed("salary")),
            ("NETFLIX.COM 866-579-7172", Unrelated),
        ],
    },
    Domain {
        name: "contracts",
        intents: &[
            (
                "termination",
                &[
                    "either party may terminate this agreement",
                    "termination upon written notice",
                    "terminate for material breach",
                ],
            ),
            (
                "confidentiality",
                &[
                    "shall keep confidential information secret",
                    "not disclose confidential information to third parties",
                    "non-disclosure obligations",
                ],
            ),
            (
                "payment",
                &[
                    "invoices are payable within 30 days",
                    "payment terms",
                    "late payments bear interest",
                ],
            ),
        ],
        testcases: &[
            (
                "This Agreement may be terminated by either party upon ninety days' written notice.",
                Routed("termination"),
            ),
            (
                "The Receiving Party shall not disclose any Confidential Information to third parties.",
                Routed("confidentiality"),
            ),
            (
                "All invoices shall be payable within 14 days of receipt.",
                Routed("payment"),
            ),
            (
                "This Agreement is governed by the laws of the Netherlands.",
                Unrelated,
            ),
        ],
    },
    Domain {
        name: "travel",
        intents: &[
            (
                "flight",
                &[
                    "book a flight",
                    "flights to Paris",
                    "change my flight",
                    "cheap plane tickets",
                ],
            ),
            (
                "hotel",
                &[
                    "reserve a hotel room",
                    "find a place to stay",
                    "hotel near the airport",
                    "extend my hotel stay",
                ],
            ),
            (
                "baggage",
                &[
                    "my suitcase is lost",
                    "how much luggage can I bring",
                    "baggage allowance",
                    "my bag did not arrive",
                ],
            ),
        ],
        testcases: &[
            (
                "I'd like to book a flight to Lisbon next Friday",
                Routed("flight"),
            ),
            (
                "Can I change my flight to an earlier one?",
                Routed("flight"),
            ),
            ("looking for a hotel close to the airport", Routed("hotel")),
            ("my suitcase never arrived in Rome", Routed("baggage")),
            (
                "What's the baggage allowance for economy?",
                Routed("baggage"),
            ),
            ("do you speak Italian", Unrelated),
        ],
    },
    Domain {
        name: "education",
        intents: &[
            (
                "enrol",
                &[
                    "enrol in a course",
                    "sign up for the class",
                    "register for next semester",
                ],
            ),
            (
                "deadline",
                &[
                    "when is the assignment due",
                    "deadline for the essay",
                    "can I get an extension",
                ],
            ),
            (
                "grades",
                &["what grade did I get", "my exam score", "dispute my grade"],
            ),
        ],
        testcases: &[
            ("How do I enrol in the statistics course?", Routed("enrol")),
            ("I want to sign up for the evening class", Routed("enrol")),
            ("when is the history assignment due?", Routed("deadline")),
            ("Could I have an extension on my essay", Routed("deadline")),
            ("I think my exam score is wrong", Routed("grades")),
            ("the cafeteria is closed", Unrelated),
        ],
    },
    Domain {
        name: "food delivery",
        intents: &[
            (
                "late",
                &[
                    "my food is late",
                    "where is my order",
                    "the driver has not arrived",
                ],
            ),
            (
                "wrong-item",
                &[
                    "I got the wrong meal",
                    "an item is missing from my order",
                    "they forgot my drink",
                ],
            ),
            (
                "allergy",
                &[
                    "does this contain nuts",
                    "is it gluten free",
                    "I have a peanut allergy",
                ],
            ),
        ],
        testcases: &[
            ("where's my order? it's been an hour", Unsure("late")),
            ("the driver still hasn't arrived", Routed("late")),
            ("They forgot the fries", Routed("wrong-item")),
            ("One item was missing from my order", Routed("wrong-item")),
            ("Is the pizza gluten-free?", Routed("allergy")),
            ("Does the curry contain peanuts?", Routed("allergy")),
            ("I love your new logo", Unrelated),
        ],
    },
    Domain {
        name: "telecom",
        intents: &[
            (
                "outage",
                &[
                    "my internet is down",
                    "no signal on my phone",
                    "the wifi keeps dropping",
                ],
            ),
            (
                "upgrade",
                &[
                    "upgrade my data plan",
                    "I want faster internet",
                    "switch to unlimited data",
                ],
            ),
            (
                "roaming",
                &[
                    "can I use my phone abroad",
                    "roaming charges",
                    "mobile data in another country",
                ],
            ),
        ],
        testcases: &[
            (
                "Internet has been down since this morning",
                Unsure("outage"),
            ),
            ("I have no signal at home", Unsure("outage")),
            (
                "I'd like to upgrade to the unlimited plan",
                Routed("upgrade"),
            ),
            ("what are the roaming charges in Spain", Routed("roaming")),
            ("Will my phone work abroad?", Routed("roaming")),
            ("recommend me a good movie", Unrelated),
        ],
    },
    Domain {
        name: "commit messages",
        intents: &[
            (
                "fix",
                &[
                    "fix crash on startup",
                    "fix null pointer in parser",
                    "correct wrong total",
                ],
            ),
            (
                "feature",
                &[
                    "add dark mode",
                    "implement export to csv",
                    "introduce user roles",
                ],
            ),
            (
                "chore",
                &[
                    "bump dependencies",
                    "update lockfile",
                    "upgrade eslint to v9",
                ],
            ),
        ],
        testcases: &[
            ("fix: crash when config is empty (#4821)", Routed("fix")),
            ("Fixed wrong total on invoice page", Routed("fix")),
            ("feat: add export to PDF", Routed("feature")),
            ("implement roles for guest users", Routed("feature")),
            (
                "chore(deps): bump lodash from 4.17.20 to 4.17.21",
                Unsure("chore"),
            ),
            ("initial commit", Unrelated),
        ],
    },
    Domain {
        name: "security alerts",
        intents: &[
            (
                "brute-force",
                &[
                    "multiple failed login attempts",
                    "password guessing detected",
                    "too many authentication failures",
                ],
            ),
            (
                "malware",
                &[
                    "malware detected on host",
                    "suspicious file quarantined",
                    "ransomware signature found",
                ],
            ),
            (
                "exfiltration",
                &[
                    "large outbound data transfer",
                    "unusual upload to external server",
                    "data sent to unknown host",
                ],
            ),
        ],
        testcases: &[
            (
                "37 failed login attempts for admin from 203.0.113.9",
                Routed("brute-force"),
            ),
            (
                "sshd: too many authentication failures for root",
                Routed("brute-force"),
            ),
            (
                "Trojan.GenericKD: malware detected in C:\\Users\\bob\\a.exe",
                Unsure("malware"),
            ),
            (
                "File invoice.docm quarantined as suspicious",
                Routed("malware"),
            ),
            (
                "Unusual upload of 14 GB to external server 198.51.100.7",
                Routed("exfiltration"),
            ),
            ("Weekly report is ready", Unrelated),
        ],
    },
    Domain {
        name: "insurance",
        intents: &[
            (
                "claim",
                &[
                    "file a claim",
                    "my car was damaged in an accident",
                    "report water damage",
                ],
            ),
            (
                "coverage",
                &[
                    "is theft covered",
                    "what does my policy cover",
                    "am I insured abroad",
                ],
            ),
            (
                "premium",
                &[
                    "why did my premium go up",
                    "lower my monthly premium",
                    "how much does insurance cost",
                ],
            ),
        ],
        testcases: &[
            ("I had an accident and my car is damaged", Routed("claim")),
            ("How do I file a claim for a stolen bike?", Routed("claim")),
            ("Does my policy cover fire?", Routed("coverage")),
            ("Am I covered when I travel abroad", Routed("coverage")),
            (
                "My premium went up again this year, why?",
                Routed("premium"),
            ),
            ("your office has a nice view", Unrelated),
        ],
    },
    Domain {
        name: "real estate",
        intents: &[
            (
                "viewing",
                &[
                    "schedule a viewing",
                    "can I visit the apartment",
                    "see the house this weekend",
                ],
            ),
            (
                "maintenance",
                &[
                    "the heating is broken",
                    "there is a leak in the bathroom",
                    "the front door lock is stuck",
                ],
            ),
            (
                "rent",
                &[
                    "when is the rent due",
                    "I can not pay rent this month",
                    "rent increase",
                ],
            ),
        ],
        testcases: &[
            (
                "Could we schedule a viewing on Saturday?",
                Routed("viewing"),
            ),
            (
                "I'd love to visit the apartment on Main Street",
                Routed("viewing"),
            ),
            ("Water is leaking in the bathroom", Routed("maintenance")),
            ("our heating broke last night", Unsure("maintenance")),
            ("Is my rent due on the first?", Routed("rent")),
            ("congratulations on the award", Unrelated),
        ],
    },
    Domain {
        name: "chat moderation",
        intents: &[
            (
                "spam",
                &[
                    "buy cheap followers now",
                    "click this link to win",
                    "free gift cards",
                ],
            ),
            (
                "insult",
                &["you are an idiot", "shut up loser", "nobody likes you"],
            ),
            (
                "self-promotion",
                &[
                    "subscribe to my channel",
                    "check out my stream",
                    "follow me on twitch",
                ],
            ),
        ],
        testcases: &[
            ("WIN free gift cards!!! click the link", Routed("spam")),
            ("ur an idiot", Routed("insult")),
            ("just shut up already", Routed("insult")),
            ("hey guys check out my new stream", Routed("self-promotion")),
            (
                "pls subscribe to my youtube channel",
                Routed("self-promotion"),
            ),
            ("good game, well played", Unrelated),
        ],
    },
    Domain {
        name: "product reviews",
        intents: &[
            (
                "positive",
                &[
                    "great product",
                    "works perfectly",
                    "I love it",
                    "highly recommend",
                ],
            ),
            (
                "negative",
                &[
                    "poor quality",
                    "broke after one week",
                    "waste of money",
                    "do not recommend",
                ],
            ),
            (
                "sizing",
                &["runs small", "too big for me", "order a size up"],
            ),
        ],
        testcases: &[
            ("Works perfectly, I love it!", Routed("positive")),
            ("Highly recommended to everyone", Routed("positive")),
            ("I would not recommend this", Routed("negative")),
            (
                "It broke after two days. Total waste of money.",
                Routed("negative"),
            ),
            ("These shoes run small, go one size up", Routed("sizing")),
            ("arrived on Thursday", Unrelated),
        ],
    },
];

#[test]
fn serves_unrelated_domains() {
    let mut failures = Vec::new();
    for domain in DOMAINS {
        let intents: Vec<Intent> = domain
            .intents
            .iter()
            .map(|(_, examples)| Intent::new(examples.to_vec()))
            .collect();
        let classifier = Classifier::new(&intents).expect("valid intents");
        for (message, expected) in domain.testcases {
            let confidence = classifier.classify(message);
            let (index, top) = confidence
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(b.1))
                .expect("a domain has intents");
            let best = domain.intents[index].0;
            let routed = *top >= DEFAULT_THRESHOLD;
            let correct = match *expected {
                Routed(name) => routed && best == name,
                Unsure(name) => !routed && best == name,
                Unrelated => !routed,
            };
            if !correct {
                failures.push(format!(
                    "{}: {message:?} -> {best:?}, expected {expected:?}, {confidence:.2?}",
                    domain.name
                ));
            }
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
