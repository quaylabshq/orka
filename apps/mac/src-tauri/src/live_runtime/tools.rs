//! Keep native payloads (especially file bodies, private reasoning, environment
//! and approval metadata) local. Project only known fields into the timeline.
use super::*;
use crate::live::transcript::{partial, redact};
const LIMIT: usize = 128;

#[derive(Default)]
pub(crate) struct Tools(VecDeque<Call>);
struct Call {
    id: String,
    position: usize,
    name: String,
    input: String,
    output: String,
    status: &'static str,
}

fn clipped(value: &str, n: usize) -> String {
    if value.len() <= n {
        return value.into();
    }
    if n < 3 {
        return String::new();
    }
    let mut end = n - 3;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &value[..end])
}
fn clean(value: &str, n: usize) -> String {
    if value.trim().is_empty() {
        return String::new();
    }
    let text = clipped(&redact(&value.replace('\0', "")), n);
    if SessionRedactor::check_upload(text.as_bytes()).is_err() {
        return "[REDACTED]".into();
    }
    text
}
fn id(v: &Value) -> Option<String> {
    Some(crate::db::digest(v.as_str()?.as_bytes()))
}
fn first<'a>(o: &'a Value, fields: &[&str]) -> &'a str {
    fields
        .iter()
        .find_map(|k| o[*k].as_str().filter(|s| !s.is_empty()))
        .unwrap_or_default()
}
fn content(v: &Value) -> String {
    if let Some(text) = v.as_str() {
        return clipped(text, 8192);
    }
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part["text"].as_str())
        .take(8)
        .map(|s| clipped(s, 4096))
        .collect::<Vec<_>>()
        .join("\n")
}
fn summary(v: &Value) -> &str {
    first(
        v,
        &[
            "command",
            "cmd",
            "file_path",
            "path",
            "pattern",
            "query",
            "url",
            "prompt",
            "skill",
            "description",
        ],
    )
}
impl Tools {
    fn start(&mut self, key: &Value, position: usize, name: &str, input: &str) {
        // Tool results echo private owner answers. Never add them to a shared timeline.
        if matches!(name, "AskUserQuestion" | "request_user_input") {
            return;
        }
        let Some(id) = id(key) else { return };
        if let Some(call) = self.0.iter_mut().find(|c| c.id == id) {
            if !input.is_empty() {
                call.input = clean(input, 1024)
            }
            return;
        }
        if self.0.len() >= LIMIT {
            self.0.pop_front();
        }
        self.0.push_back(Call {
            id,
            position,
            name: clean(if name.trim().is_empty() { "Tool" } else { name }, 128),
            input: clean(input, 1024),
            output: String::new(),
            status: "running",
        });
    }
    fn result(&mut self, key: &Value, text: &str, failed: bool) {
        let Some(id) = id(key) else { return };
        if let Some(call) = self.0.iter_mut().find(|c| c.id == id) {
            call.status = if failed { "failed" } else { "completed" };
            if !text.is_empty() {
                call.output = clipped(text, 8192)
            }
        }
    }
    pub(super) fn delta(&mut self, p: &Value) {
        let Some(key) = id(&p["itemId"]) else { return };
        if let Some(call) = self
            .0
            .iter_mut()
            .find(|c| c.id == key && c.status == "running")
        {
            if call.output.len() <= 8189 {
                call.output.push_str(&clipped(
                    first(p, &["delta", "message"]),
                    8192 - call.output.len(),
                ));
                if p["message"].is_string() {
                    call.output.push('\n')
                }
            }
        }
    }
    pub(super) fn interrupt(&mut self) {
        for call in &mut self.0 {
            if call.status == "running" {
                call.status = "interrupted";
                call.output = partial(&call.output);
            }
        }
    }
    pub(super) fn server(&mut self, item: &Value, position: usize, done: bool) {
        let kind = item["type"].as_str().unwrap_or_default();
        let name = match kind {
            "commandExecution" => "Shell",
            "fileChange" => "Edit",
            "webSearch" => "Web search",
            "imageView" => "View image",
            "imageGeneration" => "Generate image",
            "collabAgentToolCall" | "subAgentActivity" => "Agent",
            "sleep" => "Wait",
            _ => first(item, &["tool", "name", "type"]),
        };
        let paths = item["changes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| c["path"].as_str())
            .take(16)
            .collect::<Vec<_>>()
            .join(", ");
        let input = if !paths.is_empty() {
            &paths
        } else if !summary(item).is_empty() {
            summary(item)
        } else {
            summary(&item["arguments"])
        };
        self.start(&item["id"], position, name, input);
        if done {
            let mut text = first(item, &["aggregatedOutput", "output", "result"]).to_owned();
            if text.is_empty() {
                text = content(&item["output"])
            }
            if text.is_empty() {
                text = content(&item["result"]["content"])
            }
            if text.is_empty() {
                text = content(&item["contentItems"])
            }
            if text.is_empty() {
                text = first(&item["error"], &["message"]).to_owned()
            }
            let failed = matches!(
                item["status"].as_str(),
                Some("failed" | "declined" | "error" | "cancelled")
            ) || item["exitCode"].as_i64().is_some_and(|n| n != 0)
                || item["success"] == false
                || item["result"]["isError"] == true;
            if kind == "fileChange" && !failed && text.is_empty() {
                let mut added = 0;
                let mut removed = 0;
                for change in item["changes"].as_array().into_iter().flatten() {
                    for line in first(change, &["diff"]).lines() {
                        if line.starts_with('+') && !line.starts_with("+++") {
                            added += 1
                        }
                        if line.starts_with('-') && !line.starts_with("---") {
                            removed += 1
                        }
                    }
                }
                if added + removed > 0 {
                    text = format!("+{added} −{removed}")
                }
            }
            self.result(&item["id"], &text, failed)
        }
    }
    pub(super) fn block(&mut self, b: &Value, pos: usize) {
        match b["type"].as_str() {
            Some("tool_use" | "server_tool_use" | "mcp_tool_use") => {
                self.start(&b["id"], pos, first(b, &["name"]), summary(&b["input"]))
            }
            Some(t) if t.ends_with("tool_result") => self.result(
                &b["tool_use_id"],
                &content(&b["content"]),
                b["is_error"] == true,
            ),
            _ => (),
        }
    }
    pub(super) fn rows(&self) -> Vec<Value> {
        self.0.iter().map(|c|{
            let output=if c.status=="running"{partial(&c.output)}else{c.output.clone()};
            json!({"id":c.id,"position":c.position,"name":c.name,"input":c.input,"output":clean(&output,4096),"status":c.status})
        }).collect()
    }
}

pub(crate) fn observed(records: &[Value]) -> Vec<Value> {
    let mut calls = Tools::default();
    let mut indices = crate::session_translation::indexed_messages(records)
        .into_iter()
        .filter_map(|(i, m)| crate::session_presentation::readable(m).map(|_| i))
        .peekable();
    let mut position = 0;
    for (i, v) in records.iter().enumerate() {
        while indices.next_if(|idx| *idx <= i).is_some() {
            position += 1;
        }
        if v["type"] == "response_item" {
            let p = &v["payload"];
            match p["type"].as_str() {
                Some("function_call" | "custom_tool_call") => {
                    let args: Value =
                        serde_json::from_str(first(p, &["arguments"])).unwrap_or_default();
                    calls.start(&p["call_id"], position, first(p, &["name"]), summary(&args));
                }
                Some("function_call_output" | "custom_tool_call_output") => calls.result(
                    &p["call_id"],
                    &content(&p["output"]),
                    p["output"]["success"] == false,
                ),
                Some("web_search_call") => {
                    calls.start(&p["id"], position, "Web search", summary(&p["action"]));
                    if p["status"] == "completed" {
                        calls.result(&p["id"], "", false)
                    }
                }
                _ => (),
            }
        } else if matches!(v["type"].as_str(), Some("assistant" | "user")) {
            for block in v["message"]["content"].as_array().into_iter().flatten() {
                calls.block(block, position);
            }
        }
        if matches!(
            v["payload"]["type"].as_str(),
            Some("turn_aborted" | "task_complete")
        ) {
            calls.interrupt()
        }
    }
    calls.rows()
}
