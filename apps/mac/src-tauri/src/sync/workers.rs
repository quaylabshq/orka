//! A slow sync, heartbeat or local skill reader must not stall the others.
//! Each worker owns its runtime. Signal both together on handoff so they
//! can finish an in-flight token rotation within one shared shutdown budget.
use std::{sync::mpsc, thread, time::Duration};
use tokio::sync::watch;

// A session refresh can take 15 seconds. The installer allows 30 seconds.
pub(crate) const STOP_WAIT: Duration = Duration::from_secs(20);

pub(crate) struct Workers {
    pub(crate) stop: watch::Sender<bool>,
    ended: mpsc::Receiver<()>,
    threads: Vec<thread::JoinHandle<()>>,
}

impl Workers {
    pub(crate) fn start() -> Self {
        let (stop, _) = watch::channel(false);
        let (ending, ended) = mpsc::channel();
        let mut workers = Self {
            stop,
            ended,
            threads: Vec::new(),
        };
        workers.spawn("sync heartbeat", ending.clone(), crate::sync_heartbeat::run);
        workers.spawn("shared skill watch", ending, crate::skill_watch::run);
        workers
    }

    fn spawn<F: std::future::Future<Output = ()>>(
        &mut self,
        name: &str,
        ending: mpsc::Sender<()>,
        run: impl FnOnce(watch::Receiver<bool>) -> F + Send + 'static,
    ) {
        let stopped = self.stop.subscribe();
        if let Ok(thread) = thread::Builder::new().name(name.into()).spawn(move || {
            let _ending = ending;
            if let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                runtime.block_on(run(stopped));
            }
        }) {
            self.threads.push(thread);
        }
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.stop.send_replace(true);
        // The channel disconnects once both threads have finished.
        if self.ended.recv_timeout(STOP_WAIT) == Err(mpsc::RecvTimeoutError::Disconnected) {
            for thread in self.threads.drain(..) {
                let _ = thread.join();
            }
        }
    }
}
