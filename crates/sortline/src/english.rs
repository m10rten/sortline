//! What the engine knows about English. Plain data, hardly any logic.

use crate::subject::Kind;

/// Words that carry grammar or politeness, not intent. They still count, but little.
pub(crate) const COMMON: &str = "a about again also am an and any are as at be been being but by \
can could did do does doing for from get give go had has have having he her here hey him his how i if in \
into is it its just know let like may me might mine more much must my need now of ok okay on one or \
our out please really she should so some tell than thank thanks that the their them then there these \
they thing this those to too up us use very want was way we were what when where which who why will \
with would you your yours yes";

/// Contractions, with and without the apostrophe.
pub(crate) const CONTRACTIONS: &[(&str, &str)] = &[
    ("name's", "name is"),
    ("can't", "can not"),
    ("cant", "can not"),
    ("cannot", "can not"),
    ("won't", "will not"),
    ("wont", "will not"),
    ("shan't", "shall not"),
    ("ain't", "is not"),
    ("dont", "do not"),
    ("doesnt", "does not"),
    ("didnt", "did not"),
    ("isnt", "is not"),
    ("wasnt", "was not"),
    ("hasnt", "has not"),
    ("havent", "have not"),
    ("couldnt", "could not"),
    ("wouldnt", "would not"),
    ("shouldnt", "should not"),
    ("let's", "let us"),
    ("im", "i am"),
    ("ive", "i have"),
    ("id", "id"),
    ("whats", "what is"),
    ("wheres", "where is"),
    ("hows", "how is"),
    ("pls", "please"),
    ("plz", "please"),
    ("u", "you"),
    ("ur", "your"),
    ("wanna", "want to"),
    ("gonna", "going to"),
    ("gotta", "got to"),
];

/// Contraction endings after an apostrophe.
pub(crate) const ENDINGS: &[(&str, &str)] = &[
    ("n't", " not"),
    ("'m", " am"),
    ("'re", " are"),
    ("'ve", " have"),
    ("'ll", " will"),
    ("'d", " would"),
    ("'s", ""),
];

/// Words that negate what follows.
pub(crate) const NEGATORS: &[&str] = &["not", "no", "never", "without", "neither", "nor"];

/// Words that make a "no" straight before them an answer: "No I want to cancel".
pub(crate) const AFTER_ANSWER: &[&str] = &["i", "we", "please"];

/// Words that may stand inside a phrase that starts with "not": "not seem to be working".
pub(crate) const HEDGES: &[&str] = &[
    "seem",
    "seems",
    "appear",
    "appears",
    "to",
    "be",
    "been",
    "really",
    "actually",
    "properly",
    "correctly",
    "currently",
    "fully",
    "quite",
    "even",
    "always",
];

/// Words that end the reach of a negation, besides punctuation. Question words start a clause
/// of their own: "I don't know how to cancel" is about cancelling.
pub(crate) const NEGATION_STOPS: &[&str] = &[
    "but", "however", "instead", "because", "just", "how", "what", "when", "where", "which", "who",
    "why", "if", "whether",
];

/// Words that can start a clause about something else: "the login works, but the export fails".
pub(crate) const CONTRASTS: &[&str] = &["but", "however", "although", "though", "whereas", "while"];

/// Words that add another thing to the one before.
pub(crate) const JOINS: &[&str] = &["and", "also", "plus", "then", "separately"];

/// Words that are no name, by what they do in a clause.
const PARTS_OF_SPEECH: &[(Kind, &str)] = &[
    (
        Kind::Person,
        "i i'm i've i'd im ive we we're we've you he she they who nobody someone there",
    ),
    (Kind::Reference, "it it's its this that which these those"),
    (
        Kind::Joint,
        "a an the my our your his her their all every each some any so \
        but however although though whereas yet",
    ),
    (
        Kind::Preposition,
        "since on in at of for with without from during after before until by to \
        about into onto under over between through per via as if when while because",
    ),
    (
        Kind::Other,
        "keep keeps kept show shows showing shown give gives giving throw throws \
        throwing take takes taking say says saying look looks looking seem seems seemed get gets \
        getting got stay stays start starts started stop stops stopped come comes coming go goes \
        going gone return returns returning make makes making let lets only still even both always \
        never not no nothing none off today yesterday tonight tomorrow again anymore suddenly \
        completely entirely constantly randomly same other another itself themselves myself \
        hello hi hey hiya dear thanks thank regards sorry please",
    ),
];

pub(crate) fn part_of_speech(word: &str) -> Kind {
    let word = word.replace('\u{2019}', "'");
    let has = |words: &str| words.split_whitespace().any(|other| other == word);
    let known = PARTS_OF_SPEECH.iter().find(|(_, words)| has(words));
    known.map_or(Kind::Name, |(kind, _)| *kind)
}

/// Failures of the past, which do not tell whether it works now.
pub(crate) const FAILED_BEFORE: &[&str] = &["could not", "nobody could", "no one could"];

/// How people say that something fails, whatever it is. No words that also have another use, such
/// as "drop" and "gone".
pub(crate) const FAILS: &[&str] = &[
    "fail",
    "error",
    "crash",
    "freeze",
    "hang",
    "stuck",
    "broken",
    "stopped",
    "down",
    "slow",
    "lag",
    "timeout",
    "wrong",
    "incorrect",
    "missing",
    "lost",
    "blank",
    "empty",
    "corrupt",
    "damaged",
    "cracked",
    "faulty",
    "defective",
    "malfunction",
    "unavailable",
    "unreachable",
    "inaccessible",
    "unresponsive",
    "unusable",
    "unreadable",
    "denied",
    "refused",
    "rejected",
    "declined",
    "blocked",
    "jammed",
    "expired",
    "disappeared",
    "vanished",
    "delayed",
    "overdue",
    "overcharged",
    "twice",
    "duplicate",
    "outdated",
    "disconnects",
    "leaks",
    "overheats",
    "flickers",
    "garbled",
    "gibberish",
    "bug",
    "glitch",
    "worse",
];

/// How people say that something works, or works again.
pub(crate) const WORKS: &[&str] = &[
    "works",
    "fixed",
    "solved",
    "resolved",
    "sorted",
    "restored",
    "recovered",
    "running",
    "normal",
    "fine",
    "perfect",
    "perfectly",
    "success",
    "successful",
    "smoothly",
    "helped",
    "correct",
];

/// Small words inside a name: "Anna de Vries".
pub(crate) const NAME_PARTICLES: &[&str] = &[
    "de", "den", "der", "van", "von", "la", "le", "du", "da", "di", "of", "the",
];

/// Names with a capital that name no person, place or thing.
pub(crate) const DATES: &[&str] = &[
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    // Not "jan", which is a first name as well.
    "feb",
    "mar",
    "apr",
    "jun",
    "jul",
    "aug",
    "sep",
    "sept",
    "oct",
    "nov",
    "dec",
];

/// Words that are written with a full stop: "order no. 12".
pub(crate) const ABBREVIATIONS: &[&str] = &[
    "no", "nr", "ref", "approx", "mr", "mrs", "ms", "dr", "st", "inv", "acc", "max", "min",
];

/// Words that say the same about the value next to them, with the word they are read as.
pub(crate) const SAME_CLUES: &[(&[&str], &str)] = &[
    (
        &[
            "euro", "euros", "eur", "dollar", "dollars", "usd", "pound", "pounds", "gbp", "cad",
            "aud", "chf", "bucks", "quid",
        ],
        "currency",
    ),
    (&["nr", "num"], "number"),
    (&["inv"], "invoice"),
    (
        &["need", "want", "take", "buy", "purchase", "send", "supply"],
        "need",
    ),
    (
        &[
            "regards",
            "sincerely",
            "faithfully",
            "cheers",
            "thanks",
            "wishes",
        ],
        "regards",
    ),
];

/// Numbers as words. "hundred" and up multiply what is in front of them.
pub(crate) const NUMBERS: &[(&str, f64)] = &[
    ("zero", 0.0),
    ("one", 1.0),
    ("two", 2.0),
    ("three", 3.0),
    ("four", 4.0),
    ("five", 5.0),
    ("six", 6.0),
    ("seven", 7.0),
    ("eight", 8.0),
    ("nine", 9.0),
    ("ten", 10.0),
    ("eleven", 11.0),
    ("twelve", 12.0),
    ("thirteen", 13.0),
    ("fourteen", 14.0),
    ("fifteen", 15.0),
    ("sixteen", 16.0),
    ("seventeen", 17.0),
    ("eighteen", 18.0),
    ("nineteen", 19.0),
    ("twenty", 20.0),
    ("thirty", 30.0),
    ("forty", 40.0),
    ("fifty", 50.0),
    ("sixty", 60.0),
    ("seventy", 70.0),
    ("eighty", 80.0),
    ("ninety", 90.0),
];

/// Who a description is about: "user says hello".
pub(crate) const SUBJECTS: &[&str] = &[
    "user", "customer", "client", "someone", "person", "visitor", "caller", "sender",
];

/// What the subject does. Longest first where one starts with another.
pub(crate) const DESCRIPTION_VERBS: &[&str] = &[
    "is asking about",
    "is asking for",
    "is asking to",
    "is asking",
    "is looking for",
    "asks about",
    "asks for",
    "asks if",
    "asks to",
    "asks",
    "would like to",
    "would like",
    "wants to",
    "wants",
    "needs to",
    "needs",
    "complains about",
    "complains that",
    "complains",
    "inquires about",
    "wishes to",
    "tries to",
    "says",
    "requests",
    "mentions",
    "reports",
];

/// Last part of a name that is code even with one part before it: `TimeoutException`.
pub(crate) const CODE_ENDINGS: &[&str] = &["Error", "Exception"];

/// Words and phrases that mean the same, in conversation or in logs. The first is canonical.
/// Only include groups that hold regardless of domain.
pub(crate) const SYNONYMS: &[&[&str]] = &[
    &["hello", "hi", "hey", "hiya", "howdy", "greetings"],
    &["goodbye", "bye", "farewell", "see you later", "see ya"],
    &["thanks", "thank you", "thx", "cheers", "appreciate it"],
    &["refund", "money back", "reimburse", "reimbursement"],
    &["buy", "purchase"],
    &[
        "phone",
        "telephone",
        "smartphone",
        "cellphone",
        "cell phone",
        "mobile phone",
    ],
    &["email", "e mail", "mail address"],
    &["password", "passcode"],
    &["login", "log in", "sign in", "log on", "signin", "logon"],
    &[
        "broken",
        "not working",
        "does not work",
        "doesnt work",
        "stopped working",
    ],
    &["repair", "fix"],
    &["delete", "erase"],
    &["photo", "picture"],
    &["website", "site", "web site"],
    &["movie", "film"],
    &["vacation", "holiday"],
    &["car", "automobile"],
    &["quick", "fast"],
    &["begin", "start"],
    // Not being able to is a failure, not a negation of what follows.
    &[
        "fail",
        "failure",
        "unable to",
        "unable",
        "can not",
        "could not",
        "nobody can",
        "nobody could",
        "no one can",
        "no one could",
    ],
    &["timeout", "time out", "timed out", "etimedout"],
    &["connection refused", "econnrefused"],
    &["connection reset", "econnreset"],
    &["no space left", "enospc"],
    &["null pointer", "null reference"],
    &["database", "db"],
    &["configuration", "config"],
    &["authentication", "auth"],
    &["parameter", "param"],
    &["directory", "dir"],
    &["memory", "mem"],
    &["error", "err"],
    &["documentation", "docs"],
    &["request", "req"],
];
