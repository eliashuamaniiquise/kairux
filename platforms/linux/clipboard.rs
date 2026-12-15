//! X11 CLIPBOARD selection provider (M10.2).
//!
//! Implements the existing `ClipboardService` contract over
//! the X11 selection protocol: this client owns CLIPBOARD
//! after `set_text` and answers `SelectionRequest` events in
//! the host loop (TARGETS, UTF8_STRING, and the STRING
//! Latin-1 fallback). `get_text` converts through
//! UTF8_STRING (STRING on refusal) under a bounded wait;
//! events arriving during the wait are stashed and replayed
//! by the host loop in order. PRIMARY is not implemented
//! (no application contract requires it). INCR transfers
//! are unsupported explicitly: payloads are bounded by
//! `MAX_PASTE_BYTES` on both sides and oversized content is
//! refused, never partially inserted.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::wait_for_x_input;
use super::x11::*;
use crate::editing::{Clipboard, MAX_PASTE_BYTES};

/// Conversion wait bound for `get_text` (paste path only).
const CONVERT_TIMEOUT: Duration = Duration::from_millis(250);
/// Upper bound for events stashed during a conversion wait.
const MAX_PENDING_EVENTS: usize = 256;

#[derive(Clone, Copy)]
pub(super) struct Atoms {
    clipboard: Atom,
    utf8_string: Atom,
    targets: Atom,
    property: Atom,
}

pub(super) struct X11Clipboard {
    display: *mut Display,
    window: Window,
    atoms: Atoms,
    owned: Mutex<Option<String>>,
    pending: Mutex<VecDeque<XEvent>>,
}

// SAFETY: all Xlib calls through this provider happen on the
// host event-loop thread (editing commands dispatch there;
// selection requests are served from the loop). The mutexes
// make the shared state itself thread-safe; the raw display
// handle is never touched from a second thread by contract.
unsafe impl Send for X11Clipboard {}
unsafe impl Sync for X11Clipboard {}

pub(super) enum ServeAction {
    Refuse,
    // (property atom to write, type atom, format-32 atom list)
    Targets(Atom, Vec<Atom>),
    Data {
        property: Atom,
        type_atom: Atom,
        bytes: Vec<u8>,
    },
}

/// Pure serving decision for a SelectionRequest, separated
/// from X calls so the protocol choices are unit-testable.
pub(super) fn serve_decision(
    is_clipboard: bool,
    target: Atom,
    property: Atom,
    owned: Option<&str>,
    atoms: &Atoms,
) -> ServeAction {
    if !is_clipboard {
        return ServeAction::Refuse;
    }
    if target == atoms.targets {
        // ICCCM: a None property on TARGETS is answered in a
        // property of type TARGETS itself.
        let property = if property == 0 {
            atoms.targets
        } else {
            property
        };
        return ServeAction::Targets(property, vec![atoms.targets, atoms.utf8_string, XA_STRING]);
    }
    if property == 0 {
        return ServeAction::Refuse;
    }
    let Some(text) = owned else {
        return ServeAction::Refuse;
    };
    if target == atoms.utf8_string {
        ServeAction::Data {
            property,
            type_atom: atoms.utf8_string,
            bytes: text.as_bytes().to_vec(),
        }
    } else if target == XA_STRING {
        ServeAction::Data {
            property,
            type_atom: XA_STRING,
            bytes: latin1_bytes(text),
        }
    } else {
        ServeAction::Refuse
    }
}

pub(super) fn latin1_bytes(text: &str) -> Vec<u8> {
    text.chars()
        .map(|c| if (c as u32) <= 0xFF { c as u8 } else { b'?' })
        .collect()
}

fn latin1_string(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| b as char).collect()
}

fn truncate_char_boundary(text: &str, max: usize) -> &str {
    if text.len() <= max {
        return text;
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

enum ConvertResult {
    Data(Vec<u8>),
    Refused,
    Unavailable,
}

impl X11Clipboard {
    pub(super) fn new(display: *mut Display, window: Window) -> Self {
        // SAFETY: display/window are the live host connection
        // and window, owned by `run` for its whole lifetime.
        let atoms = unsafe {
            Atoms {
                clipboard: XInternAtom(display, c"CLIPBOARD".as_ptr(), 0),
                utf8_string: XInternAtom(display, c"UTF8_STRING".as_ptr(), 0),
                targets: XInternAtom(display, c"TARGETS".as_ptr(), 0),
                property: XInternAtom(display, c"KAIRUX_CLIPBOARD".as_ptr(), 0),
            }
        };
        Self {
            display,
            window,
            atoms,
            owned: Mutex::new(None),
            pending: Mutex::new(VecDeque::new()),
        }
    }

    pub(super) fn take_pending(&self) -> Option<XEvent> {
        self.pending
            .lock()
            .ok()
            .and_then(|mut queue| queue.pop_front())
    }

    fn stash(&self, event: XEvent) {
        if let Ok(mut queue) = self.pending.lock() {
            if queue.len() >= MAX_PENDING_EVENTS {
                queue.pop_front();
            }
            queue.push_back(event);
        }
    }

    pub(super) fn handle_selection_clear(&self) {
        if let Ok(mut owned) = self.owned.lock() {
            *owned = None;
        }
    }

    pub(super) fn discard_conversion_property(&self) {
        // SAFETY: display/window outlive the provider (host owns both).
        unsafe {
            XDeleteProperty(self.display, self.window, self.atoms.property);
            XFlush(self.display);
        }
    }

    pub(super) fn handle_selection_request(&self, request: SelectionRequestEvent) {
        let owned = self.owned.lock().ok().and_then(|text| text.clone());
        let action = serve_decision(
            request.selection == self.atoms.clipboard,
            request.target,
            request.property,
            owned.as_deref(),
            &self.atoms,
        );
        // SAFETY: loop-thread X calls on the live connection.
        unsafe {
            let written_property = match &action {
                ServeAction::Refuse => 0,
                ServeAction::Targets(property, atoms) => {
                    XChangeProperty(
                        self.display,
                        request.requestor,
                        *property,
                        XA_ATOM,
                        32,
                        PROP_MODE_REPLACE,
                        atoms.as_ptr() as *const u8,
                        atoms.len() as c_int,
                    );
                    *property
                }
                ServeAction::Data {
                    property,
                    type_atom,
                    bytes,
                } => {
                    XChangeProperty(
                        self.display,
                        request.requestor,
                        *property,
                        *type_atom,
                        8,
                        PROP_MODE_REPLACE,
                        bytes.as_ptr(),
                        bytes.len() as c_int,
                    );
                    *property
                }
            };
            let mut notify = XEvent { pad: [0; 24] };
            notify.selection = SelectionEvent {
                kind: SELECTION_NOTIFY,
                serial: 0,
                send_event: 1,
                display: self.display,
                requestor: request.requestor,
                selection: request.selection,
                target: request.target,
                property: written_property,
                time: request.time,
            };
            XSendEvent(self.display, request.requestor, 0, 0, &mut notify);
            XFlush(self.display);
        }
    }

    fn convert(&self, target: Atom) -> ConvertResult {
        // SAFETY: loop-thread X calls on the live connection;
        // every pointer returned by XGetWindowProperty is
        // copied out and released with XFree exactly once.
        unsafe {
            XDeleteProperty(self.display, self.window, self.atoms.property);
            XConvertSelection(
                self.display,
                self.atoms.clipboard,
                target,
                self.atoms.property,
                self.window,
                CURRENT_TIME,
            );
            XFlush(self.display);
            let deadline = Instant::now() + CONVERT_TIMEOUT;
            loop {
                if XPending(self.display) > 0 {
                    let mut event = XEvent { pad: [0; 24] };
                    XNextEvent(self.display, &mut event);
                    if event.kind != SELECTION_NOTIFY {
                        self.stash(event);
                        continue;
                    }
                    let notify = event.selection;
                    if notify.selection != self.atoms.clipboard || notify.target != target {
                        self.stash(event);
                        continue;
                    }
                    if notify.property == 0 {
                        return ConvertResult::Refused;
                    }
                    let mut actual_type: Atom = 0;
                    let mut actual_format: c_int = 0;
                    let mut nitems: c_ulong = 0;
                    let mut bytes_after: c_ulong = 0;
                    let mut prop_return: *mut u8 = ptr_null();
                    let length = (MAX_PASTE_BYTES / 4 + 16) as c_long;
                    let rc = XGetWindowProperty(
                        self.display,
                        self.window,
                        self.atoms.property,
                        0,
                        length,
                        1,
                        target,
                        &mut actual_type,
                        &mut actual_format,
                        &mut nitems,
                        &mut bytes_after,
                        &mut prop_return,
                    );
                    if rc != 0 {
                        return ConvertResult::Unavailable;
                    }
                    if actual_format != 8 {
                        if !prop_return.is_null() {
                            XFree(prop_return.cast());
                        }
                        XDeleteProperty(self.display, self.window, self.atoms.property);
                        return ConvertResult::Unavailable;
                    }
                    if bytes_after > 0 {
                        // Oversized payload: refuse explicitly
                        // instead of inserting a partial prefix.
                        if !prop_return.is_null() {
                            XFree(prop_return.cast());
                        }
                        XDeleteProperty(self.display, self.window, self.atoms.property);
                        return ConvertResult::Unavailable;
                    }
                    let bytes = if prop_return.is_null() {
                        Vec::new()
                    } else {
                        let slice = std::slice::from_raw_parts(prop_return, nitems as usize);
                        let copied = slice.to_vec();
                        XFree(prop_return.cast());
                        copied
                    };
                    XDeleteProperty(self.display, self.window, self.atoms.property);
                    let _ = actual_type;
                    return ConvertResult::Data(bytes);
                }
                if Instant::now() >= deadline {
                    return ConvertResult::Unavailable;
                }
                let _ = wait_for_x_input(self.display, Some(Duration::from_millis(5)), None);
            }
        }
    }
}

fn ptr_null() -> *mut u8 {
    std::ptr::null_mut()
}

impl Clipboard for X11Clipboard {
    fn set_text(&self, text: &str) {
        let bounded = truncate_char_boundary(text, MAX_PASTE_BYTES).to_string();
        if let Ok(mut owned) = self.owned.lock() {
            *owned = Some(bounded);
        }
        // SAFETY: loop-thread X calls on the live connection.
        unsafe {
            XSetSelectionOwner(
                self.display,
                self.atoms.clipboard,
                self.window,
                CURRENT_TIME,
            );
            XFlush(self.display);
        }
    }

    fn get_text(&self) -> Option<String> {
        match self.convert(self.atoms.utf8_string) {
            ConvertResult::Data(bytes) => {
                let text = String::from_utf8(bytes).ok()?;
                Some(truncate_char_boundary(&text, MAX_PASTE_BYTES).to_string())
            }
            ConvertResult::Refused => match self.convert(XA_STRING) {
                ConvertResult::Data(bytes) => {
                    let text = latin1_string(&bytes);
                    Some(truncate_char_boundary(&text, MAX_PASTE_BYTES).to_string())
                }
                _ => None,
            },
            ConvertResult::Unavailable => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atoms() -> Atoms {
        Atoms {
            clipboard: 100,
            utf8_string: 101,
            targets: 102,
            property: 103,
        }
    }

    #[test]
    fn serve_targets_and_text() {
        let atoms = atoms();
        match serve_decision(true, atoms.targets, 50, Some("héllo"), &atoms) {
            ServeAction::Targets(property, list) => {
                assert_eq!(property, 50);
                assert_eq!(list, vec![atoms.targets, atoms.utf8_string, XA_STRING]);
            }
            _ => panic!("TARGETS must be served"),
        }
        // None property on TARGETS answers in the TARGETS type.
        match serve_decision(true, atoms.targets, 0, None, &atoms) {
            ServeAction::Targets(property, _) => assert_eq!(property, atoms.targets),
            _ => panic!("TARGETS with None property must be served"),
        }
        match serve_decision(true, atoms.utf8_string, 50, Some("héllo 🌍"), &atoms) {
            ServeAction::Data { bytes, .. } => {
                assert_eq!(String::from_utf8(bytes).unwrap(), "héllo 🌍");
            }
            _ => panic!("UTF8_STRING must be served"),
        }
        match serve_decision(true, XA_STRING, 50, Some("héllo 🌍"), &atoms) {
            ServeAction::Data { bytes, .. } => {
                assert_eq!(bytes, b"h\xe9llo ?");
            }
            _ => panic!("STRING fallback must be served"),
        }
        assert!(matches!(
            serve_decision(true, atoms.utf8_string, 50, None, &atoms),
            ServeAction::Refuse
        ));
        assert!(matches!(
            serve_decision(false, atoms.utf8_string, 50, Some("x"), &atoms),
            ServeAction::Refuse
        ));
        assert!(matches!(
            serve_decision(true, atoms.utf8_string, 0, Some("x"), &atoms),
            ServeAction::Refuse
        ));
    }

    #[test]
    fn latin1_round_trip_and_boundaries() {
        assert_eq!(latin1_string(&latin1_bytes("héllo")), "héllo");
        assert_eq!(latin1_bytes("a€b"), b"a?b");
        assert_eq!(
            truncate_char_boundary("héllo", 2),
            "h",
            "never split a scalar"
        );
    }

    #[test]
    fn live_clipboard_round_trip() {
        // Dedicated serialized gate (distribution §5): the live
        // check talks to a shared X server, so it runs only when
        // explicitly requested (KAIRUX_LIVE_X11=1) against a
        // display without parallel test traffic. CI runs it as a
        // separate Xvfb step. Pure protocol logic is covered
        // above on every run.
        if std::env::var_os("KAIRUX_LIVE_X11").is_none() {
            eprintln!("SKIP live_clipboard_round_trip: set KAIRUX_LIVE_X11=1 (dedicated gate)");
            return;
        }
        if std::env::var_os("DISPLAY").is_none() {
            eprintln!("SKIP live_clipboard_round_trip: no DISPLAY");
            return;
        }
        use std::sync::atomic::{AtomicBool, Ordering};
        unsafe {
            // Mirror the host: Xlib threading must be enabled
            // before concurrent use from the pump thread.
            XInitThreads();
            let display_a = XOpenDisplay(ptr_null_const());
            if display_a.is_null() {
                eprintln!("SKIP live_clipboard_round_trip: cannot open display");
                return;
            }
            let display_b = XOpenDisplay(ptr_null_const());
            assert!(!display_b.is_null(), "second connection");
            let root_a = XRootWindow(display_a, XDefaultScreen(display_a));
            let root_b = XRootWindow(display_b, XDefaultScreen(display_b));
            let win_a = XCreateSimpleWindow(display_a, root_a, 0, 0, 10, 10, 0, 0, 0);
            let win_b = XCreateSimpleWindow(display_b, root_b, 0, 0, 10, 10, 0, 0, 0);
            let owner = std::sync::Arc::new(X11Clipboard::new(display_a, win_a));
            let requester = X11Clipboard::new(display_b, win_b);
            let stop = std::sync::Arc::new(AtomicBool::new(false));
            let display_a_addr = display_a as usize;
            let pump = {
                let owner = owner.clone();
                let stop = stop.clone();
                std::thread::spawn(move || {
                    let display_a = display_a_addr as *mut Display;
                    while !stop.load(Ordering::SeqCst) {
                        if XPending(display_a) > 0 {
                            let mut event = XEvent { pad: [0; 24] };
                            XNextEvent(display_a, &mut event);
                            match event.kind {
                                SELECTION_REQUEST => {
                                    let request = event.selection_request;
                                    owner.handle_selection_request(request);
                                }
                                SELECTION_CLEAR => owner.handle_selection_clear(),
                                _ => {}
                            }
                        } else {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                    }
                })
            };
            // Retry whole exchanges: on a shared X server another
            // client may take CLIPBOARD ownership between attempts
            // (SelectionClear), and under parallel test load the
            // pump thread can miss a conversion window. Re-setting
            // ownership per attempt makes recovery deterministic
            // rather than relying on the owner text surviving.
            let mut got = None;
            for _ in 0..60 {
                owner.set_text("héllo 🌍 clipboard");
                got = requester.get_text();
                if got.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            stop.store(true, Ordering::SeqCst);
            let _ = pump.join();
            assert_eq!(got.as_deref(), Some("héllo 🌍 clipboard"));
        }
    }

    fn ptr_null_const() -> *const c_char {
        std::ptr::null()
    }
}
