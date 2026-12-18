//! Route native permission prompts to the host. Only one-shot decisions are
//! sent back. The provider executes the tool and enforces its own policy.

use super::{json, questions, Protocol, Result, Session, SessionRedactor, Uuid, Value, STALE};

pub(super) enum Reply<'a> {
    Permission(bool),
    Questions(&'a Value),
}

pub(super) struct Approval {
    id: String,
    request: Value,
    description: String,
    allow: Value,
    deny: Value,
    questions: Option<Vec<questions::Question>>,
}

impl Approval {
    pub(super) fn preview(&self) -> Value {
        let mut view = json!({"id":self.id, "description":self.description});
        if let Some(items) = &self.questions {
            view["questions"] = json!(items);
        }
        view
    }

    pub(super) fn answer(self, allow: bool) -> Value {
        if allow {
            self.allow
        } else {
            self.deny
        }
    }
}

impl Session {
    pub(super) fn reply(&mut self, id: &str, reply: Reply<'_>) -> Result<Value> {
        let request = self.approvals.front().filter(|a| a.id == id).ok_or(STALE)?;
        let response = match (reply, &request.questions) {
            (Reply::Permission(allow), None) => {
                return Ok(self.approvals.pop_front().ok_or(STALE)?.answer(allow))
            }
            (Reply::Questions(input), Some(_)) if input["skip"] == true => request.deny.clone(),
            (Reply::Questions(input), Some(items)) => {
                let values = questions::answers(self.protocol, items, input)?;
                let mut response = request.allow.clone();
                match self.protocol {
                    Protocol::Server => response["result"]["answers"] = values,
                    Protocol::Stream => {
                        response["response"]["response"]["updatedInput"]["answers"] = values
                    }
                }
                response
            }
            _ => return Err(STALE.into()),
        };
        self.approvals.pop_front();
        Ok(response)
    }

    fn questionnaire(
        &mut self,
        id: &Value,
        input: &Value,
        allow: Value,
        deny: Value,
    ) -> Option<Value> {
        let Some(items) = questions::parse(self.protocol, input) else {
            return Some(deny);
        };
        self.ask(
            id,
            "Answer the agent’s questions".into(),
            allow,
            deny,
            Some(items),
        )
    }

    pub(super) fn withdraw(&mut self, request: &Value) {
        self.approvals
            .retain(|approval| approval.request != *request);
    }

    fn ask(
        &mut self,
        request: &Value,
        description: String,
        allow: Value,
        deny: Value,
        questions: Option<Vec<questions::Question>>,
    ) -> Option<Value> {
        // An incomplete preview could hide what the owner was agreeing to.
        if self.turn.is_none()
            || !(request.is_string() || request.is_i64())
            || self.approvals.len() >= 16
            || self.approvals.iter().any(|a| a.request == *request)
            || description.len() > 32 * 1024
            || description
                .chars()
                .any(|c| matches!(c,'\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
            || SessionRedactor::text(&description) != description
        {
            return Some(deny);
        }
        self.approvals.push_back(Approval {
            id: Uuid::new_v4().to_string(),
            request: request.clone(),
            description,
            allow,
            deny,
            questions,
        });
        None
    }
}

pub(super) fn server(s: &mut Session, method: &str, id: &Value, p: &Value) -> Option<Value> {
    let reply = |decision| json!({"id":id,"result":{"decision":decision}});
    let available = |decision: &str| {
        p["availableDecisions"]
            .as_array()
            .is_none_or(|options| options.iter().any(|d| d == decision))
    };
    let denied = reply(if available("decline") {
        "decline"
    } else {
        "cancel"
    });
    let description = match method {
        "item/commandExecution/requestApproval"
            if p["command"].is_string() && available("accept") =>
        {
            let mut text = format!("Run once in {}\n\n{}", p["cwd"], p["command"]);
            for (field, label) in [
                ("additionalPermissions", "Additional access"),
                ("networkApprovalContext", "Network access"),
            ] {
                if !p[field].is_null() {
                    text.push_str(&format!("\n\n{label}\n{}", p[field]));
                }
            }
            text
        }
        "item/fileChange/requestApproval" if p["grantRoot"].is_null() => {
            let Some((_, changes)) = s.patch.as_ref().filter(|(item, changes)| {
                p["itemId"] == *item && changes.as_array().is_some_and(|list| !list.is_empty())
            }) else {
                return Some(denied);
            };
            format!("Apply these changes once\n\n{changes}")
        }
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
            return Some(denied)
        }
        // A general grant changes the agent's effective permissions for
        // subsequent actions. Propose an individual command instead.
        "item/permissions/requestApproval" => {
            return Some(json!({"id":id,"result":{"permissions":{},"scope":"turn"}}))
        }
        "item/tool/requestUserInput" => {
            let skip = json!({"id":id,"result":{"answers":{}}});
            return s.questionnaire(id, p, skip.clone(), skip);
        }
        _ => return Some(json!({"id":id,"error":{"code":-32601,"message":"Unsupported request"}})),
    };
    s.ask(id, description, reply("accept"), denied, None)
}

pub(super) fn stream(s: &mut Session, id: &Value, p: &Value) -> Option<Value> {
    let reply = |response: Value| {
        json!({"type":"control_response","response":{
            "subtype":"success","request_id":id,"response":response
        }})
    };
    let deny = reply(json!({"behavior":"deny","message":"The host did not approve this action."}));
    let name = p["tool_name"].as_str().unwrap_or_default();
    if p["subtype"] != "can_use_tool"
        || !p["input"].is_object()
        || name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        || matches!(name, "EnterPlanMode" | "ExitPlanMode" | "Config")
    {
        return Some(deny);
    }
    if name == "AskUserQuestion" {
        let input = &p["input"];
        let allow =
            reply(json!({"behavior":"allow","updatedInput":{"questions":input["questions"]}}));
        return s.questionnaire(id, input, allow, deny);
    }
    let description = format!("Allow {name} once\n\n{}", p["input"]);
    // Ignore permission_suggestions, including setting changes and grants
    // for every later invocation of the same tool.
    let allow = reply(json!({"behavior":"allow","updatedInput":p["input"]}));
    s.ask(id, description, allow, deny, None)
}
