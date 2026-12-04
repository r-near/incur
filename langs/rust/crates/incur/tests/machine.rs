//! Opt-in machine output: errors on stderr, a usage exit code, a format for piped output, output
//! with a non-zero exit code, and a bare `mcp` that serves stdio. Every setting is off by
//! default, so these tests run each case with and without it.

use futures::stream;
use incur::{Cli, Command, Context, Error, Fetch, FetchCommand, Format, Io, Mcp, Parser, Schema};
use serde::Deserialize;
use serde_json::{Value, json};

/// The exit code and both output streams of one invocation.
struct Ran {
    exit: i32,
    stdout: String,
    stderr: String,
}

impl std::fmt::Display for Ran {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "exit {}\n--- stdout\n{}--- stderr\n{}",
            self.exit, self.stdout, self.stderr
        )
    }
}

/// Serves `argv` with the given terminal flag, environment, and standard input lines.
fn run_with(cli: &Cli, argv: &[&str], tty: bool, env: &[(&str, &str)], stdin: &[&str]) -> Ran {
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
            tty,
        },
    );
    // Durations vary between runs.
    let normalize = |bytes: Vec<u8>| {
        let mut text = String::from_utf8(bytes).unwrap();
        while let Some(start) = text.find("duration: ").map(|i| i + 10) {
            let end = start + text[start..].find('\n').unwrap();
            text.replace_range(start - 10..end, "DURATION");
        }
        text
    };
    Ran {
        exit,
        stdout: normalize(stdout),
        stderr: normalize(stderr),
    }
}

/// Serves `argv` without a terminal or environment.
fn run(cli: &Cli, argv: &[&str]) -> Ran {
    run_with(cli, argv, false, &[], &[])
}

/// Serves `argv` on a terminal.
fn tty(cli: &Cli, argv: &[&str]) -> Ran {
    run_with(cli, argv, true, &[], &[])
}

#[derive(Deserialize, Schema)]
struct Args {
    /// Who to greet
    name: String,
}

#[derive(Deserialize, Schema)]
struct Options {
    /// How many times
    times: Option<f64>,
}

#[derive(Deserialize, Schema)]
struct Globals {
    /// Network name
    #[expect(dead_code, reason = "Only its parsing matters.")]
    network: Option<String>,
}

#[derive(Deserialize, Schema)]
struct Token {
    /// API token
    #[serde(rename = "TOOL_TOKEN")]
    token: String,
}

/// A CLI with every kind of result: data, a handler error, data with an exit code, streams, a
/// command with its own format, and a fetch command.
fn base() -> Cli {
    let api = Fetch::new(|_: http::Request<incur::Body>| async {
        Ok(http::Response::new(incur::Body::from(r#"{"ok":1}"#)))
    });
    Cli::new("tool")
        .version("1.0.0")
        .update(false)
        .sync(false)
        .globals::<Globals>()
        .command(
            "greet",
            Command::new()
                .description("Greet someone")
                .run(|c: Context<Args, Options>| json!({ "hello": c.args.name, "times": c.options.times })),
        )
        .command(
            "fail",
            Command::new().run(|_: Context| {
                Err::<Value, _>(Error::new("BOOM", "It broke").exit_code(3))
            }),
        )
        .command(
            "landed",
            Command::new().run(|_: Context| incur::ok(json!({ "status": "failed" })).exit_code(4)),
        )
        .command(
            "ticks",
            Command::new().run(|_: Context| {
                incur::stream(stream::iter([Ok::<_, Error>(1), Ok(2)])).exit_code(5)
            }),
        )
        .command(
            "broken",
            Command::new().run(|_: Context| {
                incur::stream(stream::iter([Ok(1), Err(Error::new("CUT", "Stream cut"))])).exit_code(5)
            }),
        )
        .command(
            "explicit",
            Command::new().run(|c: Context| json!({ "format": format!("{:?}", c.format), "explicit": c.format_explicit })),
        )
        .command(
            "yaml",
            Command::new()
                .format(Format::Yaml)
                .run(|_: Context| json!({ "a": 1 })),
        )
        .fetch_command("api", FetchCommand::new(api))
}

/// Every machine-output setting on.
fn machine() -> Cli {
    base()
        .errors_to_stderr(true)
        .usage_exit_code(2)
        .piped_format(Format::Json)
}

#[test]
fn defaults_keep_errors_on_stdout_with_exit_1() {
    let cli = base();
    assert_eq!(
        run(&cli, &["nope"]).to_string(),
        "exit 1\n--- stdout\ncode: COMMAND_NOT_FOUND\nmessage: 'nope' is not a command for 'tool'.\ncta:\n  description: \"Suggested command:\"\n  commands[1]{command,description}:\n    tool --help,see all available commands\n--- stderr\n"
    );
    assert_eq!(
        run(&cli, &["greet", "--bogus"]).to_string(),
        "exit 1\n--- stdout\ncode: UNKNOWN\nmessage: \"Unknown flag: --bogus\"\n--- stderr\n"
    );
    assert_eq!(
        run(&cli, &["greet", "bob"]).to_string(),
        "exit 0\n--- stdout\nhello: bob\ntimes: null\n--- stderr\n"
    );
}

#[test]
fn errors_to_stderr_moves_error_envelopes() {
    let cli = base().errors_to_stderr(true);
    assert_eq!(
        run(&cli, &["fail"]).to_string(),
        "exit 3\n--- stdout\n--- stderr\ncode: BOOM\nmessage: It broke\n"
    );
    assert_eq!(
        run(&cli, &["fail", "--full-output"]).to_string(),
        "exit 3\n--- stdout\n--- stderr\nok: false\nerror:\n  code: BOOM\n  message: It broke\nmeta:\n  command: fail\n  DURATION\n"
    );
    // Data stays on stdout.
    assert_eq!(
        run(&cli, &["greet", "bob"]).to_string(),
        "exit 0\n--- stdout\nhello: bob\ntimes: null\n--- stderr\n"
    );
    assert_eq!(
        tty(&cli, &["fail"]).to_string(),
        "exit 3\n--- stdout\n--- stderr\nError (BOOM): It broke\n"
    );
}

#[test]
fn errors_to_stderr_moves_usage_errors() {
    let cli = base().errors_to_stderr(true);
    assert_eq!(
        tty(&cli, &["nope"]).to_string(),
        "exit 1\n--- stdout\n--- stderr\nError: 'nope' is not a command for 'tool'.\n\nSuggested command:\n  tool --help  # see all available commands\n"
    );
    assert_eq!(
        tty(&cli, &["greet"]).to_string(),
        "exit 1\n--- stdout\n--- stderr\nError: missing required argument <name>\nSee below for usage.\n\ntool greet — Greet someone\n\nUsage: tool greet <name> [options]\n\nArguments:\n  name  Who to greet\n\nOptions:\n  --times <number>  How many times\n\nGlobal Options:\n  --filter-output <keys>              Filter output by key paths (e.g. foo,bar.baz,a[0,3])\n  --format <toon|json|yaml|md|jsonl>  Output format\n  --full-output                       Show full output envelope\n  --help                              Show help\n  --json                              Shorthand for --format json\n  --llms, --llms-full                 Print LLM-readable manifest\n  --schema                            Show JSON Schema for command\n  --token-count                       Print token count of output (instead of output)\n  --token-limit <n>                   Limit output to n tokens\n  --token-offset <n>                  Skip first n tokens of output\n"
    );
    assert_eq!(
        run(&cli, &["--format", "bogus"]).to_string(),
        "exit 1\n--- stdout\n--- stderr\ncode: UNKNOWN\nmessage: \"Invalid format: \\\"bogus\\\". Expected one of: toon, json, yaml, md, jsonl\"\n"
    );
    assert_eq!(
        tty(&cli, &["mcp", "ad"]).to_string(),
        "exit 1\n--- stdout\n--- stderr\nError: 'ad' is not a command for 'tool mcp'. Did you mean 'add'?\n\nSuggested commands:\n  tool mcp add\n  tool mcp --help  # see all available commands\n"
    );
    assert_eq!(
        run(&cli, &["completions", "tcsh"]).to_string(),
        "exit 1\n--- stdout\n--- stderr\nError (INVALID_SHELL): Unknown shell 'tcsh'. Supported: bash, fish, nushell, zsh\n"
    );
    assert_eq!(
        run(&cli, &["nope", "--schema"]).to_string(),
        "exit 1\n--- stdout\n--- stderr\nError: 'nope' is not a command for 'tool'.\n"
    );
    assert_eq!(
        run(&cli, &["api", "--schema"]).to_string(),
        "exit 1\n--- stdout\n--- stderr\n--schema is not supported for fetch commands.\n"
    );
}

#[test]
fn errors_to_stderr_keeps_jsonl_error_records_in_the_stream() {
    let cli = base().errors_to_stderr(true);
    assert_eq!(
        run(&cli, &["broken", "--format", "jsonl"]).to_string(),
        "exit 1\n--- stdout\n{\"type\":\"chunk\",\"data\":1}\n{\"type\":\"error\",\"ok\":false,\"error\":{\"code\":\"CUT\",\"message\":\"Stream cut\"}}\n--- stderr\n"
    );
    // Without an explicit format, chunks print as they arrive and the error goes to stderr.
    assert_eq!(
        run(&cli, &["broken"]).to_string(),
        "exit 1\n--- stdout\n1\n--- stderr\nError (CUT): Stream cut\n"
    );
    assert_eq!(
        run(&cli, &["broken", "--json"]).to_string(),
        "exit 1\n--- stdout\n--- stderr\n{\n  \"code\": \"CUT\",\n  \"message\": \"Stream cut\"\n}\n"
    );
}

#[test]
fn usage_exit_code_applies_to_usage_errors_only() {
    let cli = base().usage_exit_code(2);
    for argv in [
        &["nope"][..],
        &["greet"],
        &["greet", "--bogus"],
        &["greet", "bob", "--times"],
        &["greet", "bob", "--times", "x"],
        &["greet", "bob", "extra"],
        &["--format", "bogus"],
        &["--network"],
        &["mcp", "ad"],
        &["completions", "tcsh"],
        &["nope", "--schema"],
        &["api", "--schema"],
        &["mcp", "add", "--agent"],
        &["api", "--network"],
    ] {
        assert_eq!(run(&cli, argv).exit, 2, "{argv:?}");
        assert_eq!(tty(&cli, argv).exit, 2, "{argv:?}");
        assert_eq!(run(&base(), argv).exit, 1, "{argv:?}");
    }
    // Handler errors keep their own exit code, or 1.
    assert_eq!(run(&cli, &["fail"]).exit, 3);
    assert_eq!(
        run(
            &cli.clone().command(
                "plain",
                Command::new().run(|_: Context| Err::<Value, _>(Error::new("X", "x")))
            ),
            &["plain"]
        )
        .exit,
        1
    );
    // The output itself does not change.
    assert_eq!(
        run(&cli, &["greet"]).stdout,
        run(&base(), &["greet"]).stdout
    );
}

#[test]
fn usage_exit_code_applies_to_environment_validation() {
    let cli = Cli::new("tool")
        .update(false)
        .sync(false)
        .env::<Token>()
        .usage_exit_code(2)
        .command("whoami", Command::new().run(|_: Context| "me"))
        .command(
            "needs",
            Command::new().run(|c: Context<(), (), Token>| c.env.token),
        )
        .fetch_command(
            "api",
            FetchCommand::new(Fetch::new(|_: http::Request<incur::Body>| async {
                Ok(http::Response::new(incur::Body::from("{}")))
            })),
        );
    assert_eq!(run(&cli, &["whoami"]).exit, 2);
    assert_eq!(run(&cli, &["api"]).exit, 2);
    assert_eq!(
        run_with(&cli, &["needs"], false, &[("TOOL_TOKEN", "t")], &[]).to_string(),
        "exit 0\n--- stdout\nt\n--- stderr\n"
    );
}

#[test]
fn usage_exit_code_skips_config_file_errors() {
    let cli = Cli::new("tool")
        .update(false)
        .sync(false)
        .usage_exit_code(2)
        .config(incur::Config {
            flag: Some("config".into()),
            files: Vec::new(),
            loader: None,
        })
        .command(
            "greet",
            Command::new().run(|c: Context<Args, Options>| c.args.name),
        );
    assert_eq!(
        run(
            &cli,
            &["greet", "bob", "--config", "/nonexistent/tool.json"]
        )
        .exit,
        1
    );
    let loader = Cli::new("tool")
        .update(false)
        .sync(false)
        .usage_exit_code(2)
        .config(incur::Config {
            flag: None,
            files: Vec::new(),
            loader: Some(std::sync::Arc::new(|_| {
                Ok(Some(
                    json!({ "commands": { "greet": { "options": { "bogus": 1 } } } }),
                ))
            })),
        })
        .command(
            "greet",
            Command::new().run(|c: Context<Args, Options>| c.args.name),
        );
    // An unknown config option is a usage error: the config names an option the command lacks.
    assert_eq!(
        run(&loader, &["greet", "bob"]).to_string(),
        "exit 2\n--- stdout\ncode: UNKNOWN\nmessage: \"Unknown config option: bogus\"\n--- stderr\n"
    );
}

#[test]
fn piped_format_sets_the_default_off_a_terminal() {
    let cli = base().piped_format(Format::Json);
    assert_eq!(
        run(&cli, &["greet", "bob"]).to_string(),
        "exit 0\n--- stdout\n{\n  \"hello\": \"bob\",\n  \"times\": null\n}\n--- stderr\n"
    );
    // A terminal keeps the human format.
    assert_eq!(
        tty(&cli, &["greet", "bob"]).to_string(),
        "exit 0\n--- stdout\nhello: bob\ntimes: null\n--- stderr\n"
    );
    // An explicit format and a command's own format win; the CLI default loses.
    assert_eq!(
        run(&cli, &["greet", "bob", "--format", "yaml"]).stdout,
        "hello: bob\ntimes: null\n"
    );
    assert_eq!(run(&cli, &["yaml"]).stdout, "a: 1\n");
    assert_eq!(
        run(&cli.clone().format(Format::Yaml), &["greet", "bob"]).stdout,
        "{\n  \"hello\": \"bob\",\n  \"times\": null\n}\n"
    );
    // It is not an explicit format.
    assert_eq!(
        run(&cli, &["explicit"]).stdout,
        "{\n  \"format\": \"Json\",\n  \"explicit\": false\n}\n"
    );
    // Errors, built-in flag errors, and schemas use it too.
    assert_eq!(
        run(&cli, &["fail"]).stdout,
        "{\n  \"code\": \"BOOM\",\n  \"message\": \"It broke\"\n}\n"
    );
    assert_eq!(
        run(&cli, &["--format", "bogus"]).stdout,
        "{\n  \"code\": \"UNKNOWN\",\n  \"message\": \"Invalid format: \\\"bogus\\\". Expected one of: toon, json, yaml, md, jsonl\"\n}\n"
    );
    assert_eq!(
        tty(&cli, &["--format", "bogus"]).stdout,
        "Error: Invalid format: \"bogus\". Expected one of: toon, json, yaml, md, jsonl\n"
    );
    assert!(
        run(&cli, &["greet", "--schema"])
            .stdout
            .starts_with("{\n  \"args\"")
    );
    assert!(
        run(&cli, &["mcp", "ad"])
            .stdout
            .starts_with("{\n  \"code\": \"COMMAND_NOT_FOUND\"")
    );
    // Streams buffer into one JSON array.
    assert_eq!(run(&cli, &["ticks"]).stdout, "[\n  1,\n  2\n]\n");
    // Manifests use it too, and stay Markdown on a terminal or with `--format md`.
    for argv in [&["--llms"][..], &["--llms-full"]] {
        let manifest = run(&cli, argv).stdout;
        assert!(
            manifest.starts_with("{\n  \"version\": \"incur.v1\""),
            "{manifest}"
        );
        assert!(tty(&cli, argv).stdout.starts_with("# tool"));
        assert!(run(&base(), argv).stdout.starts_with("# tool"));
    }
    assert!(
        run(&cli, &["--llms", "--format", "md"])
            .stdout
            .starts_with("# tool")
    );
}

/// Parses JSON output.
fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|error| panic!("{error}: {text}"))
}

#[test]
fn error_envelope_wraps_machine_errors() {
    let cli = base()
        .piped_format(Format::Json)
        .error_envelope("error")
        .command(
            "pending",
            Command::new().run(|_: Context| {
                Err::<Value, _>(
                    Error::new("TX_PENDING", "Still pending")
                        .details(json!({ "hash": "8xK2" }))
                        .cta(incur::CtaBlock::new(["status 8xK2"])),
                )
            }),
        );
    let fail = parsed(&run(&cli, &["fail"]).stdout);
    assert_eq!(
        fail,
        json!({ "error": { "code": "BOOM", "message": "It broke" } })
    );
    // Suggested commands and details sit inside the wrapped object.
    let pending = parsed(&run(&cli, &["pending"]).stdout);
    assert_eq!(pending["error"]["details"], json!({ "hash": "8xK2" }));
    assert_eq!(
        pending["error"]["cta"]["commands"][0]["command"],
        "tool status 8xK2"
    );
    // Usage errors: validation, a bad flag, an unknown command, and an unknown built-in.
    let invalid = parsed(&run(&cli, &["greet"]).stdout);
    assert_eq!(invalid["error"]["code"], "VALIDATION_ERROR");
    assert!(invalid["error"]["fieldErrors"].is_array());
    let flag = parsed(&run(&cli, &["--format", "bogus"]).stdout);
    assert_eq!(flag["error"]["code"], "UNKNOWN");
    let unknown = parsed(&run(&cli, &["nope"]).stdout);
    assert_eq!(unknown["error"]["code"], "COMMAND_NOT_FOUND");
    let builtin = parsed(&run(&cli, &["mcp", "ad"]).stdout);
    assert_eq!(builtin["error"]["code"], "COMMAND_NOT_FOUND");
    assert!(builtin["error"]["cta"].is_object());
    // `--full-output` already has an `error` key, and stream records and terminal errors keep
    // their shape.
    let full = parsed(&run(&cli, &["fail", "--full-output"]).stdout);
    assert_eq!(full["ok"], false);
    assert_eq!(full["error"]["code"], "BOOM");
    let plain = base().piped_format(Format::Json);
    for (argv, on_tty) in [
        (&["broken", "--format", "jsonl"][..], false),
        (&["fail"], true),
        (&["nope"], true),
    ] {
        let wrapped = run_with(&cli, argv, on_tty, &[], &[]);
        let unwrapped = run_with(&plain, argv, on_tty, &[], &[]);
        assert_eq!(wrapped.to_string(), unwrapped.to_string());
    }
    // MCP tool errors carry details in `_meta.error`, and HTTP errors in the error object.
    let lines = session("pending");
    let lines = lines.iter().map(String::as_str).collect::<Vec<_>>();
    let direct = cli
        .clone()
        .mcp(Mcp::new().discovery(incur::mcp::Discovery::Direct));
    let mcp = run_with(&direct, &["--mcp"], false, &[], &lines);
    assert!(
        mcp.stdout
            .contains(r#""error":{"code":"TX_PENDING","details":{"hash":"8xK2"}}"#),
        "{mcp}"
    );
    assert!(http(&cli, "/pending").contains(r#""details":{"hash":"8xK2"}"#));
    // Without the setting, details are a field of the error.
    let bare = base().command(
        "pending",
        Command::new().run(|_: Context| {
            Err::<Value, _>(Error::new("TX_PENDING", "Still pending").details(json!(1)))
        }),
    );
    assert_eq!(
        run(&bare, &["pending", "--json"]).stdout,
        "{\n  \"code\": \"TX_PENDING\",\n  \"message\": \"Still pending\",\n  \"details\": 1\n}\n"
    );
}

#[test]
fn outcomes_write_output_and_set_the_exit_code() {
    let cli = base();
    assert_eq!(
        run(&cli, &["landed"]).to_string(),
        "exit 4\n--- stdout\nstatus: failed\n--- stderr\n"
    );
    assert_eq!(
        tty(&cli, &["landed"]).to_string(),
        "exit 4\n--- stdout\nstatus: failed\n--- stderr\n"
    );
    // The data is data, not an error, so it stays on stdout.
    assert_eq!(
        run(&machine(), &["landed"]).to_string(),
        "exit 4\n--- stdout\n{\n  \"status\": \"failed\"\n}\n--- stderr\n"
    );
    assert_eq!(
        run(&cli, &["ticks"]).to_string(),
        "exit 5\n--- stdout\n1\n2\n--- stderr\n"
    );
    assert_eq!(run(&cli, &["ticks", "--format", "jsonl"]).exit, 5);
    // A stream that fails exits with the error's code instead.
    assert_eq!(run(&cli, &["broken"]).exit, 1);
    // On an error, it sets the error's exit code.
    let error = base().command(
        "denied",
        Command::new().run(|_: Context| Outcome::from(Error::new("NO", "Denied")).exit_code(6)),
    );
    assert_eq!(run(&error, &["denied"]).exit, 6);
}

use incur::Outcome;

/// The JSON-RPC lines that open an MCP session and call `name`.
fn session(name: &str) -> [String; 3] {
    [
        r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#.to_owned(),
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#.to_owned(),
        format!(r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{{"name":"{name}","arguments":{{}}}}}}"#),
    ]
}

#[test]
fn exit_codes_and_settings_leave_mcp_and_http_unchanged() {
    let direct = |cli: Cli| cli.mcp(Mcp::new().discovery(incur::mcp::Discovery::Direct));
    for name in ["landed", "ticks", "fail"] {
        let lines = session(name);
        let lines = lines.iter().map(String::as_str).collect::<Vec<_>>();
        let plain = run_with(&direct(base()), &["--mcp"], false, &[], &lines);
        let configured = run_with(
            &direct(machine().error_envelope("error")),
            &["--mcp"],
            false,
            &[],
            &lines,
        );
        assert_eq!(plain.exit, 0);
        assert_eq!(plain.to_string(), configured.to_string());
    }
    let landed = run_with(
        &direct(base()),
        &["--mcp"],
        false,
        &[],
        &session("landed").each_ref().map(String::as_str),
    );
    assert!(landed.stdout.contains(r#"{"result":{"content":[{"type":"text","text":"{\"status\":\"failed\"}"}]},"jsonrpc":"2.0","id":1}"#), "{landed}");

    for path in ["/landed", "/fail", "/greet"] {
        let plain = http(&base(), path);
        assert_eq!(plain, http(&machine().error_envelope("error"), path));
    }
    assert_eq!(
        http(&base(), "/landed"),
        "200 {\"ok\":true,\"data\":{\"status\":\"failed\"},\"meta\":{\"command\":\"landed\",\"duration\":\"<n>\"}}"
    );
}

/// Sends `GET path` to a CLI's HTTP handler and returns the status and body.
fn http(cli: &Cli, path: &str) -> String {
    let request = http::Request::builder()
        .uri(format!("http://localhost{path}"))
        .body(incur::Body::empty())
        .unwrap();
    let response = futures::executor::block_on(cli.fetch(request));
    let status = response.status().as_u16();
    let mut body = futures::executor::block_on(response.into_body().text());
    if let Some(start) = body.find(r#""duration":""#).map(|index| index + 12) {
        let end = start + body[start..].find('"').unwrap();
        body.replace_range(start..end, "<n>");
    }
    format!("{status} {body}")
}

#[test]
fn bare_mcp_serves_stdio_when_enabled() {
    let lines = session("landed");
    let lines = lines.iter().map(String::as_str).collect::<Vec<_>>();
    let direct = Mcp::new().discovery(incur::mcp::Discovery::Direct);
    let serving = base().mcp(direct.clone().serve_bare(true));
    let flag = run_with(&serving, &["--mcp"], false, &[], &lines);
    assert!(flag.stdout.contains(r#""id":1"#), "{flag}");
    assert_eq!(
        run_with(&serving, &["mcp"], false, &[], &lines).to_string(),
        flag.to_string()
    );
    // The CLI name may come first, and globals still apply.
    assert_eq!(
        run_with(&serving, &["tool", "mcp"], false, &[], &lines).to_string(),
        flag.to_string()
    );
    assert_eq!(
        run_with(&serving, &["mcp", "--network", "x"], false, &[], &lines).to_string(),
        flag.to_string()
    );

    // Off by default: a bare `mcp` prints the built-in's help.
    let help = run(&base().mcp(direct.clone()), &["mcp"]);
    assert_eq!(
        help.to_string(),
        "exit 0\n--- stdout\ntool mcp — Register as MCP server\n\nUsage: tool mcp <command>\n\nCommands:\n  add     Register as MCP server\n  doctor  Validate MCP server startup and tool listing\n\nGlobal Options:\n  --filter-output <keys>              Filter output by key paths (e.g. foo,bar.baz,a[0,3])\n  --format <toon|json|yaml|md|jsonl>  Output format\n  --full-output                       Show full output envelope\n  --help                              Show help\n  --json                              Shorthand for --format json\n  --llms, --llms-full                 Print LLM-readable manifest\n  --schema                            Show JSON Schema for command\n  --token-count                       Print token count of output (instead of output)\n  --token-limit <n>                   Limit output to n tokens\n  --token-offset <n>                  Skip first n tokens of output\n--- stderr\n"
    );
    // `mcp --help` and the subcommands are unchanged.
    assert_eq!(
        run(&serving, &["mcp", "--help"]).to_string(),
        help.to_string()
    );
    assert_eq!(
        run(&serving, &["mcp", "add", "--help"]).to_string(),
        run(&base(), &["mcp", "add", "--help"]).to_string()
    );
    assert_eq!(
        run(&serving, &["mcp", "doctor"]).to_string(),
        run(&base().mcp(direct), &["mcp", "doctor"]).to_string()
    );
}

#[test]
fn bare_mcp_leaves_a_registered_mcp_command_alone() {
    let cli = base()
        .mcp(Mcp::new().serve_bare(true))
        .command("mcp", Command::new().run(|_: Context| "mine"));
    assert_eq!(
        run(&cli, &["mcp"]).to_string(),
        "exit 0\n--- stdout\nmine\n--- stderr\n"
    );
}

/// A derived CLI for `parse_with`.
#[derive(Parser)]
#[incur(name = "tool")]
enum Derived {
    /// Show status
    Status,
}

#[test]
fn bare_mcp_stays_hidden_when_parsing() {
    let env = |_: &str| None;
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let parsed = Derived::cli()
        .update(false)
        .sync(false)
        .mcp(Mcp::new().serve_bare(true))
        .parse_with::<Derived>(
            &["mcp".to_owned()],
            &mut Io {
                env: &env,
                stderr: &mut stderr,
                stdin: &mut stream::empty(),
                stdout: &mut stdout,
                tty: false,
            },
        );
    assert_eq!(parsed.err(), Some(1));
    assert!(
        String::from_utf8(stdout)
            .unwrap()
            .starts_with("code: COMMAND_NOT_FOUND")
    );
    let status = Derived::cli()
        .update(false)
        .sync(false)
        .mcp(Mcp::new().serve_bare(true))
        .parse_with::<Derived>(
            &["status".to_owned()],
            &mut Io {
                env: &env,
                stderr: &mut Vec::new(),
                stdin: &mut stream::empty(),
                stdout: &mut Vec::new(),
                tty: false,
            },
        );
    assert!(matches!(status, Ok(Derived::Status)));
}

#[derive(Parser)]
#[incur(name = "wallet")]
enum Wallet {
    /// Show the balance
    #[incur(read_only, idempotent, open_world)]
    Balance,
    /// Delete the wallet
    #[incur(destructive)]
    Wipe,
}

/// Lists the tools of a CLI over MCP, or calls one with `call`.
fn mcp_session(cli: &Cli, call: Option<&str>) -> String {
    let request = call.map_or_else(
        || r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#.to_owned(),
        |params| format!(r#"{{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{params}}}"#),
    );
    let lines = session("x");
    let lines = [lines[0].as_str(), lines[1].as_str(), request.as_str()];
    run_with(cli, &["--mcp"], false, &[], &lines).stdout
}

/// The annotations of each tool in a `tools/list` response, by name.
fn annotations(stdout: &str) -> Value {
    let line = stdout
        .lines()
        .find(|line| line.contains(r#""id":1"#))
        .unwrap();
    let response: Value = serde_json::from_str(line).unwrap();
    response["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| {
            (
                tool["name"].as_str().unwrap().to_owned(),
                tool["annotations"].clone(),
            )
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

#[test]
fn command_hints_annotate_mcp_tools() {
    let tools = |hints: bool| {
        base()
            .command(
                "balance",
                Command::new().read_only().run(|_: Context| json!(1)),
            )
            .command(
                "wipe",
                Command::new()
                    .destructive()
                    .read_only()
                    .run(|_: Context| json!(1)),
            )
            .command(
                "burn",
                Command::new()
                    .destructive()
                    .mcp(
                        incur::mcp::Tool::new().annotations(incur::mcp::Annotations {
                            destructive_hint: Some(false),
                            ..incur::mcp::Annotations::default()
                        }),
                    )
                    .run(|_: Context| json!(1)),
            )
            .mcp(Mcp::new().command_hints(hints))
    };
    let direct = |cli: Cli| {
        cli.mcp(
            Mcp::new()
                .command_hints(true)
                .discovery(incur::mcp::Discovery::Direct),
        )
    };
    let hinted = annotations(&mcp_session(&direct(tools(true)), None));
    assert_eq!(hinted["balance"], json!({ "readOnlyHint": true }));
    // Destructive wins over read-only.
    assert_eq!(
        hinted["wipe"],
        json!({ "readOnlyHint": false, "destructiveHint": true })
    );
    // Annotations set on the tool win; the rest are added.
    assert_eq!(
        hinted["burn"],
        json!({ "destructiveHint": false, "readOnlyHint": false })
    );
    assert_eq!(hinted["greet"], Value::Null);
    // Off by default.
    let plain = annotations(&mcp_session(
        &tools(false).mcp(Mcp::new().discovery(incur::mcp::Discovery::Direct)),
        None,
    ));
    assert_eq!(plain["balance"], Value::Null);
    assert_eq!(plain["wipe"], Value::Null);
    assert_eq!(plain["burn"], json!({ "destructiveHint": false }));

    // Progressive discovery runs read-only commands through `call_read_tool`.
    let read = |cli: &Cli, name: &str| {
        mcp_session(
            cli,
            Some(&format!(
                r#"{{"name":"call_read_tool","arguments":{{"name":"{name}"}}}}"#
            )),
        )
    };
    let progressive = tools(true);
    assert!(!read(&progressive, "balance").contains("isError"));
    assert!(read(&progressive, "wipe").contains("isError"));
    assert!(read(&tools(false), "balance").contains("isError"));

    // The derive takes `read_only` and `destructive`.
    let derived = annotations(&mcp_session(
        &Wallet::cli()
            .update(false)
            .sync(false)
            .handle(|_: Wallet, _| async { Ok::<_, Error>(json!(1)) })
            .mcp(
                Mcp::new()
                    .command_hints(true)
                    .discovery(incur::mcp::Discovery::Direct),
            ),
        None,
    ));
    assert_eq!(
        derived["balance"],
        json!({ "readOnlyHint": true, "idempotentHint": true, "openWorldHint": true })
    );
    assert_eq!(derived["wipe"]["destructiveHint"], true);

    // Idempotent and open-world commands, with no other hint.
    let cli = base()
        .command(
            "sync",
            Command::new().idempotent().run(|_: Context| json!(1)),
        )
        .command(
            "fetch",
            Command::new().open_world().run(|_: Context| json!(1)),
        );
    let hinted = annotations(&mcp_session(&direct(cli), None));
    assert_eq!(hinted["sync"], json!({ "idempotentHint": true }));
    assert_eq!(hinted["fetch"], json!({ "openWorldHint": true }));
}

#[test]
fn full_manifests_mark_how_commands_behave() {
    let cli = Wallet::cli()
        .update(false)
        .sync(false)
        .handle(|_: Wallet, _| async { Ok::<_, Error>(json!(1)) })
        .manifest_details(true);
    let manifest = parsed(&run(&cli, &["--llms-full", "--format", "json"]).stdout);
    let command = |name: &str| {
        manifest["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|command| command["name"] == name)
            .unwrap()
            .clone()
    };
    let balance = command("balance");
    assert_eq!(
        (
            &balance["readOnly"],
            &balance["idempotent"],
            &balance["openWorld"]
        ),
        (&json!(true), &json!(true), &json!(true))
    );
    assert_eq!(balance.get("destructive"), None);
    let wipe = command("wipe");
    assert_eq!(wipe["destructive"], true);
    assert_eq!(wipe.get("readOnly"), None);
    // A command marked destructive too is not read-only.
    let both = base().manifest_details(true).command(
        "burn",
        Command::new()
            .destructive()
            .read_only()
            .run(|_: Context| json!(1)),
    );
    let manifest = parsed(&run(&both, &["--llms-full", "--format", "json"]).stdout);
    let burn = manifest["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|command| command["name"] == "burn")
        .unwrap()
        .clone();
    assert_eq!(burn.get("readOnly"), None);
}

#[test]
fn compact_errors_and_inline_details() {
    let pending = || {
        Command::new().run(|_: Context| {
            Err::<Value, _>(
                Error::new("TX_PENDING", "Still pending")
                    .details(json!({ "txHash": "8xK2", "code": "ignored" }))
                    .cta(incur::CtaBlock::new(["status 8xK2"])),
            )
        })
    };
    let odd = || {
        Command::new()
            .run(|_: Context| Err::<Value, _>(Error::new("ODD", "Odd details").details(json!([1]))))
    };
    let cli = machine()
        .error_envelope("error")
        .compact_errors(true)
        .inline_error_details(true)
        .command("pending", pending())
        .command("odd", odd());
    let ran = run(&cli, &["pending"]);
    assert_eq!(
        ran.stderr,
        "{\"error\":{\"code\":\"TX_PENDING\",\"message\":\"Still pending\",\"cta\":{\"description\":\"Suggested command:\",\"commands\":[{\"command\":\"tool status 8xK2\"}]},\"txHash\":\"8xK2\"}}\n",
        "{ran}"
    );
    // Details that are not an object stay under `details`.
    assert_eq!(
        run(&cli, &["odd"]).stderr,
        "{\"error\":{\"code\":\"ODD\",\"message\":\"Odd details\",\"details\":[1]}}\n"
    );
    // Usage errors, unknown commands and built-ins, and errors before a command are one line.
    for argv in [
        &["greet"][..],
        &["nope"],
        &["mcp", "ad"],
        &["--format", "bogus"],
    ] {
        let ran = run(&cli, argv);
        assert_eq!(ran.stderr.lines().count(), 1, "{ran}");
        assert!(ran.stderr.starts_with("{\"error\":{\"code\":"), "{ran}");
    }
    // Data stays pretty-printed, and other formats keep their layout.
    assert!(run(&cli, &["greet", "x"]).stdout.contains("\n  \"hello\""));
    let yaml = run(&cli, &["fail", "--format", "yaml"]).stderr;
    assert!(yaml.starts_with("error:\n"), "{yaml}");
    // MCP keeps details under `_meta.error.details`.
    let lines = session("pending");
    let lines = lines.iter().map(String::as_str).collect::<Vec<_>>();
    let direct = cli.mcp(Mcp::new().discovery(incur::mcp::Discovery::Direct));
    let mcp = run_with(&direct, &["--mcp"], false, &[], &lines);
    assert!(
        mcp.stdout
            .contains(r#""details":{"txHash":"8xK2","code":"ignored"}"#),
        "{mcp}"
    );
    // Off by default.
    let plain = machine().command("pending", pending());
    let ran = run(&plain, &["pending"]);
    assert!(ran.stderr.contains("\n  \"details\": {"), "{ran}");
}

#[test]
fn context_names_the_transport() {
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = seen.clone();
    let cli = Cli::new("tool")
        .update(false)
        .sync(false)
        .middleware(move |c, next| {
            sink.lock().unwrap().push(c.transport);
            next.run(c)
        })
        .command(
            "where",
            Command::new().run(|c: Context| json!(format!("{:?}", c.transport))),
        )
        .mcp(Mcp::new().discovery(incur::mcp::Discovery::Direct));
    assert_eq!(run(&cli, &["where"]).stdout, "Cli\n");
    assert!(mcp_session(&cli, Some(r#"{"name":"where","arguments":{}}"#)).contains(r#"\"Mcp\""#));
    assert!(http(&cli, "/where").contains(r#""data":"Http""#));
    assert_eq!(
        *seen.lock().unwrap(),
        [
            incur::Transport::Cli,
            incur::Transport::Mcp,
            incur::Transport::Http
        ]
    );
}
