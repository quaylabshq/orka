use crate::{db::Result, memory_context, packages, plugin_connection::Binding};
use serde_json::{json, Value};
use std::time::Duration;
use uuid::Uuid;

const DECISION_QUERY: &str = "orka_type: decision";
const MAX_DECISIONS: usize = 2;
const MAX_HANDOFF_RESOURCES: usize = 10;

pub(super) fn describe(tool: &mut Value) {
    let description = tool["description"].as_str().unwrap_or_default();
    tool["description"] = json!(format!(
        "{description} Pass decisionSourceId to include up to two accepted decision memories from a confirmed repository alongside your selected sources."
    ));
    let properties = &mut tool["inputSchema"]["properties"];
    properties["decisionSourceId"] = json!({
        "type": "string",
        "format": "uuid",
        "description": "Repository source ID returned by list_projects for this handoff's repository."
    });
    properties["decisionScope"] = json!({
        "type": "string",
        "maxLength": 1024,
        "description": "Optional verified repository-relative folder. Requires decisionSourceId."
    });
}

#[derive(PartialEq, Eq)]
struct DecisionSource {
    id: Uuid,
    revision: u64,
}

pub(super) async fn prepare(binding: &Binding, arguments: &Value) -> Result<Value> {
    if arguments.get("decisionSourceId").is_none() && arguments.get("decisionScope").is_none() {
        return super::remote_tool(binding, "prepare_claude_handoff", arguments).await;
    }
    let mut wire_arguments = arguments
        .as_object()
        .cloned()
        .ok_or("Invalid tool arguments")?;
    let source_id = wire_arguments.remove("decisionSourceId");
    let scope = wire_arguments.remove("decisionScope");
    let scope = scope.as_ref().and_then(Value::as_str).unwrap_or_default();
    let wire_arguments = Value::Object(wire_arguments);
    let Some(source_id) = source_id.as_ref().and_then(as_uuid) else {
        if !scope.is_empty() {
            return Err("Choose a repository before adding folder-scoped decisions".into());
        }
        return super::remote_tool(binding, "prepare_claude_handoff", &wire_arguments).await;
    };
    if !scope.is_empty() {
        packages::safe_relative(scope)?;
        if scope.split('/').any(|part| matches!(part, "" | "." | "..")) {
            return Err("Use a repository-relative decision scope".into());
        }
    }

    let selected = match wire_arguments.get("resourceIds") {
        Some(ids) if !ids.is_array() => {
            return super::remote_tool(binding, "prepare_claude_handoff", &wire_arguments).await;
        }
        Some(ids) => ids.as_array().cloned().unwrap_or_default(),
        None => Vec::new(),
    };
    let limit = MAX_DECISIONS.min(MAX_HANDOFF_RESOURCES.saturating_sub(selected.len()));
    if limit > 0 {
        // Include the two authorization passes and preparation in one deadline.
        let lookup = tokio::time::timeout(
            Duration::from_secs(4),
            prepare_with_decisions(binding, &wire_arguments, source_id, scope, &selected, limit),
        )
        .await;
        match lookup {
            Ok(Ok(Some(reply))) => return Ok(reply),
            Ok(Err(error)) if error.starts_with("401:") || error.starts_with("403:") => {
                return Err(error);
            }
            _ => {}
        }
    }

    // An optional decision read can time out, or a selected revision can change.
    // Fetch only caller-selected sources in that case and check access again.
    super::remote_tool(binding, "prepare_claude_handoff", &wire_arguments).await
}

async fn prepare_with_decisions(
    binding: &Binding,
    arguments: &Value,
    source_id: Uuid,
    scope: &str,
    selected: &[Value],
    limit: usize,
) -> Result<Option<Value>> {
    let project_id = &arguments["projectId"];
    let decisions = find_decisions(binding, project_id, source_id, scope, selected, limit).await?;
    if decisions.is_empty() {
        return Ok(None);
    }
    let mut augmented = arguments.clone();
    let ids: Vec<_> = decisions
        .iter()
        .map(|source| json!(source.id.to_string()))
        .chain(selected.iter().cloned())
        .collect();
    augmented["resourceIds"] = json!(ids);
    let reply = super::remote_tool(binding, "prepare_claude_handoff", &augmented).await?;
    if !decisions
        .iter()
        .all(|decision| same_source(&reply, decision, source_id))
    {
        return Ok(None);
    }
    // A new hold or a successor can make an unchanged revision unsuitable
    // for automatic context while leaving it available for an explicit read.
    let accepted = find_decisions(binding, project_id, source_id, scope, selected, limit).await?;
    Ok(decisions
        .iter()
        .all(|decision| accepted.contains(decision))
        .then_some(reply))
}

async fn find_decisions(
    binding: &Binding,
    project_id: &Value,
    source_id: Uuid,
    scope: &str,
    selected: &[Value],
    limit: usize,
) -> Result<Vec<DecisionSource>> {
    let mut query = json!({"projectId":project_id,"sourceId":source_id.to_string(),"scope":scope,"query":DECISION_QUERY});
    let mut decisions = Vec::new();
    for _ in 0..2 {
        let reply = super::remote_tool(binding, "get_project_context", &query).await?;
        let context = &reply["structuredContent"];
        for item in context["items"].as_array().into_iter().flatten() {
            if item["kind"] != "memory"
                || item["truncated"] != false
                || as_uuid(&item["sourceId"]) != Some(source_id)
                || !item["scope"]
                    .as_str()
                    .is_some_and(|resource_scope| scope_matches(scope, resource_scope))
                || !item["excerpt"]
                    .as_str()
                    .is_some_and(|excerpt| memory_context::parse_decision(excerpt).is_some())
            {
                continue;
            }
            let (Some(id), Some(revision)) = (as_uuid(&item["id"]), item["revision"].as_u64())
            else {
                continue;
            };
            if revision == 0
                || selected.iter().any(|value| as_uuid(value) == Some(id))
                || decisions
                    .iter()
                    .any(|decision: &DecisionSource| decision.id == id)
            {
                continue;
            }
            decisions.push(DecisionSource { id, revision });
            if decisions.len() == limit {
                return Ok(decisions);
            }
        }
        let cursor = &context["nextCursor"];
        if cursor.is_null() || cursor == &query["cursor"] {
            break;
        }
        query["cursor"] = cursor.clone();
    }
    Ok(decisions)
}

fn scope_matches(requested: &str, resource: &str) -> bool {
    resource.is_empty()
        || requested == resource
        || requested
            .strip_prefix(resource)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn as_uuid(value: &Value) -> Option<Uuid> {
    value.as_str().and_then(|id| Uuid::parse_str(id).ok())
}

fn same_source(reply: &Value, selected: &DecisionSource, source_id: Uuid) -> bool {
    reply["structuredContent"]["sources"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|source| {
            as_uuid(&source["id"]) == Some(selected.id)
                && as_uuid(&source["sourceId"]) == Some(source_id)
                && source["kind"] == "memory"
                && source["revision"].as_u64() == Some(selected.revision)
        })
}
