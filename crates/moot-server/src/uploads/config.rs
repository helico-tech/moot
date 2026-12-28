//! Read only the selected provider's settings. Never format a client or a builder: their Debug output can include keys.

use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use object_store::aws::{AmazonS3Builder, AmazonS3ConfigKey};
use object_store::azure::MicrosoftAzureBuilder;
use object_store::client::{HttpClient, HttpConnector, HttpError, HttpRequest, HttpResponse, HttpService};
use object_store::{ClientOptions, RetryConfig};

use super::Target;

pub(super) fn configured(env: &dyn Fn(&str) -> Option<OsString>) -> Result<Option<Target>, &'static str> {
    Environment(env).select()
}

struct Environment<'a>(&'a dyn Fn(&str) -> Option<OsString>);

impl Environment<'_> {
    fn get(&self, name: &str) -> Result<Option<String>, &'static str> {
        let Some(value) = (self.0)(name) else { return Ok(None) };
        let text = value.into_string().map_err(|_| "Upload settings need UTF-8 text.")?;
        if text.is_empty() || text.trim() != text || text.contains(char::is_control) {
            return Err("An upload setting is empty or has extra white space or control characters.");
        }
        Ok(Some(text))
    }

    fn select(&self) -> Result<Option<Target>, &'static str> {
        let backend = self.get("MOOT_UPLOADS")?;
        let prefix = self.get("MOOT_UPLOAD_PREFIX")?;
        let bucket = self.get("MOOT_S3_BUCKET")?;
        let container = self.get("MOOT_AZURE_CONTAINER")?;
        let backend = backend.as_deref().unwrap_or("local");
        match backend {
            "local" if prefix.is_none() && bucket.is_none() && container.is_none() => return Ok(None),
            "local" => return Err("Local uploads take no MOOT_UPLOAD_PREFIX, MOOT_S3_BUCKET or MOOT_AZURE_CONTAINER."),
            "s3" if container.is_some() => return Err("Take MOOT_AZURE_CONTAINER away for S3 uploads."),
            "azure" if bucket.is_some() => return Err("Take MOOT_S3_BUCKET away for Azure uploads."),
            "s3" | "azure" => {}
            _ => return Err("Set MOOT_UPLOADS to local, s3 or azure."),
        }
        let prefix = prefix
            .filter(|p| label(p))
            .ok_or("Set MOOT_UPLOAD_PREFIX to 1 to 63 lower-case letters or digits, with hyphens only inside.")?;
        if backend == "s3" {
            let bucket = bucket.filter(|b| bucket_name(b)).ok_or("Set MOOT_S3_BUCKET to an S3 bucket name.")?;
            self.s3(bucket, prefix).map(Some)
        } else {
            let container = container
                .filter(|c| c.len() >= 3 && label(c) && !c.contains("--"))
                .ok_or("Set MOOT_AZURE_CONTAINER to an Azure container name.")?;
            self.azure(container, prefix).map(Some)
        }
    }

    fn s3(&self, bucket: String, prefix: String) -> Result<Target, &'static str> {
        if ["AWS_ENDPOINT_URL", "AWS_ENDPOINT_URL_S3", "AWS_ENDPOINT_URL_STS", "AWS_ENDPOINT"]
            .iter()
            .any(|name| (self.0)(name).is_some())
        {
            return Err("S3 uploads cannot use a custom endpoint.");
        }
        let region = self.get("AWS_REGION")?.filter(|r| region_name(r)).ok_or("Set AWS_REGION to an AWS region.")?;
        let location = format!("s3/{region}/{bucket}/{prefix}");
        let builder = AmazonS3Builder::new()
            .with_region(region)
            .with_bucket_name(bucket)
            .with_http_connector(ProviderHttp)
            .with_retry(retries());
        let builder = match (
            self.get("AWS_ACCESS_KEY_ID")?,
            self.get("AWS_SECRET_ACCESS_KEY")?,
            self.get("AWS_SESSION_TOKEN")?,
            self.get("AWS_ROLE_ARN")?,
            self.get("AWS_WEB_IDENTITY_TOKEN_FILE")?,
        ) {
            (Some(id), Some(secret), token, None, None) => {
                let builder = builder.with_access_key_id(id).with_secret_access_key(secret);
                if let Some(token) = token { builder.with_token(token) } else { builder }
            }
            (None, None, None, Some(role), Some(file)) => builder
                .with_config(AmazonS3ConfigKey::RoleArn, role)
                .with_config(AmazonS3ConfigKey::WebIdentityTokenFile, file),
            _ => {
                return Err("Set AWS_ACCESS_KEY_ID and AWS_SECRET_ACCESS_KEY (optionally AWS_SESSION_TOKEN), or \
                             AWS_ROLE_ARN and AWS_WEB_IDENTITY_TOKEN_FILE, not both.");
            }
        };
        let client = builder.build().map_err(|_| "Could not set up S3 uploads.")?;
        Ok(Target { client: Arc::new(client), location, prefix })
    }

    fn azure(&self, container: String, prefix: String) -> Result<Target, &'static str> {
        if ["AZURE_STORAGE_ENDPOINT", "AZURE_ENDPOINT"].iter().any(|name| (self.0)(name).is_some()) {
            return Err("Azure uploads cannot use a custom endpoint.");
        }
        let account = self
            .get("AZURE_STORAGE_ACCOUNT_NAME")?
            .filter(|a| (3..=24).contains(&a.len()) && a.bytes().all(lower_or_digit))
            .ok_or("Set AZURE_STORAGE_ACCOUNT_NAME to an Azure storage account name.")?;
        let location = format!("azure/{account}/{container}/{prefix}");
        let builder = MicrosoftAzureBuilder::new()
            .with_account(account)
            .with_container_name(container)
            .with_http_connector(ProviderHttp)
            .with_retry(retries());
        let builder = match (
            self.get("AZURE_STORAGE_ACCOUNT_KEY")?,
            self.get("AZURE_TENANT_ID")?,
            self.get("AZURE_CLIENT_ID")?,
            self.get("AZURE_FEDERATED_TOKEN_FILE")?,
        ) {
            (Some(key), None, None, None) => builder.with_credential_type("access_key").with_access_key(key),
            (None, Some(tenant), Some(id), Some(file)) => {
                // The client puts the tenant directly into the token URL.
                if !tenant.to_ascii_lowercase().split('.').all(label) {
                    return Err("Set AZURE_TENANT_ID to an Azure tenant id.");
                }
                builder
                    .with_credential_type("workload_identity")
                    .with_tenant_id(tenant)
                    .with_client_id(id)
                    .with_federated_token_file(file)
            }
            _ => {
                return Err("Set AZURE_STORAGE_ACCOUNT_KEY or AZURE_TENANT_ID, AZURE_CLIENT_ID and \
                             AZURE_FEDERATED_TOKEN_FILE, not both.");
            }
        };
        let client = builder.build().map_err(|_| "Could not set up Azure uploads. Check the account key if set.")?;
        Ok(Target { client: Arc::new(client), location, prefix })
    }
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
    use base64::{Engine, engine::general_purpose::STANDARD};

    use super::*;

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
    const AZURE_IDENTITY: &[(&str, &str)] = &[
        ("AZURE_TENANT_ID", "not-a-real-tenant"),
        ("AZURE_CLIENT_ID", "not-a-real-client"),
        ("AZURE_FEDERATED_TOKEN_FILE", "/not-a-real-token"),
    ];

    fn select(vars: &[(&str, &str)]) -> Result<Option<Target>, &'static str> {
        Environment(&|name| vars.iter().rev().find(|(k, _)| *k == name).map(|(_, v)| OsString::from(v))).select()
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

            let invalid = Environment(&|name| (name == "MOOT_UPLOADS").then(|| OsString::from_vec(vec![0xff])));
            assert!(invalid.select().is_err());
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
        for credentials in [AZURE_IDENTITY, &[("AZURE_STORAGE_ACCOUNT_KEY", key.as_str())]] {
            let target = select(&[AZURE, credentials].concat()).unwrap().unwrap();
            assert_eq!(target.location, "azure/team123/team-uploads/team-1");
            assert_eq!(target.prefix, "team-1");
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
    fn no_other_backend_or_endpoint() {
        assert!(select(&[S3, &[("AWS_PROFILE", "default")]].concat()).is_err());
        assert!(select(&[AZURE, &[("AZURE_USE_AZURE_CLI", "true")]].concat()).is_err());
        for name in ["MOOT_AZURE_CONTAINER", "AWS_ENDPOINT_URL", "AWS_ENDPOINT_URL_S3", "AWS_ENDPOINT_URL_STS"] {
            assert!(select(&[S3, AWS_KEYS, &[(name, "another")]].concat()).is_err());
        }
        for name in ["MOOT_S3_BUCKET", "AZURE_STORAGE_ENDPOINT"] {
            assert!(select(&[AZURE, AZURE_IDENTITY, &[(name, "another")]].concat()).is_err());
        }
    }

    #[test]
    fn reject_unsafe_names_before_building_urls_or_object_paths() {
        for value in [".", "../other", "two/parts", "a.b", "-x", "x-", "A", "é", &"a".repeat(64)] {
            assert!(select(&[S3, AWS_KEYS, &[("MOOT_UPLOAD_PREFIX", value)]].concat()).is_err());
        }
        for bucket in ["ab", "a..b", "a/b", "1.2.3.4", "xn--test", "name--x-s3", "name-s3alias"] {
            assert!(!bucket_name(bucket));
        }
        assert!(region_name("us-gov-west-1"));
        for region in ["us", "EU-west-1", "eu--1", "eu-west-0", "us-east-1/", "us-east-1.example.com"] {
            assert!(!region_name(region));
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
