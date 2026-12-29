//! Deployment inputs and overrides, not extra settings of `moot serve`.
use std::collections::{BTreeMap, BTreeSet};

use moot_server::settings;
use serde_json::{Value, json};

const COMPOSE: &str = include_str!("../../../../deploy/compose/docker-compose.yml");
const SCHEMA: &str = include_str!("../../../../deploy/helm/moot/values.schema.json");
const DEFAULTS: &str = include_str!("../../../../deploy/helm/moot/values.yaml");
const CONFIG_MAP: &str = include_str!("../../../../deploy/helm/moot/templates/configmap.yaml");

fn record(name: &str, purpose: &str, values: &str, default: &str, example: &str, rules: &str) -> Value {
    assert!([name, purpose, values, default, example, rules].iter().all(|s| !s.trim().is_empty()), "incomplete {name}");
    json!({"name": name, "purpose": purpose, "values": values, "default": default, "example": example, "rules": rules})
}

// Only substitutions are inputs. MOOT_URL, for example, is set by Compose, not read from .env.
fn compose(file: &str) -> Vec<Value> {
    let mut inputs = BTreeSet::new();
    for line in file.lines() {
        let active = line.split('#').next().unwrap();
        for part in active.split('$').skip(1) {
            let (expression, _) =
                part.strip_prefix('{').and_then(|s| s.split_once('}')).expect("use ${...} in Compose");
            let (name, modifier) = expression.split_once(':').unwrap_or((expression, ""));
            inputs.insert((name, modifier));
        }
    }
    let mut rows = Vec::new();
    for (name, modifier) in inputs {
        match name {
            "MOOT_HOST" if modifier.is_empty() => continue, // Caddy uses the name required by MOOT_URL.
            "MOOT_HOST" if modifier.starts_with('?') => rows.push(record(
                "Compose MOOT_HOST", "Set the public name for Caddy and the HTTPS address in MOOT_URL.",
                "A DNS name without a scheme, port or path.", "Required", "MOOT_HOST=chat.example.com",
                "Set it in .env before making passkeys. Point the name at the host and open TCP ports 80 and 443. Caddy uses UDP 443 for HTTP/3. Compose does not pass .env to moot automatically.",
            )),
            "MOOT_VERSION" if modifier.starts_with('-') => rows.push(record(
                "Compose MOOT_VERSION", "Choose the tag of the ghcr.io/helico-tech/moot image.",
                "An image tag, not a full image name. Use up to 128 ASCII letters, digits, underscores, dots or hyphens. Do not start with a dot or hyphen.",
                &modifier[1..], concat!("MOOT_VERSION=", env!("CARGO_PKG_VERSION")),
                "Pin a release in .env. Pull and recreate after changes. Keep credentials out of .env and the Compose file. For a login provider, enable the config.toml mount and both secrets sections. Set oidc_client_secret_file to /run/secrets/oidc-secret and make it readable by user 10001.",
            )),
            _ => panic!("missing Compose metadata: {name}:{modifier}"),
        }
    }
    assert_eq!(rows.len(), 2, "check the required host and image tag in Compose");
    rows
}

// The chart uses only scalar defaults and empty maps, at most two levels deep.
fn helm_defaults() -> BTreeMap<String, &'static str> {
    let mut defaults = BTreeMap::new();
    let mut group = "";
    for line in DEFAULTS.lines() {
        let line = line.split('#').next().unwrap().trim_end();
        if line.is_empty() {
            continue;
        }
        let (key, value) = line.split_once(':').unwrap();
        let path = if let Some(key) = key.strip_prefix("  ") {
            format!("{group}.{key}")
        } else {
            group = key;
            if value.is_empty() {
                continue;
            }
            key.to_owned()
        };
        assert!(defaults.insert(path, value.trim()).is_none());
    }
    defaults
}

const NAME: &str = "A DNS name up to 253 characters. Use 1 to 63 lowercase letters or digits per part, with hyphens allowed inside. Separate parts with dots.";
const NAMESPACE: &str = "A namespace of 1 to 63 lowercase letters or digits, with hyphens allowed inside.";
const QUANTITIES: &str = "Resource names mapped to nonnegative numbers or decimal strings. Strings can end in n, u, m, k, M, G, T, P, E, Ki, Mi, Gi, Ti, Pi, Ei or an exponent, such as 1e3.";

fn helm(path: &str, default: &str) -> Value {
    let (purpose, values, example, rules) = match path {
        "host" => (
            "Set the HTTPS name people open and the host for the route.",
            NAME,
            "--set host=chat.example.com",
            "Required. No IP address, all-numeric name, scheme, port or path. Arrange HTTPS before making passkeys. Without a Gateway or Ingress, route to the Service on port 8484 yourself.",
        ),
        "image" => (
            "Choose the container image.",
            "A full image reference without whitespace, or an empty string.",
            concat!("--set image=ghcr.io/helico-tech/moot:", env!("CARGO_PKG_VERSION")),
            "Empty selects ghcr.io/helico-tech/moot tagged with the chart app version. Use an image that runs as user 10001 and serves on port 8484.",
        ),
        "resources.requests" => (
            "Reserve resources for the moot container.",
            QUANTITIES,
            "--set resources.requests.cpu=250m",
            "Requests must not exceed the corresponding limits. Cluster defaults may apply when omitted.",
        ),
        "resources.limits" => (
            "Limit resources for the moot container.",
            QUANTITIES,
            "--set resources.limits.memory=512Mi",
            "Allow at least the corresponding requests. Kubernetes can use a limit as the request when no request is set.",
        ),
        "storage.size" => (
            "Request space for the persistent disk at /data.",
            "A number starting with 1 to 9, optionally with a decimal fraction. Use bytes or a suffix: k, M, G, T, P, E, Ki, Mi, Gi, Ti, Pi or Ei.",
            "--set storage.size=10Gi",
            "Choose at install time. Leave room for SQLite, uploads and any log files. Uninstalling the release keeps the claim; deleting its namespace does not.",
        ),
        "storage.className" => (
            "Choose the storage class for the persistent disk.",
            NAME,
            "--set storage.className=local-disk",
            "Empty uses the cluster default. Choose a writable ReadWriteOnce disk at install time, never NFS, EFS or another network share. Keep one replica.",
        ),
        "gateway.name" => (
            "Attach an HTTPRoute to an existing Gateway.",
            NAME,
            "--set gateway.name=public",
            "Empty creates no HTTPRoute. Do not also set ingress.className. The Gateway must accept routes from the release namespace and serve HTTPS for host.",
        ),
        "gateway.namespace" => (
            "Find the Gateway in another namespace.",
            NAMESPACE,
            "--set gateway.namespace=gateway",
            "Requires gateway.name. Empty uses the release namespace. The proxy pods can run in a different namespace.",
        ),
        "ingress.className" => (
            "Create an Ingress for this controller class.",
            NAME,
            "--set ingress.className=traefik",
            "Empty creates no Ingress. Do not also set gateway.name. The controller's default TLS certificate must cover host.",
        ),
        "networkPolicy.from" => (
            "Limit access to chat on port 8484 to the proxy pods' namespace.",
            NAMESPACE,
            "--set networkPolicy.from=gateway",
            "Empty leaves chat unrestricted by the chart. Enforce NetworkPolicy, check other policies and keep untrusted pods out of this namespace. Direct callers can spoof forwarded addresses.",
        ),
        "metrics.enabled" => (
            "Expose /metrics on port 9464 in the pod and Service, not the public route.",
            "true or false",
            "--set metrics.enabled=true --set metrics.from=monitoring",
            "Enabling requires metrics.from and a cluster that enforces NetworkPolicy. There is no sign-in on this port. Never publish it.",
        ),
        "metrics.from" => (
            "Allow Prometheus to read metrics from this namespace.",
            NAMESPACE,
            "--set metrics.from=monitoring",
            "Required and nonempty when metrics.enabled is true. Otherwise unused. Independent of networkPolicy.from. Check that no other policy grants wider access.",
        ),
        "secretName" => (
            "Mount an existing Secret from the release namespace.",
            NAME,
            "--set secretName=moot-login",
            "Empty mounts nothing. Required for config.oidc_client_secret_file. Keys become files under /run/secrets/moot with mode 0440. Never put secret contents in Helm values. Restart the pod after changing just the Secret.",
        ),
        "config" => (
            "Write server settings to /etc/moot/config.toml in a ConfigMap. The chart supports SQLite and local uploads only.",
            "A map of the config keys below to strings, even for numbers.",
            "--set-string config.max_upload=100MB",
            "Keep secrets out. The chart rejects config.url (use host), config.addr and config.data (set by the image), and config.metrics (use metrics.enabled and metrics.from). The file must fit in 64 KiB. Changing it through Helm restarts moot.",
        ),
        _ => panic!("missing Helm metadata: {path}"),
    };
    record(&format!("Helm {path}"), purpose, values, default, example, rules)
}

fn config(key: &str) -> Value {
    let setting = settings::ALL
        .iter()
        .find(|setting| setting.key() == key)
        .unwrap_or_else(|| panic!("no server setting for Helm config.{key}"));
    let (values, rules) = match key {
        "max_upload" => (
            "A positive integer in bytes or with KB, MB or GB. No leading zero.",
            "Allow at least this much at the proxy too.",
        ),
        "oidc_issuer" => (
            "An HTTPS issuer URL, or HTTP on localhost.",
            "Match the issuer exactly. Register the callback at /oidc/callback on the public HTTPS host.",
        ),
        "oidc_client_id" => ("Nonblank text on one line.", "Use the client ID, not the client secret."),
        "oidc_client_secret_file" => (
            "A file in /run/secrets/moot. Use letters, digits, dots, underscores or hyphens for the key.",
            "Use the mounted path only. Store the secret as one line of UTF-8, at most 64 KiB, in the Secret.",
        ),
        "oidc_name" => ("1 to 40 characters on one line.", "Use a nonblank name people recognize."),
        "log" => {
            ("A comma-separated list of error, warn, info or debug, optionally as part=level.", "No trailing comma.")
        }
        "log_format" => ("json or text", "The chart sets json unless you override it."),
        "log_file" => (
            "A .log file directly in /data or /data/logs. Before .log, use 1 to 230 ASCII letters, digits, dots, underscores or hyphens, starting with a letter or digit.",
            "Omit for kubectl logs. The files share the data disk with chat and uploads.",
        ),
        "log_size" => (
            "5MB to 100GB inclusive, in bytes, KB, MB or GB. Use a whole number without leading zeros.",
            "Applies only with config.log_file. The limit covers all five files together.",
        ),
        "log_slow" => {
            ("off or a positive integer followed by ms or s. No leading zero.", "Use off to stop logging slow answers.")
        }
        _ => panic!("missing Helm metadata: config.{key}"),
    };
    let default = match key {
        "log_format" => "json",
        "log_file" => "stderr",
        _ if setting.default.is_empty() => "Unset",
        _ => setting.default,
    };
    let example = match key {
        "log_file" => "/data/logs/moot.log",
        "oidc_client_secret_file" => "/run/secrets/moot/oidc-secret",
        _ => setting.example,
    };
    assert!(!example.trim().is_empty(), "missing Helm config.{key} example");
    let example = format!("config: {{{key}: {example:?}}}");
    let mut rules = rules.to_owned();
    if key == "log" {
        let (last, parts) = moot_server::log::PARTS.split_last().unwrap();
        rules = format!("Parts: {} and {last}. {rules}", parts.join(", "));
    }
    if key.starts_with("oidc_") {
        rules.push_str(" Set all four config.oidc_ keys and secretName together, or omit the provider.");
    }
    record(&format!("Helm config.{key}"), setting.help, values, default, &example, &rules)
}

#[test]
fn helm_config_covers_the_non_storage_settings_only() {
    let schema = schema();
    let config = schema["properties"]["config"]["properties"].as_object().unwrap();
    // Includes the four keys the template rejects in favour of chart or image settings.
    let expected = settings::ALL.iter().filter(|setting| !setting.storage()).map(settings::Setting::key);
    assert_eq!(config.keys().cloned().collect::<BTreeSet<_>>(), expected.collect::<BTreeSet<_>>());
}

// Keep referenced definitions and cross-field constraints, not just individual option names.
pub(super) fn schema() -> Value {
    serde_json::from_str(SCHEMA).unwrap()
}

pub(super) fn records() -> Vec<Value> {
    let mut rows = compose(COMPOSE);
    rows.push(record(
        "Docker image", "Keep the listener on the published port and data on the volume.",
        "MOOT_ADDR and MOOT_DATA override addr and data in the mounted file.",
        "0.0.0.0:8484 and /data", "docker exec moot moot config",
        "Mount /etc/moot/config.toml and secret files read-only. Keep /data writable by UID 10001. Recreate the container for changed mounts or environment variables.",
    ));
    rows.push(record(
        "Homebrew service", "Write the service log under the Homebrew prefix.",
        "MOOT_LOG_FILE overrides log_file. The service reads ~/.config/moot/config.toml.",
        "var/log/moot/moot.log under the Homebrew prefix", "moot config --config ~/.config/moot/config.toml",
        "Include the log override when checking the service. A shell does not inherit the service’s moot.env. Use the same database, data path, credentials and URL for links.",
    ));
    rows.push(record(
        "systemd moot-admin", "Run an administrative command with the supplied unit’s settings.",
        "`config`, `setup-link` or `sign-in-link <handle>`. Supply the account handle only for sign-in-link. No other arguments or flags.",
        "Command required. The unit sets MOOT_DATA=/var/lib/moot.", "moot-admin config",
        "Run as root with the matching unit. The unit sets MOOT_CONFIG=/etc/moot/config.toml. The required /etc/moot.env can be empty or select another file. The selected file must exist. Use paired LoadCredential and Environment directives for private files. Restart after changes before making links. Keep links private.",
    ));
    let mut defaults = helm_defaults();
    let mut default = |path: &str| defaults.remove(path).unwrap_or_else(|| panic!("missing Helm default: {path}"));
    let schema = schema();
    assert_eq!(schema["additionalProperties"], false);
    assert!(schema["required"].as_array().unwrap().iter().any(|key| key == "host"));
    for (key, field) in schema["properties"].as_object().unwrap() {
        if field["type"] != "object" {
            rows.push(helm(key, if key == "host" { "Required" } else { default(key) }));
            continue;
        }
        assert_eq!(field["additionalProperties"], false, "open Helm group: {key}");
        if key == "config" {
            rows.push(helm(key, default(key)));
        } else if key == "resources" {
            assert_eq!(default(key), "{}");
        }
        let properties = field["properties"].as_object().unwrap();
        assert!(!properties.is_empty(), "empty Helm group: {key}");
        for (child, option) in properties {
            let path = format!("{key}.{child}");
            assert!(option.get("properties").is_none(), "nested Helm group: {path}");
            match key.as_str() {
                "config" if matches!(child.as_str(), "url" | "addr" | "data" | "metrics") => {
                    assert!(CONFIG_MAP.contains(&format!("fail \"Remove {path}.")), "check rejected {path}");
                }
                "config" => rows.push(config(child)),
                "resources" => rows.push(helm(&path, "Not set by the chart")),
                _ => rows.push(helm(&path, default(&path))),
            }
        }
    }
    assert!(defaults.is_empty(), "undocumented chart defaults: {defaults:?}");
    rows
}
