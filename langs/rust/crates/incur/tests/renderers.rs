//! The output and error renderers, the terminal handed to renderers, and help as data. Each
//! hook is off by default, so the plain output is checked alongside it.

use std::sync::{Arc, Mutex};

use futures::stream;
use incur::help::{Help, Kind, Terminal};
use incur::schema::Kind as SchemaKind;
use incur::{
    Cli, Command, Context, CtaBlock, Error, Failure, Fetch, FetchCommand, Io, Schema, Success,
};
use serde::Deserialize;
use serde_json::{Value, json};

/// The exit code and both output streams of one invocation.
struct Ran {
    exit: i32,
    stdout: String,
    stderr: String,
}

/// Serves `argv` on a terminal, or not, with environment variables.
fn serve(cli: &Cli, argv: &[&str], tty: bool, env: &[(&str, &str)]) -> Ran {
    let argv = argv.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    let vars = env
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect::<Vec<_>>();
    let lookup = move |key: &str| vars.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
    let mut lines = stream::empty();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let exit = cli.serve_with(
        &argv,
        &mut Io {
            env: &lookup,
            stderr: &mut stderr,
            stdin: &mut lines,
            stdout: &mut stdout,
            tty,
        },
    );
    Ran {
        exit,
        stdout: String::from_utf8(stdout).unwrap(),
        stderr: String::from_utf8(stderr).unwrap(),
    }
}

/// A CLI with a failing command, a stream that fails partway, and a fetch command.
fn base() -> Cli {
    Cli::new("tool")
        .update(false)
        .sync(false)
        .command(
            "fail",
            Command::new()
                .description("Always fails")
                .run(|_: Context| -> Result<Value, Error> {
                    Err(Error::new("DENIED", "Not allowed")
                        .hint("Ask an admin.")
                        .cta(CtaBlock::new(["status"])))
                }),
        )
        .command(
            "flow",
            Command::new().run(|_: Context| {
                incur::stream(stream::iter(vec![
                    Ok(json!(1)),
                    Err(Error::new("BOOM", "Stream broke")),
                ]))
            }),
        )
        .fetch_command(
            "api",
            FetchCommand::new(Fetch::url("http://127.0.0.1:1")).description("The API"),
        )
}

/// Captures every failure the error renderer receives.
fn captured(cli: Cli) -> (Cli, Arc<Mutex<Vec<Failure>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let cli = cli.error_renderer(move |failure| {
        sink.lock().unwrap().push(failure.clone());
        format!("styled {}", failure.error.code)
    });
    (cli, seen)
}

#[test]
fn error_renderer_replaces_terminal_errors() {
    let (cli, seen) = captured(base());
    let cases: [(&[&str], &str); 6] = [
        (&["nope"], "COMMAND_NOT_FOUND"),
        (&["fail"], "DENIED"),
        (&["flow"], "BOOM"),
        (&["completions", "tcsh"], "INVALID_SHELL"),
        (&["mcp", "nope"], "COMMAND_NOT_FOUND"),
        (&["--token-limit", "x"], "UNKNOWN"),
    ];
    for (argv, code) in cases {
        let ran = serve(&cli, argv, true, &[]);
        assert_ne!(ran.exit, 0, "{argv:?}");
        assert!(
            ran.stdout.ends_with(&format!("styled {code}\n")),
            "{argv:?}: {}",
            ran.stdout
        );
        assert!(!ran.stdout.contains("Error"), "{argv:?}: {}", ran.stdout);
        assert_eq!(ran.stderr, "");
    }
    let seen = seen.lock().unwrap();
    let codes = seen
        .iter()
        .map(|f| f.error.code.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        codes,
        cases.iter().map(|(_, code)| *code).collect::<Vec<_>>()
    );
    assert!(seen.iter().all(|f| f.program == "tool"));

    // Suggestions arrive as data, with the CLI name folded in.
    let unknown = seen[0].suggestions.as_ref().unwrap();
    assert_eq!(unknown.label, "Suggested command:");
    assert_eq!(unknown.commands[0].command, "tool --help");
    assert_eq!(
        unknown.commands[0].description.as_deref(),
        Some("see all available commands")
    );
    let denied = &seen[1];
    assert_eq!(denied.error.hint.as_deref(), Some("Ask an admin."));
    let denied = denied.suggestions.as_ref().unwrap();
    assert_eq!(denied.commands[0].command, "tool status");
    assert_eq!(denied.commands[0].description, None);
    assert!(seen[2].suggestions.is_none());
    assert!(seen[3].suggestions.is_none());
    let builtin = seen[4].suggestions.as_ref().unwrap();
    assert_eq!(builtin.commands.last().unwrap().command, "tool mcp --help");
    assert!(seen[5].suggestions.is_none());
}

#[test]
fn error_renderer_leaves_agent_errors_alone() {
    let (styled, seen) = captured(base());
    let plain = base();
    for argv in [
        &["nope"][..],
        &["fail"],
        &["flow"],
        &["fail", "--format", "json"],
    ] {
        let a = serve(&styled, argv, false, &[]);
        let b = serve(&plain, argv, false, &[]);
        assert_eq!((a.exit, a.stdout, a.stderr), (b.exit, b.stdout, b.stderr));
    }
    // An explicit format on a terminal is for a program too.
    let a = serve(&styled, &["fail", "--json"], true, &[]);
    let b = serve(&plain, &["fail", "--json"], true, &[]);
    assert_eq!(a.stdout, b.stdout);
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn error_renderer_follows_errors_to_stderr() {
    let (cli, _) = captured(base().errors_to_stderr(true));
    let ran = serve(&cli, &["fail"], true, &[]);
    assert_eq!(ran.stdout, "");
    assert_eq!(ran.stderr, "styled DENIED\n");
}

#[test]
fn plain_terminal_errors_are_unchanged() {
    let ran = serve(&base(), &["fail"], true, &[]);
    assert_eq!(
        ran.stdout,
        "Error (DENIED): Not allowed\nHint: Ask an admin.\n\nSuggested command:\n  tool status\n"
    );
}

/// The terminal each renderer receives for an environment.
fn terminals(env: &[(&str, &str)]) -> (Terminal, Terminal) {
    let helps = Arc::new(Mutex::new(Vec::new()));
    let sink = helps.clone();
    let (cli, failures) = captured(base().help_renderer(move |help| {
        sink.lock().unwrap().push(help.terminal);
        String::new()
    }));
    serve(&cli, &["--help"], true, env);
    serve(&cli, &["nope"], true, env);
    let help = helps.lock().unwrap()[0];
    let failure = failures.lock().unwrap()[0].terminal;
    (help, failure)
}

#[test]
fn renderers_see_the_terminal() {
    let (help, failure) = terminals(&[]);
    assert_eq!(help, failure);
    assert!(help.color);
    assert_eq!(help.width, None);
    let (help, _) = terminals(&[("COLUMNS", "120")]);
    assert_eq!(help.width, Some(120));
    for env in [[("NO_COLOR", "1")], [("TERM", "dumb")]] {
        let (help, failure) = terminals(&env);
        assert!(!help.color && !failure.color, "{env:?}");
    }
    // An empty `NO_COLOR` does not count, and an unreadable width is no width.
    let (help, _) = terminals(&[("NO_COLOR", ""), ("COLUMNS", "wide"), ("TERM", "xterm")]);
    assert!(help.color);
    assert_eq!(help.width, None);
    let (help, _) = terminals(&[("COLUMNS", "0")]);
    assert_eq!(help.width, None);
    // Help built directly has the default terminal.
    assert_eq!(Help::fetch("tool api", None).terminal, Terminal::default());
}

#[test]
fn fetch_help_is_data() {
    let plain = serve(&base(), &["api", "--help"], true, &[]);
    let help = Help::fetch("tool api", Some("The API"));
    assert_eq!(plain.stdout, format!("{}\n", help.render()));
    assert!(
        plain
            .stdout
            .starts_with("tool api \u{2014} The API\n\nUsage: tool api <path> [options]\n"),
        "{}",
        plain.stdout
    );
    assert!(Help::fetch("tool", None).render().starts_with("tool\n\n"));

    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let cli = base().help_renderer(move |help| {
        sink.lock().unwrap().push(help.clone());
        "styled".into()
    });
    assert_eq!(
        serve(&cli, &["api", "--help"], true, &[]).stdout,
        "styled\n"
    );
    let help = seen.lock().unwrap().pop().unwrap();
    assert_eq!(help.kind, Kind::Fetch);
    assert_eq!(help.name, "tool api");
    assert_eq!(help.description.as_deref(), Some("The API"));
    assert_eq!(help.args[0].name, "path");
    let names = help
        .options
        .iter()
        .map(incur::help::Flag::text)
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "--method, -X <METHOD>",
            "--header, -H <Key: Val>",
            "--data, -d <json>",
            "--body <json>",
            "--<key> <value>",
        ]
    );
    assert_eq!(
        help.usage[0]
            .iter()
            .map(incur::help::Token::text)
            .collect::<Vec<_>>(),
        ["tool api", "<path>", "[options]"]
    );
}

/// Serves `argv` on another CLI and returns its standard output.
fn nested(argv: &[&str]) -> String {
    let inner = Cli::new("inner").update(false).sync(false).command(
        "ping",
        Command::new()
            .description("Answer")
            .run(|_: Context| json!({ "pong": true })),
    );
    let argv = argv.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    inner.serve_with(
        &argv,
        &mut Io {
            env: &|_| None,
            stderr: &mut stderr,
            stdin: &mut stream::empty(),
            stdout: &mut stdout,
            tty: false,
        },
    );
    String::from_utf8(stdout).unwrap()
}

#[test]
fn hooks_and_handlers_can_call_back_into_incur() {
    let cli = base()
        .help_renderer(|_| nested(&["--llms", "--format", "json"]))
        .command(
            "relay",
            Command::new().run(|_: Context| json!({ "inner": nested(&["ping", "--json"]) })),
        );
    let help = serve(&cli, &["--help"], true, &[]);
    assert!(
        help.stdout.contains("\"name\": \"ping\""),
        "{}",
        help.stdout
    );
    let relayed = serve(&cli, &["relay", "--json"], false, &[]);
    assert!(relayed.stdout.contains("pong"), "{}", relayed.stdout);
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the schema matters.")]
struct ListArgs {
    /// Who owns the items
    owner: String,
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the schema matters.")]
struct ListOptions {
    /// How to sort
    sort: Option<Order>,
    /// How many to show
    limit: Option<u32>,
}

#[derive(Deserialize, Schema)]
#[serde(rename_all = "lowercase")]
enum Order {
    Name,
    Date,
}

/// The base CLI with a listing command, a group, and a failing root command in the group.
fn richer() -> Cli {
    let pr = Cli::new("pr")
        .description("Pull requests")
        .root(Command::new().run(|_: Context| -> Result<Value, Error> {
            Err(Error::new("NO_REPO", "Not in a repository"))
        }))
        .command("merge", Command::new().run(|_: Context| json!({})));
    base()
        .command(
            "list",
            Command::new()
                .description("List items")
                .example("alice --sort name", Some("Alice's items by name"))
                .run(|_: Context<ListArgs, ListOptions>| json!({ "items": [1, 2], "total": 2 })),
        )
        .group(pr)
}

#[test]
fn output_renderer_replaces_terminal_output() {
    let seen = Arc::new(Mutex::new(Vec::<Success>::new()));
    let sink = seen.clone();
    let all = seen.clone();
    let cli = richer().output_renderer(move |success| {
        sink.lock().unwrap().push(success.clone());
        format!("styled {}", success.data)
    });
    let ran = serve(&cli, &["list", "alice"], true, &[("COLUMNS", "90")]);
    assert_eq!(ran.stdout, "styled {\"items\":[1,2],\"total\":2}\n");
    let filtered = serve(
        &cli,
        &["list", "alice", "--filter-output", "total"],
        true,
        &[],
    );
    assert_eq!(filtered.stdout, "styled 2\n");
    let limited = serve(&cli, &["list", "alice", "--token-limit", "1"], true, &[]);
    assert!(
        limited
            .stdout
            .starts_with("styled\n[truncated: showing tokens 0"),
        "{}",
        limited.stdout
    );
    let streamed = serve(&cli, &["flow"], true, &[]);
    assert!(
        streamed.stdout.starts_with("styled 1\n"),
        "{}",
        streamed.stdout
    );
    let seen = seen.lock().unwrap();
    assert_eq!(seen[0].command, "list");
    assert!(!seen[0].chunk);
    assert_eq!(seen[0].terminal.width, Some(90));
    assert!(seen.last().unwrap().chunk);
    assert_eq!(seen.last().unwrap().command, "flow");
    let count = seen.len();
    drop(seen);

    // Agents, explicit formats, and the plain CLI are unchanged.
    let plain = richer();
    for (argv, tty) in [
        (&["list", "alice"][..], false),
        (&["list", "alice", "--json"], true),
    ] {
        assert_eq!(
            serve(&cli, argv, tty, &[]).stdout,
            serve(&plain, argv, tty, &[]).stdout
        );
    }
    assert_eq!(
        serve(&plain, &["list", "alice"], true, &[]).stdout,
        "items[2]: 1,2\ntotal: 2\n"
    );
    assert_eq!(all.lock().unwrap().len(), count);

    // A root command has an empty path.
    let root = Cli::new("solo")
        .update(false)
        .sync(false)
        .root(Command::new().run(|_: Context| json!(1)))
        .output_renderer(|success| format!("[{}]", success.command));
    assert_eq!(serve(&root, &[], true, &[]).stdout, "[]\n");
}

#[test]
fn failures_name_the_command() {
    let (cli, seen) = captured(richer());
    for argv in [
        &["--token-limit", "x"][..],
        &["nope"],
        &["pr", "nope"],
        &["mcp", "nope"],
        &["completions", "tcsh"],
        &["fail"],
        &["flow"],
        &["pr"],
    ] {
        serve(&cli, argv, true, &[]);
    }
    let commands = seen
        .lock()
        .unwrap()
        .iter()
        .map(|failure| failure.command.clone())
        .collect::<Vec<_>>();
    let expected = [
        None,
        None,
        Some("pr"),
        Some("mcp"),
        Some("completions"),
        Some("fail"),
        Some("flow"),
        Some("pr"),
    ];
    assert_eq!(commands, expected.map(|command| command.map(str::to_owned)));
    // A failing root command has an empty path.
    let (root, seen) = captured(Cli::new("solo").update(false).sync(false).root(
        Command::new().run(|_: Context| -> Result<Value, Error> { Err(Error::new("NOPE", "No")) }),
    ));
    serve(&root, &[], true, &[]);
    assert_eq!(seen.lock().unwrap()[0].command.as_deref(), Some(""));
}

/// Captures every help a renderer receives.
fn helps(cli: Cli, argv: &[&[&str]]) -> Vec<Help> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let cli = cli.help_renderer(move |help| {
        sink.lock().unwrap().push(help.clone());
        String::new()
    });
    for argv in argv {
        serve(&cli, argv, true, &[]);
    }
    seen.lock().unwrap().clone()
}

#[test]
fn help_marks_built_in_commands() {
    let helps = helps(
        richer(),
        &[
            &["--help"],
            &["list", "--help"],
            &["completions", "--help"],
            &["mcp", "--help"],
            &["mcp", "add", "--help"],
        ],
    );
    let builtin = helps.iter().map(|help| help.builtin).collect::<Vec<_>>();
    assert_eq!(builtin, [false, false, true, true, true]);
}

#[test]
fn help_entries_and_flags_carry_details() {
    let helps = helps(richer(), &[&["--help"], &["list", "--help"]]);
    let root = &helps[0];
    let entry = |name: &str| root.commands.iter().find(|e| e.name == name).unwrap();
    let list = entry("list");
    assert_eq!(list.kind, Kind::Command);
    assert_eq!(list.args[0].name, "owner");
    assert!(matches!(list.args[0].ty.kind, SchemaKind::String { .. }));
    assert_eq!(list.options.len(), 2);
    assert_eq!(list.examples[0].command, "alice --sort name");
    assert_eq!(entry("pr").kind, Kind::Group);
    assert!(entry("pr").options.is_empty());
    assert_eq!(entry("api").kind, Kind::Fetch);
    let kinds = root
        .integrations
        .iter()
        .map(|e| (e.name.as_str(), e.kind))
        .collect::<Vec<_>>();
    assert!(kinds.contains(&("completions", Kind::Command)), "{kinds:?}");
    assert!(kinds.contains(&("mcp", Kind::Group)), "{kinds:?}");

    let command = &helps[1];
    let sort = command
        .options
        .iter()
        .find(|f| f.names[0] == "--sort")
        .unwrap();
    assert!(
        matches!(&sort.ty.as_ref().unwrap().kind, SchemaKind::Enum(values) if values == &["name", "date"]),
        "{sort:?}"
    );
    assert!(command.global_flags.iter().all(|flag| flag.ty.is_none()));
    assert_eq!(
        command.args[0].ty.description.as_deref(),
        Some("Who owns the items")
    );
}
