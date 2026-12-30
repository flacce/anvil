//! `DashMap`-backed real-time build event & ANSI log broadcast hub (mirrors `velvet-realtime`).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use ci_common::{BuildEvent, BuildStatus, LogEvent};
use dashmap::DashMap;
use tokio::sync::broadcast;
use tokio::sync::oneshot;
use uuid::Uuid;

const LOG_BUFFER_LIMIT: usize = 2000;

pub struct BuildLogChannel {
    tx: broadcast::Sender<LogEvent>,
    recent: Mutex<VecDeque<(usize, String)>>,
    next_seq: Mutex<usize>,
    done: Mutex<Option<(BuildStatus, Option<i32>, i64)>>,
}

impl BuildLogChannel {
    fn new() -> Self {
        let (tx, _) = broadcast::channel(512);
        Self {
            tx,
            recent: Mutex::new(VecDeque::with_capacity(256)),
            next_seq: Mutex::new(0),
            done: Mutex::new(None),
        }
    }

    pub fn push_line(&self, text: String) {
        let seq = {
            let mut n = self.next_seq.lock().unwrap_or_else(|e| e.into_inner());
            let cur = *n;
            *n += 1;
            cur
        };
        {
            let mut buf = self.recent.lock().unwrap_or_else(|e| e.into_inner());
            if buf.len() >= LOG_BUFFER_LIMIT {
                buf.pop_front();
            }
            buf.push_back((seq, text.clone()));
        }
        let _ = self.tx.send(LogEvent::Line { seq, text });
    }

    pub fn finish(&self, status: BuildStatus, exit_code: Option<i32>, duration_ms: i64) {
        *self.done.lock().unwrap_or_else(|e| e.into_inner()) = Some((status, exit_code, duration_ms));
        let _ = self.tx.send(LogEvent::Done {
            status,
            exit_code,
            duration_ms,
        });
    }

    pub fn snapshot_and_subscribe(
        &self,
    ) -> (Vec<LogEvent>, Option<(BuildStatus, Option<i32>, i64)>, broadcast::Receiver<LogEvent>) {
        let rx = self.tx.subscribe();
        let snapshot = self
            .recent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(seq, text)| LogEvent::Line {
                seq: *seq,
                text: text.clone(),
            })
            .collect();
        let done = *self.done.lock().unwrap_or_else(|e| e.into_inner());
        (snapshot, done, rx)
    }
}

pub struct BuildHub {
    events_tx: broadcast::Sender<BuildEvent>,
    logs: DashMap<Uuid, Arc<BuildLogChannel>>,
    cancels: DashMap<Uuid, oneshot::Sender<()>>,
    active_by_job: DashMap<Uuid, Uuid>,
}

impl Default for BuildHub {
    fn default() -> Self {
        Self::new()
    }
}

impl BuildHub {
    pub fn new() -> Self {
        let (events_tx, _) = broadcast::channel(256);
        Self {
            events_tx,
            logs: DashMap::new(),
            cancels: DashMap::new(),
            active_by_job: DashMap::new(),
        }
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<BuildEvent> {
        self.events_tx.subscribe()
    }

    pub fn emit(&self, event: BuildEvent) {
        let _ = self.events_tx.send(event);
    }

    pub fn register_build(&self, job_id: Uuid, build_id: Uuid) -> (Arc<BuildLogChannel>, oneshot::Receiver<()>) {
        let ch = Arc::new(BuildLogChannel::new());
        let (cancel_tx, cancel_rx) = oneshot::channel();
        self.logs.insert(build_id, ch.clone());
        self.cancels.insert(build_id, cancel_tx);
        self.active_by_job.insert(job_id, build_id);
        (ch, cancel_rx)
    }

    pub fn get_log_channel(&self, build_id: Uuid) -> Option<Arc<BuildLogChannel>> {
        self.logs.get(&build_id).map(|v| v.clone())
    }

    pub fn active_build_for_job(&self, job_id: Uuid) -> Option<Uuid> {
        self.active_by_job.get(&job_id).map(|v| *v)
    }

    pub fn active_count(&self) -> usize {
        self.cancels.len()
    }

    pub fn cancel_build(&self, build_id: Uuid) -> bool {
        if let Some((_, tx)) = self.cancels.remove(&build_id) {
            let _ = tx.send(());
            true
        } else {
            false
        }
    }

    pub fn complete_build(&self, job_id: Uuid, build_id: Uuid, status: BuildStatus, exit_code: Option<i32>, duration_ms: i64) {
        self.cancels.remove(&build_id);
        if let Some(entry) = self.active_by_job.get(&job_id)
            && *entry == build_id
        {
            drop(entry);
            self.active_by_job.remove(&job_id);
        }
        if let Some(ch) = self.logs.get(&build_id) {
            ch.finish(status, exit_code, duration_ms);
        }
    }

    /// Drops completed log channel from RAM once clients have had a moment (logs are persisted on disk).
    pub fn evict_log_channel(&self, build_id: Uuid) {
        self.logs.remove(&build_id);
    }
}
