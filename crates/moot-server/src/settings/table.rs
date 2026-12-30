//! One row per setting. The native process reads all rows; `=>` gives the type for a Worker binding.
//! `as` marks direct Server-only login bindings.

use std::time::Duration;

use super::*;
use crate::log::Levels;

pub(super) fn variable_name(key: &str) -> String {
    format!("MOOT_{}", key.to_uppercase())
}

/// How a text becomes the value. The error says what to write, and never what stood there.
pub(crate) trait Value: Sized + PartialEq {
    #[cfg(not(target_arch = "wasm32"))]
    const SECRET: bool = false;
    fn read(text: &str) -> Result<Self, String>;
}

/// In bytes.
#[derive(PartialEq)]
pub struct Size(pub u64);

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

/// `None`: nothing is slow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slow(pub Option<Duration>);

impl Value for Levels {
    fn read(text: &str) -> Result<Self, String> {
        Self::read(text)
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

#[derive(PartialEq)]
pub struct Name(pub String);
#[derive(PartialEq)]
pub struct Text(pub String);

/// Not `Debug`.
#[derive(PartialEq)]
pub struct Secret(String);

impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl Value for Name {
    fn read(text: &str) -> Result<Self, String> {
        crate::oidc::name(text).map(Self)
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

impl Value for Secret {
    #[cfg(not(target_arch = "wasm32"))]
    const SECRET: bool = true;

    fn read(text: &str) -> Result<Self, String> {
        Text::read(text).map(|text| Self(text.0)).map_err(|_| "the secret has to be one line".into())
    }
}

macro_rules! settings {
    (@alias) => { None };
    (@alias $alias:literal) => { Some($alias) };
    ($(
        $(#[doc = $help:literal])+
        $name:ident: $type:ty $(=> $binding:ty)? $(as $login:ty)?, $scope:ident, $form:literal, $default:literal, $example:literal,
        $values:expr, $rules:expr $(, $alias:literal)?;
    )+
    @environment $(
        $(#[doc = $description:literal])+
        $env:ident;
    )+) => {
        #[cfg(not(target_arch = "wasm32"))]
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

        #[cfg(not(target_arch = "wasm32"))]
        pub const ENV_ONLY: &[EnvironmentSetting] = &[$(EnvironmentSetting {
            name: stringify!($env),
            help: concat!($($description),+).trim_ascii_start(),
        }),+];

        #[cfg(not(target_arch = "wasm32"))]
        /// What counts. Not `Debug`: it has a secret.
        #[cfg_attr(test, derive(PartialEq))]
        pub struct Config { $(pub $name: $type),+ }

        #[cfg(not(target_arch = "wasm32"))]
        impl Config {
            /// Of the texts by the name of the setting. One that is not there is empty.
            pub(super) fn read(texts: &BTreeMap<&str, String>) -> Result<Self, String> {
                Ok(Self { $($name: Value::read(texts.get(stringify!($name)).map_or($default, String::as_str))?),+ })
            }
        }

        // Only rows with a binding type are available on the Worker. Always read direct values, never files.
        #[cfg(any(target_arch = "wasm32", test))]
        pub(super) struct Bindings { $($(pub $name: $binding,)?)+ }

        #[cfg(any(target_arch = "wasm32", test))]
        impl Bindings {
            pub(super) fn read(
                mut get: impl FnMut(&str) -> Result<Option<String>, InvalidBinding>,
                mut supplied: impl FnMut(&'static str, String),
            ) -> Result<Self, InvalidBinding> {
                Ok(Self { $($(
                    $name: {
                        let key = stringify!($name);
                        let source = variable_name(key);
                        let text = get(&source)?;
                        if text.is_some() {
                            supplied(key, source);
                        }
                        <$binding as Value>::read(text.as_deref().unwrap_or($default)).map_err(|_| InvalidBinding)?
                    },
                )?)+ })
            }
        }

        // These direct bindings belong only to Server. Absence and a supplied blank differ.
        #[cfg(any(target_arch = "wasm32", test))]
        pub(super) struct LoginBindings { $($(pub $name: Option<$login>,)?)+ }

        #[cfg(any(target_arch = "wasm32", test))]
        impl LoginBindings {
            #[cfg(all(target_arch = "wasm32",feature = "worker-checks"))]
            pub(super) fn sources() -> Vec<moot_api::SettingSource> {
                vec![$($({
                    let _: Option<$login> = None;
                    let name = stringify!($name);
                    moot_api::SettingSource { name: name.into(), source: variable_name(name) }
                },)?)+]
            }
            pub(super) fn read(
                mut get: impl FnMut(&str) -> Result<Option<String>, InvalidBinding>,
            ) -> Result<Self, InvalidBinding> {
                Ok(Self { $($(
                    $name: get(&variable_name(stringify!($name)))?.as_deref()
                        .map(<$login as Value>::read).transpose().map_err(|_| InvalidBinding)?,
                )?)+ })
            }
        }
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
    url: Option<Url> => Origin, Address, "url", "", "https://chat.example.com",
        "HTTP or HTTPS origin with optional port and trailing slash. No credentials, subpath or query.",
        "Overrides addr for links. Use HTTPS and a host name for passkeys, or http://localhost for local use.";
    /// The most that one file can have
    max_upload: Size => Size, Server, "size", "50MB", "100MB",
        "Whole bytes from 1 to 18446744073709551615, or a whole number with decimal KB, MB or GB within that range.",
        "Units ignore case and may follow a space. Values above 1 GB still allow at most 1 GB per file. \
         Each user can have up to 1 GB of unsent files per workspace. Allow enough local space for uploads in progress, even with remote storage.";
    /// The login provider, to the letter as it writes its own address
    oidc_issuer: Option<Issuer> as BindingIssuer, Login, "url", "", "https://id.example.com",
        "HTTPS issuer URL. HTTP is allowed only on localhost.",
        login_rules!("Match the provider's issuer exactly, including any trailing slash.");
    /// What the login provider calls this moot
    oidc_client_id: Option<Text> as Text, Login, "text", "", "moot",
        "Nonblank text on one line without control characters.",
        login_rules!("Use the client ID registered with the issuer, not the secret.");
    /// The file with the secret that the login provider gave
    oidc_client_secret: Option<Secret> as Secret, Login, "file", "", "~/.config/moot/oidc-secret",
        SECRET_FILE, secret_rules!(login_rules!("Use the secret registered with the issuer."));
    /// What stands on the button, after "Sign in with"
    oidc_name: Option<Name> as Name, Login, "text", "", "Harbour ID",
        "Text, 1–40 characters after trimming, without control characters.",
        login_rules!("The name is public on the sign-in page.");
    /// How much the log says: error, warn, info or debug, for all of it or for a part
    log: Levels => Levels, Logging, "level", "info", "info,push=debug",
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
    log_slow: Slow => Slow, Logging, "time", "1s", "200ms",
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
