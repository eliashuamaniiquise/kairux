//! Consumidor real de estado local: contador independiente
//! por instancia (Fase 8.2).
//!
//! Cada `CounterWidget` posee su identidad ([`WidgetKey`]) y el
//! `ButtonId` de su botón. Su contador vive en el almacén del
//! `Runtime` —no en la aplicación— y solo cambia por clicks de
//! su propio botón, registrados explícitamente con
//! `BuildContext::bind_button` durante la construcción.
//! Cambiar propiedades (`label`) no reinicializa el estado;
//! reordenar instancias conserva cada contador con su clave.

use super::state::{BuildContext, StatefulWidget};
use super::{Button, Column, Text, WidgetKey};
use crate::{ButtonId, View};

/// Estado local de un `CounterWidget`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CounterState {
    count: u32,
}

impl CounterState {
    pub fn new() -> Self {
        Self { count: 0 }
    }

    pub fn count(&self) -> u32 {
        self.count
    }
}

/// Contador con estado local: texto con la cuenta y un botón
/// «Incrementar» propio. Requiere el contexto de construcción
/// de `Runtime` (`Application::build_with_context`); construirlo
/// con un contexto efímero arbitrario lo muestra siempre a cero.
pub struct CounterWidget {
    key: WidgetKey,
    button_id: ButtonId,
    label: String,
}

impl CounterWidget {
    pub fn new(key: WidgetKey, button_id: ButtonId) -> Self {
        Self {
            key,
            button_id,
            label: "Clics".to_string(),
        }
    }

    /// Prefijo del texto de cuenta (propiedad, no estado:
    /// cambiarlo entre reconstrucciones no reinicializa nada).
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let count = ctx.state::<CounterState>(&key, CounterState::new).count();
        ctx.bind_button(self.button_id, key, |state: &mut CounterState| {
            state.count = state.count.saturating_add(1);
            true
        });
        Column::new()
            .child(Text::new(format!("{}: {count}", self.label)))
            .child(Button::new("Incrementar").id(self.button_id))
            .build()
    }
}

impl StatefulWidget for CounterWidget {
    type State = CounterState;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> CounterState {
        CounterState::new()
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        CounterWidget::build(self, ctx)
    }
}
