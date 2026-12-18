//! Only the local host can change a native session. Queued prompts cannot change provider settings.
use super::*;

const IDLE: &str = "Wait for the current turn to finish before changing settings.";
fn list(a: &Value) -> impl Iterator<Item = &Value> {
    a.as_array().into_iter().flatten()
}
pub(super) fn label(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| {
        !s.is_empty()
            && s.len() <= 128
            && !s.chars().any(char::is_control)
            && SessionRedactor::text(s) == **s
    })
}
// Providers distinguish a selectable alias from the concrete model serving it.
// Keep the alias for requests and use versioned metadata for the label.
fn stream_name(model: &Value, id: &str, resolved: Option<&str>) -> String {
    let display = label(&model["displayName"]).unwrap_or(id);
    let Some(resolved) = resolved else {
        return display.into();
    };
    let mut parts = resolved
        .strip_prefix("claude-")
        .unwrap_or(resolved)
        .split('-');
    let family = parts.next().unwrap_or_default();
    let version = match (parts.next(), parts.next()) {
        (Some(major), Some(minor))
            if major.parse::<u8>().is_ok() && minor.parse::<u8>().is_ok() =>
        {
            format!("{major}.{minor}")
        }
        _ => return display.into(),
    };
    if display.contains(&version) {
        return display.into();
    }
    let name = model["description"]
        .as_str()
        .and_then(|s| s.split('·').next())
        .map(str::trim)
        .filter(|s| {
            s.len() <= 80
                && s.to_ascii_lowercase().starts_with(family)
                && s.contains(&version)
                && !s.chars().any(char::is_control)
                && SessionRedactor::text(s) == *s
        })
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let mut name = family.to_string();
            if let Some(first) = name.get_mut(..1) {
                first.make_ascii_uppercase()
            }
            format!("{name} {version}")
        });
    if id == "default" {
        format!("Default · {name}")
    } else {
        name
    }
}

pub(super) fn stream_models(init: &Value) -> Vec<Value> {
    list(&init["models"])
        .filter_map(|m| {
            let id = label(&m["value"])?;
            let resolved = label(&m["resolvedModel"]);
            let efforts = list(&m["supportedEffortLevels"])
                .filter(|_| m["supportsEffort"] != false)
                .filter_map(label).collect::<Vec<_>>();
            Some(json!({"id":id,"name":stream_name(m,id,resolved),"resolvedModel":resolved,"efforts":efforts}))
        })
        .collect()
}

pub(super) fn server_models(available: &Value) -> Vec<Value> {
    list(&available["data"]).filter_map(|m| {
        let id = label(&m["model"])?;
        let efforts = list(&m["supportedReasoningEfforts"])
            .filter_map(|e|label(&e["reasoningEffort"])).collect::<Vec<_>>();
        let default = label(&m["defaultReasoningEffort"]).filter(|e| efforts.contains(e));
        Some(json!({"id":id,"name":label(&m["displayName"]).unwrap_or(id),"efforts":efforts,"defaultEffort":default}))
    }).collect()
}

impl Session {
    pub(super) fn effective_effort(&self) -> &str {
        if !self.effort.is_empty() {
            return &self.effort;
        }
        self.models
            .iter()
            .find(|m| m["id"] == self.model)
            .and_then(|m| m["defaultEffort"].as_str())
            .unwrap_or_default()
    }

    pub(super) fn model_name(&self) -> &str {
        self.models
            .iter()
            .find(|m| m["id"] == self.model)
            .and_then(|m| m["name"].as_str())
            .unwrap_or(&self.model)
    }

    pub(super) fn resolve_model(&mut self, model: &Value, preferred: Option<&str>) {
        let Some(actual) = label(model) else { return };
        let preferred = preferred.unwrap_or(&self.model);
        let matches = |entry: &&Value| entry["id"] == actual || entry["resolvedModel"] == actual;
        let choice = self
            .models
            .iter()
            .filter(matches)
            .find(|m| m["id"] == preferred)
            .or_else(|| self.models.iter().find(matches));
        self.model = choice
            .and_then(|m| m["id"].as_str())
            .unwrap_or(actual)
            .into();
        if !choice.is_some_and(|m| list(&m["efforts"]).any(|v| v == &self.effort)) {
            self.effort.clear();
        }
    }
}

pub(super) fn read_settings(c: &mut Connection, initial: bool) {
    // Older providers may only include the resolved model on the first turn.
    if let Ok(settings) = stream::control(c, "get_settings") {
        let preferred = initial
            .then(|| label(&settings["effective"]["model"]))
            .flatten();
        c.session
            .resolve_model(&settings["applied"]["model"], preferred);
        if let Some(effort) = label(&settings["applied"]["effort"]) {
            c.session.effort = effort.into();
        }
    }
}

impl Runtime {
    pub(crate) fn options(&self, section: &str) -> Result<Value> {
        let mut c = self.connection.lock().map_err(|_| OFFLINE)?;
        c.verify_control()?;
        let integrations = c.session.integrations;
        let server = c.session.protocol == Protocol::Server;
        if section == "model" && server && c.session.models.is_empty() {
            let available = app_server::rpc(&mut c, "model/list", json!({"limit":100}))?;
            c.session.models = server_models(&available);
        }
        if integrations && matches!(section, "skills" | "connectors" | "integrations") {
            c.refresh_catalog()?;
        }
        let (skills, connectors) = c.session.catalog.names();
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
            "model" => c.session.resolve_model(&json!(value), Some(value)),
            _ => c.session.effort = value.into(),
        }
        if !server && matches!(kind, "model" | "effort") {
            read_settings(&mut c, false);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_aliases_keep_their_version_and_active_selection() {
        let resolved = "claude-opus-5-5";
        let mut session = Session::new(Protocol::Stream, PathBuf::new(), None);
        session.models = stream_models(&json!({"models":[
            {"value":"default","displayName":"Default (recommended)","resolvedModel":resolved,"supportedEffortLevels":["high","xhigh"]},
            {"value":"opus","displayName":"Opus","description":"Opus 5.5 · More details","resolvedModel":resolved,"supportedEffortLevels":["high","xhigh"]},
            {"value":"sonnet","displayName":"Sonnet","resolvedModel":"claude-sonnet-4-6","supportsEffort":false,"supportedEffortLevels":["high"]},
            {"value":"broken\nname"}
        ]}));
        assert_eq!(session.models.len(), 3);
        session.resolve_model(&json!(resolved), None);
        assert_eq!(session.model, "default");
        assert_eq!(session.model_name(), "Default · Opus 5.5");
        session.resolve_model(&json!(resolved), Some("opus"));
        session.effort = "xhigh".into();
        stream::event(&mut session, &json!({"type":"system","model":resolved})).unwrap();
        let view = session.snapshot();
        assert_eq!(view["model"], "opus");
        assert_eq!(view["modelName"], "Opus 5.5");
        assert_eq!(view["effort"], "xhigh");
        session.resolve_model(&json!("claude-sonnet-4-6"), None);
        assert_eq!(session.model, "sonnet");
        assert_eq!(session.model_name(), "Sonnet 4.6");
        assert!(session.effort.is_empty());
        assert_eq!(session.models[2]["efforts"], json!([]));
    }

    #[test]
    fn server_metadata_fills_only_the_missing_display_values() {
        let mut session = Session::new(Protocol::Server, PathBuf::new(), None);
        session.model = "native-test".into();
        session.model_request = Some("pending-id".into());
        let mut event = json!({"id":"wrong-id","result":{"data":[{
            "model":"native-test","displayName":"Native test",
            "supportedReasoningEfforts":[{"reasoningEffort":"low"},{"reasoningEffort":"high"}],
            "defaultReasoningEffort":"high"
        }]}});
        app_server::event(&mut session, &event).unwrap();
        assert!(session.models.is_empty());
        event["id"] = json!("pending-id");
        app_server::event(&mut session, &event).unwrap();
        assert_eq!(session.model_name(), "Native test");
        assert_eq!(session.effective_effort(), "high");
        assert!(session.effort.is_empty());
        session.effort = "low".into();
        assert_eq!(session.effective_effort(), "low");
    }
}
