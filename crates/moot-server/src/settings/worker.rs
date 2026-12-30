//! Trusted deployment bindings, never a request, supply the public origin and the upload limit.

#[cfg(not(target_arch = "wasm32"))]
use super::table;
#[cfg(target_arch = "wasm32")]
mod table;
#[cfg(target_arch = "wasm32")]
pub(crate) use table::{Slow, Value};

// The access bindings also name two dashboard secrets, not settings of the native process.
pub const URL: &str = "MOOT_URL";
pub const SETUP: &str = "MOOT_SETUP_KEY";
pub const RESCUE: &str = "MOOT_RESCUE_KEY";

use crate::store::MAX_LOOSE_BYTES;

#[derive(PartialEq)]
pub(super) struct Origin(String);

impl table::Value for Origin {
    fn read(text: &str) -> Result<Self, String> {
        let wrong = || "write a single HTTPS origin like https://chat.example.com".to_string();
        let url = url::Url::parse(text).map_err(|_| wrong())?;
        let host = url.domain().ok_or_else(wrong)?;
        let label = |s: &str| {
            (1..=63).contains(&s.len())
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        };
        // Compare the entire binding, not just its parsed host. Reject paths, credentials and normalization.
        if url.scheme() != "https"
            || url.port() == Some(0)
            || host.len() > 253
            || !host.split('.').all(label)
            || url.origin().ascii_serialization() != text
        {
            return Err(wrong());
        }
        Ok(Self(text.into()))
    }
}

/// Never carry a binding or an exception from its getter across the host boundary.
#[derive(Debug)]
pub struct InvalidBinding;

pub struct Config {
    pub url: String,
    pub max_upload: u64,
    pub log: crate::log::Levels,
    pub log_slow: Option<std::time::Duration>,
}

impl Config {
    pub fn read(get: impl FnMut(&str) -> Result<Option<String>, InvalidBinding>) -> Result<Self, InvalidBinding> {
        Self::read_with_sources(get, |_, _| {})
    }

    /// Only known keys and variable names, never binding values, belong in a server check.
    pub fn read_with_sources(
        get: impl FnMut(&str) -> Result<Option<String>, InvalidBinding>,
        supplied: impl FnMut(&'static str, String),
    ) -> Result<Self, InvalidBinding> {
        let bindings = table::Bindings::read(get, supplied)?;
        Ok(Self {
            url: bindings.url.0,
            max_upload: bindings.max_upload.0.min(MAX_LOOSE_BYTES),
            log: bindings.log,
            log_slow: bindings.log_slow.0,
        })
    }
}

#[derive(PartialEq)]
pub(super) struct BindingIssuer(openidconnect::IssuerUrl);

impl table::Value for BindingIssuer {
    fn read(text: &str) -> Result<Self, String> {
        let issuer = crate::oidc::issuer(text)?;
        let url = issuer.url();
        let authority = text.strip_prefix("https://").unwrap_or_default().split('/').next().unwrap_or_default();
        if url.scheme() != "https"
            || authority.is_empty()
            || authority.contains('@')
            || text.contains('\\')
            || text.contains(char::is_whitespace)
            || text.contains(char::is_control)
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err("Use the provider's HTTPS issuer.".into());
        }
        Ok(Self(issuer))
    }
}

/// Read once in Server, never on a request or in a Workspace. No file or environment fallback.
pub struct Login {
    pub issuer: openidconnect::IssuerUrl,
    pub client_id: String,
    pub secret: table::Secret,
    pub name: String,
}

impl Login {
    #[cfg(all(target_arch = "wasm32", feature = "worker-checks"))]
    pub fn sources() -> Vec<moot_api::SettingSource> {
        table::LoginBindings::sources()
    }

    pub fn read(
        get: impl FnMut(&str) -> Result<Option<String>, InvalidBinding>,
    ) -> Result<Option<Self>, InvalidBinding> {
        let b = table::LoginBindings::read(get)?;
        match (b.oidc_issuer, b.oidc_client_id, b.oidc_client_secret, b.oidc_name) {
            (None, None, None, None) => Ok(None),
            (Some(issuer), Some(id), Some(secret), Some(name)) => {
                Ok(Some(Self { issuer: issuer.0, client_id: id.0, secret, name: name.0 }))
            }
            _ => Err(InvalidBinding),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SITE: &str = "https://moot.example";

    fn read(url: Option<&str>, size: Option<&str>) -> Result<Config, InvalidBinding> {
        Config::read(|name| {
            let value = match name {
                URL => url,
                "MOOT_MAX_UPLOAD" => size,
                "MOOT_LOG" | "MOOT_LOG_SLOW" => None,
                _ => panic!("unexpected binding: {name}"),
            };
            Ok(value.map(String::from))
        })
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_address_is_shared_but_dashboard_secrets_are_not_native_options() {
        let native = super::super::variables().collect::<Vec<_>>();
        assert!(native.iter().any(|name| name == URL));
        assert!(!native.iter().any(|name| [SETUP, RESCUE].contains(&name.as_str())));
        let config = read(Some(SITE), None).unwrap();
        assert_eq!(config.url, SITE);
        assert_eq!(config.max_upload, crate::Settings::default().max_upload);
    }

    #[test]
    fn log_settings_use_the_same_defaults_and_parsers() {
        use crate::log::Levels;
        use std::time::Duration;

        let config = read(Some(SITE), None).unwrap();
        assert_eq!(config.log, Levels::default());
        assert_eq!(config.log_slow, Some(Duration::from_secs(1)));
        let with = |log: &str, slow: &str| {
            Config::read(|name| {
                Ok(match name {
                    URL => Some(SITE.into()),
                    "MOOT_LOG" => Some(log.into()),
                    "MOOT_LOG_SLOW" => Some(slow.into()),
                    _ => None,
                })
            })
        };
        let config = with("warn,HTTP=debug", "200 MS").unwrap();
        assert_eq!(config.log, Levels::read("warn,http=debug").unwrap());
        assert_eq!(config.log_slow, Some(Duration::from_millis(200)));
        assert_eq!(with("debug", "off").unwrap().log_slow, None);
        for (log, slow) in [("", "1s"), ("other=debug", "1s"), ("trace", "1s"), ("debug", ""), ("debug", "0s")] {
            assert!(with(log, slow).is_err());
        }
    }

    #[test]
    fn the_binding_must_already_be_one_https_origin_with_a_host_name() {
        assert!(read(None, None).is_err());
        for site in [SITE, "https://moot.team.workers.dev", "https://chat.example:8443"] {
            assert_eq!(read(Some(site), None).unwrap().url, site);
        }
        for site in [
            "",
            " ",
            "http://localhost",
            "http://moot.example",
            "https://",
            "https://moot.example/",
            "https://moot.example/path",
            "https://moot.example/..",
            "https://moot.example?x",
            "https://moot.example#",
            "https://not-a-real-secret@moot.example",
            "https://moot.example:443",
            "https://moot.example:0",
            "https://moot.example:65536",
            "https://moot.EXAMPLE",
            "https://moot..example",
            "https://*.example",
            "https://-moot.example",
            "https://moot.example.",
            "https://127.0.0.1",
            "https://[::1]",
            " https://moot.example",
            "https://moot.example\n",
            "https://moot.example https://other.example",
        ] {
            assert!(read(Some(site), None).is_err(), "{site:?}");
        }
    }

    #[test]
    fn upload_size_uses_the_native_parser_then_caps_at_the_unsent_allowance() {
        for (size, bytes) in [
            ("1", 1),
            ("5 Kb", 5000),
            ("40MB", 40_000_000),
            ("1 GB", MAX_LOOSE_BYTES),
            ("1000000001", MAX_LOOSE_BYTES),
            ("18446744073709551615", MAX_LOOSE_BYTES),
        ] {
            assert_eq!(read(Some(SITE), Some(size)).unwrap().max_upload, bytes);
        }
        for size in ["", " ", "0", "-1", "1.5MB", "1024KiB", "18446744073709551616", "18446744073709551615GB"] {
            assert!(read(Some(SITE), Some(size)).is_err(), "{size:?}");
        }
    }
}

#[cfg(test)]
#[test]
fn server_reads_only_the_four_direct_login_variables() {
    let mut names = Vec::new();
    let login = Login::read(|name| {
        names.push(name.to_owned());
        Ok(Some(
            match name {
                "MOOT_OIDC_ISSUER" => "https://id.example/tenant/",
                "MOOT_OIDC_CLIENT_ID" => "moot",
                "MOOT_OIDC_CLIENT_SECRET" => "/not-a-real-secret",
                "MOOT_OIDC_NAME" => "  Harbour ID  ",
                _ => panic!("Not a direct login setting"),
            }
            .into(),
        ))
    })
    .unwrap()
    .unwrap();
    #[cfg(not(target_arch = "wasm32"))]
    {
        let native: Vec<_> =
            super::of_the_provider().map(|one| one.direct().unwrap_or_else(|| one.variable())).collect();
        assert_eq!(native, names);
    }
    assert_eq!(login.issuer.as_str(), "https://id.example/tenant/");
    assert_eq!(login.client_id, "moot");
    assert!(login.secret.expose() == "/not-a-real-secret");
    assert_eq!(login.name, "Harbour ID");
    assert!(Login::read(|_| Ok(None)).unwrap().is_none());
    for omitted in names {
        assert!(Login::read(|name| Ok((name != omitted).then(|| "https://id.example".to_string()))).is_err());
    }
}
