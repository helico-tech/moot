//! One real server, then a second process reading what the first saved.
//! Run each ignored case separately, with a new cluster and a fresh disposable prefix where needed.

use std::env;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use super::*;

#[tokio::test]
async fn sqlite_local() {
    round_trip("sqlite", "local").await;
}

#[tokio::test]
#[ignore = "scripts/test-postgres.sh cargo test -p moot --test cli -- --ignored --exact storage::postgres_local"]
async fn postgres_local() {
    round_trip("postgres", "local").await;
}

#[tokio::test]
#[ignore = "needs TEST_MOOT_STORAGE_CASE=sqlite_s3 and a private S3 test prefix"]
async fn sqlite_s3() {
    round_trip("sqlite", "s3").await;
}

#[tokio::test]
#[ignore = "needs TEST_MOOT_STORAGE_CASE=sqlite_azure and a private Azure test prefix"]
async fn sqlite_azure() {
    round_trip("sqlite", "azure").await;
}

#[tokio::test]
#[ignore = "only inside scripts/storage/docker.sh with disposable Azurite credentials"]
async fn sqlite_azure_sas() {
    assert!(Path::new("/usr/local/share/ca-certificates/moot-test.crt").is_file());
    assert!(env::var_os("AZURE_STORAGE_ACCOUNT_KEY").is_none());
    assert!(required("TEST_MOOT_AZURE_STORAGE_ACCOUNT_NAME") == "mootstorage");
    assert!(required("TEST_MOOT_AZURE_CONTAINER") == "moot-files");
    round_trip("sqlite", "azure_sas").await;
}

#[tokio::test]
#[ignore = "needs scripts/test-postgres.sh, TEST_MOOT_STORAGE_CASE=postgres_s3 and a private S3 test prefix"]
async fn postgres_s3() {
    round_trip("postgres", "s3").await;
}

#[tokio::test]
#[ignore = "needs scripts/test-postgres.sh, TEST_MOOT_STORAGE_CASE=postgres_azure and a private Azure test prefix"]
async fn postgres_azure() {
    round_trip("postgres", "azure").await;
}

fn postgres_url() -> String {
    let host = env::var("PGHOST").expect("run with scripts/test-postgres.sh");
    let suffix = host.strip_prefix("/tmp/moot-pg.").expect("not the helper's socket folder");
    assert!(suffix.len() == 10 && suffix.bytes().all(|b| b.is_ascii_alphanumeric()));
    assert!(env::var("PGUSER").as_deref() == Ok("postgres"));
    format!("postgresql:///postgres?user=postgres&host={host}&sslmode=disable")
}

fn required(name: &str) -> String {
    env::var(name).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| panic!("Set {name}."))
}

fn check_refusal(command: &mut Command, reason: &str) {
    let out = must_end(command);
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    assert!(text(out.stderr).contains(reason), "expected: {reason}");
}

fn check_read_only_sas(serve: &mut Command) {
    serve.env("MOOT_UPLOAD_INIT", "1").env("MOOT_AZURE_SAS_TOKEN", required("TEST_MOOT_AZURE_READ_ONLY_SAS_TOKEN"));
    // Unlike must_end, never print the process output on timeout: a provider error could contain the query.
    let mut child = serve.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > Duration::from_secs(10) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("a read-only SAS did not prevent startup");
        }
        thread::sleep(Duration::from_millis(10));
    }
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(out.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Cannot check the upload store."));
    assert!(!stderr.contains("sig="));
}

/// The Postgres helper clears MOOT_* settings. Never take a deployment's target or pass on its whole environment.
fn remote_settings(database: &str, uploads: &str, sas: bool, serve: &mut Command) -> Vec<(&'static str, String)> {
    let case = if sas { "sqlite_azure_sas".into() } else { format!("{database}_{uploads}") };
    assert!(required("TEST_MOOT_STORAGE_CASE") == case, "Set TEST_MOOT_STORAGE_CASE={case}.");
    assert!(required("TEST_MOOT_UPLOADS") == uploads, "Set TEST_MOOT_UPLOADS={uploads}.");
    assert!(required("TEST_MOOT_UPLOAD_INIT") == "1", "Set TEST_MOOT_UPLOAD_INIT=1.");
    let prefix = required("TEST_MOOT_UPLOAD_PREFIX");
    assert!(prefix.starts_with("moot-test-"), "Use a fresh disposable moot-test- prefix.");

    // Outside Azurite's SAS case the destination must be refused before reading real credentials.
    let mut vars = vec![("MOOT_UPLOAD_PREFIX", prefix)];
    let credentials: &[&str] = match uploads {
        "s3" => {
            vars.push(("MOOT_S3_BUCKET", required("TEST_MOOT_S3_BUCKET")));
            vars.push(("AWS_REGION", required("TEST_MOOT_AWS_REGION")));
            serve.env("AWS_ACCESS_KEY_ID", "not-a-real-key").env("AWS_SECRET_ACCESS_KEY", "not-a-real-secret");
            &[
                "AWS_ACCESS_KEY_ID",
                "AWS_SECRET_ACCESS_KEY",
                "AWS_SESSION_TOKEN",
                "AWS_ROLE_ARN",
                "AWS_WEB_IDENTITY_TOKEN_FILE",
            ]
        }
        "azure" => {
            vars.push(("MOOT_AZURE_CONTAINER", required("TEST_MOOT_AZURE_CONTAINER")));
            vars.push(("AZURE_STORAGE_ACCOUNT_NAME", required("TEST_MOOT_AZURE_STORAGE_ACCOUNT_NAME")));
            if sas {
                check_read_only_sas(serve.envs(vars.iter().map(|(key, value)| (*key, value))));
                vars.push(("MOOT_AZURE_SAS_TOKEN", required("TEST_MOOT_AZURE_SAS_TOKEN")));
                return vars;
            }
            serve.env("AZURE_STORAGE_ACCOUNT_KEY", STANDARD.encode("not-a-real-key"));
            &["AZURE_STORAGE_ACCOUNT_KEY", "AZURE_TENANT_ID", "AZURE_CLIENT_ID", "AZURE_FEDERATED_TOKEN_FILE"]
        }
        _ => unreachable!(),
    };
    serve.envs(vars.iter().map(|(key, value)| (*key, value)));
    let why = "New remote uploads need an empty prefix.";
    if database == "postgres" {
        // Create the schemas so their absence cannot mask the refusal on an ordinary start.
        check_refusal(serve.env("MOOT_POSTGRES_INIT", "1"), why);
        serve.env_remove("MOOT_POSTGRES_INIT");
    }
    check_refusal(serve, why);
    for &name in credentials {
        match env::var(name) {
            Ok(value) => vars.push((name, value)),
            Err(env::VarError::NotPresent) => {}
            Err(_) => panic!("{name} needs UTF-8 text."),
        }
    }
    vars
}

async fn round_trip(database: &str, uploads: &str) {
    let sas = uploads == "azure_sas";
    let uploads = if sas { "azure" } else { uploads };
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let mut data = tempfile::tempdir_in(home).unwrap();
    let args = ["--data", data.path().to_str().unwrap()];
    let postgres = database == "postgres";
    let remote = uploads != "local";
    let url = postgres.then(postgres_url);
    let mut db = vec![("MOOT_DATABASE", database)];
    if let Some(url) = &url {
        db.push(("MOOT_POSTGRES_URL", url.as_str()));
    }
    let mut serve = moot(home);
    serve.args(["serve", "--addr", "127.0.0.1:0"]).args(args).envs(db.iter().copied()).env("MOOT_UPLOADS", uploads);
    let settings = if remote {
        remote_settings(database, uploads, sas, &mut serve)
    } else {
        if postgres {
            check_refusal(&mut serve, "The Postgres server schema is missing.");
        }
        Vec::new()
    };
    let mut env = db.clone();
    env.push(("MOOT_UPLOADS", uploads));
    if remote {
        // The JSON readiness check does not echo the process log on failure.
        env.push(("MOOT_LOG_FORMAT", "json"));
        env.extend(settings.iter().map(|(key, value)| (*key, value.as_str())));
    }
    // Remote Postgres cases already created the schemas with MOOT_POSTGRES_INIT during the refusal check.
    let mut first = env.clone();
    let mut start = args.to_vec();
    if postgres {
        start.push(if remote { "--upload-init" } else { "--postgres-init" });
    } else if remote {
        first.push(("MOOT_UPLOAD_INIT", "1"));
    }
    let server = Server::start_ready(home, &start, &first);
    let link = |command: &[&str]| {
        let mut link = moot(home);
        link.args(command).args(args).envs(db.iter().copied()).env("MOOT_ADDR", server.addr());
        let (code, url, _) = run_in(&mut link, &[("MOOT_POSTGRES_INIT", "1"), ("MOOT_UPLOAD_INIT", "1")]);
        assert_eq!(code, Some(0));
        url.trim_end().to_string()
    };
    let setup = open_setup_link(&server, &link(&["setup-link"])).await;
    assert_eq!(setup.status(), 200);
    let cookie = setup.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap();
    let check = post(&server, "server.check", cookie, "{}".into()).await;
    assert_eq!(check.status(), 200);
    let check: Value = check.json().await.unwrap();
    let report = check.to_string();
    assert!(!report.contains(home.to_str().unwrap()) && !report.contains("postgresql://"));
    let sources = check["settings"]["settings"].as_array().unwrap();
    let has = |name, source| sources.contains(&json!({"name": name, "source": source}));
    if postgres {
        assert!(has("postgres_url_file", "MOOT_POSTGRES_URL"));
        assert!(!report.contains("/tmp/moot-pg."));
    }
    if sas {
        assert!(has("azure_sas_token_file", "MOOT_AZURE_SAS_TOKEN"));
        assert!(!report.contains("sig="));
    }
    if remote {
        assert!(has("upload_init", if postgres { "--upload-init" } else { "MOOT_UPLOAD_INIT" }));
        assert!(!report.contains(&required("TEST_MOOT_UPLOAD_PREFIX")));
    } else if postgres {
        assert!(has("postgres_init", "--postgres-init"));
    }
    let key = token(&server, cookie).await;
    let url = link(&["sign-in-link", "sanne"]);
    let secret = url.strip_prefix(&format!("{}/link#", server.url())).unwrap();
    let used = post(&server, "auth.use_link", "", json!({"token": secret}).to_string()).await;
    assert_eq!(used.status(), 200);
    let sign_in = |server: &Server| {
        assert_eq!(login(home, &format!("{}/stroopwafel", server.url()), &key).0, Some(0));
    };
    sign_in(&server);

    let json = |args: &[&str]| {
        let (code, stdout, _) = run(home, &[args, &["--json"]].concat());
        assert_eq!(code, Some(0), "{args:?}");
        serde_json::from_str::<Value>(&stdout).unwrap()
    };
    let mut bytes = b"%PDF-1.7\n\x00\xffStroopwafel Software\n".to_vec();
    if remote {
        // Cross the 8 MiB multipart boundary and verify the short final part too.
        bytes.resize(8 * 1024 * 1024, 42);
        bytes.extend_from_slice(b"end of plan");
    }
    fs::write(home.join("plan.pdf"), &bytes).unwrap();
    let channel = if sas {
        let created = json(&["channel", "create", "plans", "--kind", "private"]);
        assert_eq!(created["kind"], "private");
        "plans"
    } else {
        "general"
    };
    let sent = json(&["send", channel, "The new plan.", "--files", "plan.pdf"]);
    let message = sent["id"].as_i64().unwrap().to_string();
    let file = sent["files"][0]["id"].as_i64().unwrap().to_string();
    if sas {
        let path = format!("/stroopwafel/files/{file}/plan.pdf");
        assert!(sent["files"][0]["url"] == path);
        let anonymous = reqwest::get(format!("{}{path}", server.url())).await.unwrap();
        assert_eq!(anonymous.status(), 401);
    }
    let read_back = |path: &str| {
        let shown = json(&["message", "show", &message]);
        assert_eq!(shown["id"], sent["id"]);
        assert_eq!(shown["text"], "The new plan.");
        assert_eq!(shown["files"][0]["id"], sent["files"][0]["id"]);
        let saved = json(&["file", "download", &file, path]);
        assert_eq!(saved["file"]["id"], sent["files"][0]["id"]);
        assert!(fs::read(home.join(path)).unwrap() == bytes, "download differs: {path}");
    };
    let stop = async |server: Server| {
        let (status, stdout, log) = server.end("-TERM").await;
        assert!(status.success());
        if sas {
            assert!(!stdout.contains("sig=") && !log.contains("sig="));
        }
    };
    read_back("before.pdf");
    stop(server).await;

    if postgres && remote {
        // Drop the original folder, including its instance marker, before the next process starts.
        data = tempfile::tempdir_in(home).unwrap();
    }
    if sas {
        let mut file = tempfile::NamedTempFile::new_in(home).unwrap();
        writeln!(file, "?{}", required("TEST_MOOT_AZURE_SAS_TOKEN")).unwrap();
        file.persist(home.join("azure-sas")).unwrap();
        env.retain(|(name, _)| *name != "MOOT_AZURE_SAS_TOKEN");
        env.push(("MOOT_AZURE_SAS_TOKEN_FILE", "azure-sas"));
    }
    let server = Server::start_ready(home, &["--data", data.path().to_str().unwrap()], &env);
    sign_in(&server);
    read_back("after.pdf");
    stop(server).await;
}
