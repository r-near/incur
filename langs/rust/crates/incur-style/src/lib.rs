//! Styled terminal help and errors for [incur](https://docs.rs/incur) CLIs, in the style of
//! Charm's fang for Go: uppercase section titles, an accented program name, usage and examples
//! in a shaded block, aligned and wrapped columns, and an `ERROR` badge.
//!
//! incur hands help and errors to renderers as data; this crate is a pair of renderers and a
//! theme. Output for agents, `--format`, `--llms`, and `--schema` does not change, and the
//! renderers only run when stdout is a terminal.
//!
//! ```
//! use incur::Cli;
//! use incur_style::{Color, StyleExt, Theme};
//!
//! let cli = Cli::new("ship")
//!     .description("Ship builds to your servers")
//!     .styled(Theme::default().accent(Color::Fixed(39)));
//! ```
//!
//! Color follows the terminal: `NO_COLOR` set to a non-empty value, or `TERM=dumb`, prints
//! the same layout without escape codes. Text wraps at the terminal width, capped at 100
//! columns by default.

mod error;
mod help;
mod paint;
mod theme;

use incur::help::Help;
use incur::{Cli, Failure};

pub use crate::theme::{Color, Style, Theme};

/// How help lists incur's built-in global flags, such as `--format` and `--json`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub enum Globals {
    /// One row per flag, with its description.
    #[default]
    Full,
    /// The flag names only, wrapped as a paragraph. Global options the CLI declares keep
    /// their rows.
    Compact,
}

/// Help and error renderers with a theme.
///
/// ```
/// use incur::Cli;
/// use incur_style::{Globals, Styled, Theme};
///
/// let cli = Styled::new(Theme::monochrome())
///     .globals(Globals::Compact)
///     .max_width(88)
///     .install(Cli::new("ship"));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Styled {
    /// How built-in global flags are listed.
    globals: Globals,
    /// The widest the output wraps at.
    max_width: usize,
    /// The theme.
    theme: Theme,
}

impl Default for Styled {
    fn default() -> Self {
        Self::new(Theme::default())
    }
}

impl From<Theme> for Styled {
    fn from(theme: Theme) -> Self {
        Self::new(theme)
    }
}

impl Styled {
    /// Returns renderers with a theme, full global flags, and a width of at most 100 columns.
    #[must_use]
    pub fn new(theme: Theme) -> Self {
        Self {
            globals: Globals::Full,
            max_width: 100,
            theme,
        }
    }

    /// Sets how built-in global flags are listed.
    #[must_use]
    pub fn globals(mut self, globals: Globals) -> Self {
        self.globals = globals;
        self
    }

    /// Sets the widest the output wraps at, for wide terminals. It is at least 40.
    #[must_use]
    pub fn max_width(mut self, columns: usize) -> Self {
        self.max_width = columns;
        self
    }

    /// Renders help.
    pub fn help(&self, help: &Help) -> String {
        let painter = paint::Painter::new(&self.theme, help.terminal, self.max_width);
        help::render(&painter, help, self.globals)
    }

    /// Renders an error.
    pub fn error(&self, failure: &Failure) -> String {
        let painter = paint::Painter::new(&self.theme, failure.terminal, self.max_width);
        error::render(&painter, failure)
    }

    /// Sets the CLI's help and error renderers.
    pub fn install(self, cli: Cli) -> Cli {
        let help = std::sync::Arc::new(self);
        let error = help.clone();
        cli.help_renderer(move |data| help.help(data))
            .error_renderer(move |failure| error.error(failure))
    }
}

/// Styles a CLI's help and errors.
pub trait StyleExt {
    /// Sets the help and error renderers, from a [`Theme`] or a configured [`Styled`].
    #[must_use]
    fn styled(self, styled: impl Into<Styled>) -> Self;
}

impl StyleExt for Cli {
    fn styled(self, styled: impl Into<Styled>) -> Self {
        styled.into().install(self)
    }
}
