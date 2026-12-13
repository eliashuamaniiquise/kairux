//! Entrada táctil: máquina de estados pura y, solo en Android,
//! el puente con `AInputQueue`/`ALooper`.
//!
//! Política multitouch: se sigue únicamente el primer puntero;
//! los demás dedos se ignoran sin generar eventos. Un arrastre
//! vertical que supera el umbral cancela la pulsación (nunca
//! produce click) y emite `Scroll` con las diferencias lógicas
//! acumuladas (los restos subpíxel se conservan entre moves).

#[cfg(target_os = "android")]
use std::ffi::{c_int, c_void};

#[cfg(target_os = "android")]
use std::panic::AssertUnwindSafe;

use kairux::runtime::{
    Event, KeyChord, KeyCode, KeyModifiers, PointerButton, PointerDevice,
};

use super::activity::HostState;
use super::ffi::*;

pub(super) const INPUT_IDENT: i32 = 1001;

/// Desplazamiento vertical (en píxeles lógicos) que separa un
/// tap de un arrastre.
pub(super) const TOUCH_SLOP_LOGICAL_PX: f32 = 14.0;

pub(super) fn physical_to_logical(value: f32, density: f32) -> usize {
    if !value.is_finite() || value < 0.0 || !density.is_finite() || density <= 0.0 {
        return usize::MAX;
    }
    (value / density).floor() as usize
}

/// Coordenada física dentro del rectángulo de contenido:
/// resta el offset y devuelve NaN fuera de él (el traductor la
/// convierte después en el centinela lógico sin acierto).
pub(super) fn content_offset(physical: f32, offset: i32) -> f32 {
    if physical.is_finite() && physical >= offset as f32 {
        physical - offset as f32
    } else {
        f32::NAN
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum TouchState {
    Idle,
    Pressed {
        pointer_id: i32,
        start_x: f32,
        start_y: f32,
    },
    Dragging {
        pointer_id: i32,
        /// Punto físico (en contenido) donde empezó el gesto:
        /// las emisiones de Scroll se anclan ahí para preservar
        /// la región seleccionada aunque el dedo salga de ella
        /// (el contrato de Scroll exige el punto en el clip).
        anchor_x: f32,
        anchor_y: f32,
        last_y: f32,
        /// Residuo subpíxel en unidades físicas sin emitir aún.
        accum_y: f32,
    },
}

/// Traductor con estado de gestos de un solo puntero primario.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct TouchTranslator {
    state: TouchState,
}

impl TouchTranslator {
    pub(super) fn new() -> Self {
        Self {
            state: TouchState::Idle,
        }
    }

    pub(super) fn active_pointer(&self) -> Option<i32> {
        match self.state {
            TouchState::Idle => None,
            TouchState::Pressed { pointer_id, .. } => Some(pointer_id),
            TouchState::Dragging { pointer_id, .. } => Some(pointer_id),
        }
    }

    pub(super) fn is_active(&self) -> bool {
        self.active_pointer().is_some()
    }

    /// Descarta el gesto en curso sin emitir evento (p. ej. al
    /// suspender o perder la ventana/foco): quien llama ya
    /// canceló la pulsación en el runtime.
    pub(super) fn reset(&mut self) {
        self.state = TouchState::Idle;
    }

    /// Traduce una acción ya extraída del evento (coordenadas
    /// físicas dentro del contenido). Devuelve
    /// (evento, handled): `handled` marca el flujo del primario.
    pub(super) fn on_motion(
        &mut self,
        action: i32,
        pointer_id: i32,
        x: f32,
        y: f32,
        density: f32,
    ) -> (Option<Event>, bool) {
        let logical = |value: f32| physical_to_logical(value, density);
        match action & AMOTION_ACTION_MASK {
            AMOTION_ACTION_DOWN => {
                if self.is_active() {
                    (None, true)
                } else {
                    self.state = TouchState::Pressed {
                        pointer_id,
                        start_x: x,
                        start_y: y,
                    };
                    (
                        Some(Event::PointerDown {
                            button: PointerButton::Primary,
                            x: logical(x),
                            y: logical(y),
                        }),
                        true,
                    )
                }
            }
            AMOTION_ACTION_MOVE => match self.state {
                TouchState::Idle => (None, false),
                TouchState::Pressed {
                    pointer_id: id,
                    start_x,
                    start_y,
                } if id == pointer_id => {
                    let slop = TOUCH_SLOP_LOGICAL_PX * density;
                    if y.is_finite() && slop.is_finite() && (y - start_y).abs() > slop {
                        self.state = TouchState::Dragging {
                            pointer_id: id,
                            anchor_x: start_x,
                            anchor_y: start_y,
                            last_y: y,
                            accum_y: 0.0,
                        };
                        (Some(Event::PointerCancel), true)
                    } else {
                        (None, true)
                    }
                }
                TouchState::Dragging {
                    pointer_id: id,
                    anchor_x,
                    anchor_y,
                    last_y,
                    accum_y,
                } if id == pointer_id => {
                    if !y.is_finite() || !last_y.is_finite() {
                        return (None, true);
                    }
                    let mut accum = accum_y + (y - last_y);
                    let whole = if density.is_finite() && density > 0.0 {
                        (accum / density).trunc() as i32
                    } else {
                        0
                    };
                    accum -= whole as f32 * density;
                    self.state = TouchState::Dragging {
                        pointer_id: id,
                        anchor_x,
                        anchor_y,
                        last_y: y,
                        accum_y: accum,
                    };
                    if whole == 0 {
                        (None, true)
                    } else {
                        // Arrastrar hacia arriba (dy<0) baja el
                        // contenido: delta positivo como la rueda.
                        // El punto se ancla donde empezó el gesto
                        // (captura de la región), no donde está el
                        // dedo: puede haber salido del viewport.
                        (
                            Some(Event::Scroll {
                                x: logical(anchor_x),
                                y: logical(anchor_y),
                                delta: -(whole as isize),
                            }),
                            true,
                        )
                    }
                }
                _ => (None, false),
            },
            AMOTION_ACTION_UP | AMOTION_ACTION_POINTER_UP => match self.state {
                TouchState::Pressed {
                    pointer_id: id, ..
                } if id == pointer_id => {
                    self.state = TouchState::Idle;
                    (
                        Some(Event::PointerUp {
                            button: PointerButton::Primary,
                            x: logical(x),
                            y: logical(y),
                        }),
                        true,
                    )
                }
                TouchState::Dragging {
                    pointer_id: id, ..
                } if id == pointer_id => {
                    self.state = TouchState::Idle;
                    (None, true)
                }
                _ => (None, false),
            },
            AMOTION_ACTION_CANCEL => match self.state {
                TouchState::Idle => (None, false),
                TouchState::Pressed { .. } => {
                    self.state = TouchState::Idle;
                    (Some(Event::PointerCancel), true)
                }
                TouchState::Dragging { .. } => {
                    self.state = TouchState::Idle;
                    (None, true)
                }
            },
            AMOTION_ACTION_POINTER_DOWN => (None, false),
        _ => (None, self.active_pointer() == Some(pointer_id)),
        }
    }
}

#[cfg(target_os = "android")]
pub(super) fn attach_input_queue<A: kairux::app::Application>(state: &mut HostState<A>) {
    if state.input_queue.is_null() {
        return;
    }
    // SAFETY: looper del hilo actual (glue); el callback recibe
    // como data este mismo HostState, vivo hasta onDestroy.
    let looper = unsafe { ALooper_forThread() };
    if looper.is_null() {
        super::ffi::log_info("sin ALooper en el hilo de la actividad");
        return;
    }
    // SAFETY: queue/looper válidos durante el callback de creación.
    unsafe {
        AInputQueue_attachLooper(
            state.input_queue,
            looper,
            INPUT_IDENT,
            input_callback::<A>,
            state as *mut HostState<A> as *mut c_void,
        );
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn attach_input_queue<A: kairux::app::Application>(_state: &mut HostState<A>) {}

#[cfg(target_os = "android")]
pub(super) fn detach_input_queue<A: kairux::app::Application>(state: &mut HostState<A>) {
    if !state.input_queue.is_null() {
        // SAFETY: la cola sigue viva hasta que este callback retorna.
        unsafe { AInputQueue_detachLooper(state.input_queue) };
        state.input_queue = std::ptr::null_mut();
    }
}

#[cfg(not(target_os = "android"))]
pub(super) fn detach_input_queue<A: kairux::app::Application>(_state: &mut HostState<A>) {}

/// Callback del looper para la cola de entrada: drena la cola
/// hasta agotarla y finaliza cada evento exactamente una vez.
#[cfg(target_os = "android")]
unsafe extern "C" fn input_callback<A: kairux::app::Application>(
    _fd: c_int,
    _events: c_int,
    data: *mut c_void,
) -> c_int {
    if data.is_null() {
        return 0;
    }
    // SAFETY: data es el HostState registrado en attachLooper,
    // vivo hasta onDestroy (mismo hilo, sin callbacks concurrentes).
    let state = unsafe { &mut *(data as *mut HostState<A>) };
    let _ = std::panic::catch_unwind(AssertUnwindSafe(|| process_input_queue(state)));
    1
}

#[cfg(target_os = "android")]
fn process_input_queue<A: kairux::app::Application>(state: &mut HostState<A>) {
    let queue = state.input_queue;
    if queue.is_null() {
        return;
    }
    let mut aggregated: Option<kairux::runtime::EventOutcome> = None;
    loop {
        // Contrato del header: hasEvents 1 = hay eventos, 0 = no
        // hay, negativo = error. Se respeta el estado de la cola.
        // SAFETY: queue es la entregada en onInputQueueCreated y
        // aún no destruida (este callback corre en su hilo).
        if unsafe { AInputQueue_hasEvents(queue) } <= 0 {
            break;
        }
        let mut event: *mut c_void = std::ptr::null_mut();
        // SAFETY: ídem; out_event apunta a almacenamiento local.
        let rc = unsafe { AInputQueue_getEvent(queue, &mut event) };
        // Contrato: retorno negativo = sin eventos o error (no
        // hay evento que procesar ni finalizar). En este NDK un
        // evento entregado puede venir con rc == 0 y puntero no
        // nulo: éxito exige rc >= 0 Y puntero no nulo. Sin
        // finalizarlo el dispatcher espera y llega el ANR.
        if rc < 0 || event.is_null() {
            break;
        }
        let (handled, outcome) = process_one(state, event);
        // SAFETY: todo evento obtenido se finaliza exactamente una vez.
        unsafe { AInputQueue_finishEvent(queue, event, handled as c_int) };
        if let Some(outcome) = outcome {
            let slot = aggregated.get_or_insert_with(Default::default);
            slot.render_needed |= outcome.render_needed;
            slot.rebuilt |= outcome.rebuilt;
        }
    }
    // Un único render por drenado (ya aplicado el agregado), más
    // el tick de descubrimiento de trabajo temporal que un
    // evento puede haber iniciado (p. ej. la animación de un
    // click): `after_outcome` concentra ambas cosas y rearma.
    if let Some(outcome) = aggregated {
        state.after_outcome(outcome);
    }
}

/// Android keycode -> character for hardware keyboards
/// (the NDK has no UnicodeChar query; KEYCODE_A..Z are
/// contiguous 29..54, digits 7..16, punctuation fixed).
fn android_key_char(key_code: i32, shift: bool) -> Option<char> {
    let ch = match key_code {
        29..=54 => {
            let lower = (b'a' + (key_code - 29) as u8) as char;
            if shift { lower.to_ascii_uppercase() } else { lower }
        }
        7..=16 => match key_code - 7 {
            0 => '0', 1 => '1', 2 => '2', 3 => '3', 4 => '4',
            5 => '5', 6 => '6', 7 => '7', 8 => '8', _ => '9',
        },
        55 => ',', 56 => '.', 69 => '-', 70 => '=', 71 => '[',
        72 => ']', 73 => '\\', 74 => ';', 75 => '\'', 76 => '/',
        68 => '`',
        144..=153 => (b'0' + (key_code - 144) as u8) as char,
        _ => return None,
    };
    Some(ch)
}

/// Hardware-keyboard translation (Phase 07G): Android
/// keycodes + meta state become a typed `Event::Key`;
/// the Runtime resolves shortcuts, focus traversal,
/// editing and activation. Only ACTION_DOWN is consumed;
/// unmapped keys fall through to the framework.
#[cfg(target_os = "android")]
fn process_key_event<A: kairux::app::Application>(
    state: &mut HostState<A>,
    event: *mut c_void,
) -> (bool, Option<kairux::runtime::EventOutcome>) {
    // SAFETY: el evento es válido hasta finishEvent (arriba).
    if unsafe { AKeyEvent_getAction(event) } != AKEY_EVENT_ACTION_DOWN {
        return (false, None);
    }
    let key_code = unsafe { AKeyEvent_getKeyCode(event) };
    let meta = unsafe { AKeyEvent_getMetaState(event) };
    let modifiers = KeyModifiers {
        shift: meta & 0x01 != 0,
        alt: meta & 0x02 != 0,
        control: meta & 0x1000 != 0,
        meta: meta & 0x10000 != 0,
        alt_gr: meta & 0x20 != 0,
    };
    let code = match key_code {
        61 => KeyCode::Tab,
        111 => KeyCode::Escape,
        66 | 160 | 23 => KeyCode::Enter,
        62 => KeyCode::Space,
        67 => KeyCode::Backspace,
        112 => KeyCode::Delete,
        21 => KeyCode::ArrowLeft,
        22 => KeyCode::ArrowRight,
        19 => KeyCode::ArrowUp,
        20 => KeyCode::ArrowDown,
        122 => KeyCode::Home,
        123 => KeyCode::End,
        92 => KeyCode::PageUp,
        93 => KeyCode::PageDown,
        131..=142 => KeyCode::F((key_code - 130) as u8),
        _ => match android_key_char(key_code, meta & 0x01 != 0) {
            Some(c) => KeyCode::Char(c),
            None => return (false, None),
        },
    };
    let outcome = match state.runtime.dispatch(Event::Key {
        chord: KeyChord { code, modifiers },
    }) {
        Ok(outcome) => Some(outcome),
        Err(error) => {
            super::ffi::log_info(&format!("dispatch Key falló: {error}"));
            None
        }
    };
    (true, outcome)
}

#[cfg(target_os = "android")]
fn process_one<A: kairux::app::Application>(
    state: &mut HostState<A>,
    event: *mut c_void,
) -> (bool, Option<kairux::runtime::EventOutcome>) {
    // SAFETY: el evento es válido hasta finishEvent (arriba).
    let event_type = unsafe { AInputEvent_getType(event) };
    if event_type == AINPUT_EVENT_TYPE_KEY {
        return process_key_event(state, event);
    }
    if event_type != AINPUT_EVENT_TYPE_MOTION {
        return (false, None);
    }
    let action = unsafe { AMotionEvent_getAction(event) };
    let count = unsafe { AMotionEvent_getPointerCount(event) };
    if count == 0 {
        return (false, None);
    }
    let mut index = 0usize;
    if let Some(tracked_id) = state.touch.active_pointer() {
        for i in 0..count {
            if unsafe { AMotionEvent_getPointerId(event, i) } == tracked_id {
                index = i;
                break;
            }
        }
    }
    // SAFETY: índices dentro de pointer_count de este evento.
    let pointer_id = unsafe { AMotionEvent_getPointerId(event, index) };
    let x = unsafe { AMotionEvent_getX(event, index) };
    let y = unsafe { AMotionEvent_getY(event, index) };
    // Rectángulo físico de contenido efectivo (recortado a la
    // ventana si existe); fuera de él todo es NaN → centinela.
    let (left, top, right, bottom) = match &state.window {
        Some(window) => state.effective_rect(window.width(), window.height()),
        None => state
            .content_rect
            .unwrap_or((0, 0, i32::MAX, i32::MAX)),
    };
    let in_bounds = |value: f32, min: i32, max: i32| {
        value.is_finite() && value >= min as f32 && value < max as f32
    };
    let content_x = if in_bounds(x, left, right) {
        content_offset(x, left)
    } else {
        f32::NAN
    };
    let content_y = if in_bounds(y, top, bottom) {
        content_offset(y, top)
    } else {
        f32::NAN
    };
    // Una pulsación que empieza fuera del contenido nunca entra
    // en la máquina: así ningún UP posterior puede ser click.
    if action & AMOTION_ACTION_MASK == AMOTION_ACTION_DOWN
        && (content_x.is_nan() || content_y.is_nan())
    {
        return (false, None);
    }

    // Hover-capable pointers (mouse/stylus, Phase 07G):
    // ENTER/MOVE track the hover target; EXIT clears it.
    // Finger motion never reaches here as hover.
    let masked = action & AMOTION_ACTION_MASK;
    if masked == AMOTION_ACTION_HOVER_ENTER || masked == AMOTION_ACTION_HOVER_MOVE {
        let tool = unsafe { AMotionEvent_getToolType(event, index) };
        let device = match tool {
            AMOTION_TOOL_TYPE_STYLUS | AMOTION_TOOL_TYPE_ERASER => PointerDevice:: Pen,
            AMOTION_TOOL_TYPE_MOUSE => PointerDevice::Mouse,
            AMOTION_TOOL_TYPE_FINGER => PointerDevice::Touch,
            _ => PointerDevice::Unknown,
        };
        let hover = Event::Hover {
            x: physical_to_logical(content_x, state.density),
            y: physical_to_logical(content_y, state.density),
            device,
        };
        let outcome = match state.runtime.dispatch(hover) {
            Ok(outcome) => Some(outcome),
            Err(error) => {
                super::ffi::log_info(&format!("dispatch Hover falló: {error}"));
                None
            }
        };
        return (true, outcome);
    }
    if masked == AMOTION_ACTION_HOVER_EXIT {
        let outcome = match state.runtime.dispatch(Event::PointerLeave {
            device: PointerDevice::Mouse,
        }) {
            Ok(outcome) => Some(outcome),
            Err(error) => {
                super::ffi::log_info(&format!("dispatch PointerLeave falló: {error}"));
                None
            }
        };
        return (true, outcome);
    }

    // Con captura de puntero activa (control deslizante), los
    // MOVE van al Runtime como PointerMove y no pasan por la
    // máquina de gestos: ni cancelan la pulsación al superar el
    // umbral ni generan scroll. El DOWN previo ya registró la
    // pulsación en el traductor (su Pressed sigue vivo para el UP).
    if action & AMOTION_ACTION_MASK == AMOTION_ACTION_MOVE
        && state.runtime.pointer_capture_active()
    {
        let event = Event::PointerMove {
            button: PointerButton::Primary,
            x: physical_to_logical(content_x, state.density),
            y: physical_to_logical(content_y, state.density),
        };
        let outcome = match state.runtime.dispatch(event) {
            Ok(outcome) => Some(outcome),
            Err(error) => {
                super::ffi::log_info(&format!("dispatch PointerMove falló: {error}"));
                None
            }
        };
        return (true, outcome);
    }

    let (translated, handled) =
        state
            .touch
            .on_motion(action, pointer_id, content_x, content_y, state.density);
    let outcome = match translated {
        Some(event) => match state.runtime.dispatch(event) {
            Ok(outcome) => Some(outcome),
            Err(error) => {
                super::ffi::log_info(&format!("dispatch táctil falló: {error}"));
                None
            }
        },
        None => None,
    };
    (handled, outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_to_logical_converts_and_rejects_invalid() {
        assert_eq!(physical_to_logical(1080.0, 2.75), 392);
        assert_eq!(physical_to_logical(0.0, 2.75), 0);
        assert_eq!(physical_to_logical(-1.0, 2.75), usize::MAX);
        assert_eq!(physical_to_logical(f32::NAN, 2.75), usize::MAX);
        assert_eq!(physical_to_logical(f32::INFINITY, 2.75), usize::MAX);
        assert_eq!(physical_to_logical(100.0, 0.0), usize::MAX);
        assert_eq!(physical_to_logical(100.0, f32::NAN), usize::MAX);
    }

    #[test]
    fn content_offset_applies_offset_and_rejects_outside() {
        assert_eq!(content_offset(110.0, 100), 10.0);
        assert!(content_offset(99.0, 100).is_nan());
        assert!(content_offset(f32::NAN, 0).is_nan());
        assert!(content_offset(f32::INFINITY, 0).is_nan());
    }

    #[test]
    fn tap_cycle_tracks_primary_only() {
        let mut touch = TouchTranslator::new();
        let (event, handled) = touch.on_motion(AMOTION_ACTION_DOWN, 7, 110.0, 55.0, 2.75);
        assert_eq!(
            event,
            Some(Event::PointerDown {
                button: PointerButton::Primary,
                x: 40,
                y: 20
            })
        );
        assert!(handled);

        let (event, handled) =
            touch.on_motion(AMOTION_ACTION_POINTER_DOWN, 9, 0.0, 0.0, 2.75);
        assert_eq!(event, None);
        assert!(!handled);
        assert_eq!(touch.active_pointer(), Some(7));

        let (event, handled) = touch.on_motion(AMOTION_ACTION_MOVE, 7, 110.0, 60.0, 2.75);
        assert_eq!(event, None);
        assert!(handled);

        let (event, handled) =
            touch.on_motion(AMOTION_ACTION_POINTER_UP, 9, 0.0, 0.0, 2.75);
        assert_eq!(event, None);
        assert!(!handled);
        assert_eq!(touch.active_pointer(), Some(7));

        let (event, handled) = touch.on_motion(AMOTION_ACTION_UP, 7, 110.0, 55.0, 2.75);
        assert_eq!(
            event,
            Some(Event::PointerUp {
                button: PointerButton::Primary,
                x: 40,
                y: 20
            })
        );
        assert!(handled);
        assert_eq!(touch.active_pointer(), None);
    }

    #[test]
    fn drag_cancels_press_then_scrolls_without_click() {
        let mut touch = TouchTranslator::new();
        let density = 2.75;
        let (event, _) = touch.on_motion(AMOTION_ACTION_DOWN, 0, 100.0, 1000.0, density);
        assert!(matches!(event, Some(Event::PointerDown { .. })));

        // Movimiento pequeño (10 lógicos < umbral 14): sin arrastre.
        let (event, handled) =
            touch.on_motion(AMOTION_ACTION_MOVE, 0, 100.0, 1000.0 - 27.5, density);
        assert_eq!(event, None);
        assert!(handled);

        // Supera el umbral (18 lógicos): cancela la pulsación.
        let (event, handled) =
            touch.on_motion(AMOTION_ACTION_MOVE, 0, 100.0, 1000.0 - 49.5, density);
        assert_eq!(event, Some(Event::PointerCancel));
        assert!(handled);

        // Arrastrar hacia arriba emite Scroll positivo (baja),
        // anclado al punto donde empezó el gesto (100,1000),
        // aunque el dedo ya esté en y=947.75.
        let (event, handled) =
            touch.on_motion(AMOTION_ACTION_MOVE, 0, 100.0, 950.5 - 2.75, density);
        assert_eq!(
            event,
            Some(Event::Scroll {
                x: 36,
                y: 363,
                delta: 1
            })
        );
        assert!(handled);

        // Residuo subpíxel conservado: medio lógico no emite,
        // el siguiente medio completa otro entero.
        let (event, _) = touch.on_motion(AMOTION_ACTION_MOVE, 0, 100.0, 947.75 - 1.375, density);
        assert_eq!(event, None);
        let (event, _) = touch.on_motion(AMOTION_ACTION_MOVE, 0, 100.0, 946.375 - 1.375, density);
        assert!(matches!(event, Some(Event::Scroll { delta: 1, .. })));

        // Levantar tras arrastrar: sin PointerUp (nunca click).
        let (event, handled) = touch.on_motion(AMOTION_ACTION_UP, 0, 100.0, 940.0, density);
        assert_eq!(event, None);
        assert!(handled);
        assert_eq!(touch.active_pointer(), None);
    }

    #[test]
    fn reset_discards_gesture_without_up() {
        let mut touch = TouchTranslator::new();
        let _ = touch.on_motion(AMOTION_ACTION_DOWN, 3, 100.0, 100.0, 2.0);
        assert_eq!(touch.active_pointer(), Some(3));
        touch.reset();
        assert_eq!(touch.active_pointer(), None);
        // El UP posterior a la suspensión no revive la pulsación.
        let (event, handled) = touch.on_motion(AMOTION_ACTION_UP, 3, 100.0, 100.0, 2.0);
        assert_eq!(event, None);
        assert!(!handled);
    }

    #[test]
    fn cancel_and_invalid_coordinates() {
        let mut touch = TouchTranslator::new();
        let (event, handled) = touch.on_motion(AMOTION_ACTION_CANCEL, 0, 0.0, 0.0, 1.0);
        assert_eq!(event, None);
        assert!(!handled);

        let (event, _) = touch.on_motion(AMOTION_ACTION_DOWN, 0, f32::NAN, f32::NAN, 2.75);
        assert_eq!(
            event,
            Some(Event::PointerDown {
                button: PointerButton::Primary,
                x: usize::MAX,
                y: usize::MAX
            })
        );
        let (event, handled) = touch.on_motion(AMOTION_ACTION_CANCEL, 0, 0.0, 0.0, 2.75);
        assert_eq!(event, Some(Event::PointerCancel));
        assert!(handled);
        assert_eq!(touch.active_pointer(), None);
    }
}
