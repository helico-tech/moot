//! Drive the same access matrix against a fresh native router and the default Worker in workerd.
//!
//! After building the UI, installing Miniflare and building `target/check-worker/default` as in
//! `scripts/check-worker-delivery.sh`, run:
//! `cargo test --locked -p moot-server --test it -- --ignored --exact access::worker::both_hosts --nocapture`.
//!
//! `scripts/check-worker-access.mjs` sets up both installations by HTTP with software passkeys.
//! Every actor in testing.md §9.1 and each token level calls every row. Anonymous and in-scope
//! token callers also use MCP for each operation. The script checks the role, token and channel
//! rules, compares refusals and successful field names, and checks that refusals and queries
//! emit no events. It tests access, not every successful workflow: samples with missing links,
//! attempts or a disabled provider must reach the specified refusal. `check-login.mjs` and
//! `check-provider-browser.mjs` cover those flows. The native tests keep their direct store and
//! socket assertions; `check-routing.mjs` and `check-streams.mjs` cover Worker storage and sockets.
//!
//! Two boundaries differ. The Worker has no demo at all: `auth.demo` is always `no_operation`;
//! native refuses a valid server token as browser-only before checking whether the demo is on.
//! Server steps here send same-site proof. Separate probes check that the Worker requires it
//! even without a cookie, whereas native requires it when authenticating with a cookie.
use std::io::Write;
use std::process::{Command, Stdio};

use moot_api::Limit;

use super::*;

#[tokio::test]
#[ignore = "just test-cloudflare supplies Miniflare and the default Wasm build"]
async fn both_hosts() {
    let site = "https://moot.example";
    let native =
        TestServer::with(Options { empty: true, limits: true, url: Some(site.into()), ..Default::default() }).await;
    let rows: Vec<_> = all()
        .map(|row| {
            let id = row.id;
            json!({
                "id": id, "workspace": row.scope == Scope::Workspace, "access": rule(id),
                "right": row.right.map(|right| format!("{right:?}")),
                "tool": row.right.map(|_| op_tool(id)), "reads": row.reads, "input": sure(id, sample(id)),
            })
        })
        .collect();
    let statuses = moot_api::ErrorCode::ALL.map(|code| (code.word(), code.status()));
    let fixture = json!({
        "site": site, "version": VERSION, "port": native.addr.port(), "setup": native.setup_token().await,
        "rows": rows, "statuses": statuses, "operations": OPS.len(), "steps": STEPS.len(),
        "allowances": {"client.report": Limit::Others.size(), "auth.start": Limit::Links.size()},
        "words": {"browser": BROWSER, "noBots": NO_BOTS, "admins": ADMINS, "botKey": BOTS_KEY, "missing": NO_WORKSPACE},
    });
    // Only the child reads the disposable setup key. Never put it in argv, a file or a failure message.
    let status = tokio::task::spawn_blocking(move || {
        let mut child = Command::new("node")
            .arg("../../scripts/check-worker-access.mjs")
            .env_remove("MINIFLARE_WORKERD_PATH")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&serde_json::to_vec(&fixture).unwrap()).unwrap();
        child.wait().unwrap()
    })
    .await
    .unwrap();
    assert!(status.success(), "shared access matrix failed: {status}");
}
