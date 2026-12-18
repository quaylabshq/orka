//! A single event-driven file list per connected project folder. Provider
//! inventories and publication permissions belong to individual sessions.
use super::*;
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::{path::Path, sync::Weak, time::Duration};
use tokio::sync::watch;

pub(super) struct Snapshot {
    revision: String,
    payload: Value,
}

impl Snapshot {
    fn new(payload: Value) -> Self {
        let bytes = payload.to_string();
        Self {
            revision: db::digest(bytes.as_bytes()),
            payload,
        }
    }

    pub(super) fn include(&self, view: &mut Value, known: Option<&str>) {
        view["catalogRevision"] = json!(self.revision);
        if known != Some(&self.revision) {
            view["catalog"] = self.payload.clone();
        }
    }

    pub(super) fn publish(&self, frame: &mut Value, known: Option<&str>) -> Option<String> {
        if known == Some(&self.revision) {
            return None;
        }
        frame["catalog"] = self.payload.clone();
        Some(self.revision.clone())
    }
}

#[derive(Clone, Default)]
struct Files {
    paths: Arc<Vec<String>>,
    tools: u64,
}

struct Project {
    updates: watch::Sender<Files>,
    refresh: watch::Sender<u64>,
}
type Projects = HashMap<(Scope, PathBuf), Weak<Project>>;
static PROJECTS: LazyLock<Mutex<Projects>> = LazyLock::new(Mutex::default);

pub(crate) fn project_synced(id: &str) {
    if let Ok(projects) = PROJECTS.lock() {
        for ((scope, _), project) in projects.iter() {
            if scope.project == id {
                if let Some(project) = project.upgrade() {
                    project
                        .refresh
                        .send_modify(|rev| *rev = rev.wrapping_add(1));
                }
            }
        }
    }
}

fn source_event(root: &Path, event: &notify::Event) -> Option<bool> {
    if event.need_rescan() {
        return Some(true);
    }
    if event.kind.is_access() {
        return None;
    }
    let mut names = false;
    for path in &event.paths {
        let Ok(relative) = path.strip_prefix(root) else {
            return Some(true);
        };
        if relative.components().any(|component| {
            matches!(
                component.as_os_str().to_str(),
                Some("node_modules" | "target" | "dist" | "build" | "coverage" | "vendor" | ".git")
            )
        }) {
            continue;
        }
        if relative.starts_with(".agents")
            || relative.starts_with(".claude")
            || relative.starts_with(".codex")
            || relative.ends_with(".mcp.json")
        {
            return Some(true);
        }
        names |= relative.ends_with(".gitignore")
            || relative.ends_with(".ignore")
            || !matches!(
                event.kind,
                notify::EventKind::Modify(
                    notify::event::ModifyKind::Data(_) | notify::event::ModifyKind::Metadata(_)
                )
            );
    }
    names.then_some(false)
}

fn watch_paths(root: PathBuf, tx: watch::Sender<u64>) -> Option<RecommendedWatcher> {
    let base = root.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Some(tools) = event.map_or(Some(true), |e| source_event(&base, &e)) {
            tx.send_modify(|rev| *rev = rev.wrapping_add(u64::from(tools)));
        }
    })
    .ok()?;
    watcher.watch(&root, RecursiveMode::Recursive).ok()?;
    let mut folders = Vec::new();
    if let Ok(home) = crate::native::claude_home() {
        folders.extend([home.join("skills"), home.join("commands")]);
    }
    if let Ok(home) = crate::native::codex_home() {
        folders.push(home.join("skills"));
    }
    if let Ok(home) = db::home() {
        folders.push(home.join(".agents/skills"));
    }
    for path in folders
        .into_iter()
        .filter(|p| p.is_dir() && !p.starts_with(&root))
    {
        let _ = watcher.watch(&path, RecursiveMode::Recursive);
    }
    Some(watcher)
}

fn subscribe(scope: Scope, root: PathBuf) -> watch::Receiver<Files> {
    let mut projects = PROJECTS.lock().unwrap_or_else(|e| e.into_inner());
    projects.retain(|_, p| p.strong_count() != 0);
    let key = (scope, root.clone());
    if let Some(existing) = projects.get(&key).and_then(Weak::upgrade) {
        if existing.updates.receiver_count() > 0 {
            return existing.updates.subscribe();
        }
    }
    let (refresh, mut events) = watch::channel(0);
    let (updates, files) = watch::channel(Files::default());
    let project = Arc::new(Project { updates, refresh });
    projects.insert(key, Arc::downgrade(&project));
    tauri::async_runtime::spawn(async move {
        let tx = project.refresh.clone();
        let path = root.clone();
        let _watcher = tokio::task::spawn_blocking(move || watch_paths(path, tx)).await;
        loop {
            let tools = *events.borrow_and_update();
            let path = root.clone();
            let paths = blocking(move || catalog::project_files(&path))
                .await
                .unwrap_or_default();
            project.updates.send_if_modified(|old| {
                let changed = old.tools != tools;
                old.tools = tools;
                if *old.paths == paths {
                    return changed;
                }
                old.paths = Arc::new(paths);
                true
            });
            tokio::select! {
                _ = project.updates.closed() => break,
                _ = events.changed() => tokio::time::sleep(Duration::from_millis(600)).await,
            }
        }
    });
    files
}

pub(super) fn observe(host: &Arc<Host>, runtime: &Arc<Runtime>) {
    let Ok(path) = field(&host.source, "path") else {
        return;
    };
    let path = PathBuf::from(path);
    let mut metadata = runtime.catalog_changes();
    let weak = Arc::downgrade(host);
    tauri::async_runtime::spawn(async move {
        let Ok(root) = blocking(move || path.canonicalize().map_err(|e| e.to_string())).await
        else {
            return;
        };
        let Some(scope) = weak.upgrade().map(|host| host.scope.clone()) else {
            return;
        };
        let mut files = subscribe(scope, root.clone());
        let mut generation = None;
        loop {
            let Some(host) = weak.upgrade() else { break };
            let list = files.borrow_and_update().clone();
            metadata.borrow_and_update();
            let update = generation.replace(list.tools) != Some(list.tools);
            let path = root.clone();
            let _ = blocking(move || {
                host.checked()?;
                let runtime = host.lock()?.runtime.clone().ok_or("No active session.")?;
                if update {
                    let _ = runtime.refresh_catalog();
                }
                let data = catalog::with_files(&path, Some(&runtime), list.paths.as_ref().clone())?;
                let index = Snapshot::new(data);
                let mut state = host.lock()?;
                if state
                    .inventory
                    .as_ref()
                    .is_none_or(|old| old.revision != index.revision)
                {
                    state.inventory = Some(index);
                    drop(state);
                    host.signal();
                }
                Ok(())
            })
            .await;
            if weak.strong_count() == 0 {
                break;
            }
            tokio::select! {
                next = files.changed() => if next.is_err(){break;},
                next = metadata.changed() => if next.is_err(){break;},
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_transfer_is_scoped_and_revision_aware() {
        let payload = json!({"files":["src/new.rs"],"skills":[],"connectors":[]});
        let index = Snapshot::new(payload.clone());
        let mut result = json!({});
        index.include(&mut result, None);
        assert_eq!(result["catalog"], payload);
        let known = result["catalogRevision"].as_str();
        let mut next = json!({});
        index.include(&mut next, known);
        assert_eq!(next["catalogRevision"], result["catalogRevision"]);
        assert!(next.get("catalog").is_none());
        let mut frame = json!({});
        assert!(index.publish(&mut frame, known).is_none());
        assert_eq!(index.publish(&mut frame, None).as_deref(), known);
        assert_eq!(frame, json!({"catalog":payload}));
    }

    #[tokio::test]
    async fn live_project_list_follows_filesystem_and_sync_events_across_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let scope = Scope {
            account: "test".into(),
            origin: "test".into(),
            project: Uuid::new_v4().to_string(),
            device: "local".into(),
            profile: "fixture".into(),
        };
        std::fs::write(root.join("old.txt"), "private contents").unwrap();
        let mut first = subscribe(scope.clone(), root.clone());
        let mut second = subscribe(scope.clone(), root.clone());
        assert!(first.same_channel(&second));
        tokio::time::timeout(Duration::from_secs(10), async {
            first
                .wait_for(|list| list.paths.iter().any(|p| p == "old.txt"))
                .await
                .unwrap();
            std::fs::rename(root.join("old.txt"), root.join("new.txt")).unwrap();
            second
                .wait_for(|list| list.paths.as_slice() == ["new.txt"])
                .await
                .unwrap();
            let revision = second.borrow().tools;
            project_synced(&scope.project);
            second
                .wait_for(|list| list.tools != revision)
                .await
                .unwrap();
        })
        .await
        .unwrap();
    }
}
