//! Log routing: is a line an error, and if so, what kind? Only the public API.

use sortline::{Config, Intent, Route, Router};

const USER: &[&str] = &[
    "invalid email address",
    "missing required field",
    "wrong password",
    "404 not found",
    "400 bad request",
    r#""GET / HTTP/1.1" 404"#,
    "permission denied for user",
];
const SYSTEM: &[&str] = &[
    "out of memory",
    "no space left on device",
    "connection refused",
    "failed to connect to the database",
    "connection timed out",
    "503 service unavailable",
];
const APPLICATION: &[&str] = &[
    "null pointer exception",
    "index out of bounds",
    "unhandled exception",
    "500 internal server error",
    r#""GET / HTTP/1.1" 500"#,
    "failed to parse json",
    "division by zero",
];
const ACTIVITY: &[&str] = &[
    "server started on port 8080",
    "job finished",
    "request completed with status 200",
    r#""GET / HTTP/1.1" 200"#,
    "user logged in",
];

fn error_kinds() -> [Route; 3] {
    [
        ("user", USER),
        ("system", SYSTEM),
        ("application", APPLICATION),
    ]
    .map(|(name, examples)| Route::new(name).when(Intent::new(examples.to_vec())))
}

#[test]
fn routes_errors_and_then_their_kind() {
    let router = Router::new(Config {
        routes: vec![
            Route::new("error").routes(error_kinds()),
            Route::new("activity").when(Intent::new(ACTIVITY.to_vec())),
        ],
        ..Config::default()
    })
    .expect("valid routes");
    let testcases = [
        (
            r#"10.2.0.14 - - "GET /api/orders/99231 HTTP/1.1" 404 153"#,
            Some("error.user"),
        ),
        (
            r#"{"level":"warn","ts":1761999301,"msg":"missing required field","param":"customerId"}"#,
            Some("error.user"),
        ),
        (
            "ERROR: permission denied for user report_ro on table invoices",
            Some("error.user"),
        ),
        (
            "2026-11-02T08:20:11.002Z ERROR java.sql.SQLTimeoutException: Connection to 10.0.4.17:5432 timed out after 30000ms",
            Some("error.system"),
        ),
        (
            "Error: ENOSPC: no space left on device, write '/data/tmp/9b1c2a'",
            Some("error.system"),
        ),
        (
            "java.lang.OutOfMemoryError: Java heap space",
            Some("error.system"),
        ),
        (
            "could not connect to database server: connection refused",
            Some("error.system"),
        ),
        (
            "2026-11-02 08:31:40.771 ERROR [worker-2] java.lang.NullPointerException",
            Some("error.application"),
        ),
        (
            r#"10.2.0.14 - - "POST /api/checkout HTTP/1.1" 500 87"#,
            Some("error.application"),
        ),
        (
            "2026-11-02 08:40:00,001 INFO scheduler - Job nightly-export finished in 5312 ms",
            Some("activity"),
        ),
        (
            r#"10.2.0.14 - - "GET /health HTTP/1.1" 200 2"#,
            Some("activity"),
        ),
        ("cache refreshed: 1822 entries", None),
    ];
    let failures: Vec<String> = testcases
        .iter()
        .map(|(line, expected)| (line, expected, router.route(&(*line).into())))
        .filter(|(_, expected, decision)| decision.route != **expected)
        .map(|(line, expected, decision)| {
            let scores: Vec<(&str, f64)> = decision
                .candidates
                .iter()
                .map(|c| (c.route, c.confidence))
                .collect();
            format!("{line}\n  expected {expected:?}, got {scores:.2?}")
        })
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn ids_and_timestamps_do_not_change_the_score() {
    let router = Router::new(Config {
        routes: error_kinds().into(),
        ..Config::default()
    })
    .expect("valid routes");
    let confidence = |line: &str| router.route(&line.into()).confidence;
    let bare = "upstream connection refused";
    let testcases = [
        "2026-11-02T08:20:11.002Z upstream connection refused",
        "upstream connection refused 10.0.4.17:6379",
        "[882123.112] upstream connection refused 0x7f3a9c",
        "9f86d081884c7d65 upstream connection refused",
    ];
    for line in testcases {
        assert_eq!(confidence(line), confidence(bare), "{line}");
    }
}
