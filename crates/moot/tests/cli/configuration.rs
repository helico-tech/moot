//! The startup settings as the installed command sees them (ADR 0014).

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use moot_server::settings::{self, ALL};

use super::*;

const AZURE_SAS: &str = "sv=2023-11-03&sp=rcwdl&st=2025-01-01T00%3A00%3A00Z&se=2099-01-01T00%3A00%3A00Z\
                         &spr=https&sr=c&sig=not-a-real-signature%3D";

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
    let all: Vec<_> = ALL.iter().map(|setting| format!("--{}", setting.option())).collect();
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
        for args in [
            &["config"][..],
            &["setup-link"],
            &["sign-in-link", "sanne"],
            &["serve", "--demo", "--addr", "127.0.0.1:0"],
        ] {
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
    for args in [&["setup-link"][..], &["sign-in-link", "sanne"]] {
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

fn document(name: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs").join(name)).unwrap()
}

#[test]
fn guide_toml_examples() {
    for path in ["guide.md", "design/release.md", "design/settings.md", "../deploy/compose/README.md"] {
        let guide = document(path);
        let mut lines = guide.lines();
        let mut found = false;
        while lines.any(|line| line.trim() == "```toml") {
            let mut snippet = Vec::new();
            loop {
                let line = lines.next().unwrap_or_else(|| panic!("unclosed TOML example in {path}"));
                if line.trim() == "```" {
                    break;
                }
                snippet.push(line);
            }
            check_example(&snippet.join("\n"));
            found = true;
        }
        assert!(found, "no TOML example in {path}");
    }
}

#[test]
fn generated_config_examples() {
    let sample = document("config.example.toml");
    check_example(&sample);

    // Uncomment all the assignments, then enable only compatible groups at a time.
    let assignments: Vec<_> = sample
        .lines()
        .filter(|line| !line.starts_with("# ") && line.contains(" = \""))
        .map(|line| line.strip_prefix('#').unwrap_or(line))
        .collect();
    let examples = settings::parse(assignments.join("\n").as_bytes()).unwrap();
    let identity = [
        "s3_role_arn",
        "s3_web_identity_token_file",
        "azure_tenant_id",
        "azure_client_id",
        "azure_federated_token_file",
    ];
    for database in ["sqlite", "postgres"] {
        for (uploads, method) in [
            ("local", "none"),
            ("s3", "key"),
            ("s3", "workload"),
            ("azure", "key"),
            ("azure", "sas"),
            ("azure", "workload"),
        ] {
            let mut toml = String::new();
            for setting in ALL {
                let name = setting.name;
                let (value, line) = &examples[name];
                let provider = name.starts_with("s3_") || name.starts_with("azure_");
                let secret_method = if name == "azure_sas_token" { "sas" } else { "key" };
                match name {
                    "database" if value != database => toml.push_str(&format!("database = \"{database}\"")),
                    "uploads" if value != uploads => toml.push_str(&format!("uploads = \"{uploads}\"")),
                    "postgres_url" if database != "postgres" => continue,
                    "upload_prefix" if uploads == "local" => continue,
                    _ if provider && !name.starts_with(uploads) => continue,
                    _ if provider && setting.secret && method != secret_method => continue,
                    _ if method != "workload" && identity.contains(&name) => continue,
                    _ => toml.push_str(assignments[*line - 1]),
                }
                toml.push('\n');
            }
            check_example(&toml);
        }
    }
}

/// Keep the documented settings, but put every path under a private home, including renewable token files.
fn check_example(toml: &str) {
    let home = tempfile::tempdir().unwrap();
    let home = home.path();
    let mut example = settings::parse(toml.as_bytes()).unwrap();
    assert!(!example.is_empty(), "no active settings in {toml}");
    let mut lines: Vec<_> = toml.split('\n').map(String::from).collect();
    let secret = "not-a-real-fixture";
    let azure_key = STANDARD.encode(secret);
    let mut env = moot(home);
    let mut flags = moot(home);
    // Select a comments-only file explicitly, so even release builds ignore /etc/moot/config.toml.
    fs::write(home.join("defaults.toml"), "# defaults\n").unwrap();
    env.args(["config", "--config", "defaults.toml"]);
    flags.args(["config", "--config", "defaults.toml"]);
    for setting in ALL {
        let Some((value, line)) = example.get_mut(setting.name) else { continue };
        if matches!(setting.form, "file" | "folder") {
            let path = home.join(setting.key());
            if setting.secret || setting.name.ends_with("_token_file") {
                let contents = match setting.name {
                    "postgres_url" => format!("postgresql://moot:{secret}@db.example.invalid/team"),
                    "azure_storage_account_key" => azure_key.clone(),
                    "azure_sas_token" => format!("{AZURE_SAS}\n"),
                    _ => secret.into(),
                };
                fs::write(&path, contents).unwrap();
                fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
            }
            *value = path.to_str().unwrap().into();
            lines[*line - 1] = format!("{} = {path:?}", setting.key());
        }
        env.env(setting.variable(), value.as_str());
        flags.arg(format!("--{}", setting.option())).arg(value.as_str());
    }
    fs::write(home.join("example.toml"), lines.join("\n")).unwrap();
    let files = fs::read_dir(home).unwrap().count();
    let check = |command: &mut Command, source: fn(&settings::Setting, usize) -> String| {
        let (code, page, why) = run_in(command, &[]);
        assert_eq!((code, why.as_str()), (Some(0), ""), "{toml}");
        assert!(page.contains("# Offline check"));
        assert!(!page.contains(secret) && !page.contains(&azure_key) && !page.contains("db.example.invalid"));
        assert!(!page.contains("not-a-real-signature") && !page.contains("sv=2023-11-03"));
        assert_eq!(required_environment(&page), None);
        let shown = settings::parse(page.as_bytes()).unwrap();
        assert_eq!(shown.len(), example.len(), "{page}");
        for setting in ALL {
            let Some((value, line)) = example.get(setting.name) else { continue };
            let (actual, at) = &shown[setting.name];
            assert_eq!(actual, value, "{}", setting.key());
            let output = page.lines().nth(*at - 1).unwrap();
            assert_eq!(output.rsplit_once(" # ").unwrap().1, source(setting, *line), "{output}");
        }
        assert_eq!(fs::read_dir(home).unwrap().count(), files, "config created data or a log");
    };
    check(moot(home).args(["config", "--config", "example.toml"]), |_, line| format!("line {line}"));
    check(&mut env, |setting, _| setting.variable());
    check(&mut flags, |setting, _| format!("--{}", setting.option()));
}

#[test]
fn secrets_are_neither_flags_nor_toml_values() {
    let home = tempfile::tempdir().unwrap();
    for setting in ALL.iter().filter(|setting| setting.secret) {
        let key = setting.name;
        let secret = if key == "azure_sas_token" { AZURE_SAS } else { "not-a-real-secret" };
        let flag = format!("--{}", key.replace('_', "-"));
        fs::write(home.path().join("secret.toml"), format!("{key} = \"{secret}\"\n")).unwrap();
        for name in ["serve", "config"] {
            for (args, hint) in [([flag.as_str(), secret], flag.clone()), (["--config", "secret.toml"], setting.key())]
            {
                let out = must_end(moot(home.path()).arg(name).args(args));
                let why = text(out.stderr);
                assert_eq!((out.status.code(), text(out.stdout).as_str()), (Some(2), ""), "{why}");
                assert!(why.contains(&hint) && !why.contains("not-a-real"), "{why}");
            }
        }
    }
}

const AZURE_UPLOADS: [(&str, &str); 4] = [
    ("MOOT_UPLOADS", "azure"),
    ("MOOT_UPLOAD_PREFIX", "team"),
    ("MOOT_AZURE_CONTAINER", "example-uploads"),
    ("MOOT_AZURE_STORAGE_ACCOUNT_NAME", "exampleaccount"),
];

#[test]
fn azure_sas_direct_variables_are_private_and_only_the_selected_alias_counts() {
    let home = tempfile::tempdir().unwrap();
    let config = |vars: &[(&str, &str)]| run_in(moot(home.path()).args(["config", "--data", "data"]), vars);
    let direct = ("MOOT_AZURE_SAS_TOKEN", AZURE_SAS);
    let alias = ("AZURE_STORAGE_SAS_TOKEN", AZURE_SAS);
    let query = format!("?{AZURE_SAS}");
    for vars in [&[direct][..], &[(alias.0, query.as_str())], &[direct, alias]] {
        let (code, page, why) = config(&[&AZURE_UPLOADS[..], vars].concat());
        assert_eq!((code, why.as_str()), (Some(0), ""));
        let source = vars[0].0;
        assert_eq!(required_environment(&page), Some(source));
        let line = page.lines().find(|line| line.starts_with("# azure_sas_token_file ")).unwrap();
        assert!(line.ends_with(&format!("# {source}, not shown")));
        assert!(!page.contains("not-a-real-signature") && !page.contains("sv=2023-11-03"));
    }
    assert_eq!(config(&[alias]), config(&[]));
    let (code, page, why) = config(&[direct]);
    assert_eq!((code, page.as_str()), (Some(2), ""));
    assert!(why.contains("Azure") && !why.contains("not-a-real-signature"));
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn azure_sas_rejects_mixed_credentials_without_disclosing_them() {
    let home = tempfile::tempdir().unwrap();
    let key = STANDARD.encode("not-a-real-key");
    let other = AZURE_SAS.replace("not-a-real-signature", "not-a-real-other");
    let direct = ("MOOT_AZURE_SAS_TOKEN", AZURE_SAS);
    let alias = ("AZURE_STORAGE_SAS_TOKEN", AZURE_SAS);
    let file = ("MOOT_AZURE_SAS_TOKEN_FILE", "missing");
    let workload = [
        alias,
        ("AZURE_TENANT_ID", "example.invalid"),
        ("AZURE_CLIENT_ID", "not-a-real-client"),
        ("AZURE_FEDERATED_TOKEN_FILE", "/run/secrets/example-token"),
    ];
    for (vars, hint) in [
        (&[direct, (alias.0, other.as_str())][..], "disagree"),
        (&[direct, file], "both set"),
        (&[alias, file], "both set"),
        (&[direct, ("AZURE_STORAGE_ACCOUNT_KEY", key.as_str())], "azure_sas_token_file"),
        (&workload, "azure_sas_token_file"),
    ] {
        let (code, page, why) = run_in(moot(home.path()).args(["config", "--data", "data"]).envs(AZURE_UPLOADS), vars);
        assert_eq!((code, page.as_str()), (Some(2), ""));
        assert!(why.contains(hint) && !why.contains("not-a-real") && !why.contains(&key), "{why}");
    }
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn invalid_client_settings_come_before_the_lock_and_log() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().join("data");
    let invalid = format!("https://example.invalid/container?{AZURE_SAS}");
    let file = home.path().join("sas");
    fs::write(&file, AZURE_SAS.replace("sr=c", "sr=b")).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    let check = || {
        for (name, value) in [
            ("AZURE_STORAGE_ACCOUNT_KEY", "not-a-real-key"),
            ("MOOT_AZURE_SAS_TOKEN", invalid.as_str()),
            ("AZURE_STORAGE_SAS_TOKEN", invalid.as_str()),
            ("MOOT_AZURE_SAS_TOKEN_FILE", "sas"),
        ] {
            for command in ["config", "serve"] {
                let mut cmd = moot(home.path());
                cmd.args([command, "--data", "data", "--log-file", "server.log", "--addr", "127.0.0.1:0"]);
                cmd.args(["--uploads", "azure", "--upload-prefix", "team", "--azure-container", "example-uploads"]);
                cmd.args(["--azure-storage-account-name", "exampleaccount"]);
                let out = must_end(cmd.env(name, value));
                let why = text(out.stderr);
                assert_eq!((out.status.code(), text(out.stdout).as_str()), (Some(2), ""), "{name}: {why}");
                assert!(why.to_lowercase().contains("azure"), "{why}");
                for hidden in ["not-a-real", "example.invalid", "sv=2023-11-03"] {
                    assert!(!why.contains(hidden), "{why}");
                }
                assert!(!home.path().join("server.log").exists());
            }
        }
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
        ("--azure-sas-token-file", "missing"),
        ("--oidc-name", "Stroopwafel ID"),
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
                s3_secret_access_key_file = '~/missing'\nazure_sas_token_file = '~/missing-sas'\n";
    fs::write(home.join("links.toml"), file).unwrap();
    let link = |args: &[&str]| {
        let mut command = moot(home);
        command.args(args).args(["--config", "links.toml", "--data", "data", "--database", "sqlite"]);
        run_in(&mut command, &[("MOOT_UPLOAD_INIT", "1"), ("MOOT_POSTGRES_INIT", "1")])
    };
    let setup = &["setup-link"][..];
    let sign_in = &["sign-in-link", "sanne"][..];
    for args in [setup, sign_in] {
        let (code, stdout, why) = link(args);
        assert_eq!((code, stdout.as_str()), (Some(4), ""), "{why}");
        for (flag, value) in [("--uploads", "local"), ("--azure-sas-token-file", "missing")] {
            let (code, _, why) = link(&[args, &[flag, value]].concat());
            assert!(code == Some(2) && why.contains(flag), "{why}");
        }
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
