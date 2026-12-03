//! `#[incur(flatten)]` fields `#[derive(Parser)]` rejects.

use incur::{Parser, Schema};
use serde::Deserialize;

#[derive(Deserialize, Schema)]
struct Signer {
    /// Signer account
    account: Option<String>,
}

#[derive(Parser)]
struct Positional {
    #[incur(flatten, arg)]
    signer: Signer,
}

#[derive(Parser)]
struct Renamed {
    #[incur(flatten, name = "who")]
    signer: Signer,
}

fn main() {}
