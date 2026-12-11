//! Estado de ciclo de vida de un `Runtime`.
//!
//! No existe estado `Created`: `Runtime::new` construye la
//! aplicación, construye la raíz y la renderiza antes de
//! devolver el runtime, así que el primer estado observable
//! es siempre `Active`. Un estado que ningún código puede
//! observar ni en el que nada puede comportarse de forma
//! distinta sería ficción.
//!
//! La disponibilidad de una superficie nativa (ventana
//! Android, contexto gráfico) es un concepto distinto y
//! futuro: aquí no se modela. Perderla no destruirá la
//! aplicación ni el `FontManager` cuando exista ese host; su
//! contrato se definirá entonces con un consumidor real.

/// Estado de ejecución de la aplicación dentro del runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LifecycleState {
    /// Ejecutando: procesa eventos, invalida y renderiza.
    Active,
    /// Suspendida: conserva aplicación, raíz, `Frame`,
    /// `FontManager`, caché e invalidaciones pendientes, pero
    /// no procesa entrada ni renderiza.
    Suspended,
    /// Final: no se puede reactivar. Los recursos permanecen
    /// en propiedad del `Runtime` hasta su `Drop`; terminar
    /// no es destruir.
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
