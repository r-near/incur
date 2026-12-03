//! Styled errors.

use incur::Failure;

use crate::help::command_line;
use crate::paint::{Painter, Row, span};

/// Renders an error: a badge with the code, the message and field errors, the hint, and the
/// suggested commands.
pub(crate) fn render(painter: &Painter<'_>, failure: &Failure) -> String {
    let theme = painter.theme;
    let error = &failure.error;
    let mut out = vec![String::new()];
    let mut badge = vec![span(theme.error_badge, " ERROR ")];
    if error.code != "UNKNOWN" && error.code != "COMMAND_NOT_FOUND" {
        badge.push(span(theme.placeholder, format!(" {}", error.code)));
    }
    out.push(format!("  {}", painter.line(&badge)));
    out.push(String::new());
    painter.paragraph(&mut out, 2, &error.message, theme.error_message);
    for field in error.field_errors.iter().flatten() {
        let path = if field.path.is_empty() {
            String::new()
        } else {
            format!("{}: ", field.path)
        };
        painter.paragraph(
            &mut out,
            4,
            &format!("{path}{}", field.message),
            theme.description,
        );
    }
    if let Some(hint) = error.hint.as_ref().filter(|hint| !hint.is_empty()) {
        out.push(String::new());
        painter.paragraph(&mut out, 2, hint, theme.hint);
    }
    if let Some(suggestions) = failure
        .suggestions
        .as_ref()
        .filter(|s| !s.commands.is_empty())
    {
        out.push(String::new());
        out.push(format!(
            "  {}",
            painter.line(&[span(theme.placeholder, suggestions.label.clone())])
        ));
        out.push(String::new());
        let rows = suggestions
            .commands
            .iter()
            .map(|suggestion| Row {
                name: command_line(painter, &failure.program, &suggestion.command),
                description: suggestion
                    .description
                    .as_ref()
                    .map(|description| format!("# {description}"))
                    .unwrap_or_default(),
                suffix: None,
            })
            .collect::<Vec<_>>();
        painter.rows(&mut out, &rows, theme.comment);
    }
    out.push(String::new());
    out.join("\n")
}
