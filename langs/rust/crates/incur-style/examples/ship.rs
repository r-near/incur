//! A small CLI with styled help and errors: `cargo run -p incur-style --example ship -- --help`.
//!
//! Try `deploy --help`, `deploy` (a missing argument), `rollback` (a failed command), and
//! `nope` (an unknown command). Set `NO_COLOR=1` for the same layout without color.

use incur::{Cli, Command, Context, CtaBlock, Error, Schema};
use incur_style::{Globals, StyleExt, Styled, Theme};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Schema)]
struct Args {
    /// Where to deploy: an environment name such as staging or prod
    target: String,
}

#[derive(Deserialize, Schema)]
struct Options {
    /// How many replicas to run once the new build passes its health checks
    #[serde(default = "one")]
    replicas: f64,
    /// Roll out gradually
    canary: Option<bool>,
}

/// The default replica count.
fn one() -> f64 {
    1.0
}

/// The example CLI.
pub(crate) fn cli() -> Cli {
    let pr = Cli::new("pr")
        .description("Work with pull requests")
        .command(
            "merge",
            Command::new()
                .description("Merge a pull request")
                .run(|_: Context| json!({ "merged": true })),
        );
    Cli::new("ship")
        .description("Ship builds to your servers")
        .version("1.0.0")
        .update(false)
        .sync(false)
        .command(
            "deploy",
            Command::new()
                .description("Deploy a build")
                .example("prod --replicas 3", Some("Deploy to production"))
                .example("staging --canary", Some("Try a canary on staging"))
                .hint("Deploys to prod need a passing build on main.")
                .run(|c: Context<Args, Options>| {
                    json!({ "target": c.args.target, "replicas": c.options.replicas, "canary": c.options.canary })
                }),
        )
        .command(
            "rollback",
            Command::new()
                .description("Roll back the last deploy")
                .run(|_: Context| -> Result<Value, Error> {
                    Err(Error::new("NO_PREVIOUS_BUILD", "There is no earlier build to roll back to.")
                        .hint("Deploy at least twice before rolling back.")
                        .cta(CtaBlock::new(["deploy staging", "deploy --help"])))
                }),
        )
        .group(pr)
        .styled(Styled::new(Theme::default()).globals(Globals::Compact))
}

fn main() {
    cli().serve();
}
