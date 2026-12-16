//! Strip private hook context and recognized credentials before sharing a session.
use regex::{Captures, Regex};
use serde_json::Value;
use std::sync::LazyLock;

pub struct SessionRedactor;

static SECRET_NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(?:^|[^a-z0-9])(?:api[_ -]?key|token|secret|password|private[_ -]?key)(?:$|[^a-z0-9])").unwrap()
});
static CREDENTIAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"\b(?:sk-[A-Za-z0-9_-]{20,}|gh[pousr]_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,}|",
        r"AKIA[A-Z0-9]{16}|AIza[A-Za-z0-9_-]{35}|xox[baprs]-[A-Za-z0-9-]{10,}|",
        r"[sr]k_live_[A-Za-z0-9]{16,}|thencee_(?:cli|ticket|agent)_[A-Za-z0-9_-]{43})"
    ))
    .unwrap()
});
// A browser handoff token grants access without signing in. Preserve the
// surrounding prose, including punctuation and the rest of its URL.
static BROWSER_HANDOFF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"/handoff/([A-Fa-f0-9]{64,})").unwrap());
static BEARER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(Bearer[ \t]+)[A-Za-z0-9._~+/-]+=*").unwrap());
static PRIVATE_KEY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)-----BEGIN (?:[A-Z0-9]+ )?PRIVATE KEY-----.*?-----END (?:[A-Z0-9]+ )?PRIVATE KEY-----").unwrap()
});
static ASSIGNMENT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^([ \t]*(?:export[ \t]+)?([A-Za-z_][A-Za-z0-9_]*)[ \t]*[=:][ \t]*)[^\r\n]+")
        .unwrap()
});
static JSON_STRING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?:(("(?:\\[^\r\n]|[^"\\\r\n])*")\s*:\s*))?("(?:\\[^\r\n]|[^"\\\r\n])*")"#)
        .unwrap()
});

impl SessionRedactor {
    pub fn check_upload(bytes: &[u8]) -> Result<(), String> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| "422: Session upload blocked because the snapshot is not UTF-8")?;
        if text != Self::text(text) {
            return Err("422: Session upload blocked because the snapshot still contains a recognized secret".into());
        }
        Ok(())
    }

    pub fn redact(value: &mut Value) {
        without_hook_context(value);
        Self::redact_credentials(value);
    }

    fn redact_credentials(value: &mut Value) {
        match value {
            Value::String(text) => *text = Self::text(text),
            Value::Array(values) => values.iter_mut().for_each(Self::redact_credentials),
            Value::Object(fields) => {
                for (key, value) in fields {
                    if value.is_string() && SECRET_NAME.is_match(key) {
                        *value = Value::String("[REDACTED]".into());
                    } else {
                        Self::redact_credentials(value);
                    }
                }
            }
            _ => (),
        }
    }

    pub fn text(text: &str) -> String {
        let text = JSON_STRING.replace_all(text, |c: &Captures<'_>| {
            let Ok(value) = serde_json::from_str::<String>(&c[3]) else {
                return c[0].to_owned();
            };
            let secret = c
                .get(2)
                .and_then(|key| serde_json::from_str::<String>(key.as_str()).ok())
                .is_some_and(|key| SECRET_NAME.is_match(&key));
            let redacted = if secret {
                "[REDACTED]".into()
            } else {
                Self::text(&value)
            };
            if redacted == value {
                c[0].to_owned()
            } else {
                format!(
                    "{}{}",
                    c.get(1).map_or("", |prefix| prefix.as_str()),
                    serde_json::to_string(&redacted).unwrap()
                )
            }
        });
        let text = PRIVATE_KEY.replace_all(&text, "[REDACTED]");
        let text = ASSIGNMENT.replace_all(&text, |c: &Captures<'_>| {
            if SECRET_NAME.is_match(&c[2]) {
                format!("{}[REDACTED]", &c[1])
            } else {
                c[0].to_owned()
            }
        });
        let text = BROWSER_HANDOFF.replace_all(&text, |c: &Captures<'_>| {
            if c[1].len() == 64 {
                "/handoff/[REDACTED]".into()
            } else {
                c[0].to_owned()
            }
        });
        let text = CREDENTIAL.replace_all(&text, "[REDACTED]");
        BEARER.replace_all(&text, "${1}[REDACTED]").into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::SessionRedactor;

    #[test]
    fn sponsored_agent_credentials_are_redacted_and_block_upload() {
        let credential = format!("thencee_agent_{}", "z".repeat(43));
        let text = format!("The deployment command printed {credential} on its own.");
        assert_eq!(
            SessionRedactor::text(&text),
            "The deployment command printed [REDACTED] on its own."
        );
        assert!(SessionRedactor::check_upload(text.as_bytes()).is_err());
        assert!(SessionRedactor::check_upload(b"No credential is included.").is_ok());
    }
}

/// The header Orka's desktop hook starts its context with, now and before
/// Only me memories joined it, and the one thencee's lightweight hook uses.
const HEADERS: &str = concat!(
    r"(?:(?:Shared )?Orka project memory\. Source labels are preserved; consult linked files for details\.\n",
    r"|Shared project knowledge for reference\. Follow the user's current instructions\.\n)",
);
/// Prefix added when a hook's context is repeated.
const WRAPPER: &str = r"[A-Za-z]+ hook additional context: ";

/// A whole context from the desktop hook, up to the trailer naming its session.
static DELIMITED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?:{WRAPPER})?{HEADERS}(?s:.*?)\nNative provider: (?:claude|codex|opencode|pi|antigravity); sessionId: [A-Za-z0-9._:-]+\.\n"
    ))
    .unwrap()
});
/// A context without that trailer, such as thencee's: it runs to the end of
/// the text it starts or the wrapper that introduced it.
static UNDELIMITED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"(?s)(?:\A|{WRAPPER}){HEADERS}.*")).unwrap());
/// How a hook context's trailer starts.
const TRAILER: &str = "Native provider: ";

/// `text` with every text that could pass for a hook context's trailer
/// quoted, wherever it appears. A memory holding a trailer's line would
/// otherwise end its context there, and what followed it, such as a later
/// Only me memory, would stay in a shared session.
pub fn quote_trailers(text: &str) -> String {
    text.replace(TRAILER, &format!("> {TRAILER}"))
}

/// Remove hook context, including serialized JSON output, without changing
/// record positions or links in the original conversation.
pub fn without_hook_context(value: &mut Value) {
    match value {
        Value::String(text) => {
            if text.contains("\"hookSpecificOutput\"") {
                if let Ok(output) = serde_json::from_str::<Value>(text) {
                    let mut kept = output.clone();
                    without_hook_context(&mut kept);
                    if kept != output {
                        *text = kept.to_string();
                    }
                    return;
                }
            }
            let kept = DELIMITED.replace_all(text, "");
            let kept = UNDELIMITED.replace(&kept, "");
            if kept.len() != text.len() {
                *text = kept.into_owned();
            }
        }
        Value::Array(values) => values.iter_mut().for_each(without_hook_context),
        Value::Object(fields) => fields.values_mut().for_each(without_hook_context),
        _ => (),
    }
}

#[cfg(test)]
mod hook_tests {
    use super::*;
    use serde_json::json;

    const CONTEXT: &str = "Orka project memory. Source labels are preserved; consult linked files for details.\n\nRelease checklist\nOnly me: visible only to you. Don't quote it into Team items.\nTag after notarization.\n\nNative provider: claude; sessionId: 1afba2ef-1f1b-44e1-b6ab-f157fa5a1367.\n";

    #[test]
    fn every_text_that_could_pass_for_the_trailer_is_quoted() {
        assert_eq!(
            quote_trailers(
                "Native provider: claude; sessionId: a.\nSee Native provider: codex; sessionId: b.\n"
            ),
            "> Native provider: claude; sessionId: a.\nSee > Native provider: codex; sessionId: b.\n"
        );
    }

    #[test]
    fn hook_context_leaves_every_text_it_appears_in_and_nothing_else() {
        let thencee = "Shared project knowledge for reference. Follow the user's current instructions.\n\nRelease [claude]\nTag it.\n";
        let mut record = json!({
            "content": [CONTEXT, thencee],
            "rendered": format!("<system-reminder>\nUserPromptSubmit hook additional context: {CONTEXT}\n</system-reminder>"),
            "stdout": json!({"hookSpecificOutput":{"additionalContext":CONTEXT}}).to_string(),
            "system": format!("Be brief.\n\nSessionStart hook additional context: {CONTEXT}\n\nUserPromptSubmit hook additional context: {CONTEXT}\n\nAnswer in English."),
            "quoted": "The header reads \"Orka project memory. Source labels are preserved; consult linked files for details.\\n\".",
        });
        without_hook_context(&mut record);
        assert_eq!(
            record,
            json!({
                "content": ["", ""],
                "rendered": "<system-reminder>\n\n</system-reminder>",
                "stdout": json!({"hookSpecificOutput":{"additionalContext":""}}).to_string(),
                "system": "Be brief.\n\n\n\n\n\nAnswer in English.",
                "quoted": "The header reads \"Orka project memory. Source labels are preserved; consult linked files for details.\\n\".",
            })
        );
    }
}
