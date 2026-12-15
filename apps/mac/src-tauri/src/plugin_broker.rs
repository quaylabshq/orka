use crate::{
    db::{self, Result},
    plugin_connection, plugin_mcp,
    plugin_process::Peer,
};
use fs2::FileExt;
use serde_json::{json, Value};
use std::{
    fs,
    future::Future,
    io::{ErrorKind, Read, Write},
    os::{
        fd::AsRawFd,
        unix::{
            fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
            net::{UnixListener, UnixStream},
        },
    },
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    sync::{watch, Semaphore},
};

const RESPONSE_LIMIT: usize = 16_000_000;
const MAX_CONCURRENT: usize = 16;
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const WRITE_TIMEOUT: Duration = Duration::from_secs(35);
const BUSY_WRITE_TIMEOUT: Duration = Duration::from_millis(500);
const ACCEPT_BACKOFF: Duration = Duration::from_millis(50);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(500);
pub(crate) const UNAVAILABLE: &str = "Orka desktop is unavailable. Open Orka and try again.";
/// The broker's answer when it already serves as many requests as it takes at
/// once. The helper tries again later.
pub(crate) const FULL: &str = "Orka is busy with other assistant requests. Try again shortly.";
/// A connection that ended without an answer.
const CLOSED: &str = "Connector transport closed";
const RESPONSE_TOO_LARGE: &str = "Connector response exceeds the supported size limit";

pub(crate) fn directory() -> Result<PathBuf> {
    let profile = db::root()?;
    Ok(PathBuf::from("/tmp").join(format!(
        "orka-connector-{}-{}",
        unsafe { libc::geteuid() },
        &db::digest(profile.to_string_lossy().as_bytes())[..24]
    )))
}
fn secure_directory(create: bool) -> Result<PathBuf> {
    let path = directory()?;
    if create {
        match fs::DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    let meta = fs::symlink_metadata(&path).map_err(|_| UNAVAILABLE)?;
    if !meta.is_dir()
        || meta.file_type().is_symlink()
        || meta.uid() != unsafe { libc::geteuid() }
        || meta.mode() & 0o777 != 0o700
    {
        return Err("Unsafe Orka connector directory".into());
    }
    Ok(path)
}
pub(crate) fn verify_peer(stream: &impl AsRawFd) -> Result<()> {
    #[cfg(target_os = "macos")]
    let uid = {
        let (mut uid, mut gid) = (0, 0);
        if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) } != 0 {
            return Err("Cannot verify connector peer".into());
        }
        uid
    };
    #[cfg(target_os = "linux")]
    let uid = {
        let mut credentials: libc::ucred = unsafe { std::mem::zeroed() };
        let mut length = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        if unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut credentials as *mut libc::ucred).cast(),
                &mut length,
            )
        } != 0
        {
            return Err("Cannot verify connector peer".into());
        }
        credentials.uid
    };
    if uid != unsafe { libc::geteuid() } {
        return Err("Connector peer belongs to another user".into());
    }
    Ok(())
}
fn read_frame(stream: &mut UnixStream, limit: usize) -> Result<(Value, usize)> {
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).map_err(|_| CLOSED)?;
    let len = u32::from_be_bytes(header) as usize;
    if len == 0 || len > limit {
        return Err("Invalid connector frame size".into());
    }
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).map_err(|_| CLOSED)?;
    serde_json::from_slice(&body)
        .map(|value| (value, len))
        .map_err(|_| "Invalid connector message".into())
}

async fn read_frame_async(
    stream: &mut tokio::net::UnixStream,
    limit: usize,
) -> Result<(Value, usize)> {
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).await.map_err(|_| CLOSED)?;
    let len = u32::from_be_bytes(header) as usize;
    if len == 0 || len > limit {
        return Err("Invalid connector frame size".into());
    }
    let mut body = vec![0u8; len];
    stream.read_exact(&mut body).await.map_err(|_| CLOSED)?;
    serde_json::from_slice(&body)
        .map(|value| (value, len))
        .map_err(|_| "Invalid connector message".into())
}

fn request_limit(request: &Value) -> usize {
    let tool = if request["operation"] == "call" {
        request["name"].as_str()
    } else {
        None
    };
    plugin_mcp::request_limit(tool)
}

async fn read_request_async(stream: &mut tokio::net::UnixStream) -> Result<Value> {
    let (request, size) = tokio::time::timeout(
        READ_TIMEOUT,
        read_frame_async(stream, plugin_mcp::MAX_REQUEST_SIZE),
    )
    .await
    .map_err(|_| CLOSED)??;
    if size > request_limit(&request) {
        return Err("Invalid connector frame size".into());
    }
    Ok(request)
}

#[cfg(test)]
#[test]
fn request_frame_accepts_larger_browser_handoffs_only() {
    let regular = plugin_mcp::request_limit(None);
    let handoff = plugin_mcp::MAX_REQUEST_SIZE;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        for (operation, name, size, accepted) in [
            ("call", "list_handoffs", regular, true),
            ("call", "list_handoffs", regular + 1, false),
            ("initialize", "create_handoff", regular + 1, false),
            ("call", "create_handoff", handoff, true),
            ("call", "create_handoff", handoff + 1, false),
        ] {
            let (mut client, mut broker) = tokio::net::UnixStream::pair().unwrap();
            let mut request = json!({"operation":operation,"name":name,"arguments":{"title":""}});
            let empty_len = request.to_string().len();
            request["arguments"]["title"] = json!("a".repeat(size - empty_len));
            let bytes = serde_json::to_vec(&request).unwrap();
            assert_eq!(bytes.len(), size);
            let writer = tokio::spawn(async move {
                client
                    .write_all(&(size as u32).to_be_bytes())
                    .await
                    .unwrap();
                let _ = client.write_all(&bytes).await;
            });
            assert_eq!(
                read_request_async(&mut broker).await.is_ok(),
                accepted,
                "{operation} {name} {size}"
            );
            drop(broker);
            writer.await.unwrap();
        }
    });
}

#[derive(Debug, PartialEq, Eq)]
enum FrameEncodeError {
    TooLarge,
    Serialize(String),
}

/// Encodes a value as a frame: its length, then its JSON.
fn encode_frame(value: &Value, limit: usize) -> std::result::Result<Vec<u8>, FrameEncodeError> {
    let mut frame = vec![0; 4];
    serde_json::to_writer(&mut frame, value)
        .map_err(|e| FrameEncodeError::Serialize(e.to_string()))?;
    let size = frame.len() - 4;
    if size > limit {
        return Err(FrameEncodeError::TooLarge);
    }
    let len = u32::try_from(size).map_err(|_| FrameEncodeError::TooLarge)?;
    frame[..4].copy_from_slice(&len.to_be_bytes());
    Ok(frame)
}

fn encode(value: &Value, limit: usize) -> Result<Vec<u8>> {
    encode_frame(value, limit).map_err(|error| match error {
        FrameEncodeError::TooLarge => "Connector response exceeds size limit".into(),
        FrameEncodeError::Serialize(message) => message,
    })
}

fn encode_response_frame(response: &Value, limit: usize) -> Result<Vec<u8>> {
    match encode_frame(response, limit) {
        Ok(frame) => Ok(frame),
        Err(FrameEncodeError::TooLarge) => {
            encode(&json!({"error": RESPONSE_TOO_LARGE}), RESPONSE_LIMIT)
        }
        Err(FrameEncodeError::Serialize(error)) => encode(&json!({"error": error}), RESPONSE_LIMIT),
    }
}

async fn write_raw_frame_async(
    stream: &mut tokio::net::UnixStream,
    frame: &[u8],
    timeout: Duration,
) -> Result<()> {
    tokio::time::timeout(timeout, async {
        stream.write_all(frame).await?;
        stream.flush().await
    })
    .await
    .map_err(|_| CLOSED)?
    .map_err(|_| CLOSED.into())
}

async fn write_response_async(
    stream: &mut tokio::net::UnixStream,
    response: &Value,
    limit: usize,
    timeout: Duration,
) -> Result<()> {
    let frame = encode_response_frame(response, limit)?;
    write_raw_frame_async(stream, &frame, timeout).await
}

#[cfg(test)]
fn write_frame(stream: &mut UnixStream, value: &Value, limit: usize) -> Result<()> {
    stream
        .write_all(&encode(value, limit)?)
        .map_err(|_| CLOSED.into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AcceptErrorAction {
    Retry,
    Backoff,
    Fatal,
}

fn classify_accept_error(error: &std::io::Error) -> AcceptErrorAction {
    match error.kind() {
        ErrorKind::Interrupted
        | ErrorKind::WouldBlock
        | ErrorKind::ConnectionAborted
        | ErrorKind::ConnectionReset => AcceptErrorAction::Retry,
        _ => match error.raw_os_error() {
            Some(libc::EINTR | libc::EAGAIN | libc::ECONNABORTED | libc::ECONNRESET) => {
                AcceptErrorAction::Retry
            }
            Some(libc::EMFILE | libc::ENFILE | libc::ENOBUFS | libc::ENOMEM) => {
                AcceptErrorAction::Backoff
            }
            _ => AcceptErrorAction::Fatal,
        },
    }
}

fn remove_owned_socket(path: &Path, socket_id: (u64, u64)) {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return;
    };
    if (meta.dev(), meta.ino()) == socket_id {
        let _ = fs::remove_file(path);
    }
}

pub(crate) struct Broker {
    shutdown: watch::Sender<bool>,
    thread: Option<std::thread::JoinHandle<()>>,
    path: PathBuf,
    socket_id: (u64, u64),
    _lock: fs::File,
}
impl Drop for Broker {
    fn drop(&mut self) {
        let _ = self.shutdown.send(true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        remove_owned_socket(&self.path, self.socket_id);
    }
}

async fn handle_connection<F, Fut>(
    mut stream: tokio::net::UnixStream,
    peer: Peer,
    handler: Arc<F>,
    shutdown: watch::Receiver<bool>,
) where
    F: Fn(Value, Peer) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Value>> + 'static,
{
    let result = match read_request_async(&mut stream).await {
        Ok(request) => {
            let handle = tokio::runtime::Handle::current();
            let mut task_shutdown = shutdown;
            match tokio::task::spawn_blocking(move || {
                handle.block_on(async move {
                    if *task_shutdown.borrow() {
                        return Err(CLOSED.into());
                    }
                    tokio::select! {
                        biased;
                        _ = task_shutdown.changed() => Err(CLOSED.into()),
                        result = handler(request, peer) => result,
                    }
                })
            })
            .await
            {
                Ok(result) => result,
                Err(_) => return,
            }
        }
        Err(error) => Err(error),
    };
    let response = match result {
        Ok(value) => json!({"value": value}),
        Err(error) => json!({"error": error}),
    };
    let _ = write_response_async(&mut stream, &response, RESPONSE_LIMIT, WRITE_TIMEOUT).await;
}

async fn accept_loop<F, Fut>(
    listener: tokio::net::UnixListener,
    mut shutdown: watch::Receiver<bool>,
    max_concurrent: usize,
    busy_frame: Vec<u8>,
    handler: Arc<F>,
) where
    F: Fn(Value, Peer) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Value>> + 'static,
{
    let semaphore = Arc::new(Semaphore::new(max_concurrent));
    loop {
        if *shutdown.borrow() {
            break;
        }
        let accept_result = tokio::select! {
            biased;
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    break;
                }
                continue;
            }
            result = listener.accept() => result,
        };
        match accept_result {
            Ok((mut stream, _)) => {
                let Ok(permit) = semaphore.clone().try_acquire_owned() else {
                    // Say so without reading the request, so the helper
                    // knows to try again.
                    let _ =
                        write_raw_frame_async(&mut stream, &busy_frame, BUSY_WRITE_TIMEOUT).await;
                    continue;
                };
                let Ok(peer) = Peer::read(&stream) else {
                    drop(permit);
                    continue;
                };
                let handler = handler.clone();
                let task_shutdown = shutdown.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    handle_connection(stream, peer, handler, task_shutdown).await;
                });
            }
            Err(error) => match classify_accept_error(&error) {
                AcceptErrorAction::Retry => continue,
                AcceptErrorAction::Backoff => {
                    tokio::select! {
                        biased;
                        changed = shutdown.changed() => {
                            if changed.is_err() || *shutdown.borrow() {
                                break;
                            }
                        }
                        _ = tokio::time::sleep(ACCEPT_BACKOFF) => {}
                    }
                }
                AcceptErrorAction::Fatal => break,
            },
        }
    }
}

fn start_broker<F, Fut>(
    path: PathBuf,
    lock: fs::File,
    max_concurrent: usize,
    handler: F,
) -> Result<Broker>
where
    F: Fn(Value, Peer) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<Value>> + 'static,
{
    let busy_frame = encode(&json!({"error": FULL}), RESPONSE_LIMIT)?;
    let workers = std::thread::available_parallelism()
        .map(|count| count.get().clamp(2, 4))
        .unwrap_or(2);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .max_blocking_threads(max_concurrent.max(4))
        .thread_name("orka-plugin-broker")
        .enable_all()
        .build()
        .map_err(|e| format!("Cannot start desktop connector runtime: {e}"))?;
    match fs::remove_file(&path) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => {
            runtime.shutdown_background();
            return Err(e.to_string());
        }
    }
    let listener = match UnixListener::bind(&path) {
        Ok(listener) => listener,
        Err(e) => {
            runtime.shutdown_background();
            return Err(format!("Cannot start desktop connector: {e}"));
        }
    };
    let setup = (|| -> Result<(tokio::net::UnixListener, (u64, u64))> {
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
        let meta = fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        let socket_id = (meta.dev(), meta.ino());
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let tokio_listener = {
            let _guard = runtime.enter();
            tokio::net::UnixListener::from_std(listener)
                .map_err(|e| format!("Cannot start desktop connector: {e}"))?
        };
        Ok((tokio_listener, socket_id))
    })();
    let (tokio_listener, socket_id) = match setup {
        Ok(value) => value,
        Err(error) => {
            let _ = fs::remove_file(&path);
            runtime.shutdown_background();
            return Err(error);
        }
    };
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let handler = Arc::new(handler);
    let thread = match std::thread::Builder::new()
        .name("orka-plugin-broker-accept".into())
        .spawn(move || {
            runtime.block_on(accept_loop(
                tokio_listener,
                shutdown_rx,
                max_concurrent,
                busy_frame,
                handler,
            ));
            runtime.shutdown_timeout(SHUTDOWN_TIMEOUT);
        }) {
        Ok(thread) => thread,
        Err(error) => {
            remove_owned_socket(&path, socket_id);
            return Err(format!("Cannot start desktop connector thread: {error}"));
        }
    };
    Ok(Broker {
        shutdown: shutdown_tx,
        thread: Some(thread),
        path,
        socket_id,
        _lock: lock,
    })
}

pub(crate) fn start() -> Result<Broker> {
    let dir = secure_directory(true)?;
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join("owner.lock"))
        .map_err(|e| e.to_string())?;
    lock.try_lock_exclusive()
        .map_err(|_| "The Orka desktop connector is already running")?;
    let path = dir.join("broker.sock");
    start_broker(path, lock, MAX_CONCURRENT, |request, peer| async move {
        dispatch(&request, &peer).await
    })
}

async fn dispatch(request: &Value, peer: &Peer) -> Result<Value> {
    if request["version"] != 1 {
        return Err("Unsupported connector transport".into());
    }
    let id = request["sessionId"]
        .as_str()
        .ok_or("Missing connector session")?;
    let secret = request["secret"]
        .as_str()
        .ok_or("Missing connector credential")?;
    if matches!(
        request["operation"].as_str(),
        Some("close" | "tools" | "call")
    ) {
        plugin_connection::identify_session(id, secret, peer)?;
    }
    match request["operation"].as_str().unwrap_or("") {
        "initialize" => {
            let result = plugin_connection::initialize_session(
                id,
                secret,
                request["clientName"].as_str().unwrap_or("Assistant"),
                peer,
                peer.verified_app(),
            )?;
            if result["raiseConsent"] == true {
                if let Ok(root) = db::root() {
                    let _ = db::atomic(&root.join("connector-focus"), b"");
                }
            }
            Ok(result)
        }
        "close" => plugin_connection::close_session(id, secret).map(|_| json!({})),
        "tools" => {
            plugin_connection::session_status(id, secret)?;
            Ok(plugin_mcp::tools())
        }
        "call" => {
            let name = request["name"].as_str().unwrap_or("");
            let result = plugin_mcp::call_session(id, secret, name, &request["arguments"]).await;
            if result.as_ref().is_ok_and(|value| value["isError"] != true) {
                crate::onboarding::agent_called(
                    name,
                    plugin_mcp::writes(name, &request["arguments"]),
                );
            }
            result
        }
        _ => Err("Unknown connector transport operation".into()),
    }
}
pub(crate) fn exchange(request: &Value) -> Result<Value> {
    let dir = secure_directory(false)?;
    let path = dir.join("broker.sock");
    let meta = fs::symlink_metadata(&path).map_err(|_| UNAVAILABLE)?;
    use std::os::unix::fs::FileTypeExt;
    if !meta.file_type().is_socket()
        || meta.uid() != unsafe { libc::geteuid() }
        || meta.mode() & 0o777 != 0o600
    {
        return Err("Unsafe Orka connector socket".into());
    }
    let stream = UnixStream::connect(path).map_err(|_| UNAVAILABLE)?;
    verify_peer(&stream)?;
    send(stream, request)
}

/// Sends a request on a connection to the broker and returns its answer.
fn send(mut stream: UnixStream, request: &Value) -> Result<Value> {
    let frame = encode(request, request_limit(request))?;
    // A full broker answers without reading the request and closes the
    // connection. macOS then refuses these timeouts, and sending fails, but
    // the answer can still be read.
    let open = stream
        .set_read_timeout(Some(Duration::from_secs(90)))
        .is_ok()
        && stream
            .set_write_timeout(Some(Duration::from_secs(5)))
            .is_ok();
    if open {
        if let Err(error) = stream.write_all(&frame) {
            // Only a closed connection can still hold an answer. A desktop
            // that stopped reading, so that sending timed out, won't answer.
            if !matches!(
                error.kind(),
                ErrorKind::BrokenPipe | ErrorKind::ConnectionReset
            ) {
                return Err(CLOSED.into());
            }
        }
    }
    let (response, _) = read_frame(&mut stream, RESPONSE_LIMIT)?;
    if let Some(error) = response["error"].as_str() {
        return Err(error.into());
    }
    response
        .get("value")
        .cloned()
        .ok_or("Invalid desktop connector response".into())
}

#[cfg(test)]
#[test]
fn a_closed_connection_still_gives_the_broker_answer() {
    let request = json!({"version":1,"operation":"initialize"});
    // A broker that closed without answering.
    let (helper, broker) = UnixStream::pair().unwrap();
    drop(broker);
    assert_eq!(send(helper, &request).unwrap_err(), CLOSED);
    // A full broker that answered and closed before the helper sent anything.
    let (helper, mut broker) = UnixStream::pair().unwrap();
    write_frame(&mut broker, &json!({"error":FULL}), RESPONSE_LIMIT).unwrap();
    drop(broker);
    assert_eq!(send(helper, &request).unwrap_err(), FULL);
}

#[cfg(test)]
#[test]
fn a_request_the_desktop_does_not_take_fails_without_waiting_for_an_answer() {
    // A desktop that stops reading makes sending time out. On a non-blocking
    // connection sending fails the same way at once, and an answer already
    // waiting shows whether the helper still waited for one.
    let (helper, mut broker) = UnixStream::pair().unwrap();
    write_frame(&mut broker, &json!({"value":"answered"}), RESPONSE_LIMIT).unwrap();
    helper.set_nonblocking(true).unwrap();
    let request = json!({"version":1,"operation":"initialize","clientName":"a".repeat(1_900_000)});
    assert_eq!(send(helper, &request), Err(CLOSED.into()));
    drop(broker);
}

#[cfg(test)]
mod runtime_tests {
    use super::*;
    use std::{sync::Barrier, time::Instant};

    fn test_lock(dir: &Path) -> fs::File {
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(dir.join("owner.lock"))
            .unwrap();
        lock.try_lock_exclusive().unwrap();
        lock
    }

    fn exchange_at(path: &Path, request: &Value) -> Result<Value> {
        let stream = UnixStream::connect(path).map_err(|_| UNAVAILABLE)?;
        verify_peer(&stream)?;
        send(stream, request)
    }

    #[test]
    fn concurrent_requests_share_runtime_respect_limit_and_recover_after_panic_and_error() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let socket = dir.path().join("broker.sock");
        let (entered_tx, entered_rx) = std::sync::mpsc::channel();
        let release = Arc::new(tokio::sync::Notify::new());
        let release_for_handler = release.clone();

        let _broker = start_broker(
            socket.clone(),
            test_lock(dir.path()),
            2,
            move |request, _| {
                let entered_tx = entered_tx.clone();
                let release = release_for_handler.clone();
                async move {
                    let runtime_id = format!("{:?}", tokio::runtime::Handle::current().id());
                    match request["mode"].as_str().unwrap_or("") {
                        "hold_ok" => {
                            let _ = entered_tx.send("hold_ok");
                            release.notified().await;
                            Ok(json!({"runtimeId": runtime_id}))
                        }
                        "hold_panic" => {
                            let _ = entered_tx.send("hold_panic");
                            release.notified().await;
                            panic!("simulated connector handler panic");
                        }
                        "error" => Err("simulated connector error".into()),
                        _ => Ok(json!({"runtimeId": runtime_id})),
                    }
                }
            },
        )
        .unwrap();

        let socket_ok = socket.clone();
        let first = std::thread::spawn(move || {
            exchange_at(
                &socket_ok,
                &json!({"version":1,"operation":"initialize","mode":"hold_ok"}),
            )
        });
        let socket_panic = socket.clone();
        let second = std::thread::spawn(move || {
            exchange_at(
                &socket_panic,
                &json!({"version":1,"operation":"initialize","mode":"hold_panic"}),
            )
        });

        // Wait until both concurrency slots are actively occupied inside the shared runtime.
        assert!(entered_rx.recv_timeout(Duration::from_secs(2)).is_ok());
        assert!(entered_rx.recv_timeout(Duration::from_secs(2)).is_ok());

        // A third concurrent request must receive FULL without blocking on the active tasks.
        assert_eq!(
            exchange_at(
                &socket,
                &json!({"version":1,"operation":"initialize","mode":"ok"}),
            ),
            Err(FULL.into())
        );

        release.notify_waiters();
        let first_result = first.join().unwrap().unwrap();
        let second_result = second.join().unwrap();
        assert_eq!(second_result, Err(CLOSED.into()));

        // Both slots must be free again (no permit leaked by the panic), and subsequent
        // concurrent requests must run on the exact same Tokio runtime.
        let barrier = Arc::new(Barrier::new(2));
        let socket_err = socket.clone();
        let b1 = barrier.clone();
        let third = std::thread::spawn(move || {
            b1.wait();
            exchange_at(
                &socket_err,
                &json!({"version":1,"operation":"initialize","mode":"error"}),
            )
        });
        let socket_reuse = socket.clone();
        let b2 = barrier.clone();
        let fourth = std::thread::spawn(move || {
            b2.wait();
            exchange_at(
                &socket_reuse,
                &json!({"version":1,"operation":"initialize","mode":"ok"}),
            )
        });

        assert_eq!(
            third.join().unwrap(),
            Err("simulated connector error".into())
        );
        let fourth_result = fourth.join().unwrap().unwrap();
        assert_eq!(first_result["runtimeId"], fourth_result["runtimeId"]);

        // One final pair of concurrent requests verifies the error path also released its slot.
        let fifth = exchange_at(
            &socket,
            &json!({"version":1,"operation":"initialize","mode":"ok"}),
        )
        .unwrap();
        assert_eq!(first_result["runtimeId"], fifth["runtimeId"]);
    }

    #[test]
    fn oversized_response_reports_size_limit_without_misreporting_write_errors() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let socket = dir.path().join("broker.sock");
        let _broker = start_broker(
            socket.clone(),
            test_lock(dir.path()),
            2,
            |request, _| async move {
                if request["oversized"] == true {
                    Ok(json!({"payload": "x".repeat(RESPONSE_LIMIT + 1)}))
                } else {
                    Ok(json!({"ok": true}))
                }
            },
        )
        .unwrap();

        // Oversized response triggers the size-limit error frame cleanly before socket I/O.
        assert_eq!(
            exchange_at(
                &socket,
                &json!({"version":1,"operation":"initialize","oversized":true}),
            ),
            Err(RESPONSE_TOO_LARGE.into())
        );

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            // Closed peer socket returns a transport error without attempting a size-limit fallback.
            let (client, mut server) = tokio::net::UnixStream::pair().unwrap();
            drop(client);
            assert_eq!(
                write_response_async(
                    &mut server,
                    &json!({"value": "small"}),
                    RESPONSE_LIMIT,
                    WRITE_TIMEOUT,
                )
                .await,
                Err(CLOSED.into())
            );

            // A stalled peer whose write times out does not receive a fake size-limit error frame.
            let (mut client, mut server) = tokio::net::UnixStream::pair().unwrap();
            let large_valid = json!({"value": "a".repeat(1_500_000)});
            assert_eq!(
                write_response_async(
                    &mut server,
                    &large_valid,
                    RESPONSE_LIMIT,
                    Duration::from_millis(25),
                )
                .await,
                Err(CLOSED.into())
            );
            drop(server);
            let mut buffered = Vec::new();
            client.read_to_end(&mut buffered).await.unwrap();
            assert!(
                !buffered
                    .windows(RESPONSE_TOO_LARGE.len())
                    .any(|window| window == RESPONSE_TOO_LARGE.as_bytes()),
                "timed-out socket write must not append a fake size-limit error frame"
            );
        });
    }

    #[test]
    fn transient_accept_errors_are_classified_without_terminating_broker() {
        for kind in [
            ErrorKind::Interrupted,
            ErrorKind::WouldBlock,
            ErrorKind::ConnectionAborted,
            ErrorKind::ConnectionReset,
        ] {
            assert_eq!(
                classify_accept_error(&std::io::Error::from(kind)),
                AcceptErrorAction::Retry
            );
        }
        for code in [
            libc::EINTR,
            libc::EAGAIN,
            libc::ECONNABORTED,
            libc::ECONNRESET,
        ] {
            assert_eq!(
                classify_accept_error(&std::io::Error::from_raw_os_error(code)),
                AcceptErrorAction::Retry
            );
        }
        for code in [libc::EMFILE, libc::ENFILE, libc::ENOBUFS, libc::ENOMEM] {
            assert_eq!(
                classify_accept_error(&std::io::Error::from_raw_os_error(code)),
                AcceptErrorAction::Backoff
            );
        }
        for code in [libc::EBADF, libc::EINVAL] {
            assert_eq!(
                classify_accept_error(&std::io::Error::from_raw_os_error(code)),
                AcceptErrorAction::Fatal
            );
        }
    }

    #[test]
    fn graceful_shutdown_stops_listener_promptly_and_preserves_replaced_socket() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let socket = dir.path().join("broker.sock");
        let broker = start_broker(
            socket.clone(),
            test_lock(dir.path()),
            2,
            |_, _| async move { Ok(json!({"ok": true})) },
        )
        .unwrap();

        assert_eq!(
            exchange_at(&socket, &json!({"version":1,"operation":"initialize"})).unwrap(),
            json!({"ok": true})
        );

        // Hold an idle connection (which would otherwise wait 5s for READ_TIMEOUT) and ensure
        // shutdown wakes immediately without polling or blocking on the idle client.
        let _idle_client = UnixStream::connect(&socket).unwrap();
        let started = Instant::now();
        drop(broker);
        let elapsed = started.elapsed();
        assert!(
            elapsed < Duration::from_millis(250),
            "broker shutdown took {elapsed:?}"
        );
        assert!(!socket.exists());
        assert!(UnixStream::connect(&socket).is_err());

        // If another generation replaced the socket path with a new inode, dropping the old
        // broker must not delete the replacement.
        let broker = start_broker(
            socket.clone(),
            test_lock(dir.path()),
            2,
            |_, _| async move { Ok(json!({"ok": true})) },
        )
        .unwrap();
        fs::remove_file(&socket).unwrap();
        fs::write(&socket, b"replacement").unwrap();
        drop(broker);
        assert_eq!(fs::read(&socket).unwrap(), b"replacement");
    }
}
