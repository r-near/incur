//! Styled help in the spirit of Go's fang: `cargo run -p incur --example styled -- --help`.
//!
//! [`Cli::help_renderer`] hands the renderer incur's help as data, so styling is a pure function
//! of [`Help`]: uppercase section titles, an accented program name, dimmed placeholders and
//! comments, wrapped descriptions with a hanging indent, and an error block above the usage when
//! validation fails. It uses plain ANSI escapes and honors `NO_COLOR`.

use incur::help::{Flag, Help, Token};
use incur::{Cli, Command, Context, Schema};
use serde::Deserialize;
use serde_json::json;

/// ANSI styles for each part of the help.
struct Theme {
    /// Section titles.
    title: &'static str,
    /// The program and command names.
    program: &'static str,
    /// Flags and their placeholders.
    flag: &'static str,
    /// Placeholders, comments, and defaults.
    dimmed: &'static str,
    /// Quoted strings in examples.
    quoted: &'static str,
    /// The error header.
    error: &'static str,
}

/// The default theme.
const THEME: Theme = Theme {
    title: "1;38;5;212",
    program: "1;38;5;105",
    flag: "38;5;156",
    dimmed: "38;5;244",
    quoted: "38;5;222",
    error: "1;38;5;231;48;5;203",
};

/// Paints help with the theme.
struct Painter {
    /// Whether to write escapes.
    color: bool,
    /// The line width to wrap at.
    width: usize,
}

impl Painter {
    /// Wraps `text` in an ANSI style.
    fn paint(&self, style: &str, text: &str) -> String {
        if self.color && !text.is_empty() {
            format!("\x1b[{style}m{text}\x1b[0m")
        } else {
            text.to_owned()
        }
    }

    /// Writes a section title.
    fn title(&self, out: &mut Vec<String>, title: &str) {
        out.push(String::new());
        out.push(format!(
            "  {}",
            self.paint(THEME.title, &title.to_uppercase())
        ));
        out.push(String::new());
    }

    /// Writes aligned rows: a styled first column and a description wrapped with a hanging
    /// indent.
    fn rows(&self, out: &mut Vec<String>, rows: &[(String, String, String)]) {
        let width = rows
            .iter()
            .map(|(plain, _, _)| plain.chars().count())
            .max()
            .unwrap_or(0);
        let hang = 4 + width + 3;
        for (plain, styled, description) in rows {
            let pad = " ".repeat(width - plain.chars().count());
            let mut lines = wrap(description, self.width.saturating_sub(hang).max(20)).into_iter();
            let first = lines.next().unwrap_or_default();
            out.push(format!("    {styled}{pad}   {first}").trim_end().to_owned());
            for line in lines {
                out.push(format!("{}{line}", " ".repeat(hang)));
            }
        }
    }

    /// Styles a usage line.
    fn usage(&self, tokens: &[Token]) -> String {
        tokens
            .iter()
            .map(|token| match token {
                Token::Program(name) => self.paint(THEME.program, name),
                Token::Arg { .. } => token.text(),
                Token::Flag(_) => self.paint(THEME.flag, &token.text()),
                Token::Options => self.paint(THEME.dimmed, "[--flags]"),
                _ => self.paint(THEME.dimmed, &token.text()),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Styles an example command line: the program, then flags and quoted strings.
    fn example(&self, program: &str, command: &str) -> String {
        let rest = command.strip_prefix(program).unwrap_or(command);
        let words = rest.split_whitespace().map(|word| {
            if word.starts_with('-') {
                self.paint(THEME.flag, word)
            } else if word.starts_with('"') || word.starts_with('\'') {
                self.paint(THEME.quoted, word)
            } else {
                word.to_owned()
            }
        });
        std::iter::once(self.paint(THEME.program, program))
            .chain(words)
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Rows for a list of flags.
    fn flags(&self, flags: &[Flag]) -> Vec<(String, String, String)> {
        flags
            .iter()
            .map(|flag| {
                let names = flag.names.join(" ");
                let (plain, styled) = match &flag.value {
                    Some(value) => (
                        format!("{names} {value}"),
                        format!(
                            "{} {}",
                            self.paint(THEME.flag, &names),
                            self.paint(THEME.dimmed, value)
                        ),
                    ),
                    None => (names.clone(), self.paint(THEME.flag, &names)),
                };
                let mut description = flag.description.clone();
                if flag.deprecated {
                    description.insert_str(0, "(deprecated) ");
                }
                if let Some(default) = &flag.default {
                    description = format!("{description} ({default})");
                }
                (plain, styled, description)
            })
            .collect()
    }

    /// Renders help.
    fn render(&self, help: &Help) -> String {
        let mut out = Vec::new();
        if let Some(problems) = &help.problems {
            out.push(String::new());
            out.push(format!("  {}", self.paint(THEME.error, " ERROR ")));
            out.push(String::new());
            for problem in problems {
                if problem.missing {
                    out.push(format!("    missing {}", problem.label));
                } else {
                    out.push(format!(
                        "    invalid {}: {}",
                        problem.label, problem.message
                    ));
                }
            }
        }
        out.push(String::new());
        let mut lead = help
            .description
            .clone()
            .unwrap_or_else(|| help.name.clone());
        if let Some(version) = &help.version {
            lead = format!(
                "{lead} {}",
                self.paint(THEME.dimmed, &format!("v{version}"))
            );
        }
        out.push(format!("  {lead}"));

        self.title(&mut out, "usage");
        for tokens in &help.usage {
            out.push(format!("    {}", self.usage(tokens)));
        }
        if !help.aliases.is_empty() {
            out.push(String::new());
            out.push(format!(
                "    {} {}",
                self.paint(THEME.dimmed, "aliases:"),
                help.aliases.join(", ")
            ));
        }
        if !help.examples.is_empty() {
            self.title(&mut out, "examples");
            for (index, example) in help.examples.iter().enumerate() {
                if index > 0 {
                    out.push(String::new());
                }
                if let Some(description) = &example.description {
                    out.push(format!(
                        "    {}",
                        self.paint(THEME.dimmed, &format!("# {description}"))
                    ));
                }
                out.push(format!(
                    "    {}",
                    self.example(&help.name, &example.command)
                ));
            }
        }
        if !help.args.is_empty() {
            self.title(&mut out, "arguments");
            let rows = help
                .args
                .iter()
                .map(|arg| {
                    let plain = format!("{} {}", arg.name, arg.value);
                    let styled = format!("{} {}", arg.name, self.paint(THEME.dimmed, &arg.value));
                    (plain, styled, arg.description.clone().unwrap_or_default())
                })
                .collect::<Vec<_>>();
            self.rows(&mut out, &rows);
        }
        let commands = help.commands.iter().chain(&help.integrations);
        let rows = commands
            .map(|entry| {
                let styled = self.paint(THEME.program, &entry.name);
                (
                    entry.name.clone(),
                    styled,
                    entry.description.clone().unwrap_or_default(),
                )
            })
            .collect::<Vec<_>>();
        if !rows.is_empty() {
            self.title(&mut out, "commands");
            self.rows(&mut out, &rows);
        }
        if !help.options.is_empty() {
            self.title(&mut out, "flags");
            self.rows(&mut out, &self.flags(&help.options));
        }
        let globals = help
            .custom_globals
            .iter()
            .chain(&help.global_flags)
            .cloned();
        let globals = globals.collect::<Vec<_>>();
        if !globals.is_empty() {
            self.title(&mut out, "global flags");
            self.rows(&mut out, &self.flags(&globals));
        }
        if !help.env.is_empty() {
            self.title(&mut out, "environment");
            let rows = help
                .env
                .iter()
                .map(|var| {
                    let styled = self.paint(THEME.flag, &var.name);
                    (var.name.clone(), styled, var.details())
                })
                .collect::<Vec<_>>();
            self.rows(&mut out, &rows);
        }
        if let Some(hint) = &help.hint {
            out.push(String::new());
            out.push(format!("  {}", self.paint(THEME.dimmed, hint)));
        }
        out.push(String::new());
        out.join("\n")
    }
}

/// Wraps text at a width, breaking between words.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > width {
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

/// Renders help in color, unless `NO_COLOR` is set, at the terminal width (`COLUMNS`), capped
/// at 100.
pub(crate) fn render(help: &Help) -> String {
    let painter = Painter {
        color: std::env::var_os("NO_COLOR").is_none(),
        width: std::env::var("COLUMNS")
            .ok()
            .and_then(|columns| columns.parse().ok())
            .unwrap_or(80usize)
            .min(100),
    };
    painter.render(help)
}

#[derive(Deserialize, Schema)]
struct Args {
    /// Where to deploy: an environment name such as staging or prod
    target: String,
}

#[derive(Deserialize, Schema)]
struct Options {
    /// How many replicas to run once the new build passes its health checks
    #[serde(default = "one")]
    replicas: f64,
    /// Roll out gradually
    canary: Option<bool>,
}

/// The default replica count.
fn one() -> f64 {
    1.0
}

/// A small CLI with styled help.
pub(crate) fn cli() -> Cli {
    let pr = Cli::new("pr")
        .description("Work with pull requests")
        .command(
            "merge",
            Command::new()
                .description("Merge a pull request")
                .run(|_: Context| json!({ "merged": true })),
        );
    Cli::new("ship")
        .description("Ship builds to your servers")
        .version("1.0.0")
        .update(false)
        .help_renderer(render)
        .command(
            "deploy",
            Command::new()
                .description("Deploy a build")
                .example("prod --replicas 3", Some("Deploy to production"))
                .example("staging --canary", Some("Try a canary on staging"))
                .run(|c: Context<Args, Options>| {
                    json!({ "target": c.args.target, "replicas": c.options.replicas, "canary": c.options.canary })
                }),
        )
        .group(pr)
}

fn main() {
    cli().serve();
}
