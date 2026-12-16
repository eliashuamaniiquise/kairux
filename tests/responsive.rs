//! KDX-R0 responsive contracts: container-relative
//! classification, adaptive grid reflow and resize
//! invalidation through the Runtime (headless CPU backend;
//! native visual acceptance lives in the Gallery lab).

use kairux::prelude::*;
use kairux::runtime::{Event, Runtime};
use kairux::widgets::{AdaptiveGrid, AspectRatio, Responsive};
use std::collections::HashSet;

fn config(width: usize, height: usize) -> AppConfig {
    format!("width = {width}\nheight = {height}\ntheme = light\nfont = roboto\nbackend = cpu")
        .parse()
        .unwrap()
}

fn label_bounds(rt: &Runtime<impl Application>, label: &str) -> (f32, f32, f32, f32) {
    let node = rt
        .semantics_tree()
        .iter()
        .find(|n| n.label.as_deref() == Some(label))
        .unwrap_or_else(|| panic!("missing label {label}"))
        .clone();
    node.bounds
}

fn has_label(rt: &Runtime<impl Application>, label: &str) -> bool {
    rt.semantics_tree()
        .iter()
        .any(|n| n.label.as_deref() == Some(label))
}

/// App whose sidebar is always 300 logical px wide, inside
/// an 800 px window: the Responsive switch inside must
/// classify by the sidebar, not by the window.
struct SidebarApp;

impl Application for SidebarApp {
    fn build(&self, _: &MaterialTheme) -> View {
        Column::new().build()
    }

    fn build_with_context(&self, _: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let responsive = Responsive::new(WidgetKey::new("test", "switch"))
            .compact(Text::new("small-box"))
            .expanded(Text::new("big-box"));
        Container::new()
            .width(300)
            .child_ctx(ctx, responsive)
            .build()
    }
}

#[test]
fn responsive_classifies_by_container_not_window() {
    let rt = Runtime::new(config(800, 600), SidebarApp).unwrap();
    assert!(
        has_label(&rt, "small-box"),
        "300px sidebar mounts the compact variant inside an 800px window"
    );
    assert!(!has_label(&rt, "big-box"));
}

struct GridApp;

impl Application for GridApp {
    fn build(&self, _: &MaterialTheme) -> View {
        Column::new().build()
    }

    fn build_with_context(&self, _: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let mut grid = AdaptiveGrid::new(WidgetKey::new("test", "grid"))
            .min_item_width(240)
            .spacing(16, 16)
            .max_columns(5);
        for i in 0..5 {
            grid = grid.child(Text::new(format!("cell-{i}")));
        }
        grid.build_with_context(ctx)
    }
}

fn distinct_row_ys(rt: &Runtime<impl Application>) -> HashSet<i32> {
    (0..5)
        .map(|i| label_bounds(rt, &format!("cell-{i}")).1 as i32)
        .collect()
}

#[test]
fn adaptive_grid_reflows_on_resize() {
    let mut rt = Runtime::new(config(800, 600), GridApp).unwrap();
    // (800 + 16) / (240 + 16) = 3 columns -> 2 distinct rows.
    assert_eq!(distinct_row_ys(&rt).len(), 2, "800px: 3+2 grid");
    let (_, y0, _, _) = label_bounds(&rt, "cell-0");
    assert_eq!(label_bounds(&rt, "cell-1").1, y0, "cell-1 shares row 0");
    assert_eq!(label_bounds(&rt, "cell-2").1, y0, "cell-2 shares row 0");
    assert_ne!(label_bounds(&rt, "cell-3").1, y0, "cell-3 wraps to row 1");

    // Shrink to 400px: (400 + 16) / 256 = 1 column -> 5 rows.
    rt.dispatch(Event::Resize {
        width: 400,
        height: 600,
        density: 1.0,
    })
    .unwrap();
    rt.render().unwrap();
    assert_eq!(distinct_row_ys(&rt).len(), 5, "400px: single column");

    // Grow back to 800px: state survives, grid reflows again.
    rt.dispatch(Event::Resize {
        width: 800,
        height: 600,
        density: 1.0,
    })
    .unwrap();
    rt.render().unwrap();
    assert_eq!(distinct_row_ys(&rt).len(), 2, "800px again: 3+2 grid");
}

struct AspectApp;

impl Application for AspectApp {
    fn build(&self, _: &MaterialTheme) -> View {
        Column::new().build()
    }

    fn build_with_context(&self, _: &MaterialTheme, ctx: &mut BuildContext) -> View {
        AspectRatio::new(WidgetKey::new("test", "aspect"), 2.0)
            .child(Text::new("boxed"))
            .build_with_context(ctx)
    }
}

/// Static app (no signals, no ticks) branching purely on
/// `ctx.viewport()`: a resize event alone must rebuild it
/// (KDX-R0.6; before the fix only a repaint of the stale
/// root happened unless virtual windows/overlays existed).
struct ViewportBranchApp;

impl Application for ViewportBranchApp {
    fn build(&self, _: &MaterialTheme) -> View {
        Column::new().build()
    }

    fn build_with_context(&self, _: &MaterialTheme, ctx: &mut BuildContext) -> View {
        let width = ctx.viewport().available_width();
        let label = if width < 600.0 {
            "narrow-view"
        } else {
            "wide-view"
        };
        Text::new(label).build()
    }
}

#[test]
fn static_viewport_branch_rebuilds_on_resize_event() {
    let mut rt = Runtime::new(config(800, 600), ViewportBranchApp).unwrap();
    assert!(has_label(&rt, "wide-view"));
    rt.dispatch(Event::Resize {
        width: 400,
        height: 600,
        density: 1.0,
    })
    .unwrap();
    rt.render().unwrap();
    assert!(
        has_label(&rt, "narrow-view"),
        "resize alone rebuilds a static viewport-branching app"
    );
    assert!(!has_label(&rt, "wide-view"));
}

#[test]
fn representative_sizes_classify_and_reflow_without_panic() {
    // KDX-R0 §29 focused matrix (headless; native visual
    // acceptance is the Gallery lab + NIVORA screenshots):
    // extreme landscape/portrait/square/short sizes must
    // classify and lay out without panicking, and the grid
    // must reflow continuously while sweeping sizes.
    let sizes = [
        (320, 568),
        (390, 844),
        (844, 390),
        (600, 600),
        (768, 1024),
        (1024, 768),
        (1280, 800),
        (1366, 768),
        (1920, 1080),
        (2560, 1080),
        (1200, 350),
        (350, 1200),
    ];
    let mut rt = Runtime::new(config(320, 568), GridApp).unwrap();
    for (width, height) in sizes {
        rt.dispatch(Event::Resize {
            width,
            height,
            density: 1.0,
        })
        .unwrap();
        rt.render().unwrap();
        for i in 0..5 {
            let (x, y, w, h) = label_bounds(&rt, &format!("cell-{i}"));
            assert!(
                x.is_finite() && y.is_finite() && w.is_finite() && h.is_finite(),
                "cell-{i} bounds finite at {width}x{height}"
            );
        }
        assert!(!distinct_row_ys(&rt).is_empty());
    }
    // Fractional densities at a phone size.
    for density in [1.25f32, 1.5, 2.0, 3.0] {
        rt.dispatch(Event::Resize {
            width: 390,
            height: 844,
            density,
        })
        .unwrap();
        rt.render().unwrap();
        assert!(has_label(&rt, "cell-0"), "density {density} lays out");
    }
}

#[test]
fn aspect_ratio_box_renders_inside_short_window() {
    // 800x300 allotment: contain fit for r=2 is 600x300, so
    // the child renders without overflowing the window.
    let rt = Runtime::new(config(800, 300), AspectApp).unwrap();
    let (x, y, w, h) = label_bounds(&rt, "boxed");
    assert!(x + w <= 800.0 + 1.0, "child stays inside the 800px width");
    assert!(y + h <= 300.0 + 1.0, "child stays inside the 300px height");
}
