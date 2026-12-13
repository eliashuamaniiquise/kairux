//! Lista virtualizada de filas de altura fija.
//!
//! Solo se construyen las filas del viewport visible más
//! `overscan` a cada lado. El desplazamiento lo sigue
//! gestionando el `Scroll` de Engine (offset por `ScrollId`,
//! persistente entre reconstrucciones): al cambiar, el
//! `Runtime` reconstruye la raíz cuando la región está marcada
//! como virtualizada y esta construcción repuebla la ventana
//! — salvo que el nuevo offset siga dentro de la ventana ya
//! construida, en cuyo caso no reconstruye (ver Runtime).
//!
//! # Retención (Fase 8.6.1)
//!
//! Las claves que las filas reclaman al construirse se guardan
//! en `VirtualListState` con su `item_key` (si el consumidor
//! aporta `.item_key(..)`) y su último uso. Al terminar cada
//! construcción se aplica la política `[StateRetention]`:
//!
//! - `VisibleOnly`: solo sobrevive el estado de la ventana
//!   construida en esta pasada; al salir del viewport se libera.
//! - `KeepVisited` (defecto, compatibilidad 8.6): todo lo
//!   visitado se retiene mientras la lista viva.
//! - `Bounded(n)`: como `KeepVisited` pero con máximo `n`
//!   entradas *fuera* de la ventana construida; el exceso se
//!   expulsa por LRU (menor `last_used` primero). Nunca se
//!   expulsan claves reclamadas en esta construcción. Una
//!   fila expulsada reinicializa su estado al regresar.
//!
//! La retención se decide al final de la construcción (con la
//! ventana ya construida) y se comunica con
//! `BuildContext::retain`: la GC retiene
//! `reclamadas ∪ retenidas` de esta pasada, así que la
//! expulsión libera en esta misma construcción.
//!
//! # Identidad y borrado de registros
//!
//! Separar tres cosas: la identidad de la lista (su
//! `WidgetKey`), la identidad del registro (`item_key(index)`
//! si se aporta) y las claves de los componentes de la fila
//! (las que el builder reclama). Para liberar el estado de
//! registros eliminados sin recorrer todos los índices, el
//! consumidor pasa `.removed_item_keys([...])` en la
//! construcción posterior a la baja: las entradas retenidas
//! con ese `item_key` se retiran y su estado se libera en esa
//! misma pasada. Sin `item_key`, la limpieza es por política
//! (LRU acotada o al desmontar la lista).
//!
//! Viewport height (Phase M03, LAY-16): an explicit
//! `.height(..)` wins. Without it, a flex-weighted list
//! (`flex(1)` or more) takes its measured allotment via
//! the LayoutBuilder constraint pass (fallback: available
//! viewport height on the first build, 320 when unbounded);
//! a non-flex list keeps the historical 320 default.

use std::collections::HashSet;

use super::modifiers::{ViewModifiers, box_modifiers};
use super::state::{BuildContext, StatefulWidget};
use super::{Column, SizedBox, WidgetKey, sized_box, vertical_scroll};
use crate::{ScrollId, View};

/// Política de retención del estado de filas fuera de la
/// ventana construida.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StateRetention {
    /// Solo sobrevive la ventana construida en esta pasada.
    VisibleOnly,
    /// Todo lo visitado se retiene mientras viva la lista
    /// (comportamiento de la Fase 8.6).
    #[default]
    KeepVisited,
    /// Como `KeepVisited` pero con máximo `n` entradas fuera
    /// de la ventana; el exceso se expulsa por LRU.
    Bounded(usize),
}

#[derive(Debug, Clone)]
struct RetainedEntry {
    key: WidgetKey,
    item_key: Option<String>,
    last_used: u64,
}

/// Estado propio de una lista virtual.
#[derive(Debug, Clone, Default)]
pub struct VirtualListState {
    retained: Vec<RetainedEntry>,
    tick: u64,
    last_window: (usize, usize),
    last_offset: usize,
}

impl VirtualListState {
    /// Número de claves de fila retenidas (incluidas las de la
    /// ventana construida en la última pasada).
    pub fn retained_count(&self) -> usize {
        self.retained.len()
    }

    /// ¿Se retiene estado para esta clave de fila?
    pub fn retains(&self, key: &WidgetKey) -> bool {
        self.retained.iter().any(|entry| &entry.key == key)
    }

    /// Último intervalo `[first, end)` construido.
    pub fn last_window(&self) -> (usize, usize) {
        self.last_window
    }

    /// Offset aplicado en la última construcción (ya clampeado).
    pub fn last_offset(&self) -> usize {
        self.last_offset
    }
}

type ItemBuilder = Box<dyn FnMut(usize, &mut BuildContext) -> View>;
type ItemKeyFn = Box<dyn Fn(usize) -> String>;

/// Lista virtual de `item_count` filas de `item_height` lógicos.
pub struct VirtualList {
    key: WidgetKey,
    scroll_id: ScrollId,
    item_count: usize,
    item_height: usize,
    height: Option<usize>,
    overscan: usize,
    inserted_above: usize,
    removed_above: usize,
    retention: StateRetention,
    removed_item_keys: Vec<String>,
    item_key_fn: Option<ItemKeyFn>,
    builder: Option<ItemBuilder>,
    modifiers: ViewModifiers,
}

impl VirtualList {
    pub fn new(key: WidgetKey, scroll_id: ScrollId) -> Self {
        Self {
            key,
            scroll_id,
            item_count: 0,
            item_height: 40,
            height: None,
            overscan: 2,
            inserted_above: 0,
            removed_above: 0,
            retention: StateRetention::KeepVisited,
            removed_item_keys: Vec::new(),
            item_key_fn: None,
            builder: None,
            modifiers: ViewModifiers::default(),
        }
    }

    pub fn item_count(mut self, count: usize) -> Self {
        self.item_count = count;
        self
    }

    /// Alto fijo de cada fila en píxeles lógicos (mínimo 1).
    pub fn item_height(mut self, height: usize) -> Self {
        self.item_height = height.max(1);
        self
    }

    /// Explicit viewport height in logical px. Without
    /// it, flex-weighted lists take their measured
    /// allotment (LAY-16) and others default to 320.
    pub fn height(mut self, height: usize) -> Self {
        self.height = Some(height);
        self
    }

    /// Filas extra construidas a cada lado del viewport.
    pub fn overscan(mut self, overscan: usize) -> Self {
        self.overscan = overscan;
        self
    }

    /// Items inserted above the visible window since the last
    /// build (anchoring, ADR-021): the effective offset shifts by
    /// this many rows so the anchor item stays put. Report structural
    /// changes in the build where they happen.
    pub fn inserted_above(mut self, count: usize) -> Self {
        self.inserted_above = count;
        self
    }

    /// Items removed above the visible window since the last build
    /// (anchoring, ADR-021); see `inserted_above`.
    pub fn removed_above(mut self, count: usize) -> Self {
        self.removed_above = count;
        self
    }

    /// Política de retención de estados fuera de la ventana.
    pub fn retention(mut self, retention: StateRetention) -> Self {
        self.retention = retention;
        self
    }

    /// Identidad estable por registro: se evalúa solo para las
    /// filas construidas (nunca para los `item_count` índices).
    /// Permite dar de baja estados con `removed_item_keys`.
    pub fn item_key(mut self, f: impl Fn(usize) -> String + 'static) -> Self {
        self.item_key_fn = Some(Box::new(f));
        self
    }

    /// Registros eliminados desde la última construcción: sus
    /// estados retenidos se retiran en esta pasada. Es un
    /// contrato explícito del consumidor (sin escanear índices).
    pub fn removed_item_keys(mut self, keys: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.removed_item_keys = keys.into_iter().map(Into::into).collect();
        self
    }

    /// Constructor perezoso de filas: recibe el índice del
    /// elemento y el contexto (para filas stateful, la clave
    /// debe ser estable por elemento).
    pub fn item_builder(
        mut self,
        builder: impl FnMut(usize, &mut BuildContext) -> View + 'static,
    ) -> Self {
        self.builder = Some(Box::new(builder));
        self
    }

    box_modifiers!();

    /// Rango `[first, end)` de índices a construir dado un
    /// offset de scroll (puro, saturante y con clamp al final).
    pub fn visible_range(&self, offset: usize) -> (usize, usize) {
        visible_range(
            offset,
            self.item_height.max(1),
            self.height.unwrap_or(320),
            self.overscan,
            self.item_count,
        )
    }

    pub fn build(self, ctx: &mut BuildContext) -> View {
        // LAY-16 (Phase M03): explicit height wins; flex
        // lists take their measured allotment through the
        // LayoutBuilder constraint pass (probe key derives
        // deterministically from the list key); everything
        // else keeps the historical 320 default.
        if let Some(height) = self.height {
            return self.build_with_height(ctx, height);
        }
        if self.modifiers.flex_value() == 0 {
            return self.build_with_height(ctx, 320);
        }
        let probe_key = WidgetKey::new(self.key.scope(), format!("{}#viewport", self.key.name()));
        let viewport_h = match ctx.layout_constraints(&probe_key) {
            Some(recorded) => recorded.max_height.unwrap_or(320),
            None => ctx.viewport_constraints().max_height.unwrap_or(320),
        }
        .max(1);
        let probe =
            super::LayoutBuilder::new(probe_key, |_c| crate::column([])).build_with_context(ctx);
        let view = self.build_with_height(ctx, viewport_h);
        Column::new().child(probe).child(view).build()
    }

    fn build_with_height(mut self, ctx: &mut BuildContext, viewport_h: usize) -> View {
        let row_height = self.item_height.max(1);
        let total_height = self.item_count.saturating_mul(row_height);
        // Offset efectivo: clampeado al rango válido para el
        // contenido actual (si item_count encogió, el snapshot
        // puede traer un offset mayor: la ventana se calcula
        // sobre el offset válido, sin pantalla vacía).
        let max_offset = total_height.saturating_sub(viewport_h);
        // Anchoring (ADR-021): structural changes above the window
        // shift the effective offset so the anchor item stays put;
        // the stored offset is adjusted at commit by the same delta.
        let adjustment_px =
            (self.inserted_above as i64 - self.removed_above as i64) * row_height as i64;
        let offset = ((ctx.scroll_offset(self.scroll_id) as i64 + adjustment_px)
            .clamp(0, max_offset as i64)) as usize;
        if adjustment_px != 0 {
            ctx.queue_scroll_adjustment(self.scroll_id, (0.0, adjustment_px as f32));
        }

        let _ = ctx.state::<VirtualListState>(&self.key, VirtualListState::default);
        if let Some(state) = ctx.state_mut_existing::<VirtualListState>(&self.key) {
            state.tick += 1;
        }
        let tick = ctx
            .peek_state::<VirtualListState>(&self.key)
            .map(|s| s.tick)
            .unwrap_or(1);

        let (first, end) = visible_range(
            offset,
            row_height,
            viewport_h,
            self.overscan,
            self.item_count,
        );

        // Construir solo la ventana, absorbiendo las claves
        // nuevas reclamadas por cada fila.
        let mut rows = Vec::with_capacity(end.saturating_sub(first));
        if let Some(mut builder) = self.builder.take() {
            for index in first..end {
                let before: HashSet<WidgetKey> = ctx.claimed_keys().into_iter().collect();
                let row = builder(index, ctx);
                let row = if row.semantics.is_none() {
                    row.semantics(crate::widgets::SemanticsDesc::new(
                        crate::widgets::AccessibilityRole::ListItem,
                    ))
                } else {
                    row
                };
                rows.push(SizedBox::new().height(row_height).child(row).build());
                let fresh: Vec<WidgetKey> = ctx
                    .claimed_keys()
                    .into_iter()
                    .filter(|claimed| !before.contains(claimed))
                    .collect();
                if !fresh.is_empty() {
                    let item_key = self.item_key_fn.as_ref().map(|f| f(index));
                    if let Some(state) = ctx.state_mut_existing::<VirtualListState>(&self.key) {
                        absorb(&mut state.retained, fresh, item_key, tick);
                    }
                }
            }
            self.builder = Some(builder);
        }

        // Tocar las retenidas reclamadas en esta pasada y
        // aplicar la política (protegidas = reclamadas ahora).
        let claimed: HashSet<WidgetKey> = ctx.claimed_keys().into_iter().collect();
        let removed: HashSet<&str> = self.removed_item_keys.iter().map(String::as_str).collect();
        if let Some(state) = ctx.state_mut_existing::<VirtualListState>(&self.key) {
            for entry in &mut state.retained {
                if claimed.contains(&entry.key) {
                    entry.last_used = tick;
                }
            }
            if !removed.is_empty() {
                state.retained.retain(|entry| {
                    entry
                        .item_key
                        .as_deref()
                        .is_none_or(|k| !removed.contains(k))
                });
            }
            match self.retention {
                StateRetention::VisibleOnly => {
                    state.retained.retain(|entry| claimed.contains(&entry.key));
                }
                StateRetention::KeepVisited => {}
                StateRetention::Bounded(max_outside) => {
                    evict_lru(&mut state.retained, &claimed, max_outside);
                }
            }
            state.last_window = (first, end);
            state.last_offset = offset;
        }

        // Registrar la ventana para que el Runtime pueda evitar
        // reconstruir cuando el offset no la cambia.
        ctx.set_virtual_window(
            self.scroll_id,
            crate::widgets::VirtualWindow {
                first,
                end,
                row_height,
                viewport_height: viewport_h,
                overscan: self.overscan,
                item_count: self.item_count,
            },
        );
        // Retener para la GC las entradas que la política conserva.
        if let Some(state) = ctx.peek_state::<VirtualListState>(&self.key) {
            let keys: Vec<WidgetKey> = state.retained.iter().map(|e| e.key.clone()).collect();
            for retained_key in &keys {
                ctx.retain(retained_key);
            }
        }

        let top_padding = first.saturating_mul(row_height);
        let bottom_padding = self
            .item_count
            .saturating_sub(end)
            .saturating_mul(row_height);
        let mut content = Column::new().stretch();
        if top_padding > 0 {
            content = content.child(sized_box(None, Some(top_padding), None));
        }
        content = content.children(rows);
        if bottom_padding > 0 {
            content = content.child(sized_box(None, Some(bottom_padding), None));
        }
        let scrolled = vertical_scroll(self.scroll_id, content.build()).mark_virtualized();
        let view = SizedBox::new()
            .height(viewport_h)
            .child(scrolled)
            .build()
            .semantics(crate::widgets::SemanticsDesc::new(
                crate::widgets::AccessibilityRole::List,
            ));
        self.modifiers.apply(view)
    }
}

fn absorb(
    retained: &mut Vec<RetainedEntry>,
    fresh: Vec<WidgetKey>,
    item_key: Option<String>,
    tick: u64,
) {
    for key in fresh {
        if let Some(existing) = retained.iter_mut().find(|e| e.key == key) {
            existing.last_used = tick;
            if existing.item_key.is_none() {
                existing.item_key = item_key.clone();
            }
        } else {
            retained.push(RetainedEntry {
                key,
                item_key: item_key.clone(),
                last_used: tick,
            });
        }
    }
}

/// Expulsa las entradas fuera de `claimed` más allá de `max_outside`
/// por LRU (menor `last_used` primero; desempate por orden de inserción).
fn evict_lru(retained: &mut Vec<RetainedEntry>, claimed: &HashSet<WidgetKey>, max_outside: usize) {
    let outside: Vec<usize> = retained
        .iter()
        .enumerate()
        .filter(|(_, entry)| !claimed.contains(&entry.key))
        .map(|(index, _)| index)
        .collect();
    if outside.len() <= max_outside {
        return;
    }
    let mut excess: Vec<usize> = outside;
    excess.sort_by_key(|&index| retained[index].last_used);
    let evict_count = excess.len() - max_outside;
    let evict: HashSet<usize> = excess.into_iter().take(evict_count).collect();
    let mut index = 0usize;
    retained.retain(|_| {
        let keep = !evict.contains(&index);
        index += 1;
        keep
    });
}

impl StatefulWidget for VirtualList {
    type State = VirtualListState;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> VirtualListState {
        VirtualListState::default()
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        VirtualList::build(self, ctx)
    }
}

/// Ventana construida registrada en el contexto para que el
/// `Runtime` decida si un desplazamiento necesita reconstruir.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VirtualWindow {
    pub first: usize,
    pub end: usize,
    pub row_height: usize,
    pub viewport_height: usize,
    pub overscan: usize,
    pub item_count: usize,
}

/// Ventana `[first, end)` para un offset dado.
pub fn visible_range(
    offset: usize,
    row_height: usize,
    viewport_height: usize,
    overscan: usize,
    item_count: usize,
) -> (usize, usize) {
    let row_height = row_height.max(1);
    let viewport_height = viewport_height.max(1);
    // Clamp al offset máximo válido de esta lista.
    let max_offset = item_count
        .saturating_mul(row_height)
        .saturating_sub(viewport_height);
    let offset = offset.min(max_offset);
    let first_visible = offset / row_height;
    let last_visible_exclusive = offset.saturating_add(viewport_height).div_ceil(row_height);
    let first = first_visible.saturating_sub(overscan).min(item_count);
    let end = last_visible_exclusive
        .saturating_add(overscan)
        .min(item_count);
    (first, end.max(first))
}
