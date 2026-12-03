//! Colors, styles, and the theme that assigns them to each part of help and errors.

/// A terminal color.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Color {
    /// One of the 16 basic colors, `0` to `15`, which follow the terminal's own palette.
    Ansi(u8),
    /// One of the 256 indexed colors.
    Fixed(u8),
    /// A 24-bit color.
    Rgb(u8, u8, u8),
}

impl Color {
    /// Returns the SGR parameters that select the color as a foreground or a background.
    fn sgr(self, background: bool) -> String {
        match self {
            Self::Ansi(index) => {
                let index = u16::from(index.min(15));
                let base = if background { 40 } else { 30 };
                if index < 8 {
                    (base + index).to_string()
                } else {
                    (base + 60 + index - 8).to_string()
                }
            }
            Self::Fixed(index) => format!("{};5;{index}", if background { 48 } else { 38 }),
            Self::Rgb(r, g, b) => format!("{};2;{r};{g};{b}", if background { 48 } else { 38 }),
        }
    }
}

/// A text style: colors and attributes.
///
/// ```
/// use incur_style::{Color, Style};
///
/// let style = Style::new().fg(Color::Fixed(212)).bold();
/// assert_eq!(style.paint("USAGE"), "\x1b[1;38;5;212mUSAGE\x1b[0m");
/// ```
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Each attribute is an independent switch."
)]
pub struct Style {
    /// The background color.
    pub bg: Option<Color>,
    /// Bold, or bright on some terminals.
    pub bold: bool,
    /// Dimmed.
    pub dim: bool,
    /// The foreground color.
    pub fg: Option<Color>,
    /// Italic.
    pub italic: bool,
    /// Foreground and background swapped.
    pub reverse: bool,
    /// Underlined.
    pub underline: bool,
}

impl Style {
    /// Returns a style with no color or attribute.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            bg: None,
            bold: false,
            dim: false,
            fg: None,
            italic: false,
            reverse: false,
            underline: false,
        }
    }

    /// Sets the foreground color.
    #[must_use]
    pub const fn fg(mut self, color: Color) -> Self {
        self.fg = Some(color);
        self
    }

    /// Sets the background color.
    #[must_use]
    pub const fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    /// Makes the text bold.
    #[must_use]
    pub const fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    /// Dims the text.
    #[must_use]
    pub const fn dim(mut self) -> Self {
        self.dim = true;
        self
    }

    /// Makes the text italic.
    #[must_use]
    pub const fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    /// Swaps the foreground and background.
    #[must_use]
    pub const fn reverse(mut self) -> Self {
        self.reverse = true;
        self
    }

    /// Underlines the text.
    #[must_use]
    pub const fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    /// Returns the style with `bg` as its background, unless it has one.
    pub(crate) fn on(mut self, bg: Option<Color>) -> Self {
        self.bg = self.bg.or(bg);
        self
    }

    /// Returns the SGR parameters of the style, empty for a plain style.
    fn sgr(self) -> String {
        let attributes = [
            (self.bold, "1"),
            (self.dim, "2"),
            (self.italic, "3"),
            (self.underline, "4"),
            (self.reverse, "7"),
        ];
        let mut codes = attributes
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, code)| (*code).to_owned())
            .collect::<Vec<_>>();
        codes.extend(self.fg.map(|color| color.sgr(false)));
        codes.extend(self.bg.map(|color| color.sgr(true)));
        codes.join(";")
    }

    /// Wraps `text` in the escape codes of the style. Empty text and a plain style add none.
    pub fn paint(self, text: &str) -> String {
        let sgr = self.sgr();
        if text.is_empty() || sgr.is_empty() {
            text.to_owned()
        } else {
            format!("\x1b[{sgr}m{text}\x1b[0m")
        }
    }
}

/// The style of each part of help and errors.
///
/// Start from [`Theme::default`] or [`Theme::monochrome`] and change what you need:
///
/// ```
/// use incur_style::{Color, Style, Theme};
///
/// let mut theme = Theme::default().accent(Color::Fixed(39));
/// theme.flag = Style::new().fg(Color::Ansi(2));
/// ```
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct Theme {
    /// Argument names.
    pub argument: Style,
    /// The background of the blocks around usage lines and examples. Only its background is
    /// used; without one, there is no block.
    pub codeblock: Style,
    /// Subcommand names.
    pub command: Style,
    /// Example comments and what a suggested command does.
    pub comment: Style,
    /// Option defaults.
    pub default: Style,
    /// The description at the top of help.
    pub description: Style,
    /// The `ERROR` badge.
    pub error_badge: Style,
    /// Error messages.
    pub error_message: Style,
    /// Flags and environment variables.
    pub flag: Style,
    /// Hints after help and errors.
    pub hint: Style,
    /// Value placeholders, versions, error codes, and labels.
    pub placeholder: Style,
    /// The program name in usage lines, examples, and suggestions.
    pub program: Style,
    /// Quoted strings in examples.
    pub quoted: Style,
    /// Section titles.
    pub title: Style,
}

impl Default for Theme {
    /// A pink and violet theme on a dark gray block.
    fn default() -> Self {
        let dimmed = Style::new().fg(Color::Fixed(245));
        Self {
            argument: Style::new().fg(Color::Fixed(252)),
            codeblock: Style::new().bg(Color::Fixed(236)),
            command: Style::new().fg(Color::Fixed(212)).bold(),
            comment: Style::new().fg(Color::Fixed(243)).italic(),
            default: dimmed,
            description: Style::new(),
            error_badge: Style::new()
                .fg(Color::Fixed(231))
                .bg(Color::Fixed(204))
                .bold(),
            error_message: Style::new().fg(Color::Fixed(210)),
            flag: Style::new().fg(Color::Fixed(156)),
            hint: dimmed.italic(),
            placeholder: dimmed,
            program: Style::new().fg(Color::Fixed(141)).bold(),
            quoted: Style::new().fg(Color::Fixed(222)),
            title: Style::new().fg(Color::Fixed(212)).bold(),
        }
    }
}

impl Theme {
    /// A theme without colors: bold titles and names, dimmed placeholders and comments, and a
    /// reversed error badge. It suits terminals with unknown palettes.
    #[must_use]
    pub fn monochrome() -> Self {
        let bold = Style::new().bold();
        let dimmed = Style::new().dim();
        Self {
            argument: Style::new(),
            codeblock: Style::new(),
            command: bold,
            comment: dimmed.italic(),
            default: dimmed,
            description: Style::new(),
            error_badge: bold.reverse(),
            error_message: Style::new(),
            flag: bold,
            hint: dimmed,
            placeholder: dimmed,
            program: bold,
            quoted: Style::new().italic(),
            title: bold.underline(),
        }
    }

    /// Recolors the section titles, subcommand names, and the error badge with `color`.
    #[must_use]
    pub fn accent(mut self, color: Color) -> Self {
        self.title.fg = Some(color);
        self.command.fg = Some(color);
        self.error_badge.bg = Some(color);
        self
    }
}
