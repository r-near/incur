//! The error renderer, the terminal handed to renderers, and fetch help as data. Each hook is
//! off by default, so the plain output is checked alongside it.

use std::sync::{Arc, Mutex};

use futures::stream;
use incur::help::{Help, Kind, Terminal};
use incur::{Cli, Command, Context, CtaBlock, Error, Failure, Fetch, FetchCommand, Io};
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
