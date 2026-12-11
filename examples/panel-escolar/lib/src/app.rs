use kairux::runtime::TickOutcome;
use kairux::typography::{FontWeight, TextStyle};
use kairux::{
    ButtonId, Color, ScrollId, Transition, View,
    app::{AppConfig, Application},
    material::{MaterialApp, MaterialTheme, Scaffold},
    widgets::{AppBar, Button, Column, Row, VerticalScroll, reveal},
};
use std::time::Duration;

const INK: Color = Color(25, 40, 68);
const MUTED: Color = Color(77, 95, 121);
const CANVAS: Color = Color(241, 246, 253);
const WHITE: Color = Color(255, 255, 255);
const BLUE: Color = Color(32, 78, 181);

struct Student {
    name: &'static str,
    initial: &'static str,
    attendance: &'static str,
    counts: [&'static str; 4],
    note: &'static str,
    accent: Color,
    tint: Color,
}

const STUDENTS: [Student; 2] = [
    Student {
        name: "Santiago Mendoza",
        initial: "S",
        attendance: "75%",
        counts: ["4", "3", "0", "1"],
        note: "Lunes · Matemáticas · Llegada 08:12",
        accent: Color(130, 79, 11),
        tint: Color(255, 238, 206),
    },
    Student {
        name: "Valentina Rojas",
        initial: "V",
        attendance: "100%",
        counts: ["2", "2", "0", "0"],
        note: "Lunes · Lengua · Presente",
        accent: Color(12, 103, 74),
        tint: Color(220, 247, 234),
    },
];

pub(crate) struct App {
    expanded: [bool; STUDENTS.len()],
    details: [Transition; STUDENTS.len()],
}

impl App {
    pub(crate) fn new() -> Self {
        Self {
            expanded: [false; STUDENTS.len()],
            details: [Transition::new(0); STUDENTS.len()],
        }
    }
}

impl Application for App {
    fn config(&self) -> std::io::Result<AppConfig> {
        concat!(
            "title = Colegio San José\ntheme = light\nfont = roboto\n",
            include_str!("../../desktop/window.rc")
        )
        .parse()
    }

    fn build(&self, theme: &MaterialTheme) -> View {
        MaterialApp::new(theme).build(|theme| {
            let mut body = Column::new()
                .stretch()
                .spacing(16)
                .padding(16)
                .child(summary(theme))
                .child(label(theme, "Mis hijos", 23.0, INK, FontWeight::Bold));
            for (index, student) in STUDENTS.iter().enumerate() {
                body = body.child(student_card(
                    theme,
                    student,
                    index,
                    self.expanded[index],
                    self.details[index].value(),
                ));
            }
            body = body
                .child(label(theme, "Reportes", 23.0, INK, FontWeight::Bold))
                .child(
                    Column::new()
                        .stretch()
                        .spacing(4)
                        .padding(16)
                        .rounded(16)
                        .background(WHITE)
                        .child(label(
                            theme,
                            "Asistencia semanal",
                            16.0,
                            INK,
                            FontWeight::Bold,
                        ))
                        .child(label(
                            theme,
                            "5 asistencias · 1 tardanza · 0 faltas",
                            14.0,
                            MUTED,
                            FontWeight::Regular,
                        )),
                );
            let body = VerticalScroll::new(ScrollId(1))
                .content_max_width(560)
                .child(body)
                .build();
            let bar = AppBar::new()
                .height(36)
                .title(label(
                    theme,
                    "Colegio San José",
                    20.0,
                    INK,
                    FontWeight::Bold,
                ))
                .build();
            Scaffold::new(body).background(CANVAS).app_bar(bar)
        })
    }

    fn on_click(&mut self, id: ButtonId) {
        if let Some(index) = (0..STUDENTS.len()).find(|&index| student_button(index) == id) {
            self.expanded[index] = !self.expanded[index];
            self.details[index].retarget(if self.expanded[index] { u16::MAX } else { 0 }, 240);
        }
    }

    fn tick(&mut self, elapsed: Duration) -> TickOutcome {
        let milliseconds = elapsed.as_millis().min(u128::from(u32::MAX)) as u32;
        let mut active = false;
        for detail in &mut self.details {
            active |= detail.advance(milliseconds);
        }
        TickOutcome::new(active, active)
    }
}

fn label(theme: &MaterialTheme, text: &str, size: f32, color: Color, weight: FontWeight) -> View {
    theme.styled_text(
        text,
        TextStyle::new(size).weight(weight).line_height(1.28),
        color,
    )
}

fn metric(theme: &MaterialTheme, value: &str, name: &str, ink: Color, caption: Color) -> View {
    Column::new()
        .spacing(2)
        .child(label(theme, value, 18.0, ink, FontWeight::Bold))
        .child(label(theme, name, 11.0, caption, FontWeight::Medium))
        .build()
        .flex(1)
}

fn summary(theme: &MaterialTheme) -> View {
    let metrics = Row::new()
        .spacing(6)
        .padding(10)
        .background(Color(48, 92, 191))
        .rounded(13);
    let metrics = [
        ("2", "Hijos"),
        ("87%", "Asistencia"),
        ("0", "Faltas"),
        ("1", "Tardanzas"),
    ]
    .into_iter()
    .fold(metrics, |row, (count, name)| {
        row.child(metric(theme, count, name, WHITE, Color(218, 232, 255)))
    });
    Column::new()
        .stretch()
        .spacing(13)
        .padding(17)
        .gradient(BLUE, Color(42, 88, 197))
        .rounded(20)
        .elevation(4)
        .child(label(theme, "¡Hola, María!", 25.0, WHITE, FontWeight::Bold))
        .child(label(
            theme,
            "Resumen de asistencia",
            14.0,
            Color(224, 235, 255),
            FontWeight::Medium,
        ))
        .child(metrics)
        .build()
}

fn student_button(index: usize) -> ButtonId {
    ButtonId(10 + index as u64)
}

fn student_card(
    theme: &MaterialTheme,
    student: &Student,
    index: usize,
    expanded: bool,
    progress: u16,
) -> View {
    let header = Row::new()
        .spacing(9)
        .cross_alignment(kairux::CrossAxisAlignment::Center)
        .child(
            label(theme, student.initial, 19.0, BLUE, FontWeight::Bold)
                .padding(9)
                .rounded(24)
                .background(Color(226, 236, 255)),
        )
        .child(
            Column::new()
                .spacing(3)
                .flex(1)
                .child(label(theme, student.name, 16.0, INK, FontWeight::Bold))
                .child(label(
                    theme,
                    "10° A · Décimo A",
                    12.0,
                    MUTED,
                    FontWeight::Regular,
                )),
        )
        .child(
            label(
                theme,
                student.attendance,
                15.0,
                student.accent,
                FontWeight::Bold,
            )
            .background(student.tint)
            .rounded(9)
            .padding(7),
        );
    let stats = student
        .counts
        .iter()
        .zip(["Clases", "Presente", "Ausente", "Tardanza"])
        .fold(Row::new().spacing(6), |row, (count, name)| {
            row.child(metric(theme, count, name, INK, MUTED))
        });
    let detail = Column::new()
        .stretch()
        .padding(10)
        .rounded(9)
        .background(CANVAS)
        .child(label(theme, student.note, 12.0, MUTED, FontWeight::Medium))
        .build();
    Column::new()
        .stretch()
        .spacing(10)
        .padding(14)
        .rounded(17)
        .background(WHITE)
        .elevation(3)
        .child(header)
        .child(stats)
        .child(
            Button::new(if expanded {
                "Ocultar registro"
            } else {
                "Ver registro"
            })
            .id(student_button(index))
            .text_color(BLUE)
            .background(CANVAS)
            .rounded(9)
            .padding(7),
        )
        .child(reveal(progress, detail))
        .build()
}

#[cfg(test)]
mod tests {
    use super::*;
    use kairux::runtime::Runtime;

    #[test]
    fn panel_renders_at_phone_density_and_advances_record_animation() {
        let mut runtime = Runtime::from_application(App::new()).unwrap();
        runtime
            .resize_physical_with_density(1080, 2310, 2.75)
            .unwrap();
        runtime.rebuild().unwrap();
        runtime.application_mut().on_click(student_button(0));
        runtime.application_mut().tick(Duration::from_millis(120));
        assert!(runtime.application().details[0].value() > 0);
        runtime.rebuild().unwrap();
        runtime.application_mut().on_click(student_button(0));
        runtime.application_mut().tick(Duration::from_millis(240));
        assert_eq!(runtime.application().details[0].value(), 0);
    }
}
