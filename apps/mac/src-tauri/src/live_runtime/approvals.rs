//! Route native permission prompts to the host. Only one-shot decisions are
//! sent back. The provider executes the tool and enforces its own policy.

use super::{json, Session, SessionRedactor, Uuid, Value};

pub(super) struct Approval {
    id: String,
    request: Value,
    description: String,
    allow: Value,
    deny: Value,
}

impl Approval {
    pub(super) fn id(&self) -> &str {
        &self.id
    }

    pub(super) fn preview(&self) -> Value {
        json!({"id":self.id, "description":self.description})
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
        "item/tool/requestUserInput" => return Some(json!({"id":id,"result":{"answers":{}}})),
        _ => return Some(json!({"id":id,"error":{"code":-32601,"message":"Unsupported request"}})),
    };
    s.ask(id, description, reply("accept"), denied)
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
        || matches!(
            name,
            "EnterPlanMode" | "ExitPlanMode" | "Config" | "AskUserQuestion"
        )
    {
        return Some(deny);
    }
    let description = format!("Allow {name} once\n\n{}", p["input"]);
    // Ignore permission_suggestions, including setting changes and grants
    // for every later invocation of the same tool.
    let allow = reply(json!({"behavior":"allow","updatedInput":p["input"]}));
    s.ask(id, description, allow, deny)
}
