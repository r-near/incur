//! The names of incur's built-in flags, which options cannot take, and the checks that reject
//! them.
//!
//! incur reads its own flags before a command parses its options, so an option named like one
//! would never see its value. Derived commands are checked at compile time by
//! [`check`], which also rejects two flattened groups that declare the same option. Every other
//! command is checked when it is registered with [`Cli::command`](crate::Cli::command) or
//! [`Cli::root`](crate::Cli::root).

use crate::schema::{Kind, Type};

/// incur's built-in flags, by option name. A command option may be named `version` when it takes
/// a value, since a bare `--version` is the only form incur reads.
pub(crate) const BUILTIN: [&str; 15] = [
    "fullOutput",
    "format",
    "json",
    "llms",
    "llmsFull",
    "mcp",
    "help",
    "incurBinaryApply",
    "incurUpdateCheck",
    "version",
    "schema",
    "filterOutput",
    "tokenLimit",
    "tokenOffset",
    "tokenCount",
];

/// The built-in short flag, `-h`.
pub(crate) const SHORT: char = 'h';

/// Returns the flag of an option name: `--dry-run` for `dryRun`.
fn flag(name: &str) -> String {
    format!("--{}", crate::js::to_kebab(name))
}

/// Panics when an option of the command at `path` takes the name of a built-in flag (those in
/// [`BUILTIN`], `--update` when `update` is on, and the config flag and its `--no-` form), or
/// the name of another of its options, as two flattened types can.
pub(crate) fn check_command(
    path: &str,
    options: Option<&Type>,
    update: bool,
    config: Option<&str>,
) {
    let Some(options) = options else {
        return;
    };
    let fields = options.fields();
    for (index, field) in fields.iter().enumerate() {
        let name = field.name.as_str();
        assert!(
            !fields[..index].iter().any(|other| other.name == field.name),
            "Option '{}' of command '{path}' is declared twice. Rename one of them.",
            flag(name),
        );
        let builtin = BUILTIN.contains(&name)
            && (name != "version" || matches!(field.ty.kind, Kind::Boolean));
        let taken = builtin
            || (update && name == "update")
            || config.is_some_and(|flag| {
                let mut chars = flag.chars();
                let capitalized = chars
                    .next()
                    .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                    .unwrap_or_default();
                name == flag || name == format!("no{capitalized}")
            });
        assert!(
            !taken,
            "Option '{}' of command '{path}' conflicts with the built-in {} flag. Choose a \
             different name.",
            flag(name),
            flag(name),
        );
        assert!(
            field.alias != Some(SHORT),
            "Alias '-{SHORT}' for option '{}' of command '{path}' conflicts with the built-in \
             -{SHORT} flag. Choose a different alias.",
            flag(name),
        );
    }
}

/// The option names a type declares, for the compile-time checks of derived commands.
#[doc(hidden)]
#[derive(Debug)]
pub struct Names {
    /// Who declares the names, such as `` `SignerOpts` ``.
    pub label: &'static str,
    /// Option names, as the schema spells them.
    pub fields: &'static [&'static str],
    /// Single-character aliases.
    pub aliases: &'static [char],
    /// The names of flattened types.
    pub flattened: &'static [&'static Names],
}

impl Names {
    /// No names, the default of types that do not derive `Schema`.
    pub const EMPTY: Self = Self {
        label: "",
        fields: &[],
        aliases: &[],
        flattened: &[],
    };
}

/// The most option names a derived command checks.
const MAX: usize = 512;

/// The longest compile-time error message.
const MESSAGE: usize = 512;

/// A compile-time error message.
struct Message {
    /// The bytes written so far.
    bytes: [u8; MESSAGE],
    /// How many bytes are written.
    len: usize,
}

impl Message {
    /// Starts an empty message.
    const fn new() -> Self {
        Self {
            bytes: [0; MESSAGE],
            len: 0,
        }
    }

    /// Appends text, truncating at the buffer size.
    const fn push(mut self, text: &str) -> Self {
        let text = text.as_bytes();
        let mut i = 0;
        while i < text.len() && self.len < MESSAGE {
            self.bytes[self.len] = text[i];
            self.len += 1;
            i += 1;
        }
        self
    }

    /// Appends an option name as its flag: `--dry-run` for `dryRun`.
    const fn flag(mut self, name: &str) -> Self {
        self = self.push("--");
        let name = name.as_bytes();
        let mut i = 0;
        while i < name.len() && self.len + 1 < MESSAGE {
            let byte = name[i];
            if byte.is_ascii_uppercase() {
                self.bytes[self.len] = b'-';
                self.bytes[self.len + 1] = byte.to_ascii_lowercase();
                self.len += 2;
            } else {
                self.bytes[self.len] = byte;
                self.len += 1;
            }
            i += 1;
        }
        self
    }

    /// Appends a character.
    const fn char(self, ch: char) -> Self {
        let mut buffer = [0; 4];
        self.push(ch.encode_utf8(&mut buffer))
    }

    /// Panics with the message.
    const fn fail(self) -> ! {
        // Truncation can split a character, so fall back to a fixed message.
        match core::str::from_utf8(self.bytes.split_at(self.len).0) {
            Ok(message) => panic!("{}", message),
            Err(_) => panic!("conflicting incur option names"),
        }
    }
}

/// Compares two strings.
const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Collects every option name and alias of `names` and its flattened types, with who declares
/// each.
const fn collect(
    names: &'static Names,
    fields: &mut [(&'static str, &'static str); MAX],
    aliases: &mut [(char, &'static str); MAX],
    counts: &mut (usize, usize),
) {
    let mut i = 0;
    while i < names.fields.len() {
        if counts.0 < MAX {
            fields[counts.0] = (names.fields[i], names.label);
            counts.0 += 1;
        }
        i += 1;
    }
    let mut i = 0;
    while i < names.aliases.len() {
        if counts.1 < MAX {
            aliases[counts.1] = (names.aliases[i], names.label);
            counts.1 += 1;
        }
        i += 1;
    }
    let mut i = 0;
    while i < names.flattened.len() {
        collect(names.flattened[i], fields, aliases, counts);
        i += 1;
    }
}

/// Fails to compile when an option of a derived command, or of a type it flattens, takes the
/// name or alias of a built-in flag, or when two of them share a name or alias.
///
/// A `version` option passes here; [`Cli::command`](crate::Cli::command) rejects it when it
/// is a boolean flag.
pub const fn check(names: &'static Names) {
    let mut fields = [("", ""); MAX];
    let mut aliases = [('\0', ""); MAX];
    let mut counts = (0, 0);
    collect(names, &mut fields, &mut aliases, &mut counts);
    let mut i = 0;
    while i < counts.0 {
        let (name, owner) = fields[i];
        let mut b = 0;
        while b < BUILTIN.len() {
            if same(name, BUILTIN[b]) && !same(name, "version") {
                Message::new()
                    .push("option `")
                    .flag(name)
                    .push("` of ")
                    .push(owner)
                    .push(" conflicts with incur's built-in `")
                    .flag(name)
                    .push("` flag; choose a different name")
                    .fail();
            }
            b += 1;
        }
        let mut j = i + 1;
        while j < counts.0 {
            if same(name, fields[j].0) {
                Message::new()
                    .push("option `")
                    .flag(name)
                    .push("` is declared by both ")
                    .push(owner)
                    .push(" and ")
                    .push(fields[j].1)
                    .fail();
            }
            j += 1;
        }
        i += 1;
    }
    let mut i = 0;
    while i < counts.1 {
        let (alias, owner) = aliases[i];
        if alias == SHORT {
            Message::new()
                .push("alias `-")
                .char(alias)
                .push("` of ")
                .push(owner)
                .push(" conflicts with incur's built-in `-")
                .char(SHORT)
                .push("` flag; choose a different alias")
                .fail();
        }
        let mut j = i + 1;
        while j < counts.1 {
            if alias == aliases[j].0 {
                Message::new()
                    .push("alias `-")
                    .char(alias)
                    .push("` is declared by both ")
                    .push(owner)
                    .push(" and ")
                    .push(aliases[j].1)
                    .fail();
            }
            j += 1;
        }
        i += 1;
    }
}
