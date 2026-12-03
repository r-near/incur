//! Styled help.

use incur::help::{Entry, Flag, Help, Kind, Token};

use crate::Globals;
use crate::paint::{Painter, Row, Span, span, width};
use crate::theme::{Style, Theme};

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
            // An argument's name is in kebab case, as in the usage line.
            let name = match problem
                .label
                .strip_prefix('<')
                .and_then(|l| l.split_once('>'))
            {
                Some((name, path)) => format!("<{}>{path}", label(name)),
                None => problem.label.clone(),
            };
            let text = if problem.missing {
                format!("missing {name}")
            } else {
                format!("invalid {name}: {}", problem.message)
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
        .map(|tokens| {
            spaced(
                tokens
                    .iter()
                    .flat_map(|token| words(theme, token))
                    .collect(),
            )
        })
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
        // Words after the program that name the command or one it lists are commands.
        let mut commands = help.name.split(' ').skip(1).collect::<Vec<_>>();
        commands.extend(help.commands.iter().map(|entry| entry.name.as_str()));
        let mut lines = Vec::new();
        for (index, example) in help.examples.iter().enumerate() {
            if index > 0 {
                lines.push(Vec::new());
            }
            if let Some(description) = &example.description {
                lines.push(vec![span(theme.comment, format!("# {description}"))]);
            }
            lines.push(command_line(
                painter,
                program(&help.name),
                &commands,
                &example.command,
            ));
        }
        painter.block(&mut out, &lines);
    }
    let args = help
        .args
        .iter()
        .map(|arg| Row {
            name: vec![
                span(theme.argument, label(&arg.name)),
                span(theme.placeholder, format!(" {}", arg.value)),
            ],
            description: arg.description.clone().unwrap_or_default(),
            suffix: (!arg.required).then(|| span(theme.default, "(optional)")),
        })
        .collect::<Vec<_>>();
    let commands = help
        .commands
        .iter()
        .chain(&help.integrations)
        .map(|entry| Row {
            name: entry_usage(theme, entry),
            description: entry.description.clone().unwrap_or_default(),
            suffix: None,
        })
        .collect::<Vec<_>>();
    let options = flags(painter, &help.options);
    let custom_globals = flags(painter, &help.custom_globals);
    let global_flags = match globals {
        Globals::Full => flags(painter, &help.global_flags),
        Globals::Compact => Vec::new(),
    };
    let env = help
        .env
        .iter()
        .map(|var| Row {
            name: vec![span(theme.flag, var.name.clone())],
            description: var.details(),
            suffix: None,
        })
        .collect::<Vec<_>>();
    // Every section's descriptions start in one column, as in fang, when that leaves them 40
    // columns; on a narrow terminal, each section has its own.
    let column = [
        &args,
        &commands,
        &options,
        &custom_globals,
        &global_flags,
        &env,
    ]
    .into_iter()
    .map(|rows| width(rows))
    .max()
    .unwrap_or(0);
    let column = if painter.width >= column + 7 + 40 {
        column
    } else {
        0
    };
    let section = |out: &mut Vec<String>, title: &str, rows: &[Row]| {
        if !rows.is_empty() {
            painter.title(out, title);
            painter.rows(out, rows, theme.description, column);
        }
    };
    section(&mut out, "arguments", &args);
    section(&mut out, "commands", &commands);
    section(&mut out, "flags", &options);
    if !help.custom_globals.is_empty() || !help.global_flags.is_empty() {
        painter.title(&mut out, "global flags");
        let column = column.max(width(&custom_globals)).max(width(&global_flags));
        painter.rows(&mut out, &custom_globals, theme.description, column);
        painter.rows(&mut out, &global_flags, theme.description, column);
        if globals == Globals::Compact {
            let names = help
                .global_flags
                .iter()
                .map(|flag| flag.names.join(" "))
                .collect::<Vec<_>>()
                .join("  ");
            painter.paragraph(&mut out, 4, &names, theme.flag);
        }
    }
    section(&mut out, "environment", &env);
    if let Some(hint) = &help.hint {
        out.push(String::new());
        painter.paragraph(&mut out, 2, hint, theme.hint);
    }
    out.push(String::new());
    out.join("\n")
}

/// Returns the program name of a command path: its first word.
pub(crate) fn program(path: &str) -> &str {
    path.split(' ').next().unwrap_or(path)
}

/// Returns an argument name in kebab case, such as `json-args` for `jsonArgs` or `json_args`.
/// A variadic argument keeps its `...`, and the values of an enum (`a|b`) are left alone.
pub(crate) fn label(name: &str) -> String {
    if name.contains('|') {
        return name.to_owned();
    }
    let mut label = String::new();
    for (index, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if index > 0 {
                label.push('-');
            }
            label.push(c.to_ascii_lowercase());
        } else if c == '_' {
            label.push('-');
        } else {
            label.push(c);
        }
    }
    label
}

/// Returns the styled words of a usage token: the program, then command words and required
/// arguments as commands, and optional parts dimmed.
fn words(theme: &Theme, token: &Token) -> Vec<Span> {
    match token {
        Token::Program(path) => {
            let mut words = path.split(' ');
            let mut spans = vec![span(theme.program, words.next().unwrap_or_default())];
            spans.extend(words.map(|word| span(theme.command, word)));
            spans
        }
        Token::Arg { name, required } => {
            let style = if *required {
                theme.command
            } else {
                theme.optional
            };
            let name = label(name);
            let text = if *required {
                format!("<{name}>")
            } else {
                format!("[{name}]")
            };
            vec![span(style, text)]
        }
        Token::Flag(_) => vec![span(theme.flag, token.text())],
        Token::Options => vec![span(theme.optional, "[--flags]")],
        Token::Commands | Token::Or => vec![span(theme.optional, token.text())],
        _ => vec![span(theme.placeholder, token.text())],
    }
}

/// Puts a space before each word after the first, in the word's own style, so a run of words
/// in one style reads as one.
fn spaced(words: Vec<Span>) -> Vec<Span> {
    let mut spans = Vec::new();
    for word in words {
        if !spans.is_empty() {
            spans.push(span(word.style, " "));
        }
        spans.push(word);
    }
    spans
}

/// Returns a command list row's name: the command and the usage after it, as on its usage
/// line.
fn entry_usage(theme: &Theme, entry: &Entry) -> Vec<Span> {
    let mut words = vec![span(theme.command, entry.name.clone())];
    match entry.kind {
        Kind::Group => words.extend(self::words(theme, &Token::Commands)),
        Kind::Command => {
            for arg in &entry.args {
                words.extend(self::words(
                    theme,
                    &Token::Arg {
                        name: arg.name.clone(),
                        required: arg.required,
                    },
                ));
            }
            if !entry.options.is_empty() {
                words.extend(self::words(theme, &Token::Options));
            }
        }
        _ => {}
    }
    spaced(words)
}

/// Styles a command line: the program, the leading words that name commands, then flags,
/// quoted strings, and arguments.
pub(crate) fn command_line(
    painter: &Painter<'_>,
    program: &str,
    commands: &[&str],
    command: &str,
) -> Vec<Span> {
    let theme = painter.theme;
    let mut words = Vec::new();
    let mut rest = command.split_whitespace().peekable();
    if let Some(first) = rest.next_if_eq(&program) {
        words.push(span(theme.program, first));
    }
    let mut leading = true;
    for word in rest {
        leading &= commands.contains(&word);
        let style = if leading {
            theme.command
        } else if word.starts_with('-') {
            theme.flag
        } else if word.starts_with('"') || word.starts_with('\'') {
            theme.quoted
        } else {
            theme.argument
        };
        words.push(span(style, word));
    }
    let mut spans = Vec::new();
    for word in words {
        if !spans.is_empty() {
            spans.push(span(Style::new(), " "));
        }
        spans.push(word);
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
