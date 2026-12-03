//! Styled spans, aligned rows, wrapped paragraphs, and the blocks behind usage and examples.

use incur::help::{Colors, Terminal};

use crate::theme::{Style, Theme};

/// Text in one style.
#[derive(Clone)]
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
    /// The colors the terminal can show.
    colors: Colors,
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
            colors: terminal.colors,
            theme,
            width: width.min(max_width).max(40),
        }
    }

    /// Paints a span, with `bg` behind it when it has no background of its own.
    fn paint(&self, span: &Span, bg: Option<crate::theme::Color>) -> String {
        if self.color {
            span.style.on(bg).downsample(self.colors).paint(&span.text)
        } else {
            span.text.clone()
        }
    }

    /// Joins painted spans into a line.
    pub(crate) fn line(&self, spans: &[Span]) -> String {
        merge(spans)
            .iter()
            .map(|span| self.paint(span, None))
            .collect()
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

    /// Writes lines in a block with the theme's code block background, padded by a blank row
    /// above and below and two columns on each side. Lines too long for the block end in `…`,
    /// since a line the terminal wraps breaks the block. Without color or a background, lines
    /// are indented instead, and kept whole.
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
        // Two columns of margin and two of padding on each side.
        let room = self.width.saturating_sub(6).max(1);
        let lines = lines
            .iter()
            .map(|spans| truncate(spans, room))
            .collect::<Vec<_>>();
        let width = lines.iter().map(|spans| len(spans)).max().unwrap_or(0);
        let pad = |count: usize| self.paint(&span(Style::new(), " ".repeat(count)), Some(bg));
        let blank = format!("  {}", pad(width + 4));
        out.push(blank.clone());
        for spans in &lines {
            let text = merge(spans)
                .iter()
                .map(|span| self.paint(span, Some(bg)))
                .collect::<String>();
            out.push(format!("  {}{text}{}", pad(2), pad(width - len(spans) + 2)));
        }
        out.push(blank);
    }

    /// Writes rows with an aligned first column, at least `column` wide, and descriptions
    /// wrapped with a hanging indent. The column leaves descriptions at least 20 columns; a
    /// longer name gets a line of its own, with its description below.
    pub(crate) fn rows(
        &self,
        out: &mut Vec<String>,
        rows: &[Row],
        description: Style,
        column: usize,
    ) {
        let limit = self.width.saturating_sub(4 + 3 + 20);
        let fitting = rows
            .iter()
            .map(|row| len(&row.name))
            .filter(|len| *len <= limit);
        let column = column.min(limit).max(fitting.max().unwrap_or(0));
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
            let indent = " ".repeat(hang);
            if len(&row.name) > column {
                out.push(format!("    {}", self.line(&row.name)));
                let painted = painted.into_iter().filter(|line| !line.is_empty());
                out.extend(painted.map(|line| format!("{indent}{line}")));
                continue;
            }
            let pad = " ".repeat(column - len(&row.name));
            let mut painted = painted.into_iter();
            let first = painted.next().unwrap_or_default();
            let line = format!("    {}{pad}   {first}", self.line(&row.name));
            out.push(line.trim_end().to_owned());
            out.extend(painted.map(|line| format!("{indent}{line}")));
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

/// Returns the width of the first column of rows.
pub(crate) fn width(rows: &[Row]) -> usize {
    rows.iter().map(|row| len(&row.name)).max().unwrap_or(0)
}

/// Joins neighboring spans in the same style, so a line has fewer escape codes.
fn merge(spans: &[Span]) -> Vec<Span> {
    let mut merged: Vec<Span> = Vec::new();
    for next in spans.iter().filter(|span| !span.text.is_empty()) {
        match merged.last_mut() {
            Some(last) if last.style == next.style => last.text.push_str(&next.text),
            _ => merged.push(next.clone()),
        }
    }
    merged
}

/// Shortens spans to `room` characters, ending in `…` when they are longer.
fn truncate(spans: &[Span], room: usize) -> Vec<Span> {
    if len(spans) <= room {
        return spans.to_vec();
    }
    let mut left = room.saturating_sub(1);
    let mut kept = Vec::new();
    for span in spans {
        let text = span.text.chars().take(left).collect::<String>();
        left -= text.chars().count();
        kept.push(Span {
            style: span.style,
            text,
        });
        if left == 0 {
            kept.push(Span {
                style: span.style,
                text: "…".into(),
            });
            break;
        }
    }
    kept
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
