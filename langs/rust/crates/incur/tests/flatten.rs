//! Flattened option groups and reserved option names.
//!
//! A command with `#[incur(flatten)]` must behave exactly like one that declares the same fields
//! inline, on every surface: parsing, help, `--schema`, the manifests, MCP, config defaults, and
//! completions. These tests compare the two byte for byte.

use futures::stream;
use incur::{Cli, Command, Config, Context, Io, Mcp, Parser, Schema};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Serves `argv` with an environment and standard input lines, and returns the exit code and
/// both output streams.
fn serve(cli: &Cli, argv: &[&str], env: &[(&str, &str)], stdin: &[&str]) -> String {
    let argv = argv.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    let vars = env
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect::<Vec<_>>();
    let lookup = move |key: &str| vars.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
    let mut lines = stream::iter(
        stdin
            .iter()
            .map(|line| (*line).to_owned())
            .collect::<Vec<_>>(),
    );
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let exit = cli.serve_with(
        &argv,
        &mut Io {
            env: &lookup,
            stderr: &mut stderr,
            stdin: &mut lines,
            stdout: &mut stdout,
            tty: false,
        },
    );
    let mut text = format!(
        "exit {exit}\n{}{}",
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap()
    );
    while let Some(start) = text.find("duration: ").map(|i| i + 10) {
        let end = start + text[start..].find('\n').unwrap();
        text.replace_range(start - 10..end, "DURATION");
    }
    text
}

/// Signing options shared by every write.
#[derive(Debug, Deserialize, Schema, Serialize)]
struct Signer {
    /// Signer account
    #[incur(alias = 's')]
    account: Option<String>,
    /// Skip the confirmation prompt
    yes: bool,
    /// Extra keys to sign with
    keys: Vec<String>,
    /// Network to send to
    #[serde(default = "testnet")]
    network: String,
    #[serde(flatten)]
    fees: Fees,
}

/// Fee options, nested in [`Signer`].
#[derive(Debug, Deserialize, Schema, Serialize)]
struct Fees {
    /// Gas limit
    gas: Option<f64>,
}

/// The default network.
fn testnet() -> String {
    "testnet".into()
}

/// Output options, for a second flattened group.
#[derive(Debug, Deserialize, Schema, Serialize)]
struct Output {
    /// Show raw values
    raw: Option<bool>,
}

/// Commands that flatten [`Signer`].
#[derive(Debug, Parser, Serialize)]
#[incur(name = "tool")]
enum Flat {
    /// Send tokens
    #[incur(example = "bob --account alice --yes")]
    Send {
        /// Receiver
        #[incur(arg)]
        to: String,
        #[incur(flatten)]
        signer: Signer,
        /// Amount to send
        amount: Option<f64>,
        #[incur(flatten)]
        output: Output,
    },
    /// Read an account
    View {
        /// Account to read
        #[incur(arg)]
        id: String,
    },
}

/// The same commands with [`Signer`]'s fields written inline.
#[derive(Debug, Parser, Serialize)]
#[incur(name = "tool")]
enum Inline {
    /// Send tokens
    #[incur(example = "bob --account alice --yes")]
    Send {
        /// Receiver
        #[incur(arg)]
        to: String,
        /// Signer account
        #[incur(alias = 's')]
        account: Option<String>,
        /// Skip the confirmation prompt
        yes: bool,
        /// Extra keys to sign with
        keys: Vec<String>,
        /// Network to send to
        #[serde(default = "testnet")]
        network: String,
        /// Gas limit
        gas: Option<f64>,
        /// Amount to send
        amount: Option<f64>,
        /// Show raw values
        raw: Option<bool>,
    },
    /// Read an account
    View {
        /// Account to read
        #[incur(arg)]
        id: String,
    },
}

/// Serves a derived CLI that echoes the parsed command, with config defaults.
fn cli<T: Parser + Serialize>() -> Cli {
    T::cli()
        .update(false)
        .sync(false)
        .config(config())
        .handle(|command: T, _| serde_json::to_value(command).unwrap())
}

/// Config-file defaults from `--config <path>`.
fn config() -> Config {
    Config {
        flag: Some("config".into()),
        ..Config::default()
    }
}

/// The MCP session lines that list tools.
const SESSION: [&str; 3] = [
    r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
    r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
    r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
];

/// An invocation: argv, environment variables, and standard input lines.
type Case = (
    &'static [&'static str],
    &'static [(&'static str, &'static str)],
    &'static [&'static str],
);

#[test]
fn flattened_fields_match_inline_fields_on_every_surface() {
    let flat = cli::<Flat>().mcp(Mcp::new().discovery(incur::mcp::Discovery::Direct));
    let inline = cli::<Inline>().mcp(Mcp::new().discovery(incur::mcp::Discovery::Direct));
    let cases: [Case; 9] = [
        (&["send", "--help"], &[], &[]),
        (&["send", "--schema", "--format", "json"], &[], &[]),
        (&["--llms-full", "--format", "json"], &[], &[]),
        (&["--llms-full"], &[], &[]),
        (&["--mcp"], &[], &SESSION),
        (&["--", "tool", "send", "--"], &[("COMPLETE", "bash")], &[]),
        (&["--", "tool", "send", "-"], &[("COMPLETE", "zsh")], &[]),
        (&["view", "--help"], &[], &[]),
        (&["send", "--yes", "--format", "json"], &[], &[]),
    ];
    for (argv, env, stdin) in cases {
        assert_eq!(
            serve(&flat, argv, env, stdin),
            serve(&inline, argv, env, stdin),
            "{argv:?}"
        );
    }
    let help = serve(&flat, &["send", "--help"], &[], &[]);
    for line in [
        "  --account, -s <string>  Signer account",
        "  --network <string>      Network to send to (default: testnet)",
        "  --gas <number>          Gas limit",
        "  --raw                   Show raw values",
    ] {
        assert!(help.contains(line), "{help}");
    }
    let view = serve(&flat, &["view", "--help"], &[], &[]);
    assert!(!view.contains("--account"), "{view}");
}

#[test]
fn flattened_fields_parse_into_their_type() {
    let flat = cli::<Flat>();
    let argv = [
        "send", "bob", "-s", "alice", "--yes", "--keys", "k1", "--keys", "k2", "--gas", "30",
        "--raw", "true", "--json",
    ];
    assert_eq!(
        serve(&flat, &argv, &[], &[]),
        "exit 0\n{\n  \"Send\": {\n    \"to\": \"bob\",\n    \"signer\": {\n      \"account\": \"alice\",\n      \"yes\": true,\n      \"keys\": [\n        \"k1\",\n        \"k2\"\n      ],\n      \"network\": \"testnet\",\n      \"gas\": 30\n    },\n    \"amount\": null,\n    \"output\": {\n      \"raw\": true\n    }\n  }\n}\n"
    );
    let inline = cli::<Inline>();
    assert!(serve(&inline, &argv, &[], &[]).starts_with("exit 0\n"));
}

/// A command whose signer group is optional.
#[derive(Debug, Parser, Serialize)]
#[incur(name = "tool")]
struct Maybe {
    #[incur(flatten)]
    signer: Option<Signer>,
}

#[test]
fn optional_groups_are_none_unless_an_option_is_passed() {
    let cli = cli::<Maybe>();
    assert_eq!(
        serve(&cli, &["--json"], &[], &[]),
        "exit 0\n{\n  \"signer\": null\n}\n"
    );
    let some = serve(&cli, &["--account", "alice", "--json"], &[], &[]);
    assert!(
        some.contains("\"account\": \"alice\"") && some.contains("\"network\": \"testnet\""),
        "{some}"
    );
    let help = serve(&cli, &["--help"], &[], &[]);
    assert!(
        help.contains("  --network <string>      Network to send to\n"),
        "{help}"
    );
}

/// A group with a required option.
#[derive(Debug, Deserialize, Schema, Serialize)]
struct Target {
    /// Contract to call
    contract: String,
}

/// A command that flattens [`Target`].
#[derive(Parser, Serialize)]
struct Call {
    #[incur(flatten)]
    target: Target,
}

#[test]
fn required_options_of_a_group_stay_required() {
    let cli = cli::<Call>();
    let missing = serve(&cli, &["--json"], &[], &[]);
    assert!(
        missing.starts_with(
            "exit 1
"
        ),
        "{missing}"
    );
    assert!(missing.contains("contract"), "{missing}");
    assert_eq!(
        serve(&cli, &["--contract", "app.near", "--json"], &[], &[]),
        "exit 0\n{\n  \"target\": {\n    \"contract\": \"app.near\"\n  }\n}\n"
    );
}

#[test]
fn schema_derive_splices_flattened_fields() {
    /// A flattened `Option` makes each field optional.
    #[derive(Deserialize, Schema)]
    struct Wrapper {
        #[serde(flatten)]
        #[expect(dead_code, reason = "Only the schema matters.")]
        fees: Option<Fees>,
    }
    let names = Signer::schema()
        .fields()
        .iter()
        .map(|field| field.name.clone())
        .collect::<Vec<_>>();
    assert_eq!(names, ["account", "yes", "keys", "network", "gas"]);
    let wrapper = Wrapper::schema();
    assert!(wrapper.fields()[0].ty.optional);
    assert_eq!(Signer::NAMES.label, "`Signer`");
    assert_eq!(Signer::NAMES.fields, ["account", "yes", "keys", "network"]);
    assert_eq!(Signer::NAMES.aliases, ['s']);
    assert_eq!(Signer::NAMES.flattened[0].fields, ["gas"]);
    assert_eq!(<String as Schema>::NAMES.fields.len(), 0);
}

#[test]
fn config_defaults_reach_flattened_fields() {
    let dir = std::env::temp_dir().join(format!("incur-flatten-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("tool.json");
    std::fs::write(
        &path,
        r#"{"commands":{"send":{"options":{"account":"carol","network":"mainnet"}}}}"#,
    )
    .unwrap();
    let path = path.to_str().unwrap();
    let argv = ["send", "bob", "--config", path, "--json"];
    let flat = serve(&cli::<Flat>(), &argv, &[], &[]);
    assert!(flat.contains("\"account\": \"carol\""), "{flat}");
    assert!(flat.contains("\"network\": \"mainnet\""), "{flat}");
    let inline = serve(&cli::<Inline>(), &argv, &[], &[]);
    assert!(inline.contains("\"account\": \"carol\""), "{inline}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Returns the panic message of `f`.
fn panic_message(f: impl FnOnce() + std::panic::UnwindSafe) -> String {
    let error = std::panic::catch_unwind(f).unwrap_err();
    error
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| error.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap()
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the option name matters.")]
struct FormatOption {
    /// Output encoding
    format: Option<String>,
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the option name matters.")]
struct VersionFlag {
    /// Show the version
    version: bool,
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the option name matters.")]
struct VersionValue {
    /// Version to install
    version: Option<String>,
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the option name matters.")]
struct UpdateOption {
    /// Update the lockfile
    update: bool,
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the option name matters.")]
struct ConfigOption {
    /// Skip the config
    #[serde(rename = "noConfig")]
    no_config: bool,
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the option name matters.")]
struct ShortHelp {
    /// Hide output
    #[incur(alias = 'h')]
    hidden: bool,
}

/// A command that takes `T` as its options.
fn command<T: Schema + serde::de::DeserializeOwned + Send + 'static>() -> Command {
    Command::new().run(|_: Context<(), T>| json!({}))
}

#[test]
fn registering_a_command_rejects_built_in_flag_names() {
    assert_eq!(
        panic_message(|| {
            let _ = Cli::new("tool").command("send", command::<FormatOption>());
        }),
        "Option '--format' of command 'send' conflicts with the built-in --format flag. Choose a \
         different name."
    );
    assert_eq!(
        panic_message(|| {
            let _ = Cli::new("tool").root(command::<VersionFlag>());
        }),
        "Option '--version' of command 'tool' conflicts with the built-in --version flag. Choose a \
         different name."
    );
    assert_eq!(
        panic_message(|| {
            let _ = Cli::new("tool").command("lock", command::<UpdateOption>());
        }),
        "Option '--update' of command 'lock' conflicts with the built-in --update flag. Choose a \
         different name."
    );
    assert_eq!(
        panic_message(|| {
            let _ = Cli::new("tool")
                .config(config())
                .command("run", command::<ConfigOption>());
        }),
        "Option '--no-config' of command 'run' conflicts with the built-in --no-config flag. \
         Choose a different name."
    );
    assert_eq!(
        panic_message(|| {
            let _ = Cli::new("tool").command("list", command::<ShortHelp>());
        }),
        "Alias '-h' for option '--hidden' of command 'list' conflicts with the built-in -h flag. \
         Choose a different alias."
    );
    // A `version` that takes a value, `--update` with updates off, and commands without
    // options are fine.
    let _ = Cli::new("tool")
        .update(false)
        .command("install", command::<VersionValue>())
        .command("lock", command::<UpdateOption>())
        .command("bare", Command::new().run(|_: Context| json!({})))
        .root(command::<VersionValue>());
}

/// A type with a hand-written schema, which the compile-time check cannot see into.
#[derive(Deserialize)]
struct Manual {
    #[expect(dead_code, reason = "Only the option name matters.")]
    account: Option<String>,
}

impl Schema for Manual {
    fn schema() -> incur::schema::Type {
        incur::schema::Type::object(vec![incur::schema::Field::new(
            "account",
            String::schema().optional(),
        )])
    }
}

/// Flattens [`Signer`] and [`Manual`], which share `--account`.
#[derive(Parser)]
#[incur(name = "tool")]
#[expect(dead_code, reason = "Registering the command is what fails.")]
struct Clash {
    #[incur(flatten)]
    signer: Signer,
    #[incur(flatten)]
    manual: Manual,
}

#[test]
fn registering_a_command_rejects_options_declared_twice() {
    assert_eq!(
        panic_message(|| {
            let _ = Clash::cli().update(false).handle(|_: Clash, _| json!({}));
        }),
        "Option '--account' of command 'tool' is declared twice. Rename one of them."
    );
}

/// Builds names for the runtime checks.
const fn names(
    label: &'static str,
    fields: &'static [&'static str],
    aliases: &'static [char],
    flattened: &'static [&'static incur::__private::Names],
) -> incur::__private::Names {
    incur::__private::Names {
        label,
        fields,
        aliases,
        flattened,
    }
}

/// The names of a flattened group.
static GROUP: incur::__private::Names = names("`Signer`", &["account", "dryRun"], &['y'], &[]);

/// Runs the compile-time check at run time, returning its panic message.
fn check(names: &'static incur::__private::Names) -> Option<String> {
    std::panic::catch_unwind(|| incur::__private::check(names))
        .err()
        .map(|error| {
            error
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| error.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                .unwrap()
        })
}

#[test]
fn the_compile_time_check_names_both_sides() {
    static OK: incur::__private::Names = names("`Send`", &["amount", "version"], &['a'], &[&GROUP]);
    static BUILTIN: incur::__private::Names = names("`Send`", &["tokenLimit"], &[], &[]);
    static SHARED: incur::__private::Names = names("`Send`", &["dryRun"], &[], &[&GROUP]);
    static SHORT: incur::__private::Names = names("`Send`", &[], &['h'], &[]);
    static ALIAS: incur::__private::Names = names("`Send`", &[], &['y'], &[&GROUP]);
    // A message longer than the buffer, split inside a character, falls back to a fixed one.
    static LONG: incur::__private::Names = names(
        "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}",
        &["help"],
        &[],
        &[],
    );
    assert_eq!(check(&OK), None);
    assert_eq!(
        check(&BUILTIN).unwrap(),
        "option `--token-limit` of `Send` conflicts with incur's built-in `--token-limit` flag; \
         choose a different name"
    );
    assert_eq!(
        check(&SHARED).unwrap(),
        "option `--dry-run` is declared by both `Send` and `Signer`"
    );
    assert_eq!(
        check(&SHORT).unwrap(),
        "alias `-h` of `Send` conflicts with incur's built-in `-h` flag; choose a different alias"
    );
    assert_eq!(
        check(&ALIAS).unwrap(),
        "alias `-y` is declared by both `Send` and `Signer`"
    );
    assert_eq!(check(&LONG).unwrap(), "conflicting incur option names");
}

/// A group whose fields keep their Rust names, without `rename_all`.
#[derive(Debug, Deserialize, Schema, Serialize)]
struct Snake {
    /// Print the transaction without sending it
    dry_run: bool,
    /// Gas limit
    gas_limit: Option<u64>,
}

/// A command with the group, boxed, and the same fields inline.
#[derive(Parser, Serialize)]
enum Cased {
    /// Flattened
    Flat {
        #[incur(flatten)]
        snake: Box<Snake>,
    },
    /// Optional and boxed
    Maybe {
        #[incur(flatten)]
        snake: Option<Box<Snake>>,
    },
    /// Inline
    Inline {
        /// Print the transaction without sending it
        dry_run: bool,
        /// Gas limit
        gas_limit: Option<u64>,
    },
}

#[test]
fn flattened_fields_are_named_like_inline_fields() {
    let cli = cli::<Cased>();
    let flat = serve(&cli, &["flat", "--help"], &[], &[]);
    let inline = serve(&cli, &["inline", "--help"], &[], &[]);
    assert!(flat.contains("--dry-run"), "{flat}");
    assert!(flat.contains("--gas-limit <number>"), "{flat}");
    assert_eq!(
        flat.lines().skip(4).collect::<Vec<_>>(),
        inline.lines().skip(4).collect::<Vec<_>>()
    );
    assert_eq!(
        serve(
            &cli,
            &["flat", "--dry-run", "--gas-limit", "5", "--json"],
            &[],
            &[]
        ),
        "exit 0\n{\n  \"Flat\": {\n    \"snake\": {\n      \"dry_run\": true,\n      \"gas_limit\": 5\n    }\n  }\n}\n"
    );
    assert_eq!(
        serve(&cli, &["maybe", "--gas-limit", "7", "--json"], &[], &[]),
        "exit 0\n{\n  \"Maybe\": {\n    \"snake\": {\n      \"dry_run\": false,\n      \"gas_limit\": 7\n    }\n  }\n}\n"
    );
    assert_eq!(
        serve(&cli, &["maybe", "--json"], &[], &[]),
        "exit 0\n{\n  \"Maybe\": {\n    \"snake\": null\n  }\n}\n"
    );
    // The compile-time names are camelCase too, so they clash with inline fields as options do.
    assert_eq!(Snake::NAMES.fields, ["dryRun", "gasLimit"]);
    assert_eq!(<Box<Snake> as Schema>::NAMES.fields, ["dryRun", "gasLimit"]);
}
