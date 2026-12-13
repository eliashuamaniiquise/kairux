//! Focus Manager: identidad y navegación de destinos enfocables.
//!
//! El gestor pertenece al `Runtime` (no al Engine ni al host):
//! - Foco **lógico** de un componente (`WidgetKey`), independiente
//!   del foco de ventana del sistema operativo, del estado
//!   presionado y de la captura de puntero.
//! - Registro de destinos de la **última construcción aplicada**:
//!   `BuildContext::register_focus` los recoge en orden declarativo
//!   y `finish` los sustituye atómicamente (una construcción
//!   fallida conserva el registro anterior).
//! - Tras cada construcción aplicada se valida el foco: si el
//!   destino enfocado ya no existe (eliminado, desmontado, fuera
//!   de la ventana construida de una lista virtual) o está
//!   deshabilitado, el foco se libera y el `Runtime` reconstruye
//!   una vez más para que la apariencia sea correcta en el mismo
//!   frame — nunca se transfiere a otro registro que reutilice
//!   posición o `ButtonId`.
//! - La suspensión conserva el destino lógico (los hosts no
//!   despachan entrada estando suspendidos); la terminación lo
//!   libera y rechaza nuevas solicitudes.

use crate::ButtonId;
use crate::widgets::WidgetKey;

/// Destino enfocable registrado durante una construcción.
#[derive(Debug, Clone)]
pub struct FocusDestination {
    pub key: WidgetKey,
    pub enabled: bool,
    /// Botón asociado: pulsarlo solicita el foco (además de su
    /// binding propio, si lo tiene).
    pub button_id: Option<ButtonId>,
    /// Overlay focus scope depth at registration (Phase 07D;
    /// 0 = base content). Cycling is trapped at the deepest
    /// scope present.
    pub overlay_depth: usize,
}

/// Orden de solicitud ejecutable por la aplicación tras un click.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusCommand {
    Request(WidgetKey),
    Next,
    Previous,
    Clear,
}

/// Última transición de foco aplicada (diagnóstico).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusTransition {
    pub from: Option<WidgetKey>,
    pub to: Option<WidgetKey>,
}

/// Error de una solicitud de foco.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FocusError {
    /// La clave no está registrada en la última construcción.
    NotFound(WidgetKey),
    /// El destino existe pero está deshabilitado.
    Disabled(WidgetKey),
    /// El runtime terminó.
    Terminated,
}

impl std::fmt::Display for FocusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound(key) => {
                write!(
                    f,
                    "destino de foco inexistente: {}:{}",
                    key.scope(),
                    key.name()
                )
            }
            Self::Disabled(key) => {
                write!(
                    f,
                    "destino de foco deshabilitado: {}:{}",
                    key.scope(),
                    key.name()
                )
            }
            Self::Terminated => write!(f, "runtime terminado: sin foco"),
        }
    }
}

impl std::error::Error for FocusError {}

/// Gestor de foco del runtime.
#[derive(Clone, Debug, Default)]
pub struct FocusManager {
    focused: Option<WidgetKey>,
    destinations: Vec<FocusDestination>,
    last_transition: Option<FocusTransition>,
    /// Base destination to restore when an overlay scope
    /// closes (Phase 07D).
    return_focus: Option<WidgetKey>,
    window_focused: bool,
    /// Nodo de ventana: por defecto con foco (el host lo ajusta).
    initialized: bool,
}

impl FocusManager {
    pub(super) fn new() -> Self {
        Self {
            focused: None,
            destinations: Vec::new(),
            last_transition: None,
            return_focus: None,
            window_focused: true,
            initialized: true,
        }
    }

    pub fn focused(&self) -> Option<&WidgetKey> {
        self.focused.as_ref()
    }

    pub fn is_focused(&self, key: &WidgetKey) -> bool {
        self.focused.as_ref() == Some(key)
    }

    pub fn destinations(&self) -> &[FocusDestination] {
        &self.destinations
    }

    pub fn destination_count(&self) -> usize {
        self.destinations.len()
    }

    pub fn last_transition(&self) -> Option<&FocusTransition> {
        self.last_transition.as_ref()
    }

    /// Foco de ventana del sistema operativo (informado por el
    /// host). No altera el foco lógico.
    pub fn window_focused(&self) -> bool {
        if self.initialized {
            self.window_focused
        } else {
            true
        }
    }

    pub(super) fn set_window_focused(&mut self, focused: bool) {
        self.window_focused = focused;
        self.initialized = true;
    }

    fn set_focused(&mut self, to: Option<WidgetKey>) -> bool {
        if self.focused == to {
            return false;
        }
        let from = self.focused.take();
        self.last_transition = Some(FocusTransition {
            from,
            to: to.clone(),
        });
        self.focused = to;
        true
    }

    /// Sustituye el registro por el de la última construcción
    /// aplicada y valida el foco actual contra él. Devuelve
    /// `true` si el foco se liberó por validación.
    /// Deepest overlay scope present in the registry
    /// (Phase 07G keyboard/semantics scoping).
    pub(crate) fn max_overlay_depth(&self) -> usize {
        Self::max_depth_of(&self.destinations)
    }

    fn max_depth_of(destinations: &[FocusDestination]) -> usize {
        destinations
            .iter()
            .map(|d| d.overlay_depth)
            .max()
            .unwrap_or(0)
    }

    /// Enabled destinations focus cycling may visit: when an
    /// overlay scope is present, only the deepest scope
    /// (the modal trap, Phase 07D).
    fn cycle_keys(&self) -> Vec<&WidgetKey> {
        let deepest = Self::max_depth_of(&self.destinations);
        self.destinations
            .iter()
            .filter(|d| d.enabled && d.overlay_depth == deepest)
            .map(|d| &d.key)
            .collect()
    }

    pub(super) fn apply_registry(&mut self, destinations: Vec<FocusDestination>) -> bool {
        let previous_max = Self::max_depth_of(&self.destinations);
        let new_max = Self::max_depth_of(&destinations);
        // Entering an overlay scope: remember the base
        // destination to restore when it closes.
        if previous_max == 0
            && new_max > 0
            && let Some(focused) = &self.focused
            && self
                .destinations
                .iter()
                .any(|d| &d.key == focused && d.overlay_depth == 0)
        {
            self.return_focus = Some(focused.clone());
        }
        self.destinations = destinations;
        // Leaving every overlay scope: restore the saved
        // base destination when it is registered again.
        if new_max == 0
            && let Some(saved) = self.return_focus.take()
            && self
                .destinations
                .iter()
                .any(|d| d.key == saved && d.enabled)
        {
            return self.set_focused(Some(saved));
        }
        match &self.focused {
            None => false,
            Some(key) => {
                let valid = self.destinations.iter().any(|d| &d.key == key && d.enabled);
                if valid {
                    false
                } else {
                    self.set_focused(None);
                    true
                }
            }
        }
    }

    pub(super) fn request(&mut self, key: &WidgetKey) -> Result<bool, FocusError> {
        match self.destinations.iter().find(|d| &d.key == key) {
            None => Err(FocusError::NotFound(key.clone())),
            Some(destination) if !destination.enabled => Err(FocusError::Disabled(key.clone())),
            Some(destination)
                if destination.overlay_depth < Self::max_depth_of(&self.destinations) =>
            {
                // Outside the active modal trap: refuse
                // without changing focus (Phase 07D).
                Ok(false)
            }
            Some(_) => Ok(self.set_focused(Some(key.clone()))),
        }
    }

    pub(super) fn clear(&mut self) -> bool {
        self.set_focused(None)
    }

    /// Siguiente destino habilitado en orden de registro, sin
    /// circular: en el último (o sin destinos) devuelve `false`.
    pub(super) fn focus_next(&mut self) -> bool {
        let enabled: Vec<&WidgetKey> = self.cycle_keys();
        if enabled.is_empty() {
            return false;
        }
        let target = match &self.focused {
            None => enabled[0].clone(),
            Some(current) => {
                let Some(index) = enabled.iter().position(|k| *k == current) else {
                    return self.set_focused(Some(enabled[0].clone()));
                };
                if index + 1 >= enabled.len() {
                    return false;
                }
                enabled[index + 1].clone()
            }
        };
        self.set_focused(Some(target))
    }

    /// Anterior destino habilitado, sin circular.
    pub(super) fn focus_previous(&mut self) -> bool {
        let enabled: Vec<&WidgetKey> = self.cycle_keys();
        if enabled.is_empty() {
            return false;
        }
        let target = match &self.focused {
            None => enabled[enabled.len() - 1].clone(),
            Some(current) => {
                let Some(index) = enabled.iter().position(|k| *k == current) else {
                    return self.set_focused(Some(enabled[enabled.len() - 1].clone()));
                };
                if index == 0 {
                    return false;
                }
                enabled[index - 1].clone()
            }
        };
        self.set_focused(Some(target))
    }

    /// Destino asociado a un botón (para solicitud por puntero).
    pub(super) fn destination_for_button(&self, id: ButtonId) -> Option<&FocusDestination> {
        self.destinations
            .iter()
            .find(|d| d.button_id == Some(id) && d.enabled)
    }

    pub(super) fn clear_focus(&mut self) {
        let _ = self.set_focused(None);
    }
}
