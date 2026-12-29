//! Every setting of `moot serve`, once: the option, the variable, the key in `config.toml`, the help and the page for hosts come
//! from the table here. No file is read here. docs/design/settings.md.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::net::{Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use http::Uri;
use toml::de::{DeTable, DeValue};

use crate::log::Levels;
use crate::provider::{self, Provider};
use crate::unseen;

#[derive(Clone, Copy, PartialEq)]
enum Scope {
    Server,
    Address,
    Data,
    Login,
    Logging,
    Database,
    Uploads,
    S3,
    Azure,
}

impl Scope {
    const fn storage(self) -> bool {
        matches!(self, Self::Database | Self::Uploads | Self::S3 | Self::Azure)
    }

    const fn blank_is_error(self) -> bool {
        matches!(self, Self::Data) || self.storage()
    }
}

/// A row of the table.
pub struct Setting {
    pub name: &'static str,
    pub help: &'static str,
    /// What to write, for the help: `size`.
    pub form: &'static str,
    /// Empty: none.
    pub default: &'static str,
    pub example: &'static str,
    /// The file, the option and one of its two variables name a file that has it.
    pub secret: bool,
    scope: Scope,
    alias: Option<&'static str>,
    values: &'static str,
    rules: &'static str,
    check: fn(&str) -> Result<(), String>,
    /// Whether two texts are the same value.
    same: fn(&str, &str) -> bool,
}

fn variable_name(key: &str) -> String {
    format!("MOOT_{}", key.to_uppercase())
}

impl Setting {
    /// In `config.toml`. For a secret that is the name of its file.
    pub fn key(&self) -> String {
        if self.secret { format!("{}_file", self.name) } else { self.name.into() }
    }

    /// Without the two dashes.
    pub fn option(&self) -> String {
        self.key().replace('_', "-")
    }

    pub fn variable(&self) -> String {
        variable_name(&self.key())
    }

    /// The variable that has the secret itself.
    fn direct(&self) -> Option<String> {
        self.secret.then(|| variable_name(self.name))
    }

    pub fn variables(&self) -> impl Iterator<Item = String> {
        [self.variable()].into_iter().chain(self.direct())
    }

    /// The provider's variable. For a secret it holds the contents, never the path.
    pub fn alias(&self) -> Option<&'static str> {
        self.alias
    }

    pub fn group(&self) -> &'static str {
        match self.scope {
            Scope::Server | Scope::Address | Scope::Data => "Server",
            Scope::Database => "Database",
            Scope::Uploads | Scope::S3 | Scope::Azure => "Uploads and providers",
            Scope::Login => "Sign-in",
            Scope::Logging => "Logging and metrics",
        }
    }

    pub fn storage(&self) -> bool {
        self.scope.storage()
    }

    pub fn link(&self) -> bool {
        matches!(self.scope, Scope::Address | Scope::Data | Scope::Database)
    }

    pub fn demo(&self) -> bool {
        !self.storage() && self.scope != Scope::Login
    }

    pub fn values(&self) -> &'static str {
        self.values
    }

    pub fn rules(&self) -> &'static str {
        self.rules
    }

    fn validate(&self, text: &str) -> Result<(), String> {
        if self.storage() && !self.secret {
            if self.scope == Scope::Database {
                if !matches!(text, "sqlite" | "postgres") {
                    return Err("write sqlite or postgres".into());
                }
            } else {
                crate::uploads::check_setting(self.name, text)?;
            }
        }
        (self.check)(text)
    }

    fn is_path(&self) -> bool {
        ["file", "folder"].contains(&self.form)
    }
}

/// First-start controls have no file keys.
pub struct EnvironmentSetting {
    pub name: &'static str,
    pub help: &'static str,
}

impl EnvironmentSetting {
    /// A switch on `serve` only, without the two dashes.
    pub fn option(&self) -> String {
        self.name.replace('_', "-")
    }

    pub fn variable(&self) -> String {
        variable_name(self.name)
    }
}

pub fn variables() -> impl Iterator<Item = String> {
    ALL.iter().flat_map(Setting::variables).chain(ENV_ONLY.iter().map(EnvironmentSetting::variable))
}

/// How a text becomes the value. The error says what to write, and never what stood there.
pub(crate) trait Value: Sized + PartialEq {
    const SECRET: bool = false;
    fn read(text: &str) -> Result<Self, String>;
}

macro_rules! settings {
    (@alias) => { None };
    (@alias $alias:literal) => { Some($alias) };
    ($(
        $(#[doc = $help:literal])+
        $name:ident: $type:ty, $scope:ident, $form:literal, $default:literal, $example:literal,
        $values:expr, $rules:expr $(, $alias:literal)?;
    )+
    @environment $(
        $(#[doc = $description:literal])+
        $env:ident;
    )+) => {
        pub const ALL: &[Setting] = &[$(Setting {
            name: stringify!($name),
            help: concat!($($help),+).trim_ascii_start(),
            form: $form,
            default: $default,
            example: $example,
            secret: <$type as Value>::SECRET,
            scope: Scope::$scope,
            alias: settings!(@alias $($alias)?),
            values: $values,
            rules: if Scope::$scope.blank_is_error() {
                concat!($rules, " Empty values are errors, including blank variables.")
            } else {
                concat!($rules, " Empty flags and file values are errors. Blank variables count as unset.")
            },
            check: |text| <$type as Value>::read(text).map(drop),
            same: |one, other| <$type>::read(one).is_ok_and(|one| <$type>::read(other).is_ok_and(|other| one == other)),
        }),+];

        pub const ENV_ONLY: &[EnvironmentSetting] = &[$(EnvironmentSetting {
            name: stringify!($env),
            help: concat!($($description),+).trim_ascii_start(),
        }),+];

        /// What counts. Not `Debug`: it has a secret.
        #[cfg_attr(test, derive(PartialEq))]
        pub struct Config { $(pub $name: $type),+ }

        impl Config {
            /// Of the texts by the name of the setting. One that is not there is empty.
            fn read(texts: &BTreeMap<&str, String>) -> Result<Self, String> {
                Ok(Self { $($name: Value::read(texts.get(stringify!($name)).map_or($default, String::as_str))?),+ })
            }
        }
    };
}

const ADDRESS: &str = "Host name, IPv4 or IPv6 address and port 0–65535. Port 0 asks the system for a free port. \
                       IPv6 brackets are optional.";
const TOKEN_FILE: &str = "Path to a renewable token file, without surrounding whitespace or control characters. \
                          The provider reads it when needed.";
const SECRET_FILE: &str = "File path. The file holds one nonblank UTF-8 line without control characters, at most 64 KiB. \
                           Trailing whitespace is removed from files only.";

macro_rules! path_rules {
    ($rule:expr) => {
        concat!($rule, " Start TOML paths with / or ~/. Elsewhere relative paths start in the working folder.")
    };
}

macro_rules! secret_rules {
    ($rule:expr) => {
        path_rules!(concat!(
            $rule,
            " Keep this secret in a readable file or supply the contents in the environment. \
            Do not combine a file variable with direct contents. A flag overrides the environment."
        ))
    };
}

macro_rules! upload_secret_rules {
    ($rule:expr) => {
        secret_rules!(concat!($rule, " No leading or trailing whitespace may remain after reading the credential."))
    };
}

macro_rules! login_rules {
    ($rule:expr) => {
        concat!($rule, " Set all four login provider settings or none.")
    };
}

settings! {
    /// Where moot listens
    addr: Addr, Address, "host:port", "127.0.0.1:8484", "127.0.0.1:9000",
        ADDRESS, "For links, use the actual port or set url. Binding is checked at startup.";
    /// Local data and uploads in progress. --data skips file discovery but does not override an inherited database
    data: Option<PathBuf>, Data, "folder", "", "/srv/moot",
        "Folder path.", path_rules!("Without --config, --data skips file discovery and MOOT_CONFIG. MOOT_DATA does not. \
            Neither cancels inherited Postgres settings. Keep this folder for SQLite or local uploads. The demo uses memory.");
    /// The address that people open, when HTTPS is in front
    url: Option<Url>, Address, "url", "", "https://chat.example.com",
        "HTTP or HTTPS origin with optional port and trailing slash. No credentials, subpath or query.",
        "Overrides addr for links. Use HTTPS and a host name for passkeys, or http://localhost for local use.";
    /// The most that one file can have
    max_upload: Size, Server, "size", "50MB", "100MB",
        "Whole bytes from 1 to 18446744073709551615, or a whole number with decimal KB, MB or GB within that range.",
        "Units ignore case and may follow a space. Values above 1 GB still allow at most 1 GB per file. \
         Each user can have up to 1 GB of unsent files per workspace. Allow enough local space for uploads in progress, even with remote storage.";
    /// The login provider, to the letter as it writes its own address
    oidc_issuer: Option<Issuer>, Login, "url", "", "https://id.example.com",
        "HTTPS issuer URL. HTTP is allowed only on localhost.",
        login_rules!("Match the provider's issuer exactly, including any trailing slash.");
    /// What the login provider calls this moot
    oidc_client_id: Option<Text>, Login, "text", "", "moot",
        "Nonblank text on one line without control characters.",
        login_rules!("Use the client ID registered with the issuer, not the secret.");
    /// The file with the secret that the login provider gave
    oidc_client_secret: Option<Secret>, Login, "file", "", "~/.config/moot/oidc-secret",
        SECRET_FILE, secret_rules!(login_rules!("Use the secret registered with the issuer."));
    /// What stands on the button, after "Sign in with"
    oidc_name: Option<Name>, Login, "text", "", "Harbour ID",
        "Text, 1–40 characters after trimming, without control characters.",
        login_rules!("The name is public on the sign-in page.");
    /// How much the log says: error, warn, info or debug, for all of it or for a part
    log: Levels, Logging, "level", "info", "info,push=debug",
        "Comma-separated levels or part=level pairs, ignoring case. Levels: error, warn, info, debug.",
        "The last level for a part wins. Other parts use the last bare level or info. server.set_log can temporarily increase detail without restarting.";
    /// How a line of the log looks: text for people, json for a program that reads it
    log_format: Format, Logging, "text|json", "text", "json",
        "text or json, ignoring case.", "JSON has one record per line and no terminal colours.";
    /// Where moot writes the log instead of stderr, or beside it at a terminal
    log_file: Option<PathBuf>, Logging, "file", "", "/var/log/moot/moot.log",
        "File path.", path_rules!("Use a new file, an empty file or an existing moot log, not a link. The demo always uses stderr.");
    /// How much room all five files of the log may take together, from 5MB to 100GB
    log_size: LogSize, Logging, "size", "50MB", "100MB",
        "Whole bytes or a whole number with decimal KB, MB or GB, from 5MB to 100GB inclusive. Units ignore case and may follow a space.",
        "Applies only with log_file. Each of the five files gets one fifth of the budget.";
    /// From how long an answer takes the log says that it was slow: a time, or off
    log_slow: Slow, Logging, "time", "1s", "200ms",
        "off or a positive whole number with ms or s, up to 18446744073709551615 milliseconds. Case and a space before the unit do not matter.",
        "Off disables slow request reporting, not request timeouts.";
    /// Where Prometheus can read /metrics, on a separate port. Off unless set
    metrics: Option<Addr>, Logging, "host:port", "", "127.0.0.1:9464",
        ADDRESS, "Use a different port from addr. Keep this unauthenticated listener private.";

    /// Where moot keeps records
    database: String, Database, "sqlite|postgres", "sqlite", "postgres",
        "sqlite or postgres.", "SQLite rejects Postgres settings. Give links the same database as the server. Changing this does not migrate records.";
    /// The file with the connection URL for Postgres
    postgres_url: Option<Secret>, Database, "file", "", "/run/secrets/postgres-url",
        SECRET_FILE, secret_rules!("Required for Postgres only. Use a postgresql:// or postgres:// URL with one host, database and user. \
            At most one port (1–65535). No whitespace, controls, fragment, options or hostaddr. Encode @ in paths and queries as %40. \
            Use key=value query fields, without encoded keys or repeated sslmode. \
            Use verified TLS for TCP (sslmode=require) or an absolute private socket folder (sslmode=disable). Omit sslmode to select automatically.");
    /// Where moot keeps uploads
    uploads: String, Uploads, "local|s3|azure", "local", "s3",
        "local, s3 or azure.", "Local rejects remote settings. Remote storage is experimental and needs a prefix, destination and one credential method. \
            Only the selected provider's aliases count. Explicit moot settings for another provider are errors. No automatic migration or fallback.";
    /// A prefix for this server's remote uploads
    upload_prefix: Option<String>, Uploads, "label", "", "team-chat",
        "1–63 lowercase ASCII letters or digits, with hyphens only inside.",
        "Required for remote uploads only. Reserve an empty prefix. Keep the same destination, database and ownership marker across restarts.";
    /// The private AWS S3 bucket
    s3_bucket: Option<String>, S3, "bucket", "", "example-team-uploads",
        "3–63 characters in dot-separated labels of lowercase ASCII letters, digits and internal hyphens. No IPv4 address. \
            Reserved starts: xn--, sthree-, amzn-s3-demo-. Reserved endings: -s3alias, --ol-s3, .mrap, --x-s3, --table-s3.",
        "Required for S3 only. Set the region and one AWS credential method.";
    /// The AWS region of the S3 bucket
    s3_region: Option<String>, S3, "region", "", "eu-west-1",
        "Up to 63 characters: two lowercase ASCII letters, one or more lowercase words and a positive number without leading zeros, separated by hyphens.",
        "Required for S3 only.", "AWS_REGION";
    /// The file with the AWS access key ID
    s3_access_key_id: Option<Secret>, S3, "file", "", "/run/secrets/aws-id",
        SECRET_FILE, upload_secret_rules!("For S3 with a secret access key, not workload identity."), "AWS_ACCESS_KEY_ID";
    /// AWS secret access key file
    s3_secret_access_key: Option<Secret>, S3, "file", "", "/run/secrets/aws-key",
        SECRET_FILE, upload_secret_rules!("For S3 with an access key ID, not workload identity."), "AWS_SECRET_ACCESS_KEY";
    /// The file with the AWS session token
    s3_session_token: Option<Secret>, S3, "file", "", "/run/secrets/aws-session",
        SECRET_FILE, upload_secret_rules!("Optional with the S3 access key pair only."), "AWS_SESSION_TOKEN";
    /// The AWS role for workload identity
    s3_role_arn: Option<String>, S3, "arn", "", "arn:aws:iam::000000000000:role/not-a-real-role",
        "Role ARN without surrounding whitespace or control characters.",
        "For S3 with a web identity token file, not access keys.", "AWS_ROLE_ARN";
    /// The renewable AWS web identity token file
    s3_web_identity_token_file: Option<String>, S3, "file", "", "/run/secrets/aws-token",
        TOKEN_FILE, path_rules!("For S3 with a role ARN, not access keys."), "AWS_WEB_IDENTITY_TOKEN_FILE";
    /// The private Azure Blob Storage container
    azure_container: Option<String>, Azure, "container", "", "team-uploads",
        "3–63 lowercase ASCII letters or digits, with single hyphens only inside.",
        "Required for Azure only. Set the storage account name and one Azure credential method.";
    /// The Azure account that owns the container
    azure_storage_account_name: Option<String>, Azure, "account", "", "exampleteam",
        "3–24 lowercase ASCII letters or digits.", "Required for Azure only.", "AZURE_STORAGE_ACCOUNT_NAME";
    /// Azure account key file
    azure_storage_account_key: Option<Secret>, Azure, "file", "", "/run/secrets/azure-key",
        SECRET_FILE, upload_secret_rules!("For Azure only. Use a base64-encoded key, not together with workload identity."), "AZURE_STORAGE_ACCOUNT_KEY";
    /// Azure container SAS token file
    azure_sas_token: Option<Secret>, Azure, "file", "", "/run/secrets/azure-sas-token",
        SECRET_FILE, upload_secret_rules!("For Azure only. Use a container SAS query, with or without the leading ?, not a URL. Do not combine with an account key or workload identity. Replace it and restart before it expires."), "AZURE_STORAGE_SAS_TOKEN";
    /// The tenant for Azure workload identity
    azure_tenant_id: Option<String>, Azure, "tenant", "", "example.onmicrosoft.com",
        "Dot-separated labels of 1–63 ASCII letters or digits, with internal hyphens allowed.",
        "For Azure with a client ID and token file, not an account key.", "AZURE_TENANT_ID";
    /// The client for Azure workload identity
    azure_client_id: Option<String>, Azure, "id", "", "not-a-real-client",
        "Client ID without surrounding whitespace or control characters.",
        "For Azure with a tenant ID and token file, not an account key.", "AZURE_CLIENT_ID";
    /// The renewable Azure federated token file
    azure_federated_token_file: Option<String>, Azure, "file", "", "/run/secrets/azure-token",
        TOKEN_FILE, path_rules!("For Azure with a tenant ID and client ID, not an account key."), "AZURE_FEDERATED_TOKEN_FILE";

    @environment
    /// Create moot's schemas in a new Postgres database on the first start only
    postgres_init;
    /// Claim an empty prefix for remote uploads on the first start only
    upload_init;
}

/// Not checked to its end: a name can lead somewhere only while moot binds it.
#[derive(PartialEq)]
pub struct Addr(pub String);
/// `https://chat.example.com`, without a slash at the end.
#[derive(PartialEq)]
pub struct Url(pub String);
/// In bytes.
#[derive(PartialEq)]
pub struct Size(pub u64);
/// In bytes, for all five files together.
#[derive(PartialEq)]
pub struct LogSize(pub u64);
#[derive(PartialEq)]
pub struct Issuer(pub String);
#[derive(PartialEq)]
pub struct Name(pub String);
#[derive(PartialEq)]
pub struct Text(pub String);
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Format {
    Text,
    Json,
}
/// `None`: nothing is slow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slow(pub Option<Duration>);
/// Not `Debug`.
#[derive(PartialEq)]
pub struct Secret(String);

impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl Value for String {
    fn read(text: &str) -> Result<Self, String> {
        Ok(text.into())
    }
}

impl<T: Value> Value for Option<T> {
    const SECRET: bool = T::SECRET;

    fn read(text: &str) -> Result<Self, String> {
        if text.is_empty() { Ok(None) } else { T::read(text).map(Some) }
    }
}

impl Value for Addr {
    fn read(text: &str) -> Result<Self, String> {
        let is_name = |host: &str| !host.is_empty() && !host.contains(|c: char| c == ':' || c.is_whitespace());
        let parts = text.rsplit_once(':').and_then(|(host, port)| Some((host, port.parse::<u16>().ok()?)));
        if let Some((ip, port)) = parts.and_then(|(host, port)| Some((host.parse::<Ipv6Addr>().ok()?, port))) {
            // `:::8484`: with the brackets everybody who reads it knows it.
            return Ok(Self(SocketAddr::from((ip, port)).to_string()));
        }
        // `fe80::1%en0:8484`: only the system knows the number of `en0`, so it stays as it is.
        let zone = parts.and_then(|(host, _)| host.split_once('%'));
        if zone.is_some_and(|(ip, zone)| ip.parse::<Ipv6Addr>().is_ok() && is_name(zone)) {
            return Ok(Self(text.into()));
        }
        match parts.is_some_and(|(host, _)| is_name(host)) || text.parse::<SocketAddr>().is_ok() {
            true => Ok(Self(text.into())),
            false => Err("write it like 127.0.0.1:8484".into()),
        }
    }
}

impl Value for PathBuf {
    fn read(text: &str) -> Result<Self, String> {
        Ok(text.into())
    }
}

impl Value for Url {
    fn read(text: &str) -> Result<Self, String> {
        public_url(text).map(Self)
    }
}

impl Value for Size {
    fn read(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let times = match text[digits.len()..].to_ascii_uppercase().as_str() {
            "" => 1,
            "KB" => 1_000,
            "MB" => 1_000_000,
            "GB" => 1_000_000_000,
            _ => 0,
        };
        let size = digits.trim_end().parse::<u64>().ok().and_then(|n| n.checked_mul(times)).filter(|n| *n > 0);
        size.map(Self).ok_or_else(|| "write it like 50MB, 2GB, or as a number of bytes".into())
    }
}

impl Value for LogSize {
    fn read(text: &str) -> Result<Self, String> {
        match Size::read(text) {
            Ok(Size(bytes @ 5_000_000..=100_000_000_000)) => Ok(Self(bytes)),
            _ => Err("write a size from 5MB to 100GB".into()),
        }
    }
}

impl Value for Issuer {
    fn read(text: &str) -> Result<Self, String> {
        provider::issuer(text).map(|_| Self(text.into()))
    }
}

impl Value for Name {
    fn read(text: &str) -> Result<Self, String> {
        provider::name(text).map(Self)
    }
}

impl Value for Text {
    fn read(text: &str) -> Result<Self, String> {
        match text.trim().is_empty() || text.contains(char::is_control) {
            true => Err("write it on one line".into()),
            false => Ok(Self(text.into())),
        }
    }
}

impl Value for Levels {
    fn read(text: &str) -> Result<Self, String> {
        Self::read(text)
    }
}

impl Value for Format {
    fn read(text: &str) -> Result<Self, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "text" => Ok(Self::Text),
            "json" => Ok(Self::Json),
            _ => Err("write text or json".into()),
        }
    }
}

impl Value for Slow {
    fn read(text: &str) -> Result<Self, String> {
        let text = text.trim().to_ascii_lowercase();
        if text == "off" {
            return Ok(Self(None));
        }
        let digits = text.trim_end_matches(|c: char| c.is_ascii_alphabetic());
        let times = match &text[digits.len()..] {
            "ms" => 1,
            "s" => 1000,
            _ => 0,
        };
        let ms = digits.trim_end().parse::<u64>().ok().and_then(|n| n.checked_mul(times)).filter(|ms| *ms > 0);
        let ms = ms.ok_or("write it like 200ms or 2s, or off")?;
        Ok(Self(Some(Duration::from_millis(ms))))
    }
}

impl Value for Secret {
    const SECRET: bool = true;

    fn read(text: &str) -> Result<Self, String> {
        Text::read(text).map(|text| Self(text.0)).map_err(|_| "the secret has to be one line".into())
    }
}

/// `https://chat.example.com`, without a path: moot is a site of its own.
pub fn public_url(text: &str) -> Result<String, String> {
    let wrong = || "write it like https://chat.example.com".to_string();
    let uri: Uri = text.parse().map_err(|_| wrong())?;
    match (uri.scheme_str(), uri.authority(), uri.path(), uri.query()) {
        (Some(scheme @ ("http" | "https")), Some(host), "/", None) if !host.as_str().contains('@') => {
            Ok(format!("{scheme}://{host}"))
        }
        _ => Err(wrong()),
    }
}

/// What makes a login provider: all of them or none.
fn of_the_provider() -> impl Iterator<Item = &'static Setting> {
    ALL.iter().filter(|setting| setting.scope == Scope::Login)
}

impl Config {
    pub fn provider(&self) -> Result<Option<Provider>, String> {
        let all = (&self.oidc_issuer, &self.oidc_client_id, &self.oidc_client_secret, &self.oidc_name);
        let (Some(issuer), Some(id), Some(secret), Some(name)) = all else { return Ok(None) };
        Provider::new(&issuer.0, &id.0, secret.expose(), &name.0).map(Some)
    }
}

/// What a file says: by the name of the setting its text, and the line.
pub type Lines = BTreeMap<&'static str, (String, usize)>;

/// The most bytes in a file.
pub const LONGEST: usize = 64 * 1024;
/// A text that was never meant for moot has a mistake on each line.
const MOST_MISTAKES: usize = 20;

/// What a `config.toml` says, or all that is wrong with it, each with its line in front.
pub fn parse(bytes: &[u8]) -> Result<Lines, Vec<String>> {
    if bytes.len() > LONGEST {
        return Err(vec![": it is larger than 64 KB, so this is no file with the settings of moot".into()]);
    }
    let text = str::from_utf8(bytes).map_err(|_| vec![": this is no text that moot can read (UTF-8)".to_string()])?;
    let line = |at: usize| 1 + bytes[..at.min(bytes.len())].iter().filter(|byte| **byte == b'\n').count();
    let (table, broken) = DeTable::parse_recoverable(text);
    let mut wrong: BTreeMap<usize, String> = BTreeMap::new();
    for e in &broken {
        let why = match e.message() {
            "duplicate key" => "this setting is there twice".into(),
            why => format!("this is no TOML: {}. A line looks like this: addr = \"127.0.0.1:8484\"", safe(why)),
        };
        wrong.entry(line(e.span().map_or(0, |span| span.start))).or_insert(why);
    }
    let mut found = Lines::new();
    for (key, value) in table.into_inner() {
        let at = line(key.span().start);
        // What the reader made of a broken line is not what somebody wrote there.
        if wrong.contains_key(&at) {
            continue;
        }
        match one(key.get_ref(), value.get_ref()) {
            Ok((name, text)) => drop(found.insert(name, (text, at))),
            Err(why) => drop(wrong.insert(at, why)),
        }
    }
    if wrong.is_empty() {
        return Ok(found);
    }
    let more = wrong.len().saturating_sub(MOST_MISTAKES);
    let mut all: Vec<_> =
        wrong.into_iter().take(MOST_MISTAKES).map(|(at, why)| format!(", line {at}: {why}")).collect();
    all.extend((more > 0).then(|| format!(": and {more} more lines are wrong")));
    Err(all)
}

/// One line: the name of the setting, and its text.
fn one(key: &str, value: &DeValue<'_>) -> Result<(&'static str, String), String> {
    let shown = safe(key);
    if matches!(value, DeValue::Table(_)) {
        return Err(format!("moot has no section \"{shown}\". {}", like(key)));
    }
    let Some(setting) = ALL.iter().find(|setting| setting.key() == key) else {
        return Err(match ALL.iter().find(|setting| setting.secret && setting.name == key) {
            Some(setting) => format!(
                "no secret stands in this file. Write it into a file of its own, and the path of that one here: {}",
                setting.key()
            ),
            None => format!("\"{shown}\" is no setting. {}", like(key)),
        });
    };
    let text = match value {
        DeValue::String(text) => text.to_string(),
        DeValue::Integer(number) if number.radix() == 10 => number.as_str().to_string(),
        _ => return Err(format!("{key}: write the value in quotes")),
    };
    if text.trim().is_empty() {
        return Err(format!("{key} is empty. Remove the line, or write something"));
    }
    if setting.is_path() && !text.starts_with('/') && !text.starts_with("~/") {
        return Err(format!("{key}: write the whole path, from / or ~/ on"));
    }
    // That of a secret is the path of it.
    if !setting.secret {
        setting.validate(&text).map_err(|why| format!("{key}: {why}"))?;
    }
    Ok((setting.name, text))
}

/// The name that somebody may have meant, or all that there are.
fn like(name: &str) -> String {
    let key = bare(name);
    if let Some(setting) = ENV_ONLY.iter().find(|setting| setting.name == key) {
        return format!("On first start, use moot serve --{} or set {}=1.", setting.option(), setting.variable());
    }
    let all: Vec<_> = ALL.iter().map(Setting::key).collect();
    match near(name, &all).or_else(|| akin(name, &all)) {
        Some(key) => format!("Did you mean {key}?"),
        None => format!("There are {}", all.join(", ")),
    }
}

/// The variable that this one may be a typing mistake of.
pub fn like_variable(name: &str) -> Option<String> {
    let all: Vec<_> =
        variables().map(|name| name.trim_start_matches("MOOT_").to_lowercase()).chain(["config".into()]).collect();
    near(name, &all).map(|key| variable_name(key))
}

fn bare(name: &str) -> String {
    let plain = name.to_lowercase().replace('-', "_");
    short(plain.strip_prefix("moot_").unwrap_or(&plain)).into()
}

/// Without what four of them share: else those look alike for these letters alone, and `oidc_secret` is nearest to `oidc_issuer`.
fn short(key: &str) -> &str {
    key.strip_prefix("oidc_").unwrap_or(key)
}

/// One typing mistake or two. For a variable this alone counts: Kubernetes sets `MOOT_PORT_8484_TCP_ADDR`.
fn near<'a>(name: &str, all: &'a [String]) -> Option<&'a String> {
    let name = bare(name);
    let (far, key) = all.iter().map(|key| (strsim::damerau_levenshtein(&name, short(key)), key)).min()?;
    (far * 3 <= short(key).len().max(3)).then_some(key)
}

/// One is a part of the other, or they begin alike: `log_level`, `upload`, `adress`.
fn akin<'a>(name: &str, all: &'a [String]) -> Option<&'a String> {
    let name = bare(name);
    if name.len() < 2 {
        return None;
    }
    let inside = all.iter().filter(|key| name.contains(short(key))).max_by_key(|key| key.len());
    let around = || all.iter().filter(|key| short(key).contains(&name)).min_by_key(|key| key.len());
    let alike = || {
        let all = all.iter().map(|key| (strsim::jaro_winkler(&name, key), key)).filter(|(alike, _)| *alike >= 0.8);
        all.max_by(|(a, _), (b, _)| a.total_cmp(b)).map(|(_, key)| key)
    };
    inside.or_else(around).or_else(alike)
}

/// Empty variables count as unset except where that could silently select another file or store.
pub fn variable(env: &dyn Fn(&str) -> Option<OsString>, name: &str) -> Result<Option<String>, String> {
    let Some(text) = env(name) else { return Ok(None) };
    let text = text.into_string().map_err(|_| format!("{name} is no text that moot can read (UTF-8)."))?;
    if !text.trim().is_empty() {
        return Ok(Some(text));
    }
    let setting = ALL.iter().find(|setting| {
        setting.scope.blank_is_error() && (setting.alias() == Some(name) || setting.variables().any(|var| var == name))
    });
    if name == "MOOT_CONFIG" || setting.is_some_and(|setting| setting.scope == Scope::Data) {
        return Err(format!(
            "{name} is there and empty. Write a path in it, or run moot without it: env -u {name} moot …"
        ));
    }
    if setting.is_some() || ENV_ONLY.iter().any(|setting| setting.variable() == name) {
        return Err(format!("{name} is there and empty."));
    }
    Ok(None)
}

/// Where a value came from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    Option,
    /// The name of the variable.
    Variable(String),
    /// Of the file.
    Line(usize),
    Default,
}

/// By the name of the setting, what somebody can see of it: the text, and where it came from. That of a secret is its path, and
/// empty when it came without one.
pub type Shown = BTreeMap<&'static str, (String, Source)>;

/// A selected secret must be readable, even for offline inspection.
pub type Opened = Result<Option<String>, String>;

/// Everything that can say something, beside the file.
pub struct Sources<'a> {
    pub typed: &'a dyn Fn(&Setting) -> Option<String>,
    pub env: &'a dyn Fn(&str) -> Option<OsString>,
    /// Whether the command needs it. What is wrong with another one is not its business.
    pub wants: &'a dyn Fn(&Setting) -> bool,
    /// The whole path, also of one behind `~/` when it stands in the file.
    pub whole: &'a dyn Fn(&str, bool) -> Result<String, String>,
    /// What stands in this file with a secret. The second: whether a line of `config.toml` names it.
    pub open: &'a dyn Fn(&str, bool) -> Opened,
}

/// Option, variable, file, default. Or all that is wrong with the first two.
pub fn choose(lines: &Lines, from: &Sources<'_>) -> Result<(Config, Shown), Vec<String>> {
    let (mut texts, mut shown, mut wrong) = (BTreeMap::new(), Shown::new(), Vec::new());
    // Resolve the selector before consulting any provider aliases, independent of table order.
    let (selectors, rest) = ALL.iter().partition::<Vec<_>, _>(|setting| setting.name == "uploads");
    for setting in selectors.into_iter().chain(rest).filter(|setting| (from.wants)(setting)) {
        let uploads = shown.get("uploads").map(|(value, _)| value.as_str());
        match pick(setting, lines, from, uploads) {
            Ok((text, seen)) => {
                texts.extend(text.map(|text| (setting.name, text)));
                shown.insert(setting.name, seen);
            }
            Err(why) => wrong.push(why),
        }
    }
    if wrong.is_empty() {
        let is_set = |setting: &&Setting| shown.get(setting.name).is_some_and(|(_, from)| *from != Source::Default);
        let (set, missing): (Vec<_>, Vec<_>) = of_the_provider().partition(is_set);
        if !set.is_empty() && !missing.is_empty() {
            let names = |all: &[&Setting]| list(&all.iter().map(|setting| setting.key()).collect::<Vec<_>>());
            let all = names(&of_the_provider().collect::<Vec<_>>());
            wrong.push(format!("A login provider needs {all}. Not set: {}.", names(&missing)));
        }
    }
    if !wrong.is_empty() {
        return Err(wrong);
    }
    Ok((Config::read(&texts).map_err(|why| vec![why])?, shown))
}

/// The variables that count while a line of the file says something else: of each its name, the key and the line.
pub fn beaten(
    lines: &Lines,
    shown: &Shown,
    whole: impl Fn(&str, bool) -> Result<String, String>,
) -> Vec<(String, String, usize)> {
    let one = |setting: &Setting| {
        let (Some((text, Source::Variable(name))), Some((there, line))) =
            (shown.get(setting.name), lines.get(setting.name))
        else {
            return None;
        };
        let path = setting.is_path().then(|| whole(there, true).ok()).flatten();
        (!(setting.same)(text, path.as_ref().unwrap_or(there))).then(|| (name.clone(), setting.key(), *line))
    };
    ALL.iter().filter_map(one).collect()
}

/// Equal canonical and provider values count once, under the canonical name.
fn environment(
    setting: &Setting,
    env: &dyn Fn(&str) -> Option<OsString>,
    uploads: Option<&str>,
) -> Result<Option<(String, String)>, String> {
    let alias = match (setting.scope, uploads) {
        (Scope::S3, Some("s3")) | (Scope::Azure, Some("azure")) => setting.alias(),
        _ => None,
    };
    let name = variable_name(setting.name);
    let value = variable(env, &name)?;
    let alias = match alias {
        Some(alias) => variable(env, alias)?.map(|value| (value, alias)),
        None => None,
    };
    let chosen = match (value, alias) {
        (Some(value), Some((other, alias))) if value != other => {
            return Err(format!("{name} and {alias} disagree. Take one away."));
        }
        (Some(value), _) => Some((value, name)),
        (_, Some((value, alias))) => Some((value, alias.into())),
        _ => None,
    };
    if setting.secret {
        let file = setting.variable();
        if let Some(path) = variable(env, &file)? {
            if let Some((_, name)) = chosen {
                return Err(format!("{file} and {name} are both set. Take one away."));
            }
            return Ok(Some((path, file)));
        }
    }
    Ok(chosen)
}

/// The text of one setting, and what somebody can see of it.
fn pick(
    setting: &Setting,
    lines: &Lines,
    from: &Sources<'_>,
    uploads: Option<&str>,
) -> Result<(Option<String>, (String, Source)), String> {
    let (text, source) = if let Some(text) = (from.typed)(setting) {
        if text.trim().is_empty() {
            return Err(format!("--{} is empty.", setting.option()));
        }
        (text, Source::Option)
    } else if let Some((text, name)) = environment(setting, from.env, uploads)? {
        if setting.secret && name != setting.variable() {
            setting.validate(&text).map_err(|why| format!("{name}: {why}"))?;
            return Ok((Some(text), (String::new(), Source::Variable(name))));
        }
        (text, Source::Variable(name))
    } else if let Some((text, line)) = lines.get(setting.name) {
        (text.clone(), Source::Line(*line))
    } else {
        return Ok((None, (setting.default.into(), Source::Default)));
    };
    let name = match &source {
        Source::Option => format!("--{}", setting.option()),
        Source::Variable(name) => name.clone(),
        Source::Line(_) | Source::Default => setting.key(),
    };
    let failed = |why: String| format!("{name}: {why}");
    let is_line = matches!(source, Source::Line(_));
    if !setting.secret {
        setting.validate(&text).map_err(failed)?;
    }
    let whole = if setting.is_path() { (from.whole)(&text, is_line).map_err(failed)? } else { text.clone() };
    let seen = if is_line { text } else { whole.clone() };
    let value = if setting.secret {
        let value = (from.open)(&whole, is_line)
            .map_err(failed)?
            .filter(|text| !text.is_empty())
            .ok_or_else(|| format!("{name}: a readable, nonempty secret file is required"))?;
        setting.validate(&value).map_err(failed)?;
        value
    } else {
        whole
    };
    Ok((Some(value), (seen, source)))
}

/// `a, b and c`.
pub fn list(names: &[String]) -> String {
    match names {
        [all @ .., last] if !all.is_empty() => format!("{} and {last}", all.join(", ")),
        _ => names.concat(),
    }
}

/// What a terminal would obey, or nobody would see, as TOML writes it.
fn safe(text: &str) -> String {
    let one = |c: char| match c {
        c if (c.is_control() || unseen(c)) && c as u32 > 0xffff => format!("\\U{:08X}", c as u32),
        c if c.is_control() || unseen(c) => format!("\\u{:04X}", c as u32),
        c => c.into(),
    };
    text.chars().map(one).collect()
}

/// A text of TOML.
fn quoted(text: &str) -> String {
    format!("\"{}\"", safe(&text.replace('\\', "\\\\").replace('"', "\\\"")))
}

/// What `moot config` prints. Direct secrets are named, never exported. `data`: the folder that counts.
pub fn print(shown: &Shown, data: &Path) -> String {
    let mut out = String::new();
    let mut required = Vec::new();
    for setting in ENV_ONLY {
        if let Some((_, Source::Variable(name))) = shown.get(setting.name) {
            out.push_str(&format!("# {name}, not shown\n"));
        }
    }
    for setting in ALL {
        let Some((text, source)) = shown.get(setting.name) else { continue };
        let key = setting.key();
        let is_data = setting.name == "data";
        let line = match source {
            Source::Default if is_data => format!("# {key} = {}", quoted(&data.to_string_lossy())),
            _ if text.is_empty() => format!("# {key}"),
            Source::Default => format!("# {key} = {}", quoted(text)),
            _ => format!("{key} = {}", quoted(text)),
        };
        let from = match source {
            Source::Default if text.is_empty() && !is_data => "not set".into(),
            Source::Default => "default".into(),
            Source::Variable(name) if setting.secret && text.is_empty() => {
                required.push(name.as_str());
                format!("{name}, not shown")
            }
            Source::Variable(name) => name.clone(),
            Source::Option => format!("--{}", setting.option()),
            Source::Line(number) => format!("line {number}"),
        };
        out.push_str(&format!("{line:<48} # {from}\n"));
    }
    if !required.is_empty() {
        out.push_str(&format!("# Required environment: {}\n", required.join(", ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::unix::ffi::OsStringExt;

    use super::*;

    const SECRET: &str = "not-a-real-secret";

    /// What each form says, each by the name that it has there.
    #[derive(Default, Clone)]
    struct Says {
        typed: Vec<(String, String)>,
        env: Vec<(String, OsString)>,
        file: String,
    }

    type Chosen = Result<(Config, Shown), Vec<String>>;

    impl Says {
        fn typed(mut self, setting: &Setting, text: &str) -> Self {
            self.typed.push((setting.option(), text.into()));
            self
        }

        fn env(mut self, name: &str, text: impl Into<OsString>) -> Self {
            self.env.push((name.into(), text.into()));
            self
        }

        fn line(mut self, setting: &Setting, text: &str) -> Self {
            self.file.push_str(&format!("{} = {}\n", setting.key(), quoted(text)));
            self
        }

        /// As it is in the end: `/w` is the working folder, and `/home` that of the person.
        fn choose(&self) -> Chosen {
            self.choose_when(|_| true)
        }

        fn choose_when(&self, wants: impl Fn(&Setting) -> bool) -> Chosen {
            self.open(wants, |_, _| Ok(Some(SECRET.into())))
        }

        fn open(&self, wants: impl Fn(&Setting) -> bool, open: impl Fn(&str, bool) -> Opened) -> Chosen {
            let lines = parse(self.file.as_bytes())?;
            let typed = |setting: &Setting| {
                self.typed.iter().find(|(name, _)| *name == setting.option()).map(|(_, text)| text.clone())
            };
            let whole = |text: &str, in_file: bool| match text.strip_prefix("~/").filter(|_| in_file) {
                Some(rest) => Ok(format!("/home/{rest}")),
                None => Ok(Path::new("/w").join(text).to_str().unwrap().into()),
            };
            let from = Sources {
                typed: &typed,
                env: &|name| self.env.iter().find(|(one, _)| one == name).map(|(_, text)| text.clone()),
                wants: &wants,
                whole: &whole,
                open: &open,
            };
            choose(&lines, &from)
        }

        fn shown(&self) -> Shown {
            self.choose().map(|(_, shown)| shown).unwrap_or_else(|wrong| panic!("{wrong:?}"))
        }

        fn wrong(&self) -> Vec<String> {
            self.choose().err().unwrap()
        }

        /// The rest of the login provider, which one of them needs.
        fn with_the_rest(mut self, setting: &Setting) -> Self {
            if setting.scope == Scope::Login {
                for other in of_the_provider().filter(|other| other.name != setting.name) {
                    self = self.line(other, other.example);
                }
            }
            self
        }
    }

    fn setting(key: &str) -> &'static Setting {
        ALL.iter().find(|setting| setting.key() == key).unwrap()
    }

    /// All that is wrong, as somebody reads it.
    fn mistakes(text: &str) -> Vec<String> {
        parse(text.as_bytes()).err().unwrap_or_default()
    }

    #[test]
    fn each_setting_in_all_three_forms_and_in_their_order() {
        for one in ALL {
            // Each with another text, so that it is really this one that counts.
            let texts = match one.form {
                "host:port" => ["127.0.0.1:1", "127.0.0.1:2", "127.0.0.1:3"],
                "size" => ["5MB", "10MB", "100GB"],
                "folder" | "file" => ["/a", "/b", "/c"],
                "url" => ["https://a.example", "https://b.example", "https://c.example"],
                "level" => ["error", "warn", "debug"],
                "text|json" => ["json", "text", "json"],
                "sqlite|postgres" => ["postgres", "sqlite", "postgres"],
                "local|s3|azure" => ["local", "s3", "azure"],
                "region" => ["us-east-1", "eu-west-1", "eu-west-2"],
                "bucket" | "account" | "container" => ["aaa", "bbb", "ccc"],
                "time" => ["200ms", "2s", "off"],
                _ => ["a", "b", "c"],
            };
            let [typed, variable, line] = texts;
            let base = Says::default().with_the_rest(one);
            let config = |says: Says| says.choose().unwrap().0;
            let resolved = config(base.clone().line(one, line));
            assert!(resolved == config(base.clone().typed(one, line)), "--{}", one.option());
            assert!(resolved == config(base.env(&one.variable(), line)), "{}", one.variable());
            let from = |says: Says| says.with_the_rest(one).shown()[one.name].clone();
            let file = Says::default().line(one, line);
            assert_eq!(from(file.clone()), (line.into(), Source::Line(1)));
            let env = file.env(&one.variable(), variable);
            assert_eq!(from(env.clone()), (variable.into(), Source::Variable(one.variable())));
            assert_eq!(from(env.typed(one, typed)), (typed.into(), Source::Option));
            assert_eq!(Says::default().shown()[one.name], (one.default.into(), Source::Default));
        }
    }

    #[test]
    fn only_the_winning_upload_provider_contributes_aliases() {
        let uploads = setting("uploads");
        for one in ALL {
            let Some(alias) = one.alias() else { continue };
            let (backend, other) = if alias.starts_with("AWS_") { ("s3", "azure") } else { ("azure", "s3") };
            let name = one.direct().unwrap_or_else(|| one.variable());
            let value = if one.secret { SECRET } else { one.example };
            let from = Says::default().line(uploads, other).env("MOOT_UPLOADS", backend);
            let only = from.clone().env(alias, value);
            let (config, shown) = only.choose().unwrap();
            assert_eq!(shown[one.name].1, Source::Variable(alias.into()));
            assert_eq!(shown[one.name].0, if one.secret { "" } else { value });
            assert!(!print(&shown, Path::new("/d")).contains(SECRET));
            let (equal, shown) = only.clone().env(&name, value).choose().unwrap();
            assert!(config == equal, "{alias}");
            assert_eq!(shown[one.name].1, Source::Variable(name.clone()));
            let mixed = only.clone().env(&name, "another");
            let why = mixed.wrong().concat();
            assert!(why.contains(alias) && why.contains(&name) && !why.contains(value), "{why}");
            assert_eq!(mixed.typed(one, one.example).shown()[one.name].1, Source::Option);
            if one.secret {
                let clash = only.env(&one.variable(), value).wrong().concat();
                assert!(clash.contains(alias) && !clash.contains(SECRET), "{clash}");
            }
            for broken in [OsString::new(), OsString::from_vec(vec![0xff])] {
                let bad = from.clone().env(alias, broken);
                assert!(bad.wrong().concat().contains(alias));
                let ignored = bad.typed(uploads, other);
                assert_eq!(ignored.shown()[one.name].1, Source::Default);
                // An explicit moot setting still reaches the adapter, which rejects the combination.
                assert_eq!(ignored.env(&name, value).shown()[one.name].1, Source::Variable(name.clone()));
            }
        }
    }

    #[test]
    fn only_the_selected_secret_file_is_opened() {
        for one in ALL.iter().filter(|one| one.secret) {
            let name = one.direct().unwrap();
            let file = Says::default().with_the_rest(one).line(one, "/missing");
            assert!(file.open(|_| true, |_, _| Ok(None)).is_err());
            let env = file.clone().env(&name, SECRET);
            let (_, shown) = env.open(|_| true, |_, _| panic!("losing secret")).unwrap();
            assert_eq!(shown[one.name], (String::new(), Source::Variable(name.clone())));
            let printed = print(&shown, Path::new("/d"));
            assert!(printed.contains(&format!("# Required environment: {name}\n")) && !printed.contains(SECRET));
            let conflict = env.env(&one.variable(), SECRET);
            let why = conflict.wrong().concat();
            assert!(why.contains(&one.variable()) && why.contains(&name) && !why.contains(SECRET));
            let typed = conflict.typed(one, "/selected");
            let (_, shown) = typed
                .open(
                    |_| true,
                    |path, in_file| {
                        assert_eq!((path, in_file), ("/selected", false));
                        Ok(Some(SECRET.into()))
                    },
                )
                .unwrap();
            assert_eq!(shown[one.name], ("/selected".into(), Source::Option));
            assert!(!print(&shown, Path::new("/d")).contains("# Required environment:"));
            let why = file.env(&name, format!("{SECRET}\n")).wrong().concat();
            assert!(why.contains(&name) && !why.contains(SECRET));
            let why = mistakes(&format!("{} = {}", one.name, quoted(SECRET))).concat();
            assert!(why.contains(&one.key()) && !why.contains(SECRET));
        }
    }

    #[test]
    fn links_and_demo_do_not_read_unrelated_credentials() {
        let inherited = Says::default()
            .env("MOOT_DATABASE", "postgres")
            .env("MOOT_POSTGRES_URL", SECRET)
            .env("MOOT_OIDC_CLIENT_SECRET_FILE", "/missing")
            .env("MOOT_UPLOADS", "s3")
            .env("AWS_REGION", "")
            .env("MOOT_S3_ACCESS_KEY_ID_FILE", "/missing");
        let never = |_: &str, _: bool| panic!("unused secret");
        let (demo, _) = inherited.open(Setting::demo, never).unwrap();
        assert_eq!((demo.database.as_str(), demo.uploads.as_str()), ("sqlite", "local"));
        assert!(demo.postgres_url.is_none() && demo.oidc_client_secret.is_none());
        let (link, _) = inherited.typed(setting("data"), "/data").open(Setting::link, never).unwrap();
        assert_eq!((link.database.as_str(), link.uploads.as_str()), ("postgres", "local"));
        assert_eq!(link.postgres_url.unwrap().expose(), SECRET);
        assert!(link.oidc_client_secret.is_none());
        let token = Says::default()
            .line(setting("s3_web_identity_token_file"), "~/token")
            .env("MOOT_AZURE_FEDERATED_TOKEN_FILE", "token");
        let (config, _) = token.open(|_| true, never).unwrap();
        assert_eq!(config.s3_web_identity_token_file.as_deref(), Some("/home/token"));
        assert_eq!(config.azure_federated_token_file.as_deref(), Some("/w/token"));
    }

    #[test]
    fn an_override_never_hides_an_invalid_file_value() {
        for one in ALL.iter().filter(|one| one.storage()) {
            let bad = if one.is_path() { "relative" } else { "bad\nvalue" };
            let from = Says::default().line(one, bad).typed(one, one.example);
            assert!(from.wrong().concat().contains(&format!("line 1: {}", one.key())));
            if !one.is_path() {
                assert!(Says::default().typed(one, bad).wrong().concat().contains(&one.option()));
                assert!(Says::default().env(&one.variable(), bad).wrong().concat().contains(&one.variable()));
            }
        }
    }

    #[test]
    fn what_counts_when_nobody_says_anything() {
        let (config, _) = Says::default().choose().ok().unwrap();
        assert_eq!((config.addr.0.as_str(), config.max_upload.0), ("127.0.0.1:8484", 50_000_000));
        assert_eq!(config.max_upload.0, crate::Settings::default().max_upload);
        assert_eq!((config.log, config.log_format), (Levels::default(), Format::Text));
        assert_eq!(config.log_slow.0, crate::log::Settings::default().slow);
        assert_eq!(config.log_size.0, 50_000_000);
        assert_eq!((config.database.as_str(), config.uploads.as_str()), ("sqlite", "local"));
        assert!(config.log_file.is_none());
        assert!(config.metrics.is_none());
        assert!(config.data.is_none() && config.url.is_none() && config.provider().is_ok_and(|one| one.is_none()));
    }

    #[test]
    fn a_variable_that_beats_a_line() {
        let whole = |text: &str, _: bool| Ok(text.replace("~", "/home"));
        for (key, line, env, is_said) in [
            ("metrics", "127.0.0.1:9464", "[::1]:9464", true),
            ("url", "https://a.example/", "https://a.example", false),
            ("url", "https://a.example", "https://b.example", true),
            ("max_upload", "50MB", "50000000", false),
            ("max_upload", "50MB", "50000001", true),
            ("data", "~/moot", "/home/moot/", false),
            ("data", "~/moot", "/data", true),
            ("log_file", "~/moot.log", "/home/moot.log", false),
            ("log_file", "~/moot.log", "/var/log/moot/moot.log", true),
            ("log_size", "50MB", "50000000", false),
            ("oidc_client_secret_file", "~/s", "/home/s", false),
            ("oidc_client_secret_file", "~/s", "/s", true),
        ] {
            let one = setting(key);
            let says = Says::default().line(one, line).with_the_rest(one).env(&one.variable(), env);
            let lines = parse(says.file.as_bytes()).unwrap();
            let told = vec![(one.variable(), key.to_string(), 1)];
            assert_eq!(beaten(&lines, &says.shown(), whole), if is_said { told } else { vec![] }, "{key} {env}");
            // Whoever types it knows.
            assert_eq!(beaten(&lines, &says.typed(one, env).shown(), whole), [], "{key} {env}");
        }
        // The secret itself beats the path of it, and nobody can say that they are the same.
        let file = setting("oidc_client_secret_file");
        let direct = Says::default().line(file, "/s").with_the_rest(file).env("MOOT_OIDC_CLIENT_SECRET", SECRET);
        let lines = parse(direct.file.as_bytes()).unwrap();
        assert_eq!(beaten(&lines, &direct.shown(), whole), [("MOOT_OIDC_CLIENT_SECRET".into(), file.key(), 1)]);
    }

    /// It worked in 0.7.0. With the brackets a link to this machine says `localhost`.
    #[test]
    fn an_ipv6_address_without_brackets() {
        for (text, is) in [
            (":::8484", "[::]:8484"),
            ("::1:80", "[::1]:80"),
            ("[::1]:80", "[::1]:80"),
            ("fe80::1%lo0:80", "fe80::1%lo0:80"),
        ] {
            let (config, shown) = Says::default().env("MOOT_ADDR", text).choose().ok().unwrap();
            assert_eq!((config.addr.0.as_str(), shown["addr"].0.as_str()), (is, text));
        }
    }

    #[test]
    fn each_wrong_value_in_each_form() {
        for (key, texts, why) in [
            (
                "addr",
                &[
                    "8484",
                    "127.0.0.1",
                    ":80",
                    "127.0.0.1:x",
                    "127.0.0.1:99999",
                    "::1",
                    ":::x",
                    "a b:80",
                    "fe80::1%:80",
                    "a:b%lo0:80",
                ][..],
                "write it like 127.0.0.1:8484",
            ),
            (
                "url",
                &["chat.example.com", "ftp://a", "https://a/moot", "https://a@b", "https://", "https://a?b"],
                "write it like https://chat.example.com",
            ),
            (
                "max_upload",
                &["0", "-1", "1TB", "1.5GB", "MB", "0x10", "50 000", "99999999999GB", "18446744073709551616"],
                "write it like 50MB, 2GB, or as a number of bytes",
            ),
            (
                "oidc_issuer",
                &["id.example.com", "http://id.example.com", "ftp://localhost"],
                "write it like https://id.example.com",
            ),
            ("metrics", &["9464", "127.0.0.1", "127.0.0.1:x", "::1"], "write it like 127.0.0.1:8484"),
            ("oidc_client_id", &["a\nb", "\u{1b}"], "write it on one line"),
            ("log", &["loud", "info,push=loud"], "\"loud\" is no level. Write error, warn, info or debug"),
            (
                "log",
                &["pish=debug", "warn, pish = debug,push=info"],
                "\"pish\" is no part. There are server, http, auth, db, files, stream, push, hook, app, action",
            ),
            ("log", &[",", "info,", "info,,push=debug"], "\"\" is no level. Write error, warn, info or debug"),
            // What a terminal would obey does not come back to it.
            ("log", &["\u{1b}[2J\u{202e}"], "\"\\u{1b}[2J\\u{202e}\" is no level. Write error, warn, info or debug"),
            ("log_format", &["yaml", "text json"], "write text or json"),
            (
                "log_size",
                &["0", "4MB", "4999999", "100000000001", "101GB", "1TB", "99999999999GB"],
                "write a size from 5MB to 100GB",
            ),
            (
                "log_slow",
                &["1", "0s", "1m", "-1s", "never", "1.5s", "18446744073709552s", "18446744073709551616ms"],
                "write it like 200ms or 2s, or off",
            ),
            ("oidc_name", &["a\nb", "ééééééééééééééééééééééééééééééééééééééééé"], "use 1 to 40 characters"),
        ] {
            let one = setting(key);
            for text in texts {
                let of = |says: Says| says.with_the_rest(one).wrong();
                assert_eq!(of(Says::default().typed(one, text)), [format!("--{}: {why}", one.option())], "{text:?}");
                let env = Says::default().env(&one.variable(), *text);
                assert_eq!(of(env), [format!("{}: {why}", one.variable())], "{text:?}");
                let file = format!("{key} = {}", quoted(text));
                assert_eq!(mistakes(&file), [format!(", line 1: {key}: {why}")], "{text:?}");
            }
        }
        // All of them at once, and not one after the other.
        let both = Says::default().env("MOOT_ADDR", "x").typed(setting("url"), "y").wrong();
        assert_eq!(both.len(), 2, "{both:?}");
        // What a command does not need is not its business.
        assert!(Says::default().env("MOOT_ADDR", "x").choose_when(|one| one.name == "data").is_ok());
    }

    #[test]
    fn good_values() {
        for (text, ms) in
            [("1ms", Some(1)), ("2 S", Some(2000)), ("18446744073709551615ms", Some(u64::MAX)), ("Off", None)]
        {
            assert_eq!(Slow::read(text).ok().unwrap().0, ms.map(Duration::from_millis), "{text}");
        }
        for (text, size) in [
            ("100mb", 100_000_000),
            ("1 GB", 1_000_000_000),
            ("5Kb", 5_000),
            ("1", 1),
            ("18446744073709551615", u64::MAX),
        ] {
            assert_eq!(Size::read(text).ok().unwrap().0, size, "{text}");
        }
        for (text, size) in [("5mb", 5_000_000), ("5000001", 5_000_001), ("100 GB", 100_000_000_000)] {
            assert_eq!(LogSize::read(text).unwrap().0, size, "{text}");
        }
        for addr in ["0.0.0.0:80", "[::1]:80", "localhost:0", "127.0.0.1:0", "chat.example.com:8484"] {
            assert!(Addr::read(addr).is_ok(), "{addr}");
            for key in ["addr", "metrics"] {
                let lines = parse(format!("{key} = \"{addr}\"").as_bytes()).unwrap();
                assert_eq!(lines[key].0, addr);
            }
        }
        assert_eq!(public_url("https://chat.example.com/").unwrap(), "https://chat.example.com");
        assert!(["JSON", " json "].iter().all(|text| Format::read(text) == Ok(Format::Json)));
        // The word alone is for all others, wherever it stands.
        let same = ["warn,push=debug", " push = DEBUG , Warn", "push=debug,warn"].map(Levels::read);
        assert!(same.iter().all(|one| *one == same[0] && one.is_ok()) && same[0] != Levels::read("warn"));
        assert_eq!(parse(b"max_upload = 1000000").unwrap()["max_upload"].0, "1000000");
        // Only in the file ~/ is the home folder: a shell has put it in its place already.
        let data = setting("data");
        let folder = |says: Says| says.choose().ok().unwrap().0.data.unwrap();
        assert_eq!(folder(Says::default().line(data, "~/moot")), Path::new("/home/moot"));
        assert_eq!(folder(Says::default().typed(data, "moot")), Path::new("/w/moot"));
        assert_eq!(folder(Says::default().env("MOOT_DATA", "~/moot")), Path::new("/w/~/moot"));
    }

    #[test]
    fn empty_and_broken_variables() {
        for name in ALL.iter().flat_map(Setting::variables) {
            for text in ["", " \t"] {
                let says = Says::default().env(&name, text);
                if ALL.iter().any(|one| one.storage() && one.variables().any(|variable| variable == name)) {
                    assert_eq!(says.wrong(), [format!("{name} is there and empty.")]);
                } else if name == "MOOT_DATA" {
                    let why = "MOOT_DATA is there and empty. Write a path in it, or run moot without it: env -u \
                               MOOT_DATA moot …";
                    assert_eq!(says.wrong(), [why]);
                } else {
                    assert!(says.shown().values().all(|(_, from)| *from == Source::Default), "{name}");
                }
            }
            let broken = Says::default().env(&name, OsString::from_vec(b"/a\xff".to_vec())).wrong();
            assert_eq!(broken, [format!("{name} is no text that moot can read (UTF-8).")]);
        }
        let empty = |_: &str| Some(OsString::new());
        assert!(variable(&empty, "MOOT_CONFIG").unwrap_err().starts_with("MOOT_CONFIG is there and empty. "));
        for one in ALL {
            let typed = Says::default().typed(one, "").wrong();
            assert_eq!(typed, [format!("--{} is empty.", one.option())]);
        }
    }

    #[test]
    fn the_secret() {
        let (file, name) = (setting("oidc_client_secret_file"), "MOOT_OIDC_CLIENT_SECRET");
        let provider = |says: &Says| says.choose().ok().unwrap().0.provider().unwrap().unwrap();
        let direct = Says::default().env(name, "another").with_the_rest(file);
        assert_eq!(provider(&direct).name(), "Harbour ID");
        let shown = direct.shown();
        assert_eq!(shown[file.name], (String::new(), Source::Variable(name.into())));
        let printed = print(&shown, Path::new("/d"));
        assert!(
            printed.contains("\n# oidc_client_secret_file ") && printed.contains(&format!("# {name}, not shown\n"))
        );
        assert!(!printed.contains("another"));
        // One in the file is one that somebody typed or wrote down: the path of it can be seen.
        let named = Says::default().line(file, "~/s").with_the_rest(file).shown();
        assert!(print(&named, Path::new("/d")).contains("oidc_client_secret_file = \"~/s\""));

        let both = direct.env(&file.variable(), "/s");
        let why = "MOOT_OIDC_CLIENT_SECRET_FILE and MOOT_OIDC_CLIENT_SECRET are both set. Take one away.";
        assert_eq!(both.wrong(), [why]);
        let lines = Says::default().env(name, "one\ntwo").with_the_rest(file).wrong();
        assert_eq!(lines, [format!("{name}: the secret has to be one line")]);
        assert_eq!(
            mistakes(&format!("oidc_client_secret = \"{SECRET}\"")),
            [
                ", line 1: no secret stands in this file. Write it into a file of its own, and the path of that one here: \
              oidc_client_secret_file"
            ]
        );
        // Nor when it is no TOML.
        for text in
            [format!("oidc_client_secret = {SECRET}"), SECRET.into(), format!("oidc_client_secret = \"{SECRET}")]
        {
            let wrong = mistakes(&text).concat();
            assert!(!wrong.is_empty() && !wrong.contains(SECRET), "{wrong}");
        }
        // It is no option, and no key.
        assert!(ALL.iter().all(|one| one.option() != "oidc-client-secret" && one.key() != "oidc_client_secret"));
    }

    #[test]
    fn a_login_provider_needs_all_four() {
        let needs =
            "A login provider needs oidc_issuer, oidc_client_id, oidc_client_secret_file and oidc_name. Not set:";
        for one in of_the_provider() {
            assert_eq!(Says::default().with_the_rest(one).wrong(), [format!("{needs} {}.", one.key())]);
        }
        let only = Says::default().line(setting("oidc_name"), "Harbour ID").wrong();
        assert_eq!(only, [format!("{needs} oidc_issuer, oidc_client_id and oidc_client_secret_file.")]);
    }

    #[test]
    fn required_environment_lists_only_the_direct_secrets_that_count() {
        let shown = Says::default()
            .env("MOOT_UPLOADS", "s3")
            .env("AWS_ACCESS_KEY_ID", SECRET)
            .env("AWS_SECRET_ACCESS_KEY", SECRET)
            .env("MOOT_S3_SECRET_ACCESS_KEY", SECRET)
            .env("MOOT_S3_SESSION_TOKEN_FILE", "/token")
            .env("AZURE_STORAGE_ACCOUNT_KEY", SECRET)
            .shown();
        let printed = print(&shown, Path::new("/d"));
        assert!(printed.contains("# Required environment: AWS_ACCESS_KEY_ID, MOOT_S3_SECRET_ACCESS_KEY\n"));
        assert!(!printed.contains(SECRET));
    }

    #[test]
    fn printed_file_settings_round_trip_without_direct_secrets() {
        let read = |text: &str| Says { file: text.into(), ..Default::default() }.shown();
        let data = Path::new("/d");
        // With all set.
        let all = ALL.iter().fold(Says::default(), |says, one| says.line(one, one.example)).shown();
        let again = read(&print(&all, data));
        assert!(ALL.iter().all(|one| all[one.name].0 == again[one.name].0 && again[one.name].1 != Source::Default));
        // With nothing: only comments, and the folder is there all the same.
        let printed = print(&Says::default().shown(), data);
        assert!(printed.lines().all(|line| line.starts_with("# ")), "{printed}");
        assert!(printed.contains(&format!("{:<48} # default\n", "# data = \"/d\"")), "{printed}");
        assert!(read(&printed).values().all(|(_, from)| *from == Source::Default));
        // One that would drive the terminal, or end the line.
        let odd = "/a\u{1b}[2J\n\"b\\\u{202e}\u{7f}\u{85}\u{2028}\u{e0001}é";
        let says = Says::default().env("MOOT_DATA", odd).typed(setting("addr"), "127.0.0.1:9");
        let printed = print(&says.shown(), data);
        assert_eq!(printed.lines().count(), ALL.len());
        assert!(!printed.contains(|c: char| c != '\n' && (c.is_control() || unseen(c))), "{printed:?}");
        assert_eq!(read(&printed)["data"].0, odd);
    }

    /// Kubernetes sets some for each Service called `moot`, and our own scripts have others.
    #[test]
    fn names() {
        let taken = ["MOOT_PORT", "MOOT_SERVICE_HOST", "MOOT_HOST", "MOOT_VERSION", "MOOT_BIN", "MOOT_LAST_BIN"];
        for name in variables() {
            assert!(!taken.contains(&name.as_str()) && name != "MOOT_CONFIG" && !name.starts_with("MOOT_TEST_"));
            assert!(!name.ends_with("_PORT") && !name.contains("_SERVICE_"), "{name}");
        }
        for name in ["", "_8484_TCP", "_8484_TCP_ADDR", "_8484_TCP_PORT", "_8484_TCP_PROTO"] {
            assert_eq!(like_variable(&format!("MOOT_PORT{name}")), None);
        }
        for name in taken.into_iter().chain(["MOOT_SERVICE_PORT", "MOOT_SERVICE_PORT_HTTP", "MOOT_SETUP_KEY"]) {
            assert_eq!(like_variable(name), None, "{name}");
        }
        assert_eq!(like_variable("MOOT_ADRR").unwrap(), "MOOT_ADDR");
        assert_eq!(like_variable("MOOT_CONFG").unwrap(), "MOOT_CONFIG");
        assert_eq!(like_variable("MOOT_UPLAODS").unwrap(), "MOOT_UPLOADS");
    }

    #[test]
    fn did_you_mean() {
        let all: Vec<_> = ALL.iter().map(Setting::key).collect();
        let of = |name| near(name, &all).or_else(|| akin(name, &all)).map_or("", String::as_str);
        for (typed, meant) in [
            ("adress", "addr"),
            ("address", "addr"),
            ("adr", "addr"),
            ("MOOT_ADDR", "addr"),
            ("max-upload", "max_upload"),
            ("upload", "uploads"),
            ("log_level", "log"),
            ("log_slwo", "log_slow"),
            ("oidc_secret", "oidc_client_secret_file"),
            ("secret", "oidc_client_secret_file"),
            ("oidc_isuer", "oidc_issuer"),
            ("client_id", "oidc_client_id"),
            ("public_url", "url"),
            ("datadir", "data"),
            ("port", ""),
            ("workspace", ""),
            ("x", ""),
        ] {
            assert_eq!(of(typed), meant, "{typed}");
        }
        let all = format!("There are {}", all.join(", "));
        assert_eq!(mistakes("port = 1"), [format!(", line 1: \"port\" is no setting. {all}")]);
    }

    #[test]
    fn wrong_files() {
        // One of four is no TOML. Each is told, once, with its line.
        let four = "adress = \"a:1\"\nmax_upload = 5.5\naddr = 127.0.0.1:80\ndatta = \"/d\"\n";
        let wrong = mistakes(four);
        assert_eq!(wrong.len(), 4, "{wrong:?}");
        assert_eq!(wrong[0], ", line 1: \"adress\" is no setting. Did you mean addr?");
        assert_eq!(wrong[1], ", line 2: max_upload: write the value in quotes");
        assert!(wrong[2].starts_with(", line 3: this is no TOML: "), "{wrong:?}");
        assert!(wrong[2].ends_with(". A line looks like this: addr = \"127.0.0.1:8484\""), "{wrong:?}");
        assert_eq!(wrong[3], ", line 4: \"datta\" is no setting. Did you mean data?");

        let whole = "write the whole path, from / or ~/ on";
        for (text, line, why) in [
            ("url = \"https://a.example\"\nurl = \"https://b.example\"", 2, "this setting is there twice"),
            ("\n[addr]\nfoo = 1", 2, "moot has no section \"addr\". Did you mean addr?"),
            ("a.b = 1", 1, "moot has no section \"a\". There are "),
            ("max_upload = 0x10", 1, "max_upload: write the value in quotes"),
            ("max_upload = true", 1, "max_upload: write the value in quotes"),
            ("url = \"\"", 1, "url is empty. Remove the line, or write something"),
            ("data = \"here\"", 1, &format!("data: {whole}")),
            ("data = \"~ben/moot\"", 1, &format!("data: {whole}")),
            ("log_file = \"moot.log\"", 1, &format!("log_file: {whole}")),
            ("oidc_client_secret_file = \"secret\"", 1, &format!("oidc_client_secret_file: {whole}")),
            ("\"\\u001b[2J\\u202e\" = 1", 1, "\"\\u001B[2J\\u202E\" is no setting. "),
            ("MOOT_ADDR=127.0.0.1:20417", 1, "this is no TOML: "),
            ("url = \"a", 1, "this is no TOML: "),
        ] {
            let wrong = mistakes(text);
            assert!(wrong.len() == 1 && wrong[0].starts_with(&format!(", line {line}: {why}")), "{text}: {wrong:?}");
        }
        assert!(parse(b"\0").is_err());

        for text in [format!("a = {}", "[".repeat(60_000)), "[".repeat(60_000), "a=".repeat(30_000)] {
            assert!(!mistakes(&text).is_empty());
        }
        let many = mistakes(&"x\n".repeat(100));
        assert_eq!((many.len(), many[20].as_str()), (21, ": and 80 more lines are wrong"));
        let large = ": it is larger than 64 KB, so this is no file with the settings of moot";
        assert_eq!(mistakes(&format!("a = {}", "[".repeat(100_000))), [large]);
        assert_eq!(mistakes(&"#".repeat(LONGEST + 1)), [large]);
        assert!(parse("#".repeat(LONGEST).as_bytes()).unwrap().is_empty());
        assert_eq!(parse(b"# \xff").unwrap_err(), [": this is no text that moot can read (UTF-8)"]);
    }

    /// The same runnable example goes in the file and on the page.
    fn block() -> String {
        let mut out = format!(
            "# moot {} — example config.toml\n\
             # Check with: moot config --config config.example.toml\n\
             # Flags and environment variables override this file.\n",
            env!("CARGO_PKG_VERSION")
        );
        let mut group = "";
        for setting in ALL {
            if group != setting.group() {
                group = setting.group();
                out.push_str(&format!("\n# {group}\n"));
            }
            let default = match setting.default {
                "" if setting.name == "data" => " By default, moot uses the system's data folder.".into(),
                "" => String::new(),
                default => format!(" Default: {default}."),
            };
            out.push_str(&format!("\n# {}.{default}\n", setting.help));
            if setting.name == "oidc_issuer" {
                out.push_str("# Set all four login provider settings or none.\n");
            }
            if setting.name == "uploads" {
                out.push_str("# For experimental remote uploads, choose one provider and one credential method.\n");
            }
            if let Some(name) = setting.direct() {
                let names: Vec<_> = [name].into_iter().chain(setting.alias().map(String::from)).collect();
                out.push_str(&format!("# Instead of a file, supply the contents in {}.\n", names.join(" or ")));
            } else if let Some(alias) = setting.alias() {
                out.push_str(&format!("# The provider's {alias} also sets this.\n"));
            }
            let comment = if matches!(setting.name, "addr" | "max_upload") { "" } else { "#" };
            out.push_str(&format!("{comment}{} = {}\n", setting.key(), quoted(setting.example)));
        }
        out
    }

    #[test]
    fn the_page_is_current() {
        let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs");
        let page = docs.join("design/settings.md");
        let text = fs::read_to_string(&page).unwrap();
        let (before, rest) = text.split_once("<!-- just gen: the settings -->\n").unwrap();
        let (_, after) = rest.split_once("<!-- end -->\n").unwrap();
        let mut rows = String::new();
        for setting in ENV_ONLY {
            rows.push_str(&format!("| `--{}` | `{}=1` | {}. |\n", setting.option(), setting.variable(), setting.help));
        }
        let example = block();
        let new = format!(
            "{before}<!-- just gen: the settings -->\n```toml\n{example}```\n\n\
             | First-start switch on `serve` | Or set | What it does |\n|---|---|---|\n{rows}<!-- end -->\n{after}"
        );
        for (path, expected) in [(page, &new), (docs.join("config.example.toml"), &example)] {
            if std::env::var_os("UPDATE_SETTINGS").is_some() {
                fs::write(&path, expected).unwrap();
            }
            assert!(
                fs::read(&path).is_ok_and(|bytes| bytes == expected.as_bytes()),
                "{} is missing or stale: run just gen",
                path.display()
            );
        }

        let active = parse(example.as_bytes()).unwrap();
        assert_eq!(active.keys().copied().collect::<Vec<_>>(), ["addr", "max_upload"]);
        assert!(active["addr"].0.parse::<SocketAddr>().unwrap().ip().is_loopback());

        // Check every line, but do not try to use incompatible providers and credentials together.
        let lines: String = example
            .lines()
            .filter(|line| !line.starts_with("# "))
            .map(|line| line.strip_prefix('#').unwrap_or(line).to_owned() + "\n")
            .collect();
        let parsed = parse(lines.as_bytes()).unwrap();
        assert_eq!(parsed.len(), ALL.len());
        for setting in ALL {
            assert_eq!(parsed[setting.name].0, setting.example, "{}", setting.key());
        }
    }
}
