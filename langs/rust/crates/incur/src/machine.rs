//! Opt-in settings for how the CLI process reports to scripts and agents: where errors go, the
//! exit code of usage errors, and the format when stdout is not a terminal.
//!
//! Every setting is off by default, so output matches the TypeScript reference. They apply to
//! the command line only: MCP tool results and HTTP responses do not change.

use crate::cli::Cli;
use crate::errors::Error;
use crate::formatter::Format;

/// Machine-output settings of a [`Cli`].
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Machine {
    /// Whether error output goes to standard error.
    pub(crate) errors_to_stderr: bool,
    /// The format when stdout is not a terminal and no format flag is given.
    pub(crate) piped_format: Option<Format>,
    /// The exit code of usage errors.
    pub(crate) usage_exit_code: Option<i32>,
}

impl Machine {
    /// Gives a usage error the usage exit code, unless it already has one.
    pub(crate) fn usage(self, mut error: Error) -> Error {
        if let Some(code) = self.usage_exit_code {
            error.exit_code.get_or_insert(code);
        }
        error
    }

    /// The exit code of a usage error.
    pub(crate) fn usage_code(self) -> i32 {
        self.usage_exit_code.unwrap_or(1)
    }
}

impl Cli {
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
    /// over [`Cli::format`]. It applies to data, error envelopes, `--schema`, and built-in
    /// results, but not to `--llms`, which stays Markdown. It does not count as an explicit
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
