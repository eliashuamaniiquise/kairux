use kairux::{
    ButtonId, Color, ScrollId, State, Transition, View,
    material::MaterialTheme,
    widgets::{
        center, column, container, expanded, reveal, row, row_or_column, sized_box, vertical_scroll,
    },
};

struct Student {
    id: ButtonId,
    name: &'static str,
    initials: &'static str,
    grade: &'static str,
    classes: u32,
    absences: u32,
    late: u32,
    records: &'static [&'static str],
}

impl Student {
    fn present(&self) -> u32 {
        self.classes - self.absences
    }
}

const STUDENTS: [Student; 2] = [
    Student {
        id: ButtonId(1),
        name: "Lucía Herrera",
        initials: "LH",
        grade: "8.º B",
        classes: 24,
        absences: 3,
        late: 2,
        records: &[
            "Martes · 2 ausencias",
            "Miércoles · 1 tardanza",
            "Jueves · 1 ausencia y 1 tardanza",
        ],
    },
    Student {
        id: ButtonId(2),
        name: "Mateo Herrera",
        initials: "MH",
        grade: "5.º A",
        classes: 24,
        absences: 0,
        late: 0,
        records: &["Asistió a todas sus clases.", "Sin tardanzas registradas."],
    },
];

fn rate(present: u32, classes: u32) -> u32 {
    (present * 100 + classes / 2) / classes
}

fn school_header(theme: &MaterialTheme) -> View {
    let c = theme.colors;
    let t = theme.typography;
    row([
        sized_box(
            Some(44),
            Some(44),
            Some(center(theme.styled_text("A", t.title, c.on_primary))),
        )
        .background(c.primary)
        .rounded(12),
        column([
            theme.styled_text("Colegio Altavista", t.label, c.on_surface),
            theme.styled_text("Portal familiar", t.supporting, c.on_surface_variant),
        ]),
    ])
    .gap(12)
    .padding(12)
    .background(c.elevated)
    .outline(c.elevated.mix(c.on_surface_variant, 27))
    .elevation(2)
}

fn hero_metric(theme: &MaterialTheme, value: u32, label: &str) -> View {
    let c = theme.colors;
    let t = theme.typography;
    column([
        theme.styled_text(value.to_string(), t.title, c.on_secondary_container),
        theme.styled_text(label, t.supporting, c.on_secondary_container),
    ])
    .padding(12)
    .background(c.secondary_container)
    .outline(c.secondary_container.mix(c.on_secondary_container, 37))
    .rounded(13)
    .flex(1)
}

fn overview(theme: &MaterialTheme) -> View {
    let c = theme.colors;
    let t = theme.typography;
    let present: u32 = STUDENTS.iter().map(Student::present).sum();
    let classes: u32 = STUDENTS.iter().map(|student| student.classes).sum();
    let absences = STUDENTS.iter().map(|student| student.absences).sum();
    let late = STUDENTS.iter().map(|student| student.late).sum();

    row_or_column([
        column([
            theme.styled_text("Asistencia familiar", t.label, c.on_primary),
            theme.styled_text(
                format!("{}%", rate(present, classes)),
                t.display,
                c.on_primary,
            ),
            theme.styled_text(
                format!("{present} de {classes} clases asistidas"),
                t.body,
                c.on_primary,
            ),
        ])
        .flex(2),
        row([
            hero_metric(theme, absences, "Ausencias"),
            hero_metric(theme, late, "Tardanzas"),
        ])
        .gap(10)
        .stretch()
        .flex(2),
    ])
    .gap(22)
    .stretch()
    .padding(22)
    .gradient(c.primary, c.primary.mix(c.on_primary, 23))
    .outline(c.primary.mix(c.on_primary, 48))
    .rounded(24)
    .elevation(6)
}

fn tally(theme: &MaterialTheme, value: u32, label: &str) -> View {
    let c = theme.colors;
    let t = theme.typography;
    column([
        theme.styled_text(value.to_string(), t.title, c.on_surface),
        theme.styled_text(label, t.supporting, c.on_surface_variant),
    ])
    .padding(8)
    .flex(1)
}

fn attendance_bar(percent: u32, fill: Color, track: Color) -> View {
    row([
        sized_box(Some(0), Some(6), None)
            .background(fill)
            .rounded(3)
            .flex(percent),
        sized_box(Some(0), Some(6), None).flex(100 - percent),
    ])
    .background(track)
    .rounded(3)
}

fn student_card(theme: &MaterialTheme, student: &Student, selected: bool, progress: u16) -> View {
    let c = theme.colors;
    let t = theme.typography;
    let (badge, badge_ink) = if student.absences > 0 {
        (c.tertiary_container, c.on_tertiary_container)
    } else {
        (c.primary_container, c.on_primary_container)
    };
    let attendance = rate(student.present(), student.classes);
    let label = if selected {
        "Ocultar registro"
    } else {
        "Ver registro"
    };
    let symbol = if selected { "-" } else { "+" };
    let content = column([
        row_or_column([
            theme
                .styled_text(student.initials, t.label, badge_ink)
                .padding(11)
                .rounded(12)
                .background(badge),
            column([
                theme.styled_text(student.name, t.title, c.on_surface),
                theme.styled_text(
                    format!("Grado {}", student.grade),
                    t.supporting,
                    c.on_surface_variant,
                ),
            ])
            .flex(1),
            theme
                .styled_text(format!("{attendance}%"), t.label, badge_ink)
                .padding(8)
                .rounded(8)
                .background(badge),
        ])
        .gap(9),
        attendance_bar(attendance, badge_ink, badge),
        row([
            tally(theme, student.present(), "Presentes"),
            tally(theme, student.absences, "Ausencias"),
            tally(theme, student.late, "Tardanzas"),
        ])
        .gap(3)
        .background(c.surface)
        .rounded(12)
        .padding(3),
        column([
            theme.tonal_button(
                student.id,
                row([
                    expanded(theme.styled_text(label, t.label, c.on_primary_container)),
                    theme.styled_text(symbol, t.label, c.on_primary_container),
                ])
                .gap(12),
            ),
            reveal(
                progress,
                column([
                    sized_box(None, Some(9), None),
                    column(
                        student
                            .records
                            .iter()
                            .map(|record| theme.styled_text(*record, t.supporting, c.on_surface)),
                    )
                    .gap(3)
                    .padding(10)
                    .background(c.surface)
                    .rounded(9),
                ])
                .stretch(),
            ),
        ])
        .stretch(),
    ])
    .gap(12)
    .stretch();
    expanded(container(content))
        .padding(16)
        .gradient(c.elevated, c.elevated.mix(c.surface, 54))
        .outline(c.elevated.mix(
            c.on_surface_variant,
            42 + (u32::from(progress) * 30 / u32::from(u16::MAX)) as u8,
        ))
        .rounded(18)
        .elevation(4)
}

pub struct School {
    pub theme: MaterialTheme,
    selected: State<Option<ButtonId>>,
    transitions: [Transition; STUDENTS.len()],
}

impl School {
    pub fn new(dark: bool, selected: Option<ButtonId>) -> Self {
        Self {
            theme: if dark {
                MaterialTheme::dark()
            } else {
                MaterialTheme::light()
            },
            selected: State::new(
                selected.filter(|id| STUDENTS.iter().any(|student| student.id == *id)),
            ),
            transitions: STUDENTS.each_ref().map(|student| {
                Transition::new(if selected == Some(student.id) {
                    u16::MAX
                } else {
                    0
                })
            }),
        }
    }

    pub fn selection(&self) -> Option<ButtonId> {
        *self.selected.get()
    }

    pub fn view(&self) -> View {
        let theme = &self.theme;
        let c = theme.colors;
        let t = theme.typography;
        let selected = self.selection();
        let body = vertical_scroll(
            ScrollId(1),
            column([
                column([
                    theme.styled_text("Mis hijos", t.headline, c.on_surface),
                    theme.styled_text(
                        "Semana del 7 al 11 de diciembre",
                        t.body,
                        c.on_surface_variant,
                    ),
                ]),
                overview(theme),
                column([
                    theme.styled_text("Estudiantes", t.title, c.on_surface),
                    row_or_column(STUDENTS.iter().zip(&self.transitions).map(
                        |(student, motion)| {
                            student_card(
                                theme,
                                student,
                                selected == Some(student.id),
                                motion.value(),
                            )
                        },
                    ))
                    .gap(14)
                    .stretch(),
                ])
                .gap(8)
                .stretch(),
            ])
            .gap(17)
            .padding(20)
            .stretch(),
        )
        .content_max_width(980);
        column([school_header(theme), expanded(body)]).stretch()
    }

    pub fn select(&mut self, id: ButtonId) -> bool {
        if !STUDENTS.iter().any(|student| student.id == id) {
            return false;
        }
        let changed = self.selected.update(|selected| {
            if *selected == Some(id) {
                None
            } else {
                Some(id)
            }
        });
        let selected = self.selection();
        for (transition, student) in self.transitions.iter_mut().zip(&STUDENTS) {
            transition.retarget(
                if selected == Some(student.id) {
                    u16::MAX
                } else {
                    0
                },
                260,
            );
        }
        changed
    }

    pub fn advance(&mut self, elapsed_ms: u32) -> bool {
        let mut active = false;
        for transition in &mut self.transitions {
            active |= transition.advance(elapsed_ms);
        }
        active
    }

    pub fn finish_transitions(&mut self) {
        self.transitions.iter_mut().for_each(Transition::finish);
    }
}
