//! Background task hub (Phase 07E): std threads plus a
//! completion queue the Runtime drains at frame boundaries.
//! This is deliberately not an async executor: work runs on
//! plain `std::thread`s, results travel through one
//! mutex-guarded queue, and hosts are woken through a
//! callback (Linux: wake pipe in `select`; Android: JNI
//! frame request) — never by continuous polling.
//!
//! Workers never touch the framebuffer, compositor or GPU
//! resources: they only produce `Send` values/errors. The
//! Runtime applies completions on the UI thread when it
//! drains the hub (`tick`/`flush`/`dispatch`), which is
//! also when signals bound to the results are set. A
//! completion whose generation was superseded (a newer
//! `spawn_into` on the same signal, or a cancel) is dropped
//! as stale, so out-of-order finishes cannot resurrect old
//! results.

use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};

use crate::widgets::Signal;

/// Reusable state of a background operation.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum AsyncValue<T> {
    #[default]
    Idle,
    Loading,
    Success(T),
    Error(String),
    Cancelled,
}

impl<T> AsyncValue<T> {
    pub fn is_idle(&self) -> bool {
        matches!(self, AsyncValue::Idle)
    }

    pub fn is_loading(&self) -> bool {
        matches!(self, AsyncValue::Loading)
    }

    pub fn is_success(&self) -> bool {
        matches!(self, AsyncValue::Success(_))
    }

    pub fn is_error(&self) -> bool {
        matches!(self, AsyncValue::Error(_))
    }

    pub fn is_cancelled(&self) -> bool {
        matches!(self, AsyncValue::Cancelled)
    }

    pub fn value(&self) -> Option<&T> {
        match self {
            AsyncValue::Success(value) => Some(value),
            _ => None,
        }
    }

    pub fn error(&self) -> Option<&str> {
        match self {
            AsyncValue::Error(message) => Some(message),
            _ => None,
        }
    }
}

/// Cooperative cancellation token handed to task work.
/// Work should poll `is_cancelled` and return early; the
/// hub also treats a set flag at finish time as cancelled
/// regardless of the returned value.
#[derive(Clone)]
pub struct CancellationToken {
    flag: Arc<AtomicBool>,
}

impl CancellationToken {
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::SeqCst)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PayloadKind {
    Value,
    Error,
    Cancelled,
}

struct Completion {
    task_id: u64,
    kind: PayloadKind,
    value: Option<Box<dyn Any + Send>>,
    error: Option<String>,
}

type Sink = Box<dyn FnOnce(Completion) + Send>;

struct Control {
    cancelled: Arc<AtomicBool>,
}

type Job = Box<dyn FnOnce() + Send + 'static>;

/// Bounded worker pool state (RT-07), shared separately from
/// `HubInner` so idle workers never keep the hub alive: they
/// hold only this state (plus `Weak` refs inside jobs) and exit
/// when it is shut down (by `TaskHub::shutdown` or hub drop).
struct PoolState {
    jobs: Mutex<VecDeque<Job>>,
    available: Condvar,
    shutdown: AtomicBool,
    started: Mutex<usize>,
    /// Workers currently executing a job (M09.4).
    running: AtomicUsize,
}

/// Maximum concurrent worker threads (RT-07): spawns beyond
/// this queue instead of creating a thread per task.
const MAX_WORKERS: usize = 4;
/// Maximum queued (not yet running) jobs; beyond it new spawns
/// fail immediately with an Error completion (RT-07).
const MAX_QUEUED_TASKS: usize = 1024;
/// Maximum completions awaiting UI delivery (M04.4, ADR-009): the
/// delivery queue is bounded independently of the submission queue.
/// Workers block when it is full (backpressure) until the runtime
/// drains; shutdown with a full queue drops further completions.
const MAX_PENDING_COMPLETIONS: usize = 1024;

fn pool_worker(pool: Arc<PoolState>) {
    loop {
        let job = {
            let mut queue = pool
                .jobs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            loop {
                if pool.shutdown.load(Ordering::SeqCst) && queue.is_empty() {
                    return;
                }
                if let Some(job) = queue.pop_front() {
                    break job;
                }
                queue = pool
                    .available
                    .wait(queue)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
        };
        pool.running.fetch_add(1, Ordering::SeqCst);
        job();
        pool.running.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Read-only task accounting (M09.4): exact counters and
/// queue gauges, never payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskCounts {
    /// Jobs admitted to the pool (lifetime).
    pub submitted: u64,
    /// Completions delivered to sinks (lifetime).
    pub delivered: u64,
    /// Workers executing right now.
    pub running: usize,
    /// Jobs waiting for a worker (exact queue depth).
    pub queued_jobs: usize,
    /// Completions awaiting UI delivery (exact depth).
    pub pending_deliveries: usize,
}

struct HubInner {
    queue: Mutex<VecDeque<Completion>>,
    /// Signaled when delivery frees completion-queue space (M04.4).
    space: Condvar,
    sinks: Mutex<HashMap<u64, Sink>>,
    controls: Mutex<HashMap<u64, Arc<Control>>>,
    generations: Mutex<HashMap<usize, u64>>,
    next_generation: AtomicU64,
    /// Admitted (queued) submissions (M09.4).
    submitted: AtomicU64,
    /// Completions delivered to sinks (M09.4).
    delivered_total: AtomicU64,
    wake: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    next_id: AtomicU64,
    pool: Arc<PoolState>,
    /// Set by `shutdown`/drop: new spawns fail immediately.
    accepting: AtomicBool,
}

impl Drop for HubInner {
    fn drop(&mut self) {
        // Wake idle workers so they can exit (RT-07): last
        // strong hub ref is going away (runtime + handles).
        self.accepting.store(false, Ordering::SeqCst);
        if let Ok(controls) = self.controls.lock() {
            for control in controls.values() {
                control.cancelled.store(true, Ordering::SeqCst);
            }
        }
        self.pool.shutdown.store(true, Ordering::SeqCst);
        self.pool.available.notify_all();
        self.space.notify_all();
    }
}

/// Shared task hub. Cloneable (Arc inside); one per Runtime.
#[derive(Clone)]
pub struct TaskHub {
    inner: Arc<HubInner>,
}

impl Default for TaskHub {
    fn default() -> Self {
        Self::new()
    }
}

impl HubInner {
    fn next_generation(&self, key: usize) -> u64 {
        let mut generations = self
            .generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // A superseded worker may still finish after eviction and a new
        // claim. Never restart a signal's sequence at one on that path.
        let next = self.next_generation.fetch_add(1, Ordering::Relaxed);
        generations.insert(key, next);
        next
    }

    fn current_generation(&self, key: usize) -> u64 {
        self.generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&key)
            .copied()
            .unwrap_or(0)
    }

    fn wake_host(&self) {
        let callback = self
            .wake
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(callback) = callback {
            callback();
        }
    }

    /// Non-blocking enqueue for UI-thread producers (cancellations):
    /// returns false when the bounded delivery queue is full, and the
    /// caller delivers synchronously instead of blocking the UI thread.
    fn try_enqueue(&self, completion: Completion) -> bool {
        {
            let mut queue = self
                .queue
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if queue.len() >= MAX_PENDING_COMPLETIONS {
                return false;
            }
            queue.push_back(completion);
        }
        self.wake_host();
        true
    }

    /// Blocking enqueue for worker completions (M04.4 backpressure):
    /// workers wait for delivery space instead of growing the queue
    /// without bound. Shutdown wakes waiters; with a full queue at
    /// shutdown the completion is dropped (the runtime is terminating
    /// and will not drain again), guaranteeing workers can exit.
    fn enqueue_blocking(&self, completion: Completion) {
        let mut queue = self
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while queue.len() >= MAX_PENDING_COMPLETIONS
            && !self.pool.shutdown.load(Ordering::SeqCst)
        {
            queue = self
                .space
                .wait(queue)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        if queue.len() >= MAX_PENDING_COMPLETIONS {
            return;
        }
        queue.push_back(completion);
        drop(queue);
        self.wake_host();
    }

    /// Evicts the generation entry for `key` when it still
    /// holds `generation` (RT-05): called after a sink applied
    /// its completion, so the map stays bounded by live
    /// signals instead of every signal ever used.
    fn evict_generation(&self, key: usize, generation: u64) {
        let mut generations = self
            .generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if generations.get(&key).copied() == Some(generation) {
            generations.remove(&key);
        }
    }
}

impl TaskHub {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(HubInner {
                queue: Mutex::new(VecDeque::new()),
                space: Condvar::new(),
                sinks: Mutex::new(HashMap::new()),
                controls: Mutex::new(HashMap::new()),
                generations: Mutex::new(HashMap::new()),
                next_generation: AtomicU64::new(1),
            submitted: AtomicU64::new(0),
            delivered_total: AtomicU64::new(0),
                wake: Mutex::new(None),
                next_id: AtomicU64::new(1),
                pool: Arc::new(PoolState {
                    jobs: Mutex::new(VecDeque::new()),
                    available: Condvar::new(),
                    shutdown: AtomicBool::new(false),
                    started: Mutex::new(0),
                    running: AtomicUsize::new(0),
                }),
                accepting: AtomicBool::new(true),
            }),
        }
    }

    /// Installs the host wake callback (invoked from worker
    /// threads right after a completion is queued).
    pub fn set_wake_callback(&self, callback: impl Fn() + Send + Sync + 'static) {
        *self
            .inner
            .wake
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(Arc::new(callback));
    }

    pub(crate) fn wake(&self) {
        let callback = self
            .inner
            .wake
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(callback) = callback {
            callback();
        }
    }

    pub fn has_pending(&self) -> bool {
        !self
            .inner
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .is_empty()
    }

    pub fn pending_count(&self) -> usize {
        self.inner
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    /// Delivers one completion synchronously on the calling thread
    /// (M04.4): used when the bounded delivery queue is full or a spawn
    /// is rejected, so the UI thread never blocks behind its own queue.
    /// Sink and control are removed before invocation, mirroring
    /// `deliver_all` (RT-04/RT-08 coercion included).
    fn deliver_sync(&self, task_id: u64, completion: Completion) {
        let sink = self
            .inner
            .sinks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&task_id);
        let cancelled = self
            .inner
            .controls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .remove(&task_id)
            .is_some_and(|control| control.cancelled.load(Ordering::SeqCst));
        let completion = if cancelled && completion.kind != PayloadKind::Cancelled {
            Completion {
                task_id,
                kind: PayloadKind::Cancelled,
                value: None,
                error: None,
            }
        } else {
            completion
        };
        if let Some(sink) = sink {
            let _ = catch_unwind(AssertUnwindSafe(|| sink(completion)));
        }
    }

    /// Shuts the hub down (RT-07, called from
    /// `Runtime::terminate`): stops accepting spawns, cancels
    /// every live token and wakes the pool. Queued and running
    /// jobs observe their token and finish as Cancelled;
    /// handles already delivered keep their results.
    pub(crate) fn shutdown(&self) {
        self.inner.accepting.store(false, Ordering::SeqCst);
        {
            let controls = self
                .inner
                .controls
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for control in controls.values() {
                control.cancelled.store(true, Ordering::SeqCst);
            }
        }
        self.inner.pool.shutdown.store(true, Ordering::SeqCst);
        self.inner.pool.available.notify_all();
        self.inner.space.notify_all();
    }

    fn ensure_workers(&self) {
        let mut started = self
            .inner
            .pool
            .started
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        while *started < MAX_WORKERS {
            *started += 1;
            let pool = self.inner.pool.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("kairux-task-pool-{started}"))
                .spawn(move || pool_worker(pool));
            if spawned.is_err() {
                *started -= 1;
                break;
            }
        }
    }

    /// Read-only accounting snapshot (M09.4): counters
    /// and queue depths; never consumes queued work.
    pub fn task_counts(&self) -> TaskCounts {
        TaskCounts {
            submitted: self.inner.submitted.load(Ordering::SeqCst),
            delivered: self.inner.delivered_total.load(Ordering::SeqCst),
            running: self.inner.pool.running.load(Ordering::SeqCst),
            queued_jobs: self
                .inner
                .pool
                .jobs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .len(),
            pending_deliveries: self
                .inner
                .queue
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .len(),
        }
    }

    /// Drains the completion queue, invoking each live sink
    /// once. Called by the Runtime on the UI thread at tick,
    /// flush and dispatch boundaries. Returns how many
    /// completions were delivered to a sink.
    pub fn deliver_all(&self) -> usize {
        let completions: Vec<Completion> = {
            let mut queue = self
                .inner
                .queue
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            queue.drain(..).collect()
        };
        // Delivery freed bounded-queue space: wake blocked producers.
        self.inner.space.notify_all();
        let mut delivered = 0;
        for completion in completions {
            let task_id = completion.task_id;
            let sink = self
                .inner
                .sinks
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&task_id);
            // RT-04: the control entry lives only until its
            // first completion is processed. RT-08: a cancel
            // that landed before this drain coerces the
            // outcome to Cancelled regardless of queue order
            // (a Value enqueued before the cancel must not win).
            let cancelled = self
                .inner
                .controls
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&task_id)
                .is_some_and(|control| control.cancelled.load(Ordering::SeqCst));
            let completion = if cancelled && completion.kind != PayloadKind::Cancelled {
                Completion {
                    task_id,
                    kind: PayloadKind::Cancelled,
                    value: None,
                    error: None,
                }
            } else {
                completion
            };
            if let Some(sink) = sink {
                // RT-06: a panicking sink must not lose the
                // completions queued behind it.
                let _ = catch_unwind(AssertUnwindSafe(|| sink(completion)));
                delivered += 1;
            }
            self.inner
                .delivered_total
                .fetch_add(1, Ordering::SeqCst);
            // No sink: cancelled or superseded before the
            // worker finished — dropped as stale.
        }
        delivered
    }

    fn spawn_inner<T, F>(&self, work: F, sink: Sink) -> (u64, Arc<Control>)
    where
        T: Send + 'static,
        F: FnOnce(CancellationToken) -> Result<T, String> + Send + 'static,
    {
        let id = self.inner.next_id.fetch_add(1, Ordering::SeqCst);
        let control = Arc::new(Control {
            cancelled: Arc::new(AtomicBool::new(false)),
        });
        self.inner
            .sinks
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id, sink);
        self.inner
            .controls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id, control.clone());
        let token = CancellationToken {
            flag: control.cancelled.clone(),
        };
        let worker_control = control.clone();
        // SEC-12: jobs capture only a Weak hub — an unfinished
        // task must not keep the whole hub (and its wake pipe)
        // alive through a strong cycle.
        let weak: Weak<HubInner> = Arc::downgrade(&self.inner);
        let job: Job = Box::new(move || {
            // Cancelled while queued: never run the work.
            if worker_control.cancelled.load(Ordering::SeqCst) {
                if let Some(hub) = weak.upgrade() {
                    hub.enqueue_blocking(Completion {
                        task_id: id,
                        kind: PayloadKind::Cancelled,
                        value: None,
                        error: None,
                    });
                }
                return;
            }
            // RT-06: a panicking worker delivers an Error
            // completion instead of losing the task forever.
            let outcome = catch_unwind(AssertUnwindSafe(|| work(token)));
            let completion = if worker_control.cancelled.load(Ordering::SeqCst) {
                Completion {
                    task_id: id,
                    kind: PayloadKind::Cancelled,
                    value: None,
                    error: None,
                }
            } else {
                match outcome {
                    Ok(Ok(value)) => Completion {
                        task_id: id,
                        kind: PayloadKind::Value,
                        value: Some(Box::new(value) as Box<dyn Any + Send>),
                        error: None,
                    },
                    Ok(Err(message)) => Completion {
                        task_id: id,
                        kind: PayloadKind::Error,
                        value: None,
                        error: Some(message),
                    },
                    // Current Rust panic payloads are opaque to
                    // downcast; the completion carries the fact,
                    // the panic itself is still logged by the
                    // default hook with its message.
                    Err(_payload) => Completion {
                        task_id: id,
                        kind: PayloadKind::Error,
                        value: None,
                        error: Some("task panicked".to_string()),
                    },
                }
            };
            if let Some(hub) = weak.upgrade() {
                hub.enqueue_blocking(completion);
            }
        });
        // RT-07/M04.4 admission: cap check and push under one lock, so
        // concurrent submitters cannot overshoot the bound. Rejected
        // work never runs; its explicit Error outcome is delivered
        // synchronously on this thread (the delivery queue may be full
        // precisely when the job queue is, and the UI thread must not
        // block behind its own drain).
        let overflow = {
            let mut jobs = self
                .inner
                .pool
                .jobs
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if !self.inner.accepting.load(Ordering::SeqCst) {
                Some("task hub shut down".to_string())
            } else if jobs.len() >= MAX_QUEUED_TASKS {
                Some("too many pending tasks".to_string())
            } else {
                jobs.push_back(job);
                self.inner.submitted.fetch_add(1, Ordering::SeqCst);
                None
            }
        };
        if let Some(message) = overflow {
            self.deliver_sync(
                id,
                Completion {
                    task_id: id,
                    kind: PayloadKind::Error,
                    value: None,
                    error: Some(message),
                },
            );
            return (id, control);
        }
        self.inner.pool.available.notify_one();
        self.ensure_workers();
        (id, control)
    }

    /// Runs `work` on a background thread and stores its
    /// result in the returned handle (read during builds via
    /// `handle.state()` after the Runtime wakes and drains).
    pub fn spawn<T, F>(&self, work: F) -> TaskHandle<T>
    where
        T: Send + 'static,
        F: FnOnce(CancellationToken) -> Result<T, String> + Send + 'static,
    {
        let slot: ResultSlot<T> = Arc::new(Mutex::new(None));
        let sink_slot = slot.clone();
        let sink: Sink = Box::new(move |completion: Completion| {
            let mut slot = sink_slot
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            *slot = Some(match completion.kind {
                PayloadKind::Value => match completion
                    .value
                    .and_then(|boxed| boxed.downcast::<T>().ok())
                {
                    Some(value) => Ok(*value),
                    None => Err("task result type mismatch".to_string()),
                },
                PayloadKind::Error => Err(completion.error.unwrap_or_default()),
                PayloadKind::Cancelled => Err("cancelled".to_string()),
            });
        });
        let (id, control) = self.spawn_inner(work, sink);
        TaskHandle {
            id,
            hub: self.clone(),
            control,
            slot: Some(slot),
            _marker: std::marker::PhantomData,
        }
    }

    /// Runs `work` and applies its outcome to `signal`
    /// (Loading immediately, then Success/Error/Cancelled
    /// when the Runtime drains the completion). Starting a
    /// new operation on the same signal supersedes the old
    /// one: its late completion is dropped as stale.
    pub fn spawn_into<T, F>(&self, signal: &Signal<AsyncValue<T>>, work: F) -> TaskHandle<T>
    where
        T: Send + PartialEq + 'static,
        F: FnOnce(CancellationToken) -> Result<T, String> + Send + 'static,
    {
        let key = signal.identity();
        let generation = self.inner.next_generation(key);
        signal.set(AsyncValue::Loading);
        // SEC-12: the sink lives inside the hub's sinks map, so
        // it must capture only a Weak hub — a strong clone here
        // is an Arc cycle that leaks the hub until delivery.
        let weak: Weak<HubInner> = Arc::downgrade(&self.inner);
        let signal = signal.clone();
        let sink: Sink = Box::new(move |completion: Completion| {
            let Some(hub) = weak.upgrade() else {
                return; // hub already gone; nowhere to apply
            };
            if hub.current_generation(key) != generation {
                return; // superseded by a newer operation
            }
            hub.evict_generation(key, generation);
            match completion.kind {
                PayloadKind::Value => {
                    match completion
                        .value
                        .and_then(|boxed| boxed.downcast::<T>().ok())
                    {
                        Some(value) => {
                            signal.set(AsyncValue::Success(*value));
                        }
                        None => {
                            signal.set(AsyncValue::Error("task result type mismatch".to_string()));
                        }
                    }
                }
                PayloadKind::Error => {
                    signal.set(AsyncValue::Error(completion.error.unwrap_or_default()));
                }
                PayloadKind::Cancelled => {
                    signal.set(AsyncValue::Cancelled);
                }
            }
        });
        let (id, control) = self.spawn_inner(work, sink);
        TaskHandle {
            id,
            hub: self.clone(),
            control,
            slot: None,
            _marker: std::marker::PhantomData,
        }
    }

    fn enqueue_cancelled(&self, task_id: u64) {
        let completion = Completion {
            task_id,
            kind: PayloadKind::Cancelled,
            value: None,
            error: None,
        };
        if !self.inner.try_enqueue(completion) {
            // Delivery queue full: deliver on this thread rather than
            // blocking the (possibly UI) caller behind its own drain.
            self.deliver_sync(
                task_id,
                Completion {
                    task_id,
                    kind: PayloadKind::Cancelled,
                    value: None,
                    error: None,
                },
            );
        }
    }
}

type ResultSlot<T> = Arc<Mutex<Option<Result<T, String>>>>;

/// Handle to a spawned task.
pub struct TaskHandle<T> {
    id: u64,
    hub: TaskHub,
    control: Arc<Control>,
    slot: Option<ResultSlot<T>>,
    _marker: std::marker::PhantomData<fn() -> T>,
}

impl<T> TaskHandle<T> {
    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn is_cancelled(&self) -> bool {
        self.control.cancelled.load(Ordering::SeqCst)
    }

    /// Cooperative cancellation: sets the token flag and
    /// enqueues a Cancelled completion immediately (the
    /// worker's own later completion is then dropped).
    pub fn cancel(&self) {
        let was = self.control.cancelled.swap(true, Ordering::SeqCst);
        if !was {
            self.hub.enqueue_cancelled(self.id);
        }
    }

    /// Current state derived from the result slot (manual
    /// spawns) — `spawn_into` handles report through their
    /// signal instead; here they read as Loading until the
    /// slot-less delivery, then Cancelled if cancelled.
    pub fn state(&self) -> AsyncValue<T>
    where
        T: Clone,
    {
        if let Some(slot) = &self.slot {
            let slot = slot.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            match slot.as_ref() {
                Some(Ok(value)) => return AsyncValue::Success(value.clone()),
                Some(Err(message)) => {
                    if self.is_cancelled() {
                        return AsyncValue::Cancelled;
                    }
                    return AsyncValue::Error(message.clone());
                }
                None => {}
            }
        }
        if self.is_cancelled() {
            AsyncValue::Cancelled
        } else {
            AsyncValue::Loading
        }
    }

    /// Takes the manual-spawn result, if delivered.
    pub fn take_result(&self) -> Option<Result<T, String>>
    where
        T: Send,
    {
        self.slot
            .as_ref()
            .and_then(|slot| slot.lock().ok().and_then(|mut guard| guard.take()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn wait_pending(hub: &TaskHub, expected: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while hub.pending_count() < expected {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for {expected} completions (have {})",
                hub.pending_count()
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn controls_and_sinks_are_cleaned_after_delivery() {
        let hub = TaskHub::new();
        let handles: Vec<_> = (0..8)
            .map(|value| hub.spawn(move |_token| Ok::<_, String>(value)))
            .collect();
        wait_pending(&hub, 8);
        assert_eq!(hub.deliver_all(), 8);
        assert!(lock(&hub.inner.controls).is_empty(), "RT-04: controls leak");
        assert!(lock(&hub.inner.sinks).is_empty(), "sinks leak");
        for (index, handle) in handles.iter().enumerate() {
            assert_eq!(handle.state(), AsyncValue::Success(index));
        }
    }

    #[test]
    fn panicking_worker_delivers_error_and_next_task_still_delivers() {
        let hub = TaskHub::new();
        let bad = hub.spawn(|_token| -> Result<u32, String> { panic!("boom") });
        let good = hub.spawn(|_token| Ok::<_, String>(7));
        wait_pending(&hub, 2);
        assert_eq!(hub.deliver_all(), 2);
        match bad.state() {
            AsyncValue::Error(message) => {
                assert!(message.contains("panicked"), "panic reported: {message}");
            }
            other => panic!("expected Error, got {other:?}"),
        }
        assert_eq!(good.state(), AsyncValue::Success(7));
    }

    #[test]
    fn panicking_sink_does_not_lose_following_completions() {
        let hub = TaskHub::new();
        let sink: Sink = Box::new(|_completion| panic!("sink boom"));
        hub.spawn_inner(|_token| Ok::<_, String>(1u32), sink);
        let good = hub.spawn(|_token| Ok::<_, String>(9));
        wait_pending(&hub, 2);
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(hub.deliver_all(), 2);
        assert_eq!(good.state(), AsyncValue::Success(9));
    }

    #[test]
    fn cancel_before_drain_coerces_value_to_cancelled() {
        let hub = TaskHub::new();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let handle = hub.spawn(move |_token| {
            let _ = release_rx.recv();
            Ok::<_, String>(42u32)
        });
        let _ = release_tx.send(());
        wait_pending(&hub, 1);
        handle.cancel();
        hub.deliver_all();
        assert_eq!(handle.state(), AsyncValue::Cancelled);
        assert_eq!(
            handle.take_result(),
            Some(Err("cancelled".to_string())),
            "RT-08: cancel before drain always ends Cancelled"
        );
    }

    #[test]
    fn evicted_generation_cannot_accept_a_superseded_worker() {
        let hub = TaskHub::new();
        let signal = Signal::new(AsyncValue::<u32>::Idle);
        let (first, hold_first) = std::sync::mpsc::channel();
        let (last, hold_last) = std::sync::mpsc::channel();
        hub.spawn_into(&signal, move |_| Ok(hold_first.recv().unwrap()));
        hub.spawn_into(&signal, |_| Ok(2));
        wait_pending(&hub, 1);
        hub.deliver_all();
        hub.spawn_into(&signal, move |_| Ok(hold_last.recv().unwrap()));
        first.send(1).unwrap();
        wait_pending(&hub, 1);
        hub.deliver_all();
        assert_eq!(signal.get(), AsyncValue::Loading);
        last.send(3).unwrap();
        wait_pending(&hub, 1);
        hub.deliver_all();
        assert_eq!(signal.get(), AsyncValue::Success(3));
    }

    #[test]
    fn generations_are_evicted_after_delivery() {
        let hub = TaskHub::new();
        let signal = Signal::new(AsyncValue::<u32>::Idle);
        hub.spawn_into(&signal, |_token| Ok::<_, String>(7));
        wait_pending(&hub, 1);
        hub.deliver_all();
        assert_eq!(signal.get(), AsyncValue::Success(7));
        assert!(
            lock(&hub.inner.generations).is_empty(),
            "RT-05: generation entry must be evicted"
        );
        // A fresh operation on the same signal still works.
        hub.spawn_into(&signal, |_token| Ok::<_, String>(8));
        wait_pending(&hub, 1);
        hub.deliver_all();
        assert_eq!(signal.get(), AsyncValue::Success(8));
    }

    #[test]
    fn pool_bounds_concurrency_and_still_completes_all() {
        let hub = TaskHub::new();
        let current = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let mut handles = Vec::new();
        for _ in 0..32 {
            let current = current.clone();
            let peak = peak.clone();
            handles.push(hub.spawn(move |_token| {
                let now = current.fetch_add(1, AtomicOrdering::SeqCst) + 1;
                peak.fetch_max(now, AtomicOrdering::SeqCst);
                std::thread::sleep(Duration::from_millis(5));
                current.fetch_sub(1, AtomicOrdering::SeqCst);
                Ok::<_, String>(())
            }));
        }
        wait_pending(&hub, 32);
        assert_eq!(hub.deliver_all(), 32);
        assert!(
            peak.load(AtomicOrdering::SeqCst) <= MAX_WORKERS,
            "RT-07: concurrency {} exceeded pool bound {MAX_WORKERS}",
            peak.load(AtomicOrdering::SeqCst)
        );
        assert!(handles.iter().all(|h| h.state().is_success()));
    }

    #[test]
    fn hub_is_freed_with_task_in_flight() {
        let hub = TaskHub::new();
        let weak = Arc::downgrade(&hub.inner);
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let handle = hub.spawn(move |_token| {
            let _ = release_rx.recv();
            Ok::<_, String>(1u32)
        });
        drop(handle);
        drop(hub);
        assert!(
            weak.upgrade().is_none(),
            "SEC-12: in-flight task must not keep the hub alive"
        );
        let _ = release_tx.send(());
    }

    #[test]
    fn completion_queue_never_exceeds_bound_under_slow_drain() {
        let hub = TaskHub::new();
        let handles: Vec<_> = (0..1500)
            .map(|_| hub.spawn(|_token| Ok::<_, String>(1u32)))
            .collect();
        // Workers fill the bounded delivery queue and then apply
        // backpressure instead of growing memory without limit.
        wait_pending(&hub, MAX_PENDING_COMPLETIONS);
        assert_eq!(
            lock(&hub.inner.queue).len(),
            MAX_PENDING_COMPLETIONS,
            "M04.4: pending completions bounded independently of submissions"
        );
        assert_eq!(hub.deliver_all(), MAX_PENDING_COMPLETIONS);
        let deadline = Instant::now() + Duration::from_secs(10);
        while handles.iter().any(|handle| handle.state().is_loading()) {
            assert!(Instant::now() < deadline, "accepted tasks must all deliver");
            hub.deliver_all();
            std::thread::sleep(Duration::from_millis(1));
        }
        let succeeded = handles
            .iter()
            .filter(|handle| handle.state().is_success())
            .count();
        let rejected = handles
            .iter()
            .filter(|handle| matches!(handle.state(), AsyncValue::Error(_)))
            .count();
        assert_eq!(succeeded + rejected, 1500);
        assert!(succeeded >= MAX_PENDING_COMPLETIONS);
        assert!(lock(&hub.inner.controls).is_empty(), "controls leak");
        assert!(lock(&hub.inner.sinks).is_empty(), "sinks leak");
        assert_eq!(hub.pending_count(), 0);
    }

    #[test]
    fn overload_rejection_is_explicit_and_never_stuck_loading() {
        let hub = TaskHub::new();
        let entered = Arc::new(AtomicUsize::new(0));
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let release_rx = Arc::new(Mutex::new(release_rx));
        let mut blockers = Vec::new();
        for _ in 0..MAX_WORKERS {
            let entered = entered.clone();
            let release_rx = release_rx.clone();
            blockers.push(hub.spawn(move |_token| {
                entered.fetch_add(1, AtomicOrdering::SeqCst);
                let _ = release_rx
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .recv();
                Ok::<_, String>(0u32)
            }));
        }
        let deadline = Instant::now() + Duration::from_secs(10);
        while entered.load(AtomicOrdering::SeqCst) < MAX_WORKERS {
            assert!(Instant::now() < deadline, "blockers must occupy the pool");
            std::thread::sleep(Duration::from_millis(1));
        }
        let signals: Vec<Signal<AsyncValue<u32>>> = (0..1100)
            .map(|_| Signal::new(AsyncValue::Idle))
            .collect();
        for signal in &signals {
            hub.spawn_into(signal, |_token| Ok::<_, String>(1u32));
        }
        // Pool queue full: excess submissions already carry an explicit
        // Error outcome; accepted ones are Loading behind the blockers.
        let rejected_now = signals
            .iter()
            .filter(|signal| matches!(signal.get(), AsyncValue::Error(_)))
            .count();
        assert!(rejected_now > 0, "overload must reject explicitly");
        for _ in 0..MAX_WORKERS {
            let _ = release_tx.send(());
        }
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            hub.deliver_all();
            if signals.iter().all(|signal| !signal.get().is_loading()) {
                break;
            }
            assert!(Instant::now() < deadline, "no signal may stay Loading");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(
            signals
                .iter()
                .all(|signal| matches!(signal.get(), AsyncValue::Success(1) | AsyncValue::Error(_)))
        );
        assert!(lock(&hub.inner.generations).is_empty(), "generations leak");
        assert!(lock(&hub.inner.controls).is_empty(), "controls leak");
        assert!(lock(&hub.inner.sinks).is_empty(), "sinks leak");
        drop(blockers);
    }

    #[test]
    fn shutdown_releases_blocked_producers_promptly() {
        let hub = TaskHub::new();
        let handles: Vec<_> = (0..1500)
            .map(|_| hub.spawn(|_token| Ok::<_, String>(1u32)))
            .collect();
        wait_pending(&hub, MAX_PENDING_COMPLETIONS);
        let started = Instant::now();
        hub.shutdown();
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "shutdown must not wait for blocked producers"
        );
        assert_eq!(hub.deliver_all(), MAX_PENDING_COMPLETIONS);
        assert!(hub.pending_count() <= MAX_PENDING_COMPLETIONS);
        drop(handles);
        drop(hub);
    }

    #[test]
    fn representative_submission_workloads_all_reach_terminal_states() {
        // M04.4 §4 workloads: submissions are not drained while the
        // loop runs, so admission and delivery bounds both engage.
        for submitted in [100usize, 1_000, 10_000] {
            let hub = TaskHub::new();
            let handles: Vec<_> = (0..submitted)
                .map(|_| hub.spawn(|_token| Ok::<_, String>(1u32)))
                .collect();
            assert!(
                hub.pending_count() <= MAX_PENDING_COMPLETIONS,
                "delivery queue exceeded its bound at {submitted} submissions"
            );
            let deadline = Instant::now() + Duration::from_secs(30);
            loop {
                hub.deliver_all();
                if handles.iter().all(|handle| !handle.state().is_loading()) {
                    break;
                }
                assert!(
                    Instant::now() < deadline,
                    "workload {submitted} must reach terminal states"
                );
                std::thread::sleep(Duration::from_millis(1));
            }
            let succeeded = handles
                .iter()
                .filter(|handle| handle.state().is_success())
                .count();
            let rejected = handles
                .iter()
                .filter(|handle| match handle.state() {
                    AsyncValue::Error(message) => message.contains("too many pending"),
                    _ => false,
                })
                .count();
            assert_eq!(
                succeeded + rejected,
                submitted,
                "every submission is accounted for at {submitted}"
            );
            assert_eq!(hub.pending_count(), 0);
            assert!(lock(&hub.inner.controls).is_empty());
            assert!(lock(&hub.inner.sinks).is_empty());
            if submitted == 100 {
                assert_eq!(succeeded, 100, "small workloads are fully accepted");
            }
        }
    }

    #[test]
    fn shutdown_cancels_running_and_rejects_new_spawns() {
        let hub = TaskHub::new();
        let (release_tx, release_rx) = mpsc::channel::<()>();
        let running = hub.spawn(move |_token| {
            let _ = release_rx.recv();
            Ok::<_, String>(3u32)
        });
        hub.shutdown();
        let _ = release_tx.send(());
        wait_pending(&hub, 1);
        hub.deliver_all();
        assert_eq!(running.state(), AsyncValue::Cancelled);
        let late = hub.spawn(|_token| Ok::<_, String>(4u32));
        // M04.4: rejections deliver synchronously; nothing is queued.
        assert_eq!(hub.pending_count(), 0, "rejection must not enqueue");
        match late.state() {
            AsyncValue::Error(message) => {
                assert!(message.contains("shut down"), "{message}");
            }
            other => panic!("expected shutdown Error, got {other:?}"),
        }
    }
}
