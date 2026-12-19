//! Subscribe through the local provider's control socket. Never accept a
//! network endpoint or a path supplied by a room or project.
use super::super::TIMEOUT;
use super::{watch, Path, Result, SyncSender, Value, OFFLINE};
use futures_util::{SinkExt, StreamExt};
use std::{
    fs,
    os::unix::fs::{FileTypeExt, MetadataExt},
    path::PathBuf,
};
use tokio::{net::UnixStream, sync::mpsc::Receiver, time::timeout};
use tokio_tungstenite::{
    client_async_with_config,
    tungstenite::{protocol::WebSocketConfig, Message},
};

fn owner_uid() -> u32 {
    // SAFETY: geteuid has no arguments or memory preconditions.
    unsafe { libc::geteuid() }
}

pub(super) fn endpoint(home: &Path) -> Result<PathBuf> {
    let dir = home.join("app-server-control");
    let socket = dir
        .join("app-server-control.sock")
        .canonicalize()
        .map_err(|_| OFFLINE)?;
    let owner = owner_uid();
    for folder in [dir.as_path(), socket.parent().ok_or(OFFLINE)?] {
        let meta = fs::symlink_metadata(folder).map_err(|_| OFFLINE)?;
        if !meta.is_dir() || meta.uid() != owner || meta.mode() & 0o022 != 0 {
            return Err(OFFLINE.into());
        }
    }
    let meta = fs::symlink_metadata(&socket).map_err(|_| OFFLINE)?;
    if !meta.file_type().is_socket() || meta.uid() != owner {
        return Err(OFFLINE.into());
    }
    Ok(socket)
}

pub(super) async fn relay(
    path: PathBuf,
    mut input: Receiver<Value>,
    output: &SyncSender<Value>,
    changes: &watch::Sender<u64>,
) -> Result<()> {
    let start = async {
        let stream = UnixStream::connect(path).await.map_err(|_| OFFLINE)?;
        if stream.peer_cred().map_err(|_| OFFLINE)?.uid() != owner_uid() {
            return Err(OFFLINE.into());
        }
        let limit = Some(4 * 1024 * 1024);
        let config = WebSocketConfig::default()
            .max_message_size(limit)
            .max_frame_size(limit);
        let (socket, _) = client_async_with_config("ws://localhost/", stream, Some(config))
            .await
            .map_err(|_| OFFLINE)?;
        Ok::<_, String>(socket)
    };
    let mut socket = timeout(TIMEOUT, start).await.map_err(|_| OFFLINE)??;
    loop {
        tokio::select! {
            pending = input.recv() => {
                let Some(value) = pending else { break };
                let message = Message::Text(value.to_string().into());
                timeout(TIMEOUT, socket.send(message))
                    .await.map_err(|_| OFFLINE)?.map_err(|_| OFFLINE)?;
            }
            incoming = socket.next() => match incoming {
                Some(Ok(Message::Text(text))) => {
                    let value = serde_json::from_str(&text).map_err(|_| OFFLINE)?;
                    output.send(value).map_err(|_| OFFLINE)?;
                    changes.send_modify(|revision| *revision += 1);
                },
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
                _ => break,
            }
        }
    }
    Ok(())
}

#[test]
fn endpoint_requires_an_owner_controlled_socket() {
    use std::os::unix::{fs::PermissionsExt, net::UnixListener};
    // A long per-user temporary folder can exceed the Unix socket path limit.
    let home = tempfile::tempdir_in("/tmp").unwrap();
    let dir = home.path().join("app-server-control");
    fs::create_dir(&dir).unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
    let path = dir.join("app-server-control.sock");
    fs::write(&path, b"file").unwrap();
    assert!(endpoint(home.path()).is_err());
    fs::remove_file(&path).unwrap();
    let _listener = UnixListener::bind(&path).unwrap();
    assert_eq!(endpoint(home.path()).unwrap(), path.canonicalize().unwrap());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o722)).unwrap();
    assert!(endpoint(home.path()).is_err());
}
