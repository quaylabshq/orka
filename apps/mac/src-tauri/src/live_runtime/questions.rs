//! A private questionnaire belongs to one provider request and active turn.
//! The renderer receives opaque keys and cannot set tool input or permissions.
use super::{json, Protocol, Result, SessionRedactor, Value};
use serde::{Deserialize, Serialize};

const INVALID: &str = "Answer each question using the available choices or skip this request.";

#[derive(Serialize, Deserialize)]
pub(super) struct Choice {
    label: String,
    #[serde(default)]
    description: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Question {
    id: String,
    #[serde(skip)]
    key: String,
    header: String,
    question: String,
    options: Vec<Choice>,
    multi_select: bool,
    allow_other: bool,
    secret: bool,
}

fn text(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|s| !s.trim().is_empty() && s.len() <= 4096)
}

pub(super) fn parse(protocol: Protocol, input: &Value) -> Option<Vec<Question>> {
    let rows = input["questions"].as_array()?;
    if !(1..=16).contains(&rows.len()) || input["questions"].to_string().len() > 32 * 1024 {
        return None;
    }
    let mut questions = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let question = text(&row["question"])?;
        let key = match protocol {
            Protocol::Stream => question,
            Protocol::Server => text(&row["id"])?,
        };
        if questions.iter().any(|q: &Question| q.key == key) {
            return None;
        }
        let options: Vec<Choice> = if row["options"].is_null() {
            Vec::new()
        } else {
            serde_json::from_value(row["options"].clone()).ok()?
        };
        if options.len() > 32
            || options.iter().enumerate().any(|(i, item)| {
                item.label.trim().is_empty()
                    || item.label.len() > 4096
                    || options[..i].iter().any(|prior| prior.label == item.label)
            })
        {
            return None;
        }
        questions.push(Question {
            id: format!("q{index}"),
            key: key.to_owned(),
            header: row["header"].as_str().unwrap_or_default().to_owned(),
            question: question.to_owned(),
            multi_select: row["multiSelect"] == true,
            allow_other: protocol == Protocol::Stream
                || options.is_empty()
                || row["isOther"] == true,
            secret: row["isSecret"] == true,
            options,
        });
    }
    let preview = json!(questions).to_string();
    if preview
        .chars()
        .any(|c| matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        || SessionRedactor::text(&preview) != preview
    {
        return None;
    }
    Some(questions)
}

pub(super) fn answers(protocol: Protocol, questions: &[Question], input: &Value) -> Result<Value> {
    let fields = input["answers"].as_object().ok_or(INVALID)?;
    if fields.len() != questions.len() || input["answers"].to_string().len() > 64 * 1024 {
        return Err(INVALID.into());
    }
    let mut answers = json!({});
    for q in questions {
        let values = fields.get(&q.id).and_then(Value::as_array).ok_or(INVALID)?;
        if values.is_empty()
            || (!q.multi_select && values.len() != 1)
            || values.len() > q.options.len() + 1
        {
            return Err(INVALID.into());
        }
        let mut selections = Vec::new();
        let mut custom = q.allow_other;
        for item in values {
            let value = text(item).filter(|v| !v.contains('\0')).ok_or(INVALID)?;
            if selections.contains(&value) {
                return Err(INVALID.into());
            }
            if !q.options.iter().any(|option| option.label == value) {
                if !custom {
                    return Err(INVALID.into());
                }
                custom = false;
            }
            selections.push(value);
        }
        answers[&q.key] = match protocol {
            Protocol::Server => json!({"answers":selections}),
            Protocol::Stream => json!(selections.join(", ")),
        };
    }
    Ok(answers)
}
