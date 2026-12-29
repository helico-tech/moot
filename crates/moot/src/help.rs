//! What the help looks like: the first page, the page of a command, and what somebody hears whose command line is wrong.
//! contract.md, section 1, "The texts". The words of an operation stand in its row.

use clap::error::ErrorKind;
use clap::{Arg, ArgAction, Command};
use moot_api::{ErrorCode, NOUNS, Title};

use crate::cli::Failure;

/// The commands of the first page that are not a noun, in the order of the page: made by hand, or a short form.
pub const BESIDE_THE_NOUNS: [(Title, &[&str]); 3] = [
    (Title::Chat, &["read", "search", "send", "channels", "watch", "download"]),
    (Title::SigningIn, &["login", "logout", "whoami"]),
    (Title::Server, &["serve", "config", "setup-link", "sign-in-link"]),
];

const SERVER: &str = "      --server <url>  Ask this workspace or server, not that of your last login";
const JSON: &str = "      --json          Answer with one line of JSON, for programs";
const HELP: &str = "  -h, --help          Print help";
const VERSION: &str = "  -V, --version       Print version";

const SERVE_ENVIRONMENT: &str = concat!(
    "Storage (environment only, ignored by --demo):
  MOOT_DATABASE: sqlite (default) or postgres. Postgres needs MOOT_POSTGRES_URL (secret).
  MOOT_UPLOADS: local (default), s3 or azure. Remote uploads need MOOT_UPLOAD_PREFIX.
  First start only: MOOT_POSTGRES_INIT=1 for a new Postgres database,
                    MOOT_UPLOAD_INIT=1 for an empty remote prefix.

Remote uploads (experimental): use keys or workload identity, not both.
  S3: MOOT_S3_BUCKET and AWS_REGION
    AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY (optional AWS_SESSION_TOKEN)
    or AWS_ROLE_ARN and AWS_WEB_IDENTITY_TOKEN_FILE
  Azure: MOOT_AZURE_CONTAINER and AZURE_STORAGE_ACCOUNT_NAME
    AZURE_STORAGE_ACCOUNT_KEY
    or AZURE_TENANT_ID, AZURE_CLIENT_ID and AZURE_FEDERATED_TOKEN_FILE

Login provider: use a secret file or MOOT_OIDC_CLIENT_SECRET, not both.
",
    env!("CARGO_PKG_REPOSITORY"),
    "/blob/v",
    env!("CARGO_PKG_VERSION"),
    "/docs/configuration.md"
);

/// The page of a command: its text comes first, then how to type it, the examples, and at the end what every command has.
/// `asks`: whether it asks a server, so whether it has `--server` and `--json`.
pub fn page(command: Command, details: &str, examples: &[&str], asks: bool) -> Command {
    let details = if details.is_empty() { String::new() } else { format!("\n{details}\n") };
    let end = if asks {
        format!("\n\nWith every command:\n{SERVER}\n{JSON}\n{HELP}")
    } else if command.get_name() == "serve" {
        format!("\n\n{SERVE_ENVIRONMENT}")
    } else {
        String::new()
    };
    let command = command
        .help_template(format!(
            "{{about-with-newline}}{details}\n{{usage-heading}} {{usage}}\n\n{{all-args}}{{after-help}}"
        ))
        .after_help(format!("Examples:\n  {}{end}", examples.join("\n  ")));
    if !asks {
        return command;
    }
    let help = Arg::new("help").short('h').long("help").action(ArgAction::Help).hide(true);
    command.disable_help_flag(true).arg(help)
}

#[test]
fn serve_help_names_every_setting_variable() {
    let page = crate::serve::command().render_long_help().to_string();
    let words: Vec<_> = page.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').collect();
    for name in moot_server::settings::variables() {
        assert!(words.contains(&name.as_str()), "missing {name} in serve --help");
    }
}

/// Every command under its title.
pub fn first_page(root: &Command) -> String {
    let mut page = "Team chat a small team hosts for itself\n\nUsage: moot <command>\n".to_string();
    for title in Title::ALL {
        page.push_str(&format!("\n{}:\n", title.text()));
        let beside =
            BESIDE_THE_NOUNS.iter().filter(|(of, _)| *of == title).flat_map(|(_, names)| names.iter().copied());
        for name in beside.chain(NOUNS.iter().filter(|noun| noun.title == title).map(|noun| noun.name)) {
            let about = root.find_subcommand(name).and_then(Command::get_about).map(ToString::to_string);
            page.push_str(&format!("  {name:12}  {}\n", about.unwrap_or_default()));
        }
    }
    page.push_str(&format!(
        "\n{SERVER}\n{JSON}\n{HELP}\n{VERSION}\n
Start with:
  moot login https://chat.example.com/harbour-bikes
  moot send general \"Hello.\"

moot <command> --help says more about each, with examples.
Exit codes: 0 done, 1 a bug, 2 wrong input, 3 sign in or not allowed,
4 not there, 5 not possible now, 6 try again later, 7 somebody has to say yes."
    ));
    page
}

/// The command that somebody meant, as far as they got: `moot message send`.
fn meant(typed: impl Iterator<Item = String>) -> String {
    let (root, mut typed) = (crate::command(), typed.skip(1));
    let (mut here, mut name) = (&root, "moot".to_string());
    while let Some(word) = typed.next() {
        match here.find_subcommand(&word) {
            Some(deeper) => {
                name = format!("{name} {}", deeper.get_name());
                here = deeper;
            }
            None if word == "--server" => drop(typed.next()),
            None if word.starts_with('-') => {}
            None => break,
        }
    }
    name
}

/// What clap found wrong with the command line, in one sentence and with what helps.
pub fn wrong(e: &clap::Error, typed: impl Iterator<Item = String>) -> Failure {
    let text = e.to_string();
    let what = match e.kind() {
        // The first is a whole page.
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand | ErrorKind::MissingSubcommand => "say what to do",
        _ => text.split("\n\n").next().unwrap_or_default().trim_start_matches("error: "),
    };
    let what = what.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut letters = what.chars();
    let what: String = letters.next().into_iter().flat_map(char::to_uppercase).chain(letters).collect();
    Failure::here(
        ErrorCode::Invalid,
        format!("{}. {} --help shows how.", what.trim_end_matches(['.', ':']), meant(typed)),
    )
}
