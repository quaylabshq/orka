//! Only invalidations cross the event channels. The scoped command path checks
//! access again on every cursor read and immediately before provider dispatch.
use super::*;
use crate::{native, sync};
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::{sync::OnceLock, time::Duration};
use tauri::Emitter;
use tokio::sync::{oneshot, watch};

static APP: OnceLock<tauri::AppHandle> = OnceLock::new();
pub(crate) fn install(app: &tauri::AppHandle) {
    let _ = APP.set(app.clone());
}

pub(super) fn tell(scope: &Scope, kind: &str) {
    if let Some(app) = APP.get() {
        let _ = app.emit(
            "live-change",
            json!({"projectId":scope.project,"kind":kind}),
        );
    }
}

type Feeds = HashMap<Scope, std::sync::Weak<watch::Sender<bool>>>;
static FEEDS: LazyLock<Mutex<Feeds>> = LazyLock::new(Mutex::default);
type Listeners = HashMap<String, oneshot::Sender<()>>;
static LISTENERS: LazyLock<Mutex<Listeners>> = LazyLock::new(Mutex::default);

pub(super) fn reset() {
    directory::reset();
    if let Ok(mut listeners) = LISTENERS.lock() {
        listeners.clear();
    }
    if let Ok(mut feeds) = FEEDS.lock() {
        feeds.clear();
    }
}

pub(super) fn remote(scope: &Scope) -> watch::Receiver<bool> {
    let mut feeds = FEEDS.lock().unwrap_or_else(|e| e.into_inner());
    feeds.retain(|_, weak| weak.upgrade().is_some_and(|tx| tx.receiver_count() > 0));
    if let Some(sender) = feeds.get(scope).and_then(std::sync::Weak::upgrade) {
        return sender.subscribe();
    }
    let (tx, rx) = watch::channel(false);
    let tx = Arc::new(tx);
    feeds.insert(scope.clone(), Arc::downgrade(&tx));
    let scope = scope.clone();
    tauri::async_runtime::spawn(async move {
        tokio::select! {
            _ = tx.closed() => (),
            _ = connect(scope, &tx) => (),
        }
    });
    rx
}

async fn connect(scope: Scope, tx: &watch::Sender<bool>) {
    let mut backoff = 1;
    loop {
        if scope.open().is_err() {
            break;
        }
        let result = stream(&scope, tx).await;
        if tx.send_replace(false) {
            backoff = 1;
        }
        if matches!(result, Err(403 | 404 | 410)) {
            break;
        }
        tokio::time::sleep(Duration::from_secs(backoff)).await;
        backoff = (backoff * 2).min(20);
    }
}

async fn stream(scope: &Scope, tx: &watch::Sender<bool>) -> std::result::Result<(), u16> {
    let request = sync::request_at(&scope.account, &scope.origin, "POST", "/v2/live/events")
        .await
        .map_err(|_| 0u16)?;
    let mut response = tokio::time::timeout(
        Duration::from_secs(15),
        request
            .timeout(Duration::from_secs(3600))
            .json(&json!({"projectId":scope.project}))
            .send(),
    )
    .await
    .map_err(|_| 0u16)?
    .map_err(|_| 0u16)?;
    if !response.status().is_success() {
        return Err(response.status().as_u16());
    }
    if !response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|s| s.starts_with("text/event-stream"))
    {
        return Err(404);
    }
    let mut line = Vec::new();
    while let Some(bytes) = tokio::time::timeout(Duration::from_secs(35), response.chunk())
        .await
        .map_err(|_| 0u16)?
        .map_err(|_| 0u16)?
    {
        let mut wake = false;
        for b in bytes {
            if b == b'\n' {
                wake |= signal(&line);
                line.clear();
            } else if line.len() < 2048 {
                line.push(b);
            } else {
                return Err(0);
            }
        }
        if wake {
            scope.open().map_err(|_| 403u16)?;
            tx.send_replace(true);
        }
    }
    Ok(())
}

pub(super) fn signal(line: &[u8]) -> bool {
    line.strip_prefix(b"data:")
        .is_some_and(|v| matches!(v.trim_ascii(), b"ready" | b"change"))
}

pub(super) fn listen(scope: Scope, input: &Value) -> Result<Value> {
    let id = field(input, "subscription")?;
    Uuid::parse_str(id).map_err(|_| "Invalid subscription.")?;
    let (cancel, stop) = oneshot::channel();
    LISTENERS
        .lock()
        .map_err(|_| "Listener unavailable.")?
        .insert(id.to_string(), cancel);
    let mut rx = remote(&scope);
    let view = scope.clone();
    let catalog = input["catalog"] == true;
    if catalog {
        directory::subscribe(&scope);
    }
    tauri::async_runtime::spawn(async move {
        let _files = if catalog {
            let watcher = watch_catalog(view.clone());
            directory::invalidate(
                &view,
                directory::Change {
                    registry: true,
                    transcript: false,
                },
            );
            watcher
        } else {
            None
        };
        let updates = async {
            loop {
                let ready = *rx.borrow_and_update();
                if ready {
                    tell(&view, "team");
                }
                if rx.changed().await.is_err() {
                    tell(&view, "unavailable");
                    break;
                }
                if !*rx.borrow() {
                    tell(&view, "lost");
                }
            }
        };
        tokio::select! { _ = stop => (), _ = updates => () }
    });
    Ok(json!({"ok":true}))
}

pub(super) fn unlisten(input: &Value) -> Result<Value> {
    LISTENERS
        .lock()
        .map_err(|_| "Listener unavailable.")?
        .remove(field(input, "subscription")?);
    Ok(json!({"ok":true}))
}

// Track transcript directories, including atomic replacements. An opened
// external session owns its watcher independently of the selected project.
fn roots() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(home) = native::claude_home() {
        paths.extend([home.join("projects"), home.join("sessions")]);
    }
    if let Ok(home) = native::codex_home() {
        paths.extend([home.join("sessions"), home.join("thread-writer-locks")]);
    }
    paths
}

pub(super) fn catalog_change(event: &notify::Event) -> Option<directory::Change> {
    use notify::event::{EventKind, ModifyKind};
    if event.need_rescan() {
        return Some(directory::Change {
            registry: true,
            transcript: true,
        });
    }
    if event.kind.is_access() {
        return None;
    }
    let structural = !matches!(
        event.kind,
        EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Metadata(_))
    );
    let mut change = None;
    for path in &event.paths {
        match path.extension().and_then(|ext| ext.to_str()) {
            Some("jsonl") if structural => {
                change
                    .get_or_insert_with(directory::Change::default)
                    .transcript = true;
            }
            Some("json") if structural => {
                change
                    .get_or_insert_with(directory::Change::default)
                    .registry = true;
            }
            Some("lock") => {
                change.get_or_insert_with(directory::Change::default);
            }
            _ if structural && path.is_dir() => {
                change = Some(directory::Change {
                    registry: true,
                    transcript: true,
                });
            }
            _ => {}
        }
    }
    change
}

fn watch_catalog(scope: Scope) -> Option<RecommendedWatcher> {
    let paths = roots();
    let tracked = paths.clone();
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
        if let Ok(event) = event {
            if event.need_rescan()
                || event
                    .paths
                    .iter()
                    .any(|path| tracked.iter().any(|root| path.starts_with(root)))
            {
                if let Some(change) = catalog_change(&event) {
                    directory::invalidate(&scope, change);
                } else if event.kind.is_modify() {
                    directory::appended(&scope, &event.paths);
                }
            }
        }
    })
    .ok()?;
    for root in paths {
        if root.is_dir() {
            let _ = watcher.watch(&root, RecursiveMode::Recursive);
        } else if let Some(parent) = root.parent() {
            // The first session can create the directory after subscription.
            let _ = watcher.watch(parent, RecursiveMode::Recursive);
        }
    }
    Some(watcher)
}

pub(super) fn observe(host: &Arc<Host>) -> Result<()> {
    let mut state = host.lock()?;
    let weak = Arc::downgrade(host);
    if let Some(runtime) = &state.runtime {
        inventory::observe(host, runtime);
        let mut changes = runtime.changes();
        let runtime = Arc::downgrade(runtime);
        state.watcher = None;
        tauri::async_runtime::spawn(async move {
            loop {
                // Drain bounded output even when the owner has navigated away.
                let Some(provider) = runtime.upgrade() else {
                    break;
                };
                let pending = weak.clone();
                let _ = tokio::task::spawn_blocking(move || {
                    if let Err(error) = provider.drain() {
                        if let Some(host) = pending.upgrade() {
                            tell(&host.scope, "catalog");
                        }
                        return Err(error);
                    }
                    if let Some(host) = pending.upgrade() {
                        host.advance()?
                    }
                    Ok::<(), String>(())
                })
                .await;
                if let Some(current) = weak.upgrade() {
                    current.signal();
                } else {
                    break;
                }
                let closed = changes.changed().await.is_err();
                tokio::time::sleep(Duration::from_millis(65)).await;
                changes.borrow_and_update();
                if closed {
                    break;
                }
            }
        });
    } else {
        let paths: Vec<PathBuf> = state
            .history
            .stamps
            .iter()
            .map(|(p, _)| p.clone())
            .collect();
        let tracked = paths.clone();
        let id = host.native.clone();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                let Ok(e) = event else {
                    return;
                };
                if e.need_rescan()
                    || !e.kind.is_access()
                        && e.paths.iter().any(|p| {
                            tracked.contains(p)
                                || p.file_stem().is_some_and(|s| s.to_string_lossy() == id)
                                || p.extension().is_some_and(|s| s == "json")
                        })
                {
                    if let Some(host) = weak.upgrade() {
                        if host.tool == "codex"
                            && (e.need_rescan() || e.paths.iter().any(|p| tracked.contains(p)))
                        {
                            handover::on_change(&host, true);
                        }
                        if host.tool == "claude"
                            && catalog_change(&e).is_some_and(|change| change.registry)
                        {
                            handover::on_change(&host, false);
                            directory::invalidate(
                                &host.scope,
                                directory::Change {
                                    registry: true,
                                    transcript: false,
                                },
                            );
                        }
                        host.signal()
                    }
                }
            })
            .map_err(|_| "Could not watch the original conversation.")?;
        for root in paths
            .iter()
            .filter_map(|p| p.parent())
            .collect::<std::collections::HashSet<_>>()
        {
            watcher
                .watch(root, RecursiveMode::NonRecursive)
                .map_err(|_| "Could not watch the original conversation.")?;
        }
        for path in roots().into_iter().filter(|p| {
            p.ends_with("thread-writer-locks")
                || (p.ends_with("sessions") && p.parent() == native::claude_home().ok().as_deref())
        }) {
            let _ = watcher.watch(&path, RecursiveMode::NonRecursive);
        }
        state.watcher = Some(watcher);
        if state.history.observed && host.tool == "codex" {
            watch_release(host);
        }
    }
    drop(state);
    host.signal();
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn watch_writes<'a>(
    host: &Arc<Host>,
    paths: impl Iterator<Item = &'a std::path::Path>,
) -> std::io::Result<std::os::unix::net::UnixStream> {
    use kqueue::{EventFilter, FilterFlag, Ident};
    use std::os::{fd::AsRawFd, unix::net::UnixStream};
    let (cancel, closed) = UnixStream::pair()?;
    let mut writes = kqueue::Watcher::new()?;
    writes.add_fd(
        closed.as_raw_fd(),
        EventFilter::EVFILT_READ,
        FilterFlag::empty(),
    )?;
    for path in paths {
        writes.add_filename(path, EventFilter::EVFILT_VNODE, FilterFlag::NOTE_WRITE)?;
    }
    writes.watch()?;
    let host = Arc::downgrade(host);
    std::thread::Builder::new()
        .name("live-reply".into())
        .spawn(move || {
            // Dropping the pending move closes the peer and wakes this iterator.
            for event in &writes {
                if event.ident == Ident::Fd(closed.as_raw_fd()) {
                    break;
                }
                let Some(host) = host.upgrade() else { break };
                handover::on_change(&host, true);
            }
        })?;
    Ok(cancel)
}

// An advisory unlock does not modify the file. Wait in the OS instead of
// re-reading the provider registry or repeatedly testing the lock.
fn watch_release(host: &Arc<Host>) {
    let weak = Arc::downgrade(host);
    wait_release(&host.native, move || {
        if let Some(host) = weak.upgrade() {
            handover::on_change(&host, false);
            host.signal();
            tell(&host.scope, "catalog");
        }
    });
}

pub(super) fn wait_release(native: &str, notify: impl FnOnce() + Send + 'static) -> bool {
    use std::fs::OpenOptions;
    if Uuid::parse_str(native).is_err() {
        return false;
    }
    let Ok(home) = native::codex_home() else {
        return false;
    };
    let path = home
        .join("thread-writer-locks")
        .join(format!("{}.lock", native));
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let Ok(file) = options.open(path) else {
        return false;
    };
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return false;
    }
    std::thread::Builder::new()
        .name("session-release".into())
        .spawn(move || {
            if fs2::FileExt::lock_shared(&file).is_ok() {
                drop(file);
                notify();
            }
        })
        .is_ok()
}
