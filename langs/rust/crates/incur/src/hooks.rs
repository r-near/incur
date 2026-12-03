//! Opt-in hooks for the CLI process: a renderer for terminal help, a prompt for missing
//! arguments and options, and extra details in the JSON manifest.
//!
//! Every hook is off by default, so output matches the TypeScript reference. They apply to the
//! command line only: MCP tool calls and HTTP requests never render help or prompt.

use std::sync::Arc;

use crate::cli::Cli;
use crate::help::Help;

/// Renders terminal help.
type Renderer = Arc<dyn Fn(&Help) -> String + Send + Sync>;

/// The hooks of a [`Cli`].
#[derive(Clone, Default)]
pub(crate) struct Hooks {
    /// Renders help on a terminal.
    pub(crate) help: Option<Renderer>,
}

impl Cli {
    /// Renders help on a terminal with `render`, in place of incur's plain text.
    ///
    /// incur calls it when it prints help for a human (stdout is a terminal and no `--format` or
    /// `--json` is passed): root and group help, command help, and the usage shown after a
    /// validation error, whose [`Help::problems`] list what failed. Help for fetch commands and
    /// for the built-in `completions`, `mcp`, and `skills` commands stays plain text, and output
    /// for agents, `--llms`, and `--schema` do not change. [`Help::render`] returns the default
    /// text, so a renderer can fall back to it.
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
}
