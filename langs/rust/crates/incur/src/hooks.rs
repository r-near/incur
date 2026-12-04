//! Opt-in hooks for the CLI process: renderers for terminal help and errors, a prompt for
//! missing arguments and options, and extra details in the JSON manifest.
//!
//! Every hook is off by default, so output matches the TypeScript reference. They apply to the
//! command line only: MCP tool calls and HTTP requests never render help or prompt.

use std::sync::Arc;

use indexmap::IndexMap;
use serde_json::{Map, Value};

use crate::cli::{self, Cli, Entry};
use crate::command::Command;
use crate::errors::{Error, FormattedCtaBlock};
use crate::help::{Help, Source, Terminal};
use crate::schema::Type;

/// Renders terminal help.
type Renderer = Arc<dyn Fn(&Help) -> String + Send + Sync>;

/// Renders a terminal error.
type ErrorRenderer = Arc<dyn Fn(&Failure) -> String + Send + Sync>;

/// Renders a command's output on a terminal.
type OutputRenderer = Arc<dyn Fn(&Success) -> String + Send + Sync>;

/// Asks for missing input.
type Prompter = Arc<dyn Fn(&Missing) -> Answer + Send + Sync>;

/// The hooks of a [`Cli`].
#[derive(Clone, Default)]
pub(crate) struct Hooks {
    /// The exit code of a canceled prompt.
    pub(crate) cancel_exit_code: Option<i32>,
    /// Renders errors on a terminal.
    pub(crate) error: Option<ErrorRenderer>,
    /// Renders help on a terminal.
    pub(crate) help: Option<Renderer>,
    /// Renders command output on a terminal.
    pub(crate) output: Option<OutputRenderer>,
    /// Adds command details, the CLI's identity, and group descriptions to the JSON manifest.
    pub(crate) manifest_details: bool,
    /// Asks for missing required arguments and options.
    pub(crate) prompt: Option<Prompter>,
}

/// An error to show a person, passed to [`Cli::error_renderer`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Failure {
    /// Whether the person canceled a [`Cli::prompt_missing`] prompt, which fails with code
    /// `CANCELED`. A handler's own `CANCELED` error is not.
    pub canceled: bool,
    /// The path of the command that failed, without the CLI's name, such as `pr merge`, and
    /// empty for a root command. For an unknown command, the group it was looked up in, such
    /// as `pr`. `None` when the error comes before any command or group matches, such as an
    /// unknown command at the root or an invalid built-in flag.
    pub command: Option<String>,
    /// The error: its code, message, hint, field errors, and details.
    pub error: Error,
    /// The code the process exits with, which an error raised while reading the invocation
    /// takes from [`Cli::usage_exit_code`].
    pub exit_code: i32,
    /// The CLI's name, which suggested commands start with.
    pub program: String,
    /// Commands to run next, such as the closest command name and `--help`. `None` when there
    /// are none.
    pub suggestions: Option<Suggestions>,
    /// The terminal the error is rendered for. Color is off when the error goes to standard
    /// error, with [`Cli::errors_to_stderr`], and standard error is not a terminal.
    pub terminal: Terminal,
    /// Whether incur raised the error while reading the invocation: an unknown command or
    /// flag, a missing or invalid argument, option, or environment variable. Errors from
    /// middleware and handlers are not, whatever their exit code.
    pub usage: bool,
}

/// A command's output to show a person, passed to [`Cli::output_renderer`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Success {
    /// Whether the data is one chunk of a streamed result.
    pub chunk: bool,
    /// The path of the command, without the CLI's name, such as `pr list`, and empty for a
    /// root command.
    pub command: String,
    /// The output, after `--filter-output`.
    pub data: Value,
    /// The terminal the output is rendered for.
    pub terminal: Terminal,
}

/// Commands to run next, shown after an error or a result.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Suggestions {
    /// The full command lines, each with what it does.
    pub commands: Vec<Suggestion>,
    /// The label, such as `Suggested commands:`.
    pub label: String,
}

/// A command to run next.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Suggestion {
    /// The full command line.
    pub command: String,
    /// What it does.
    pub description: Option<String>,
}

/// Required input a command invocation left out, passed to
/// [`Cli::prompt_missing`].
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Missing {
    /// The command path, such as `pr create`.
    pub command: String,
    /// The missing fields: arguments first, in order, then options.
    pub fields: Vec<MissingField>,
    /// Whether the run's output is for a person: stdout is a terminal and no `--format` or
    /// `--json` is passed. With `--json` on a terminal, it is `false` while [`Missing::tty`] is
    /// `true`.
    pub human: bool,
    /// Whether the process's standard input is a terminal, which a prompt reads answers from.
    /// It is the process's, not [`Io::stdin`](crate::Io::stdin), which carries `--mcp` messages.
    pub stdin_tty: bool,
    /// Whether stdout is a terminal.
    pub tty: bool,
}

/// What a [`Cli::prompt_missing`] hook returns. `Option<Map>` converts to it: `Some` is
/// [`Answer::Values`] and `None` is [`Answer::Skip`].
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Answer {
    /// Values keyed by field name, validated as if the invocation had passed them.
    Values(Map<String, Value>),
    /// No values: the fields stay missing, and incur reports them.
    Skip,
    /// The person canceled, such as with Esc or Ctrl-C. The command fails with code
    /// `CANCELED` and the [`Cli::cancel_exit_code`], without running middleware or the
    /// handler.
    Cancel,
}

impl From<Option<Map<String, Value>>> for Answer {
    fn from(values: Option<Map<String, Value>>) -> Self {
        values.map_or(Self::Skip, Self::Values)
    }
}

impl From<Map<String, Value>> for Answer {
    // Not inlined across crates, which would drop the coverage counters of a one-line function.
    #[inline(never)]
    fn from(values: Map<String, Value>) -> Self {
        Self::Values(values)
    }
}

impl MissingField {
    /// Checks an answer for this field as incur will once every field is answered: an option's
    /// string is coerced as argv is, then the value is validated against the field's type.
    /// Returns the value incur will use, or the validation message, so a prompt can ask again
    /// before moving on.
    ///
    /// # Errors
    ///
    /// Returns the validation message when the value does not match the field's type.
    pub fn check(&self, value: &Value) -> Result<Value, String> {
        let value = match self.source {
            Source::Flag => crate::parser::coerce(value.clone(), Some(&self.ty)),
            _ => value.clone(),
        };
        let field = crate::schema::Field {
            alias: None,
            name: self.name.clone(),
            ty: self.ty.clone(),
        };
        let mut input = Map::new();
        input.insert(self.name.clone(), value);
        match crate::parser::validate(&Type::object(vec![field]), &input) {
            Ok(parsed) => Ok(parsed.get(&self.name).cloned().unwrap_or(Value::Null)),
            Err(error) => Err(error
                .field_errors
                .iter()
                .flatten()
                .map(|field| field.message.as_str())
                .collect::<Vec<_>>()
                .join("; ")),
        }
    }
}

/// A required argument or option the invocation left out.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct MissingField {
    /// The field as the command line spells it: `<name>` or `--name`.
    pub label: String,
    /// The schema field name, which keys the value returned for it.
    pub name: String,
    /// Whether the field is an argument or an option.
    pub source: Source,
    /// The field's type, with its description, enum values, and constraints.
    pub ty: Type,
    /// The type label help shows, such as `string`, `number`, or `a|b` for an enum.
    pub value: String,
}

impl Cli {
    /// Renders help on a terminal with `render`, in place of incur's plain text.
    ///
    /// incur calls it when it prints help for a human (stdout is a terminal and no `--format` or
    /// `--json` is passed): root and group help, command help, and the usage shown after a
    /// validation error, whose [`Help::problems`] list what failed. That includes help for the
    /// built-in `completions`, `mcp`, and `skills` commands and for fetch commands, whose
    /// [`Help::kind`] is [`Kind::Fetch`](crate::help::Kind::Fetch). Output for agents, `--llms`,
    /// and `--schema` do not change. [`Help::render`] returns the default text, so a renderer
    /// can fall back to it, and [`Help::terminal`] says whether color is allowed.
    ///
    /// ```
    /// use incur::Cli;
    ///
    /// let cli = Cli::new("tool").help_renderer(|help| help.render().to_uppercase());
    /// ```
    #[must_use]
    pub fn help_renderer<F>(mut self, render: F) -> Self
    where
        F: Fn(&Help) -> String + Send + Sync + 'static,
    {
        self.hooks.help = Some(Arc::new(render));
        self
    }

    /// Renders command output on a terminal with `render`, in place of incur's TOON.
    ///
    /// incur calls it when it prints a command's result for a human (stdout is a terminal and
    /// no `--format` or `--json` is passed), once for a result and once per chunk of a stream.
    /// The data is filtered by `--filter-output` first, and `--token-limit` applies to the
    /// text it returns. Suggested commands still follow it. Output for agents, MCP, and HTTP
    /// does not change.
    ///
    /// ```
    /// use incur::Cli;
    ///
    /// let cli = Cli::new("tool").output_renderer(|success| format!("done: {}", success.data));
    /// ```
    #[must_use]
    pub fn output_renderer<F>(mut self, render: F) -> Self
    where
        F: Fn(&Success) -> String + Send + Sync + 'static,
    {
        self.hooks.output = Some(Arc::new(render));
        self
    }

    /// Renders errors on a terminal with `render`, in place of incur's `Error (CODE): message`
    /// text and the suggested commands after it.
    ///
    /// incur calls it for errors it prints for a human: unknown commands, failed commands, and
    /// errors in streams. A validation error prints help instead, through
    /// [`Cli::help_renderer`]. Errors for agents and in `--format` output keep their shape, and
    /// an I/O error before the CLI runs stays plain.
    ///
    /// ```
    /// use incur::Cli;
    ///
    /// let cli = Cli::new("tool").error_renderer(|failure| {
    ///     format!("{}: {}", failure.error.code, failure.error.message)
    /// });
    /// ```
    #[must_use]
    pub fn error_renderer<F>(mut self, render: F) -> Self
    where
        F: Fn(&Failure) -> String + Send + Sync + 'static,
    {
        self.hooks.error = Some(Arc::new(render));
        self
    }

    /// Asks for required arguments and options an invocation leaves out, before incur reports
    /// them as missing.
    ///
    /// incur calls `prompt` once per invocation with every missing field. It returns an
    /// [`Answer`]: values keyed by field name, [`Answer::Skip`] to decline, or
    /// [`Answer::Cancel`] when the person cancels; `Option<Map>` converts to it. incur adds the
    /// values to the input and validates it as usual, so invalid or still-missing values fail
    /// as if they had been passed; [`MissingField::check`] validates one answer up front, so a
    /// prompt can ask again. A string value for a number or boolean option is coerced as argv
    /// is; an array field takes an array. It runs before middleware. Only the command line
    /// calls it, never MCP or HTTP; check [`Missing::human`] and [`Missing::stdin_tty`] before
    /// reading from a terminal.
    ///
    /// ```
    /// use incur::Cli;
    /// use serde_json::{Map, Value};
    ///
    /// let cli = Cli::new("tool").prompt_missing(|prompt| {
    ///     (prompt.human && prompt.stdin_tty).then(|| {
    ///         prompt
    ///             .fields
    ///             .iter()
    ///             .map(|field| (field.name.clone(), Value::from("value")))
    ///             .collect::<Map<_, _>>()
    ///     })
    /// });
    /// ```
    #[must_use]
    pub fn prompt_missing<F, R>(mut self, prompt: F) -> Self
    where
        F: Fn(&Missing) -> R + Send + Sync + 'static,
        R: Into<Answer>,
    {
        self.hooks.prompt = Some(Arc::new(move |missing| prompt(missing).into()));
        self
    }

    /// Sets the exit code of a prompt the person cancels with [`Answer::Cancel`]. Defaults to
    /// 130, as for Ctrl-C.
    ///
    /// ```
    /// use incur::{Answer, Cli};
    ///
    /// let cli = Cli::new("tool")
    ///     .prompt_missing(|_| Answer::Cancel)
    ///     .cancel_exit_code(1);
    /// ```
    #[must_use]
    // Not inlined across crates, which would drop the coverage counters of a one-line builder.
    #[inline(never)]
    pub fn cancel_exit_code(mut self, code: i32) -> Self {
        self.hooks.cancel_exit_code = Some(code);
        self
    }

    /// Adds details to the JSON manifest (`--llms --format json` and `--llms-full --format
    /// json`): a `cli` object with the CLI's name, description, and version, and a `groups` map
    /// from each command group's path to its description. `--llms` also gives each command the
    /// JSON Schemas of its arguments and options, under `schema.args` and `schema.options`, and
    /// `--llms-full` gives each command its `aliases`, its `hint`, `destructive: true` when it
    /// is destructive, `readOnly: true` when it is [read-only](crate::Command::read_only) and not
    /// destructive, `idempotent: true`, and `openWorld: true`.
    ///
    /// The Markdown manifest does not change.
    ///
    /// ```
    /// use incur::Cli;
    ///
    /// let cli = Cli::new("tool").manifest_details(true);
    /// ```
    #[must_use]
    // Not inlined across crates, which would drop the coverage counters of a one-line builder.
    #[inline(never)]
    pub fn manifest_details(mut self, enabled: bool) -> Self {
        self.hooks.manifest_details = enabled;
        self
    }
}

/// Adds a command's aliases, hint, and behavior flags to its `--llms-full` manifest entry.
pub(crate) fn command_details(out: &mut Map<String, Value>, command: &Command) {
    if !command.aliases.is_empty() {
        out.insert("aliases".into(), command.aliases.clone().into());
    }
    let destructive = cli::destructive(command);
    if destructive {
        out.insert("destructive".into(), true.into());
    }
    if let Some(hint) = command.hint.as_ref().filter(|h| !h.is_empty()) {
        out.insert("hint".into(), hint.clone().into());
    }
    for (key, set) in [
        ("idempotent", command.idempotent),
        ("openWorld", command.open_world),
        ("readOnly", command.read_only && !destructive),
    ] {
        if set {
            out.insert(key.into(), true.into());
        }
    }
}

/// Adds the CLI's name, description, and version to a JSON manifest.
pub(crate) fn identity(manifest: &mut Map<String, Value>, cli: &Cli) {
    let mut identity = Map::new();
    identity.insert("name".into(), cli.name.clone().into());
    if let Some(description) = cli.description.as_ref().filter(|d| !d.is_empty()) {
        identity.insert("description".into(), description.clone().into());
    }
    if let Some(version) = &cli.version {
        identity.insert("version".into(), version.clone().into());
    }
    manifest.insert("cli".into(), identity.into());
}

/// Adds a map from each described command group's path to its description to a JSON manifest,
/// including the group the manifest is scoped to.
pub(crate) fn groups(
    manifest: &mut Map<String, Value>,
    commands: &IndexMap<String, Entry>,
    prefix: &[String],
    description: Option<&str>,
) {
    let mut groups = Map::new();
    if let Some(description) = description.filter(|d| !d.is_empty() && !prefix.is_empty()) {
        groups.insert(prefix.join(" "), description.into());
    }
    collect_groups(&mut groups, commands, prefix);
    if !groups.is_empty() {
        manifest.insert("groups".into(), groups.into());
    }
}

/// Collects group descriptions, depth first.
fn collect_groups(
    groups: &mut Map<String, Value>,
    commands: &IndexMap<String, Entry>,
    prefix: &[String],
) {
    for (name, entry) in commands {
        let Entry::Group(group) = entry else {
            continue;
        };
        let mut path = prefix.to_vec();
        path.push(name.clone());
        if let Some(description) = group.description.as_ref().filter(|d| !d.is_empty()) {
            groups.insert(path.join(" "), description.clone().into());
        }
        collect_groups(groups, &group.commands, &path);
    }
}

/// Returns the public form of a suggestions block.
pub(crate) fn suggestions(block: &FormattedCtaBlock) -> Suggestions {
    Suggestions {
        commands: block
            .commands
            .iter()
            .map(|cta| Suggestion {
                command: cta.command.clone(),
                description: cta.description.clone(),
            })
            .collect(),
        label: block.description.clone(),
    }
}
