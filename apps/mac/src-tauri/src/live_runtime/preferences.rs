//! Only the local host can change a native session. Queued prompts cannot change provider settings.
use super::*;

const IDLE: &str = "Wait for the current turn to finish before changing settings.";
fn list(a: &Value) -> impl Iterator<Item = &Value> {
    a.as_array().into_iter().flatten()
}
fn label(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 128
            && !s.chars().any(char::is_control)
            && SessionRedactor::text(s) == **s
    })
}
pub(super) fn stream_models(init: &Value) -> Vec<Value> {
    list(&init["models"])
        .filter_map(|m| {
            let id = label(&m["value"])?;
            Some(
                json!({"id":id,"name":label(&m["displayName"]).unwrap_or(id),
            "efforts":list(&m["supportedEffortLevels"]).filter_map(label).collect::<Vec<_>>()}),
            )
        })
        .collect()
}

fn tools(servers: &Value) -> Vec<String> {
    let mut result = Vec::new();
    for server in list(servers) {
        let Some(name) = label(&server["name"]) else {
            continue;
        };
        if let Some(map) = server["tools"].as_object() {
            for key in map
                .keys()
                .filter(|k| {
                    k.len() <= 96 && k.chars().all(|c| c.is_alphanumeric() || "_.-".contains(c))
                })
                .take(128)
            {
                result.push(format!("{name}/{key}"));
            }
        }
        for tool in list(&server["tools"])
            .filter_map(|t| label(&t["name"]))
            .take(128)
        {
            result.push(format!("{name}/{tool}"));
        }
    }
    result.truncate(128);
    result
}

impl Runtime {
    pub(crate) fn options(&self, section: &str) -> Result<Value> {
        let mut c = self.connection.lock().map_err(|_| OFFLINE)?;
        c.verify_control()?;
        let mut skills = vec![];
        let mut connectors = vec![];
        let integrations = c.session.integrations;
        let server = c.session.protocol == Protocol::Server;
        if section == "model" && server {
            let available = app_server::rpc(&mut c, "model/list", json!({"limit":100}))?;
            c.session.models = list(&available["data"]).filter_map(|m| {
                let id = label(&m["model"])?;
                let efforts = list(&m["supportedReasoningEfforts"]).filter_map(|e|label(&e["reasoningEffort"])).collect::<Vec<_>>();
                Some(json!({"id":id,"name":label(&m["displayName"]).unwrap_or(id),"efforts":efforts}))
            }).collect();
        }
        if integrations && matches!(section, "skills" | "integrations") {
            if server {
                let cwd = c.session.root.clone();
                let found = app_server::rpc(&mut c, "skills/list", json!({"cwds":[cwd]}))?;
                skills.extend(
                    list(&found["data"][0]["skills"])
                        .filter(|s| s["enabled"] != false)
                        .filter_map(|s| label(&s["name"]))
                        .take(128)
                        .map(str::to_owned),
                );
            } else {
                skills.clone_from(&c.session.skills);
            }
        }
        if integrations && matches!(section, "connectors" | "integrations") {
            connectors = if server {
                let params = json!({"threadId":c.session.id});
                tools(&app_server::rpc(&mut c, "mcpServerStatus/list", params)?["data"])
            } else {
                tools(&stream::control(&mut c, "mcp_status")?["mcpServers"])
            };
        }
        Ok(
            json!({"models":c.session.models,"skills":skills,"connectors":connectors,"integrations":integrations}),
        )
    }

    pub(crate) fn configure(&self, input: &Value) -> Result<()> {
        let mut c = self.connection.lock().map_err(|_| OFFLINE)?;
        c.verify_control()?;
        if c.session.turn.is_some()
            || c.session.pending.is_some()
            || !c.session.approvals.is_empty()
        {
            return Err(IDLE.into());
        }
        let value = label(&input["value"]).ok_or(MISMATCH)?;
        let kind = input["setting"].as_str().ok_or(MISMATCH)?;
        let server = c.session.protocol == Protocol::Server;
        let mut params = json!({"threadId":c.session.id});
        let request = match kind {
            "model" if c.session.models.iter().any(|m| m["id"] == value) => {
                params["model"] = json!(value);
                json!({"subtype":"set_model","model":value})
            }
            "effort"
                if c.session.models.iter().any(|m| {
                    m["id"] == c.session.model && list(&m["efforts"]).any(|v| v == value)
                }) =>
            {
                params["effort"] = json!(value);
                json!({"subtype":"apply_flag_settings","settings":{"effortLevel":value}})
            }
            "permission" if input["confirmed"] == true && server => {
                let (sandbox, approval) = match value {
                    "Plan mode" | "Read only" => (
                        json!({"type":"readOnly","networkAccess":false}),
                        "on-request",
                    ),
                    "Default" | "Auto mode" => (
                        json!({"type":"workspaceWrite","networkAccess":false,"writableRoots":[],"excludeTmpdirEnvVar":false,"excludeSlashTmp":false}),
                        "on-request",
                    ),
                    "Full access" => (json!({"type":"dangerFullAccess"}), "never"),
                    _ => return Err(MISMATCH.into()),
                };
                let plan = value == "Plan mode";
                let effort = (!c.session.effort.is_empty()).then_some(&c.session.effort);
                params["collaborationMode"] = json!({
                    "mode": if plan {"plan"} else {"default"},
                    "settings":{"model":c.session.model,"reasoning_effort":effort,"developer_instructions":null}
                });
                params["sandboxPolicy"] = sandbox.clone();
                params["approvalPolicy"] = json!(approval);
                let reviewer = if value == "Auto mode" {
                    "auto_review"
                } else {
                    "user"
                };
                params["approvalsReviewer"] = json!(reviewer);
                let mut expected = c.session.policy.clone();
                expected["sandbox"] = sandbox;
                expected["approval"] = json!(approval);
                expected["reviewer"] = json!(reviewer);
                expected["profile"] = Value::Null;
                c.session.awaiting_policy = c.session.policy != expected || c.session.plan != plan;
                c.session.plan = plan;
                c.session.policy = expected;
                Value::Null
            }
            "permission" if input["confirmed"] == true => {
                let mode = match value {
                    "Default" => "default",
                    "Auto mode" => "auto",
                    "Accept edits" => "acceptEdits",
                    "Plan mode" => "plan",
                    "Bypass permissions" => "bypassPermissions",
                    _ => return Err(MISMATCH.into()),
                };
                json!({"subtype":"set_permission_mode","mode":mode})
            }
            _ => return Err("Select an available session setting.".into()),
        };
        if server {
            if app_server::rpc(&mut c, "thread/settings/update", params).is_err()
                || (c.session.awaiting_policy && c.until(|s, _| !s.awaiting_policy).is_err())
            {
                c.disconnect(MISMATCH);
                return Err(
                    "The provider could not confirm the settings. Reopen this session.".into(),
                );
            }
        } else {
            let reply = stream::request(&mut c, request.clone())?;
            if kind == "permission" {
                if reply["mode"] != request["mode"] {
                    c.disconnect(MISMATCH);
                    return Err(MISMATCH.into());
                }
                c.session.policy = request["mode"].clone();
            }
        }
        match kind {
            "permission" => {
                c.session.permission_mode = if server {
                    format!(
                        "{value} · {}",
                        if value == "Auto mode" {
                            "Automatic review"
                        } else if value == "Full access" {
                            "Never ask"
                        } else {
                            "Ask when needed"
                        }
                    )
                } else {
                    value.into()
                }
            }
            "model" => {
                c.session.model = value.into();
                c.session.effort.clear();
            }
            _ => c.session.effort = value.into(),
        }
        Ok(())
    }
}
