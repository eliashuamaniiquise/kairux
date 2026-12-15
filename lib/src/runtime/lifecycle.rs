//! Lifecycle state of a `Runtime`.
//!
//! There is no `Created` state: `Runtime::new` builds the
//! application, builds the root and renders it before
//! returning the runtime, so the first observable state
//! is always `Active`. A state that no code can
//! observe and in which nothing can behave
//! differently would be fiction.
//!
//! The availability of a native surface (Android
//! window, graphics context) is a distinct, future
//! concept: it is not modelled here. Losing it will not destroy the
//! application or the `FontManager` when that host exists; its
//! contract will then be defined with a real consumer.

/// Execution state of the application inside the runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LifecycleState {
    /// Running: processes events, invalidates and renders.
    Active,
    /// Suspended: retains the application, root, `Frame`,
    /// `FontManager`, cache and pending invalidations, but
    /// processes no input and does not render.
    Suspended,
    /// Final: cannot be reactivated. Resources remain
    /// owned by the `Runtime` until its `Drop`; terminating
    /// is not destroying.
    Terminated,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_are_distinct_copy_values() {
        let states = [
            LifecycleState::Active,
            LifecycleState::Suspended,
            LifecycleState::Terminated,
        ];
        for (i, a) in states.iter().enumerate() {
            for (j, b) in states.iter().enumerate() {
                assert_eq!(i == j, a == b);
            }
        }
    }
}
