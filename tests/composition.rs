use kairux::{Color, Frame, View, column, row, text};

#[test]
fn nested_components_keep_intrinsic_size_and_clip_to_the_frame() {
    const CLEAR: Color = Color(0, 0, 0);
    const PANEL: Color = Color(10, 20, 30);
    const INK: Color = Color(255, 255, 255);

    fn card(child: View) -> View {
        column([child]).padding(1).background(PANEL)
    }

    let root = row([
        card(text("A", INK)),
        card(column([text("B", INK), text("C", INK)])),
    ])
    .gap(2)
    .padding(1);

    let mut frame = Frame::new(13, 12, CLEAR).unwrap();
    frame.render(&root);
    let pixel = |x: usize, y: usize| frame.pixels()[y * 13 + x];
    assert_eq!(pixel(1, 1), PANEL);
    assert_eq!(pixel(3, 2), INK);
    assert_eq!(pixel(8, 1), CLEAR);
    assert_eq!(pixel(10, 1), PANEL);
    assert_eq!(pixel(12, 9), INK);
    assert_eq!(pixel(1, 10), CLEAR);

    frame.render(&row([]));
    assert!(frame.pixels().iter().all(|&color| color == CLEAR));
}

#[test]
fn button_uses_the_visible_bounds_of_its_nested_content() {
    use kairux::{ButtonId, button};

    const ACTION: ButtonId = ButtonId(1);
    const INK: Color = Color(255, 255, 255);

    let root = column([row([button(ACTION, text("A", INK))]).padding(2)]).padding(3);
    let mut frame = Frame::new(14, 14, Color(0, 0, 0)).unwrap();
    frame.render(&root);

    frame.pointer_down(4, 5);
    assert_eq!(frame.pointer_up(5, 5), None);
    frame.pointer_down(5, 5);
    assert_eq!(frame.pointer_up(14, 5), None);
    frame.pointer_down(13, 13);
    assert_eq!(frame.pointer_up(5, 5), Some(ACTION));
    assert_eq!(frame.pointer_up(5, 5), None);

    frame.pointer_down(5, 5);
    frame.render(&column([]));
    assert_eq!(frame.pointer_up(5, 5), None);
}

#[test]
fn scaled_text_reserves_its_rendered_size_in_layout() {
    use kairux::{ButtonId, button, text_scaled};

    const NEXT: ButtonId = ButtonId(1);
    const INK: Color = Color(255, 255, 255);
    const CLEAR: Color = Color(0, 0, 0);
    let root = row([text_scaled("A", INK, 2), button(NEXT, text("B", INK))]).gap(1);
    let mut frame = Frame::new(12, 14, CLEAR).unwrap();
    frame.render(&root);

    assert_eq!(frame.pixels()[2..4], [INK; 2]);
    assert_eq!(frame.pixels()[14..16], [INK; 2]);
    frame.pointer_down(10, 0);
    assert_eq!(frame.pointer_up(11, 0), None);
    frame.pointer_down(11, 0);
    assert_eq!(frame.pointer_up(11, 0), Some(NEXT));
}

#[test]
fn weighted_layout_reflows_nested_buttons_when_the_surface_changes() {
    use kairux::{ButtonId, button};

    const FIRST: ButtonId = ButtonId(1);
    const SECOND: ButtonId = ButtonId(2);
    const INK: Color = Color(255, 255, 255);
    const CLEAR: Color = Color(0, 0, 0);
    let controls = row([
        button(FIRST, text("A", INK)).padding(0).flex(1),
        button(SECOND, text("B", INK)).padding(0).flex(2),
    ])
    .gap(1);
    let root = column([text("A", INK).flex(1), controls]).gap(1).stretch();
    let mut frame = Frame::new(18, 19, CLEAR).unwrap();
    assert_eq!(Frame::intrinsic_size(&root), (11, 15));
    frame.render(&root);

    // Sobran 7 píxeles de ancho: el primer botón recibe 2 y el segundo 5.
    frame.pointer_down(6, 12);
    assert_eq!(frame.pointer_up(6, 12), Some(FIRST));
    frame.pointer_down(7, 12);
    assert_eq!(frame.pointer_up(7, 12), None);
    frame.pointer_down(8, 12);
    assert_eq!(frame.pointer_up(17, 18), Some(SECOND));

    frame.pointer_down(6, 12);
    assert!(frame.resize(0, 20).is_err());
    assert_eq!(frame.dimensions(), (18, 19));
    assert_eq!(frame.pointer_up(6, 12), Some(FIRST));
    frame.pointer_down(6, 12);
    frame.resize(11, 15).unwrap();
    frame.render(&root);
    assert_eq!(frame.pointer_up(4, 8), None);

    frame.pointer_down(4, 8);
    assert_eq!(frame.pointer_up(4, 8), Some(FIRST));
    frame.pointer_down(6, 8);
    assert_eq!(frame.pointer_up(10, 14), Some(SECOND));
}

#[test]
fn responsive_buttons_stack_only_when_the_row_no_longer_fits() {
    use kairux::{ButtonId, button, row_or_column};

    const FIRST: ButtonId = ButtonId(1);
    const SECOND: ButtonId = ButtonId(2);
    const INK: Color = Color(255, 255, 255);
    const CLEAR: Color = Color(0, 0, 0);
    let actions = row_or_column([
        button(FIRST, text("A", INK)).padding(1).flex(1),
        button(SECOND, text("BC", INK)).padding(1).flex(1),
    ])
    .gap(2)
    .stretch();
    let root = column([actions]).padding(2).stretch();
    let mut frame = Frame::new(26, 24, CLEAR).unwrap();
    assert_eq!(Frame::intrinsic_size(&root), (17, 24));
    frame.render(&root);

    frame.pointer_down(2, 2);
    assert_eq!(frame.pointer_up(2, 2), Some(FIRST));
    frame.pointer_down(11, 2);
    assert_eq!(frame.pointer_up(11, 2), Some(SECOND));

    frame.resize(25, 24).unwrap();
    frame.render(&root);
    frame.pointer_down(11, 2);
    assert_eq!(frame.pointer_up(11, 2), Some(FIRST));
    frame.pointer_down(11, 13);
    assert_eq!(frame.pointer_up(11, 13), Some(SECOND));

    frame.resize(26, 24).unwrap();
    frame.render(&root);
    frame.pointer_down(11, 13);
    assert_eq!(frame.pointer_up(11, 13), None);
    frame.pointer_down(11, 2);
    assert_eq!(frame.pointer_up(11, 2), Some(SECOND));
}

#[test]
fn vertical_scroll_clips_pixels_and_hit_areas_and_preserves_offset_on_render() {
    use kairux::{ButtonId, ScrollId, button, vertical_scroll};

    const SCROLLED: ButtonId = ButtonId(1);
    const FOOTER: ButtonId = ButtonId(2);
    const INK: Color = Color(255, 255, 255);
    const CLEAR: Color = Color(0, 0, 0);
    const ACTION: Color = Color(30, 70, 120);

    let root = column([
        text("A", INK),
        vertical_scroll(
            ScrollId(1),
            column([
                text("B", INK),
                text("C", INK),
                button(SCROLLED, text("D", INK))
                    .padding(0)
                    .background(ACTION),
            ]),
        )
        .flex(1),
        button(FOOTER, text("E", INK)).padding(0),
    ]);
    let mut frame = Frame::new(10, 24, CLEAR).unwrap();
    frame.render(&root);

    assert!(!frame.scroll_vertical(0, 17, 20));
    frame.pointer_down(4, 14);
    assert_eq!(frame.pointer_up(4, 14), None);
    assert!(frame.scroll_vertical(0, 7, 20));
    frame.render(&root);
    assert_eq!(frame.pixels()[10 * 10 + 4], ACTION);
    assert_eq!(frame.pixels()[9 * 10 + 4], CLEAR);
    assert!(!frame.scroll_vertical(0, 7, 20));

    frame.pointer_down(4, 10);
    assert_eq!(frame.pointer_up(4, 17), None);
    frame.pointer_down(4, 17);
    assert_eq!(frame.pointer_up(4, 17), Some(FOOTER));
    frame.render(&root);
    frame.pointer_down(4, 16);
    assert_eq!(frame.pointer_up(4, 16), Some(SCROLLED));

    frame.resize(10, 40).unwrap();
    frame.render(&root);
    assert!(!frame.scroll_vertical(0, 7, -20));
    frame.pointer_down(4, 21);
    assert_eq!(frame.pointer_up(4, 21), Some(SCROLLED));
}

#[test]
fn centered_sized_box_uses_the_assigned_space_for_paint_and_clicks() {
    use kairux::{
        ButtonId, button,
        widgets::{center, sized_box},
    };

    const ACTION: ButtonId = ButtonId(8);
    const BACKGROUND: Color = Color(0, 0, 0);
    const FILL: Color = Color(50, 80, 110);
    let child = button(ACTION, sized_box(Some(6), Some(4), None))
        .padding(0)
        .background(FILL);
    let root = center(child);
    let mut frame = Frame::new(12, 8, BACKGROUND).unwrap();
    frame.render(&root);

    assert_eq!(frame.pixels()[2 * 12 + 3], FILL);
    frame.pointer_down(2, 2);
    assert_eq!(frame.pointer_up(2, 2), None);
    frame.pointer_down(8, 5);
    assert_eq!(frame.pointer_up(3, 2), Some(ACTION));
}

#[test]
fn state_reports_only_changes_that_require_recomposition() {
    use kairux::State;

    let mut selection = State::new(None);
    assert!(!selection.set(None));
    assert!(selection.update(|_| Some(1)));
    assert!(!selection.set(Some(1)));
    assert_eq!(*selection.get(), Some(1));
}

#[test]
fn raised_button_shades_its_surface_and_keeps_its_click_bounds() {
    use kairux::{
        ButtonId, button,
        widgets::{center, sized_box},
    };

    const ACTION: ButtonId = ButtonId(1);
    const BACK: Color = Color(238, 242, 239);
    const TOP: Color = Color(70, 110, 90);
    const BOTTOM: Color = Color(38, 82, 66);
    const PRESS: Color = Color(0, 28, 18);
    let root = center(
        button(ACTION, sized_box(Some(12), Some(8), None))
            .padding(0)
            .gradient(TOP, BOTTOM)
            .rounded(2)
            .elevation(3)
            .pressed_overlay(PRESS, 55),
    );
    let mut frame = Frame::new(24, 24, BACK).unwrap();
    frame.render(&root);
    assert_eq!(frame.pixels()[8 * 24 + 12], TOP);
    assert_eq!(frame.pixels()[15 * 24 + 12], BOTTOM);
    assert_ne!(frame.pixels()[17 * 24 + 12], BACK);
    assert!(!frame.pointer_down(12, 17));
    assert!(frame.pointer_down(12, 12));
    frame.render(&root);
    assert_eq!(frame.pixels()[8 * 24 + 12], TOP.mix(PRESS, 55));
    assert!(frame.pointer_cancel());
    frame.render(&root);
    assert_eq!(frame.pixels()[8 * 24 + 12], TOP);
    assert_eq!(frame.pointer_up(12, 12), None);
}

#[test]
fn reveal_changes_sibling_position_and_clips_hit_areas() {
    use kairux::{
        ButtonId, button,
        widgets::{reveal, sized_box},
    };

    const INSIDE: ButtonId = ButtonId(1);
    const BELOW: ButtonId = ButtonId(2);
    let box_view = |id| button(id, sized_box(Some(8), Some(10), None)).padding(0);
    let tree = |progress| column([reveal(progress, box_view(INSIDE)), box_view(BELOW)]);
    let mut frame = Frame::new(16, 24, Color(240, 240, 240)).unwrap();
    for (progress, next_y) in [(0, 0), (u16::MAX / 2, 5), (u16::MAX, 10)] {
        frame.render(&tree(progress));
        frame.pointer_down(3, next_y);
        assert_eq!(frame.pointer_up(3, next_y), Some(BELOW));
        if next_y > 0 {
            frame.pointer_down(3, next_y - 1);
            assert_eq!(frame.pointer_up(3, next_y - 1), Some(INSIDE));
        }
    }
}

#[test]
fn transition_can_reverse_at_an_intermediate_value() {
    use kairux::Transition;

    let mut transition = Transition::new(0);
    transition.retarget(u16::MAX, 260);
    assert!(transition.advance(90));
    let middle = transition.value();
    assert!(middle > 0 && middle < u16::MAX);
    transition.retarget(0, 260);
    assert_eq!(transition.value(), middle);
    assert!(transition.advance(40));
    assert!(transition.value() < middle);
    assert!(transition.advance(260));
    assert_eq!(transition.value(), 0);
    assert!(!transition.advance(16));
}

#[test]
fn density_changes_coverage_without_changing_button_geometry() {
    use kairux::{ButtonId, TextStyle, button, typography};

    const ID: ButtonId = ButtonId(1);
    let label = button(ID, typography("Ávale", TextStyle::Name, Color(16, 36, 24)));
    let mut frame = Frame::new(120, 44, Color(255, 255, 255)).unwrap();
    frame.render(&label);
    let base = frame.pixels().to_vec();
    frame.resize_with_density(120, 44, 2).unwrap();
    frame.render(&label);
    assert_eq!(frame.dimensions(), (120, 44));
    assert_eq!(frame.pixel_dimensions(), (240, 88));
    assert!(
        (0..88).any(|y| {
            (0..240).any(|x| frame.pixels()[y * 240 + x] != base[y / 2 * 120 + x / 2])
        })
    );
    frame.pointer_down(5, 5);
    assert_eq!(frame.pointer_up(5, 5), Some(ID));
}

#[test]
fn text_defaults_to_roboto_and_supports_widget_and_theme_overrides() {
    use kairux::{FontFamily, TextStyle, material::MaterialTheme, widgets::Text};

    let mut frame = Frame::new(250, 70, Color(255, 255, 255)).unwrap();
    frame.render(&Text::new("Asistencia").style(TextStyle::Heading).build());
    let default = frame.pixels().to_vec();
    frame.render(
        &Text::new("Asistencia")
            .style(TextStyle::Heading)
            .font_family(FontFamily::Roboto)
            .build(),
    );
    assert_eq!(frame.pixels(), default);
    let theme = MaterialTheme::light().with_font_family(FontFamily::Noto);
    frame.render(&theme.styled_text("Asistencia", TextStyle::Heading, theme.colors.on_surface));
    assert_ne!(frame.pixels(), default);
    let themed = frame.pixels().to_vec();
    frame.render(
        &Text::new("Asistencia")
            .style(TextStyle::Heading)
            .font_family(FontFamily::Noto)
            .build(),
    );
    assert_eq!(frame.pixels(), themed);
}

#[test]
fn material_scaffold_paints_a_surface_and_leaves_the_body_below_the_app_bar() {
    use kairux::{
        ButtonId, button,
        material::{MaterialApp, MaterialTheme, Scaffold},
        widgets::{center, sized_box},
    };

    let theme = MaterialTheme::light();
    let clear = Color(210, 11, 180);
    let mut frame = Frame::new(64, 64, clear).unwrap();
    frame.render(&theme.text("Hola"));
    assert_eq!(frame.pixels()[63 * 64 + 63], clear);

    let id = ButtonId(18);
    let root = MaterialApp::new(&theme).build(|_| {
        let body = center(button(id, sized_box(Some(10), Some(8), None)).padding(0));
        Scaffold::new(body).app_bar(sized_box(Some(5), Some(4), None))
    });
    frame.render(&root);

    assert_eq!(frame.pixels()[31 * 64 + 20], theme.colors.elevated);
    assert_ne!(frame.pixels()[32 * 64 + 20], theme.colors.surface);
    assert_eq!(frame.pixels()[63 * 64 + 63], theme.colors.surface);

    frame.pointer_down(30, 18);
    assert_eq!(frame.pointer_up(30, 18), None);
    frame.pointer_down(30, 48);
    assert_eq!(frame.pointer_up(30, 48), Some(id));
}
