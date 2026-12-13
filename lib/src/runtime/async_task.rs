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
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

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

struct HubInner {
    queue: Mutex<VecDeque<Completion>>,
    sinks: Mutex<HashMap<u64, Sink>>,
    controls: Mutex<HashMap<u64, Arc<Control>>>,
    generations: Mutex<HashMap<usize, u64>>,
    wake: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    next_id: AtomicU64,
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

impl TaskHub {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(HubInner {
                queue: Mutex::new(VecDeque::new()),
                sinks: Mutex::new(HashMap::new()),
                controls: Mutex::new(HashMap::new()),
                generations: Mutex::new(HashMap::new()),
                wake: Mutex::new(None),
                next_id: AtomicU64::new(1),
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

    fn enqueue(&self, completion: Completion) {
        self.inner
            .queue
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push_back(completion);
        self.wake();
    }

    fn next_generation(&self, key: usize) -> u64 {
        let mut generations = self
            .inner
            .generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let next = generations.get(&key).copied().unwrap_or(0) + 1;
        generations.insert(key, next);
        next
    }

    fn current_generation(&self, key: usize) -> u64 {
        self.inner
            .generations
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&key)
            .copied()
            .unwrap_or(0)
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
        let mut delivered = 0;
        for completion in completions {
            let sink = self
                .inner
                .sinks
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .remove(&completion.task_id);
            if let Some(sink) = sink {
                sink(completion);
                delivered += 1;
            }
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
        let hub = self.clone();
        let token = CancellationToken {
            flag: control.cancelled.clone(),
        };
        let worker_control = control.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("kairux-task-{id}"))
            .spawn(move || {
                let outcome = work(token);
                let completion = if worker_control.cancelled.load(Ordering::SeqCst) {
                    Completion {
                        task_id: id,
                        kind: PayloadKind::Cancelled,
                        value: None,
                        error: None,
                    }
                } else {
                    match outcome {
                        Ok(value) => Completion {
                            task_id: id,
                            kind: PayloadKind::Value,
                            value: Some(Box::new(value) as Box<dyn Any + Send>),
                            error: None,
                        },
                        Err(message) => Completion {
                            task_id: id,
                            kind: PayloadKind::Error,
                            value: None,
                            error: Some(message),
                        },
                    }
                };
                hub.enqueue(completion);
            });
        if let Err(error) = spawned {
            self.enqueue(Completion {
                task_id: id,
                kind: PayloadKind::Error,
                value: None,
                error: Some(format!("could not spawn task thread: {error}")),
            });
        }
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
        let generation = self.next_generation(key);
        signal.set(AsyncValue::Loading);
        let hub = self.clone();
        let signal = signal.clone();
        let sink: Sink = Box::new(move |completion: Completion| {
            if hub.current_generation(key) != generation {
                return; // superseded by a newer operation
            }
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
        self.enqueue(Completion {
            task_id,
            kind: PayloadKind::Cancelled,
            value: None,
            error: None,
        });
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
