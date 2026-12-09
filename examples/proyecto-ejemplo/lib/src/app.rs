use kairux::{
    ButtonId, State, View,
    app::{AppConfig, Application},
    material::{MaterialApp, MaterialTheme, Scaffold},
    widgets::{Center, column},
};

const INCREMENT: ButtonId = ButtonId(1);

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
            "title = Proyecto ejemplo\ntheme = light\nfont = roboto\n",
            include_str!("../../desktop/window.rc"),
        )
        .parse()
    }

    fn build(&self, theme: &MaterialTheme) -> View {
        MaterialApp::new(theme).build(|theme| {
            let content = column([
                theme.styled_text(
                    "Primera app",
                    theme.typography.headline,
                    theme.colors.primary,
                ),
                theme.text(format!("Clics: {}", self.count.get())),
                theme.filled_tonal_button(INCREMENT, "Incrementar"),
            ])
            .gap(12)
            .stretch();

            let card = theme.surface(content).padding(24).rounded(16).elevation(4);
            Scaffold::new(Center::new(card).build()).app_bar(theme.text("Proyecto ejemplo"))
        })
    }

    fn on_click(&mut self, id: ButtonId) {
        if id == INCREMENT {
            self.count.update(|count| count.saturating_add(1));
        } 
    }
}
