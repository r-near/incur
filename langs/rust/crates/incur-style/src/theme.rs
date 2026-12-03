//! Colors, styles, and the theme that assigns them to each part of help and errors.

use incur::help::Colors;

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

/// Returns an indexed color of the 6×6×6 cube or the gray ramp, `16` to `255`, as xterm draws
/// it.
fn indexed(index: u8) -> (u8, u8, u8) {
    const LEVELS: [u8; 6] = [0, 95, 135, 175, 215, 255];
    if index < 232 {
        let cube = usize::from(index.saturating_sub(16));
        (LEVELS[cube / 36], LEVELS[cube / 6 % 6], LEVELS[cube % 6])
    } else {
        let gray = 8 + 10 * (index - 232);
        (gray, gray, gray)
    }
}

/// Returns the index of the cube or gray ramp color nearest to `rgb`.
fn nearest(rgb: (u8, u8, u8)) -> u8 {
    let distance = |index: &u8| {
        let (r, g, b) = indexed(*index);
        [(r, rgb.0), (g, rgb.1), (b, rgb.2)]
            .iter()
            .map(|(a, b)| u32::from(a.abs_diff(*b)).pow(2))
            .sum::<u32>()
    };
    (16..=255).min_by_key(distance).unwrap_or_default()
}

/// Returns the ANSI color with the hue and brightness of `rgb`: black, gray, or white for
/// colors with little saturation, and otherwise the nearest of the six hues, bright when the
/// color is. Nearest by distance would turn most colors gray.
fn ansi((r, g, b): (u8, u8, u8)) -> u8 {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    let max = r.max(g).max(b);
    let chroma = max - r.min(g).min(b);
    if chroma < 32 || chroma * 4 < max {
        return match max {
            0..64 => 0,
            64..160 => 8,
            160..224 => 7,
            _ => 15,
        };
    }
    let hue = if max == r {
        60 * (g - b) / chroma
    } else if max == g {
        120 + 60 * (b - r) / chroma
    } else {
        240 + 60 * (r - g) / chroma
    };
    // Red, yellow, green, cyan, blue, and magenta, every 60 degrees.
    let sector = usize::try_from((hue + 30).rem_euclid(360) / 60).unwrap_or_default();
    [1, 3, 2, 6, 4, 5][sector] + if max > 191 { 8 } else { 0 }
}

impl Color {
    /// Returns the nearest color a terminal with `colors` can show: 24-bit colors become the
    /// nearest of the 256 indexed colors, and either becomes one of the 16 ANSI colors.
    pub(crate) fn downsample(self, colors: Colors) -> Self {
        match (self, colors) {
            (Self::Rgb(r, g, b), Colors::Ansi256) => Self::Fixed(nearest((r, g, b))),
            (Self::Rgb(r, g, b), Colors::Ansi) => Self::Ansi(ansi((r, g, b))),
            (Self::Fixed(index), Colors::Ansi) if index >= 16 => Self::Ansi(ansi(indexed(index))),
            (color, _) => color,
        }
    }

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

    /// Returns the style with colors a terminal with `colors` can show.
    pub(crate) fn downsample(mut self, colors: Colors) -> Self {
        self.fg = self.fg.map(|color| color.downsample(colors));
        self.bg = self.bg.map(|color| color.downsample(colors));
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
/// Start from [`Theme::default`], [`Theme::fang`], [`Theme::fang_light`], or
/// [`Theme::monochrome`] and change what you need:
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
    /// Subcommand names, with the required arguments after them in usage lines and command
    /// lists.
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
    /// The optional parts of usage lines and command lists: `[args]`, `[--flags]`, and
    /// `<command>`.
    pub optional: Style,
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
            optional: dimmed,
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
            optional: dimmed,
            placeholder: dimmed,
            program: bold,
            quoted: Style::new().italic(),
            title: bold.underline(),
        }
    }

    /// The colors of Charm's fang on a dark terminal, from the charmtone palette: violet titles,
    /// a blue program name, pink commands, and green flags on a charcoal block.
    ///
    /// Terminals with fewer colors, by `COLORTERM` and `TERM`, get the nearest ones they have.
    #[must_use]
    pub fn fang() -> Self {
        let ash = Style::new().fg(Color::Rgb(0xDF, 0xDB, 0xDD));
        let squid = Style::new().fg(Color::Rgb(0x85, 0x83, 0x92));
        let comment = Style::new().fg(Color::Rgb(0x74, 0x72, 0x82));
        Self {
            argument: ash,
            codeblock: Style::new().bg(Color::Rgb(0x2F, 0x2E, 0x36)),
            command: Style::new().fg(Color::Rgb(0xFF, 0x79, 0xD0)),
            comment,
            default: squid,
            description: ash,
            error_badge: Self::cherry(),
            error_message: ash,
            flag: Style::new().fg(Color::Rgb(0x12, 0xC7, 0x8F)),
            hint: comment,
            optional: Style::new().fg(Color::Rgb(0x60, 0x5F, 0x6B)),
            placeholder: squid,
            program: Style::new().fg(Color::Rgb(0x72, 0x72, 0xFF)),
            quoted: Style::new().fg(Color::Rgb(0xFF, 0x7F, 0x90)),
            title: Style::new().fg(Color::Rgb(0x6B, 0x50, 0xFF)).bold(),
        }
    }

    /// The colors of Charm's fang on a light terminal, on a pale gray block.
    #[must_use]
    pub fn fang_light() -> Self {
        let charcoal = Style::new().fg(Color::Rgb(0x3A, 0x39, 0x43));
        let squid = Style::new().fg(Color::Rgb(0x85, 0x83, 0x92));
        Self {
            argument: charcoal,
            codeblock: Style::new().bg(Color::Rgb(0xF1, 0xEF, 0xEF)),
            command: Style::new().fg(Color::Rgb(0xFF, 0x4F, 0xBF)),
            comment: squid,
            default: Style::new().fg(Color::Rgb(0xBF, 0xBC, 0xC8)),
            description: charcoal,
            error_badge: Self::cherry(),
            error_message: charcoal,
            flag: Style::new().fg(Color::Rgb(0x0C, 0xB3, 0x7F)),
            hint: squid,
            optional: squid,
            placeholder: squid,
            program: Style::new().fg(Color::Rgb(0x00, 0xA4, 0xFF)),
            quoted: Style::new().fg(Color::Rgb(0xFF, 0x57, 0x7D)),
            title: Style::new().fg(Color::Rgb(0x6B, 0x50, 0xFF)).bold(),
        }
    }

    /// fang's error badge: bold cream on cherry.
    fn cherry() -> Style {
        Style::new()
            .fg(Color::Rgb(0xFF, 0xFA, 0xF1))
            .bg(Color::Rgb(0xFF, 0x38, 0x8B))
            .bold()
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
