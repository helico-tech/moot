//! The deploy form and the Worker use these names. Secrets are direct bindings, never file paths.
//! Keep the two operator-only keys out of the binary's flags and config files.
//! Leave all four login bindings unset outside local checks. Until Server has a production
//! transport, even a complete provider configuration prevents it from starting.

pub const URL: &str = "MOOT_URL";
pub const SETUP: &str = "MOOT_SETUP_KEY";
pub const RESCUE: &str = "MOOT_RESCUE_KEY";

#[cfg(not(target_arch = "wasm32"))]
use super::table;
#[cfg(target_arch = "wasm32")]
mod table;

/// Do not carry the value or a getter exception into the error.
#[derive(Debug)]
pub struct InvalidBinding;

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
#[test]
fn the_address_is_shared_but_dashboard_secrets_are_not_native_options() {
    assert!(super::variables().any(|name| name == URL));
    assert!(!super::variables().any(|name| [SETUP, RESCUE].contains(&name.as_str())));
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
    let native: Vec<_> = super::of_the_provider().map(|one| one.direct().unwrap_or_else(|| one.variable())).collect();
    assert_eq!(native, names);
    assert_eq!(login.issuer.as_str(), "https://id.example/tenant/");
    assert_eq!(login.client_id, "moot");
    assert!(login.secret.expose() == "/not-a-real-secret");
    assert_eq!(login.name, "Harbour ID");
    assert!(Login::read(|_| Ok(None)).unwrap().is_none());
    for omitted in names {
        assert!(Login::read(|name| Ok((name != omitted).then(|| "https://id.example".to_string()))).is_err());
    }
}
