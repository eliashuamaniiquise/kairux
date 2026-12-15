//! DataTable (M07.4): a responsive data grid over the
//! existing `VirtualList` (the authoritative row
//! virtualization). Column widths resolve once per build
//! from the available constraints, so header and rows
//! always align; when fixed-plus-minimum widths cannot fit
//! and a horizontal scroll identity is supplied, the whole
//! table scrolls horizontally inside the existing scroll
//! machinery instead of clipping. Row selection follows
//! the Select pattern: sequential button ids from
//! `first_row_button_id`, internal state by table key, and
//! clicks activate the row id for application handling.

use std::sync::Arc;

use super::modifiers::{ViewModifiers, box_modifiers};
use super::state::{BuildContext, StatefulWidget};
use super::style::{ComponentVariant, ControlState};
use super::{Button, Column, EmptyState, Row, Surface, Text, VirtualList, Widget, WidgetKey};
use crate::TextAlign;
use crate::{ButtonId, ScrollId, View};

/// Minimum width of a flexible column when the table must
/// scroll horizontally.
const FLEX_MIN_WIDTH: usize = 120;

/// One table column: fixed logical width, or an equal
/// flex share of the remaining width.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataColumn {
    pub label: String,
    pub width: Option<usize>,
    pub align: TextAlign,
}

impl DataColumn {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            width: None,
            align: TextAlign::Start,
        }
    }

    /// Fixed logical-pixel width.
    pub fn width(mut self, pixels: usize) -> Self {
        self.width = Some(pixels.max(1));
        self
    }

    pub fn align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }
}

/// Local selection state of a `DataTable`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DataTableState {
    selected: Option<usize>,
}

impl DataTableState {
    pub fn selected(&self) -> Option<usize> {
        self.selected
    }
}

/// Virtualized table. Rows are positional (the application
/// supplies them in order each build); row identity for
/// retention is the index, matching `VirtualList` without
/// an item-key function.
pub struct DataTable {
    key: WidgetKey,
    scroll_id: ScrollId,
    h_scroll_id: Option<ScrollId>,
    columns: Vec<DataColumn>,
    rows: Arc<Vec<Vec<String>>>,
    row_height: usize,
    height: Option<usize>,
    initial: Option<usize>,
    controlled: Option<Option<usize>>,
    first_row_button_id: Option<ButtonId>,
    enabled: bool,
    header: bool,
    empty_message: String,
    theme_override: Option<crate::MaterialTheme>,
    modifiers: ViewModifiers,
}

impl DataTable {
    pub fn new(key: WidgetKey, scroll_id: ScrollId) -> Self {
        Self {
            key,
            scroll_id,
            h_scroll_id: None,
            columns: Vec::new(),
            rows: Arc::new(Vec::new()),
            row_height: 48,
            height: None,
            initial: None,
            controlled: None,
            first_row_button_id: None,
            enabled: true,
            header: true,
            empty_message: "No data".to_string(),
            theme_override: None,
            modifiers: ViewModifiers::default(),
        }
    }

    pub fn columns(mut self, columns: Vec<DataColumn>) -> Self {
        self.columns = columns;
        self
    }

    pub fn column(mut self, column: DataColumn) -> Self {
        self.columns.push(column);
        self
    }

    pub fn rows(mut self, rows: Vec<Vec<String>>) -> Self {
        self.rows = Arc::new(rows);
        self
    }

    pub fn row_height(mut self, pixels: usize) -> Self {
        self.row_height = pixels.max(1);
        self
    }

    /// Explicit viewport height in logical px. Without it
    /// the list flexes to its allotment, so the visible
    /// row count follows the available height (rotation
    /// and resizing included).
    pub fn height(mut self, pixels: usize) -> Self {
        self.height = Some(pixels.max(1));
        self
    }

    /// Horizontal scroll identity, used only when the
    /// columns cannot fit the available width.
    pub fn horizontal_scroll(mut self, scroll_id: ScrollId) -> Self {
        self.h_scroll_id = Some(scroll_id);
        self
    }

    pub fn initial(mut self, index: usize) -> Self {
        self.initial = Some(index);
        self
    }

    /// Controlled selection (always wins for display).
    pub fn value(mut self, index: Option<usize>) -> Self {
        self.controlled = Some(index);
        self
    }

    /// Enables row selection; row `i` activates
    /// `ButtonId(first.0 + i)`.
    pub fn selectable(mut self, first_row_button_id: ButtonId) -> Self {
        self.first_row_button_id = Some(first_row_button_id);
        self
    }

    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn header(mut self, header: bool) -> Self {
        self.header = header;
        self
    }

    pub fn empty_message(mut self, message: impl Into<String>) -> Self {
        self.empty_message = message.into();
        self
    }

    pub fn themed_with(mut self, theme: &crate::MaterialTheme) -> Self {
        self.theme_override = Some(theme.clone());
        self
    }

    box_modifiers!();

    /// Resolved column widths for the available width:
    /// fixed widths verbatim, flex columns share the rest
    /// (or their minimum when horizontal scrolling kicks
    /// in). One resolution feeds header and every row, so
    /// alignment cannot drift.
    fn resolve_widths(&self, available: usize) -> (Vec<usize>, bool) {
        let fixed_sum: usize = self.columns.iter().filter_map(|c| c.width).sum();
        let flex_count = self.columns.iter().filter(|c| c.width.is_none()).count();
        let needs_scroll = flex_count > 0
            && self.h_scroll_id.is_some()
            && fixed_sum + flex_count * FLEX_MIN_WIDTH > available;
        let flex_width = if needs_scroll || flex_count == 0 {
            FLEX_MIN_WIDTH
        } else {
            (available.saturating_sub(fixed_sum) / flex_count).max(1)
        };
        let widths = self
            .columns
            .iter()
            .map(|c| c.width.unwrap_or(flex_width))
            .collect();
        (widths, needs_scroll)
    }

    pub fn build(self, ctx: &mut BuildContext) -> View {
        let key = self.key.clone();
        let initial = self.initial;
        let theme = self
            .theme_override
            .clone()
            .unwrap_or_else(|| ctx.theme().clone());

        let state_selected = {
            let state = ctx.state::<DataTableState>(&key, || DataTableState {
                selected: initial,
            });
            state.selected
        };
        let shown_selected = match self.controlled {
            Some(controlled) => controlled,
            None => state_selected,
        };

        let available = ctx
            .viewport_constraints()
            .max_width
            .unwrap_or_else(|| ctx.viewport().available_width() as usize);
        let (widths, h_scroll) = self.resolve_widths(available.max(1));
        let total_width: usize = widths.iter().sum();

        let mut column = Column::new().spacing(0).stretch();
        if self.header && !self.columns.is_empty() {
            let mut header_row = Row::new()
                .spacing(0)
                .cross_alignment(crate::CrossAxisAlignment::Center);
            for (index, column_def) in self.columns.iter().enumerate() {
                header_row = header_row.child(cell(
                    &widths[index],
                    Text::new(column_def.label.clone())
                        .align(column_def.align)
                        .style(theme.typography.label)
                        .color(theme.colors.on_secondary_container)
                        .build(),
                ));
            }
            let header = Surface::new()
                .color(theme.colors.secondary_container)
                .child(header_row.build())
                .build();
            column = column.child(header);
        }

        if self.rows.is_empty() {
            column = column.child(
                EmptyState::new(self.empty_message.clone())
                    .themed_with(&theme)
                    .build_with_context(ctx),
            );
        } else {
            let rows = self.rows.clone();
            let aligns: Vec<TextAlign> = self.columns.iter().map(|c| c.align).collect();
            let widths_arc = Arc::new(widths.clone());
            let row_theme = theme.clone();
            let first_id = self.first_row_button_id;
            let enabled = self.enabled;
            let table_key = key.clone();
            let row_height = self.row_height;
            // The inner list claims its own derived key: the
            // table key belongs to DataTableState, and two
            // claims on one key in a pass are a build error.
            let list_key = WidgetKey::new(
                key.scope().to_string(),
                format!("{}#list", key.name()),
            );
            let mut list = VirtualList::new(list_key, self.scroll_id)
                .item_count(rows.len())
                .item_height(row_height)
                .item_builder(move |index, ctx| {
                    let row_data = &rows[index];
                    let mut cells = Row::new()
                        .spacing(0)
                        .cross_alignment(crate::CrossAxisAlignment::Center);
                    for (col, &w) in widths_arc.iter().enumerate() {
                        let text = row_data.get(col).map(String::as_str).unwrap_or("");
                        let is_selected = shown_selected == Some(index);
                        cells = cells.child(cell(
                            &w,
                            Text::new(text.to_string())
                                .align(aligns[col])
                                .style(row_theme.typography.body)
                                .color(if is_selected {
                                    row_theme.colors.on_secondary_container
                                } else {
                                    row_theme.colors.on_surface
                                })
                                .build(),
                        ));
                    }
                    let row_view = cells.build();
                    match first_id {
                        Some(first) if enabled => {
                            let row_id = ButtonId(first.0 + index as u64);
                            let value = index;
                            let bind_key = table_key.clone();
                            ctx.bind_button(
                                row_id,
                                bind_key,
                                move |state: &mut DataTableState| {
                                    if state.selected == Some(value) {
                                        false
                                    } else {
                                        state.selected = Some(value);
                                        true
                                    }
                                },
                            );
                            let state = ControlState {
                                enabled,
                                selected: shown_selected == Some(index),
                                ..ControlState::default()
                            };
                            Button::new("")
                                .id(row_id)
                                .child(row_view)
                                .variant_with_theme(
                                    &row_theme,
                                    if state.selected {
                                        ComponentVariant::Secondary
                                    } else {
                                        ComponentVariant::Ghost
                                    },
                                )
                                .state(state)
                                .padding(0)
                                .build_with_context(ctx)
                        }
                        _ => row_view,
                    }
                });
            list = match self.height {
                Some(height) => list.height(height),
                None => list.flex(1),
            };
            column = column.child(list.build(ctx));
        }

        let table = column.build();
        let table = if h_scroll {
            let id = self.h_scroll_id.expect("scroll mode implies an id");
            let inner = super::SizedBox::new().width(total_width).child(table).build();
            crate::horizontal_scroll(id, inner)
        } else {
            table
        };
        self.modifiers.apply(table)
    }
}

impl StatefulWidget for DataTable {
    type State = DataTableState;

    fn key(&self) -> &WidgetKey {
        &self.key
    }

    fn initial_state(&self) -> DataTableState {
        DataTableState {
            selected: self.initial,
        }
    }

    fn build(self, ctx: &mut BuildContext) -> View {
        DataTable::build(self, ctx)
    }
}

impl Widget for DataTable {
    fn build(self) -> View {
        let mut store = super::state::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        DataTable::build(self, &mut ctx)
    }

    fn build_with_context(self, ctx: &mut BuildContext) -> View {
        DataTable::build(self, ctx)
    }
}

/// One fixed-width cell with uniform inner padding.
fn cell(width: &usize, content: View) -> View {
    super::SizedBox::new()
        .width(*width)
        .padding(8)
        .child(content)
        .build()
}
