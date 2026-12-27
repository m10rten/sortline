//! Routes, subroutes, rules and clash detection. Only the public API.

use std::time::{Duration, SystemTime};

use sortline::{
    Clash, Condition, Config, ConfigError, Input, Intent, Route, Router, Value, and, field, not, or,
};

fn router(routes: impl Into<Vec<Route>>) -> Result<Router, ConfigError> {
    Router::new(Config {
        routes: routes.into(),
        ..Config::default()
    })
}

fn refund() -> Intent {
    Intent::new(["I want a refund", "give me my money back"])
}

fn hello() -> Intent {
    Intent::new(["user says hello", "good morning"])
}

#[test]
fn field_operators() {
    let date = |days: u64| SystemTime::UNIX_EPOCH + Duration::from_secs(days * 86_400);
    let input = Input::new("Hello there")
        .with("plan", "Enterprise")
        .with("total", 100)
        .with("vip", true)
        .with("date", date(10))
        .with("tags", vec!["Urgent", "billing"])
        .with("nothing", Value::Null)
        .with("path", "100%_done");
    let testcases: Vec<(Condition, bool)> = vec![
        (field("plan").eq("enterprise"), true),
        (field("plan").case_sensitive().eq("enterprise"), false),
        (field("plan").case_sensitive().eq("Enterprise"), true),
        (field("plan").ne("free"), true),
        (field("missing").eq("free"), false),
        (field("missing").ne("free"), true),
        (field("plan").is_in(["free", "enterprise"]), true),
        (field("plan").not_in(["free", "enterprise"]), false),
        (field("missing").not_in(["free"]), true),
        (field("total").eq(100), true),
        (field("total").eq("100"), false),
        (field("vip").eq(true), true),
        (field("total").gt(100), false),
        (field("total").gte(100), true),
        (field("total").lt(100), false),
        (field("total").lte(100), true),
        (field("total").between(100, 200), true),
        (field("total").between(100.5, 200.0), false),
        (field("total").gt("50"), false),
        (field("plan").gt(50), false),
        (field("missing").lt(50), false),
        (field("date").gt(date(9)), true),
        (field("date").between(date(1), date(9)), false),
        (field("date").gt(9), false),
        (field("plan").like("enter%"), true),
        (field("plan").like("%PRI_E"), true),
        (field("plan").like("enter"), false),
        (field("path").like(r"100\%\_%"), true),
        (field("plan").like(r"%\%%"), false),
        (field("plan").contains("PRISE"), true),
        (field("tags").contains("urgent"), true),
        (field("tags").contains("urg"), false),
        (field("plan").starts_with("enter"), true),
        (field("plan").ends_with("enter"), false),
        (field("nothing").is_null(), true),
        (field("missing").is_null(), true),
        (field("plan").is_not_null(), true),
        (field("text").starts_with("hello"), true),
    ];
    for (condition, expected) in testcases {
        let label = format!("{condition:?}");
        let router = router([Route::new("route").when(condition)]).expect("valid route");
        assert_eq!(router.route(&input).matched, expected, "{label}");
    }
}

#[test]
fn combines_matches_and_confidence() {
    let yes = || field("a").eq(1);
    let no = || field("a").eq(2);
    let input = Input::new("a refund please").with("a", 1);
    let alone = router([Route::new("route").when(refund())])
        .expect("valid route")
        .route(&input)
        .confidence;
    assert!(alone > 0.5 && alone < 1.0, "{alone}");
    let testcases = [
        (and([yes(), refund().into()]), true, alone),
        (and([no(), refund().into()]), false, 0.0),
        (or([no(), refund().into()]), true, alone),
        (or([yes(), refund().into()]), true, 1.0),
        (or([no(), no()]), false, 0.0),
        (not(no()), true, 1.0),
        (not(refund().into()), false, 1.0 - alone),
        (not(and([yes(), not(refund().into())])), true, alone),
        // Below its own threshold: the score is kept, and it does not lift the alternative.
        (refund().threshold(0.99), false, alone),
        (and([yes(), refund().threshold(0.99)]), false, alone),
        (or([no(), refund().threshold(0.99)]), false, alone),
    ];
    for (condition, matched, confidence) in testcases {
        let label = format!("{condition:?}");
        let router = router([Route::new("route").when(condition)]).expect("valid route");
        let decision = router.route(&input);
        let candidate = &decision.candidates[0];
        assert_eq!(candidate.matched, matched, "{label}");
        assert!((candidate.confidence - confidence).abs() < 1e-9, "{label}");
    }
}

#[test]
fn picks_by_priority_then_confidence_then_order() {
    let certain = || field("text").is_not_null();
    let testcases = [
        (
            "confidence",
            vec![
                Route::new("intent").when(refund()),
                Route::new("rule").when(certain()),
            ],
            ["rule", "intent"],
        ),
        (
            "priority over confidence",
            vec![
                Route::new("rule").when(certain()),
                Route::new("intent").when(refund()).priority(1),
            ],
            ["intent", "rule"],
        ),
        (
            "order",
            vec![
                Route::new("first").when(certain()),
                Route::new("second").when(certain()),
            ],
            ["first", "second"],
        ),
        (
            "priority does not help a route that does not match",
            vec![
                Route::new("rule").when(certain()),
                Route::new("intent").when(hello()).priority(1),
            ],
            ["rule", "intent"],
        ),
    ];
    for (name, routes, expected) in testcases {
        let router = router(routes).expect("valid routes");
        let decision = router.route(&"a refund please".into());
        let order: Vec<&str> = decision.candidates.iter().map(|c| c.route).collect();
        assert_eq!(order, expected, "{name}");
        assert_eq!(decision.route, Some(expected[0]), "{name}");
    }
}

#[test]
fn explains_the_decision() {
    let router = Router::new(Config {
        routes: vec![
            Route::new("greeting").when(hello()),
            Route::new("refund").when(and([field("channel").eq("email"), refund().into()])),
        ],
        fallback: Some("human".into()),
        ..Config::default()
    })
    .expect("valid routes");

    let message = Input::new("can I get my money back").with("channel", "email");
    let decision = router.route(&message);
    let evidence = &decision.candidates[0].evidence;
    assert_eq!(evidence[0].condition, r#"field("channel").eq("email")"#);
    assert_eq!(
        evidence[1].condition,
        r#"intent.like("I want a refund", "give me my money back")"#
    );
    assert_eq!(evidence[1].terms[0], "money back");

    let decision = router.route(&"what is the weather like".into());
    assert_eq!(
        (decision.matched, decision.route, decision.confidence),
        (false, Some("human"), 0.0)
    );
}

/// `error` learns from its subroutes, `payment` has a condition of its own.
fn tree() -> Router {
    let kinds = [
        Route::new("user").when(Intent::new(["wrong password", "invalid email address"])),
        Route::new("system").when(Intent::new(["out of memory", "connection refused"])),
    ];
    let payment = [
        Route::new("refund").when(refund()).routes([
            Route::new("large").when(field("total").gte(1000)),
            Route::new("small").when(field("total").lt(1000)),
        ]),
        Route::new("invoice").when(Intent::new(["send me the invoice"])),
    ];
    router([
        Route::new("error").routes(kinds),
        Route::new("payment")
            .when(field("topic").eq("payment"))
            .routes(payment),
        Route::new("activity").when(Intent::new(["job finished", "server started"])),
    ])
    .expect("valid routes")
}

#[test]
fn routes_through_levels() {
    let router = tree();
    let payment = |text: &str| Input::new(text).with("topic", "payment");
    let testcases = [
        (Input::new("wrong password for bob"), Some("error.user")),
        (Input::new("connection refused"), Some("error.system")),
        (Input::new("job finished"), Some("activity")),
        (
            payment("I want a refund").with("total", 5000),
            Some("payment.refund.large"),
        ),
        (
            payment("I want a refund").with("total", 50),
            Some("payment.refund.small"),
        ),
        // Stops at the deepest route that matches.
        (payment("I want a refund"), Some("payment.refund")),
        (payment("something else entirely"), Some("payment")),
        // A subroute is out of reach when its parent does not match.
        (Input::new("I want a refund").with("total", 50), None),
        (Input::new("what is for lunch"), None),
    ];
    for (input, expected) in testcases {
        assert_eq!(router.route(&input).route, expected, "{input:?}");
    }
}

#[test]
fn chooses_by_confidence() {
    let certain = Input::new("I want a refund");
    let likely = Input::new("a refund please");
    let bands = vec![
        Route::new("pay").when(refund()).threshold(0.9).priority(1),
        Route::new("confirm").when(refund()),
    ];
    let learned = vec![
        Route::new("money")
            .threshold(0.9)
            .routes([Route::new("refund").when(refund())]),
    ];
    let own = vec![
        Route::new("refund")
            .when(refund().threshold(0.5))
            .threshold(0.9),
    ];
    let testcases = [
        ("one intent, two routes", bands, "pay", Some("confirm")),
        ("learned from subroutes", learned, "money.refund", None),
        (
            "the intent's own comes first",
            own,
            "refund",
            Some("refund"),
        ),
    ];
    for (name, routes, when_certain, when_likely) in testcases {
        let router = router(routes).expect("valid routes");
        assert_eq!(router.route(&certain).route, Some(when_certain), "{name}");
        assert_eq!(router.route(&likely).route, when_likely, "{name}");
    }
}

#[test]
fn a_path_is_as_confident_as_its_weakest_route() {
    let router = tree();
    let input = Input::new("a refund please")
        .with("topic", "payment")
        .with("total", 50);
    let decision = router.route(&input);
    let confidence = |route: &str| {
        let found = decision.candidates.iter().find(|c| c.route == route);
        found.expect("candidate of a visited level").confidence
    };
    assert_eq!(decision.route, Some("payment.refund.small"));
    assert_eq!(confidence("payment"), 1.0);
    assert_eq!(confidence("payment.refund.small"), 1.0);
    assert!(confidence("payment.refund") < 1.0);
    assert_eq!(decision.confidence, confidence("payment.refund"));
    assert!(
        decision
            .candidates
            .iter()
            .all(|c| !c.route.starts_with("error."))
    );
}

#[test]
fn rejects_clashing_routes() {
    let overlap = |a: &str, b: &str| Clash::Overlap {
        routes: (a.into(), b.into()),
        example: "user says hello".into(),
    };
    let unreachable = |route: &str, winner: &str| Clash::Unreachable {
        route: route.into(),
        winner: winner.into(),
    };
    let one = || Intent::new(["user says hello"]);
    let with = |rule: Condition| and([one().into(), rule]);
    let pair = |a: Condition, b: Condition| vec![Route::new("a").when(a), Route::new("b").when(b)];
    let testcases: Vec<(&str, Vec<Route>, Vec<Clash>)> = vec![
        (
            "same intent",
            pair(one().into(), one().into()),
            vec![overlap("a", "b")],
        ),
        (
            "synonym",
            pair(one().into(), Intent::new(["user says hi"]).into()),
            vec![overlap("a", "b")],
        ),
        (
            "different intents",
            pair(one().into(), refund().into()),
            vec![],
        ),
        (
            "adjoining ranges",
            pair(with(field("d").lt(5)), with(field("d").gte(5))),
            vec![],
        ),
        (
            "ranges that share a bound",
            pair(with(field("d").lte(5)), with(field("d").gte(5))),
            vec![overlap("a", "b")],
        ),
        (
            "ranges that overlap",
            pair(with(field("d").gt(5)), with(field("d").lt(10))),
            vec![overlap("a", "b")],
        ),
        (
            "different values",
            pair(with(field("c").eq("x")), with(field("c").eq("y"))),
            vec![],
        ),
        (
            "values that differ in case only",
            pair(with(field("c").eq("x")), with(field("c").eq("X"))),
            vec![overlap("a", "b")],
        ),
        (
            "lists that share a value",
            pair(
                with(field("c").is_in(["x", "y"])),
                with(field("c").is_in(["y", "z"])),
            ),
            vec![overlap("a", "b")],
        ),
        (
            "a rule and its negation",
            pair(
                with(field("c").contains("x")),
                with(not(field("c").contains("x"))),
            ),
            vec![],
        ),
        (
            "different fields",
            pair(with(field("c").eq("x")), with(field("d").eq("y"))),
            vec![overlap("a", "b")],
        ),
        (
            "a rule on one side",
            pair(with(field("c").eq("x")), one().into()),
            vec![overlap("a", "b")],
        ),
        (
            "one alternative overlaps",
            pair(
                with(or([field("c").eq("x"), field("c").eq("y")])),
                with(field("c").eq("y")),
            ),
            vec![overlap("a", "b")],
        ),
        (
            "specific route first",
            vec![
                Route::new("a").when(with(field("c").eq("x"))).priority(1),
                Route::new("b").when(one()),
            ],
            vec![],
        ),
        (
            "specific route first, with more values than are compared",
            vec![
                Route::new("a")
                    .when(with(or((0..300).map(|id| field("id").eq(id)))))
                    .priority(1),
                Route::new("b").when(one()),
            ],
            vec![],
        ),
        (
            "general route first",
            vec![
                Route::new("a").when(one()).priority(1),
                Route::new("b").when(with(field("c").eq("x"))),
            ],
            vec![unreachable("b", "a")],
        ),
        (
            "lower confidence first",
            vec![
                Route::new("a").when(one()).priority(1),
                Route::new("b").when(one()).threshold(0.9),
            ],
            vec![unreachable("b", "a")],
        ),
        (
            "every level, all at once",
            vec![
                Route::new("a")
                    .when(field("c").eq("x"))
                    .routes(pair(one().into(), one().into())),
                Route::new("b")
                    .when(field("c").eq("y"))
                    .routes(pair(one().into(), one().into())),
            ],
            vec![overlap("a.a", "a.b"), overlap("b.a", "b.b")],
        ),
        (
            "same intent under different parents",
            vec![
                Route::new("a")
                    .when(field("c").eq("x"))
                    .routes([Route::new("greet").when(one())]),
                Route::new("b")
                    .when(field("c").eq("y"))
                    .routes([Route::new("greet").when(one())]),
            ],
            vec![],
        ),
    ];
    for (name, routes, expected) in testcases {
        let clashes = match router(routes) {
            Ok(_) => vec![],
            Err(ConfigError::Clashes(clashes)) => clashes,
            Err(other) => panic!("{name}: {other}"),
        };
        assert_eq!(clashes, expected, "{name}");
    }
}

#[test]
fn rejects_unusable_configuration() {
    let route = |name: &str| Route::new(name).when(hello());
    let nested = |child: Route| vec![Route::new("a").when(hello()).routes([child])];
    let none: [Condition; 0] = [];
    let testcases = [
        (vec![], ConfigError::NoRoutes),
        (vec![route("")], ConfigError::InvalidName(String::new())),
        (vec![route("a.b")], ConfigError::InvalidName("a.b".into())),
        (
            vec![route("a"), route("a")],
            ConfigError::DuplicateName("a".into()),
        ),
        (
            vec![route("human")],
            ConfigError::DuplicateName("human".into()),
        ),
        (
            nested(Route::new("b")),
            ConfigError::NoCondition("a.b".into()),
        ),
        (
            // One child has no examples, so the parent can not learn when to match.
            vec![Route::new("a").routes([route("b"), Route::new("c").when(field("x").eq(1))])],
            ConfigError::NoCondition("a".into()),
        ),
        (
            nested(Route::new("b").when(and(none))),
            ConfigError::Empty("a.b".into()),
        ),
        (
            vec![Route::new("a").when(field("x").is_in([0; 0]))],
            ConfigError::Empty("a".into()),
        ),
        (
            vec![Route::new("a").when(Intent::new([""; 0]))],
            ConfigError::Empty("a".into()),
        ),
        (
            vec![route("a"), Route::new("b").when(Intent::new(["user says"]))],
            ConfigError::EmptyPhrase {
                route: "b".into(),
                phrase: "user says".into(),
            },
        ),
        (
            vec![Route::new("a").when(hello().threshold(1.5))],
            ConfigError::InvalidThreshold(Some("a".into())),
        ),
        (
            vec![route("a").threshold(-0.1)],
            ConfigError::InvalidThreshold(Some("a".into())),
        ),
        (
            vec![route("a").priority(f64::NAN)],
            ConfigError::InvalidPriority("a".into()),
        ),
    ];
    for (routes, expected) in testcases {
        let result = Router::new(Config {
            routes,
            fallback: Some("human".into()),
            ..Config::default()
        });
        assert_eq!(result.err(), Some(expected));
    }
}
