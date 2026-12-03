//! Styled spans, aligned rows, wrapped paragraphs, and the blocks behind usage and examples.

use incur::help::Terminal;

use crate::theme::{Style, Theme};

/// Text in one style.
pub(crate) struct Span {
    /// The style.
    pub(crate) style: Style,
    /// The text.
    pub(crate) text: String,
}

/// Returns a span.
pub(crate) fn span(style: Style, text: impl Into<String>) -> Span {
    Span {
        style,
        text: text.into(),
    }
}

/// A row of a two-column section.
pub(crate) struct Row {
    /// The first column.
    pub(crate) name: Vec<Span>,
    /// The description, wrapped in the second column.
    pub(crate) description: String,
    /// Text after the description, in its own style, such as a default.
    pub(crate) suffix: Option<Span>,
}

/// Writes styled output for one terminal.
pub(crate) struct Painter<'a> {
    /// Whether to write escape codes.
    pub(crate) color: bool,
    /// The theme.
    pub(crate) theme: &'a Theme,
    /// The width to wrap at.
    pub(crate) width: usize,
}

impl<'a> Painter<'a> {
    /// Returns a painter for a terminal: its width, or the width the terminal reports, capped
    /// at `max_width`.
    pub(crate) fn new(theme: &'a Theme, terminal: Terminal, max_width: usize) -> Self {
        let width = terminal
            .width
            .or_else(|| terminal_size::terminal_size().map(|(width, _)| usize::from(width.0)))
            .unwrap_or(80);
        Self {
            color: terminal.color,
            theme,
            width: width.min(max_width).max(40),
        }
    }

    /// Paints a span, with `bg` behind it when it has no background of its own.
    fn paint(&self, span: &Span, bg: Option<crate::theme::Color>) -> String {
        if self.color {
            span.style.on(bg).paint(&span.text)
        } else {
            span.text.clone()
        }
    }

    /// Joins painted spans into a line.
    pub(crate) fn line(&self, spans: &[Span]) -> String {
        spans.iter().map(|span| self.paint(span, None)).collect()
    }

    /// Writes a section title.
    pub(crate) fn title(&self, out: &mut Vec<String>, title: &str) {
        out.push(String::new());
        out.push(format!(
            "  {}",
            self.line(&[span(self.theme.title, title.to_uppercase())])
        ));
        out.push(String::new());
    }

    /// Writes lines in a block with the theme's code block background, or indented when there
    /// is no color or no background.
    pub(crate) fn block(&self, out: &mut Vec<String>, lines: &[Vec<Span>]) {
        let bg = self.theme.codeblock.bg.filter(|_| self.color);
        let Some(bg) = bg else {
            out.extend(
                lines
                    .iter()
                    .map(|spans| format!("    {}", self.line(spans))),
            );
            return;
        };
        let width = lines.iter().map(|spans| len(spans)).max().unwrap_or(0);
        let pad = |count: usize| self.paint(&span(Style::new(), " ".repeat(count)), Some(bg));
        for spans in lines {
            let text = spans
                .iter()
                .map(|span| self.paint(span, Some(bg)))
                .collect::<String>();
            out.push(format!("  {}{text}{}", pad(2), pad(width - len(spans) + 2)));
        }
    }

    /// Writes rows with an aligned first column and descriptions wrapped with a hanging
    /// indent.
    pub(crate) fn rows(&self, out: &mut Vec<String>, rows: &[Row], description: Style) {
        let column = rows.iter().map(|row| len(&row.name)).max().unwrap_or(0);
        let hang = 4 + column + 3;
        let room = self.width.saturating_sub(hang).max(20);
        for row in rows {
            let mut lines = wrap(&row.description, room);
            let suffix = row.suffix.as_ref().map(|suffix| {
                let last = lines.last().map_or(0, |line| line.chars().count());
                let gap = usize::from(last > 0);
                let fits = last + gap + suffix.text.chars().count() <= room;
                (suffix, fits, gap)
            });
            let mut painted = lines
                .drain(..)
                .map(|line| self.line(&[span(description, line)]))
                .collect::<Vec<_>>();
            if let Some((suffix, fits, gap)) = suffix {
                let text = self.paint(suffix, None);
                match painted.last_mut() {
                    Some(last) if fits => {
                        last.push_str(&" ".repeat(gap));
                        last.push_str(&text);
                    }
                    _ => painted.push(text),
                }
            }
            let pad = " ".repeat(column - len(&row.name));
            let mut painted = painted.into_iter();
            let first = painted.next().unwrap_or_default();
            let line = format!("    {}{pad}   {first}", self.line(&row.name));
            out.push(line.trim_end().to_owned());
            out.extend(painted.map(|line| format!("{}{line}", " ".repeat(hang))));
        }
    }

    /// Writes a paragraph wrapped at the width, indented by `indent` spaces.
    pub(crate) fn paragraph(&self, out: &mut Vec<String>, indent: usize, text: &str, style: Style) {
        let room = self.width.saturating_sub(indent).max(20);
        for line in text.lines() {
            for line in wrap(line, room) {
                let line = self.line(&[span(style, line)]);
                out.push(
                    format!("{}{line}", " ".repeat(indent))
                        .trim_end()
                        .to_owned(),
                );
            }
        }
    }
}

/// Returns the width of spans in characters.
pub(crate) fn len(spans: &[Span]) -> usize {
    spans.iter().map(|span| span.text.chars().count()).sum()
}

/// Wraps text at a width, breaking between words. A word longer than the width gets a line of
/// its own.
pub(crate) fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let count = line.chars().count();
        if count > 0 && count + 1 + word.chars().count() > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    lines.push(line);
    lines
}
