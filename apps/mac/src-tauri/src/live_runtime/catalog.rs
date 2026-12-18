//! Provider metadata is request/response on the existing pipe. The receiver
//! keeps processing approvals and turn events while discovery is in flight.
use super::*;
use std::collections::BTreeMap;

type Entries = BTreeMap<String, Value>;

pub(super) struct Catalog {
    skills: Entries,
    connectors: Entries,
    changed: watch::Sender<u64>,
    pending: Option<Refresh>,
}

struct Refresh {
    skills: Option<String>,
    connectors: Option<String>,
    started: Instant,
    dirty: bool,
}

impl Default for Catalog {
    fn default() -> Self {
        Self {
            skills: Entries::new(),
            connectors: Entries::new(),
            changed: watch::channel(0).0,
            pending: None,
        }
    }
}

fn identifier(name: &str, max: usize) -> bool {
    !name.is_empty()
        && name.len() <= max
        && !name.starts_with('.')
        && !name.contains("..")
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || "_.:-".contains(c))
        && SessionRedactor::text(name) == name
}

// Never retain the server config, schema, absolute skill path, or prompt.
fn entry(name: &str, metadata: &Value) -> Value {
    let mut result = json!({"name":name});
    if let Some(raw) = metadata["description"].as_str().filter(|s| s.len() <= 8192) {
        let description = raw.split_whitespace().collect::<Vec<_>>().join(" ");
        let description = description.trim_end_matches(" (user)");
        if !description.is_empty()
            && crate::live::transcript::redact(raw) == raw
            && !["\\", "://", "~/", "/Users/", "/home/", "/private/", "/tmp/"]
                .iter()
                .any(|part| description.contains(part))
            && !description.chars().any(char::is_control)
            && crate::live::transcript::redact(description) == description
        {
            result["description"] = json!(description.chars().take(160).collect::<String>());
        }
    }
    result
}

fn list(values: &Value) -> impl Iterator<Item = &Value> {
    values.as_array().into_iter().flatten()
}

fn skills<'a>(items: impl Iterator<Item = &'a Value>) -> Entries {
    items
        .filter(|s| s["enabled"] != false)
        .filter_map(|s| {
            let name = s["name"].as_str().filter(|name| identifier(name, 120))?;
            Some((name.into(), entry(name, s)))
        })
        .take(512)
        .collect()
}

fn connectors(servers: &Value) -> Entries {
    let mut result = Entries::new();
    for server in list(servers) {
        if server["status"].as_str().is_some_and(|s| s != "connected") {
            continue;
        }
        let Some(name) = server["name"].as_str().filter(|s| identifier(s, 128)) else {
            continue;
        };
        let map = server["tools"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(key, tool)| (key.as_str(), tool));
        let array = list(&server["tools"]).filter_map(|tool| Some((tool["name"].as_str()?, tool)));
        for (key, tool) in map.chain(array) {
            if identifier(key, 255 - name.len()) {
                let path = format!("{name}/{key}");
                result.insert(path.clone(), entry(&path, tool));
                if result.len() == 512 {
                    return result;
                }
            }
        }
    }
    result
}

impl Catalog {
    pub(super) fn initialize(&mut self, commands: &Value) {
        self.skills = skills(list(commands).filter(|s| s["builtin"] != true));
    }

    pub(super) fn names(&self) -> (Vec<&String>, Vec<&String>) {
        (
            self.skills.keys().take(128).collect(),
            self.connectors.keys().take(128).collect(),
        )
    }

    fn consume(&mut self, protocol: Protocol, event: &Value) -> bool {
        let Some(refresh) = &mut self.pending else {
            return false;
        };
        let (id, skill_list, server_list) = match protocol {
            Protocol::Server if event["method"].is_null() => {
                let data = &event["result"]["data"];
                (&event["id"], &data[0]["skills"], data)
            }
            Protocol::Stream if event["type"] == "control_response" => {
                let reply = &event["response"];
                let data = &reply["response"];
                (&reply["request_id"], &data["skills"], &data["mcpServers"])
            }
            _ => return false,
        };
        let Some(id) = id.as_str() else { return false };
        let (old, next) = if refresh.skills.as_deref() == Some(id) {
            refresh.skills = None;
            // An older provider may not implement a reload. Keep its
            // initialization result unless it returned an actual list.
            let next = if protocol == Protocol::Stream && !skill_list.is_array() {
                self.skills.clone()
            } else {
                skills(list(skill_list))
            };
            (&mut self.skills, next)
        } else if refresh.connectors.as_deref() == Some(id) {
            refresh.connectors = None;
            (&mut self.connectors, connectors(server_list))
        } else {
            return false;
        };
        if *old != next {
            *old = next;
            self.changed.send_modify(|rev| *rev += 1);
        }
        if refresh.skills.is_none() && refresh.connectors.is_none() {
            let dirty = refresh.dirty;
            self.pending = None;
            return dirty;
        }
        false
    }
}

impl Connection {
    pub(super) fn refresh_catalog(&mut self) -> Result<()> {
        if !self.session.integrations || self.session.offline {
            return Ok(());
        }
        if let Some(pending) = &mut self.session.catalog.pending {
            if pending.started.elapsed() < TIMEOUT {
                pending.dirty = true;
                return Ok(());
            }
        }
        let skills = Uuid::new_v4().to_string();
        let connectors = Uuid::new_v4().to_string();
        let requests = match self.session.protocol {
            Protocol::Server => [
                json!({"id":skills,"method":"skills/list","params":{"cwds":[self.session.root],"forceReload":true}}),
                json!({"id":connectors,"method":"mcpServerStatus/list","params":{"threadId":self.session.id}}),
            ],
            Protocol::Stream => [
                json!({"type":"control_request","request_id":skills,"request":{"subtype":"reload_skills"}}),
                json!({"type":"control_request","request_id":connectors,"request":{"subtype":"mcp_status"}}),
            ],
        };
        // Optional discovery must never stop the agent when stdin is busy.
        for request in requests {
            self.pipe.write(request)?;
        }
        self.session.catalog.pending = Some(Refresh {
            skills: Some(skills),
            connectors: Some(connectors),
            started: Instant::now(),
            dirty: false,
        });
        Ok(())
    }

    pub(super) fn catalog_event(&mut self, event: &Value) {
        let session = &mut self.session;
        if !session.integrations {
            return;
        }
        let changed = match session.protocol {
            Protocol::Server => {
                event["method"] == "skills/changed"
                    || (event["method"] == "mcpServer/startupStatus/updated"
                        && event["params"]["threadId"] == session.id)
            }
            Protocol::Stream => {
                event["type"] == "system"
                    && matches!(event["subtype"].as_str(), Some("init" | "mcp_status"))
            }
        };
        if changed || session.catalog.consume(session.protocol, event) {
            let _ = self.refresh_catalog();
        }
    }
}

impl Runtime {
    pub(crate) fn refresh_catalog(&self) -> Result<()> {
        let mut connection = self.connection.lock().map_err(|_| OFFLINE)?;
        connection.drain()?;
        connection.refresh_catalog()
    }

    pub(crate) fn catalog_changes(&self) -> watch::Receiver<u64> {
        let connection = self.connection.lock().unwrap_or_else(|e| e.into_inner());
        connection.session.catalog.changed.subscribe()
    }

    pub(crate) fn catalog_entries(&self, root: &Path) -> Result<(Vec<Value>, Vec<Value>)> {
        let connection = self.connection.lock().map_err(|_| OFFLINE)?;
        let session = &connection.session;
        if session.root != root {
            return Err(MISMATCH.into());
        }
        if !session.integrations || session.offline {
            return Ok((vec![], vec![]));
        }
        Ok((
            session.catalog.skills.values().cloned().collect(),
            session.catalog.connectors.values().cloned().collect(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pending() -> Refresh {
        Refresh {
            skills: Some("skills".into()),
            connectors: Some("tools".into()),
            started: Instant::now(),
            dirty: false,
        }
    }

    #[test]
    fn only_enabled_provider_names_and_safe_descriptions_leave_the_host() {
        let metadata = json!([
            {"name":"format","description":"Format\n this project","path":"/Users/owner/file"},
            {"name":"disabled","enabled":false},
            {"name":"../../private"},
            {"name":"skip-auth","description":"Information\nTOKEN=abcd"},
            {"name":"skip-home","description":"Open /Users/owner/File"},
            {"name":"skip-key","description":"-----BEGIN PRIVATE KEY-----"},
            {"name":"skip-hook","description":"hook additional context: private"},
            {"name":"long","description":"界".repeat(240)}
        ]);
        let found = skills(list(&metadata));
        assert_eq!(found.len(), 6);
        assert_eq!(
            found["format"],
            json!({"name":"format","description":"Format this project"})
        );
        assert_eq!(
            found["long"]["description"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            160
        );
        for key in ["skip-auth", "skip-home", "skip-key", "skip-hook"] {
            assert_eq!(found[key], json!({"name":key}));
        }
        let servers = json!([
            {"name":"map","tools":{"view":{"description":"Look","inputSchema":{"private":"token"}}}},
            {"name":"arr","status":"connected","config":{"token":"token"},"tools":[{"name":"find","annotations":{}}]},
            {"name":"stale","status":"failed","tools":[{"name":"drop"}]}
        ]);
        assert_eq!(
            json!(connectors(&servers)),
            json!({
                "map/view":{"name":"map/view","description":"Look"},
                "arr/find":{"name":"arr/find"}
            })
        );
    }

    #[test]
    fn stale_replies_are_ignored_and_removals_send_one_change() {
        let mut state = Catalog::default();
        state.initialize(&json!([{"name":"command","builtin":true},{"name":"old"}]));
        let updates = state.changed.subscribe();
        assert_eq!(state.skills.len(), 1);
        state.pending = Some(pending());
        let mut event = json!({"type":"control_response","response":{"request_id":"other","response":{"skills":[]}}});
        assert!(!state.consume(Protocol::Stream, &event));
        assert_eq!(state.skills.len(), 1);
        event["response"]["request_id"] = json!("skills");
        assert!(!state.consume(Protocol::Stream, &event));
        assert!(state.skills.is_empty());
        state.consume(Protocol::Stream, &event);
        assert_eq!(*updates.borrow(), 1);
        state.pending = Some(pending());
        state.consume(
            Protocol::Server,
            &json!({"id":"tools","result":{"data":[{"name":"m","tools":{"t":{}}}]}}),
        );
        state.consume(
            Protocol::Server,
            &json!({"id":"skills","result":{"data":[{"skills":[{"name":"new"}]}]}}),
        );
        assert_eq!(*updates.borrow(), 3);
        assert!(state.pending.is_none());
        assert_eq!(state.skills["new"], json!({"name":"new"}));
        assert_eq!(state.connectors["m/t"], json!({"name":"m/t"}));
    }
}
