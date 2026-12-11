use kairux::{
    ButtonId, State, View,
    app::{AppConfig, Application},
    material::{MaterialApp, MaterialTheme, Scaffold},
    widgets::{Center, Column},
};

const INCREMENT: ButtonId = ButtonId(1);
const RESE: ButtonId = ButtonId(2);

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
        // El titulo y la ventana son decisiones de esta app en codigo:
        // con plataformas de escritorio habilitadas, las dimensiones van
        // en el fichero de plataforma desktop/window.rc (incluido abajo);
        // sin escritorio se usan valores iniciales en el propio codigo.
        concat!(
            "title = Pruebas\ntheme = light\nfont = roboto\n",
            include_str!("../../desktop/window.rc")
        )
        .parse()
    }

    fn build(&self, theme: &MaterialTheme) -> View {
        MaterialApp::new(theme).build(|theme| {
            let content = Column::new()
                .spacing(16)
                .child(theme.text(format!("Clics: {}", self.count.get())))
                .child(theme.filled_tonal_button(INCREMENT, "Sumar"))
                 .child(theme.filled_tonal_button(RESE, "Restar"))
                .build();
            Scaffold::new(Center::new(content).build()).app_bar(theme.text("Pruebas"))
        })
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == INCREMENT {
            self.count.update(|count| count.saturating_add(1));
        } 
    }
}
