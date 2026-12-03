//! Option names `#[derive(Parser)]` rejects: built-in flags, and names two declarations share.

use incur::{Parser, Schema};
use serde::Deserialize;

#[derive(Deserialize, Schema)]
struct Signer {
    /// Signer account
    account: Option<String>,
    /// Skip confirmation
    #[incur(alias = 'y')]
    yes: bool,
}

#[derive(Deserialize, Schema)]
struct Output {
    /// Output format
    format: Option<String>,
}

#[derive(Deserialize, Schema)]
struct Account {
    /// Account to use
    account: Option<String>,
}

#[derive(Deserialize, Schema)]
struct Short {
    /// Hide output
    #[incur(alias = 'h')]
    hidden: bool,
}

#[derive(Deserialize, Schema)]
struct Nested {
    #[serde(flatten)]
    signer: Signer,
}

/// An option named like a built-in flag.
#[derive(Parser)]
struct Own {
    format: Option<String>,
}

/// A built-in flag in a flattened type.
#[derive(Parser)]
struct Flattened {
    #[incur(flatten)]
    output: Output,
}

/// Two flattened types that declare the same option.
#[derive(Parser)]
enum Cmd {
    Send {
        #[incur(flatten)]
        signer: Signer,
        #[incur(flatten)]
        account: Account,
    },
    Alias {
        #[incur(alias = 'y')]
        yes_all: bool,
        #[incur(flatten)]
        signer: Option<Signer>,
    },
}

/// A nested flattened type colliding with an own option.
#[derive(Parser)]
struct Deep {
    account: Option<String>,
    #[incur(flatten)]
    nested: Nested,
}

/// The built-in short flag.
#[derive(Parser)]
struct Help {
    #[incur(flatten)]
    short: Short,
}

#[derive(Deserialize, Schema)]
struct Snake {
    /// Print without sending
    dry_run: bool,
}

/// A group field is named in camelCase, so it clashes with the same field inline.
#[derive(Parser)]
struct Cased {
    dry_run: bool,
    #[incur(flatten)]
    snake: Snake,
}

fn main() {}
