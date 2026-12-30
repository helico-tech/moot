//! What is of one workspace never gets into another: testing.md, section 9.6. And what a crash leaves between the server's
//! database and that of a workspace: section 2.6. That nobody gets an operation of a workspace they are not in is in `access.rs`.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::http::Method;
use moot_api::{Role, Time, UserRef};
use moot_server::events::Times;
use moot_server::store::{self, NewUser, newest_seq};
use moot_server::{Clock, Server, Settings};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

use crate::access::NO_WORKSPACE;
use crate::hooks;
use crate::ops::types;
use crate::server::{Client, Options, TestServer, Workspace, names, nothing, sure};
use crate::signing_in::{self, come_in, new_person, with_link};

const DAY: Duration = Duration::from_secs(86_400);

/// Two workspaces with the same ids in both: person 2, channel 2, message 5. An id that is looked up in the wrong place finds
/// something. Ada is in the first only, and Ben in the second.
async fn two() -> (TestServer, Workspace, Client, Client) {
    let s = TestServer::start().await;
    let b = s.workspace("other").await;
    let (ada, ben) = (s.member("ada").await, b.member("ben").await);
    assert_eq!((ada.id, ben.id), (2, 2));
    for (client, whose) in [(&ada, "hers"), (&ben, "his")] {
        client.call("channel.create", json!({"name": whose, "kind": "private"})).await;
        for i in 1..=5 {
            client.call("message.send", json!({"channel": 2, "text": format!("{whose}, {i}")})).await;
        }
    }
    (s, b, ada, ben)
}

#[tokio::test]
async fn the_stream_says_no_more_than_the_rest() {
    let (s, _b, ada, _) = two().await;
    let bot = s.bot("bot").await;
    let close = |why: &str| (4401, why.to_string());
    // The one that is there, and one that is not.
    for address in ["other", "nowhere"] {
        assert_eq!(ada.at(address).stream("").await.closed().await, close("deactivated"), "{address}");
        for client in [s.nobody(), ada.with_token().await, bot.clone()] {
            assert_eq!(client.at(address).stream("").await.closed().await, close("signed out"), "{address}");
        }
        // A cookie counts for nothing there, and who has no token gets as far as in a workspace that is there.
        for client in [&ada.with_token().await, &bot] {
            let res = client.raw(client.request(Method::POST, &format!("/{address}/mcp")).json(&nothing())).await;
            assert_eq!(res.status(), 401);
            assert_eq!(res.json::<Value>().await.unwrap()["error"]["message"], "Sign in to go on.");
        }
    }
}

#[tokio::test]
async fn an_invite_works_in_its_own_workspace_only() {
    let (s, b, ada, _) = two().await;
    let token = ada.invite(json!({"max_uses": 2})).await;
    let input = json!({"token": token, "handle": "cara", "name": "Cara"});
    let ours = s.link(&token)["url"].as_str().unwrap().to_string();
    for address in ["other", "nowhere"] {
        let link = json!({"url": ours.replace("/test/", &format!("/{address}/"))});
        for (op, input) in [("invite.show", link.clone()), ("invite.start", input.clone())] {
            let e = s.nobody().at(address).fails(op, input).await;
            let wrong = "This invite link doesn’t work.";
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (404, "not_found", wrong));
        }
        // Not for somebody who has an account either, nor for who is in there.
        for client in [&ada, &s.outside(&format!("dan-{address}"), false).await] {
            let e = client.fails("invite.join", link.clone()).await;
            assert_eq!((e.status, e.message.as_str()), (404, "This invite link doesn’t work."));
        }
    }
    assert_eq!(s.ask("SELECT json_group_array(uses) FROM invites").await, json!([0]));
    assert_eq!(b.ask("SELECT json(count(*)) FROM users").await, 2);
    assert_eq!(s.ask_server("SELECT json(count(*)) FROM accounts").await, 6);
    come_in(&s.nobody(), "invite", input).await;
}

#[tokio::test]
async fn an_id_is_that_of_the_workspace_that_is_asked() {
    let (s, b, ada, ben) = two().await;
    let olga = s.owner();
    for (client, name, whose) in [(&ada, "ada", "hers, 5"), (&ben, "ben", "his, 5")] {
        let message = client.call("message.show", json!({"message_id": 5})).await;
        assert_eq!(message["text"], whose);
        assert_eq!(client.call("user.show", json!({"user": 2})).await["handle"], name);
        assert_eq!(client.call("message.list", json!({"channel": 2})).await["count"], 5);
    }
    // There is a sixth in the second one only, and what is private there is not less so here.
    ben.call("message.send", json!({"channel": 1, "text": "In general"})).await;
    let none = ada.fails("message.show", json!({"message_id": 999})).await;
    assert_eq!(ada.fails("message.show", json!({"message_id": 6})).await, none);
    assert_eq!(olga.fails("message.show", json!({"message_id": 5})).await, none);

    ada.call("message.edit", json!({"message_id": 5, "text": "Mine"})).await;
    ada.call("message.delete", json!({"message_id": 4})).await;
    ada.call("channel.archive", json!({"channel": 2})).await;
    let theirs = ben.call("message.list", json!({"channel": 2})).await;
    let texts: Vec<_> = theirs["items"].as_array().unwrap().iter().map(|m| m["text"].as_str().unwrap()).collect();
    assert_eq!(texts, ["his, 1", "his, 2", "his, 3", "his, 4", "his, 5"]);
    assert_eq!(b.ask("SELECT json(count(*)) FROM channels WHERE archived_at IS NOT NULL").await, 0);
}

/// Nor does the address of a file lead to that of another workspace.
#[tokio::test]
async fn a_file_is_that_of_the_workspace_that_is_asked() {
    let (_s, b, ada, ben) = two().await;
    for (client, whose) in [(&ada, "hers"), (&ben, "his")] {
        let id = client.upload("a.txt", "text/plain", whose.as_bytes()).await;
        assert_eq!(id, 1);
        client.call("message.send", json!({"channel": "general", "file_ids": [id]})).await;
    }
    let get = async |client: &Client, address: &str, id: i64| {
        let res = client.raw(client.request(Method::GET, &format!("/{address}/files/{id}/a.txt"))).await;
        (res.status().as_u16(), res.text().await.unwrap())
    };
    assert_eq!(get(&ada, "test", 1).await, (200, "hers".into()));
    assert_eq!(get(&ben, "other", 1).await, (200, "his".into()));
    for (client, address) in [(&ada, "other"), (&ben, "test"), (&ada, "nowhere")] {
        let (status, body) = get(client, address, 1).await;
        assert!(status == 404 && body.contains(NO_WORKSPACE), "{address}: {status} {body}");
        let upload = client.request(Method::POST, &format!("/{address}/api/v1/files?name=a")).body("hi");
        assert_eq!(client.raw(upload).await.status(), 404);
    }
    let token = ada.with_token().await.at("other");
    assert_eq!(get(&token, "other", 1).await.0, 401);
    let upload = token.request(Method::POST, "/other/api/v1/files?name=a").body("hi");
    assert_eq!(token.raw(upload).await.status(), 401);
    // There is a second one in the other workspace only, and not one more here than there was.
    ben.upload("b.txt", "text/plain", b"his too").await;
    assert_eq!(get(&ada, "test", 2).await.0, 404);
    assert_eq!(b.ask("SELECT json(count(*)) FROM files").await, 2);
}

/// The place in the stream of one workspace means nothing in another.
#[tokio::test]
async fn a_stream_has_the_events_of_its_own_workspace_only() {
    let (s, b, ada, ben) = two().await;
    let ada_there = b.member("ada").await;
    let place = ada.call("client.boot", nothing()).await["seq"].as_i64().unwrap();
    let theirs = b.app.store.read(newest_seq).await.unwrap();
    ben.call("channel.create", json!({"name": "news"})).await;
    let missed = ada_there.events_since(place.min(theirs)).await.until(|e| e["type"] == "ping").await;
    let made: Vec<_> = missed.iter().filter_map(|e| e["data"]["channel"]["name"].as_str()).collect();
    assert!(made.iter().all(|name| ["general", "news"].contains(name)), "{made:?}");

    // The one browser, and both open.
    let (mut here, mut there) = (ada.events().await, ada.at("other").events().await);
    ben.call("message.send", json!({"channel": "general", "text": "Only here"})).await;
    let first = there.next("message.created").await;
    assert_eq!(first["data"]["message"]["text"], "Only here");
    b.owner().call("workspace.update", json!({"name": "Elsewhere"})).await;
    assert_eq!(names(&[there.next("workspace.updated").await]), ["Elsewhere"]);
    assert!(here.up_to_now().await.is_empty(), "it heard of the other workspace");
    ada.call("auth.logout", nothing()).await;
    for stream in [&mut here, &mut there] {
        assert_eq!(stream.closed().await, (4401, "signed out".into()));
    }
    drop(s);
}

/// The owner of one takes somebody out who is also in the other: only their place here is gone.
#[tokio::test]
async fn who_is_taken_out_of_one_stays_in_the_other() {
    let s = TestServer::start().await;
    let b = s.workspace("other").await;
    let ada = s.member("ada").await;
    let there = b.member("ada").await;
    let ada = ada.at("other");
    let kept = "SELECT json_array((SELECT count(*) FROM sessions), (SELECT count(*) FROM passkeys), (SELECT count(*) FROM accounts))";
    let before = s.ask_server(kept).await;
    let token = there.with_token().await;
    let invite = b.owner().invite(nothing()).await;
    s.owner().call("user.deactivate", json!({"user": "ada"})).await;

    assert_eq!(s.ask_server(kept).await, before);
    assert_eq!(ada.at("test").fails("client.boot", nothing()).await.message, NO_WORKSPACE);
    for client in [&ada, &token] {
        client.call("message.send", json!({"channel": "general", "text": "Still here"})).await;
    }
    assert_eq!(workspaces_of(&ada).await, ["other"]);
    assert_eq!(b.ask("SELECT json(count(*)) FROM users WHERE deactivated_at IS NOT NULL").await, 0);
    // The server's own list knows it at once, and not only at the next start.
    let places = "SELECT json_group_array(workspace_id) FROM memberships WHERE account_id =
                    (SELECT id FROM accounts WHERE handle = 'ada')";
    assert_eq!(s.ask_server(places).await, json!([2]));
    assert_eq!(s.nobody().call("invite.show", b.link(&invite)).await["workspace_name"], "other");
    // Nor can they reach somebody there who is not here.
    let e = s.owner().at("other").fails("user.deactivate", json!({"user": "ada"})).await;
    assert_eq!((e.status, e.message.as_str()), (404, NO_WORKSPACE));

    s.owner().call("user.reactivate", json!({"user": "ada"})).await;
    let mut both = s.ask_server(places).await;
    both.as_array_mut().unwrap().sort_by_key(|id| id.as_i64());
    assert_eq!(both, json!([1, 2]));
}

/// Somebody who had the handle before the bot, elsewhere. Whoever makes an account does not get it: `invite::finish`.
#[tokio::test]
async fn a_bot_gives_way_to_an_account_that_joins() {
    let s = TestServer::start().await;
    let ben = s.workspace("other").await.member("ben").await;
    let (bot, second) = (s.bot("ben").await, s.bot("ben-2").await);
    let mut hers = s.owner().events().await;
    let token = s.owner().invite(nothing()).await;
    assert_eq!(ben.call("invite.join", s.link(&token)).await["address"], "test");
    let told = hers.up_to_now().await;
    assert_eq!(types(&told), ["user.updated", "user.created", "member.joined"]);
    let user = &told[0]["data"]["user"];
    // It has another one, that nobody had, and the same token.
    assert_eq!((&user["id"], &user["handle"], &user["kind"]), (&json!(bot.id), &json!("ben-3"), &json!("bot")));
    assert_eq!(bot.call("client.boot", nothing()).await["me"]["user"], *user);
    assert_eq!(second.call("client.boot", nothing()).await["me"]["user"]["handle"], "ben-2");
    assert_eq!(ben.at("other").call("client.boot", nothing()).await["me"]["user"]["handle"], "ben");
}

/// By hand: a client library makes another path of these.
#[tokio::test]
async fn what_is_no_address_is_nobodys() {
    let s = TestServer::start().await;
    let olga = s.owner();
    let long = "a".repeat(33);
    for address in ["api", "Api", "..", "%2e%2e", "a%2fb", "%74est", "nowhere", "", &long] {
        let mut tcp = TcpStream::connect(s.addr).await.unwrap();
        let request = format!(
            "POST /{address}/api/v1/client.boot HTTP/1.1\r\nhost: {}\r\ncookie: {}\r\nsec-fetch-site: same-origin\r\n\
             content-type: application/json\r\nconnection: close\r\ncontent-length: 2\r\n\r\n{{}}",
            s.addr,
            olga.header("cookie")
        );
        tcp.write_all(request.as_bytes()).await.unwrap();
        let mut answer = String::new();
        tcp.read_to_string(&mut answer).await.unwrap();
        assert!(answer.starts_with("HTTP/1.1 404 "), "{address}: {answer}");
        assert!(answer.contains(r#""code":"not_found""#), "{address}: {answer}");
    }
    // Only how it is written differs.
    assert_eq!(olga.at("TEST").call("client.boot", nothing()).await["workspace"]["name"], "Test");
    let e = olga.at("nowhere").fails("client.boot", nothing()).await;
    assert_eq!((e.status, e.message.as_str()), (404, NO_WORKSPACE));
    let folders = fs::read_dir(s.dir().join("workspaces")).unwrap().count();
    assert_eq!(folders, 1);
}

/// Calls an operation that stops for good after so many steps, and starts the server again on what it left.
async fn stopped(s: TestServer, client: &Client, op: &str, input: &Value, steps: usize) -> TestServer {
    interrupt(&s, client, op, input, steps).await;
    s.restart().await
}

/// Leave the operation at the chosen step so another client can try it before repair.
async fn interrupt(s: &TestServer, client: &Client, op: &str, input: &Value, steps: usize) {
    s.server.stop_after.store(steps, Ordering::SeqCst);
    let (request, body) = (client.request(Method::POST, &client.path(op)), sure(op, input.clone()));
    let call = tokio::spawn(async move { request.json(&body).send().await.map(|res| res.status()) });
    let mut waited = 0;
    while s.server.stop_after.load(Ordering::SeqCst) > 0 {
        assert!(!call.is_finished(), "{op} has fewer than {steps} steps: {:?}", call.await);
        waited += 1;
        assert!(waited < 1000, "{op} does not get to step {steps}");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    call.abort();
}

/// The names of what is in `workspaces/`.
fn folders(s: &TestServer) -> Vec<String> {
    let all = fs::read_dir(s.dir().join("workspaces")).into_iter().flatten();
    let mut all: Vec<_> = all.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
    all.sort();
    all
}

async fn workspaces_of(client: &Client) -> Vec<String> {
    let shown = client.call("account.show", nothing()).await;
    let all = shown["workspaces"].as_array().unwrap().iter();
    all.map(|one| one["address"].as_str().unwrap().to_string()).collect()
}

/// Waits until this is so.
async fn until(so: impl AsyncFn() -> bool) {
    let soon = async {
        while !so().await {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(10), soon).await.expect("it is not so after 10 s");
}

mod between_two_databases {
    use super::*;

    #[tokio::test]
    async fn setting_up() {
        // The account; a row; a folder; what is in it; its real name; that it is ready.
        for step in 1..=6 {
            println!("after step {step}");
            let s = TestServer::with(Options { empty: true, ..Default::default() }).await;
            let input = json!({
                "token": s.setup_token().await, "workspace_name": "Test", "workspace_address": "test",
                "handle": "olga", "name": "Olga",
            });
            let nobody = s.nobody();
            let (key, made) = new_person(&nobody, "setup", input.clone()).await;
            let s = stopped(s, &nobody, "setup.finish", &made, step).await;
            // The account is there, with the server, and the link is used up.
            assert_eq!(s.nobody().fails("setup.start", input).await.message, "moot is already set up.");
            let olga = signing_in::sign_in(&s.nobody(), &key).await;
            let actions = olga.call("server.list_actions", nothing()).await;
            assert_eq!(actions["count"], 1);
            assert_eq!(actions["items"][0]["op"], "setup.finish");
            let there: &[&str] = if step < 5 { &[] } else { &["test"] };
            assert_eq!(workspaces_of(&olga).await, there);
            assert_eq!(folders(&s).len(), there.len(), "{:?}", folders(&s));
            // They go on where it stopped.
            if there.is_empty() {
                olga.call("workspace.create", json!({"name": "Test", "address": "test"})).await;
            }
            let olga = signing_in::sign_in(&s.nobody(), &key).await;
            let boot = olga.call("client.boot", nothing()).await;
            assert_eq!((&boot["workspace"]["name"], &boot["me"]["user"]["role"]), (&json!("Test"), &json!("owner")));
            assert_eq!(boot["channels"].as_array().unwrap().len(), 1);
        }
    }

    #[tokio::test]
    async fn making_a_workspace() {
        let input = json!({"name": "Dock", "address": "dock"});
        // As above, but for the account.
        for step in 1..=5 {
            println!("after step {step}");
            let s = TestServer::start().await;
            // Somebody else's: a backup that was put back, or a server's list that is older than its folders.
            let kept = s.dir().join("workspaces/7");
            fs::create_dir(&kept).unwrap();
            fs::write(kept.join("moot.db"), "not to be touched").unwrap();
            let program = s.owner().with_server_token(moot_api::May::Manage).await;
            interrupt(&s, &program, "workspace.create", &input, step).await;
            assert_eq!(s.owner().at("dock").fails("client.boot", nothing()).await.message, NO_WORKSPACE);

            // Step 3 has committed in 8.new. Only the rename in step 4 makes it whole.
            let s = s.restart().await;
            let ready = step >= 4;
            let actions = s.owner().call("server.list_actions", nothing()).await;
            assert_eq!(actions["count"], u8::from(ready));
            if ready {
                let action = &actions["items"][0];
                assert_eq!(action["op"], "workspace.create");
                assert_eq!(action["target_id"], 8);
                assert_eq!(action["by_id"], program.account);
                assert_eq!(action["token_id"], 1);
            }
            let pending =
                "SELECT json(count(*)) FROM workspaces WHERE making_by IS NOT NULL OR making_token IS NOT NULL";
            assert_eq!(s.ask_server(pending).await, 0);
            let there: &[&str] = if ready { &["dock", "test"] } else { &["test"] };
            assert_eq!(workspaces_of(&s.owner()).await, there);
            assert_eq!(folders(&s), if ready { vec!["1", "7", "8"] } else { vec!["1", "7"] });

            // Running the repair again must not create another membership or action.
            let s = s.restart().await;
            assert_eq!(s.owner().call("server.list_actions", nothing()).await, actions);
            let olga = with_link(&s, &s.nobody(), &s.owner()).await;
            assert_eq!(workspaces_of(&olga).await, there);
            if ready {
                assert_eq!(olga.fails("workspace.create", input.clone()).await.status, 409);
                assert_eq!(olga.at("dock").call("client.boot", nothing()).await["workspace"]["id"], 8);
            } else {
                assert_eq!(olga.at("dock").fails("client.boot", nothing()).await.message, NO_WORKSPACE);
                // Its number was never used for anything that is left, and is not used again.
                assert_eq!(olga.call("workspace.create", input.clone()).await["id"], 9);
            }
            assert_eq!(fs::read(kept.join("moot.db")).unwrap(), b"not to be touched");
            assert_eq!(fs::read_dir(&kept).unwrap().count(), 1);
        }
    }

    #[tokio::test]
    async fn joining() {
        // The account; the user; that the server knows of it.
        for step in 1..=3 {
            println!("after step {step}");
            let s = TestServer::start().await;
            let token = s.owner().invite(json!({"max_uses": 2})).await;
            let input = |handle: &str| json!({"token": token, "handle": handle, "name": "Ben"});
            let nobody = s.nobody();
            let (key, made) = new_person(&nobody, "invite", input("ben")).await;
            let s = stopped(s, &nobody, "invite.finish", &made, step).await;

            let ben = signing_in::sign_in(&s.nobody(), &key).await;
            let people = "SELECT json_group_array(handle) FROM (SELECT handle FROM users ORDER BY id)";
            let uses = s.ask("SELECT json(uses) FROM invites").await;
            if step == 1 {
                // An account and nothing more: they are in no workspace.
                assert_eq!(workspaces_of(&ben).await, [""; 0]);
                assert_eq!(ben.fails("client.boot", nothing()).await.message, NO_WORKSPACE);
                assert_eq!((s.ask(people).await, uses), (json!(["olga"]), json!(0)));
            } else {
                assert_eq!(workspaces_of(&ben).await, ["test"]);
                assert_eq!(ben.call("client.boot", nothing()).await["me"]["user"]["handle"], "ben");
                assert_eq!((s.ask(people).await, uses), (json!(["olga", "ben"]), json!(1)));
            }
            come_in(&s.nobody(), "invite", input("cara")).await;
        }
    }

    #[tokio::test]
    async fn joining_with_an_account() {
        // The user; that the server knows of it.
        for step in 1..=2 {
            println!("after step {step}");
            let s = TestServer::start().await;
            s.bot("ben").await;
            let ben = s.outside("ben", false).await;
            let token = s.link(&s.owner().invite(json!({"max_uses": 1})).await);
            let s = stopped(s, &ben, "invite.join", &token, step).await;

            let ben = with_link(&s, &s.nobody(), &ben).await;
            assert_eq!(workspaces_of(&ben).await, ["test"]);
            // Whoever does it again is in once, and it costs no second use.
            assert_eq!(ben.call("invite.join", token).await["address"], "test");
            let people = "SELECT json_group_array(handle) FROM (SELECT handle FROM users ORDER BY id)";
            assert_eq!(s.ask(people).await, json!(["olga", "ben-2", "ben"]));
            assert_eq!(s.ask("SELECT json(uses) FROM invites").await, 1);
        }
    }

    #[tokio::test]
    async fn taking_somebody_out_and_letting_them_in() {
        // The user; that the server knows of it.
        for step in 1..=2 {
            println!("after step {step}");
            let s = TestServer::start().await;
            let (olga, ada) = (s.owner(), s.member("ada").await);
            s.workspace("other").await.member("ada").await;
            let user = json!({"user": "ada"});
            let s = stopped(s, &olga, "user.deactivate", &user, step).await;
            assert_eq!(workspaces_of(&ada).await, ["other"]);
            assert_eq!(ada.fails("client.boot", nothing()).await.message, NO_WORKSPACE);
            let places = "SELECT json_group_array(workspace_id) FROM memberships WHERE account_id =
                            (SELECT id FROM accounts WHERE handle = 'ada')";
            assert_eq!(s.ask_server(places).await, json!([2]));
            assert_eq!(olga.call("user.deactivate", user.clone()).await["handle"], "ada");

            let s = stopped(s, &olga, "user.reactivate", &user, step).await;
            assert_eq!(workspaces_of(&ada).await, ["other", "test"]);
            assert_eq!(ada.call("client.boot", nothing()).await["me"]["user"]["handle"], "ada");
            assert_eq!(s.ask_server(places).await, json!([1, 2]));
            assert_eq!(olga.call("user.reactivate", user).await["deactivated_at"], Value::Null);
        }
    }

    #[tokio::test]
    async fn deleting_a_workspace() {
        let input = json!({"address": "dock"});
        // It is closed in the list of the server, and still open.
        let s = TestServer::start().await;
        let ada = s.workspace("dock").await.member("ada").await;
        let olga = s.owner();
        let s = stopped(s, &olga, "workspace.delete", &input, 1).await;
        assert_eq!(ada.fails("client.boot", nothing()).await.message, NO_WORKSPACE);
        assert_eq!(folders(&s), ["1", "2"]);
        assert_eq!(olga.call("workspace.delete", input.clone()).await["deleted_by_handle"], "olga");
        olga.call("workspace.restore", input).await;
        assert_eq!(ada.call("client.boot", nothing()).await["me"]["user"]["handle"], "ada");
    }

    #[tokio::test]
    async fn restoring_a_workspace() {
        let input = json!({"address": "dock"});
        // Its database is open and right; the list of the server has it.
        for step in 1..=2 {
            println!("after step {step}");
            let s = TestServer::start().await;
            let ada = s.workspace("dock").await.member("ada").await;
            let olga = s.owner();
            olga.call("workspace.delete", input.clone()).await;
            ada.call("account.update", json!({"handle": "ada-l"})).await;
            let s = stopped(s, &olga, "workspace.restore", &input, step).await;
            if step == 1 {
                assert_eq!(ada.fails("client.boot", nothing()).await.message, NO_WORKSPACE);
                assert_eq!(workspaces_of(&ada).await, ["dock"], "she sees that it was deleted");
            }
            assert_eq!(olga.call("workspace.restore", input.clone()).await["deleted_at"], Value::Null);
            assert_eq!(ada.call("client.boot", nothing()).await["me"]["user"]["handle"], "ada-l");
            assert_eq!(s.server.workspaces().len(), 2);
        }
    }

    /// The folder is gone, and its row is not.
    #[tokio::test]
    async fn a_deleted_one_goes() {
        let times = Times { clean_up: Duration::from_millis(20), ..Default::default() };
        let s = TestServer::with(Options { times, ..Default::default() }).await;
        let ada = s.workspace("dock").await.member("ada").await;
        let (olga, input) = (s.owner(), json!({"address": "dock"}));
        olga.call("workspace.delete", input.clone()).await;
        s.server.stop_after.store(1, Ordering::SeqCst);
        s.clock().advance(15 * DAY);
        until(async || s.server.stop_after.load(Ordering::SeqCst) == 0).await;
        assert_eq!(folders(&s), ["1"]);
        assert_eq!(workspaces_of(&ada).await, ["dock"]);

        let s = s.restart().await;
        assert_eq!(olga.fails("workspace.restore", input).await.status, 409);
        s.clock().advance(DAY);
        until(async || workspaces_of(&ada).await.is_empty()).await;
        assert_eq!(olga.call("workspace.list", nothing()).await["count"], 1);
        olga.call("workspace.create", json!({"name": "Dock", "address": "dock"})).await;
    }

    /// The server did not hear of it, and goes on running: then who presses again is in the list.
    #[tokio::test]
    async fn joining_again_tells_the_server() {
        let s = TestServer::start().await;
        let ben = s.outside("ben", false).await;
        let token = s.link(&s.owner().invite(nothing()).await);
        ben.call("invite.join", token.clone()).await;
        let forget = "DELETE FROM memberships WHERE account_id = (SELECT id FROM accounts WHERE handle = 'ben')";
        s.server.accounts.write(move |tx, _| Ok(tx.execute(forget, [])?)).await.unwrap();
        assert_eq!(workspaces_of(&ben).await, [""; 0]);
        ben.call("invite.join", token).await;
        assert_eq!(workspaces_of(&ben).await, ["test"]);
    }

    #[tokio::test]
    async fn naming_a_workspace() {
        let s = TestServer::start().await;
        let s = {
            let olga = s.owner();
            stopped(s, &olga, "workspace.update", &json!({"name": "Harbour"}), 1).await
        };
        assert_eq!(s.ask_server("SELECT json_array(name) FROM workspaces").await, json!(["Harbour"]));
    }

    #[tokio::test]
    async fn retry_a_bot_rename_after_a_lost_reply() {
        let s = TestServer::start().await;
        let bot = s.bot("cal").await;
        let olga = s.owner();
        let input = json!({"user":"@cal", "handle":"builds"});
        let s = stopped(s, &olga, "user.update", &input, 1).await;
        let after = olga.call("user.update", json!({"user":bot.id})).await;
        assert_eq!(after["user"]["handle"], "builds");
        assert_eq!(olga.call("user.update", input).await, after);
        assert_eq!(s.ask("SELECT json(count(*)) FROM actions WHERE op = 'user.update'").await, 1);
    }

    /// Everybody here has it, and the account not yet: until she changes it again.
    #[tokio::test]
    async fn a_new_name() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let of_the_account = "SELECT json_array(name) FROM accounts WHERE handle = 'ada'";
        let before = s.ask_server(of_the_account).await;
        let s = stopped(s, &ada, "user.update", &json!({"name": "Ada L"}), 1).await;
        assert_eq!(s.ask_server(of_the_account).await, before);
        assert_eq!(ada.call("client.boot", nothing()).await["me"]["user"]["name"], "Ada L");
        ada.call("user.update", json!({"name": "Ada L"})).await;
        assert_eq!(s.ask_server(of_the_account).await, json!(["Ada L"]));
    }

    #[tokio::test]
    async fn changing_a_handle() {
        // The account; the first workspace; the second.
        for step in 1..=3 {
            println!("after step {step}");
            let s = TestServer::start().await;
            let (dock, zoo) = (s.workspace("dock").await, s.workspace("zoo").await);
            let ada = s.member("ada").await;
            dock.member("ada").await;
            // Out of this one, and she is still shown there.
            zoo.member("ada").await;
            zoo.app.store.write(|tx, _| store::deactivate(tx, 2, Time(1))).await.unwrap();
            let s = stopped(s, &ada, "account.update", &json!({"handle": "ada-l"}), step).await;

            let ada = s.outside("ada-l", false).await;
            assert_eq!(ada.account, 4, "the same account");
            for place in ["test", "dock", "zoo"] {
                let people = s.server.at(place).store.read(|tx| store::users(tx, 0, 100)).await.unwrap();
                let handles: Vec<_> = people.iter().map(|user| user.handle.as_str()).collect();
                let owner = if place == "test" { "olga".to_string() } else { format!("olga-{place}") };
                assert_eq!(handles, [owner.as_str(), "ada-l"]);
            }
            assert_eq!(ada.call("client.boot", nothing()).await["me"]["user"]["handle"], "ada-l");
        }
    }

    /// Two who swap theirs, one after the other, and the server stops in the middle of each.
    #[tokio::test]
    async fn swapping_handles() {
        let mut s = TestServer::start().await;
        s.workspace("other").await.member("ben").await;
        s.member("ada").await;
        s.member("ben").await;
        for (who, handle) in [("ada", "away"), ("ben", "ada"), ("away", "ben")] {
            let client = s.outside(who, false).await;
            s = stopped(s, &client, "account.update", &json!({"handle": handle}), 1).await;
            // Until then the old one is kept for who had it.
            s.clock().advance(Duration::from_secs(30 * 86_400));
        }
        let people = "SELECT json_group_array(name || ' ' || handle) FROM (SELECT * FROM users ORDER BY id)";
        assert_eq!(s.ask(people).await, json!(["olga olga", "ada ben", "ben ada"]));
        let there = s.server.at("other").store.read(|tx| store::user(tx, &UserRef::Id(2))).await.unwrap();
        assert_eq!((there.name.as_str(), there.handle.as_str()), ("ben", "ada"));
    }

    /// Whatever a backup of one of the two databases can leave.
    #[tokio::test]
    async fn a_new_handle_while_a_workspace_waits() {
        let s = TestServer::start().await;
        let (olga, accounts) = (s.owner(), s.server.accounts.clone());
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let held = tokio::spawn(async move {
            accounts
                .write(move |_, _| {
                    wait.recv().unwrap();
                    Ok(())
                })
                .await
                .unwrap()
        });
        sleep(Duration::from_millis(100)).await;
        let ask = |op: &'static str, input: Value| {
            let olga = olga.clone();
            tokio::spawn(async move { olga.call(op, input).await })
        };
        let renamed = ask("account.update", json!({"handle": "oprah"}));
        sleep(Duration::from_millis(200)).await;
        let made = ask("workspace.create", json!({"name": "Harbour", "address": "harbour"}));
        sleep(Duration::from_millis(200)).await;
        go.send(()).unwrap();
        held.await.unwrap();
        renamed.await.unwrap();
        made.await.unwrap();
        assert_eq!(olga.at("harbour").call("client.boot", nothing()).await["me"]["user"]["handle"], "oprah");
    }

    #[tokio::test]
    async fn a_new_handle() {
        let s = TestServer::start().await;
        for handle in ["ada", "ben", "cara", "dan"] {
            s.member(handle).await;
        }
        s.bot("eve").await;
        let now = s.clock().now();
        let ghost = s.app.store.write(move |tx, _| {
            // From a backup that is newer than the server's.
            let ghost = NewUser { account: Some([9; 16]), handle: "fay", name: "Fay", role: Role::Member };
            store::add_user(tx, &ghost, now)
        });
        ghost.await.unwrap();
        // Two swap, one takes the bot's, and one that of the user whom the server does not know.
        let swap = "UPDATE accounts SET handle = '#' || handle WHERE handle IN ('ada', 'ben', 'cara', 'dan');
                    UPDATE accounts SET handle = CASE handle
                      WHEN '#ada' THEN 'ben' WHEN '#ben' THEN 'ada' WHEN '#cara' THEN 'eve' WHEN '#dan' THEN 'fay' END
                    WHERE handle LIKE '#%'";
        s.server.accounts.write(move |tx, _| Ok(tx.execute_batch(swap)?)).await.unwrap();
        let before = s.app.store.read(newest_seq).await.unwrap();

        let s = s.restart().await;
        let people = "SELECT json_group_array(name || ' ' || handle) FROM (SELECT * FROM users ORDER BY id)";
        let new = json!(["olga olga", "ada ben", "ben ada", "cara eve", "dan fay", "eve eve-2", "Fay fay-2"]);
        assert_eq!(s.ask(people).await, new);
        let told = s.user(1).await.events_since(before).await.until(|e| e["type"] == "ping").await;
        let mut told: Vec<_> =
            told.iter().filter(|e| e["type"] == "user.updated").map(|e| &e["data"]["user"]).collect();
        told.sort_by_key(|user| user["id"].as_i64());
        let handles: Vec<_> = told.iter().map(|user| user["handle"].as_str().unwrap()).collect();
        assert_eq!(handles, ["ben", "ada", "eve", "fay", "eve-2", "fay-2"]);

        // And the next time there is nothing to do.
        let place = s.app.store.read(newest_seq).await.unwrap();
        let s = s.restart().await;
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), place);
    }
}

/// Every file under a folder, with what is in it.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut all = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            let name = path.strip_prefix(dir).unwrap().to_str().unwrap().to_string();
            if path.is_dir() {
                all.insert(format!("{name}/"), Vec::new());
                folders.push(path);
            } else {
                all.insert(name, fs::read(&path).unwrap());
            }
        }
    }
    all
}

/// What is asked there takes as long as at a real address: both have a file. Whatever is left of an older one goes.
#[tokio::test]
async fn where_nobody_is_has_a_database_too() {
    let dir = TestServer::start().await.close().await;
    let file = dir.path().join("nowhere.db");
    assert!(file.exists());
    fs::write(&file, "nonsense").unwrap();
    let s = TestServer::on(dir, Options::default()).await;
    assert!(fs::read(s.dir().join("nowhere.db")).unwrap().starts_with(b"SQLite format 3"));
    let e = s.member("ada").await.at("nowhere").fails("client.boot", nothing()).await;
    assert_eq!((e.status, e.message.as_str()), (404, "There is no workspace here, or you are not in it."));
}

/// Else moot would make a new one in its place, and everybody would think that all is lost.
#[tokio::test]
async fn a_missing_database_stops_the_start() {
    // In a folder whose name means something in the address of a file.
    let dir = tempfile::Builder::new().prefix("a #1? 100%20 ").tempdir().unwrap();
    let s = TestServer::on(dir, Options::default()).await;
    s.workspace("harbour-bikes").await;
    let dir = s.close().await;
    let path = |name: &str| dir.path().join(name);
    let whole = files(dir.path());
    let gone = |file: &str| {
        format!("The data of /harbour-bikes is missing: {}. Put it back from a backup.", path(file).display())
    };
    let server = format!("server.db is missing in {}. Put it back from a backup.", dir.path().display());
    for (part, why) in [
        ("server.db", server.clone()),
        ("workspaces/2", gone("workspaces/2/moot.db")),
        ("workspaces/2/moot.db", gone("workspaces/2/moot.db")),
    ] {
        let away = tempfile::tempdir().unwrap();
        fs::rename(path(part), away.path().join("part")).unwrap();
        let before = files(dir.path());
        let Err(e) = Server::open(dir.path(), Settings::default()).await else { panic!("it started without {part}") };
        assert_eq!(e.to_string(), why);
        assert!(files(dir.path()) == before, "without {part} something changed");
        fs::rename(away.path().join("part"), path(part)).unwrap();
    }
    // An empty file in its place is not it either.
    let real = fs::read(path("server.db")).unwrap();
    fs::write(path("server.db"), "").unwrap();
    let Err(e) = Server::open(dir.path(), Settings::default()).await else { panic!("it started on an empty file") };
    assert_eq!(e.to_string(), server);
    fs::write(path("server.db"), real).unwrap();

    // Put back, all is there.
    assert!(files(dir.path()) == whole);
    let server = Server::open(dir.path(), Settings::default()).await.unwrap();
    assert_eq!(server.workspaces().len(), 2);
}

/// What becomes of a deleted workspace: contract.md, section 2, "A deleted workspace".
mod deleted {
    use super::*;

    /// A server that cleans up all the time, with a workspace at `/dock` that was deleted, and somebody who was in it.
    async fn server() -> (TestServer, Client) {
        let times = Times { clean_up: Duration::from_millis(20), ..Default::default() };
        let s = TestServer::with(Options { times, ..Default::default() }).await;
        let ada = s.workspace("dock").await.member("ada").await;
        ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
        s.owner().call("workspace.delete", dock()).await;
        (s, ada)
    }

    fn dock() -> Value {
        json!({"address": "dock"})
    }

    /// Long enough for some clean-ups: as many as there were have ended.
    async fn cleaned_up() {
        sleep(Duration::from_millis(200)).await;
    }

    async fn is_whole(s: &TestServer, ada: &Client) {
        s.owner().call("workspace.restore", dock()).await;
        assert_eq!(ada.call("message.list", json!({"channel": "general"})).await["items"][0]["text"], "Hello");
    }

    async fn gone_at(s: &TestServer) -> i64 {
        let list = s.owner().call("workspace.list", nothing()).await;
        let one = list["items"].as_array().unwrap().iter().find(|one| one["address"] == "dock").unwrap().clone();
        one["gone_at"].as_i64().unwrap() - s.clock().now().0
    }

    fn hours(of: i64) -> i64 {
        of * 3_600_000
    }

    #[tokio::test]
    async fn on_day_13_it_comes_back() {
        let (s, ada) = server().await;
        s.clock().advance(13 * DAY);
        cleaned_up().await;
        assert_eq!(gone_at(&s).await, hours(24));
        is_whole(&s, &ada).await;
        // Then it stays.
        s.clock().advance(30 * DAY);
        cleaned_up().await;
        assert_eq!(s.server.workspaces().len(), 2);
    }

    #[tokio::test]
    async fn on_day_14_it_goes() {
        let (s, ada) = server().await;
        s.clock().advance(14 * DAY);
        until(async || workspaces_of(&ada).await.is_empty()).await;
        assert_eq!(folders(&s), ["1"]);
        for op in ["workspace.delete", "workspace.restore"] {
            assert_eq!(s.owner().fails(op, dock()).await.message, "There is no workspace at this address.");
        }
    }

    /// A backup of day 5 is put back on day 30: a server that has only just started takes nothing away.
    #[tokio::test]
    async fn a_backup_that_was_put_back() {
        let (s, ada) = server().await;
        s.clock().advance(5 * DAY);
        let s = s.restart().await;
        s.clock().jump(25 * DAY);
        let s = s.restart().await;
        cleaned_up().await;
        assert_eq!(gone_at(&s).await, hours(24));
        s.clock().advance(Duration::from_secs(3600));
        cleaned_up().await;
        assert_eq!(gone_at(&s).await, hours(23));
        is_whole(&s, &ada).await;
    }

    /// The clock of the machine was wrong, or is now. It never ran for the month that it says.
    #[tokio::test]
    async fn a_clock_that_jumps() {
        let (s, ada) = server().await;
        s.clock().advance(3 * DAY);
        s.clock().jump(30 * DAY);
        cleaned_up().await;
        assert_eq!(gone_at(&s).await, hours(24));
        s.clock().advance(DAY / 2);
        cleaned_up().await;
        assert_eq!(folders(&s), ["1", "2"]);
        is_whole(&s, &ada).await;
    }

    /// Somebody removed the folder by hand.
    #[tokio::test]
    async fn without_its_folder() {
        let (s, ada) = server().await;
        fs::remove_dir_all(s.dir().join("workspaces/2")).unwrap();
        s.clock().advance(14 * DAY);
        until(async || workspaces_of(&ada).await.is_empty()).await;
    }

    /// Whoever has something that led into the old one gets nowhere in the new one.
    #[tokio::test]
    async fn the_next_one_at_the_same_address() {
        let times = Times { clean_up: Duration::from_millis(20), ..Default::default() };
        // It ends today: else the clean-up takes a new file for one that was left behind, by the time that the disk says.
        let now = Some(Clock::default().now().0 - hours(14 * 24));
        let s = TestServer::with(Options { times, now, ..Default::default() }).await;
        let old = s.workspace("dock").await;
        let (ada, bot) = (old.admin("ada").await, old.bot("scout").await);
        let token = ada.with_token().await;
        let invite = old.link(&ada.invite(nothing()).await);
        let file = ada.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await;
        ada.call("message.send", json!({"channel": "general", "file_ids": [file]})).await;
        let link =
            ada.call("file.download", json!({"file_id": file})).await["download_url"].as_str().unwrap().to_string();
        let link = &link[link.find("/dock/").unwrap()..];
        assert_eq!(s.nobody().raw(s.nobody().request(Method::GET, link)).await.status(), 200);
        let (hook, _) = hooks::incoming(&ada, json!("general")).await;
        hooks::post(&s, &hook, r#"{"text": "built"}"#).await.unwrap();
        drop(old);
        s.owner().call("workspace.delete", dock()).await;
        s.clock().advance(14 * DAY);
        until(async || workspaces_of(&ada).await.is_empty()).await;

        let olga = s.owner();
        let made = olga.call("workspace.create", json!({"name": "Dry Dock", "address": "dock"})).await;
        assert_eq!(made["id"], 3, "an id is used once");
        let file = olga.at("dock").upload("new.pdf", "application/pdf", b"%PDF-1.7 new").await;
        olga.at("dock").call("message.send", json!({"channel": "general", "file_ids": [file]})).await;
        assert_eq!(ada.fails("client.boot", nothing()).await.message, NO_WORKSPACE);
        for client in [&token, &bot] {
            assert_eq!(client.fails("client.boot", nothing()).await.status, 401);
        }
        assert_eq!(ada.fails("invite.join", invite).await.message, "This invite link doesn’t work.");
        assert_ne!(s.nobody().raw(s.nobody().request(Method::GET, link)).await.status(), 200);
        assert_eq!(hooks::post(&s, &hook, r#"{"text": "built"}"#).await.unwrap_err().status, 404);
        assert_eq!(workspaces_of(&ada).await, [""; 0]);
    }

    /// Whoever waits for their turn behind it finds that it is gone, and writes nothing.
    #[tokio::test]
    async fn whoever_waits_behind_it() {
        let s = TestServer::start().await;
        let old = s.workspace("dock").await;
        let (ada, token) = (old.admin("ada").await, old.owner().invite(json!({"max_uses": 5})).await);
        let (ben, link) = (s.outside("ben", false).await, old.link(&token));
        let nobody = s.nobody().at("dock");
        let input = json!({"token": token, "handle": "cara", "name": "Cara"});
        let (_, made) = new_person(&nobody, "invite", input).await;
        drop(old);

        // The four have found the workspace, and wait for their turn behind the deletion.
        let turn = s.server.turn.clone().lock_owned().await;
        let ask = async |client: &Client, op: &'static str, input: Value| {
            let (request, body) = (client.request(Method::POST, &client.path(op)), sure(op, input));
            let call = tokio::spawn(async move {
                let res = request.json(&body).send().await.unwrap();
                (res.status().as_u16(), res.json::<Value>().await.unwrap())
            });
            sleep(Duration::from_millis(100)).await;
            assert!(!call.is_finished(), "{op}");
            // Not awaited here: it waits.
            [call]
        };
        let [deleting] = ask(&s.owner(), "workspace.delete", dock()).await;
        let waiting = [
            ask(&ben, "invite.join", link).await,
            ask(&nobody, "invite.finish", made).await,
            ask(&ada, "user.create_bot", json!({"handle": "robot", "name": "Robot"})).await,
            ask(&ada, "webhook.create", json!({"kind": "incoming", "name": "Deploys", "channel": "general"})).await,
        ];
        drop(turn);
        assert_eq!(deleting.await.unwrap().0, 200);
        for one in waiting.into_iter().flatten() {
            let (status, body) = one.await.unwrap();
            assert_eq!((status, &body["error"]["message"]), (404, &json!(NO_WORKSPACE)));
        }
        s.owner().call("workspace.restore", dock()).await;
        let people = ada.call("user.list", nothing()).await;
        assert_eq!(people["count"], 2, "{people}");
        assert_eq!(ada.call("webhook.list", nothing()).await["count"], 0);
        assert_eq!(workspaces_of(&ben).await, [""; 0]);
    }

    /// Half of a file is there when it closes, and the rest never comes. It keeps nobody from restoring it.
    #[tokio::test]
    async fn an_upload_under_way() {
        let s = TestServer::start().await;
        let ada = s.workspace("dock").await.member("ada").await;
        let mut tcp = TcpStream::connect(s.addr).await.unwrap();
        let head = format!(
            "POST /dock/api/v1/files?name=plan.pdf HTTP/1.1\r\nhost: {}\r\ncookie: {}\r\nsec-fetch-site: same-origin\r\n\
             content-length: 1000\r\n\r\nhalf of it",
            ada.header("host"),
            ada.header("cookie"),
        );
        tcp.write_all(head.as_bytes()).await.unwrap();
        sleep(Duration::from_millis(200)).await;
        let olga = s.owner();
        olga.call("workspace.delete", dock()).await;
        olga.call("workspace.restore", dock()).await;
        let mut got = vec![0; 4096];
        let count = timeout(Duration::from_secs(2), tcp.read(&mut got)).await.unwrap().unwrap();
        let got = String::from_utf8_lossy(&got[..count]);
        assert!(got.starts_with("HTTP/1.1 404 ") && got.contains(NO_WORKSPACE), "{got}");
        assert_eq!(ada.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await, 1);
        let left: Vec<_> =
            files(&s.dir().join("workspaces/2/files")).into_iter().filter(|(_, is)| !is.is_empty()).collect();
        assert_eq!(left.len(), 1, "{left:?}");
    }

    /// Half of a request with JSON, from whoever has these headers: the rest is what it still needs.
    async fn half(s: &TestServer, path: &str, client: Option<&Client>, body: &Value) -> (TcpStream, String) {
        let mut body = body.to_string();
        let rest = body.split_off(5);
        let who = client.map(|client| format!("authorization: {}\r\n", client.header("authorization")));
        let head = format!(
            "POST {path} HTTP/1.1\r\nhost: {}\r\n{}content-type: application/json\r\n\
             accept: application/json, text/event-stream\r\ncontent-length: {}\r\n\r\n{body}",
            s.addr,
            who.unwrap_or_default(),
            body.len() + rest.len(),
        );
        let mut tcp = TcpStream::connect(s.addr).await.unwrap();
        tcp.write_all(head.as_bytes()).await.unwrap();
        (tcp, rest)
    }

    async fn answer(tcp: &mut TcpStream) -> String {
        let mut got = vec![0; 4096];
        let count = timeout(Duration::from_secs(2), tcp.read(&mut got)).await.expect("no answer").unwrap();
        String::from_utf8_lossy(&got[..count]).into_owned()
    }

    /// Half of a request holds nothing open, whoever sends it: not even somebody without an account keeps it from coming back. And what
    /// was only half there when it closed does nothing in it.
    #[tokio::test]
    async fn half_a_request() {
        let s = TestServer::start().await;
        let dock_ = s.workspace("dock").await;
        let ada = dock_.member("ada").await.with_token().await;
        let (hook, _) = hooks::incoming(&dock_.owner(), json!("general")).await;
        drop(dock_);
        let said = json!({"channel": "general", "text": "Too late"});
        let tool = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "message_send", "arguments": said}});
        let send = ada.path("message.send");
        let requests = [
            ("/dock/mcp", None, &tool),
            ("/dock/mcp", Some(&ada), &tool),
            (send.as_str(), Some(&ada), &said),
            (hook.as_str(), None, &json!({"text": "Too late"})),
        ];
        let mut open = Vec::new();
        for (path, client, body) in requests {
            open.push(half(&s, path, client, body).await); // these never end
        }
        let mut late = Vec::new();
        for (path, client, body) in requests {
            late.push((path, half(&s, path, client, body).await));
        }
        sleep(Duration::from_millis(200)).await;
        let olga = s.owner();
        olga.call("workspace.delete", dock()).await;
        for (path, (tcp, rest)) in &mut late {
            tcp.write_all(rest.as_bytes()).await.unwrap();
            let got = answer(tcp).await;
            // Who has no token gets into the MCP of any address, and there the tool says it.
            let refused = ["HTTP/1.1 401 ", "HTTP/1.1 404 "].iter().any(|status| got.starts_with(status));
            assert!(refused || got.contains("\"isError\":true"), "{path}: {got}");
        }
        let start = Instant::now();
        olga.call("workspace.restore", dock()).await;
        assert!(start.elapsed() < Duration::from_secs(2), "{:?}", start.elapsed());
        let messages = ada.call("message.list", json!({"channel": "general"})).await;
        assert_eq!(messages["items"], json!([]));
    }

    /// Somebody who does not let go: it says so, and stays deleted. The clean-up leaves it alone too.
    #[tokio::test]
    async fn one_that_is_still_open() {
        let times =
            Times { clean_up: Duration::from_millis(20), close: Duration::from_millis(200), ..Default::default() };
        let s = TestServer::with(Options { times, ..Default::default() }).await;
        let held = s.workspace("dock").await;
        let olga = s.owner();
        olga.call("workspace.delete", dock()).await;
        let e = olga.fails("workspace.restore", dock()).await;
        assert_eq!((e.status, e.message.as_str()), (503, "This workspace is still closing. Try again."));
        s.clock().advance(14 * DAY);
        cleaned_up().await;
        assert_eq!(folders(&s), ["1", "2"]);
        drop(held);
        until(async || folders(&s) == ["1"]).await;
    }
}
