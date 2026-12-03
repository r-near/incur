//! Help text for command groups and commands.
//!
//! Help is built as data first: a [`Help`] holds every section incur prints, already resolved
//! (sorted, with defaults and environment values filled in). [`Help::render`] prints it as plain
//! text, and [`Cli::help_renderer`](crate::Cli::help_renderer) replaces that on a terminal, so a
//! CLI can style its help without re-deriving any of it.

use serde_json::Value;

use crate::js;
use crate::schema::Type;

/// A command listed in help output.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Entry {
    /// The command's positional arguments. Empty for groups and fetch commands.
    pub args: Vec<Arg>,
    /// What the command does.
    pub description: Option<String>,
    /// The command's examples. In a [`Help`], each is a full command line, as in
    /// [`Help::examples`]; an entry built on its own holds the arguments after its name. Empty
    /// for groups.
    pub examples: Vec<Example>,
    /// Whether the entry is a command, a group of commands, or a fetch command.
    pub kind: Kind,
    /// The command name, without the path of the group that lists it.
    pub name: String,
    /// The command's options. Empty for groups and fetch commands.
    pub options: Vec<Flag>,
}

impl Entry {
    /// Returns an entry for a command with a name and description and nothing else.
    pub fn new(name: impl Into<String>, description: Option<String>) -> Self {
        Self {
            args: Vec::new(),
            description,
            examples: Vec::new(),
            kind: Kind::Command,
            name: name.into(),
            options: Vec::new(),
        }
    }

    /// Returns the entry of a command: its arguments, options, and examples.
    pub(crate) fn command(
        name: &str,
        description: Option<String>,
        args: Option<&Type>,
        options: Option<&Type>,
        examples: &[Example],
    ) -> Self {
        Self {
            args: args.map(self::args).unwrap_or_default(),
            examples: examples.to_vec(),
            options: options.map(flags).unwrap_or_default(),
            ..Self::new(name, description)
        }
    }

    /// Returns the entry of a group or a fetch command.
    pub(crate) fn of(kind: Kind, name: &str, description: Option<String>) -> Self {
        Self {
            kind,
            ..Self::new(name, description)
        }
    }
}

/// An alternative usage line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Usage {
    /// Arguments shown as `<name>`.
    pub args: Vec<String>,
    /// Options shown as `--name <name>`.
    pub options: Vec<String>,
    /// Text before the command, such as `cat file.txt |`.
    pub prefix: Option<String>,
    /// Text after the command, such as `| head`.
    pub suffix: Option<String>,
}

/// A formatted usage example: the arguments after the command name and a description.
#[derive(Clone, Debug, PartialEq)]
pub struct Example {
    /// The arguments and options after the command name. In a [`Help`], the full command line.
    pub command: String,
    /// What the example shows.
    pub description: Option<String>,
}

/// Looks up an environment variable.
pub type EnvSource<'a> = dyn Fn(&str) -> Option<String> + 'a;

/// Options for [`format_root`] and [`format_command`].
#[derive(Clone, Copy, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Independent display switches, set by name at call sites."
)]
pub struct Options<'a> {
    /// Alternative binary names.
    pub aliases: &'a [String],
    /// Positional arguments schema.
    pub args: Option<&'a Type>,
    /// Subcommands to list.
    pub commands: Option<&'a [Entry]>,
    /// Config file flag name, such as `config`.
    pub config_flag: Option<&'a str>,
    /// Description.
    pub description: Option<&'a str>,
    /// Environment variables schema.
    pub env: Option<&'a Type>,
    /// Environment lookup for showing which variables are set.
    pub env_source: Option<&'a EnvSource<'a>>,
    /// Usage examples.
    pub examples: Option<&'a [Example]>,
    /// Global options schema.
    pub globals: Option<&'a Type>,
    /// Built-in commands to leave out of the integrations list, such as ones a registered command
    /// shadows.
    pub hide_builtins: &'a [&'a str],
    /// Hide the global options section.
    pub hide_global_options: bool,
    /// Hide the MCP integration and the `--mcp` flag.
    pub hide_mcp: bool,
    /// Hide the skills integration.
    pub hide_skills: bool,
    /// Hide the root `--update` flag.
    pub hide_update: bool,
    /// Text shown after examples.
    pub hint: Option<&'a str>,
    /// Options schema.
    pub options: Option<&'a Type>,
    /// Whether to show root-only integrations and flags.
    pub root: bool,
    /// Alternative usage lines.
    pub usage: &'a [Usage],
    /// Version shown in the title.
    pub version: Option<&'a str>,
}

/// What a [`Help`] describes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Kind {
    /// A command group: its title, usage, subcommands, and global options.
    Group,
    /// A command: every section.
    Command,
    /// A fetch command: a URL path argument and curl-style request options.
    Fetch,
}

/// How many colors a terminal shows, so a renderer can turn 24-bit colors into ones it has.
#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
#[non_exhaustive]
pub enum Colors {
    /// The 16 ANSI colors.
    Ansi,
    /// The 256-color palette.
    Ansi256,
    /// 24-bit color. The default when the environment does not say.
    #[default]
    TrueColor,
}

impl Colors {
    /// Reads the color depth from the environment, as Charm's colorprofile does without
    /// querying terminfo or tmux: 24-bit for `COLORTERM=truecolor` or `24bit` (outside tmux and
    /// screen), Windows Terminal, and terminals known to support it, such as kitty, Ghostty,
    /// `WezTerm`, and Alacritty; 256 colors for a `TERM` ending in `256color` and for tmux and
    /// screen; the 16 ANSI colors for any other `TERM`; and 24-bit when `TERM` is unset.
    pub(crate) fn from_env(env: &dyn Fn(&str) -> Option<String>) -> Self {
        let Some(term) = env("TERM").filter(|term| !term.is_empty()) else {
            return Self::TrueColor;
        };
        let multiplexer = term.starts_with("tmux") || term.starts_with("screen");
        let colorterm = env("COLORTERM").is_some_and(|value| {
            ["truecolor", "24bit", "yes", "true"].contains(&value.to_lowercase().as_str())
        });
        let known = [
            "alacritty",
            "contour",
            "foot",
            "ghostty",
            "kitty",
            "rio",
            "wezterm",
        ]
        .iter()
        .any(|name| term.contains(name));
        let st = term == "st" || term.starts_with("st-");
        let windows = env("WT_SESSION").is_some_and(|session| !session.is_empty());
        if known || st || windows || term.ends_with("direct") || (colorterm && !multiplexer) {
            Self::TrueColor
        } else if multiplexer || term.ends_with("256color") {
            Self::Ansi256
        } else {
            Self::Ansi
        }
    }
}

/// The terminal output is written to, for renderers that style or wrap it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct Terminal {
    /// Whether color is allowed: `false` when `NO_COLOR` is set to a non-empty value or `TERM`
    /// is `dumb`.
    pub color: bool,
    /// How many colors the terminal shows, from `COLORTERM` and `TERM`.
    pub colors: Colors,
    /// The width in columns from `COLUMNS`, when the environment exports it. Shells often keep
    /// it unexported, so a renderer that wraps should ask the terminal when this is `None`.
    pub width: Option<usize>,
}

impl Terminal {
    /// Reads the terminal from an environment lookup.
    pub(crate) fn from_env(env: &dyn Fn(&str) -> Option<String>) -> Self {
        let no_color = env("NO_COLOR").is_some_and(|value| !value.is_empty());
        let dumb = env("TERM").is_some_and(|term| term == "dumb");
        Self {
            color: !no_color && !dumb,
            colors: Colors::from_env(env),
            width: env("COLUMNS")
                .and_then(|columns| columns.trim().parse().ok())
                .filter(|width| *width > 0),
        }
    }
}

/// One part of a usage line. Parts are separated by single spaces.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum Token {
    /// The command path, such as `my-cli pr list`.
    Program(String),
    /// A positional argument: `<name>` when required, `[name]` when optional. The name ends
    /// with `...` for a variadic argument, and lists the values of an enum (`a|b`).
    Arg {
        /// The argument label.
        name: String,
        /// Whether the argument is required.
        required: bool,
    },
    /// An option with a value, from a custom usage line: `--name <name>`.
    Flag(String),
    /// `[options]`: the command takes options.
    Options,
    /// `|` between alternatives.
    Or,
    /// `<command>`: a subcommand.
    Commands,
    /// Text from a custom usage line, such as `cat file.txt |`.
    Text(String),
}

impl Token {
    /// Returns the token as plain text.
    pub fn text(&self) -> String {
        match self {
            Self::Program(name) | Self::Text(name) => name.clone(),
            Self::Arg { name, required } if *required => format!("<{name}>"),
            Self::Arg { name, .. } => format!("[{name}]"),
            Self::Flag(name) => format!("--{name} <{name}>"),
            Self::Options => "[options]".into(),
            Self::Or => "|".into(),
            Self::Commands => "<command>".into(),
        }
    }
}

/// A positional argument.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Arg {
    /// What the argument is.
    pub description: Option<String>,
    /// The argument name.
    pub name: String,
    /// Whether the argument is required.
    pub required: bool,
    /// The argument's schema: its kind, enum values, and constraints.
    pub ty: Type,
    /// The type label, such as `string`, `number`, or `a|b` for an enum.
    pub value: String,
}

/// An option or global flag.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Flag {
    /// The default, shown as `(default: ...)`. `None` when there is none to show.
    pub default: Option<String>,
    /// Whether the option is deprecated.
    pub deprecated: bool,
    /// What the flag does.
    pub description: String,
    /// The spellings, long first: `--save-dev` and `-D`, or `--llms` and `--llms-full`.
    pub names: Vec<String>,
    /// The option's schema: its kind, enum values, and constraints. `None` for incur's
    /// built-in flags.
    pub ty: Option<Type>,
    /// The value placeholder, such as `string` or `toon|json|yaml|md|jsonl`. `None` for flags
    /// that take no value.
    pub value: Option<String>,
}

impl Flag {
    /// Returns the flag column as plain text: `--save-dev, -D <string>`.
    pub fn text(&self) -> String {
        let names = self.names.join(", ");
        match &self.value {
            Some(value) => format!("{names} <{value}>"),
            None => names,
        }
    }

    /// Returns the description with the deprecation prefix and the default.
    pub fn details(&self) -> String {
        let prefix = if self.deprecated { "[deprecated] " } else { "" };
        match &self.default {
            Some(default) => format!("{prefix}{} (default: {default})", self.description),
            None => format!("{prefix}{}", self.description),
        }
    }
}

/// An environment variable a command reads.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct EnvVar {
    /// The default value.
    pub default: Option<String>,
    /// What the variable is.
    pub description: String,
    /// The variable name.
    pub name: String,
    /// The current value, redacted to its last four characters, when the variable is set.
    pub set: Option<String>,
}

impl EnvVar {
    /// Returns the description with the current value and the default.
    pub fn details(&self) -> String {
        let mut parts = Vec::new();
        if let Some(set) = &self.set {
            parts.push(format!("set: {set}"));
        }
        if let Some(default) = &self.default {
            parts.push(format!("default: {default}"));
        }
        if parts.is_empty() {
            self.description.clone()
        } else {
            format!("{} ({})", self.description, parts.join(", "))
        }
    }
}

/// Where an input field comes from.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Source {
    /// A positional argument.
    Argument,
    /// A named option.
    Flag,
    /// An environment variable.
    Environment,
}

/// A validation problem listed above the help of a command that failed to validate.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Problem {
    /// The field as the command line spells it: `<name>`, `--times`, or `TOKEN`, with any
    /// nested path after it.
    pub label: String,
    /// The validation message.
    pub message: String,
    /// Whether the field is missing, rather than invalid.
    pub missing: bool,
    /// The field path the error names, such as `times` or `config.port`.
    pub path: String,
    /// Where the field comes from.
    pub source: Source,
}

impl Problem {
    /// Returns the problem as plain text: `Error: missing required option --times`.
    pub fn text(&self) -> String {
        let kind = match self.source {
            Source::Argument => "argument",
            Source::Flag => "option",
            Source::Environment => "environment variable",
        };
        if self.missing {
            format!("Error: missing required {kind} {}", self.label)
        } else if self.source == Source::Environment {
            format!(
                "Error: invalid value for environment variable {}: {}",
                self.label, self.message
            )
        } else {
            format!("Error: invalid value for {}: {}", self.label, self.message)
        }
    }
}

/// Returns examples as full command lines, from the arguments after `name`.
fn full_examples(name: &str, examples: &[Example]) -> Vec<Example> {
    examples
        .iter()
        .map(|example| Example {
            command: if example.command.is_empty() {
                name.to_owned()
            } else {
                format!("{name} {}", example.command)
            },
            description: example.description.clone().filter(|d| !d.is_empty()),
        })
        .collect()
}

/// Returns the entries a help lists, with their examples as full command lines.
fn entries(name: &str, entries: &[Entry]) -> Vec<Entry> {
    entries
        .iter()
        .map(|entry| Entry {
            examples: full_examples(&format!("{name} {}", entry.name), &entry.examples),
            ..entry.clone()
        })
        .collect()
}

/// Help for a command group or a command, as data: what [`format_root`] and [`format_command`]
/// print, section by section. Empty sections are not printed.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Help {
    /// Alternative names: binary aliases at the root, command aliases otherwise.
    pub aliases: Vec<String>,
    /// Positional arguments.
    pub args: Vec<Arg>,
    /// Whether the help is for one of incur's built-in commands: `completions`, `mcp`, or
    /// `skills`, and their subcommands.
    pub builtin: bool,
    /// Subcommands, sorted by name.
    pub commands: Vec<Entry>,
    /// Global options the CLI declares, under "Custom Global Options".
    pub custom_globals: Vec<Flag>,
    /// The description, shown in the title.
    pub description: Option<String>,
    /// Environment variables.
    pub env: Vec<EnvVar>,
    /// Examples, as full command lines.
    pub examples: Vec<Example>,
    /// incur's own flags, under "Global Options", sorted as shown.
    pub global_flags: Vec<Flag>,
    /// Guidance shown after examples.
    pub hint: Option<String>,
    /// Built-in commands, under "Integrations".
    pub integrations: Vec<Entry>,
    /// What the help describes.
    pub kind: Kind,
    /// The command path, such as `my-cli pr list`.
    pub name: String,
    /// Options.
    pub options: Vec<Flag>,
    /// Validation problems, when the help follows a command that failed to validate: `Some`,
    /// possibly empty, after a validation error, and `None` otherwise.
    pub problems: Option<Vec<Problem>>,
    /// The terminal the help is rendered for. incur fills it in before calling a
    /// [`Cli::help_renderer`](crate::Cli::help_renderer); the constructors leave the default.
    pub terminal: Terminal,
    /// Usage lines.
    pub usage: Vec<Vec<Token>>,
    /// The version, shown in the title.
    pub version: Option<String>,
}

impl Help {
    /// Builds the help of a command group.
    pub fn group(name: &str, options: &Options<'_>) -> Self {
        let mut help = Self::new(Kind::Group, name, options);
        help.usage = vec![vec![Token::Program(name.to_owned()), Token::Commands]];
        help.examples = full_examples(name, options.examples.unwrap_or_default());
        help.commands = entries(name, options.commands.unwrap_or_default());
        help.globals(options);
        help
    }

    /// Builds the help of a command.
    pub fn command(name: &str, options: &Options<'_>) -> Self {
        let mut help = Self::new(Kind::Command, name, options);
        help.usage = usage(name, options);
        help.args = options.args.map(args).unwrap_or_default();
        help.options = options.options.map(flags).unwrap_or_default();
        help.examples = full_examples(name, options.examples.unwrap_or_default());
        help.hint = options.hint.filter(|h| !h.is_empty()).map(str::to_owned);
        help.commands = entries(name, options.commands.unwrap_or_default());
        if !options.hide_global_options {
            help.globals(options);
        }
        help.env = options
            .env
            .map(Type::fields)
            .unwrap_or_default()
            .iter()
            .map(|field| EnvVar {
                default: display_default(&field.ty),
                description: field.ty.description.clone().unwrap_or_default(),
                name: field.name.clone(),
                set: options
                    .env_source
                    .and_then(|source| source(&field.name))
                    .map(|value| redact(&value)),
            })
            .collect();
        help
    }

    /// Builds the help of a fetch command, which turns a URL path and curl-style options into a
    /// request.
    pub fn fetch(name: &str, description: Option<&str>) -> Self {
        let options = Options {
            description,
            ..Options::default()
        };
        let mut help = Self::new(Kind::Fetch, name, &options);
        help.usage = vec![vec![
            Token::Program(name.to_owned()),
            Token::Arg {
                name: "path".into(),
                required: true,
            },
            Token::Options,
        ]];
        help.args = vec![Arg {
            description: Some("Path segments are joined into the request URL path.".into()),
            name: "path".into(),
            required: true,
            ty: Type::new(crate::schema::Kind::String {
                min: None,
                max: None,
            }),
            value: "string".into(),
        }];
        let flag = |names: &[&str], value: Option<&str>, description: &str| Flag {
            default: None,
            deprecated: false,
            description: description.into(),
            names: names.iter().map(|name| (*name).to_owned()).collect(),
            ty: None,
            value: value.map(str::to_owned),
        };
        help.options = vec![
            flag(
                &["--method", "-X"],
                Some("METHOD"),
                "HTTP method (default: GET, POST if body present)",
            ),
            flag(
                &["--header", "-H"],
                Some("Key: Val"),
                "Set a request header (repeatable)",
            ),
            flag(
                &["--data", "-d"],
                Some("json"),
                "Request body (implies POST)",
            ),
            flag(&["--body"], Some("json"), "Request body (implies POST)"),
            flag(&["--<key>"], Some("value"), "Query string parameter"),
        ];
        help
    }

    /// Starts help with the title and aliases.
    fn new(kind: Kind, name: &str, options: &Options<'_>) -> Self {
        Self {
            aliases: options.aliases.to_vec(),
            args: Vec::new(),
            builtin: false,
            commands: Vec::new(),
            custom_globals: Vec::new(),
            description: options
                .description
                .filter(|d| !d.is_empty())
                .map(str::to_owned),
            env: Vec::new(),
            examples: Vec::new(),
            global_flags: Vec::new(),
            hint: None,
            integrations: Vec::new(),
            kind,
            name: name.to_owned(),
            options: Vec::new(),
            problems: None,
            terminal: Terminal::default(),
            usage: Vec::new(),
            version: options.version.map(str::to_owned),
        }
    }

    /// Fills the integrations and global options.
    fn globals(&mut self, options: &Options<'_>) {
        if options.root {
            self.integrations = INTEGRATIONS
                .iter()
                .filter(|(name, _)| !options.hide_skills || *name != "skills")
                .filter(|(name, _)| !options.hide_mcp || *name != "mcp")
                .filter(|(name, _)| !options.hide_builtins.contains(name))
                .map(|(name, description)| {
                    let kind = if *name == "completions" {
                        Kind::Command
                    } else {
                        Kind::Group
                    };
                    Entry::of(kind, name, Some((*description).to_owned()))
                })
                .collect();
        }
        self.custom_globals = options.globals.map(flags).unwrap_or_default();
        self.global_flags = global_flags(options);
    }

    /// Returns the title line: `name@version — description`.
    pub fn title(&self) -> String {
        let title = self.version.as_ref().map_or_else(
            || self.name.clone(),
            |version| format!("{}@{version}", self.name),
        );
        match &self.description {
            Some(description) => format!("{title} \u{2014} {description}"),
            None => title,
        }
    }

    /// Renders the help as incur's plain text.
    pub fn render(&self) -> String {
        if self.kind == Kind::Fetch {
            return crate::fetch::help(&self.name, self.description.as_deref());
        }
        let mut lines = Vec::new();
        if let Some(problems) = &self.problems {
            lines.extend(problems.iter().map(Problem::text));
            lines.push("See below for usage.".into());
            lines.push(String::new());
        }
        lines.push(self.title());
        lines.push(String::new());
        for (index, tokens) in self.usage.iter().enumerate() {
            let prefix = if index == 0 { "Usage: " } else { "       " };
            let parts = tokens.iter().map(Token::text).collect::<Vec<_>>();
            lines.push(format!("{prefix}{}", parts.join(" ")));
        }
        if !self.aliases.is_empty() {
            lines.push(format!("Aliases: {}", self.aliases.join(", ")));
        }
        if !self.args.is_empty() {
            lines.push(String::new());
            lines.push("Arguments:".into());
            let width = self
                .args
                .iter()
                .map(|a| js::utf16_len(&a.name))
                .max()
                .unwrap_or(0);
            for arg in &self.args {
                let description = arg.description.clone().unwrap_or_default();
                lines.push(format!("  {}  {description}", pad(&arg.name, width)));
            }
        }
        if !self.options.is_empty() {
            lines.push(String::new());
            lines.push("Options:".into());
            flag_lines(&mut lines, &self.options);
        }
        if !self.examples.is_empty() {
            lines.push(String::new());
            lines.push("Examples:".into());
            let width = self
                .examples
                .iter()
                .map(|e| js::utf16_len(&e.command))
                .max()
                .unwrap_or(0);
            for example in &self.examples {
                match &example.description {
                    Some(description) => lines.push(format!(
                        "  {}  # {description}",
                        pad(&example.command, width)
                    )),
                    None => lines.push(format!("  {}", example.command)),
                }
            }
        }
        if let Some(hint) = &self.hint {
            lines.push(String::new());
            lines.push(hint.clone());
        }
        if !self.commands.is_empty() {
            lines.push(String::new());
            lines.push("Commands:".into());
            commands(&mut lines, &self.commands);
        }
        if !self.integrations.is_empty() {
            lines.push(String::new());
            lines.push("Integrations:".into());
            let width = self
                .integrations
                .iter()
                .map(|e| e.name.len())
                .max()
                .unwrap_or(0);
            for entry in &self.integrations {
                let description = entry.description.as_deref().unwrap_or_default();
                lines.push(format!("  {}  {description}", pad(&entry.name, width)));
            }
        }
        if !self.custom_globals.is_empty() {
            lines.push(String::new());
            lines.push("Custom Global Options:".into());
            flag_lines(&mut lines, &self.custom_globals);
        }
        if !self.global_flags.is_empty() {
            let texts = self.global_flags.iter().map(Flag::text).collect::<Vec<_>>();
            let width = texts.iter().map(String::len).max().unwrap_or(0);
            lines.push(String::new());
            lines.push("Global Options:".into());
            for (text, flag) in texts.iter().zip(&self.global_flags) {
                lines.push(format!("  {}  {}", pad(text, width), flag.description));
            }
        }
        if !self.env.is_empty() {
            lines.push(String::new());
            lines.push("Environment Variables:".into());
            let width = self
                .env
                .iter()
                .map(|e| js::utf16_len(&e.name))
                .max()
                .unwrap_or(0);
            for var in &self.env {
                lines.push(format!("  {}  {}", pad(&var.name, width), var.details()));
            }
        }
        lines.join("\n")
    }
}

/// Builds the usage lines of a command.
fn usage(name: &str, options: &Options<'_>) -> Vec<Vec<Token>> {
    if options.usage.is_empty() {
        let mut tokens = vec![Token::Program(name.to_owned())];
        for field in options.args.map(Type::fields).unwrap_or_default() {
            let type_name = field.ty.type_name();
            let mut label = if type_name.contains('|') {
                type_name.clone()
            } else {
                field.name.clone()
            };
            if type_name == "array" {
                label.push_str("...");
            }
            tokens.push(Token::Arg {
                name: label,
                required: !field.ty.is_optional(),
            });
        }
        if options.options.is_some() {
            tokens.push(Token::Options);
        }
        if options.commands.is_some_and(|c| !c.is_empty()) {
            tokens.extend([Token::Or, Token::Commands]);
        }
        return vec![tokens];
    }
    options
        .usage
        .iter()
        .map(|usage| {
            let mut tokens = Vec::new();
            tokens.extend(
                usage
                    .prefix
                    .clone()
                    .filter(|p| !p.is_empty())
                    .map(Token::Text),
            );
            tokens.push(Token::Program(name.to_owned()));
            tokens.extend(usage.args.iter().map(|a| Token::Arg {
                name: a.clone(),
                required: true,
            }));
            tokens.extend(usage.options.iter().cloned().map(Token::Flag));
            tokens.extend(
                usage
                    .suffix
                    .clone()
                    .filter(|s| !s.is_empty())
                    .map(Token::Text),
            );
            tokens
        })
        .collect()
}

/// Returns the positional arguments of a schema.
fn args(schema: &Type) -> Vec<Arg> {
    schema
        .fields()
        .iter()
        .map(|field| Arg {
            description: field.ty.description.clone(),
            name: field.name.clone(),
            required: !field.ty.is_optional(),
            ty: field.ty.clone(),
            value: field.ty.type_name(),
        })
        .collect()
}

/// Lists the options of a schema as flags.
fn flags(schema: &Type) -> Vec<Flag> {
    schema
        .fields()
        .iter()
        .map(|field| {
            let type_name = field.ty.type_name();
            let mut names = vec![format!("--{}", js::to_kebab(&field.name))];
            names.extend(field.alias.map(|alias| format!("-{alias}")));
            let default = if type_name == "boolean" && field.ty.default == Some(Value::Bool(false))
            {
                None
            } else {
                display_default(&field.ty)
            };
            Flag {
                default,
                deprecated: field.ty.deprecated,
                description: field.ty.description.clone().unwrap_or_default(),
                names,
                ty: Some(field.ty.clone()),
                value: (type_name != "boolean").then_some(type_name),
            }
        })
        .collect()
}

/// Lists flags with aligned descriptions.
fn flag_lines(lines: &mut Vec<String>, flags: &[Flag]) {
    let texts = flags.iter().map(Flag::text).collect::<Vec<_>>();
    let width = texts.iter().map(|t| js::utf16_len(t)).max().unwrap_or(0);
    for (text, flag) in texts.iter().zip(flags) {
        lines.push(format!("  {}  {}", pad(text, width), flag.details()));
    }
}

/// Pads a name to a UTF-16 width.
fn pad(value: &str, width: usize) -> String {
    format!(
        "{value}{}",
        " ".repeat(width.saturating_sub(js::utf16_len(value)))
    )
}

/// Lists commands with aligned descriptions.
fn commands(lines: &mut Vec<String>, entries: &[Entry]) {
    let width = entries
        .iter()
        .map(|e| js::utf16_len(&e.name))
        .max()
        .unwrap_or(0);
    for entry in entries {
        match entry.description.as_deref().filter(|d| !d.is_empty()) {
            Some(description) => {
                lines.push(format!("  {}  {description}", pad(&entry.name, width)));
            }
            None => lines.push(format!("  {}", entry.name)),
        }
    }
}

/// Formats help for a command group.
pub fn format_root(name: &str, options: &Options<'_>) -> String {
    Help::group(name, options).render()
}

/// Formats help for a command.
pub fn format_command(name: &str, options: &Options<'_>) -> String {
    Help::command(name, options).render()
}

/// Returns the default shown in help, omitting empty arrays.
fn display_default(ty: &Type) -> Option<String> {
    match &ty.default {
        None => None,
        Some(Value::Array(items)) if items.is_empty() => None,
        Some(value) => Some(js::to_string(value)),
    }
}

/// Built-in integrations listed in root help: name, description.
const INTEGRATIONS: [(&str, &str); 3] = [
    ("completions", "Generate shell completion script"),
    ("mcp", "Register as MCP server (add, doctor)"),
    ("skills", "Sync skill files to agents (add, list)"),
];

/// Returns a built-in flag: its spellings, value placeholder, and description.
fn builtin(names: &[&str], value: Option<&str>, description: &str) -> Flag {
    Flag {
        default: None,
        deprecated: false,
        description: description.to_owned(),
        names: names.iter().map(|&name| name.to_owned()).collect(),
        ty: None,
        value: value.map(str::to_owned),
    }
}

/// Returns the built-in global flags listed under "Global Options", sorted as help shows them.
pub(crate) fn global_flags(options: &Options<'_>) -> Vec<Flag> {
    let mut flags = Vec::new();
    if let Some(flag) = options.config_flag {
        flags.push(builtin(
            &[&format!("--{flag}")],
            Some("path"),
            "Load JSON option defaults from a file",
        ));
        flags.push(builtin(
            &[&format!("--no-{flag}")],
            None,
            "Disable JSON option defaults for this run",
        ));
    }
    flags.extend([
        builtin(
            &["--filter-output"],
            Some("keys"),
            "Filter output by key paths (e.g. foo,bar.baz,a[0,3])",
        ),
        builtin(
            &["--format"],
            Some("toon|json|yaml|md|jsonl"),
            "Output format",
        ),
        builtin(&["--help"], None, "Show help"),
        builtin(&["--json"], None, "Shorthand for --format json"),
        builtin(
            &["--llms", "--llms-full"],
            None,
            "Print LLM-readable manifest",
        ),
        builtin(&["--schema"], None, "Show JSON Schema for command"),
        builtin(
            &["--token-count"],
            None,
            "Print token count of output (instead of output)",
        ),
        builtin(&["--token-limit"], Some("n"), "Limit output to n tokens"),
        builtin(
            &["--token-offset"],
            Some("n"),
            "Skip first n tokens of output",
        ),
        builtin(&["--full-output"], None, "Show full output envelope"),
    ]);
    if options.root {
        if !options.hide_mcp {
            flags.push(builtin(&["--mcp"], None, "Start as MCP stdio server"));
        }
        if !options.hide_update {
            flags.push(builtin(&["--update"], None, "Update to latest version"));
        }
        flags.push(builtin(&["--version"], None, "Show version"));
    }
    flags.sort_by(|a, b| js::locale_compare(&a.text(), &b.text()));
    flags
}

/// Redacts a value, keeping only the last four characters of long values.
fn redact(value: &str) -> String {
    let units = value.encode_utf16().collect::<Vec<_>>();
    if units.len() <= 4 {
        return "****".into();
    }
    format!(
        "****{}",
        String::from_utf16_lossy(&units[units.len() - 4..])
    )
}
