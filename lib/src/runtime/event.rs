//! Typed events between native hosts and the `Runtime`
//! (normalized in Phase M05.1).
//!
//! Only variants with real behavior in `Runtime::dispatch`
//! exist. Hosts translate native events here and filter what
//! the contract does not represent: `PointerMove` is dispatched
//! for every tracked contact while it is down (the runtime arena
//! arbitrates drag versus scroll), while free movement arrives
//! as `Hover` (Phase 07G) and the Runtime itself owns
//! enter/leave transitions, keyboard resolution and shortcut
//! scopes. See `docs/modernization/input-contract.md`.

/// Pointer button with implemented behavior.
///
/// Today the engine registers only the primary button
/// (`Frame` keeps a single primary press); other native
/// buttons are not translated to events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PointerButton {
    Primary,
}

/// Stable identity of one pointer contact for its whole
/// sequence (M05.1, ADR-010). Android reports its stable
/// per-pointer id; single-pointer hosts use `PRIMARY` (0).
/// Never an array index, which changes as contacts come and go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct PointerId(pub u32);

impl PointerId {
    /// The legacy single primary pointer.
    pub const PRIMARY: Self = PointerId(0);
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

/// Platform-independent event in logical `Frame` buffer
/// coordinates.
///
/// There are no surface-available/lost variants: native
/// hosts apply surface changes through the exact
/// `Runtime::resize_surface` path (KCP.01B), and surface
/// suspension is presentation-only host state, not a
/// Runtime event. Lifecycle events
/// (`Suspended`/`Resumed`/`CloseRequested`) are runtime
/// administration, not user input, and are processed while
/// suspended (unless the runtime already terminated).
///
/// - `x`/`y` are logical pixels (`usize`); hosts convert from
///   physical/native coordinates by dividing by the
///   presentation scale. The `usize::MAX` sentinel some hosts
///   use for "outside the window" is preserved as-is: hit
///   testing simply misses.
/// - `time_us` is a host monotonic timestamp in microseconds
///   (`0` when a host genuinely cannot supply one).
/// - `Scroll` delta is in logical pixels; a positive value
///   moves the content down.
/// - `Resize` is the legacy *logical* compatibility path: it
///   carries logical dimensions plus a fractional density,
///   and the physical size it reconstructs
///   (`round(logical × density)`) can differ from the actual
///   native surface by up to `density/2` pixels — the
///   original physical dimensions are unrecoverable from it
///   (KCP.01C). Native hosts must use
///   `Runtime::resize_surface` with exact
///   [`SurfaceMetrics`](crate::SurfaceMetrics) instead;
///   invalid densities are rejected by `Frame` and
///   propagated by `dispatch` without an outcome.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Primary button press at logical `(x, y)`: normalized
    /// contact start (M05.1).
    PointerDown {
        button: PointerButton,
        x: usize,
        y: usize,
        pointer: PointerId,
        device: PointerDevice,
        time_us: u64,
        modifiers: KeyModifiers,
    },
    /// Primary button release at logical `(x, y)`: contact end.
    PointerUp {
        button: PointerButton,
        x: usize,
        y: usize,
        pointer: PointerId,
        device: PointerDevice,
        time_us: u64,
        modifiers: KeyModifiers,
    },
    /// Movement of a tracked contact at logical `(x, y)`.
    /// Hosts dispatch it for every contact they track while
    /// down; the runtime arena arbitrates drag versus scroll.
    PointerMove {
        button: PointerButton,
        x: usize,
        y: usize,
        pointer: PointerId,
        device: PointerDevice,
        time_us: u64,
        modifiers: KeyModifiers,
    },
    /// Cancellation of one contact (e.g. real focus loss),
    /// with no following click. Does not alter logical focus
    /// (explicit Phase 8.7.1 policy).
    PointerCancel { pointer: PointerId, time_us: u64 },
    /// Free pointer movement without a press (Phase 07G):
    /// hosts dispatch hover-capable motion (mouse/stylus)
    /// here; the Runtime tracks enter/leave transitions and
    /// only invalidates when the hover target changes.
    /// Touch motion never arrives as hover (no artificial
    /// hover for touch), and the sentinel `usize::MAX`
    /// position means "outside the window". Motion while a
    /// contact is active is never hover (GST-10).
    Hover {
        x: usize,
        y: usize,
        device: PointerDevice,
        pointer: PointerId,
        time_us: u64,
    },
    /// The pointer left the host window (Phase 07G): clears
    /// hover (and any hover-driven tooltip timing).
    PointerLeave {
        device: PointerDevice,
        pointer: PointerId,
        time_us: u64,
    },
    /// A key press (Phase 07G): hosts translate native keys
    /// to logical codes; the Runtime resolves shortcuts,
    /// focus traversal, text editing, focused-control keys
    /// (arrows) and activation centrally. Text/IME paths
    /// keep precedence for the focused text destination.
    Key { chord: KeyChord },
    /// Focus request for a registered destination.
    FocusRequested { key: crate::widgets::WidgetKey },
    /// Transfers focus to the next enabled destination.
    FocusNext,
    /// Transfers focus to the previous enabled destination.
    FocusPrevious,
    /// Clears logical focus (no focused destination).
    FocusCleared,
    /// Text produced by an input method, directed at the
    /// focused text-accepting destination (see
    /// `Runtime::dispatch`): rejected with no effect when
    /// unfocused, without window focus, or suspended.
    TextInput(String),
    /// Edit command directed at the focused destination.
    EditCommand(crate::editing::EditCommand),
    /// IME text commit (may replace composition).
    /// `new_cursor_position` uses Android semantics.
    ImeCommitText {
        text: String,
        new_cursor_position: i32,
        session: u64,
        target_generation: u64,
    },
    /// Sets/replaces IME composition.
    ImeSetComposing {
        text: String,
        new_cursor_position: i32,
        session: u64,
        target_generation: u64,
    },
    /// Sets the composing region by UTF-16 offsets.
    ImeSetComposingRegion {
        start_utf16: usize,
        end_utf16: usize,
        session: u64,
        target_generation: u64,
    },
    /// Finishes composition keeping the text.
    ImeFinishComposing {
        session: u64,
        target_generation: u64,
    },
    /// Cancels composition discarding the text.
    ImeCancelComposing {
        session: u64,
        target_generation: u64,
    },
    /// Selection by UTF-16 offsets (start, end).
    ImeSetSelection {
        start_utf16: usize,
        end_utf16: usize,
        session: u64,
        target_generation: u64,
    },
    /// Surrounding delete in UTF-16 units.
    ImeDeleteSurrounding {
        before_utf16: usize,
        after_utf16: usize,
        session: u64,
        target_generation: u64,
    },
    /// Surrounding delete in code points.
    ImeDeleteSurroundingCodePoints {
        before: usize,
        after: usize,
        session: u64,
        target_generation: u64,
    },
    /// IME editor action (Enter/Done/etc.); no semantics yet.
    ImeEditorAction {
        action: i32,
        session: u64,
        target_generation: u64,
    },
    /// Wheel over logical `(x, y)`; positive vertical delta lowers
    /// the offset, positive horizontal delta moves right (M05.3).
    Scroll {
        x: usize,
        y: usize,
        delta: isize,
        horizontal_delta: isize,
    },
    /// New logical dimensions and physical density
    /// (legacy logical compatibility path; reconstructs
    /// physical size by rounding — see the enum docs.
    /// Native hosts use `Runtime::resize_surface`).
    Resize {
        width: usize,
        height: usize,
        density: f32,
    },
    /// Explicit repaint request with no state change.
    RedrawRequested,
    /// Back (Android) / Escape (desktop) request (Phase 07D).
    /// Resolution order in the Runtime: close the IME when a
    /// text editor is active under a visible keyboard,
    /// then registered back bindings in reverse order, then
    /// `Application::on_back`, then legacy focus clearing.
    BackRequested,
    /// Application suspension (equivalent to
    /// `Runtime::pause`): cancels the active press and
    /// preserves all state.
    Suspended,
    /// Application resume (equivalent to
    /// `Runtime::resume`); applies no invalidations by
    /// itself: the outcome reports whether work was pending
    /// for `flush`.
    Resumed,
    /// System-requested close (equivalent to
    /// `Runtime::terminate`); the host keeps destroying its
    /// window.
    CloseRequested,
}

impl Event {
    /// Legacy-default pointer press (GST-14 migration helper):
    /// primary pointer, mouse device, no timestamp/modifiers.
    pub const fn pointer_down(button: PointerButton, x: usize, y: usize) -> Self {
        Self::PointerDown {
            button,
            x,
            y,
            pointer: PointerId::PRIMARY,
            device: PointerDevice::Mouse,
            time_us: 0,
            modifiers: KeyModifiers {
                shift: false,
                control: false,
                alt: false,
                meta: false,
                alt_gr: false,
            },
        }
    }

    /// Legacy-default pointer release; see `pointer_down`.
    pub const fn pointer_up(button: PointerButton, x: usize, y: usize) -> Self {
        Self::PointerUp {
            button,
            x,
            y,
            pointer: PointerId::PRIMARY,
            device: PointerDevice::Mouse,
            time_us: 0,
            modifiers: KeyModifiers {
                shift: false,
                control: false,
                alt: false,
                meta: false,
                alt_gr: false,
            },
        }
    }

    /// Legacy-default tracked movement; see `pointer_down`.
    pub const fn pointer_move(button: PointerButton, x: usize, y: usize) -> Self {
        Self::PointerMove {
            button,
            x,
            y,
            pointer: PointerId::PRIMARY,
            device: PointerDevice::Mouse,
            time_us: 0,
            modifiers: KeyModifiers {
                shift: false,
                control: false,
                alt: false,
                meta: false,
                alt_gr: false,
            },
        }
    }

    /// Legacy-default primary-pointer cancellation.
    pub const fn pointer_cancel() -> Self {
        Self::PointerCancel {
            pointer: PointerId::PRIMARY,
            time_us: 0,
        }
    }

    /// Legacy-default hover (primary pointer, no timestamp).
    pub const fn hover(x: usize, y: usize, device: PointerDevice) -> Self {
        Self::Hover {
            x,
            y,
            device,
            pointer: PointerId::PRIMARY,
            time_us: 0,
        }
    }
}

/// Outcome of processing an `Event` with `Runtime::dispatch`.
///
/// `render_needed` and `rebuilt` are independent on purpose:
/// releasing the pointer outside the button cancels its visual
/// state (a repaint is needed) without producing a click or a
/// rebuild. There is no `consumed` field: `Frame` hit testing
/// does not expose whether an area "consumed" the event (there
/// is no propagation between widgets) and claiming otherwise
/// would invent semantics. `dispatch` never renders: the host
/// calls `Runtime::render` once when `render_needed`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EventOutcome {
    /// Visual state changed; repaint.
    pub render_needed: bool,
    /// The root was rebuilt from the application (accepted click).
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
