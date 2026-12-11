//! Declarative views that can be replaced in a running development session.

mod inline;
pub use inline::{
    InlineView, compile_inline, inline_changes, rust_widget_changes, scaffold_changes,
};

use crate::material::MaterialTheme;
use crate::{ButtonId, Color, View, column, row, widgets::Center};

pub struct LiveLayout(Node);

enum Node {
    Row(usize, Vec<Node>),
    Column(usize, Vec<Node>),
    Center(Box<Node>),
    Panel(Option<Color>, usize, usize, Box<Node>),
    Text(Option<Color>, String),
    Value(Option<Color>, String),
    Button(ButtonId, Option<Color>, String),
}

impl LiveLayout {
    /// Parses a layout with two spaces per nesting level.
    pub fn parse(source: &str) -> Result<Self, String> {
        if source.len() > 64 * 1024 {
            return Err("el layout excede 64 KiB".into());
        }
        let mut lines = source
            .lines()
            .enumerate()
            .filter_map(|(index, line)| {
                let content = line.trim();
                (!content.is_empty() && !content.starts_with("//")).then_some((
                    index + 1,
                    line.len() - line.trim_start_matches(' ').len(),
                    content,
                ))
            })
            .peekable();
        let root = read_node(&mut lines, 0)?;
        if let Some((line, _, _)) = lines.next() {
            return Err(format!("línea {line}: se esperaba una sola raíz"));
        }
        Ok(Self(root))
    }

    /// Builds this region using the current theme and the application's values.
    pub fn build(&self, theme: &MaterialTheme, value: impl Fn(&str) -> Option<String>) -> View {
        self.0.build(theme, &value)
    }
}

impl Node {
    fn build(&self, theme: &MaterialTheme, value: &impl Fn(&str) -> Option<String>) -> View {
        match self {
            Self::Row(gap, nodes) => {
                row(nodes.iter().map(|child| child.build(theme, value))).gap(*gap)
            }
            Self::Column(gap, nodes) => {
                column(nodes.iter().map(|child| child.build(theme, value))).gap(*gap)
            }
            Self::Center(child) => Center::new(child.build(theme, value)).build(),
            Self::Panel(color, padding, radius, child) => {
                let panel = crate::widgets::container(child.build(theme, value))
                    .padding(*padding)
                    .rounded(*radius);
                match color {
                    Some(color) => panel.background(*color),
                    None => panel,
                }
            }
            Self::Text(color, label) => theme.styled_text(
                label,
                theme.typography.body,
                color.unwrap_or(theme.colors.on_surface),
            ),
            Self::Value(color, key) => theme.styled_text(
                value(key).unwrap_or_default(),
                theme.typography.body,
                color.unwrap_or(theme.colors.on_surface),
            ),
            Self::Button(id, color, label) => {
                let button = theme.filled_tonal_button(*id, label);
                match color {
                    Some(color) => button.background(*color),
                    None => button,
                }
            }
        }
    }
}

fn read_node<'a>(
    lines: &mut std::iter::Peekable<impl Iterator<Item = (usize, usize, &'a str)>>,
    depth: usize,
) -> Result<Node, String> {
    let (line, indent, source) = lines.next().ok_or("falta un widget")?;
    if depth > 32 || indent != depth * 2 {
        return Err(format!(
            "línea {line}: usa dos espacios por nivel (máximo 32 niveles)"
        ));
    }
    let (widget, args) = source.split_once(' ').unwrap_or((source, ""));
    let error = || format!("línea {line}: parámetros inválidos para {widget}");
    let number = |value: &str| -> Result<usize, String> {
        value
            .parse::<usize>()
            .ok()
            .filter(|&size| size <= 4096)
            .ok_or_else(error)
    };
    let rest = |args: &'a str| {
        args.split_once(' ')
            .filter(|(_, tail)| !tail.is_empty())
            .ok_or_else(error)
    };
    let color = |value: &str| -> Result<Option<Color>, String> {
        if value == "-" {
            return Ok(None);
        }
        let hex = value
            .strip_prefix('#')
            .filter(|hex| hex.len() == 6)
            .ok_or_else(error)?;
        let rgb = u32::from_str_radix(hex, 16).map_err(|_| error())?;
        Ok(Some(Color((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)))
    };
    match widget {
        "row" | "column" => {
            let gap = number(args)?;
            let mut children = Vec::new();
            while lines
                .peek()
                .is_some_and(|(_, indent, _)| *indent > depth * 2)
            {
                children.push(read_node(lines, depth + 1)?);
            }
            Ok(if widget == "row" {
                Node::Row(gap, children)
            } else {
                Node::Column(gap, children)
            })
        }
        "center" if args.is_empty() => Ok(Node::Center(Box::new(read_node(lines, depth + 1)?))),
        "panel" => {
            let (fill, args) = rest(args)?;
            let (padding, radius) = rest(args)?;
            Ok(Node::Panel(
                color(fill)?,
                number(padding)?,
                number(radius)?,
                Box::new(read_node(lines, depth + 1)?),
            ))
        }
        "text" | "value" => {
            let (ink, text) = rest(args)?;
            Ok(if widget == "text" {
                Node::Text(color(ink)?, text.into())
            } else {
                Node::Value(color(ink)?, text.into())
            })
        }
        "button" => {
            let (id, args) = rest(args)?;
            let (fill, label) = rest(args)?;
            Ok(Node::Button(
                ButtonId(id.parse().map_err(|_| error())?),
                color(fill)?,
                label.into(),
            ))
        }
        _ => Err(format!(
            "línea {line}: widget desconocido o inválido: {widget}"
        )),
    }
}

/// Marks a view built with ordinary Rust widgets for development updates.
pub fn live_region(name: &str, view: View) -> View {
    view.live_region(name)
}

#[cfg(test)]
mod tests {
    use super::LiveLayout;
    use crate::{Color, Frame, material::MaterialTheme};

    #[test]
    fn nested_live_layout_renders_its_panel_and_rejects_bad_indentation() {
        let layout = LiveLayout::parse(
            "center\n  panel #E5EEFF 24 20\n    row 8\n      value - count\n      button 1 - Sumar",
        )
        .unwrap();
        let theme = MaterialTheme::light();
        let view = layout.build(&theme, |key| (key == "count").then(|| "Clics: 4".into()));
        let mut frame = Frame::new(320, 240, Color(0, 0, 0)).unwrap();
        frame.render(&view).unwrap();
        assert!(frame.pixels().contains(&Color(229, 238, 255)));
        assert!(LiveLayout::parse("center\n text - Mal").is_err());
        assert!(LiveLayout::parse("text #x12345 Mal").is_err());
    }
}
