//! What the engine knows about English. Plain data, no logic.

/// Words that carry grammar or politeness, not intent. They still count, but little.
pub(crate) const COMMON: &str = "a about again also am an and any are as at be been being but by \
can could did do does doing for from get give go had has have having he her here hey him his how i if in \
into is it its just know let like may me might mine more much must my need now of ok okay on one or \
our out please really she should so some tell than thank thanks that the their them then there these \
they thing this those to too up us use very want was way we were what when where which who why will \
with would you your yours yes";

/// Contractions, with and without the apostrophe.
pub(crate) const CONTRACTIONS: &[(&str, &str)] = &[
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
