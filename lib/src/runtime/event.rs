//! Contrato de eventos tipados entre los hosts nativos y el
//! `Runtime`.
//!
//! Only variants with real behavior in `Runtime::dispatch`
//! exist. Hosts translate native events here and filter
//! what the contract does not represent (other mouse
//! buttons…): `PointerMove` is dispatched only with an
//! active pointer capture (dragging a slider), while free
//! movement arrives as `Hover` (Phase 07G) and the Runtime
//! itself owns enter/leave transitions, keyboard
//! resolution and shortcut scopes.

/// Botón del puntero con comportamiento implementado.
///
/// Hoy el motor solo registra la pulsación del botón primario
/// (`Frame` mantiene un único botón presionado); los demás
/// botones nativos no se traducen a eventos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerButton {
    Primary,
}

/// Physical kind of pointing device behind pointer events
/// (Phase 07G). Hosts map their native tool types; devices
/// without hover capability (touch) never produce hover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PointerDevice {
    #[default]
    Mouse,
    Touch,
    Pen,
    Unknown,
}

/// System cursor shape requested for a widget area
/// (Phase 07G). Hosts translate to native cursors where
/// available; never simulated by drawing into the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CursorKind {
    #[default]
    Default,
    Pointer,
    Text,
    Crosshair,
    Grab,
    Grabbing,
    ResizeHorizontal,
    ResizeVertical,
    NotAllowed,
}

/// Logical key identity for typed keyboard events
/// (Phase 07G), independent of host keycodes/layouts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyCode {
    Char(char),
    Enter,
    Space,
    Escape,
    Tab,
    Backspace,
    Delete,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    Home,
    End,
    PageUp,
    PageDown,
    F(u8),
}

/// Modifier snapshot for a key press (Phase 07G).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct KeyModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub meta: bool,
    /// AltGr (Mod5 on X11): composing layouts produce text
    /// through it; shortcut matching ignores AltGr chords.
    pub alt_gr: bool,
}

impl KeyModifiers {
    /// True when a chord can act as a shortcut even while a
    /// text field is focused (any of Ctrl/Alt/Meta held).
    pub const fn has_command_modifier(self) -> bool {
        self.control || self.alt || self.meta
    }
}

/// A key press: code plus modifiers (Phase 07G).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub code: KeyCode,
    pub modifiers: KeyModifiers,
}

impl KeyChord {
    pub const fn new(code: KeyCode) -> Self {
        Self {
            code,
            modifiers: KeyModifiers {
                shift: false,
                control: false,
                alt: false,
                meta: false,
                alt_gr: false,
            },
        }
    }

    pub const fn character(ch: char) -> Self {
        Self::new(KeyCode::Char(ch))
    }

    /// Plain character chords never carry command modifiers;
    /// Shift alone is part of the produced character, so
    /// matching a registered plain-char shortcut ignores it
    /// (the Runtime guards text fields separately).
    pub const fn is_plain_char(self) -> bool {
        matches!(self.code, KeyCode::Char(_))
            && !self.modifiers.control
            && !self.modifiers.alt
            && !self.modifiers.meta
            && !self.modifiers.alt_gr
    }
}

/// Evento independiente de la plataforma, en coordenadas del
/// búfer lógico del `Frame`.
///
/// No existen variantes de superficie disponible/perdida: el
/// `Surface` de Engine es un búfer en memoria siempre presente
/// y ningún host consume todavía una superficie nativa
/// separable; se definirán cuando ese consumidor exista. Los
/// eventos de ciclo de vida (`Suspended`/`Resumed`/
/// `CloseRequested`) son de administración del runtime, no de
/// entrada del usuario, y se procesan también en suspensión
/// (salvo que el runtime ya esté terminado).
///
/// - `x`/`y` son píxeles lógicos (`usize`); los hosts convierten
///   desde sus coordenadas físicas/nativas dividiendo por la
///   escala de presentación. El centinela `usize::MAX` que usan
///   algunos hosts para «fuera de la ventana» se conserva tal
///   cual: las consultas de hit-testing simplemente no aciertan.
/// - El desplazamiento de `Scroll` es en píxeles lógicos;
///   un valor positivo desplaza el contenido hacia abajo.
/// - `Resize` lleva dimensiones lógicas y densidad física
///   (1 o 2); cualquier otro valor lo rechaza `Frame` con
///   error y `dispatch` lo propaga sin producir resultado.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Pulsación del botón primario en `(x, y)` lógicos.
    PointerDown {
        button: PointerButton,
        x: usize,
        y: usize,
    },
    /// Liberación del botón primario en `(x, y)` lógicos.
    PointerUp {
        button: PointerButton,
        x: usize,
        y: usize,
    },
    /// Movimiento del puntero primario en `(x, y)` lógicos con
    /// una captura activa (p. ej. arrastre de un `Slider`).
    /// El host solo lo despacha mientras la pulsación pertenece
    /// a un control con captura (`Runtime::pointer_capture_active`);
    /// sin captura no produce efecto.
    PointerMove {
        button: PointerButton,
        x: usize,
        y: usize,
    },
    /// Cancelación de la pulsación en curso (p. ej. pérdida
    /// de foco real), sin coordenadas ni click posterior. No
    /// altera el foco lógico (política explícita de 8.7.1).
    PointerCancel,
    /// Free pointer movement without a press (Phase 07G):
    /// hosts dispatch hover-capable motion (mouse/stylus)
    /// here; the Runtime tracks enter/leave transitions and
    /// only invalidates when the hover target changes.
    /// Touch motion never arrives as hover (no artificial
    /// hover for touch), and the sentinel `usize::MAX`
    /// position means "outside the window".
    Hover {
        x: usize,
        y: usize,
        device: PointerDevice,
    },
    /// The pointer left the host window (Phase 07G): clears
    /// hover (and any hover-driven tooltip timing).
    PointerLeave { device: PointerDevice },
    /// A key press (Phase 07G): hosts translate native keys
    /// to logical codes; the Runtime resolves shortcuts,
    /// focus traversal, text editing, focused-control keys
    /// (arrows) and activation centrally. Text/IME paths
    /// keep precedence for the focused text destination.
    Key { chord: KeyChord },
    /// Solicitud de foco para un destino registrado.
    FocusRequested { key: crate::widgets::WidgetKey },
    /// Transfiere el foco al siguiente destino habilitado.
    FocusNext,
    /// Transfiere el foco al destino habilitado anterior.
    FocusPrevious,
    /// Libera el foco lógico (ningún destino enfocado).
    FocusCleared,
    /// Texto producido por un mecanismo de entrada, dirigido
    /// al destino enfocado que acepta texto (ver
    /// `Runtime::dispatch`): sin foco, sin foco de ventana o
    /// suspendido se rechaza sin efecto.
    TextInput(String),
    /// Comando de edición dirigido al destino enfocado.
    EditCommand(crate::editing::EditCommand),
    /// Confirma texto del IME (puede reemplazar composición).
    /// `new_cursor_position` usa semántica Android.
    ImeCommitText {
        text: String,
        new_cursor_position: i32,
        session: u64,
        target_generation: u64,
    },
    /// Establece/reemplaza composición IME.
    ImeSetComposing {
        text: String,
        new_cursor_position: i32,
        session: u64,
        target_generation: u64,
    },
    /// Fija región de composición por UTF-16.
    ImeSetComposingRegion {
        start_utf16: usize,
        end_utf16: usize,
        session: u64,
        target_generation: u64,
    },
    /// Finaliza composición conservando texto.
    ImeFinishComposing {
        session: u64,
        target_generation: u64,
    },
    /// Cancela composición eliminando su contenido.
    ImeCancelComposing {
        session: u64,
        target_generation: u64,
    },
    /// Selección por offsets UTF-16 (start,end).
    ImeSetSelection {
        start_utf16: usize,
        end_utf16: usize,
        session: u64,
        target_generation: u64,
    },
    /// Borrado circundante en unidades UTF-16.
    ImeDeleteSurrounding {
        before_utf16: usize,
        after_utf16: usize,
        session: u64,
        target_generation: u64,
    },
    /// Borrado circundante en code points.
    ImeDeleteSurroundingCodePoints {
        before: usize,
        after: usize,
        session: u64,
        target_generation: u64,
    },
    /// Acción del editor IME (Enter/Done/etc.); sin semántica aún.
    ImeEditorAction {
        action: i32,
        session: u64,
        target_generation: u64,
    },
    /// Rueda sobre `(x, y)` lógicos; delta positivo baja.
    Scroll { x: usize, y: usize, delta: isize },
    /// Nuevas dimensiones lógicas y densidad física.
    Resize {
        width: usize,
        height: usize,
        density: f32,
    },
    /// Solicitud explícita de repintado sin cambio de estado.
    RedrawRequested,
    /// Back (Android) / Escape (desktop) request (Phase 07D).
    /// Resolution order in the Runtime: close the IME when a
    /// text editor is active under a visible keyboard,
    /// then registered back bindings in reverse order, then
    /// `Application::on_back`, then legacy focus clearing.
    BackRequested,
    /// Suspensión de la aplicación (equivalente a `Runtime::pause`):
    /// cancela la pulsación activa y conserva todo el estado.
    Suspended,
    /// Reanudación tras una suspensión (equivalente a
    /// `Runtime::resume`); no aplica invalidaciones por sí
    /// misma: el outcome indica si había trabajo pendiente
    /// para `flush`.
    Resumed,
    /// Cierre solicitado por el sistema (equivalente a
    /// `Runtime::terminate`); el host conserva la destrucción
    /// de su ventana.
    CloseRequested,
}

/// Resultado de procesar un `Event` con `Runtime::dispatch`.
///
/// `render_needed` y `rebuilt` son independientes a propósito:
/// liberar el puntero fuera del botón cancela su estado
/// visual (hay que repintar) sin producir click ni
/// reconstrucción. No hay campo `consumed`: el hit-testing de
/// `Frame` no expone si un área «consumió» el evento (no hay
/// propagación entre widgets) y afirmar lo contrario sería
/// inventar semántica. `dispatch` nunca renderiza: el host
/// llama a `Runtime::render` una sola vez si `render_needed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EventOutcome {
    /// El estado visual cambió y hay que repintar.
    pub render_needed: bool,
    /// La raíz se reconstruyó desde la aplicación (click aceptado).
    pub rebuilt: bool,
}

impl EventOutcome {
    pub const fn new(render_needed: bool, rebuilt: bool) -> Self {
        Self {
            render_needed,
            rebuilt,
        }
    }
}
