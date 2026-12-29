//! Settings that the binary reads, plus the inputs used only by the test harness.

use moot_server::settings::{ALL, ENV_ONLY, EnvironmentSetting, LONGEST, Setting};
use serde_json::{Value, json};

use crate::config::ENDPOINTS;

pub(super) const DATA_DEFAULT: &str = "`~/Library/Application Support/moot` on macOS, `~/.local/share/moot` on Linux";
const LOCAL: &str = "serve (except the demo), config, setup-link, sign-in-link";
const OUTSIDE_DEMO: &str = "serve (except the demo), config";
const CLIENT: &str = "login, logout, whoami, watch and operation commands";
const TESTS: &str = "Tests only";

pub(super) fn records() -> Vec<Value> {
    groups().into_iter().flat_map(|(_, rows)| rows).chain(tests_only()).collect()
}

pub(super) fn groups() -> Vec<(&'static str, Vec<Value>)> {
    let mut groups = Vec::new();
    for title in ["Server", "Database", "Uploads and providers", "Sign-in", "Logging and metrics"] {
        let mut rows = Vec::new();
        if title == "Server" {
            rows.push(file_selection());
        }
        rows.extend(ALL.iter().filter(|setting| setting.group() == title).map(file_setting));
        if title == "Uploads and providers" {
            endpoints(&mut rows);
        }
        groups.push((title, rows));
    }
    groups.push(("First-start controls", ENV_ONLY.iter().map(initialization).collect()));
    let mut clients = Vec::new();
    client(&mut clients);
    groups.push(("Client", clients));
    let mut system = Vec::new();
    platform(&mut system);
    groups.push(("Platform", system));
    groups
}

fn file_selection() -> Value {
    json!({
        "name": "config", "purpose": "Choose the one server settings file to read.",
        "toml": "—", "env": "MOOT_CONFIG", "cli": "--config", "commands": LOCAL,
        "values": format!("Path to a regular UTF-8 TOML file, at most {LONGEST} bytes. Use top-level keys, quoted strings or decimal integers. No sections, duplicate keys or variable expansion."),
        "default": "First ~/.config/moot/config.toml, then /etc/moot/config.toml, then no file.",
        "example": "--config /etc/moot/config.toml",
        "rules": "An explicit --config wins. Otherwise --data skips all files, then MOOT_CONFIG wins over discovery. No working-folder search. An empty selection, missing named file or blank file is an error. Every command validates the whole file, even overridden lines. --demo ignores MOOT_CONFIG and conflicts with --config. Restart serve after changes."
    })
}

fn file_setting(setting: &Setting) -> Value {
    let mut commands = String::from(if setting.demo() { "serve, config" } else { OUTSIDE_DEMO });
    if setting.link() {
        commands.push_str(", setup-link, sign-in-link");
    }
    let mut values = setting.values().to_owned();
    if setting.name == "log" {
        values.push_str(&format!(" Parts: {}.", moot_server::log::PARTS.join(", ")));
    }
    let default = match (setting.name, setting.default) {
        ("data", "") => DATA_DEFAULT,
        ("url", "") => "From the request; local links use addr",
        ("log_file", "") => "stderr",
        ("metrics", "") => "Off",
        (_, "") => "Not set",
        (_, value) => value,
    };
    let mut rules = setting.rules().to_owned();
    let mut variables: Vec<_> = setting.variables().collect();
    // For secrets the provider's variable supplies the contents, not a path.
    let canonical = variables.last().unwrap();
    if setting.secret {
        rules.push_str(&format!(" {} names the file. {canonical} supplies the secret itself.", setting.variable()));
    }
    if let Some(alias) = setting.alias() {
        rules.push_str(&format!(
            " {alias} is an alias for {canonical}. When the environment wins, set both only if they agree."
        ));
        variables.push(alias.into());
    }
    if !setting.demo() {
        rules.push_str(" The demo rejects this flag and ignores inherited variables.");
    }
    rules.push_str(" Restart serve to apply changes.");
    json!({
        "name": setting.key(), "purpose": format!("{}.", setting.help), "toml": setting.key(),
        "env": variables.join(", "), "cli": format!("--{}", setting.option()),
        "commands": commands, "values": values, "default": default,
        "example": format!("{} = \"{}\"", setting.key(), setting.example), "rules": rules
    })
}

fn initialization(setting: &EnvironmentSetting) -> Value {
    let rule = match setting.name {
        "postgres_init" => "Use a new empty Postgres database.",
        "upload_init" => "Use an empty remote upload prefix before creating any workspaces.",
        name => panic!("Document the values and rules for {name}"),
    };
    json!({
        "name": setting.name, "purpose": format!("{}.", setting.help), "toml": "—", "env": setting.variable(),
        "cli": format!("--{}", setting.option()), "commands": "serve (except the demo)",
        "values": "Flag without a value. The variable may be set to 1 with or without the flag. Any other value, including an empty one, fails even with the flag.",
        "default": "No initialization", "example": format!("{}=1", setting.variable()),
        "rules": format!("{rule} Remove the flag and variable after the first start. Neither bypasses ownership checks. `config` checks the variable without initializing. Link commands and the demo ignore the variable. The demo rejects the flag.")
    })
}

fn environment(
    name: &str,
    purpose: &str,
    commands: &str,
    values: &str,
    default: &str,
    example: &str,
    rules: &str,
) -> Value {
    json!({
        "name": name, "purpose": purpose, "toml": "—", "env": name, "cli": "—", "commands": commands,
        "values": values, "default": default, "example": example, "rules": rules
    })
}

fn endpoints(rows: &mut Vec<Value>) {
    for &(backend, names) in ENDPOINTS {
        for name in names {
            let rule = format!(
                "When the selected upload store is `{backend}`, even an empty value is an error. Unset this variable before running `config` or `serve`. Other backends ignore it."
            );
            rows.push(environment(
                name,
                "A custom provider endpoint is not supported.",
                OUTSIDE_DEMO,
                "Must be unset",
                "Unset",
                &format!("unset {name}"),
                &rule,
            ));
        }
    }
}

fn client(rows: &mut Vec<Value>) {
    rows.push(json!({
        "name": "login_address", "purpose": "Choose the server or workspace for a saved login.",
        "toml": "—", "env": "—", "cli": "—", "commands": "login, logout",
        "values": "HTTP or HTTPS origin, optionally followed by one workspace of ASCII letters, digits or hyphens. A trailing slash is optional.",
        "default": "Required for login. The current login for logout.", "example": "moot login https://chat.example.com/harbour-bikes",
        "rules": "An empty address is invalid. If the positional address and --server are both given, they must agree. A workspace login becomes current. A server login does not displace a different current login. Applies on the next command."
    }));
    rows.push(json!({
        "name": "login_token", "purpose": "Authenticate and save an access token for this address.",
        "toml": "—", "env": "—", "cli": "—", "commands": "login",
        "values": "One line of ASCII letters, digits, underscores or hyphens. Server tokens start with moot_server_ and workspace tokens with moot_.",
        "default": "Required", "example": "moot_not-a-real-token",
        "rules": "Secret. Use the hidden terminal prompt or the first line of stdin (reads up to 1000 bytes). Surrounding whitespace is trimmed. Empty, invalid and wrong-scope tokens are rejected. A verified token replaces that address's saved token for the next command."
    }));
    rows.push(json!({
        "name": "logins.json", "purpose": "Keep the current login and tokens for individual addresses.",
        "toml": "—", "env": "—", "cli": "—", "commands": CLIENT,
        "values": "JSON object: logins maps lowercase addresses to secret tokens; last is the current address or null.",
        "default": "No saved logins", "example": "~/.config/moot/logins.json",
        "rules": format!("Managed by login and logout, written with mode 0600 and read on each command. A missing file means no logins; empty or malformed JSON is an error. --server overrides the saved target. Only that address's token is used. With no logins or target, only server info tries {}. The working folder never selects a login.", crate::cli::HERE)
    }));
    rows.push(environment(
        "XDG_CONFIG_HOME", "Choose the folder containing moot/logins.json.",
        "Client commands; serve and config only check for a misplaced config.toml",
        "Absolute directory path", "~/.config", "/home/alex/.config",
        "Empty or relative paths are ignored. This never selects the server settings file. Changing it selects another login file on the next command, without moving secrets.",
    ));
}

fn platform(rows: &mut Vec<Value>) {
    rows.push(environment(
        "HOME", "Locate personal settings, default data and saved logins.", "Local administration and client commands",
        "Home directory path", "System account home if unset", "/home/alex",
        "Use a nonempty absolute path. An empty HOME can make paths relative on Unix. An absolute XDG_CONFIG_HOME takes precedence for logins only. Restart serve or rerun the client.",
    ));
    rows.push(environment(
        "NO_COLOR", "Suppress terminal colours in server logs.", "serve", "Any nonempty value", "Unset", "1",
        "Empty means unset. Only text logs to a terminal without log_file can have colours. Restart serve to apply changes.",
    ));
    rows.push(environment(
        "JOURNAL_STREAM", "Recognize standard error connected to the systemd journal.", "serve",
        "Decimal device and inode numbers separated by a colon", "Unset", "9:12345",
        "Set by systemd. Empty or mismatched values are ignored. Without log_file, a match adds journal priorities and leaves timestamps to the journal. Checked at startup.",
    ));
    let http = "Client HTTP requests; serve for Web Push and the login provider";
    for (name, purpose, default) in [
        ("HTTP_PROXY", "Route HTTP requests through a proxy.", "ALL_PROXY if set"),
        ("HTTPS_PROXY", "Route HTTPS requests through a proxy.", "ALL_PROXY if set"),
        ("ALL_PROXY", "Supply a proxy when no scheme-specific proxy applies.", "No proxy"),
        ("NO_PROXY", "Bypass the proxy for matching destinations.", "No extra exclusions"),
    ] {
        let (values, example) = if name == "NO_PROXY" {
            (
                "Comma-separated domains, IP addresses, networks in CIDR notation or * for all host names",
                "example.com,192.0.2.0/24",
            )
        } else {
            ("HTTP or HTTPS proxy URL. Treat embedded credentials as secrets.", "http://proxy.example.com:8080")
        };
        let rule = "Uppercase wins, even if empty; empty uses the default. CLI loopback requests, watch WebSockets, outgoing webhooks and upload storage bypass proxies. Restart serve or rerun the client.";
        let mut row = environment(name, purpose, http, values, default, example, rule);
        row["env"] = json!(format!("{name}, {}", name.to_ascii_lowercase()));
        rows.push(row);
    }
    rows.push(environment(
        "REQUEST_METHOD",
        "Recognize a CGI process when looking up proxies.",
        http,
        "Any value",
        "Unset",
        "GET",
        "If present, even empty, the HTTP library ignores proxy variables. Restart serve or rerun the client.",
    ));
    for (name, values, example, empty) in [
        (
            "SSL_CERT_FILE",
            "Path to a PEM certificate bundle",
            "/etc/ssl/certs/ca-certificates.crt",
            "An empty file path can prevent verification.",
        ),
        (
            "SSL_CERT_DIR",
            "Colon-separated directories of trust certificates",
            "/etc/ssl/certs",
            "Empty entries are ignored.",
        ),
    ] {
        let rule = format!(
            "{empty} The native certificate loader uses these paths together instead of the platform defaults. HTTP behaviour depends on the platform. Restart serve or rerun the client."
        );
        rows.push(environment(
            name,
            "Choose trusted roots for TLS connections.",
            "watch WebSockets, Postgres over TCP (serve and link commands), HTTP on Linux",
            values,
            "Platform trust store",
            example,
            &rule,
        ));
    }
}

pub(super) fn tests_only() -> Vec<Value> {
    let mut rows = Vec::new();
    for (name, purpose, values, default, example, rules) in [
        (
            "MOOT_TEST_ETC",
            "Replace the machine settings path.",
            "File path",
            "/etc/moot/config.toml",
            "/tmp/moot-test/config.toml",
            "Debug builds only. An empty path finds no machine file. Applies during discovery on the next run.",
        ),
        (
            "MOOT_TEST_NOW",
            "Stop the server clock at a fixed time.",
            "Signed 64-bit Unix milliseconds (UTC)",
            "System clock",
            "1773325800000",
            "Debug serve only. Empty or invalid numbers fail at startup.",
        ),
        (
            "MOOT_TEST_LIMITS",
            "Disable rate limits in a test server.",
            "off",
            "Limits enabled",
            "off",
            "Debug serve only. Only the exact value off disables limits. Empty or other values leave them on at startup.",
        ),
        (
            "MOOT_TEST_STALL",
            "Set the CLI file transfer inactivity timeout.",
            "Unsigned 64-bit milliseconds",
            "30000 ms",
            "250",
            "Debug clients only. Empty or invalid values use the default. Applies on the next transfer.",
        ),
        (
            "MOOT_TEST_POSTGRES",
            "Run eligible server integration tests on Postgres.",
            "1",
            "SQLite",
            "1",
            "Only 1 opts in. Empty or other values do not. Set after scripts/test-postgres.sh clears the environment. Tests with explicit data folders keep their own selection.",
        ),
        (
            "PGHOST",
            "Locate the temporary Postgres test socket.",
            "/tmp/moot-pg. followed by 10 ASCII letters or digits",
            "Set by scripts/test-postgres.sh",
            "/tmp/moot-pg.example123",
            "Required and nonempty for Postgres tests. Use the helper's private cluster, never a deployment. The binary uses MOOT_POSTGRES_URL instead.",
        ),
        (
            "PGUSER",
            "Check the Postgres test role.",
            "postgres",
            "Set by scripts/test-postgres.sh",
            "postgres",
            "Required and nonempty for the binary's Postgres tests. Not a server setting.",
        ),
        (
            "TEST_MOOT_STORAGE_CASE",
            "Select one remote storage test.",
            "sqlite_s3, sqlite_azure, postgres_s3, postgres_azure, attachment_s3, attachment_azure or sqlite_azure_sas (Azurite only)",
            "Unset",
            "sqlite_s3",
            "Required and nonempty. Match the exact test and provider. Use only with permission: the test writes real objects and leaves a marker.",
        ),
        (
            "TEST_MOOT_AZURE_SAS_TOKEN",
            "Exercise private uploads with a disposable Azure container SAS.",
            "Container SAS query with read, create, write, delete and list permissions",
            "Created inside scripts/storage/docker.sh",
            "Run bash scripts/storage/docker.sh on a disposable Linux host",
            "Secret. Required for sqlite_azure_sas only. Use only the temporary Azurite token, never a cloud credential.",
        ),
        (
            "TEST_MOOT_AZURE_READ_ONLY_SAS_TOKEN",
            "Verify that a read-only SAS cannot claim an upload prefix.",
            "Container SAS query with read and list permissions",
            "Created inside scripts/storage/docker.sh",
            "Run bash scripts/storage/docker.sh on a disposable Linux host",
            "Secret. Required for sqlite_azure_sas only. Use only the temporary Azurite token, never a cloud credential.",
        ),
        (
            "TEST_MOOT_UPLOADS",
            "Select remote storage for the test.",
            "s3 or azure",
            "Unset",
            "s3",
            "Required and nonempty. Match TEST_MOOT_STORAGE_CASE and supply that provider's credentials separately as for serve.",
        ),
        (
            "TEST_MOOT_UPLOAD_INIT",
            "Allow the test to claim a disposable prefix.",
            "1",
            "Unset",
            "1",
            "Required and nonempty for every remote run. Never use a production destination.",
        ),
        (
            "TEST_MOOT_UPLOAD_PREFIX",
            "Reserve an isolated remote test prefix.",
            "MOOT_UPLOAD_PREFIX syntax, starting with moot-test-",
            "Unset",
            "moot-test-example",
            "Required and nonempty. Choose a new private, empty prefix for each run.",
        ),
    ] {
        rows.push(environment(name, purpose, TESTS, values, default, example, rules));
    }
    for (name, backend) in [
        ("MOOT_S3_BUCKET", "s3"),
        ("AWS_REGION", "s3"),
        ("MOOT_AZURE_CONTAINER", "azure"),
        ("AZURE_STORAGE_ACCOUNT_NAME", "azure"),
    ] {
        let original = ALL.iter().find(|setting| setting.variable() == name || setting.alias() == Some(name)).unwrap();
        let test = format!("TEST_MOOT_{}", name.strip_prefix("MOOT_").unwrap_or(name));
        let rule = format!(
            "Required and nonempty for {backend} tests only. Use a private test destination and a fresh prefix on each run."
        );
        rows.push(environment(
            &test,
            &format!("Supply {name} for the remote test."),
            TESTS,
            original.values(),
            "Unset",
            original.example,
            &rule,
        ));
    }
    rows
}

#[test]
fn provider_and_client_environment_inputs_are_documented() {
    let rows = records();
    let documented = |name: &str| {
        let count = rows.iter().filter(|row| row["env"].as_str().unwrap().split(", ").any(|v| v == name)).count();
        assert_eq!(count, 1, "Expected one settings entry for {name}");
    };
    for name in moot_server::settings::variables() {
        documented(&name);
    }
    for alias in ALL.iter().filter_map(Setting::alias) {
        documented(alias);
    }
    // Endpoint exclusions are checked for presence, not read as settings.
    for &(_, names) in ENDPOINTS {
        for name in names {
            documented(name);
        }
    }
    for source in [
        include_str!("../config.rs"),
        include_str!("../login.rs"),
        include_str!("../cli.rs"),
        include_str!("../watch.rs"),
        include_str!("../whoami.rs"),
        include_str!("../serve.rs"),
        include_str!("../files.rs"),
        include_str!("../../../moot-server/src/log.rs"),
    ] {
        let runtime = source.split("#[cfg(test)]").next().unwrap();
        for call in ["env(\"", "variable(&env, \"", "env::var(\"", "env::var_os(\""] {
            for rest in runtime.split(call).skip(1) {
                documented(rest.split_once('"').unwrap().0);
            }
        }
    }
}
