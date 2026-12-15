//! M07.4 DataTable: virtualization over VirtualList,
//! selection, scroll validity and identity preservation
//! across viewport resizes (portrait <-> landscape).

use kairux::app::{AppConfig, Application};
use kairux::material::MaterialTheme;
use kairux::runtime::{Event, Runtime};
use kairux::widgets::{
    BuildContext, Column, DataColumn, DataTable, DataTableState, WidgetKey,
};
use kairux::{ButtonId, ScrollId, View};

struct TableApp;

fn table_key() -> WidgetKey {
    WidgetKey::new("table-test", "table")
}

impl Application for TableApp {
    fn build(&self, theme: &MaterialTheme) -> View {
        let mut store = kairux::widgets::StateStore::default();
        let mut ctx = BuildContext::new(&mut store);
        self.build_with_context(theme, &mut ctx)
    }

    fn build_with_context(&self, theme: &MaterialTheme, ctx: &mut BuildContext) -> View {
        ctx.set_theme(theme.clone());
        let rows: Vec<Vec<String>> = (0..1000)
            .map(|i| vec![format!("Row {i}"), format!("{}", i % 7)])
            .collect();
        Column::new()
            .spacing(0)
            .stretch()
            .child(
                DataTable::new(table_key(), ScrollId(1))
                    .columns(vec![
                        DataColumn::new("Name"),
                        DataColumn::new("Mod").width(90),
                    ])
                    .rows(rows)
                    .selectable(ButtonId(100))
                    .horizontal_scroll(ScrollId(2))
                    .themed_with(theme)
                    .flex(1)
                    .build(ctx),
            )
            .build()
    }
}

fn config(width: usize, height: usize) -> AppConfig {
    format!("width = {width}\nheight = {height}\ntheme = light\nfont = roboto\nbackend = cpu")
        .parse()
        .unwrap()
}

fn row_labels(rt: &Runtime<TableApp>) -> Vec<(usize, f32)> {
    let mut rows: Vec<(usize, f32)> = rt
        .semantics_tree()
        .iter()
        .filter_map(|node| {
            let label = node.label.as_deref()?;
            let index: usize = label.strip_prefix("Row ")?.parse().ok()?;
            Some((index, node.bounds.0))
        })
        .collect();
    rows.sort_by_key(|row| row.0);
    rows
}

fn tap_node(rt: &mut Runtime<TableApp>, label: &str) {
    let node = rt
        .semantics_tree()
        .iter()
        .find(|node| node.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("missing {label}"))
        .clone();
    let (x, y, w, h) = node.bounds;
    let (cx, cy) = ((x + w / 2.0) as usize, (y + h / 2.0) as usize);
    assert!(rt.pointer_down(cx, cy), "press hits {label}");
    rt.pointer_up(cx, cy);
    rt.flush().unwrap();
    rt.render().unwrap();
}

#[test]
fn table_virtualizes_and_selects() {
    let mut rt = Runtime::new(config(480, 800), TableApp).unwrap();
    let rows = row_labels(&rt);
    assert!(
        rows.len() < 60,
        "only a window of rows is built, got {}",
        rows.len()
    );
    assert_eq!(rows.first().map(|r| r.0), Some(0));

    tap_node(&mut rt, "Row 3");
    let selected = rt
        .widget_state::<DataTableState>(&table_key())
        .expect("table state")
        .selected();
    assert_eq!(selected, Some(3));
}

#[test]
fn table_scrolls_and_survives_resize() {
    let mut rt = Runtime::new(config(480, 800), TableApp).unwrap();
    tap_node(&mut rt, "Row 2");

    // Scroll down inside the table (positive delta
    // advances the scroll offset).
    rt.dispatch(Event::Scroll {
        x: 240,
        y: 400,
        delta: 600,
        horizontal_delta: 0,
    })
    .unwrap();
    rt.flush().unwrap();
    rt.render().unwrap();
    let rows = row_labels(&rt);
    assert!(!rows.is_empty(), "rows visible after scroll");
    assert!(
        rows.first().map(|r| r.0).unwrap_or(0) > 2,
        "window advanced after scroll: first={:?}",
        rows.first()
    );

    // Rotate: viewport swaps, selection and a valid window
    // survive (no blank/stale rows).
    rt.dispatch(Event::Resize {
        width: 840,
        height: 360,
        density: 2.75,
    })
    .unwrap();
    rt.render().unwrap();
    let rows = row_labels(&rt);
    assert!(!rows.is_empty(), "rows visible after resize to landscape");
    assert_eq!(
        rt.widget_state::<DataTableState>(&table_key())
            .expect("table state")
            .selected(),
        Some(2),
        "selection survives resize"
    );

    // Header alignment: the header label and the first
    // column cells share the same left edge.
    let header = rt
        .semantics_tree()
        .iter()
        .find(|node| node.label.as_deref() == Some("Name"))
        .expect("header node");
    let (first_index, first_x) = *rows.first().expect("a row");
    assert!(
        (header.bounds.0 - first_x).abs() < 2.0,
        "header x {} aligns with row {first_index} cell x {first_x}",
        header.bounds.0
    );

    // Back to portrait: still consistent.
    rt.dispatch(Event::Resize {
        width: 480,
        height: 800,
        density: 2.75,
    })
    .unwrap();
    rt.render().unwrap();
    assert!(!row_labels(&rt).is_empty());
    assert_eq!(
        rt.widget_state::<DataTableState>(&table_key())
            .expect("table state")
            .selected(),
        Some(2)
    );
}
