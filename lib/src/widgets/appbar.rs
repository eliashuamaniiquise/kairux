use super::modifiers::{ViewModifiers, box_modifiers};
use super::{Align, Expanded, Row, SizedBox, Widget};
use crate::{VerticalAlignment, View};

/// Top bar with optional slots: `leading`, `title`
/// (expanded, pushes the rest to the right), and `trailing`
/// (normally a `Row` of actions with real `Button`s).
/// It has no identity of its own: interaction lives in the
/// action buttons. It does not compute insets: the host
/// defines the safe area and the bar is drawn inside it.
pub struct AppBar {
    leading: Option<View>,
    title: Option<View>,
    trailing: Option<View>,
    height: Option<usize>,
    modifiers: ViewModifiers,
}

impl Default for AppBar {
    fn default() -> Self {
        Self::new()
    }
}

impl AppBar {
    pub fn new() -> Self {
        Self {
            leading: None,
            title: None,
            trailing: None,
            height: None,
            modifiers: ViewModifiers::default(),
        }
    }

    pub fn leading(mut self, leading: impl Widget) -> Self {
        self.leading = Some(leading.build());
        self
    }

    pub fn title(mut self, title: impl Widget) -> Self {
        self.title = Some(title.build());
        self
    }

    pub fn trailing(mut self, trailing: impl Widget) -> Self {
        self.trailing = Some(trailing.build());
        self
    }

    /// Fixed height of the bar; the content is centered vertically.
    pub fn height(mut self, height: usize) -> Self {
        self.height = Some(height);
        self
    }

    box_modifiers!();

    pub fn build(self) -> View {
        let mut row = Row::new()
            .spacing(12)
            .cross_alignment(crate::CrossAxisAlignment::Center);
        if let Some(leading) = self.leading {
            row = row.child(leading);
        }
        match self.title {
            Some(title) => row = row.child(Expanded::new(title)),
            None => {
                if self.trailing.is_some() {
                    // Without a title, a flexible spacer separates the ends.
                    row = row.child(super::Spacer::new());
                }
            }
        }
        if let Some(trailing) = self.trailing {
            row = row.child(trailing);
        }
        let bar = row.build();
        let bar = match self.height {
            Some(height) => SizedBox::new()
                .height(height)
                .child(Align::new(bar).vertical(VerticalAlignment::Center))
                .build(),
            None => bar,
        };
        self.modifiers.apply(bar)
    }
}

impl Widget for AppBar {
    fn build(self) -> View {
        AppBar::build(self)
    }
}
