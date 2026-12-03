//! Styled help.

use incur::help::{Flag, Help, Token};

use crate::Globals;
use crate::paint::{Painter, Row, Span, span};

/// Renders help.
pub(crate) fn render(painter: &Painter<'_>, help: &Help, globals: Globals) -> String {
    let theme = painter.theme;
    let mut out = vec![String::new()];
    if let Some(problems) = &help.problems {
        out.push(format!(
            "  {}",
            painter.line(&[span(theme.error_badge, " ERROR ")])
        ));
        out.push(String::new());
        for problem in problems {
            let text = if problem.missing {
                format!("missing {}", problem.label)
            } else {
                format!("invalid {}: {}", problem.label, problem.message)
            };
            painter.paragraph(&mut out, 4, &text, theme.error_message);
        }
        out.push(String::new());
    }
    let mut lead = vec![match &help.description {
        Some(description) => span(theme.description, description.clone()),
        None => span(theme.program, help.name.clone()),
    }];
    if let Some(version) = &help.version {
        lead.push(span(theme.description, " "));
        lead.push(span(theme.placeholder, format!("v{version}")));
    }
    out.push(format!("  {}", painter.line(&lead)));

    painter.title(&mut out, "usage");
    let usage = help
        .usage
        .iter()
        .map(|tokens| usage(painter, tokens))
        .collect::<Vec<_>>();
    painter.block(&mut out, &usage);
    if !help.aliases.is_empty() {
        out.push(String::new());
        out.push(format!(
            "  {}",
            painter.line(&[
                span(theme.placeholder, "aliases: "),
                span(theme.command, help.aliases.join(", ")),
            ])
        ));
    }
    if !help.examples.is_empty() {
        painter.title(&mut out, "examples");
        let mut lines = Vec::new();
        for (index, example) in help.examples.iter().enumerate() {
            if index > 0 {
                lines.push(Vec::new());
            }
            if let Some(description) = &example.description {
                lines.push(vec![span(theme.comment, format!("# {description}"))]);
            }
            lines.push(command_line(painter, &help.name, &example.command));
        }
        painter.block(&mut out, &lines);
    }
    if !help.args.is_empty() {
        painter.title(&mut out, "arguments");
        let rows = help
            .args
            .iter()
            .map(|arg| Row {
                name: vec![
                    span(theme.argument, arg.name.clone()),
                    span(theme.placeholder, format!(" {}", arg.value)),
                ],
                description: arg.description.clone().unwrap_or_default(),
                suffix: (!arg.required).then(|| span(theme.default, "(optional)")),
            })
            .collect::<Vec<_>>();
        painter.rows(&mut out, &rows, theme.description);
    }
    let rows = help
        .commands
        .iter()
        .chain(&help.integrations)
        .map(|entry| Row {
            name: vec![span(theme.command, entry.name.clone())],
            description: entry.description.clone().unwrap_or_default(),
            suffix: None,
        })
        .collect::<Vec<_>>();
    if !rows.is_empty() {
        painter.title(&mut out, "commands");
        painter.rows(&mut out, &rows, theme.description);
    }
    if !help.options.is_empty() {
        painter.title(&mut out, "flags");
        painter.rows(&mut out, &flags(painter, &help.options), theme.description);
    }
    if !help.custom_globals.is_empty() || !help.global_flags.is_empty() {
        painter.title(&mut out, "global flags");
        let mut rows = flags(painter, &help.custom_globals);
        match globals {
            Globals::Full => rows.extend(flags(painter, &help.global_flags)),
            Globals::Compact => {
                painter.rows(&mut out, &rows, theme.description);
                rows.clear();
                let names = help
                    .global_flags
                    .iter()
                    .map(|flag| flag.names.join(" "))
                    .collect::<Vec<_>>()
                    .join("  ");
                painter.paragraph(&mut out, 4, &names, theme.flag);
            }
        }
        painter.rows(&mut out, &rows, theme.description);
    }
    if !help.env.is_empty() {
        painter.title(&mut out, "environment");
        let rows = help
            .env
            .iter()
            .map(|var| Row {
                name: vec![span(theme.flag, var.name.clone())],
                description: var.details(),
                suffix: None,
            })
            .collect::<Vec<_>>();
        painter.rows(&mut out, &rows, theme.description);
    }
    if let Some(hint) = &help.hint {
        out.push(String::new());
        painter.paragraph(&mut out, 2, hint, theme.hint);
    }
    out.push(String::new());
    out.join("\n")
}

/// Styles a usage line.
fn usage(painter: &Painter<'_>, tokens: &[Token]) -> Vec<Span> {
    let theme = painter.theme;
    let mut spans = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        if index > 0 {
            spans.push(span(theme.description, " "));
        }
        spans.push(match token {
            Token::Program(name) => span(theme.program, name.clone()),
            Token::Arg { .. } => span(theme.argument, token.text()),
            Token::Flag(_) => span(theme.flag, token.text()),
            Token::Options => span(theme.placeholder, "[--flags]"),
            _ => span(theme.placeholder, token.text()),
        });
    }
    spans
}

/// Styles a command line: the program, then flags, quoted strings, and arguments.
pub(crate) fn command_line(painter: &Painter<'_>, program: &str, command: &str) -> Vec<Span> {
    let theme = painter.theme;
    let (program, rest) = command
        .strip_prefix(program)
        .map_or(("", command), |rest| (program, rest));
    let mut spans = Vec::new();
    if !program.is_empty() {
        spans.push(span(theme.program, program));
    }
    for word in rest.split_whitespace() {
        if !spans.is_empty() {
            spans.push(span(theme.description, " "));
        }
        let style = if word.starts_with('-') {
            theme.flag
        } else if word.starts_with('"') || word.starts_with('\'') {
            theme.quoted
        } else {
            theme.argument
        };
        spans.push(span(style, word));
    }
    spans
}

/// Rows for flags: short names first, the value placeholder, and the default after the
/// description.
fn flags(painter: &Painter<'_>, flags: &[Flag]) -> Vec<Row> {
    let theme = painter.theme;
    flags
        .iter()
        .map(|flag| {
            let mut names = flag.names.clone();
            names.sort_by_key(|name| name.starts_with("--"));
            let mut name = vec![span(theme.flag, names.join(" "))];
            if let Some(value) = &flag.value {
                name.push(span(theme.placeholder, format!(" {value}")));
            }
            let mut description = flag.description.clone();
            if flag.deprecated {
                description.insert_str(0, "(deprecated) ");
            }
            Row {
                name,
                description,
                suffix: flag
                    .default
                    .as_ref()
                    .map(|default| span(theme.default, format!("({default})"))),
            }
        })
        .collect()
}
