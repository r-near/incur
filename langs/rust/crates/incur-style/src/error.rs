//! Styled errors.

use incur::Failure;

use crate::Badge;
use crate::help::command_line;
use crate::paint::{Painter, Row, span};

/// Renders an error: a badge with the code, the message and field errors, the hint, and the
/// suggested commands, or how to get help for a usage error without any.
pub(crate) fn render(painter: &Painter<'_>, failure: &Failure, badges: &[Badge]) -> String {
    let theme = painter.theme;
    let error = &failure.error;
    let mut out = vec![String::new()];
    let badge = match badges.iter().find(|badge| badge.code == error.code) {
        Some(badge) => vec![span(badge.style, format!(" {} ", badge.label))],
        None if error.code == "UNKNOWN" || error.code == "COMMAND_NOT_FOUND" => {
            vec![span(theme.error_badge, " ERROR ")]
        }
        None => vec![
            span(theme.error_badge, " ERROR "),
            span(theme.placeholder, format!(" {}", error.code)),
        ],
    };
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
    let program = failure.program.as_str();
    let suggestions = failure
        .suggestions
        .as_ref()
        .filter(|suggestions| !suggestions.commands.is_empty());
    if let Some(suggestions) = suggestions {
        out.push(String::new());
        out.push(format!(
            "  {}",
            painter.line(&[span(theme.placeholder, suggestions.label.clone())])
        ));
        out.push(String::new());
        let rows = suggestions
            .commands
            .iter()
            .map(|suggestion| {
                // A suggestion names a command first.
                let first = suggestion
                    .command
                    .split_whitespace()
                    .find(|word| *word != program)
                    .filter(|word| !word.starts_with('-'));
                Row {
                    name: command_line(
                        painter,
                        program,
                        &first.into_iter().collect::<Vec<_>>(),
                        &suggestion.command,
                    ),
                    description: suggestion
                        .description
                        .as_ref()
                        .map(|description| format!("# {description}"))
                        .unwrap_or_default(),
                    suffix: None,
                }
            })
            .collect::<Vec<_>>();
        painter.rows(&mut out, &rows, theme.comment, 0);
    } else if failure.usage {
        let path = failure.command.as_deref().filter(|path| !path.is_empty());
        let command = [Some(program), path, Some("--help")]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        let words = command.split(' ').skip(1).collect::<Vec<_>>();
        let mut line = vec![span(theme.description, "Try ")];
        line.extend(command_line(
            painter,
            program,
            &words[..words.len() - 1],
            &command,
        ));
        line.push(span(theme.description, " for usage."));
        out.push(String::new());
        out.push(format!("  {}", painter.line(&line)));
    }
    out.push(String::new());
    out.join("\n")
}
