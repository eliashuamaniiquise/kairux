use kairux::{
    BoxConstraints, ButtonId, State, View,
    app::{AppConfig, Application},
    material::{MaterialApp, MaterialTheme, Scaffold},
    widgets::{Center, Column, ConstrainedBox, Text, row_or_column},
};

const INCREMENT: ButtonId = ButtonId(1);
const DECREMENT: ButtonId = ButtonId(2);
const RESET: ButtonId = ButtonId(3);

pub(crate) struct App {
    count: State<u32>,
}

impl App {
    pub(crate) fn new() -> Self {
        Self {
            count: State::new(0),
        }
    }
}

impl Application for App {
    fn config(&self) -> std::io::Result<AppConfig> {
        concat!(
            "title = Contador Kairux\ntheme = light\nfont = roboto\n",
            include_str!("../../desktop/window.rc"),
        )
        .parse()
    }

    fn build(&self, theme: &MaterialTheme) -> View {
        MaterialApp::new(theme).build(|theme| {
            let card = ConstrainedBox::new(BoxConstraints {
                max_width: Some(420),
                ..BoxConstraints::default()
            })
            .child(counter_card(*self.count.get(), theme))
            .build();
            let body = Center::new(card).build();
            Scaffold::new(body).app_bar(theme.styled_text(
                "Contador",
                theme.typography.title,
                theme.colors.on_surface,
            ))
        })
    }

    fn on_click(&mut self, id: ButtonId) {
        let action: fn(&u32) -> u32 = match id {
            INCREMENT => |count| count.saturating_add(1),
            DECREMENT => |count| count.saturating_sub(1),
            RESET => |_| 0,
            _ => return,
        };
        self.count.update(action);
    }
}

fn counter_card(count: u32, theme: &MaterialTheme) -> View {
    let controls = row_or_column([
        theme.filled_tonal_button(INCREMENT, "Sumar").flex(1),
        theme.tonal_button(DECREMENT, theme.text("Restar")).flex(1),
        theme.tonal_button(RESET, theme.text("Reiniciar")).flex(1),
    ])
    .gap(8);

    let content = Column::new()
        .spacing(16)
        .stretch()
        .child(Center::new(theme.text("Valor actual")))
        .child(Center::new(
            Text::new(count.to_string())
                .size(56.0)
                .color(theme.colors.primary)
                .build(),
        ))
        .child(controls)
        .build();
    theme.surface(content).padding(24).rounded(20).elevation(4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kairux::runtime::Runtime;

    fn tap(runtime: &mut Runtime<App>, button: ButtonId) {
        let (width, height) = runtime.dimensions();
        for y in 0..height {
            for x in 0..width {
                runtime.pointer_down(x, y);
                if runtime.pressed_button() == Some(button) {
                    assert!(runtime.pointer_up(x, y));
                    runtime.render().unwrap();
                    return;
                }
            }
        }
        panic!("Botón {button:?} fuera del área visible");
    }

    #[test]
    fn counter_controls_update_state_in_a_narrow_window() {
        let mut runtime = Runtime::from_application(App::new()).unwrap();
        runtime.resize(250, 500).unwrap();
        runtime.rebuild().unwrap();
        for (button, expected) in [
            (DECREMENT, 0),
            (INCREMENT, 1),
            (INCREMENT, 2),
            (DECREMENT, 1),
            (RESET, 0),
        ] {
            tap(&mut runtime, button);
            assert_eq!(*runtime.application().count.get(), expected);
        }
    }
}
