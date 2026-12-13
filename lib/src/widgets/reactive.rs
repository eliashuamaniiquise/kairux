//! Reactive values (Phase 07E): typed signals, derived
//! values and subscriptions on top of the existing widget
//! state store — not a second state system.
//!
//! A [`Signal`] is a cloneable handle to one observable
//! value. Signals are normally claimed per widget key with
//! `BuildContext::signal`, which installs the Runtime
//! invalidation notifier: an effective `set` merges a
//! rebuild into the Runtime's pending invalidation (the
//! existing consolidation mechanism — multiple sets before
//! a flush still cause a single root rebuild; there is no
//! granular per-widget rebuild while the Runtime rebuilds
//! the root, it just reuses the incremental layout cache).
//!
//! Widgets read signals during builds through
//! `BuildContext::observe`, which subscribes the build to
//! the signal for exactly one build cycle: subscriptions
//! from the previous applied build are dropped when the
//! next build applies, so disappearing widgets release
//! their subscriptions automatically. Long-lived
//! subscriptions can also be held explicitly via
//! [`Signal::subscribe`]; the returned [`Subscription`]
//! unsubscribes on drop, including when widget state
//! holding it is garbage-collected.
//!
//! [`Computed`] is a memoized derived value over signals
//! (pull-based): it recomputes only when a dependency
//! version changed since the last read. Dependency graphs
//! are built bottom-up (deps are fixed at construction),
//! so cycles cannot be constructed.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Erased version source for [`Computed`] dependencies.
pub trait SignalSource: Send + Sync {
    /// Monotonic version stamp, bumped on effective change.
    fn version(&self) -> u64;
    /// Subscribes `callback` to future changes; the returned
    /// guard unsubscribes on drop (as `Box<dyn Any>` so mixed
    /// signal types can share one guard list).
    fn subscribe_erased(
        &self,
        callback: Arc<dyn Fn() + Send + Sync>,
    ) -> Box<dyn std::any::Any + Send>;
}

type Listener = Arc<dyn Fn() + Send + Sync>;

struct Inner<T> {
    state: Mutex<(T, u64)>,
    // Listeners are value-less pings (called after the
    // value lock is released, so they may re-read the
    // signal); subscribers that need the value call
    // `get`/`with` themselves.
    listeners: Mutex<Vec<(u64, Listener)>>,
    next_listener: AtomicU64,
    notifier: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

/// A cloneable handle to an observable value.
pub struct Signal<T> {
    inner: Arc<Inner<T>>,
}

impl<T> Clone for Signal<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> Signal<T> {
    pub fn new(value: T) -> Self {
        Self {
            inner: Arc::new(Inner {
                state: Mutex::new((value, 0)),
                listeners: Mutex::new(Vec::new()),
                next_listener: AtomicU64::new(1),
                notifier: Mutex::new(None),
            }),
        }
    }

    /// Stable identity of the underlying cell (for erased
    /// dependency bookkeeping; not the version).
    pub(crate) fn identity(&self) -> usize {
        Arc::as_ptr(&self.inner) as usize
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, (T, u64)> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Clones the current value.
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.lock_state().0.clone()
    }

    /// Reads the current value without cloning it.
    pub fn with<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        read(&self.lock_state().0)
    }

    pub fn version(&self) -> u64 {
        self.lock_state().1
    }

    /// Number of live subscriptions (diagnostics/tests).
    pub fn subscriber_count(&self) -> usize {
        self.inner
            .listeners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    /// Installs (or replaces) the change notifier: called
    /// after listeners on every effective change. The
    /// Runtime installs its invalidation merge here when a
    /// signal is claimed through `BuildContext::signal`.
    pub(crate) fn install_notifier(&self, notifier: Arc<dyn Fn() + Send + Sync>) {
        *self
            .inner
            .notifier
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(notifier);
    }

    fn notify(&self) {
        let listeners = self
            .inner
            .listeners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .map(|(_, callback)| callback.clone())
            .collect::<Vec<_>>();
        for callback in &listeners {
            callback();
        }
        let notifier = self
            .inner
            .notifier
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        if let Some(notifier) = notifier {
            notifier();
        }
    }

    /// Subscribes to future changes (value-less ping; read
    /// the new value with `get`/`with`). The callback runs
    /// synchronously on the thread calling `set`/`update`;
    /// keep it cheap (invalidation merges are ideal).
    pub fn subscribe(&self, callback: impl Fn() + Send + Sync + 'static) -> Subscription<T> {
        let id = self.inner.next_listener.fetch_add(1, Ordering::SeqCst);
        self.inner
            .listeners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((id, Arc::new(callback)));
        Subscription {
            inner: self.inner.clone(),
            id,
            _marker: std::marker::PhantomData,
        }
    }

    /// Replaces the value; returns whether it effectively
    /// changed (and therefore notified). Equal values are a
    /// no-op: no version bump, no notifications.
    pub fn set(&self, value: T) -> bool
    where
        T: PartialEq,
    {
        let changed = {
            let mut state = self.lock_state();
            if state.0 == value {
                return false;
            }
            state.0 = value;
            state.1 = state.1.wrapping_add(1);
            true
        };
        if changed {
            self.notify();
        }
        changed
    }

    /// Mutates the value in place and always notifies
    /// (the closure may leave the value unchanged; prefer
    /// `set` when equality is known).
    pub fn update(&self, mutate: impl FnOnce(&mut T)) {
        {
            let mut state = self.lock_state();
            mutate(&mut state.0);
            state.1 = state.1.wrapping_add(1);
        }
        self.notify();
    }
}

impl<T: Send + Sync + 'static> SignalSource for Signal<T> {
    fn version(&self) -> u64 {
        self.version()
    }

    fn subscribe_erased(
        &self,
        callback: Arc<dyn Fn() + Send + Sync>,
    ) -> Box<dyn std::any::Any + Send> {
        Box::new(self.subscribe(move || callback()))
    }
}

/// RAII subscription guard: dropping it unsubscribes.
pub struct Subscription<T> {
    inner: Arc<Inner<T>>,
    id: u64,
    _marker: std::marker::PhantomData<fn() -> T>,
}

impl<T> Drop for Subscription<T> {
    fn drop(&mut self) {
        if let Ok(mut listeners) = self.inner.listeners.lock() {
            listeners.retain(|(id, _)| *id != self.id);
        } else if let Err(poisoned) = self.inner.listeners.lock() {
            poisoned.into_inner().retain(|(id, _)| *id != self.id);
        }
    }
}

/// Memoized derived value over signal dependencies.
pub struct Computed<T> {
    inner: Arc<ComputedInner<T>>,
}

struct ComputedInner<T> {
    deps: Vec<Arc<dyn SignalSource>>,
    compute: Arc<dyn Fn() -> T + Send + Sync>,
    cache: Mutex<Option<(u64, T)>>,
}

impl<T> Clone for Computed<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> Computed<T> {
    pub fn new(
        deps: Vec<Arc<dyn SignalSource>>,
        compute: impl Fn() -> T + Send + Sync + 'static,
    ) -> Self {
        Self {
            inner: Arc::new(ComputedInner {
                deps,
                compute: Arc::new(compute),
                cache: Mutex::new(None),
            }),
        }
    }

    /// Derived from a single signal.
    pub fn from_signal<S>(
        signal: &Signal<S>,
        compute: impl Fn(&S) -> T + Send + Sync + 'static,
    ) -> Self
    where
        S: Clone + Send + Sync + 'static,
    {
        let source: Arc<dyn SignalSource> = Arc::new(signal.clone());
        let signal = signal.clone();
        Self::new(vec![source], move || compute(&signal.get()))
    }

    fn combined_version(&self) -> u64 {
        let mut stamp: u64 = 0;
        for dep in &self.inner.deps {
            stamp = stamp
                .wrapping_add(dep.version())
                .wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        stamp
    }

    /// Current derived value, recomputed only when a
    /// dependency version changed since the last read.
    pub fn get(&self) -> T
    where
        T: Clone,
    {
        self.with(|value| value.clone())
    }

    pub fn with<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        let stamp = self.combined_version();
        {
            let cache = self
                .inner
                .cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            if let Some((cached_stamp, value)) = cache.as_ref()
                && *cached_stamp == stamp
            {
                return read(value);
            }
        }
        let value = (self.inner.compute)();
        let mut cache = self
            .inner
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        // Another thread may have recomputed meanwhile;
        // either value is consistent with some dep state.
        *cache = Some((stamp, value));
        read(&cache.as_ref().expect("just stored").1)
    }
}

impl<T: Send + Sync> SignalSource for Computed<T> {
    fn version(&self) -> u64 {
        self.combined_version()
    }

    fn subscribe_erased(
        &self,
        callback: Arc<dyn Fn() + Send + Sync>,
    ) -> Box<dyn std::any::Any + Send> {
        // Held purely for its Drop side effect (unsubscribe).
        #[allow(dead_code)]
        struct Guards(Vec<Box<dyn std::any::Any + Send>>);
        let guards = self
            .inner
            .deps
            .iter()
            .map(|dep| dep.subscribe_erased(callback.clone()))
            .collect();
        Box::new(Guards(guards))
    }
}
