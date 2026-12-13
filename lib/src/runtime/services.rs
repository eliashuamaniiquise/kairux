//! Typed shared services (Phase 07E).
//!
//! A [`ServiceRegistry`] maps service types to shared
//! instances (`Arc<T>`). Applications register app-scoped
//! services through `Application::services` (called once by
//! the Runtime before the first build) or hosts via
//! `Runtime::provide_service`. Builds resolve services
//! with `BuildContext::service`; `BuildContext::with_service`
//! shadows one for a subtree. This is deliberately not a
//! dependency-injection container: no construction, no
//! factories, just shared instances with clear lifetimes —
//! the registry lives in the Runtime and drops with it.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Default)]
pub struct ServiceRegistry {
    inner: Arc<Mutex<HashMap<TypeId, Arc<dyn Any + Send + Sync>>>>,
}

impl ServiceRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers (or replaces) the shared instance for `T`.
    pub fn provide<T: Send + Sync + 'static>(&self, service: Arc<T>) {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(TypeId::of::<T>(), service as Arc<dyn Any + Send + Sync>);
    }

    /// Resolves the shared instance for `T`, if registered.
    pub fn get<T: Send + Sync + 'static>(&self) -> Option<Arc<T>> {
        let erased = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(&TypeId::of::<T>())?
            .clone();
        erased.downcast::<T>().ok()
    }

    pub fn contains<T: Send + Sync + 'static>(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .contains_key(&TypeId::of::<T>())
    }
}
