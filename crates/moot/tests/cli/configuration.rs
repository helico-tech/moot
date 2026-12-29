//! The startup settings as the installed command sees them (ADR 0014).

use super::*;

/// The formula supplies only a log path. A separate shell must see the same server without it.
#[test]
fn homebrew_service_and_shell_share_the_settings_file() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    let file = dir.join(".config/moot/config.toml");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "data = \"~/team\"\nurl = \"https://chat.example.com\"\nlog_file = \"~/other.log\"\n").unwrap();
    let log = dir.join("var/log/moot/moot.log");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    let env = [("MOOT_LOG_FILE", log.to_str().unwrap())];
    let (code, page, _) = run_in(moot(dir).args(["config", "--config"]).arg(&file), &env);
    assert_eq!(code, Some(0));
    assert!(page.contains("# MOOT_LOG_FILE") && !page.contains("other.log"));
    for _ in 0..2 {
        let server = Server::start_ready(dir, &[], &env);
        let (code, link, _) = run(dir, &["setup-link"]);
        assert_eq!(code, Some(0));
        assert!(link.starts_with("https://chat.example.com/setup#"));
        server.stop_and_read();
        assert!(dir.join("team/server.db").is_file() && log.is_file() && !dir.join("other.log").exists());
    }
}

#[test]
fn a_truncated_file_cannot_select_local_storage() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path();
    for contents in ["", " \t\n"] {
        fs::write(dir.join("config.toml"), contents).unwrap();
        for command in ["config", "serve"] {
            let out = must_end(moot(dir).args([
                command,
                "--config",
                "config.toml",
                "--data",
                "data",
                "--log-file",
                "test.log",
                "--addr",
                "127.0.0.1:0",
            ]));
            assert_eq!(out.status.code(), Some(2));
            assert!(text(out.stderr).contains("is empty"));
            assert!(!dir.join("data").exists() && !dir.join("test.log").exists());
        }
    }
}

#[test]
fn custom_endpoints_are_rejected_only_for_the_selected_provider() {
    let home = tempfile::tempdir().unwrap();
    let s3 = [
        ("MOOT_UPLOADS", "s3"),
        ("MOOT_S3_BUCKET", "example-uploads"),
        ("AWS_REGION", "eu-west-1"),
        ("AWS_ACCESS_KEY_ID", "not-a-real-id"),
        ("AWS_SECRET_ACCESS_KEY", "not-a-real-key"),
    ];
    let azure = [
        ("MOOT_UPLOADS", "azure"),
        ("MOOT_AZURE_CONTAINER", "example-uploads"),
        ("AZURE_STORAGE_ACCOUNT_NAME", "exampleaccount"),
        ("AZURE_TENANT_ID", "example.invalid"),
        ("AZURE_CLIENT_ID", "not-a-real-client"),
        ("AZURE_FEDERATED_TOKEN_FILE", "/run/secrets/example-token"),
    ];
    for (vars, names, other) in [
        (
            &s3[..],
            &["AWS_ENDPOINT_URL", "AWS_ENDPOINT_URL_S3", "AWS_ENDPOINT_URL_STS", "AWS_ENDPOINT"][..],
            "AZURE_ENDPOINT",
        ),
        (&azure[..], &["AZURE_STORAGE_ENDPOINT", "AZURE_ENDPOINT"][..], "AWS_ENDPOINT_URL"),
    ] {
        let check = |name: &str, value: &str| {
            run_in(
                moot(home.path()).args(["config", "--upload-prefix", "example"]).envs(vars.iter().copied()),
                &[(name, value)],
            )
        };
        assert_eq!(check(other, "").0, Some(0));
        for name in names {
            for value in ["", "https://example.invalid"] {
                let (code, page, why) = check(name, value);
                assert_eq!((code, page.as_str()), (Some(2), ""), "{name}: {why}");
                assert!(why.contains("custom endpoint") && !why.contains("example.invalid"));
            }
        }
    }
}

const FIRST_START: [(&str, &str); 2] =
    [("--postgres-init", "MOOT_POSTGRES_INIT"), ("--upload-init", "MOOT_UPLOAD_INIT")];

#[test]
fn flags_of_each_command() {
    let home = tempfile::tempdir().unwrap();
    let all: Vec<_> = moot_server::settings::ALL.iter().map(|setting| format!("--{}", setting.option())).collect();
    let link = ["--addr", "--url", "--data", "--database", "--postgres-url-file"];
    for name in ["serve", "config", "setup-link", "sign-in-link"] {
        let mut command = moot(home.path());
        command.args([name, "--config", "settings.toml"]);
        let accepts = |flag: &str| !name.ends_with("-link") || link.contains(&flag);
        for flag in all.iter().filter(|flag| accepts(flag)) {
            command.arg(flag).arg("value");
        }
        if name == "serve" {
            command.args(FIRST_START.map(|(flag, _)| flag));
        }
        // Parse the options but stop before resolution: some of these settings are mutually exclusive.
        let (code, help, why) = run_in(command.arg("--help"), &[]);
        assert_eq!(code, Some(0), "{name}: {why}");
        for flag in &all {
            assert_eq!(help.split_whitespace().any(|word| word == flag), accepts(flag), "{name} {flag}");
        }
        for (flag, _) in FIRST_START {
            assert_eq!(help.split_whitespace().any(|word| word == flag), name == "serve", "{name} {flag}");
        }
    }
}

#[test]
fn first_start_switches_are_only_for_serve_and_never_toml() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    for (flag, _) in FIRST_START {
        for args in
            [&["config"][..], &["setup-link"], &["sign-in-link", "mia"], &["serve", "--demo", "--addr", "127.0.0.1:0"]]
        {
            let out = must_end(moot(home).args(args).arg(flag));
            let why = text(out.stderr);
            assert_eq!((out.status.code(), text(out.stdout).as_str()), (Some(2), ""), "{args:?}: {why}");
            assert!(why.contains(flag), "{why}");
            if args.contains(&"--demo") {
                assert!(why.contains("--demo"), "{why}");
            }
        }
        let key = flag.trim_start_matches("--").replace('-', "_");
        fs::write(home.join("config.toml"), format!("{key} = 1\n")).unwrap();
        let (code, page, why) = run(home, &["config", "--config", "config.toml"]);
        assert_eq!((code, page.as_str()), (Some(2), ""));
        assert!(why.contains(&key) && why.contains("no setting"), "{why}");
    }
}

#[test]
fn first_start_switches_refuse_local_storage_and_do_not_hide_invalid_environment_values() {
    let home = tempfile::tempdir().unwrap();
    for (flag, variable) in FIRST_START {
        let mut command = moot(home.path());
        command.args(["serve", "--addr", "127.0.0.1:0", "--data", "data", "--log-file", "server.log", flag]);
        let out = must_end(&mut command);
        assert_eq!(out.status.code(), Some(2), "{flag}: {}", text(out.stderr));
        for value in ["", "0", "not-a-real-flag"] {
            let out = must_end(command.env(variable, value));
            let why = text(out.stderr);
            assert_eq!((out.status.code(), text(out.stdout).as_str()), (Some(2), ""), "{flag}: {why}");
            assert!(why.contains(&format!("{variable} takes 1")) && !why.contains("not-a-real"), "{why}");
        }
    }
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn demo_and_links_ignore_even_invalid_first_start_variables() {
    let home = tempfile::tempdir().unwrap();
    let env = [("MOOT_POSTGRES_INIT", "not-a-real-flag"), ("MOOT_UPLOAD_INIT", "0")];
    let log = Server::start_ready(home.path(), &["--demo"], &env).stop_and_read();
    assert!(!log.contains("not-a-real-flag"));
    for args in [&["setup-link"][..], &["sign-in-link", "mia"]] {
        let (code, page, why) = run_in(moot(home.path()).args(args).args(["--data", "data"]), &env);
        assert_eq!((code, page.as_str()), (Some(4), ""), "{why}");
        assert!(why.contains("There is no moot in") && !why.contains("not-a-real-flag"), "{why}");
    }
    assert!(!home.path().join("data").exists());
}

#[test]
fn config_checks_the_same_storage_example_three_ways() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let file = home.join("connection");
    fs::write(&file, "postgresql://moot:not-a-real-password@db.example.invalid/team\n").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let example = [
        ("database", "postgres"),
        ("postgres_url_file", file.to_str().unwrap()),
        ("uploads", "s3"),
        ("upload_prefix", "harbour"),
        ("s3_bucket", "example-private-uploads"),
        ("s3_region", "eu-west-1"),
    ];
    let mut toml = String::new();
    let mut env = moot(home);
    let mut flags = moot(home);
    env.arg("config");
    flags.arg("config").env("MOOT_DATABASE", "sqlite").env("MOOT_POSTGRES_URL_FILE", "missing");
    for (key, value) in example {
        toml.push_str(&format!("{key} = \"{value}\"\n"));
        env.env(format!("MOOT_{}", key.to_uppercase()), value);
        flags.arg(format!("--{}", key.replace('_', "-"))).arg(value);
    }
    fs::write(home.join("example.toml"), &toml).unwrap();
    let check = |command: &mut Command, source: fn(usize, &str) -> String| {
        let keys = [("AWS_ACCESS_KEY_ID", "not-a-real-key"), ("AWS_SECRET_ACCESS_KEY", "not-a-real-secret")];
        let (code, page, why) = run_in(command, &keys);
        assert_eq!((code, why.as_str()), (Some(0), ""));
        assert!(!page.contains("not-a-real") && !page.contains("db.example.invalid"));
        assert_eq!(required_environment(&page), Some("AWS_ACCESS_KEY_ID, AWS_SECRET_ACCESS_KEY"));
        let lines: Vec<_> = page
            .lines()
            .filter(|line| !line.starts_with('#'))
            .map(|line| {
                let (setting, label) = line.rsplit_once(" # ").unwrap();
                (setting.trim_end(), label)
            })
            .collect();
        assert_eq!(lines.len(), example.len());
        for (i, (key, value)) in example.iter().enumerate() {
            let expected = format!("{key} = \"{value}\"");
            let from = source(i + 1, key);
            assert!(lines.contains(&(expected.as_str(), from.as_str())), "{key}: {page}");
        }
    };
    check(moot(home).args(["config", "--config", "example.toml"]), |i, _| format!("line {i}"));
    check(&mut env, |_, key| format!("MOOT_{}", key.to_uppercase()));
    check(&mut flags, |_, key| format!("--{}", key.replace('_', "-")));
    assert_eq!(fs::read_dir(home).unwrap().count(), 2, "config made something");
}

#[test]
fn secrets_are_neither_flags_nor_toml_values() {
    let home = tempfile::tempdir().unwrap();
    let secret = "not-a-real-secret";
    for setting in moot_server::settings::ALL.iter().filter(|setting| setting.secret) {
        let key = setting.name;
        let flag = format!("--{}", key.replace('_', "-"));
        fs::write(home.path().join("secret.toml"), format!("{key} = \"{secret}\"\n")).unwrap();
        for name in ["serve", "config"] {
            for (args, hint) in [([flag.as_str(), secret], flag.clone()), (["--config", "secret.toml"], setting.key())]
            {
                let out = must_end(moot(home.path()).arg(name).args(args));
                let why = text(out.stderr);
                assert_eq!((out.status.code(), text(out.stdout).as_str()), (Some(2), ""), "{why}");
                assert!(why.contains(&hint) && !why.contains(secret), "{why}");
            }
        }
    }
}

#[test]
fn invalid_client_settings_come_before_the_lock_and_log() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let check = || {
        let mut command = moot(home.path());
        command.args(["serve", "--data", "data", "--log-file", "server.log", "--addr", "127.0.0.1:0"]);
        command.args(["--uploads", "azure", "--upload-prefix", "team", "--azure-container", "example-uploads"]);
        command.args(["--azure-storage-account-name", "exampleaccount"]);
        let out = must_end(command.env("AZURE_STORAGE_ACCOUNT_KEY", "not-a-real-key"));
        let why = text(out.stderr);
        assert_eq!(out.status.code(), Some(2), "{why}");
        assert!(why.to_lowercase().contains("azure") && !why.contains("not-a-real-key"), "{why}");
        assert!(!home.path().join("server.log").exists());
    };
    check();
    assert!(!data.exists());
    fs::create_dir(&data).unwrap();
    let lock = File::create(data.join("moot.lock")).unwrap();
    lock.lock().unwrap();
    check();
    assert_eq!(fs::read_dir(data).unwrap().count(), 1);
}

#[test]
fn demo_rejects_explicit_storage_and_login_settings() {
    let home = tempfile::tempdir().unwrap();
    for (flag, value) in [
        ("--database", "sqlite"),
        ("--uploads", "local"),
        ("--s3-region", "eu-west-1"),
        ("--oidc-name", "Harbour ID"),
        ("--oidc-client-secret-file", "missing"),
    ] {
        let out = must_end(moot(home.path()).args(["serve", "--demo", "--addr", "127.0.0.1:0", flag, value]));
        let why = text(out.stderr);
        assert_eq!(out.status.code(), Some(2), "{flag}: {why}");
        assert!(why.contains("--demo") && why.contains(flag), "{why}");
    }
}

#[tokio::test]
async fn links_use_the_database_without_loading_upload_secrets_or_initializing() {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let file = "uploads = 's3'\nupload_prefix = 'team'\ns3_bucket = 'example-uploads'\ns3_region = 'eu-west-1'\n\
                s3_secret_access_key_file = '~/missing'\n";
    fs::write(home.join("links.toml"), file).unwrap();
    let link = |args: &[&str]| {
        let mut command = moot(home);
        command.args(args).args(["--config", "links.toml", "--data", "data", "--database", "sqlite"]);
        run_in(&mut command, &[("MOOT_UPLOAD_INIT", "1"), ("MOOT_POSTGRES_INIT", "1")])
    };
    let setup = &["setup-link"][..];
    let sign_in = &["sign-in-link", "mia"][..];
    for args in [setup, sign_in] {
        let (code, stdout, why) = link(args);
        assert_eq!((code, stdout.as_str()), (Some(4), ""), "{why}");
        let (code, _, why) = link(&[args, &["--uploads", "local"]].concat());
        assert!(code == Some(2) && why.contains("--uploads"), "{why}");
        assert!(!home.join("data").exists());
    }
    let server = Server::start_ready(
        home,
        &["--data", "data", "--database", "sqlite", "--uploads", "local"],
        &[("MOOT_DATABASE", "postgres"), ("MOOT_UPLOADS", "s3")],
    );
    let (code, url, why) = link(setup);
    assert_eq!((code, why.as_str()), (Some(0), ""));
    assert_eq!(set_up(&server, url.trim_end()).await.0, 200);
    let (code, url, why) = link(sign_in);
    assert_eq!((code, why.as_str()), (Some(0), ""));
    assert!(url.starts_with("http://localhost:8484/link#"));
}
