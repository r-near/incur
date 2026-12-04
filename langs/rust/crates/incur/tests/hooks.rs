//! Opt-in hooks: a renderer for terminal help, a prompt for missing input, and extra details in
//! the JSON manifest. Every hook is off by default, so these tests run each case with and
//! without it.

use std::sync::{Arc, Mutex};

use futures::stream;
use incur::help::{self, Help, Kind, Source, Token};
use incur::{Answer, Cli, Command, Context, Error, Io, Mcp, Missing, Schema};
use serde::Deserialize;
use serde_json::{Map, Value, json};

/// The exit code and both output streams of one invocation.
struct Ran {
    exit: i32,
    stdout: String,
    stderr: String,
}

/// Serves `argv` with the given terminal flag and standard input lines.
fn serve(cli: &Cli, argv: &[&str], tty: bool, stdin: &[&str]) -> Ran {
    let argv = argv.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    let lookup = |key: &str| (key == "DEPLOY_TOKEN").then(|| "secret-value".to_owned());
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
    Ran {
        exit,
        stdout: String::from_utf8(stdout).unwrap(),
        stderr: String::from_utf8(stderr).unwrap(),
    }
}

/// Serves `argv` without a terminal.
fn run(cli: &Cli, argv: &[&str]) -> Ran {
    serve(cli, argv, false, &[])
}

/// Serves `argv` on a terminal.
fn tty(cli: &Cli, argv: &[&str]) -> Ran {
    serve(cli, argv, true, &[])
}

#[derive(Deserialize, Schema)]
struct Args {
    /// Where to deploy
    target: String,
}

#[derive(Deserialize, Schema)]
struct Options {
    /// How many replicas
    replicas: f64,
    /// Region to deploy to
    region: Option<String>,
}

#[derive(Deserialize, Schema)]
struct Env {
    /// Deploy token
    #[serde(rename = "DEPLOY_TOKEN")]
    token: Option<String>,
}

/// A CLI with a command that takes required input and a described group.
fn base() -> Cli {
    let pr = Cli::new("pr").description("Pull requests").command(
        "merge",
        Command::new()
            .description("Merge a pull request")
            .aliases(["land"])
            .destructive()
            .hint("Check CI first.")
            .run(|_: Context| json!({ "merged": true })),
    );
    Cli::new("tool")
        .description("Ship things")
        .version("1.2.3")
        .update(false)
        .sync(false)
        .command(
            "deploy",
            Command::new()
                .description("Deploy a build")
                .example("prod --replicas 2", Some("Deploy to production"))
                .run(|c: Context<Args, Options, Env>| {
                    json!({
                        "target": c.args.target,
                        "replicas": c.options.replicas,
                        "region": c.options.region,
                        "token": c.env.token.is_some(),
                    })
                }),
        )
        .group(pr)
}

/// Captures every help a renderer receives.
fn captured(cli: Cli) -> (Cli, Arc<Mutex<Vec<Help>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let cli = cli.help_renderer(move |help| {
        sink.lock().unwrap().push(help.clone());
        format!("styled {}\n", help.name)
    });
    (cli, seen)
}

#[test]
fn help_renderer_replaces_terminal_help() {
    let plain = base();
    let (styled, seen) = captured(base());
    for argv in [&[][..], &["--help"], &["pr"], &["deploy", "--help"]] {
        let default = tty(&plain, argv);
        let rendered = tty(&styled, argv);
        assert_eq!(rendered.exit, default.exit);
        assert!(default.stdout.contains("Usage: "), "{}", default.stdout);
        assert!(
            rendered.stdout.starts_with("styled tool"),
            "{}",
            rendered.stdout
        );
    }
    let seen = seen.lock().unwrap();
    let kinds = seen
        .iter()
        .map(|help| (help.kind, help.name.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        kinds,
        [
            (Kind::Group, "tool"),
            (Kind::Group, "tool"),
            (Kind::Group, "tool pr"),
            (Kind::Command, "tool deploy"),
        ]
    );

    let root = &seen[0];
    assert_eq!(root.title(), "tool@1.2.3 \u{2014} Ship things");
    assert_eq!(
        root.usage,
        [vec![Token::Program("tool".into()), Token::Commands]]
    );
    let names = root
        .commands
        .iter()
        .map(|c| c.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, ["deploy", "pr"]);
    let integrations = root
        .integrations
        .iter()
        .map(|c| c.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(integrations, ["completions", "mcp"]);
    assert!(root.global_flags.iter().any(|f| f.text() == "--version"));

    let group = &seen[2];
    assert_eq!(group.description.as_deref(), Some("Pull requests"));
    assert!(group.integrations.is_empty());
    assert!(!group.global_flags.iter().any(|f| f.text() == "--version"));

    let deploy = &seen[3];
    let usage = deploy.usage[0].iter().map(Token::text).collect::<Vec<_>>();
    assert_eq!(usage, ["tool deploy", "<target>", "[options]"]);
    assert_eq!(deploy.args[0].name, "target");
    assert!(deploy.args[0].required);
    assert_eq!(deploy.args[0].value, "string");
    assert_eq!(
        deploy.args[0].description.as_deref(),
        Some("Where to deploy")
    );
    let options = deploy
        .options
        .iter()
        .map(help::Flag::text)
        .collect::<Vec<_>>();
    assert_eq!(options, ["--replicas <number>", "--region <string>"]);
    assert_eq!(deploy.options[0].details(), "How many replicas");
    assert_eq!(deploy.examples[0].command, "tool deploy prod --replicas 2");
    assert_eq!(
        deploy.examples[0].description.as_deref(),
        Some("Deploy to production")
    );
    assert_eq!(deploy.env[0].name, "DEPLOY_TOKEN");
    assert_eq!(deploy.env[0].set.as_deref(), Some("****alue"));
    assert_eq!(deploy.env[0].details(), "Deploy token (set: ****alue)");
    assert!(deploy.problems.is_none());
}

#[test]
fn help_renderer_leaves_agent_help_alone() {
    let plain = base();
    let (styled, seen) = captured(base());
    for argv in [&["--help"][..], &["deploy", "--help"], &["pr"]] {
        assert_eq!(run(&styled, argv).stdout, run(&plain, argv).stdout);
        let mut json = argv.to_vec();
        json.push("--json");
        assert_eq!(tty(&styled, &json).stdout, tty(&plain, &json).stdout);
    }
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn help_renderer_receives_validation_problems() {
    let plain = tty(&base(), &["deploy"]);
    assert_eq!(plain.exit, 1);
    assert!(
        plain.stdout.starts_with(
            "Error: missing required argument <target>\nSee below for usage.\n\ntool deploy \u{2014} Deploy a build\n"
        ),
        "{}",
        plain.stdout
    );

    let (styled, seen) = captured(base());
    let rendered = tty(&styled, &["deploy", "prod", "--replicas", "many"]);
    assert_eq!(rendered.exit, 1);
    assert_eq!(rendered.stdout, "styled tool deploy\n");
    let seen = seen.lock().unwrap();
    let problem = &seen[0].problems.as_ref().unwrap()[0];
    assert_eq!(problem.label, "--replicas");
    assert_eq!(problem.path, "replicas");
    assert_eq!(problem.source, Source::Flag);
    assert!(!problem.missing);
    assert_eq!(
        problem.text(),
        format!("Error: invalid value for --replicas: {}", problem.message)
    );
    assert!(seen[0].render().starts_with(&problem.text()));
}

#[test]
fn help_data_renders_the_plain_text() {
    let options = Options::schema();
    let usage = [help::Usage {
        args: vec!["file".into()],
        options: vec!["out".into()],
        prefix: Some("cat x |".into()),
        suffix: Some("| head".into()),
    }];
    let entries = [help::Entry::new("sub", None)];
    let opts = help::Options {
        commands: Some(&entries),
        options: Some(&options),
        usage: &usage,
        ..help::Options::default()
    };
    let help = Help::command("tool run", &opts);
    assert_eq!(help.render(), help::format_command("tool run", &opts));
    let group = Help::group("tool", &opts);
    assert_eq!(group.render(), help::format_root("tool", &opts));
    assert_eq!(group.kind, Kind::Group);
    assert_eq!(
        help.usage[0],
        [
            Token::Text("cat x |".into()),
            Token::Program("tool run".into()),
            Token::Arg {
                name: "file".into(),
                required: true,
            },
            Token::Flag("out".into()),
            Token::Text("| head".into()),
        ]
    );
    let text = help.usage[0].iter().map(Token::text).collect::<Vec<_>>();
    assert_eq!(text.join(" "), "cat x | tool run <file> --out <out> | head");
    assert_eq!(
        Token::Arg {
            name: "a".into(),
            required: false
        }
        .text(),
        "[a]"
    );
    assert_eq!(Token::Or.text(), "|");
    assert_eq!(Token::Options.text(), "[options]");
}

/// Records every prompt and answers it with `answer`.
fn prompted(
    answer: impl Fn(&Missing) -> Option<Map<String, Value>> + Send + Sync + 'static,
) -> (Cli, Arc<Mutex<Vec<Missing>>>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let cli = base().prompt_missing(move |missing| {
        sink.lock().unwrap().push(missing.clone());
        answer(missing)
    });
    (cli, seen)
}

#[test]
fn prompt_missing_fills_arguments_and_options() {
    let (cli, seen) = prompted(|_| {
        let mut values = Map::new();
        values.insert("target".into(), "staging".into());
        values.insert("replicas".into(), "3".into());
        Some(values)
    });
    let ran = run(&cli, &["deploy", "--json"]);
    assert_eq!(ran.exit, 0, "{}", ran.stdout);
    assert_eq!(
        ran.stdout,
        "{\n  \"target\": \"staging\",\n  \"replicas\": 3,\n  \"region\": null,\n  \"token\": true\n}\n"
    );
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0].command, "deploy");
    assert!(!seen[0].tty);
    let fields = seen[0]
        .fields
        .iter()
        .map(|f| {
            (
                f.name.as_str(),
                f.label.as_str(),
                f.source,
                f.value.as_str(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        fields,
        [
            ("target", "<target>", Source::Argument, "string"),
            ("replicas", "--replicas", Source::Flag, "number"),
        ]
    );
    assert_eq!(
        seen[0].fields[1].ty.description.as_deref(),
        Some("How many replicas")
    );
}

#[test]
fn prompt_missing_asks_only_for_what_is_missing() {
    let (cli, seen) = prompted(|_| None);
    let ran = run(&cli, &["deploy", "prod", "--replicas", "2", "--json"]);
    assert_eq!(ran.exit, 0);
    assert!(seen.lock().unwrap().is_empty());

    let ran = tty(&cli, &["deploy", "prod"]);
    assert_eq!(ran.exit, 1);
    let seen = seen.lock().unwrap();
    assert!(seen[0].tty);
    let names = seen[0]
        .fields
        .iter()
        .map(|f| f.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(names, ["replicas"]);
}

#[test]
fn prompt_missing_can_decline() {
    let (cli, seen) = prompted(|_| None);
    let declined = run(&cli, &["deploy"]);
    let plain = run(&base(), &["deploy"]);
    assert_eq!(declined.exit, 1);
    assert_eq!(declined.stdout, plain.stdout);
    assert_eq!(declined.stderr, plain.stderr);
    assert_eq!(seen.lock().unwrap().len(), 1);
}

#[test]
fn prompt_missing_values_are_validated() {
    let (cli, _) = prompted(|_| {
        let mut values = Map::new();
        values.insert("replicas".into(), "lots".into());
        values.insert("ignored".into(), "x".into());
        Some(values)
    });
    let filled = run(&cli, &["deploy", "--json"]);
    assert_eq!(filled.exit, 1);
    assert!(
        filled.stdout.contains("\"code\": \"VALIDATION_ERROR\""),
        "{}",
        filled.stdout
    );
    assert!(filled.stdout.contains("target"), "{}", filled.stdout);

    let filled = run(&cli, &["deploy", "prod", "--json"]);
    assert_eq!(filled.exit, 1);
    assert!(filled.stdout.contains("replicas"), "{}", filled.stdout);
}

#[test]
fn prompt_missing_skips_mcp() {
    let (cli, seen) = prompted(|_| None);
    let cli = cli.mcp(Mcp::new().discovery(incur::mcp::Discovery::Direct));
    let lines = [
        r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"1"}}}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"deploy","arguments":{}}}"#,
    ];
    let ran = serve(&cli, &["--mcp"], false, &lines);
    assert_eq!(ran.exit, 0);
    assert!(ran.stdout.contains("\"isError\":true"), "{}", ran.stdout);
    assert!(seen.lock().unwrap().is_empty());
}

/// Parses a JSON manifest.
fn manifest(cli: &Cli, argv: &[&str]) -> Value {
    let ran = run(cli, argv);
    assert_eq!(ran.exit, 0, "{}", ran.stdout);
    serde_json::from_str(&ran.stdout).unwrap()
}

#[test]
fn manifest_details_are_off_by_default() {
    let index = manifest(&base(), &["--llms", "--format", "json"]);
    assert_eq!(
        index,
        json!({
            "version": "incur.v1",
            "commands": [
                { "name": "deploy", "description": "Deploy a build" },
                { "name": "pr merge", "description": "Merge a pull request" },
            ],
        })
    );
    let full = manifest(&base(), &["--llms-full", "--format", "json"]);
    let merge = &full["commands"][1];
    assert_eq!(merge["name"], "pr merge");
    assert!(merge.get("aliases").is_none());
    assert!(merge.get("destructive").is_none());
    assert!(merge.get("hint").is_none());
}

#[test]
fn manifest_details_add_identity_groups_and_command_details() {
    let cli = base().manifest_details(true);
    let index = manifest(&cli, &["--llms", "--format", "json"]);
    assert_eq!(
        index,
        json!({
            "version": "incur.v1",
            "cli": { "name": "tool", "description": "Ship things", "version": "1.2.3" },
            "commands": [
                {
                    "name": "deploy",
                    "description": "Deploy a build",
                    "schema": {
                        "args": {
                            "type": "object",
                            "properties": {
                                "target": { "type": "string", "description": "Where to deploy" },
                            },
                            "required": ["target"],
                            "additionalProperties": false,
                        },
                        "options": {
                            "type": "object",
                            "properties": {
                                "replicas": { "type": "number", "description": "How many replicas" },
                                "region": { "description": "Region to deploy to", "type": "string" },
                            },
                            "required": ["replicas"],
                            "additionalProperties": false,
                        },
                    },
                },
                { "name": "pr merge", "description": "Merge a pull request" },
            ],
            "groups": { "pr": "Pull requests" },
        })
    );
    // The index has argument and option schemas only, without examples or details.
    let deploy = &index["commands"][0];
    assert!(deploy["schema"].get("env").is_none());

    let full = manifest(&cli, &["--llms-full", "--format", "json"]);
    let merge = &full["commands"][1];
    assert_eq!(merge["aliases"], json!(["land"]));
    assert_eq!(merge["destructive"], true);
    assert_eq!(merge["hint"], "Check CI first.");
    let deploy = &full["commands"][0];
    assert!(deploy.get("aliases").is_none());
    assert!(deploy.get("destructive").is_none());
    assert!(deploy.get("hint").is_none());

    let scoped = manifest(&cli, &["pr", "--llms", "--format", "json"]);
    assert_eq!(scoped["groups"], json!({ "pr": "Pull requests" }));
    assert_eq!(scoped["cli"]["name"], "tool");

    let bare = Cli::new("bare")
        .update(false)
        .sync(false)
        .manifest_details(true);
    let bare = manifest(&bare, &["--llms", "--format", "json"]);
    assert_eq!(
        bare,
        json!({ "version": "incur.v1", "cli": { "name": "bare" }, "commands": [] })
    );
}

#[test]
fn manifest_details_leave_markdown_alone() {
    for argv in [&["--llms"][..], &["--llms-full"]] {
        let plain = run(&base(), argv).stdout;
        assert_eq!(run(&base().manifest_details(true), argv).stdout, plain);
    }
}

#[test]
fn prompt_missing_skips_http() {
    let (cli, seen) = prompted(|_| None);
    let request = http::Request::builder()
        .uri("http://localhost/deploy")
        .body(incur::Body::empty())
        .unwrap();
    let response = futures::executor::block_on(cli.fetch(request));
    assert_eq!(response.status().as_u16(), 400);
    assert!(seen.lock().unwrap().is_empty());
}

#[test]
fn validation_usage_without_field_errors_keeps_its_preamble() {
    let cli = Cli::new("tool").update(false).sync(false).command(
        "check",
        Command::new().run(|_: Context| -> Result<Value, Error> {
            let mut error = Error::new("VALIDATION_ERROR", "Bad input");
            error.field_errors = Some(Box::new([]));
            Err(error)
        }),
    );
    let (styled, seen) = captured(cli.clone());
    let plain = tty(&cli, &["check"]);
    assert_eq!(plain.exit, 1);
    assert!(
        plain
            .stdout
            .starts_with("See below for usage.\n\ntool check\n"),
        "{}",
        plain.stdout
    );
    tty(&styled, &["check"]);
    assert_eq!(seen.lock().unwrap()[0].problems, Some(Vec::new()));
}

#[test]
fn prompt_missing_can_cancel() {
    let ran = Arc::new(Mutex::new(false));
    let flag = ran.clone();
    let cli = base()
        .middleware(move |c, next| {
            *flag.lock().unwrap() = true;
            next.run(c)
        })
        .prompt_missing(|_| Answer::Cancel);
    let canceled = run(&cli, &["deploy", "--json"]);
    assert_eq!(canceled.exit, 130);
    assert_eq!(
        canceled.stdout,
        "{\n  \"code\": \"CANCELED\",\n  \"message\": \"Canceled.\"\n}\n"
    );
    // Middleware and the handler do not run.
    assert!(!*ran.lock().unwrap());
    // The exit code is configurable and wins over the usage exit code, and the error renderer
    // gets the cancel.
    let cli = base()
        .usage_exit_code(2)
        .prompt_missing(|_| Answer::Cancel)
        .cancel_exit_code(1)
        .error_renderer(|failure| {
            format!(
                "{} in {:?}, canceled: {}",
                failure.error.code, failure.command, failure.canceled
            )
        });
    let canceled = tty(&cli, &["deploy"]);
    assert_eq!(canceled.exit, 1);
    assert_eq!(
        canceled.stdout,
        "CANCELED in Some(\"deploy\"), canceled: true\n"
    );
    // A handler's own `CANCELED` error is not a canceled prompt.
    let declined = cli.command(
        "confirm",
        Command::new().run(|_: Context| Err::<Value, _>(Error::new("CANCELED", "canceled"))),
    );
    assert_eq!(
        tty(&declined, &["confirm"]).stdout,
        "CANCELED in Some(\"confirm\"), canceled: false\n"
    );
    // Skipping leaves the fields missing, as `None` does.
    let skipped = run(
        &base().prompt_missing(|_| Answer::Skip),
        &["deploy", "--json"],
    );
    let plain = run(&base(), &["deploy", "--json"]);
    assert_eq!((skipped.exit, skipped.stdout), (plain.exit, plain.stdout));
    let mut values = Map::new();
    values.insert("target".into(), "prod".into());
    values.insert("replicas".into(), 2.into());
    let answered = run(
        &base().prompt_missing(move |_| values.clone()),
        &["deploy", "--json"],
    );
    assert_eq!(answered.exit, 0, "{}", answered.stdout);
}

#[test]
fn missing_fields_check_answers() {
    let (cli, seen) = prompted(|_| None);
    run(&cli, &["deploy"]);
    tty(&cli, &["deploy"]);
    tty(&cli, &["deploy", "--json"]);
    let seen = seen.lock().unwrap();
    assert_eq!(
        seen[0].stdin_tty,
        std::io::IsTerminal::is_terminal(&std::io::stdin())
    );
    // Output is for a person only on a terminal without a format.
    let people = seen.iter().map(|m| (m.tty, m.human)).collect::<Vec<_>>();
    assert_eq!(people, [(false, false), (true, true), (true, false)]);
    let [target, replicas] = &seen[0].fields[..] else {
        panic!("{:?}", seen[0].fields)
    };
    // Options are coerced as argv is.
    assert_eq!(replicas.check(&json!("3")), Ok(json!(3)));
    assert_eq!(replicas.check(&json!(4)), Ok(json!(4)));
    assert_eq!(
        replicas.check(&json!("abc")),
        Err("Invalid input: expected number, received NaN".into())
    );
    assert_eq!(target.check(&json!("prod")), Ok(json!("prod")));
    assert_eq!(
        target.check(&json!(1)),
        Err("Invalid input: expected string, received number".into())
    );
}

/// Accepts an account ID that ends in `.near`.
fn account(value: &Value) -> Result<(), String> {
    match value.as_str() {
        Some(id) if id.strip_suffix(".near").is_some() => Ok(()),
        _ => Err("Expected an account ID such as bob.near".into()),
    }
}

#[derive(Deserialize, Schema)]
struct SendArgs {
    /// Who receives
    #[incur(validate = account)]
    to: String,
}

#[derive(Deserialize, Schema)]
struct SendOptions {
    /// Who pays
    #[incur(validate = account)]
    from: Option<String>,
}

#[test]
fn fields_run_their_own_checks() {
    let missing = Arc::new(Mutex::new(Vec::new()));
    let sink = missing.clone();
    let cli = Cli::new("tool")
        .update(false)
        .sync(false)
        .command(
            "send",
            Command::new().run(|c: Context<SendArgs, SendOptions>| json!({ "to": c.args.to, "from": c.options.from })),
        )
        .prompt_missing(move |m| {
            sink.lock().unwrap().push(m.clone());
            Answer::Skip
        })
        .mcp(Mcp::new().discovery(incur::mcp::Discovery::Direct));
    assert_eq!(run(&cli, &["send", "bob.near", "--json"]).exit, 0);
    let bad = run(&cli, &["send", "bob", "--json"]);
    assert_eq!(bad.exit, 1);
    assert!(
        bad.stdout.contains("\"code\": \"custom\""),
        "{}",
        bad.stdout
    );
    assert!(
        bad.stdout
            .contains("Expected an account ID such as bob.near")
    );
    // Options, and only when they are passed.
    assert_eq!(
        run(&cli, &["send", "bob.near", "--from", "x", "--json"]).exit,
        1
    );
    // A prompt's check runs it too.
    run(&cli, &["send"]);
    let field = &missing.lock().unwrap()[0].fields[0];
    assert_eq!(field.check(&json!("bob.near")), Ok(json!("bob.near")));
    assert_eq!(
        field.check(&json!("bob")),
        Err("Expected an account ID such as bob.near".into())
    );
    // A value of the wrong type fails on its type, without the check.
    assert_eq!(
        field.check(&json!(1)),
        Err("Invalid input: expected string, received number".into())
    );
    // So do MCP calls.
    let init = r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#;
    let call = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"send","arguments":{"to":"bob"}}}"#;
    let mcp = serve(
        &cli,
        &["--mcp"],
        false,
        &[
            init,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            call,
        ],
    );
    assert!(
        mcp.stdout
            .contains("Expected an account ID such as bob.near"),
        "{}",
        mcp.stdout
    );
    assert!(mcp.stdout.contains("isError"), "{}", mcp.stdout);
    // The check is part of the type: equal only to the same check.
    let ty = String::schema().validate(account);
    assert_eq!(ty, String::schema().validate(account));
    assert_ne!(ty, String::schema());
    assert!(format!("{ty:?}").contains("validate: Some(Validator)"));
}

#[test]
fn empty_renderer_output_writes_nothing() {
    let cli = base()
        .help_renderer(|_| String::new())
        .error_renderer(|_| String::new())
        .output_renderer(|_| String::new());
    for argv in [
        &["--help"][..],
        &["deploy"],
        &["deploy", "prod", "--replicas", "2"],
        &["nope"],
    ] {
        let ran = tty(&cli, argv);
        assert_eq!(
            (ran.stdout.as_str(), ran.stderr.as_str()),
            ("", ""),
            "{argv:?}"
        );
    }
    // Plain output keeps its lines.
    assert!(!tty(&base(), &["--help"]).stdout.is_empty());
    // The process's standard input, for `Io::stdin`.
    assert_eq!(format!("{:?}", incur::Stdin::default()), "Stdin { .. }");
}
