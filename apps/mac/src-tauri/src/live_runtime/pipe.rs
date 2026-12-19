use super::{Result, Value, OFFLINE};
use crate::native;
use std::{
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread,
    time::{Duration, Instant},
};
use tokio::sync::watch;

/// Neither a stalled stdin nor an unbounded notification can block the host.
pub(super) struct Pipe {
    child: Option<Child>,
    input: Option<tokio::sync::mpsc::Sender<Value>>,
    output: Receiver<Value>,
    pub(super) updates: watch::Receiver<u64>,
}

const START: &str = "Could not start the local agent. Check the installation.";

pub(super) fn command(tool: &str, cwd: &Path) -> Result<Command> {
    let binary = native::binary(tool)?;
    if !binary.is_absolute() {
        return Err(START.into());
    }
    let path = native::cli_path(&binary);
    let search = std::env::split_paths(&path).filter(|dir| dir.is_absolute());
    let mut cmd = Command::new(&binary);
    cmd.current_dir(cwd)
        .env_clear()
        .env("PATH", std::env::join_paths(search).map_err(|_| START)?)
        .env("HOME", crate::db::home()?)
        .stderr(Stdio::null())
        .stdout(Stdio::piped());
    for key in [
        "TMPDIR",
        "LANG",
        "USER",
        "USERPROFILE",
        "SYSTEMROOT",
        "TEMP",
    ] {
        if let Some(value) = std::env::var_os(key) {
            cmd.env(key, value);
        }
    }
    Ok(cmd)
}

fn read_output(output: impl Read, tx: SyncSender<Value>, updates: watch::Sender<u64>) {
    let mut reader = BufReader::new(output);
    let mut line = String::new();
    loop {
        line.clear();
        if reader
            .by_ref()
            .take(4 * 1024 * 1024)
            .read_line(&mut line)
            .is_err()
            || !line.ends_with('\n')
        {
            break;
        }
        let Ok(value) = serde_json::from_str(&line) else {
            break;
        };
        if tx.send(value).is_err() {
            return;
        }
        updates.send_modify(|revision| *revision += 1);
    }
    // A final wake-up must observe disconnection even when no last line
    // arrived. Mark the output closed before publishing it.
    drop(tx);
    updates.send_modify(|revision| *revision += 1);
}

impl Pipe {
    pub(super) fn start(cmd: &mut Command) -> Result<Self> {
        let mut child = cmd.stdin(Stdio::piped()).spawn().map_err(|_| START)?;
        let mut stdin = child.stdin.take().ok_or(START)?;
        let stdout = child.stdout.take().ok_or(START)?;
        let (tx, output) = mpsc::sync_channel(16);
        let (input, mut rx) = tokio::sync::mpsc::channel::<Value>(8);
        let (changes, updates) = watch::channel(0);
        thread::spawn(move || read_output(stdout, tx, changes));
        thread::spawn(move || {
            while let Some(value) = rx.blocking_recv() {
                if serde_json::to_writer(&mut stdin, &value).is_err()
                    || stdin.write_all(b"\n").is_err()
                    || stdin.flush().is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            child: Some(child),
            input: Some(input),
            output,
            updates,
        })
    }

    // Only the local writer owns the process. Closing this pipe drops our
    // subscription without shutting down another window's turn.
    pub(super) fn shared(home: &Path) -> Result<Self> {
        #[cfg(unix)]
        {
            let (input, rx) = tokio::sync::mpsc::channel(8);
            let (tx, output) = mpsc::sync_channel(16);
            let (changes, updates) = watch::channel(0);
            let path = socket::endpoint(home)?;
            thread::Builder::new()
                .name("live-subscription".into())
                .spawn(move || {
                    if let Ok(executor) = tokio::runtime::Builder::new_current_thread()
                        .enable_all()
                        .build()
                    {
                        let _ = executor.block_on(socket::relay(path, rx, &tx, &changes));
                    }
                    drop(tx);
                    changes.send_modify(|revision| *revision += 1);
                })
                .map_err(|_| OFFLINE)?;
            Ok(Self {
                child: None,
                input: Some(input),
                output,
                updates,
            })
        }
        #[cfg(not(unix))]
        {
            let _ = home;
            Err(OFFLINE.into())
        }
    }

    pub(super) fn pid(&self) -> u32 {
        self.child.as_ref().map_or(0, Child::id)
    }

    pub(super) fn try_receive(&self) -> Result<Option<Value>> {
        match self.output.try_recv() {
            Ok(value) => Ok(Some(value)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(OFFLINE.into()),
        }
    }

    pub(super) fn receive(&self, end: Instant) -> Result<Value> {
        let timeout = end.checked_duration_since(Instant::now()).ok_or(OFFLINE)?;
        self.output
            .recv_timeout(timeout)
            .map_err(|_| OFFLINE.into())
    }

    pub(super) fn write(&self, value: Value) -> Result<()> {
        self.input
            .as_ref()
            .ok_or(OFFLINE)?
            .try_send(value)
            .map_err(|_| OFFLINE.into())
    }

    pub(super) fn stop(&mut self) {
        if self.input.take().is_none() {
            return;
        }
        let Some(child) = self.child.as_mut() else {
            return;
        };
        // Allow the provider to flush history and release the writer lock.
        let until = Instant::now() + Duration::from_millis(500);
        while let Some(remaining) = until.checked_duration_since(Instant::now()) {
            if self.output.recv_timeout(remaining).is_err() {
                break;
            }
        }
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(unix)]
mod socket;

#[cfg(target_os = "macos")]
pub(super) fn local_endpoint(home: &Path) -> Result<std::path::PathBuf> {
    socket::endpoint(home)
}
