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

/// Neither a stalled stdin nor an unbounded notification can block the host.
pub(super) struct Pipe {
    child: Child,
    input: Option<SyncSender<Value>>,
    output: Receiver<Value>,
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

fn read_output(output: impl Read, tx: SyncSender<Value>) {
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
            return;
        }
        let Ok(value) = serde_json::from_str(&line) else {
            return;
        };
        if tx.send(value).is_err() {
            return;
        }
    }
}

impl Pipe {
    pub(super) fn start(cmd: &mut Command) -> Result<Self> {
        let mut child = cmd.stdin(Stdio::piped()).spawn().map_err(|_| START)?;
        let mut stdin = child.stdin.take().ok_or(START)?;
        let stdout = child.stdout.take().ok_or(START)?;
        let (tx, output) = mpsc::sync_channel(16);
        let (input, rx) = mpsc::sync_channel::<Value>(8);
        thread::spawn(move || read_output(stdout, tx));
        thread::spawn(move || {
            for value in rx {
                if serde_json::to_writer(&mut stdin, &value).is_err()
                    || stdin.write_all(b"\n").is_err()
                    || stdin.flush().is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            input: Some(input),
            output,
        })
    }

    pub(super) fn pid(&self) -> u32 {
        self.child.id()
    }

    pub(super) fn poll(&self) -> Result<Option<Value>> {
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
        for _ in 0..15 {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        self.stop();
    }
}
