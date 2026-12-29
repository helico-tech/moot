//! Settings that the binary reads, plus the inputs used only by the test harness.

use moot_server::settings::{ALL, ENV_ONLY, EnvironmentSetting, LONGEST, Setting};
use serde_json::{Value, json};

use crate::config;

const LOCAL: &str = "serve, config, setup-link, sign-in-link";
const UPLOADS: &str = "serve (except the demo), config";
const CLIENT: &str = "login, logout, whoami, watch and operation commands";
const TESTS: &str = "Tests only";

pub(super) fn records() -> Vec<Value> {
    let mut rows = vec![json!({
        "name": "config", "purpose": "Choose the one server settings file to read.",
        "toml": "—", "env": "MOOT_CONFIG", "cli": "--config", "commands": LOCAL,
        "values": format!("Path to a regular UTF-8 TOML file, at most {LONGEST} bytes. Use top-level keys, quoted strings or decimal integers. No sections, duplicate keys or variable expansion."),
        "default": "First ~/.config/moot/config.toml, then /etc/moot/config.toml, then no file.",
        "example": "--config /etc/moot/config.toml",
        "rules": "An explicit --config wins. Otherwise --data skips all files, then MOOT_CONFIG wins over discovery. No working-folder search. An empty selection or missing named file is an error. Every command validates the whole file, even overridden lines. --demo ignores MOOT_CONFIG and conflicts with --config. Restart serve after changes."
    })];
    let show = config::command();
    let link = config::options_of_a_link();
    for setting in ALL {
        let option = setting.option();
        let accepts = |arg: &clap::Arg| arg.get_long() == Some(option.as_str());
        let mut commands = String::from("serve, config");
        if !show.get_arguments().any(accepts) {
            commands.push_str(" (file or environment only)");
        }
        if link.iter().any(accepts) {
            commands.push_str(", setup-link, sign-in-link");
        }
        rows.push(file_setting(setting, &commands));
    }
    rows.extend(ENV_ONLY.iter().map(storage));
    providers(&mut rows);
    client(&mut rows);
    platform(&mut rows);
    tests_only(&mut rows);
    rows
}

fn file_setting(setting: &Setting, commands: &str) -> Value {
    let address = "Host name, IPv4 or IPv6 address and port 0–65535. Port 0 asks the system for a free port. IPv6 brackets are optional.";
    let (values, rule) = match setting.name {
        "addr" => (address.into(), "For links, use the actual port or set url. Binding is checked at startup."),
        "data" => (
            "Folder path.".into(),
            "Only --data skips file discovery, not MOOT_DATA. Keep this folder for SQLite or local uploads. Links to a Postgres server use its database instead. The demo uses memory.",
        ),
        "url" => (
            "HTTP or HTTPS origin with optional port and trailing slash. No credentials, subpath or query.".into(),
            "Overrides addr for links. Use HTTPS and a host name for passkeys, or http://localhost for local use.",
        ),
        "max_upload" => (
            "Whole bytes from 1 to 18446744073709551615, or a whole number with decimal KB, MB or GB within that range.".into(),
            "Units ignore case and may follow a space. Allow enough local space for uploads in progress, even with remote storage.",
        ),
        "oidc_issuer" => (
            "HTTPS issuer URL. HTTP is allowed only on localhost.".into(),
            "Match the provider's issuer exactly, including any trailing slash.",
        ),
        "oidc_client_id" => (
            "Nonblank text on one line without control characters.".into(),
            "Use the client ID registered with the issuer, not the secret.",
        ),
        "oidc_client_secret" => (
            format!("File path, or the secret itself in MOOT_OIDC_CLIENT_SECRET. One nonblank UTF-8 line without control characters. The file may contain at most {LONGEST} bytes; trailing whitespace is removed."),
            "Keep the secret out of TOML and command arguments. Set only one of the two variables; the flag overrides both. Protect the file. serve must read it; config can warn instead on permission errors or for systemd credentials.",
        ),
        "oidc_name" => (
            "Text, 1–40 characters after trimming, without control characters.".into(),
            "The name is public on the sign-in page.",
        ),
        "log" => (
            format!("Comma-separated levels or part=level pairs, ignoring case. Levels: error, warn, info, debug. Parts: {}.", moot_server::log::PARTS.join(", ")),
            "The last level for a part wins. Other parts use the last bare level or info. server.set_log can temporarily increase detail without restarting.",
        ),
        "log_format" => ("text or json, ignoring case.".into(), "JSON has one record per line and no terminal colours."),
        "log_file" => (
            "File path.".into(),
            "Use a new file, an empty file or an existing moot log, not a link. The demo always uses stderr.",
        ),
        "log_size" => (
            "Whole bytes or a whole number with decimal KB, MB or GB, from 5MB to 100GB inclusive. Units ignore case and may follow a space.".into(),
            "Applies only with log_file. Each of the five files gets one fifth of the budget.",
        ),
        "log_slow" => (
            "off or a positive whole number with ms or s, up to 18446744073709551615 milliseconds. Case and a space before the unit do not matter.".into(),
            "Off disables slow request reporting, not request timeouts.",
        ),
        "metrics" => (address.into(), "Use a different port from addr. Keep this unauthenticated listener private."),
        name => panic!("Document the values and rules for {name}"),
    };
    let default = match (setting.name, setting.default) {
        ("data", "") => "~/Library/Application Support/moot on macOS, ~/.local/share/moot on Linux",
        ("url", "") => "From the request; local links use addr",
        ("log_file", "") => "stderr",
        ("metrics", "") => "Off",
        (_, "") => "Not set",
        (_, value) => value,
    };
    let mut rules = rule.to_owned();
    if matches!(setting.form, "folder" | "file") {
        rules.push_str(" Start TOML paths with `/` or `~/`. Elsewhere relative paths start in the working folder.");
    }
    if setting.name.starts_with("oidc_") {
        rules.push_str(
            " Set all four OIDC settings or none. The demo checks them but does not enable sign-in with the provider.",
        );
    }
    rules.push_str(if setting.name == "data" {
        " Empty values are errors, including an empty variable."
    } else {
        " Empty flags and file values are errors. Blank variables count as unset."
    });
    rules.push_str(" Restart serve to apply changes.");
    json!({
        "name": setting.key(), "purpose": format!("{}.", setting.help), "toml": setting.key(),
        "env": setting.variables().collect::<Vec<_>>().join(", "), "cli": format!("--{}", setting.option()),
        "commands": commands, "values": values, "default": default,
        "example": format!("{} = \"{}\"", setting.key(), setting.example), "rules": rules
    })
}

fn storage(setting: &EnvironmentSetting) -> Value {
    let database = "serve (except the demo), config, setup-link, sign-in-link";
    let (commands, values, default, example, rule) = match setting.name {
        "database" => (
            database,
            "sqlite or postgres",
            "sqlite",
            "postgres",
            "SQLite rejects both Postgres variables. Postgres needs MOOT_POSTGRES_URL. Give link commands the same database. Changing this does not migrate records.",
        ),
        "postgres_url" => (
            database,
            "postgresql:// or postgres:// URL with one host, database and user. At most one port (1–65535). No whitespace, controls, fragment, `options` or `hostaddr`. Use key=value query fields, without encoded keys or repeated sslmode.",
            "Not set",
            "postgresql://moot@db.example.com/moot",
            "Secret. Postgres only. Use verified TLS for TCP (sslmode=require) or an absolute private socket folder (sslmode=disable). Omit sslmode to select automatically. config validates without connecting.",
        ),
        "postgres_init" => (
            database,
            "1 or unset",
            "Unset",
            "1",
            "Postgres only. Only serve initializes a new database. config and link commands validate the value but never create schemas. Remove before the next start.",
        ),
        "uploads" => (
            UPLOADS,
            "local, s3 or azure",
            "local",
            "s3",
            "Local rejects upload prefix, bucket, container and initialization settings. Remote storage is experimental and needs a prefix, destination and credentials. Only the selected provider's variables count. No automatic migration or fallback.",
        ),
        "upload_prefix" => (
            UPLOADS,
            "1–63 lowercase ASCII letters or digits, with hyphens allowed only inside.",
            "Not set",
            "team-chat",
            "Required for remote uploads only. Reserve an empty prefix. Keep the same destination, database and ownership marker across restarts.",
        ),
        "s3_bucket" => (
            UPLOADS,
            "3–63 characters in dot-separated labels of lowercase ASCII letters, digits and internal hyphens. No IPv4 address. Reserved starts: xn--, sthree-, amzn-s3-demo-. Reserved endings: -s3alias, --ol-s3, .mrap, --x-s3, --table-s3.",
            "Not set",
            "example-team-uploads",
            "Required for s3 only. Set AWS_REGION and one AWS credential method. Do not set MOOT_AZURE_CONTAINER.",
        ),
        "azure_container" => (
            UPLOADS,
            "3–63 lowercase ASCII letters or digits, with single hyphens allowed only inside.",
            "Not set",
            "team-uploads",
            "Required for azure only. Set AZURE_STORAGE_ACCOUNT_NAME and one Azure credential method. Do not set MOOT_S3_BUCKET.",
        ),
        "upload_init" => (
            UPLOADS,
            "1 or unset",
            "Unset",
            "1",
            "Remote uploads only. Only serve claims a new empty prefix, before any workspaces exist. Remove before the next start. Never use to repair a missing marker.",
        ),
        name => panic!("Document the values and rules for {name}"),
    };
    json!({
        "name": setting.name, "purpose": format!("{}.", setting.help), "toml": "—", "env": setting.variable(),
        "cli": "—", "commands": commands, "values": values, "default": default, "example": example,
        "rules": format!("{rule} Empty values are errors. Restart serve to apply changes.")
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

fn providers(rows: &mut Vec<Value>) {
    let aws_keys = "Use AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY together, optionally with AWS_SESSION_TOKEN. Do not mix with role credentials.";
    let aws_role = "Use AWS_ROLE_ARN and AWS_WEB_IDENTITY_TOKEN_FILE together, without access keys or a session token.";
    let azure_identity = "Use AZURE_TENANT_ID, AZURE_CLIENT_ID and AZURE_FEDERATED_TOKEN_FILE together, without AZURE_STORAGE_ACCOUNT_KEY.";
    for (name, purpose, values, example, rule) in [
        (
            "AWS_REGION",
            "Select the region of the S3 bucket.",
            "Up to 63 characters: two lowercase ASCII letters, one or more lowercase words and a positive number without leading zeros, separated by hyphens.",
            "eu-west-1",
            "Required with MOOT_S3_BUCKET.",
        ),
        ("AWS_ACCESS_KEY_ID", "Identify the AWS access key.", "Access key ID", "not-a-real-id", aws_keys),
        ("AWS_SECRET_ACCESS_KEY", "Authenticate S3 requests.", "Secret access key", "not-a-real-secret", aws_keys),
        ("AWS_SESSION_TOKEN", "Use temporary AWS credentials.", "Secret session token", "not-a-real-token", aws_keys),
        (
            "AWS_ROLE_ARN",
            "Select the AWS role for workload identity.",
            "Role ARN",
            "arn:aws:iam::000000000000:role/not-a-real-role",
            aws_role,
        ),
        (
            "AWS_WEB_IDENTITY_TOKEN_FILE",
            "Read the AWS workload identity token.",
            "Path to a readable secret token file",
            "/run/secrets/aws-token",
            aws_role,
        ),
        (
            "AZURE_STORAGE_ACCOUNT_NAME",
            "Select the Azure account that owns the container.",
            "3–24 lowercase ASCII letters or digits",
            "exampleteam",
            "Required with MOOT_AZURE_CONTAINER.",
        ),
        (
            "AZURE_STORAGE_ACCOUNT_KEY",
            "Authenticate Azure Blob requests with an account key.",
            "Base64-encoded secret account key",
            "$(printf %s not-a-real-key | base64)",
            "Do not mix with Azure workload identity settings.",
        ),
        (
            "AZURE_TENANT_ID",
            "Select the tenant for Azure workload identity.",
            "Dot-separated labels of 1–63 ASCII letters or digits, with internal hyphens allowed",
            "example.onmicrosoft.com",
            azure_identity,
        ),
        ("AZURE_CLIENT_ID", "Identify the Azure workload client.", "Client ID", "not-a-real-client", azure_identity),
        (
            "AZURE_FEDERATED_TOKEN_FILE",
            "Read the Azure workload identity token.",
            "Path to a readable secret token file",
            "/run/secrets/azure-token",
            azure_identity,
        ),
    ] {
        let backend = if name.starts_with("AWS_") { "s3" } else { "azure" };
        let rules = format!(
            "For MOOT_UPLOADS={backend} only. {rule} Use nonempty UTF-8 without surrounding whitespace or controls. Restart serve after changing variables."
        );
        rows.push(environment(name, purpose, UPLOADS, values, "Not set", example, &rules));
    }
    for (backend, names) in [
        ("s3", &["AWS_ENDPOINT_URL", "AWS_ENDPOINT_URL_S3", "AWS_ENDPOINT_URL_STS", "AWS_ENDPOINT"][..]),
        ("azure", &["AZURE_STORAGE_ENDPOINT", "AZURE_ENDPOINT"][..]),
    ] {
        for name in names {
            let rule = format!(
                "With MOOT_UPLOADS={backend}, even an empty value is an error. Remove it before starting serve. Other backends ignore it."
            );
            rows.push(environment(
                name,
                "A custom provider endpoint is not supported.",
                UPLOADS,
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

fn tests_only(rows: &mut Vec<Value>) {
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
            "sqlite_s3, sqlite_azure, postgres_s3, postgres_azure, attachment_s3 or attachment_azure",
            "Unset",
            "sqlite_s3",
            "Required and nonempty. Match the exact test and provider. Use only with permission: the test writes real objects and leaves a marker.",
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
        let original = rows.iter().find(|row| row["env"] == name).unwrap();
        let test = format!("TEST_MOOT_{}", name.strip_prefix("MOOT_").unwrap_or(name));
        let rule = format!(
            "Required and nonempty for {backend} tests only. Use a private test destination and a fresh prefix on each run."
        );
        rows.push(environment(
            &test,
            &format!("Supply {name} for the remote test."),
            TESTS,
            original["values"].as_str().unwrap(),
            "Unset",
            original["example"].as_str().unwrap(),
            &rule,
        ));
    }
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
    // Include endpoint exclusions, which the provider checks for presence rather than reading a value.
    let provider = include_str!("../../../moot-server/src/uploads/config.rs").split("#[cfg(test)]").next().unwrap();
    for name in provider.split('"').skip(1).step_by(2) {
        if ["AWS_", "AZURE_", "MOOT_"].iter().any(|prefix| name.starts_with(prefix)) && !name.contains(' ') {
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
