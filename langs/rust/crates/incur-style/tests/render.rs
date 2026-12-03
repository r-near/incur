//! Styled help and errors, through a CLI on a terminal. Layouts are snapshots without color,
//! and colors are checked by their escape codes.

use futures::stream;
use incur::help::{Help, Usage};
use incur::{Cli, Command, Context, CtaBlock, Error, Fetch, FetchCommand, FieldError, Io, Schema};
use incur_style::{Color, Globals, Style, StyleExt, Styled, Theme};
use insta::assert_snapshot;
use serde::Deserialize;
use serde_json::{Value, json};

#[path = "../examples/ship.rs"]
#[expect(dead_code, reason = "The example's `main` is not called.")]
mod ship;

/// Serves `argv` on a terminal with environment variables, returning stdout.
fn serve(cli: &Cli, argv: &[&str], env: &[(&str, &str)]) -> String {
    let argv = argv.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    let vars = env
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect::<Vec<_>>();
    let lookup = move |key: &str| vars.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
    let mut lines = stream::empty();
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    cli.serve_with(
        &argv,
        &mut Io {
            env: &lookup,
            stderr: &mut stderr,
            stdin: &mut lines,
            stdout: &mut stdout,
            tty: true,
        },
    );
    String::from_utf8(stdout).unwrap()
}

/// Serves `argv` without color at 72 columns.
fn plain(cli: &Cli, argv: &[&str]) -> String {
    serve(cli, argv, &[("NO_COLOR", "1"), ("COLUMNS", "72")])
}

/// Serves `argv` in color at 72 columns.
fn color(cli: &Cli, argv: &[&str]) -> String {
    serve(cli, argv, &[("COLUMNS", "72")])
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the schema matters.")]
struct Args {
    /// Where to deploy
    target: String,
    /// A build to deploy instead of the latest
    build: Option<String>,
    #[serde(rename = "releaseNote")]
    release_note: Option<String>,
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the schema matters.")]
struct Options {
    /// How many replicas to run once the new build passes every one of its health checks
    #[serde(default = "two")]
    replicas: f64,
    /// Roll out gradually
    #[incur(alias = 'c')]
    canary: Option<bool>,
    /// Use --canary instead
    #[incur(deprecated)]
    slow: Option<bool>,
    /// A region code such as us-east-1, eu-west-2, or one of the other regions we deploy to
    #[serde(default = "region")]
    region: String,
}

/// The default replica count.
fn two() -> f64 {
    2.0
}

/// The default region.
fn region() -> String {
    "us-east-1".into()
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the schema matters.")]
struct Env {
    /// Deploy token
    #[serde(rename = "SHIP_TOKEN")]
    token: Option<String>,
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the schema matters.")]
struct Shared {
    /// Profile to use
    profile: Option<String>,
}

/// A CLI that fills every section.
fn tool() -> Cli {
    let pr = Cli::new("pr").description("Pull requests").command(
        "merge",
        Command::new()
            .description("Merge a pull request")
            .run(|_: Context| json!({})),
    );
    let builds = Cli::new("builds")
        .description("Builds")
        .root(
            Command::new()
                .description("List builds")
                .run(|_: Context| json!([])),
        )
        .command("prune", Command::new().run(|_: Context| json!({})));
    Cli::new("ship")
        .description("Ship builds to your servers")
        .version("2.0.0")
        .aliases(["sh"])
        .update(false)
        .sync(false)
        .globals::<Shared>()
        .command(
            "deploy",
            Command::new()
                .description("Deploy a build")
                .aliases(["d"])
                .example("prod --replicas 3 --note \"first try\"", Some("Deploy to prod"))
                .example("", None)
                .usage(Usage {
                    args: vec!["target".into()],
                    options: vec!["canary".into()],
                    prefix: Some("SHIP_TOKEN=...".into()),
                    suffix: Some("| tee log".into()),
                })
                .hint("Deploys to prod need a passing build on main, and someone on call who can roll back.")
                .run(|_: Context<Args, Options, Env>| json!({})),
        )
        .command(
            "rollback",
            Command::new().run(|_: Context| -> Result<Value, Error> {
                Err(Error::new("NO_PREVIOUS_BUILD", "There is no earlier build.")
                    .hint("Deploy twice first.")
                    .cta(CtaBlock::new(["deploy staging", "builds"])))
            }),
        )
        .command(
            "check",
            Command::new().run(|_: Context| {
                incur::stream(stream::iter(vec![Err::<Value, _>(Error {
                    field_errors: Some(Box::new([
                        FieldError {
                            message: "must be positive".into(),
                            path: "replicas".into(),
                            ..FieldError::default()
                        },
                        FieldError {
                            message: "the input is empty".into(),
                            ..FieldError::default()
                        },
                    ])),
                    ..Error::new("UNKNOWN", "The config is invalid.")
                })]))
            }),
        )
        .fetch_command(
            "api",
            FetchCommand::new(Fetch::url("http://127.0.0.1:1")).description("The API"),
        )
        .group(pr)
        .group(builds)
}

#[test]
fn help_layouts() {
    let cli = tool().styled(Styled::default());
    assert_snapshot!("root", plain(&cli, &["--help"]));
    assert_snapshot!("command", plain(&cli, &["deploy", "--help"]));
    assert_snapshot!("group_root", plain(&cli, &["builds", "--help"]));
    assert_snapshot!("fetch", plain(&cli, &["api", "--help"]));
    assert_snapshot!("missing", plain(&cli, &["deploy"]));
    assert_snapshot!(
        "invalid",
        plain(&cli, &["deploy", "x", "--replicas", "many"])
    );
}

#[test]
fn error_layouts() {
    let cli = tool().styled(Theme::default());
    assert_snapshot!("failed", plain(&cli, &["rollback"]));
    assert_snapshot!("unknown", plain(&cli, &["nope"]));
    assert_snapshot!("field_errors", plain(&cli, &["check"]));
}

#[test]
fn compact_globals_list_names_only() {
    let cli = tool().styled(Styled::new(Theme::default()).globals(Globals::Compact));
    assert_snapshot!("compact", plain(&cli, &["--help"]));
}

#[test]
fn width_follows_the_terminal_within_bounds() {
    let cli = tool().styled(Styled::new(Theme::default()).max_width(50));
    let wide = serve(
        &cli,
        &["deploy", "--help"],
        &[("NO_COLOR", "1"), ("COLUMNS", "200")],
    );
    assert!(
        wide.contains("    build string          A build to deploy\n                          instead of the latest\n                          (optional)\n"),
        "{wide}"
    );
    // Code lines never wrap, and the width is at least 40.
    assert!(wide.contains("SHIP_TOKEN=... ship deploy <target> --canary <canary> | tee log"));
    let narrow = serve(
        &cli,
        &["deploy", "--help"],
        &[("NO_COLOR", "1"), ("COLUMNS", "10")],
    );
    let forty = serve(
        &cli,
        &["deploy", "--help"],
        &[("NO_COLOR", "1"), ("COLUMNS", "40")],
    );
    assert_eq!(narrow, forty);
    // Without `COLUMNS`, the width comes from the terminal or defaults to 80.
    let unset = serve(&cli, &["deploy", "--help"], &[("NO_COLOR", "1")]);
    assert!(unset.contains("USAGE"));
}

#[test]
fn default_theme_colors() {
    let cli = tool().styled(Theme::default());
    let help = color(&cli, &["deploy", "--help"]);
    assert!(help.contains("\x1b[1;38;5;212mUSAGE\x1b[0m"), "{help}");
    // Usage lines sit on the block background, which spans keep after their own colors. The
    // program and the command words have their own colors.
    assert!(
        help.contains(
            "\x1b[1;38;5;141;48;5;236m ship\x1b[0m\x1b[1;38;5;212;48;5;236m deploy <target>\x1b[0m"
        ),
        "{help}"
    );
    assert!(help.contains("\x1b[48;5;236m  \x1b[0m"), "{help}");
    assert!(
        help.contains("\x1b[38;5;222;48;5;236m\"first\x1b[0m"),
        "{help}"
    );
    let error = color(&cli, &["rollback"]);
    assert!(
        error.contains("\x1b[1;38;5;231;48;5;204m ERROR \x1b[0m"),
        "{error}"
    );
    // `TERM=dumb` turns color off.
    let dumb = serve(&cli, &["rollback"], &[("TERM", "dumb")]);
    assert!(!dumb.contains('\x1b'), "{dumb}");
}

#[test]
fn monochrome_and_accent() {
    let mono = tool().styled(Theme::monochrome());
    let help = color(&mono, &["deploy", "--help"]);
    assert!(help.contains("\x1b[1;4mUSAGE\x1b[0m"), "{help}");
    assert!(!help.contains("38;5"), "{help}");
    // Without a block background, usage lines are indented instead.
    assert!(
        help.contains("\n    \x1b[2mSHIP_TOKEN=...\x1b[0m"),
        "{help}"
    );
    let accented = tool().styled(Theme::default().accent(Color::Fixed(39)));
    let help = color(&accented, &["--help"]);
    assert!(help.contains("\x1b[1;38;5;39mUSAGE\x1b[0m"), "{help}");
    // Command lists show each command's usage, with the optional parts dimmed.
    assert!(
        help.contains("\x1b[1;38;5;39mdeploy <target>\x1b[0m\x1b[38;5;245m [build] [release-note] [--flags]\x1b[0m"),
        "{help}"
    );
    let error = color(&accented, &["nope"]);
    assert!(error.contains("48;5;39m ERROR "), "{error}");
}

#[test]
fn styles_write_escape_codes() {
    let cases = [
        (Style::new().fg(Color::Ansi(1)), "31"),
        (Style::new().fg(Color::Ansi(9)), "91"),
        (Style::new().fg(Color::Ansi(200)), "97"),
        (Style::new().bg(Color::Ansi(1)), "41"),
        (Style::new().bg(Color::Ansi(9)), "101"),
        (Style::new().fg(Color::Rgb(1, 2, 3)), "38;2;1;2;3"),
        (Style::new().bg(Color::Rgb(1, 2, 3)), "48;2;1;2;3"),
        (Style::new().bg(Color::Fixed(7)), "48;5;7"),
        (
            Style::new().bold().dim().italic().underline().reverse(),
            "1;2;3;4;7",
        ),
    ];
    for (style, sgr) in cases {
        assert_eq!(style.paint("x"), format!("\x1b[{sgr}mx\x1b[0m"));
    }
    assert_eq!(Style::new().paint("x"), "x");
    assert_eq!(Style::new().bold().paint(""), "");
}

#[test]
fn renderers_can_be_called_directly() {
    let styled = Styled::from(Theme::monochrome());
    let mut help = Help::group("ship", &incur::help::Options::default());
    help.description = Some("Ship builds".into());
    let text = styled.help(&help);
    assert!(text.starts_with("\n  Ship builds\n\n  USAGE\n"), "{text}");
    // Help built by hand has no color.
    assert!(!text.contains('\x1b'), "{text}");
    help.description = None;
    assert!(styled.help(&help).starts_with("\n  ship\n"));
}

#[test]
fn ship_example_renders() {
    let cli = ship::cli();
    let help = plain(&cli, &["deploy", "--help"]);
    assert!(help.contains("# Deploy to production"), "{help}");
    assert!(plain(&cli, &["deploy"]).contains("missing <target>"));
    assert!(plain(&cli, &["rollback"]).contains("NO_PREVIOUS_BUILD"));
    let ran = serve(&cli, &["deploy", "prod", "--json"], &[]);
    assert!(ran.contains("\"target\": \"prod\""), "{ran}");
    assert!(serve(&cli, &["pr", "merge", "--json"], &[]).contains("merged"));
}

#[test]
fn fang_colors_follow_the_color_depth() {
    let cli = tool().styled(Theme::fang());
    let help = serve(
        &cli,
        &["deploy", "--help"],
        &[("COLUMNS", "72"), ("COLORTERM", "truecolor")],
    );
    assert!(
        help.contains("\x1b[1;38;2;107;80;255mUSAGE\x1b[0m"),
        "{help}"
    );
    assert!(
        help.contains("\x1b[38;2;114;114;255;48;2;47;46;54m ship\x1b[0m\x1b[38;2;255;121;208;48;2;47;46;54m deploy <target>\x1b[0m"),
        "{help}"
    );
    // Without `TERM`, color is 24-bit.
    assert_eq!(
        serve(&cli, &["deploy", "--help"], &[("COLUMNS", "72")]),
        help
    );
    let indexed = serve(
        &cli,
        &["deploy", "--help"],
        &[("COLUMNS", "72"), ("TERM", "xterm-256color")],
    );
    assert!(indexed.contains("\x1b[1;38;5;63mUSAGE\x1b[0m"), "{indexed}");
    assert!(!indexed.contains("38;2;"), "{indexed}");
    let ansi = serve(
        &cli,
        &["deploy", "--help"],
        &[("COLUMNS", "72"), ("TERM", "xterm")],
    );
    assert!(ansi.contains("\x1b[1;94mUSAGE\x1b[0m"), "{ansi}");
    assert!(!ansi.contains("38;5;"), "{ansi}");
    let error = serve(&cli, &["rollback"], &[("TERM", "xterm")]);
    assert!(error.contains("\x1b[1;97;101m ERROR \x1b[0m"), "{error}");
    // Indexed colors become ANSI ones too.
    let indexed = tool().styled(Theme::default());
    let ansi = serve(
        &indexed,
        &["deploy", "--help"],
        &[("COLUMNS", "72"), ("TERM", "xterm")],
    );
    assert!(ansi.contains("\x1b[1;95mUSAGE\x1b[0m"), "{ansi}");
    assert!(!ansi.contains("38;5;"), "{ansi}");
    let light = tool().styled(Theme::fang_light());
    let help = serve(&light, &["--help"], &[("COLUMNS", "72")]);
    assert!(
        help.contains("\x1b[38;2;0;164;255;48;2;241;239;239mship\x1b[0m"),
        "{help}"
    );
}

#[test]
fn blocks_are_padded_and_cut_to_fit() {
    let cli = tool().styled(Theme::default());
    let help = serve(&cli, &["deploy", "--help"], &[("COLUMNS", "40")]);
    let lines = help.lines().collect::<Vec<_>>();
    let usage = lines
        .iter()
        .position(|line| line.contains("USAGE"))
        .unwrap();
    // A blank row on the block background above and below the usage line.
    assert!(lines[usage + 2].starts_with("  \x1b[48;5;236m "), "{help}");
    assert!(!lines[usage + 2].contains("ship"), "{help}");
    assert!(lines[usage + 3].contains("ship"), "{help}");
    assert_eq!(lines[usage + 4], lines[usage + 2], "{help}");
    // Lines too long for the block end in an ellipsis, and the help fits the width.
    assert!(help.contains("\u{2026}"), "{help}");
    for line in &lines {
        assert!(visible(line) <= 40, "{line:?}");
    }
}

/// Returns the width of a line without its escape codes.
fn visible(line: &str) -> usize {
    let mut width = 0;
    let mut escape = false;
    for c in line.chars() {
        match c {
            '\x1b' => escape = true,
            'm' if escape => escape = false,
            _ if !escape => width += 1,
            _ => {}
        }
    }
    width
}

#[test]
fn usage_errors_say_how_to_get_help() {
    let cli = tool().styled(Theme::default());
    let error = plain(&cli, &["deploy", "x", "--bogus"]);
    assert!(
        error.contains("\n  Try ship deploy --help for usage.\n"),
        "{error}"
    );
    // Errors from a handler do not.
    assert!(!plain(&cli, &["rollback"]).contains("Try "));
}

#[test]
fn error_codes_can_have_their_own_badge() {
    let amber = Style::new().fg(Color::Ansi(0)).bg(Color::Ansi(3));
    let cli = tool().styled(Styled::default().badge("NO_PREVIOUS_BUILD", "NOTHING YET", amber));
    let error = color(&cli, &["rollback"]);
    assert!(
        error.contains("\x1b[30;43m NOTHING YET \x1b[0m\n"),
        "{error}"
    );
    assert!(!error.contains("ERROR"), "{error}");
    assert!(color(&cli, &["check"]).contains(" ERROR "));
}

#[derive(Deserialize, Schema)]
enum Speed {
    Fast,
    Slow,
}

#[derive(Deserialize, Schema)]
#[expect(dead_code, reason = "Only the schema matters.")]
struct Labeled {
    #[serde(rename = "buildId")]
    build_id: String,
    dry_run: Option<String>,
    speed: Option<Speed>,
}

#[test]
fn argument_names_are_kebab_case() {
    let cli = Cli::new("ship")
        .update(false)
        .sync(false)
        .command("go", Command::new().run(|_: Context<Labeled>| json!({})))
        .styled(Theme::default());
    let help = plain(&cli, &["go", "--help"]);
    // The values of an enum are left alone.
    assert!(
        help.contains("ship go <build-id> [dry-run] [Fast|Slow]"),
        "{help}"
    );
    assert!(help.contains("    build-id string"), "{help}");
    // So are the problems after a validation error.
    let missing = plain(&cli, &["go"]);
    assert!(missing.contains("    missing <build-id>\n"), "{missing}");
}
