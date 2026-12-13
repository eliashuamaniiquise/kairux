//! Accessibility semantics (Phase 07G; moved to `core`
//! in Phase M01, ARQ-03): a platform-independent
//! descriptor attached to `View` nodes, collected by the
//! compositor into a `SemanticsNode` tree with logical
//! bounds, and executed through
//! `Runtime::perform_semantics_action` using the very
//! same interaction paths as pointer/keyboard input.
//!
//! This internal tree is not, by itself, TalkBack or
//! AT-SPI support: host bridges consume it (see the
//! phase docs for the per-platform contract).

use super::view::{ButtonId, WidgetKey};

/// Stable identity of a semantics node within a build,
/// derived deterministically (FNV-1a) from the widget
/// key when present, else from role+label+ordinal, so
/// the same tree shape yields the same ids across
/// rebuilds and processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SemanticsId(pub u64);

fn fnv1a(bytes: impl Iterator<Item = u8>, seed: u64) -> u64 {
    let mut hash = seed;
    for byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

/// Computes the stable id for a node being collected.
pub(crate) fn semantics_id(
    key: Option<&WidgetKey>,
    role: AccessibilityRole,
    label: Option<&str>,
    ordinal: usize,
) -> SemanticsId {
    let role_tag = role as u64;
    let id = if let Some(key) = key {
        let mut hash = fnv1a(key.scope().bytes(), 0xcbf2_9ce4_8422_2325);
        hash = fnv1a(key.name().bytes(), hash ^ 0x9e37_79b9_7f4a_7c15);
        hash ^= role_tag.wrapping_mul(0x100_0000_01b3);
        SemanticsId(hash)
    } else {
        let mut hash = fnv1a(label.unwrap_or_default().bytes(), 0xcbf2_9ce4_8422_2325);
        hash ^= role_tag.wrapping_mul(0x100_0000_01b3);
        hash ^= (ordinal as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        SemanticsId(hash)
    };
    // Zero is reserved as "no id" for convenience.
    if id.0 == 0 { SemanticsId(1) } else { id }
}

/// Semantic role of a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AccessibilityRole {
    Generic,
    Button,
    Text,
    Heading,
    TextField,
    Checkbox,
    Switch,
    Slider,
    List,
    ListItem,
    Image,
    Dialog,
}

/// Observable value of a node.
#[derive(Debug, Clone, PartialEq)]
pub enum SemanticsValue {
    Text(String),
    Number(f64),
    Bool(bool),
}

/// Supported actions bitset for a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SemanticsActions(pub u32);

impl SemanticsActions {
    pub const ACTIVATE: SemanticsActions = SemanticsActions(1 << 0);
    pub const FOCUS: SemanticsActions = SemanticsActions(1 << 1);
    pub const TOGGLE: SemanticsActions = SemanticsActions(1 << 2);
    pub const SET_VALUE: SemanticsActions = SemanticsActions(1 << 3);
    pub const INCREMENT: SemanticsActions = SemanticsActions(1 << 4);
    pub const DECREMENT: SemanticsActions = SemanticsActions(1 << 5);
    pub const SCROLL_TO: SemanticsActions = SemanticsActions(1 << 6);

    pub const fn none() -> Self {
        SemanticsActions(0)
    }

    pub const fn union(self, other: SemanticsActions) -> Self {
        SemanticsActions(self.0 | other.0)
    }

    pub const fn contains(self, action: SemanticsActions) -> bool {
        self.0 & action.0 == action.0 && action.0 != 0
    }

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

/// Descriptor attached to a `View` (Phase 07G). Widgets
/// set sensible defaults from their builders; custom
/// widgets (including `CustomPaint` content) can attach
/// one with `View::semantics` or their own builders.
/// Nodes without a descriptor are not collected, so
/// decorative content stays out of the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct SemanticsDesc {
    pub role: AccessibilityRole,
    pub label: Option<String>,
    pub description: Option<String>,
    pub value: Option<SemanticsValue>,
    pub enabled: bool,
    pub checked: Option<bool>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub actions: SemanticsActions,
    /// Owning widget identity when the node belongs to a
    /// stateful/focusable widget (focus + value actions).
    pub widget_key: Option<WidgetKey>,
}

impl Default for SemanticsDesc {
    fn default() -> Self {
        Self {
            role: AccessibilityRole::Generic,
            label: None,
            description: None,
            value: None,
            enabled: true,
            checked: None,
            selected: None,
            expanded: None,
            actions: SemanticsActions::none(),
            widget_key: None,
        }
    }
}

impl SemanticsDesc {
    pub fn new(role: AccessibilityRole) -> Self {
        Self {
            role,
            ..Self::default()
        }
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Sets the label only when non-empty (widget label
    /// fields that may be unset).
    pub fn label_opt(mut self, label: String) -> Self {
        if !label.is_empty() {
            self.label = Some(label);
        }
        self
    }

    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn value(mut self, value: SemanticsValue) -> Self {
        self.value = Some(value);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }

    pub fn actions(mut self, actions: SemanticsActions) -> Self {
        self.actions = self.actions.union(actions);
        self
    }

    pub fn widget_key(mut self, key: WidgetKey) -> Self {
        self.widget_key = Some(key);
        self
    }
}

/// One node of the collected semantics tree (Phase
/// 07G): descriptor data plus the logical bounds and
/// button identity recorded by the compositor.
#[derive(Debug, Clone, PartialEq)]
pub struct SemanticsNode {
    pub id: SemanticsId,
    pub role: AccessibilityRole,
    pub label: Option<String>,
    pub description: Option<String>,
    pub value: Option<SemanticsValue>,
    /// `(x, y, width, height)` in logical px.
    pub bounds: (f32, f32, f32, f32),
    pub button_id: Option<ButtonId>,
    pub widget_key: Option<WidgetKey>,
    pub enabled: bool,
    pub checked: Option<bool>,
    pub selected: Option<bool>,
    pub expanded: Option<bool>,
    pub actions: SemanticsActions,
}

/// An accessibility action request (Phase 07G).
#[derive(Debug, Clone, PartialEq)]
pub enum SemanticsAction {
    /// Activate the control (same path as a click).
    Activate,
    /// Move logical focus to the control.
    Focus,
    /// Toggle a toggle control (same path as a click).
    Toggle,
    /// Set the node's value (slider/text field setters).
    SetValue(SemanticsValue),
    Increment,
    Decrement,
    /// Scroll the node into view. Present in the
    /// vocabulary; the Runtime currently reports it as
    /// unsupported (returns `false`) rather than faking a
    /// scroll with unrelated deltas.
    ScrollTo,
}

impl SemanticsAction {
    pub(crate) const fn flag(&self) -> SemanticsActions {
        match self {
            SemanticsAction::Activate => SemanticsActions::ACTIVATE,
            SemanticsAction::Focus => SemanticsActions::FOCUS,
            SemanticsAction::Toggle => SemanticsActions::TOGGLE,
            SemanticsAction::SetValue(_) => SemanticsActions::SET_VALUE,
            SemanticsAction::Increment => SemanticsActions::INCREMENT,
            SemanticsAction::Decrement => SemanticsActions::DECREMENT,
            SemanticsAction::ScrollTo => SemanticsActions::SCROLL_TO,
        }
    }
}

/// Value-action call delivered to a widget's registered
/// semantics handler (Phase 07G).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SemanticsActionCall {
    Increment,
    Decrement,
    SetValue(SemanticsValue),
}
