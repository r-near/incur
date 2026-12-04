//! Opt-in settings for how the CLI process reports to scripts and agents: where errors go, the
//! exit code of usage errors, and the format when stdout is not a terminal.
//!
//! Every setting is off by default, so output matches the TypeScript reference. They apply to
//! the command line only: MCP tool results and HTTP responses do not change.

use crate::cli::Cli;
use crate::errors::Error;
use crate::formatter::{self, Format};
use crate::js;
use serde_json::{Map, Value};

/// Machine-output settings of a [`Cli`].
#[derive(Clone, Debug, Default)]
pub(crate) struct Machine {
    /// Whether JSON errors are written on one line.
    pub(crate) compact_errors: bool,
    /// The key machine-readable errors are wrapped in.
    pub(crate) error_envelope: Option<String>,
    /// Whether error output goes to standard error.
    pub(crate) errors_to_stderr: bool,
    /// Whether an error's details are spread onto the error.
    pub(crate) inline_details: bool,
    /// The format when stdout is not a terminal and no format flag is given.
    pub(crate) piped_format: Option<Format>,
    /// The exit code of usage errors.
    pub(crate) usage_exit_code: Option<i32>,
}

impl Machine {
    /// Gives a usage error the usage exit code, unless it already has one.
    pub(crate) fn usage(&self, mut error: Error) -> Error {
        if let Some(code) = self.usage_exit_code {
            error.exit_code.get_or_insert(code);
        }
        error
    }

    /// The exit code of a usage error.
    pub(crate) fn usage_code(&self) -> i32 {
        self.usage_exit_code.unwrap_or(1)
    }

    /// Prepares a machine-readable error: its details spread onto it with
    /// [`Cli::inline_error_details`], then wrapped in the [`Cli::error_envelope`] key.
    pub(crate) fn error(&self, mut error: Value) -> Value {
        if self.inline_details
            && let Value::Object(map) = &mut error
            && let Some(Value::Object(details)) = map.get("details").cloned()
        {
            map.remove("details");
            for (key, value) in details {
                map.entry(key).or_insert(value);
            }
        }
        match &self.error_envelope {
            Some(key) => {
                let mut out = Map::new();
                out.insert(key.clone(), error);
                Value::Object(out)
            }
            None => error,
        }
    }

    /// Formats a machine-readable error, on one line in JSON with [`Cli::compact_errors`].
    pub(crate) fn format_error(&self, error: &Value, format: Format) -> String {
        if self.compact_errors && format == Format::Json && !error.is_null() {
            js::stringify(error)
        } else {
            formatter::format(error, format)
        }
    }
}

impl Cli {
    /// Writes JSON errors on one line, such as `{"error":{"code":"NOT_FOUND",...}}`, so a script
    /// reading standard error gets one error per line. Other formats, data, and the
    /// `--full-output` envelope do not change.
    ///
    /// ```
    /// use incur::{Cli, Format};
    ///
    /// let cli = Cli::new("tool").piped_format(Format::Json).compact_errors(true);
    /// ```
    #[must_use]
    // Not inlined across crates, which would drop the coverage counters of a one-line builder.
    #[inline(never)]
    pub fn compact_errors(mut self, compact: bool) -> Self {
        self.machine.compact_errors = compact;
        self
    }

    /// Spreads the fields of an error's [`details`](Error::details) onto the error in
    /// command-line output, so `Error::new("TX_PENDING", "...").details(json!({"txHash": h}))`
    /// writes `{"code":"TX_PENDING","message":"...","txHash":...}`. The error's own fields win
    /// over details with the same name, and details that are not an object stay under
    /// `details`. MCP results keep them under `_meta.error.details`.
    ///
    /// ```
    /// use incur::Cli;
    ///
    /// let cli = Cli::new("tool").inline_error_details(true);
    /// ```
    #[must_use]
    // Not inlined across crates, which would drop the coverage counters of a one-line builder.
    #[inline(never)]
    pub fn inline_error_details(mut self, inline: bool) -> Self {
        self.machine.inline_details = inline;
        self
    }

    /// Wraps machine-readable errors in an object under `key`, such as `{"error": {"code": ...,
    /// "message": ...}}` for `error_envelope("error")`, so a script can tell an error from data
    /// by its shape.
    ///
    /// It applies to every error incur writes for an agent or with `--format`: failed and
    /// invalid commands, unknown commands and flags, and built-in errors. Suggested commands sit
    /// inside the wrapped object, as `cta`. `--full-output`, whose envelope already has an
    /// `error` key, and the `type: "error"` record of a `--format jsonl` stream do not change.
    ///
    /// ```
    /// use incur::Cli;
    ///
    /// let cli = Cli::new("tool").error_envelope("error");
    /// ```
    #[must_use]
    // Not inlined across crates, which would drop the coverage counters of a one-line builder.
    #[inline(never)]
    pub fn error_envelope(mut self, key: impl Into<String>) -> Self {
        self.machine.error_envelope = Some(key.into());
        self
    }

    /// Writes error output to standard error instead of standard output: error envelopes in every
    /// format (including `--full-output`), terminal error messages, validation errors with their
    /// usage help, and unknown-command suggestions.
    ///
    /// Data, help, and the `type: "error"` record of a `--format jsonl` stream, which belongs to
    /// the record stream, stay on standard output.
    ///
    /// ```
    /// use incur::Cli;
    ///
    /// let cli = Cli::new("tool").errors_to_stderr(true);
    /// ```
    #[must_use]
    // Not inlined across crates, which would drop the coverage counters of a one-line builder.
    #[inline(never)]
    pub fn errors_to_stderr(mut self, enabled: bool) -> Self {
        self.machine.errors_to_stderr = enabled;
        self
    }

    /// Sets the exit code of usage errors, such as `2`. Defaults to 1.
    ///
    /// Usage errors are the ones incur raises while reading the invocation, before the handler
    /// runs: unknown commands and subcommands, invalid built-in flags such as `--format` or an
    /// unknown completions shell, invalid global options, unknown flags and missing values,
    /// unknown config-file options, and argument, option, and environment variable validation.
    /// Errors loading a config file, and middleware and handler errors, keep their own exit code.
    ///
    /// ```
    /// use incur::Cli;
    ///
    /// let cli = Cli::new("tool").usage_exit_code(2);
    /// ```
    #[must_use]
    // Not inlined across crates, which would drop the coverage counters of a one-line builder.
    #[inline(never)]
    pub fn usage_exit_code(mut self, code: i32) -> Self {
        self.machine.usage_exit_code = Some(code);
        self
    }

    /// Sets the output format when stdout is not a terminal and the invocation passes neither
    /// `--format` nor `--json`, such as [`Format::Json`] for scripts that pipe the output.
    ///
    /// A command's own [`Command::format`](crate::Command::format) still wins; this format wins
    /// over [`Cli::format`]. It applies to data, error envelopes, `--schema`, built-in results,
    /// and the `--llms` and `--llms-full` manifests, which are Markdown on a terminal. It does
    /// not count as an explicit
    /// format: handlers see `format_explicit: false`, and streams still write chunk by chunk
    /// only in TOON and JSONL.
    ///
    /// ```
    /// use incur::{Cli, Format};
    ///
    /// let cli = Cli::new("tool").piped_format(Format::Json);
    /// ```
    #[must_use]
    // Not inlined across crates, which would drop the coverage counters of a one-line builder.
    #[inline(never)]
    pub fn piped_format(mut self, format: Format) -> Self {
        self.machine.piped_format = Some(format);
        self
    }
}
