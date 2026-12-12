//! Lista de comandos de un frame: el orden de pintado, retenido
//! solo durante la composición (no es un scene graph: se genera,
//! se ejecuta y se descarta en cada render).
//!
//! La reutilización de buffers se evalúa sin unsafe: los
//! comandos piden prestados textos del árbol `View`
//! (`DrawCommand<'a>`), así que la lista no puede sobrevivir al
//! frame que la generó; crearla por frame cuesta una asignación
//! de su Vec (medida en el benchmark de la fase) frente a ahorrar
//! la mutación de lifetimes. `clear()` conserva la capacidad
//! para quien la reutilice dentro del mismo préstamo.

use super::commands::DrawCommand;

/// Secuencia ordenada de comandos de un frame.
pub(super) struct DisplayList<'a> {
    commands: Vec<DrawCommand<'a>>,
}

impl<'a> DisplayList<'a> {
    pub(super) fn new() -> Self {
        Self {
            commands: Vec::new(),
        }
    }

    /// Añade un comando al final (orden de composición).
    pub(super) fn push(&mut self, command: DrawCommand<'a>) {
        self.commands.push(command);
    }

    pub(super) fn commands(&self) -> &[DrawCommand<'a>] {
        &self.commands
    }

    pub(super) fn len(&self) -> usize {
        self.commands.len()
    }

    // Usado por los tests del módulo; la lista por frame no se reutiliza
    // entre renders por el préstamo de textos (ver doc del módulo).
    #[allow(dead_code)]
    pub(super) fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    /// Vacía la lista conservando la capacidad reservada.
    #[allow(dead_code)]
    pub(super) fn clear(&mut self) {
        self.commands.clear();
    }

    /// Bytes retenidos por el Vec (capacidad × tamaño de comando):
    /// la huella de memoria de la lista, sin contar los recursos
    /// prestados (textos de la vista e imágenes `'static`).
    pub(super) fn estimated_bytes(&self) -> usize {
        self.commands.capacity() * std::mem::size_of::<DrawCommand<'a>>()
    }
}

impl<'a> Default for DisplayList<'a> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Color;
    use crate::engine::commands::DrawCommand;
    use crate::engine::surface::Clip;

    #[test]
    fn empty_list_has_no_commands() {
        let list: DisplayList<'_> = DisplayList::new();
        assert!(list.is_empty());
        assert_eq!(list.len(), 0);
        assert_eq!(list.estimated_bytes(), 0);
    }

    #[test]
    fn push_preserves_order_and_clear_reuses_capacity() {
        let mut list: DisplayList<'_> = DisplayList::new();
        list.push(DrawCommand::Clear(Color(1, 2, 3)));
        list.push(DrawCommand::PopClip);
        assert_eq!(list.len(), 2);
        assert!(matches!(
            list.commands()[0],
            DrawCommand::Clear(Color(1, 2, 3))
        ));
        assert!(matches!(list.commands()[1], DrawCommand::PopClip));
        let used = list.estimated_bytes();
        assert!(used > 0);
        list.clear();
        assert!(list.is_empty());
        // La capacidad se conserva tras clear (misma reserva).
        assert!(list.estimated_bytes() >= used);
    }

    #[test]
    fn clip_push_pop_stays_balanced_in_a_nested_list() {
        let clip = Clip {
            left: 0,
            top: 0,
            right: 10,
            bottom: 10,
        };
        let mut list: DisplayList<'_> = DisplayList::new();
        list.push(DrawCommand::PushClip(clip));
        list.push(DrawCommand::PushClip(clip));
        list.push(DrawCommand::PopClip);
        list.push(DrawCommand::PopClip);
        let pushes = list
            .commands()
            .iter()
            .filter(|c| matches!(c, DrawCommand::PushClip(_)))
            .count();
        let pops = list
            .commands()
            .iter()
            .filter(|c| matches!(c, DrawCommand::PopClip))
            .count();
        assert_eq!(pushes, pops);
    }
}
