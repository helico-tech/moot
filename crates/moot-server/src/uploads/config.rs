//! Build only the selected provider's client. Never format a client or a builder: their Debug output can include keys.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use object_store::aws::{AmazonS3Builder, AmazonS3ConfigKey};
use object_store::azure::MicrosoftAzureBuilder;
use object_store::client::{HttpClient, HttpConnector, HttpError, HttpRequest, HttpResponse, HttpService};
use object_store::{ClientOptions, RetryConfig};

use super::Target;
use crate::settings::{Config, Secret};

fn check_text(value: &str) -> Result<(), &'static str> {
    if value.is_empty() || value.trim() != value || value.contains(char::is_control) {
        return Err("write a value without extra white space or control characters");
    }
    Ok(())
}

/// Check one value even when an option or variable overrides its line in the file.
pub(crate) fn check_setting(name: &str, value: &str) -> Result<(), &'static str> {
    check_text(value)?;
    let (valid, why) = match name {
        "uploads" => (matches!(value, "local" | "s3" | "azure"), "write local, s3 or azure"),
        "upload_prefix" => (label(value), "use 1 to 63 lower-case letters or digits, with hyphens only inside"),
        "s3_bucket" => (bucket_name(value), "write an S3 bucket name"),
        "s3_region" => (region_name(value), "write an AWS region"),
        "azure_container" => {
            (value.len() >= 3 && label(value) && !value.contains("--"), "write an Azure container name")
        }
        "azure_storage_account_name" => (
            (3..=24).contains(&value.len()) && value.bytes().all(lower_or_digit),
            "write an Azure storage account name",
        ),
        // The client puts the tenant directly into the token URL.
        "azure_tenant_id" => (value.to_ascii_lowercase().split('.').all(label), "write an Azure tenant id"),
        "s3_role_arn" | "s3_web_identity_token_file" | "azure_client_id" | "azure_federated_token_file" => {
            return Ok(());
        }
        _ => return Err("unknown upload setting"),
    };
    valid.then_some(()).ok_or(why)
}

pub(super) fn configured(config: &Config) -> Result<Option<Target>, &'static str> {
    let backend = config.uploads.as_str();
    check_setting("uploads", backend)?;
    if backend != "s3"
        && (config.s3_bucket.is_some()
            || config.s3_region.is_some()
            || config.s3_access_key_id.is_some()
            || config.s3_secret_access_key.is_some()
            || config.s3_session_token.is_some()
            || config.s3_role_arn.is_some()
            || config.s3_web_identity_token_file.is_some())
    {
        return Err("Only S3 uploads take s3_ settings.");
    }
    if backend != "azure"
        && (config.azure_container.is_some()
            || config.azure_storage_account_name.is_some()
            || config.azure_storage_account_key.is_some()
            || config.azure_sas_token.is_some()
            || config.azure_tenant_id.is_some()
            || config.azure_client_id.is_some()
            || config.azure_federated_token_file.is_some())
    {
        return Err("Only Azure uploads take azure_ settings.");
    }
    if backend == "local" {
        return if config.upload_prefix.is_none() { Ok(None) } else { Err("Local uploads take no upload_prefix.") };
    }
    let prefix = config.upload_prefix.as_deref().ok_or("Set upload_prefix for remote uploads.")?;
    check_setting("upload_prefix", prefix)?;
    if backend == "s3" { s3(config, prefix).map(Some) } else { azure(config, prefix).map(Some) }
}

fn credential(secret: &Secret) -> Result<&str, &'static str> {
    let value = secret.expose();
    check_text(value).map_err(|_| "An upload credential is empty or has extra white space or control characters.")?;
    Ok(value)
}

fn s3(config: &Config, prefix: &str) -> Result<Target, &'static str> {
    let bucket = config.s3_bucket.as_deref().ok_or("Set s3_bucket for S3 uploads.")?;
    let region = config.s3_region.as_deref().ok_or("Set s3_region for S3 uploads.")?;
    check_setting("s3_bucket", bucket)?;
    check_setting("s3_region", region)?;
    let location = format!("s3/{region}/{bucket}/{prefix}");
    let builder = AmazonS3Builder::new()
        .with_region(region)
        .with_bucket_name(bucket)
        .with_http_connector(ProviderHttp)
        .with_retry(retries());
    let builder = match (
        &config.s3_access_key_id,
        &config.s3_secret_access_key,
        &config.s3_session_token,
        config.s3_role_arn.as_deref(),
        config.s3_web_identity_token_file.as_deref(),
    ) {
        (Some(id), Some(secret), token, None, None) => {
            let builder = builder.with_access_key_id(credential(id)?).with_secret_access_key(credential(secret)?);
            if let Some(token) = token { builder.with_token(credential(token)?) } else { builder }
        }
        (None, None, None, Some(role), Some(file)) => {
            check_setting("s3_role_arn", role)?;
            check_setting("s3_web_identity_token_file", file)?;
            builder
                .with_config(AmazonS3ConfigKey::RoleArn, role)
                .with_config(AmazonS3ConfigKey::WebIdentityTokenFile, file)
        }
        _ => {
            return Err(
                "Set s3_access_key_id_file and s3_secret_access_key_file (optionally s3_session_token_file), or \
                         s3_role_arn and s3_web_identity_token_file, not both.",
            );
        }
    };
    let client = builder.build().map_err(|_| "Could not set up S3 uploads.")?;
    Ok(Target { client: Arc::new(client), location, prefix: prefix.into() })
}

fn azure(config: &Config, prefix: &str) -> Result<Target, &'static str> {
    let container = config.azure_container.as_deref().ok_or("Set azure_container for Azure uploads.")?;
    let account =
        config.azure_storage_account_name.as_deref().ok_or("Set azure_storage_account_name for Azure uploads.")?;
    check_setting("azure_container", container)?;
    check_setting("azure_storage_account_name", account)?;
    let location = format!("azure/{account}/{container}/{prefix}");
    let builder = MicrosoftAzureBuilder::new()
        .with_account(account)
        .with_container_name(container)
        .with_http_connector(ProviderHttp)
        .with_retry(retries());
    let builder = match (
        &config.azure_storage_account_key,
        &config.azure_sas_token,
        config.azure_tenant_id.as_deref(),
        config.azure_client_id.as_deref(),
        config.azure_federated_token_file.as_deref(),
    ) {
        (Some(key), None, None, None, None) => {
            builder.with_credential_type("access_key").with_access_key(credential(key)?)
        }
        (None, Some(token), None, None, None) => {
            let pairs = container_sas(credential(token)?)
                .ok_or("Set azure_sas_token_file to a file with an Azure container SAS query (sr=c), not a URL.")?;
            builder.with_credential_type("sas_token").with_sas_authorization(pairs)
        }
        (None, None, Some(tenant), Some(id), Some(file)) => {
            check_setting("azure_tenant_id", tenant)?;
            check_setting("azure_client_id", id)?;
            check_setting("azure_federated_token_file", file)?;
            builder
                .with_credential_type("workload_identity")
                .with_tenant_id(tenant)
                .with_client_id(id)
                .with_federated_token_file(file)
        }
        _ => {
            return Err("Choose one Azure credential: azure_storage_account_key_file, azure_sas_token_file, \
                        or azure_tenant_id, azure_client_id and azure_federated_token_file together.");
        }
    };
    let client = builder.build().map_err(|_| "Could not set up Azure uploads. Check the account key if set.")?;
    Ok(Target { client: Arc::new(client), location, prefix: prefix.into() })
}

/// Only signed container fields may accompany the client's own list, block and object query parameters.
fn container_sas(token: &str) -> Option<Vec<(String, String)>> {
    const COMMON: &[&str] =
        &["sv", "sr", "sig", "sp", "st", "se", "spr", "sip", "ses", "si", "rscc", "rscd", "rsce", "rscl", "rsct"];
    const KEY: &[&str] = &["skoid", "sktid", "skt", "ske", "sks", "skv"];
    const DELEGATION: &[&str] = &["saoid", "suoid", "scid"];

    let mut fields = BTreeMap::new();
    for field in token.strip_prefix('?').unwrap_or(token).split('&') {
        let (name, raw) = field.split_once('=')?;
        if !COMMON.contains(&name) && !KEY.contains(&name) && !DELEGATION.contains(&name) {
            return None;
        }
        let value = sas_value(name, raw)?;
        if fields.insert(name.to_owned(), value).is_some() {
            return None;
        }
    }
    let has = |name: &str| fields.contains_key(name);
    if !has("sv") || !has("sig") || fields.get("sr")? != "c" {
        return None;
    }
    // A stored access policy can supply permissions and expiry, but only for a service SAS.
    if !(has("si") || has("sp") && has("se")) {
        return None;
    }
    if KEY.iter().chain(DELEGATION).any(|name| has(name)) {
        if has("si") || has("saoid") && has("suoid") {
            return None;
        }
        if !KEY.iter().all(|name| has(name)) || fields.get("sks")? != "b" {
            return None;
        }
    }
    Some(fields.into_iter().collect())
}

// Split before decoding. A literal '+' is a signature byte, not a form-encoded space.
// object_store will encode each decoded value once when it appends the credential to a request.
fn sas_value(name: &str, raw: &str) -> Option<String> {
    let mut bytes = raw.bytes();
    let mut decoded = Vec::with_capacity(raw.len());
    while let Some(byte) = bytes.next() {
        match byte {
            b'%' => {
                let high = char::from(bytes.next()?).to_digit(16)?;
                let low = char::from(bytes.next()?).to_digit(16)?;
                decoded.push((high * 16 + low) as u8);
            }
            b'?' | b'#' => return None,
            b if b.is_ascii_graphic() => decoded.push(b),
            _ => return None,
        }
    }
    let value = String::from_utf8(decoded).ok()?;
    check_text(&value).ok()?;
    // Policy names and signed response headers may contain escaped punctuation and spaces.
    if name == "sig" {
        let text = value.trim_end_matches('=');
        if text.is_empty()
            || value.len() - text.len() > 2
            || !text.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'-' | b'_'))
        {
            return None;
        }
    } else if name != "si"
        && !name.starts_with("rs")
        && (value.contains(['?', '#', '&', '=', '%']) || value.contains(char::is_whitespace))
    {
        return None;
    }
    Some(value)
}

fn lower_or_digit(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit()
}

fn label(s: &str) -> bool {
    (1..=63).contains(&s.len())
        && !s.starts_with('-')
        && !s.ends_with('-')
        && s.bytes().all(|b| lower_or_digit(b) || b == b'-')
}

fn bucket_name(s: &str) -> bool {
    (3..=63).contains(&s.len())
        && s.split('.').all(label)
        && s.parse::<std::net::Ipv4Addr>().is_err()
        && !["xn--", "sthree-", "amzn-s3-demo-"].iter().any(|prefix| s.starts_with(prefix))
        && !["-s3alias", "--ol-s3", ".mrap", "--x-s3", "--table-s3"].iter().any(|suffix| s.ends_with(suffix))
}

fn region_name(s: &str) -> bool {
    let Some((area, rest)) = s.split_once('-') else { return false };
    let Some((direction, number)) = rest.rsplit_once('-') else { return false };
    let word = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase());
    s.len() <= 63
        && area.len() == 2
        && word(area)
        && direction.split('-').all(word)
        && !number.is_empty()
        && !number.starts_with('0')
        && number.bytes().all(|b| b.is_ascii_digit())
}

fn retries() -> RetryConfig {
    RetryConfig { max_retries: 2, retry_timeout: Duration::from_secs(30), ..Default::default() }
}

// The same rules for token exchange and storage. Never forward a signed request to a redirect target.
#[derive(Debug)]
struct ProviderHttp;

impl HttpConnector for ProviderHttp {
    fn connect(&self, _: &ClientOptions) -> object_store::Result<HttpClient> {
        provider_client(|| reqwest::Client::builder().https_only(true), Duration::from_secs(30))
            .map_err(|source| object_store::Error::Generic { store: "uploads", source: Box::new(source) })
    }
}

fn provider_client(builder: fn() -> reqwest::ClientBuilder, limit: Duration) -> reqwest::Result<HttpClient> {
    let client = || {
        builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(5))
    };
    Ok(HttpClient::new(ProviderRequests {
        download: client().read_timeout(limit).build()?,
        control: client().timeout(limit).build()?,
    }))
}

struct ProviderRequests {
    download: reqwest::Client,
    control: reqwest::Client,
}

impl std::fmt::Debug for ProviderRequests {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ProviderRequests")
    }
}

impl HttpService for ProviderRequests {
    fn call<'client: 'req, 'req>(&'client self, req: HttpRequest) -> BoxFuture<'req, Result<HttpResponse, HttpError>> {
        // Remote::read requests a range even for a whole file. Marker reads and lists are plain GETs.
        if req.method() == http::Method::GET && req.headers().contains_key(http::header::RANGE) {
            self.download.call(req)
        } else {
            self.control.call(req)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use base64::{Engine, engine::general_purpose::STANDARD};

    use super::*;
    use crate::settings::{Sources, choose};

    const S3: &[(&str, &str)] = &[
        ("MOOT_UPLOADS", "s3"),
        ("MOOT_UPLOAD_PREFIX", "team-1"),
        ("MOOT_S3_BUCKET", "team.uploads"),
        ("AWS_REGION", "eu-west-1"),
    ];
    const AWS_KEYS: &[(&str, &str)] =
        &[("AWS_ACCESS_KEY_ID", "not-a-real-id"), ("AWS_SECRET_ACCESS_KEY", "not-a-real-secret")];
    const AWS_ROLE: &[(&str, &str)] = &[
        ("AWS_ROLE_ARN", "arn:aws:iam::000000000000:role/not-a-real-role"),
        ("AWS_WEB_IDENTITY_TOKEN_FILE", "/not-a-real-token"),
    ];
    const AZURE: &[(&str, &str)] = &[
        ("MOOT_UPLOADS", "azure"),
        ("MOOT_UPLOAD_PREFIX", "team-1"),
        ("MOOT_AZURE_CONTAINER", "team-uploads"),
        ("AZURE_STORAGE_ACCOUNT_NAME", "team123"),
    ];
    const SAS: &str = "sv=2023-11-03&sr=c&sp=rcwdl&se=2099-01-01T00%3A00%3A00Z&sig=not%2Ba%2freal+signature%3D";
    const AZURE_SAS: &[(&str, &str)] = &[("AZURE_STORAGE_SAS_TOKEN", SAS)];
    const AZURE_IDENTITY: &[(&str, &str)] = &[
        ("AZURE_TENANT_ID", "not-a-real-tenant"),
        ("AZURE_CLIENT_ID", "not-a-real-client"),
        ("AZURE_FEDERATED_TOKEN_FILE", "/not-a-real-token"),
    ];

    fn resolve(env: &dyn Fn(&str) -> Option<OsString>) -> Result<Config, String> {
        let from = Sources {
            typed: &|_| None,
            env,
            wants: &|_| true,
            whole: &|path, _| Ok(path.into()),
            open: &|_, _| panic!("workload token files are read by the provider, not by settings"),
        };
        choose(&Default::default(), &from).map(|(config, _)| config).map_err(|why| why.join("\n"))
    }

    fn select(vars: &[(&str, &str)]) -> Result<Option<Target>, String> {
        let config = resolve(&|name| vars.iter().rev().find(|(k, _)| *k == name).map(|(_, v)| OsString::from(v)))?;
        configured(&config).map_err(String::from)
    }

    #[tokio::test]
    async fn only_downloads_can_outlast_the_deadline_while_making_progress() {
        use axum::{body::Body, handler::HandlerWithoutStateExt};
        use futures_util::{StreamExt, stream};
        use object_store::client::{HttpErrorKind, HttpRequestBody};

        const LIMIT: Duration = Duration::from_millis(300);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let reply = |uri: http::Uri| async move {
            let stall = uri.path() == "/stall";
            Body::from_stream(stream::iter(0..10).then(move |i| async move {
                tokio::time::sleep(if stall && i == 1 { LIMIT * 2 } else { LIMIT / 6 }).await;
                Ok::<_, std::io::Error>("a")
            }))
        };
        let server = tokio::spawn(axum::serve(listener, reply.into_make_service()).into_future());
        let client = provider_client(reqwest::Client::builder, LIMIT).unwrap();
        let read = async |path: &str, range: bool| {
            let mut request = http::Request::get(format!("http://{addr}/{path}"));
            if range {
                request = request.header(http::header::RANGE, "bytes=0-9");
            }
            let response = client.execute(request.body(HttpRequestBody::empty()).unwrap()).await.unwrap();
            response.into_body().bytes().await
        };
        let (download, control, stalled) = tokio::join!(read("file", true), read("list", false), read("stall", true));
        server.abort();
        assert_eq!(download.unwrap(), "aaaaaaaaaa");
        assert_eq!(control.unwrap_err().kind(), HttpErrorKind::Timeout);
        assert_eq!(stalled.unwrap_err().kind(), HttpErrorKind::Timeout);
    }

    #[test]
    fn local_needs_no_provider_and_refuses_remote_settings() {
        for vars in [&[][..], &[("MOOT_UPLOADS", "local")][..]] {
            assert!(select(&[vars, AWS_KEYS, AZURE_IDENTITY].concat()).unwrap().is_none());
            for name in ["MOOT_UPLOAD_PREFIX", "MOOT_S3_BUCKET", "MOOT_AZURE_CONTAINER"] {
                assert!(select(&[vars, &[(name, "team")]].concat()).is_err());
            }
        }
        for value in ["", "S3", " azure", "other"] {
            assert!(select(&[("MOOT_UPLOADS", value)]).is_err());
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;

            let invalid = resolve(&|name| (name == "MOOT_UPLOADS").then(|| OsString::from_vec(vec![0xff])));
            assert!(invalid.is_err());
        }
    }

    #[test]
    fn only_the_destination_identifies_the_target() {
        let session = [("AWS_SESSION_TOKEN", "not-a-real-token")];
        for credentials in [AWS_KEYS, &[AWS_KEYS, &session].concat(), AWS_ROLE] {
            let target = select(&[S3, credentials].concat()).unwrap().unwrap();
            assert_eq!(target.location, "s3/eu-west-1/team.uploads/team-1");
            assert_eq!(target.prefix, "team-1");
        }
        let key = STANDARD.encode("not-a-real-key");
        for credentials in [AZURE_IDENTITY, AZURE_SAS, &[("AZURE_STORAGE_ACCOUNT_KEY", key.as_str())]] {
            let target = select(&[AZURE, credentials].concat()).unwrap().unwrap();
            assert_eq!(target.location, "azure/team123/team-uploads/team-1");
            assert_eq!(target.prefix, "team-1");
        }
    }

    #[test]
    fn container_sas_reaches_the_request_encoded_once() {
        use object_store::azure::{AzureAuthorizer, AzureCredential};
        use object_store::client::HttpRequestBody;

        let pairs = container_sas(&format!("?{SAS}")).unwrap();
        assert_eq!(pairs, container_sas(SAS).unwrap());
        let credential = AzureCredential::SASToken(pairs);
        let mut request = http::Request::get("https://example.invalid/team-uploads?restype=container&comp=list")
            .body(HttpRequestBody::empty())
            .unwrap();
        AzureAuthorizer::new(&credential, "team123").try_authorize(&mut request).unwrap();
        let query = request.uri().query().unwrap();
        assert!(query.starts_with("restype=container&comp=list&"));
        assert!(query.contains("sig=not%2Ba%2Freal%2Bsignature%3D"));
        assert!(query.contains("se=2099-01-01T00%3A00%3A00Z"));
    }

    #[test]
    fn container_sas_supports_stored_policies_and_user_delegation() {
        let policy = "?sv=2023-11-03&sr=c&si=read%26write&sig=not-a-real-signature=";
        let delegation = format!(
            "{SAS}&skoid=not-an-id&sktid=not-a-tenant&skt=2025-01-01T00:00:00Z\
             &ske=2099-01-01T00:00:00Z&sks=b&skv=2023-11-03&scid=not-an-id"
        );
        for query in [
            policy.to_owned(),
            format!("{policy}&sp=rcwdl&spr=https&rsct=text%2Fplain"),
            format!("{delegation}&saoid=not-an-id"),
            format!("{delegation}&suoid=not-an-id"),
        ] {
            assert!(select(&[AZURE, &[("MOOT_AZURE_SAS_TOKEN", query.as_str())]].concat()).is_ok());
        }
        assert!(container_sas(&format!("{delegation}&si=policy")).is_none());
        assert!(container_sas(&format!("{delegation}&saoid=one&suoid=two")).is_none());
        assert!(container_sas(&delegation.replace("sks=b", "sks=f")).is_none());
    }

    #[test]
    fn container_sas_rejects_malformed_queries_and_request_overrides_without_echoing_them() {
        let reject = |query: &str| {
            let error = select(&[AZURE, &[("MOOT_AZURE_SAS_TOKEN", query)]].concat()).map(|_| ()).unwrap_err();
            assert!(error.contains("azure_sas_token_file"));
            assert!(!error.contains("signature") && !error.contains("example.invalid") && !error.contains("sv="));
        };
        reject(&format!("https://example.invalid/container?{SAS}"));
        reject(&format!("??{SAS}"));
        reject(&SAS.replace("sr=c", "sr=b"));
        for name in ["sv", "sr", "sig", "sp", "se"] {
            let prefix = format!("{name}=");
            reject(&SAS.split('&').filter(|field| !field.starts_with(&prefix)).collect::<Vec<_>>().join("&"));
        }
        for extra in [
            "",
            "st",
            "st=",
            "=value",
            "st=bad value",
            "st=%",
            "st=%2",
            "st=%2x",
            "st=%ff",
            "st=%0A",
            "st=%00",
            "sr=c",
            "sig=another",
            "SIG=another",
            "%73ig=another",
            "skoid=alone",
            "saoid=alone",
            "ss=b",
            "srt=co",
            "comp=list",
            "restype=container",
            "prefix=other",
            "marker=other",
            "blockid=other",
            "snapshot=other",
            "versionid=other",
            "api-version=other",
            "unknown=other",
        ] {
            reject(&format!("{SAS}&{extra}"));
        }
        for signature in [
            "",
            "=",
            "not=real",
            "not-a-real%26comp%3Dlist",
            "not%20real",
            "not%252Breal",
            "bad#fragment",
            "bad?comp=list",
        ] {
            reject(&SAS.replace("not%2Ba%2freal+signature%3D", signature));
        }
    }

    #[test]
    fn every_required_setting_must_be_present_and_credential_modes_cannot_mix() {
        let key = STANDARD.encode("not-a-real-key");
        let azure_key = [("AZURE_STORAGE_ACCOUNT_KEY", key.as_str())];
        for (base, credentials, other) in [
            (S3, AWS_KEYS, AWS_ROLE),
            (S3, AWS_ROLE, AWS_KEYS),
            (AZURE, AZURE_IDENTITY, &azure_key[..]),
            (AZURE, &azure_key[..], AZURE_IDENTITY),
            (AZURE, AZURE_SAS, AZURE_IDENTITY),
            (AZURE, AZURE_SAS, &azure_key[..]),
        ] {
            let vars = [base, credentials].concat();
            for (name, _) in &vars {
                let mut missing = vars.clone();
                missing.retain(|(k, _)| k != name);
                assert!(select(&missing).is_err(), "missing {name}");
                missing.push((name, ""));
                assert!(select(&missing).is_err(), "empty {name}");
            }
            for field in other {
                assert!(select(&[vars.as_slice(), &[*field]].concat()).is_err(), "mixed in {}", field.0);
            }
        }
        assert!(select(&[S3, AWS_ROLE, &[("AWS_SESSION_TOKEN", "not-a-real-token")]].concat()).is_err());
        let invalid = [("AZURE_STORAGE_ACCOUNT_KEY", "not-a-real-key")];
        let error = select(&[AZURE, &invalid].concat()).map(|_| ()).unwrap_err();
        assert!(!error.contains("not-a-real-key"));
    }

    #[test]
    fn no_fallback_credentials_or_settings_for_another_backend() {
        assert!(select(&[S3, &[("AWS_PROFILE", "default")]].concat()).is_err());
        assert!(select(&[AZURE, &[("AZURE_USE_AZURE_CLI", "true")]].concat()).is_err());
        // Unselected provider variables are ignored; explicit moot settings are not.
        assert!(select(&[S3, AWS_KEYS, AZURE_IDENTITY, AZURE_SAS].concat()).is_ok());
        assert!(select(&[AZURE, AZURE_IDENTITY, AWS_KEYS].concat()).is_ok());
        let key = STANDARD.encode("not-a-real-key");
        for field in [
            ("MOOT_AZURE_CONTAINER", "another"),
            ("MOOT_AZURE_STORAGE_ACCOUNT_NAME", "another"),
            ("MOOT_AZURE_STORAGE_ACCOUNT_KEY", key.as_str()),
            ("MOOT_AZURE_SAS_TOKEN", SAS),
            ("MOOT_AZURE_TENANT_ID", "not-a-real-tenant"),
            ("MOOT_AZURE_CLIENT_ID", "not-a-real-client"),
            ("MOOT_AZURE_FEDERATED_TOKEN_FILE", "/not-a-real-token"),
        ] {
            assert!(select(&[S3, AWS_KEYS, &[field]].concat()).is_err(), "{}", field.0);
            assert!(select(&[field]).is_err(), "{}", field.0);
        }
        for field in [
            ("MOOT_S3_BUCKET", "another"),
            ("MOOT_S3_REGION", "eu-west-1"),
            ("MOOT_S3_ACCESS_KEY_ID", "not-a-real-id"),
            ("MOOT_S3_SECRET_ACCESS_KEY", "not-a-real-secret"),
            ("MOOT_S3_SESSION_TOKEN", "not-a-real-token"),
            ("MOOT_S3_ROLE_ARN", "not-a-real-role"),
            ("MOOT_S3_WEB_IDENTITY_TOKEN_FILE", "/not-a-real-token"),
        ] {
            assert!(select(&[AZURE, AZURE_IDENTITY, &[field]].concat()).is_err(), "{}", field.0);
            assert!(select(&[field]).is_err(), "{}", field.0);
        }
    }

    #[test]
    fn reject_unsafe_names_before_building_urls_or_object_paths() {
        for value in [".", "../other", "two/parts", "a.b", "-x", "x-", "A", "é", &"a".repeat(64)] {
            assert!(select(&[S3, AWS_KEYS, &[("MOOT_UPLOAD_PREFIX", value)]].concat()).is_err());
        }
        for bucket in ["ab", "a..b", "a/b", "1.2.3.4", "xn--test", "name--x-s3", "name-s3alias"] {
            assert!(check_setting("s3_bucket", bucket).is_err());
        }
        assert!(check_setting("s3_region", "us-gov-west-1").is_ok());
        for region in ["us", "EU-west-1", "eu--1", "eu-west-0", "us-east-1/", "us-east-1.example.com"] {
            assert!(check_setting("s3_region", region).is_err());
        }
        for name in ["s3_role_arn", "s3_web_identity_token_file", "azure_client_id", "azure_federated_token_file"] {
            for value in ["", " leading", "trailing ", "two\nlines", "a\0b"] {
                assert!(check_setting(name, value).is_err(), "{name}");
            }
        }
        for (name, value) in [
            ("MOOT_AZURE_CONTAINER", "file--store"),
            ("MOOT_AZURE_CONTAINER", "ab"),
            ("AZURE_STORAGE_ACCOUNT_NAME", "a.b"),
            ("AZURE_STORAGE_ACCOUNT_NAME", "not-an-account"),
            ("AZURE_STORAGE_ACCOUNT_NAME", "team@elsewhere/"),
            ("AZURE_TENANT_ID", "../other"),
        ] {
            assert!(select(&[AZURE, AZURE_IDENTITY, &[(name, value)]].concat()).is_err());
        }
    }
}
