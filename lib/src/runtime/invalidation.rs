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
