//! Invalidación pendiente de un `Runtime`.
//!
//! Es un único valor, no una cola: combinaciones sucesivas se
//! fusionan conservando la de mayor alcance, para que un
//! `flush` ejecute como mucho una reconstrucción y un render.

/// Actualización pendiente de aplicar con `Runtime::flush`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Invalidation {
    /// No hay nada pendiente.
    #[default]
    None,
    /// Repintar el árbol vigente sin reconstruirlo.
    Paint,
    /// Reconstruir la vista desde la aplicación y repintarla.
    Rebuild,
}

impl Invalidation {
    const fn rank(self) -> u8 {
        match self {
            Self::None => 0,
            Self::Paint => 1,
            Self::Rebuild => 2,
        }
    }

    /// Combina dos invalidaciones conservando la de mayor
    /// alcance: `Rebuild > Paint > None`.
    pub const fn merge(self, other: Self) -> Self {
        if self.rank() >= other.rank() {
            self
        } else {
            other
        }
    }
}

/// Pending invalidation plus a merge counter (epoch).
///
/// Phase M00.1 (RT-01): the rank alone cannot distinguish
/// "requested before this build (already satisfied)" from
/// "requested during/after this build (not yet satisfied)".
/// Every merge bumps the epoch; builders snapshot the
/// epoch before rebuilding/rendering and only clear or
/// downgrade when it is unchanged, so invalidations raised
/// mid-build (e.g. a signal set later in the same build, or
/// from a worker thread during render) survive to the next
/// flush instead of being erased.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PendingSlot {
    rank: Invalidation,
    epoch: u64,
}

impl PendingSlot {
    pub fn rank(&self) -> Invalidation {
        self.rank
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn merge(&mut self, invalidation: Invalidation) {
        self.rank = self.rank.merge(invalidation);
        self.epoch = self.epoch.wrapping_add(1);
    }

    /// Clears only when no merge happened since `epoch`.
    pub fn clear_if_epoch(&mut self, epoch: u64) {
        if self.epoch == epoch {
            self.rank = Invalidation::None;
        }
    }

    /// The 07G downgrade, epoch-guarded: a `Rebuild` merged
    /// after `epoch` was not satisfied by the rebuild that
    /// just ran and must stay `Rebuild`.
    pub fn downgrade_if_epoch(&mut self, epoch: u64) {
        if self.epoch == epoch && self.rank == Invalidation::Rebuild {
            self.rank = Invalidation::Paint;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Invalidation::{None, Paint, Rebuild};
    use super::*;

    #[test]
    fn merge_keeps_the_widest_invalidation() {
        for (a, b, expected) in [
            (None, None, None),
            (None, Paint, Paint),
            (Paint, None, Paint),
            (None, Rebuild, Rebuild),
            (Rebuild, None, Rebuild),
            (Paint, Paint, Paint),
            (Paint, Rebuild, Rebuild),
            (Rebuild, Paint, Rebuild),
            (Rebuild, Rebuild, Rebuild),
        ] {
            assert_eq!(a.merge(b), expected, "{a:?} merge {b:?}");
            assert_eq!(b.merge(a), expected, "{b:?} merge {a:?}");
        }
    }

    #[test]
    fn merge_is_associative() {
        let values = [None, Paint, Rebuild];
        for &a in &values {
            for &b in &values {
                for &c in &values {
                    assert_eq!(a.merge(b).merge(c), a.merge(b.merge(c)));
                }
            }
        }
        assert_eq!(Invalidation::default(), None);
    }
}
