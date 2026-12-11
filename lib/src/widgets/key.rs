//! Identidad explícita y estable de componentes (Fase 8.2).
//!
//! Una clave es un par `(scope, name)` elegido por el autor de
//! la aplicación: el ámbito documenta quién garantiza la
//! unicidad (p. ej. el nombre del componente o de la pantalla).
//! **No** se deriva ninguna jerarquía automática de rutas: el
//! sistema de construcción actual no tiene un árbol de
//! elementos persistente del que derivarla, y fingirla
//! introduciría orden-dependencia (el índice de inserción) en
//! la identidad.
//!
//! Semántica:
//! - Misma clave (scope y name iguales) = mismo componente:
//!   su estado local se conserva entre reconstrucciones aunque
//!   cambien sus propiedades o su posición entre hermanos.
//! - Mismo `name` con distinto `scope` = componentes distintos
//!   e independientes (clave local reutilizada bajo padres
//!   diferentes se distingue escribiendo el ámbito).
//! - Dos componentes con la misma clave en una misma
//!   construcción = error (`StateError::DuplicateKey`).
//! - El hash de la clave solo selecciona el cubo del mapa: la
//!   identidad se resuelve siempre por igualdad real (`Eq`),
//!   nunca por hash ni por posición de memoria.
//! - Una clave que desaparece de la construcción libera su
//!   estado al terminar esa construcción con éxito; si el
//!   componente reaparece después, su estado se reinicializa.

/// Identidad estable de un componente con estado local.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WidgetKey {
    scope: String,
    name: String,
}

impl WidgetKey {
    /// Clave con ámbito explícito: `(scope, name)`.
    pub fn new(scope: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            scope: scope.into(),
            name: name.into(),
        }
    }

    /// Clave sin ámbito (ámbito vacío); úsela solo cuando el
    /// nombre ya es único en toda la aplicación.
    pub fn root(name: impl Into<String>) -> Self {
        Self::new("", name)
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}
