//! Normalize native messages for the full transcript and for readable dialogue.
//! Only user and assistant text can enter a dialogue-only handoff.
use crate::session_titles::clean_request;
use serde_json::Value;
use std::collections::HashMap;

/// Maximum serialized request body accepted by the browser handoff service.
pub const HANDOFF_PAYLOAD_LIMIT: usize = 3_500_000;

/// The displayed copy of an answer can omit the trailing citation block.
/// Keep the two pieces available separately.
pub fn split_memory_citation(text: &str) -> Option<(&str, &str)> {
    let start = text.rfind("<oai-mem-citation>")?;
    let block = &text[start..];
    block
        .trim_end()
        .ends_with("</oai-mem-citation>")
        .then(|| (&text[..start], block))
}

#[derive(Clone)]
pub struct Message {
    pub role: &'static str,
    pub text: String,
    pub full_text: String,
    pub hidden: bool,
}

impl Message {
    pub fn transcript_parts(&self) -> [&str; 5] {
        ["## ", self.role, "\n\n", &self.full_text, "\n\n"]
    }
}

pub fn text_content(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.into();
    }
    content
        .as_array()
        .map(|parts| {
            parts
                .iter()
                .filter(|part| {
                    matches!(
                        part["type"].as_str(),
                        Some("text" | "input_text" | "output_text" | "Text")
                    )
                })
                .filter_map(|part| part["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default()
}

pub fn full_content(content: &Value) -> String {
    if let Some(parts) = content.as_array() {
        parts
            .iter()
            .map(|part| {
                if matches!(
                    part["type"].as_str(),
                    Some("text" | "input_text" | "output_text" | "Text")
                ) && part["text"].is_string()
                {
                    part["text"].as_str().unwrap_or_default().to_owned()
                } else {
                    format!("```json\n{part}\n```")
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else if let Some(text) = content.as_str() {
        text.to_owned()
    } else if content.is_null() {
        String::new()
    } else {
        format!("```json\n{content}\n```")
    }
}

pub fn message_fields<'a>(kind: &str, record: &'a Value) -> Option<(&'a Value, usize)> {
    match kind {
        "response_item" => Some((&record["payload"], 0)),
        "event_msg" => {
            let event = &record["payload"];
            match event["type"].as_str()? {
                "item_completed" => Some((&event["item"], 1)),
                "user_message" | "agent_message" => Some((event, 2)),
                _ => None,
            }
        }
        "user" | "assistant" | "message" => Some((&record["message"], 0)),
        _ => None,
    }
}

/// Avoid reconstructing raw tool results when only dialogue is requested.
#[derive(PartialEq, Eq)]
pub enum View {
    Transcript,
    Dialogue,
}

pub fn message(record: &Value, view: View) -> Option<(Message, usize)> {
    let kind = record["type"].as_str()?;
    let (value, tier) = message_fields(kind, record)?;
    let role = match value["role"]
        .as_str()
        .or_else(|| matches!(kind, "user" | "assistant").then_some(kind))
        .or_else(|| value["type"].as_str())
        .unwrap_or(kind)
    {
        "user" | "user_message" | "UserMessage" | "userMessage" => "user",
        "agent_message" if tier == 0 && value["author"].is_string() => "Tool record",
        "assistant" | "agent_message" | "AgentMessage" | "agentMessage" => "assistant",
        "system" => "system",
        "developer" => "developer",
        _ if tier <= 1 && value["type"] != "message" => "Tool record",
        _ => return None,
    };
    let content = if tier == 2 {
        &value["message"]
    } else if value["content"].is_null() && tier == 1 {
        &value["text"]
    } else {
        &value["content"]
    };
    let mut text = text_content(content);
    if matches!(kind, "response_item" | "event_msg") {
        // Match the display copy for deduplication. The full transcript
        // retains both citations and injected skill bodies.
        if role == "assistant" {
            if let Some((answer, _)) = split_memory_citation(&text) {
                text = answer.to_owned();
            }
        } else if role == "user"
            && text.trim().starts_with("<skill>\n<name>")
            && text.trim().ends_with("</skill>")
        {
            text.clear();
        }
    }
    let full_text = if view == View::Dialogue {
        String::new()
    } else if role == "Tool record" {
        format!("```json\n{value}\n```")
    } else {
        full_content(content)
    };
    if view == View::Transcript && full_text.is_empty() {
        return None;
    }
    Some((
        Message {
            role,
            text,
            full_text,
            // A summary can start with arbitrary wrapper text. Keep it in
            // the transcript, never as a request in the conversation.
            hidden: record["isMeta"] == true
                || record["isCompactSummary"] == true
                || record["isVisibleInTranscriptOnly"] == true
                || value["channel"] == "analysis",
        },
        tier,
    ))
}

/// One readable user or assistant turn, with setup context removed.
pub fn readable(message: Message) -> Option<(&'static str, String)> {
    let role = message.role;
    if !matches!(role, "user" | "assistant") || message.hidden {
        return None;
    }
    let text = if role == "user" {
        clean_request(&message.text)
    } else {
        Some(message.text)
    };
    text.filter(|text| !text.trim().is_empty())
        .map(|text| (role, text.trim().to_owned()))
}

pub fn starts_turn(record: &Value) -> bool {
    record["type"] == "session_meta"
        || (record["type"] == "event_msg"
            && matches!(
                record["payload"]["type"].as_str(),
                Some("task_started" | "user_message")
            ))
}

/// Collect message candidates while streaming, retaining enough information
/// to prefer native messages over their duplicate display events.
#[derive(Default)]
pub struct Candidates {
    turn: usize,
    messages: Vec<(Message, usize, usize, usize)>,
}

impl Candidates {
    pub fn push(&mut self, index: usize, record: &Value, found: Option<(Message, usize)>) {
        let turn = &mut self.turn;
        let candidates = &mut self.messages;
        // A legacy user event can follow the response it mirrors, even past
        // reasoning or tool records; it only starts a turn when it does not
        // repeat this turn's latest visible message.
        let mirrors_last = record["payload"]["type"] == "user_message"
            && found.as_ref().is_some_and(|(event, _)| {
                candidates
                    .iter()
                    .rev()
                    .take_while(|(_, _, at, _)| *at == *turn)
                    .find(|(candidate, ..)| {
                        !candidate.hidden
                            && matches!(candidate.role, "user" | "assistant")
                            && !candidate.text.is_empty()
                    })
                    .is_some_and(|(last, tier, ..)| {
                        *tier < 2 && last.role == "user" && last.text == event.text
                    })
            });
        if starts_turn(record) && !mirrors_last {
            *turn += 1;
        }
        if let Some((message, tier)) = found {
            candidates.push((message, tier, *turn, index));
        }
    }
    pub fn finish(self) -> Vec<(usize, Message)> {
        let candidates = self.messages;
        // Rollouts often contain the same message as a response, completed item,
        // and legacy event. Prefer responses while retaining repeated user turns.
        let mut counts = HashMap::<(usize, &str, &str), [usize; 3]>::new();
        for (message, tier, turn, _) in &candidates {
            if !message.text.is_empty() {
                counts
                    .entry((*turn, message.role, &message.text))
                    .or_default()[*tier] += 1;
            }
        }
        let mut seen = HashMap::<(usize, &str, &str), [usize; 3]>::new();
        candidates
            .iter()
            .filter_map(|(message, tier, turn, index)| {
                if *tier > 0 {
                    let key = (*turn, message.role, message.text.as_str());
                    let occurrence = &mut seen.entry(key).or_default()[*tier];
                    *occurrence += 1;
                    if counts
                        .get(&key)
                        .is_some_and(|n| n[..*tier].iter().any(|n| *n >= *occurrence))
                    {
                        return None;
                    }
                }
                Some((*index, message.clone()))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn transcript_only_records_never_become_dialogue_or_titles() {
        let request =
            "Wrapped continuation \nThis session is being continued from a previous conversation";
        let mut record = json!({"type":"user","message":{"role":"user","content":request}});
        let parse = |record: &Value, view| message(record, view).unwrap().0;
        for flag in ["isCompactSummary", "isVisibleInTranscriptOnly", "isMeta"] {
            record[flag] = json!(true);
            let transcript = parse(&record, View::Transcript);
            assert_eq!(transcript.full_text, request);
            assert!(transcript.hidden);
            assert!(readable(transcript).is_none());
            assert!(readable(parse(&record, View::Dialogue)).is_none());
            record[flag] = json!(false);
            assert_eq!(readable(parse(&record, View::Dialogue)).unwrap().1, request);
        }
    }
}
