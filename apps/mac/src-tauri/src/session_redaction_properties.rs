use super::SessionRedactor;
use proptest::prelude::*;
use serde_json::{json, Value};

fn config() -> ProptestConfig {
    ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

fn prose() -> impl Strategy<Value = String> {
    prop_oneof![
        "[ -~]{0,40}",
        "[a-z ,.!?()\\[\\]/]{0,40}",
        "[ -~\n\t\"\\\\]{0,40}",
        any::<String>().prop_map(|s| s.chars().take(20).collect()),
    ]
}

fn alnum(len: std::ops::RangeInclusive<usize>) -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            Just('a'),
            Just('Z'),
            Just('7'),
            Just('q'),
            Just('X'),
            Just('0')
        ],
        len,
    )
    .prop_map(|chars| chars.into_iter().collect())
}

#[derive(Clone, Debug)]
struct Credential {
    text: String,
    secret: String,
}

fn credential() -> impl Strategy<Value = Credential> {
    let token = |prefix: &'static str, len| {
        alnum(len).prop_map(move |body| Credential {
            text: format!("{prefix}{body}"),
            secret: body,
        })
    };
    prop_oneof![
        token("sk-", 20..=48),
        token("ghp_", 20..=40),
        token("gho_", 20..=40),
        token("github_pat_", 20..=60),
        "[A-Z0-9]{16}".prop_map(|body| Credential {
            text: format!("AKIA{body}"),
            secret: body,
        }),
        alnum(35..=35).prop_map(|body| Credential {
            text: format!("AIza{body}"),
            secret: body,
        }),
        token("xoxb-", 10..=40),
        token("sk_live_", 16..=40),
        token("rk_live_", 16..=40),
        alnum(24..=60).prop_map(|body| Credential {
            text: format!("Bearer {body}"),
            secret: body,
        }),
        "[0-9a-f]{64}".prop_map(|body| Credential {
            text: format!("https://orka.example/handoff/{body}"),
            secret: body,
        }),
        alnum(24..=60).prop_map(|body| Credential {
            text: format!("-----BEGIN PRIVATE KEY-----\n{body}\n-----END PRIVATE KEY-----"),
            secret: body,
        }),
        (
            prop_oneof![
                Just("API_KEY"),
                Just("GITHUB_TOKEN"),
                Just("db_password"),
                Just("client-secret"),
                Just("X-Api-Key"),
            ],
            prop_oneof![Just("="), Just(": "), Just(" = ")],
            alnum(12..=40),
        )
            .prop_map(|(name, op, body)| Credential {
                text: format!("\n{name}{op}{body}\n"),
                secret: body,
            }),
        (
            prop_oneof![Just("password"), Just("apiKey"), Just("access_token")],
            alnum(12..=40),
        )
            .prop_map(|(name, body)| Credential {
                text: format!("{{\"{name}\":\"{body}\"}}"),
                secret: body,
            }),
    ]
}

/// Text that mixes prose, credentials and JSON-encoded copies of both, the
/// way a session transcript does.
fn transcript() -> impl Strategy<Value = String> {
    proptest::collection::vec(
        prop_oneof![
            prose(),
            credential().prop_map(|c| c.text),
            credential().prop_map(|c| serde_json::to_string(&c.text).unwrap()),
            (prose(), credential())
                .prop_map(|(p, c)| json!({ "text": format!("{p} {}", c.text) }).to_string()),
        ],
        0..6,
    )
    .prop_map(|parts| parts.join(" "))
}

fn json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i32>().prop_map(|n| json!(n)),
        transcript().prop_map(Value::String),
    ];
    leaf.prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            proptest::collection::vec(
                (
                    prop_oneof![
                        "[a-z]{1,8}",
                        Just("password".to_string()),
                        Just("api_key".to_string()),
                        Just("token".to_string()),
                    ],
                    inner
                ),
                0..4
            )
            .prop_map(|fields| Value::Object(fields.into_iter().collect())),
        ]
    })
}

proptest! {
    #![proptest_config(config())]

    /// #92 blocks an upload whenever `text(bytes) != bytes`, so redaction has
    /// to be a fixed point. Otherwise a snapshot that was already redacted is
    /// refused forever and the queued upload never leaves the Mac.
    #[test]
    fn redacting_text_twice_changes_nothing(input in transcript()) {
        let once = SessionRedactor::text(&input);
        prop_assert_eq!(SessionRedactor::text(&once), once);
    }

    /// #76 and #92: whatever `redact` produces for a JSON record must pass the
    /// upload guard after it is encoded, because the guard reads the bytes.
    #[test]
    fn a_redacted_record_passes_the_upload_guard(mut value in json_value()) {
        SessionRedactor::redact(&mut value);
        let line = serde_json::to_string(&value).unwrap();
        prop_assert!(SessionRedactor::check_upload(line.as_bytes()).is_ok(), "{}", line);
    }

    /// #76: no recognized credential survives, wherever it sits in prose and
    /// whether it is raw or JSON encoded. An unmatched quote earlier on the
    /// line, as in a pasted error message, must not hide it.
    #[test]
    fn a_recognized_credential_never_survives(
        before in prose(),
        after in prose(),
        credential in credential(),
        stray_quote in any::<bool>(),
        encoded in any::<bool>(),
    ) {
        let quote = if stray_quote { "\"" } else { "" };
        let raw = format!("{before}{quote} {} {after}", credential.text);
        let input = if encoded { serde_json::to_string(&raw).unwrap() } else { raw };
        let output = SessionRedactor::text(&input);
        prop_assert!(!output.contains(&credential.secret), "{} -> {}", input, output);
    }

    /// #76: sessions without a secret keep their exact bytes, so their hash
    /// does not change and they are not uploaded again.
    #[test]
    fn text_without_a_secret_keeps_its_bytes(
        words in proptest::collection::vec(
            prop_oneof![
                Just("fix"), Just("the"), Just("sidebar"), Just("test"), Just("cargo"),
                Just("\"quoted\""), Just("{\"role\":\"user\"}"), Just("path/to/file.rs"),
                Just("42"), Just("\n"), Just("é"), Just("—"), Just("`code`"),
            ],
            0..30,
        ),
    ) {
        let input = words.join(" ");
        prop_assert_eq!(SessionRedactor::text(&input), input);
    }
}
