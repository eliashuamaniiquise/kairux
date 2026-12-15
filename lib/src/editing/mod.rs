//! Subsistema de edición de texto: controlador independiente
//! de Engine, hosts y plataformas.
//!
//! Modelo (Fase 8.7.2):
//! - El buffer es un `String` UTF-8 propiedad de
//!   [`TextEditingController`]; cursor y selección son offsets
//!   en **bytes**, siempre en fronteras de carácter válidas.
//! - Las posiciones operan por **valores escalares Unicode**
//!   (`char`): mover/borrar avanza de uno en uno. Esto **no**
//!   es segmentación de grafemas UAX #29: una secuencia con
//!   combinantes o un emoji ZWJ se recorre por escalares.
//! - Composición IME: el controlador mantiene un rango de
//!   composición en bytes (`composing_range`), separado de la
//!   selección —selección y composición no se confunden— y los
//!   hosts con IME (Android, X11) lo alimentan a través de los
//!   eventos `Ime*`/`TextInput` del `Runtime`.
//! - El controlador puede vivir como estado local en el
//!   `StateStore` (`WidgetKey` por editor) y asociarse a un
//!   destino del Focus Manager; no posee ningún Runtime.

mod controller;
mod geometry;
mod selection;
mod unicode;

pub use controller::{
    Clipboard, ClipboardService, EditCommand, EditError, EditEvent, TextEditingController,
    MAX_PASTE_BYTES,
};
pub use geometry::{
    MultilineTextGeometry, TextGeometry, geometry_from_layout, layout_geometry,
};
pub use selection::TextSelection;
pub use unicode::{
    clamp_to_boundary, grapheme_boundaries, is_valid_offset, next_grapheme_boundary,
    prev_grapheme_boundary, scalar_count, utf16_len, utf16_offset_to_utf8, utf8_offset_to_utf16,
};
