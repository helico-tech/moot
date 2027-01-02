/// Workspace databases on disk or in Postgres, independent of the server's list of reservations.
pub(super) async fn databases(s: &crate::server::TestServer) -> Vec<String> {
    let mut all: Vec<String> = if s.dir().join("postgres.instance").exists() {
        let sql = "SELECT substr(nspname::text, length('moot_workspace_') + 1) FROM pg_catalog.pg_namespace
                   WHERE starts_with(nspname::text, 'moot_workspace_')";
        s.server
            .accounts
            .read(move |tx| {
                let mut query = tx.prepare(sql)?;
                let names = query.query_map([], |row| row.get::<_, String>(0))?;
                Ok(names.collect::<Result<Vec<_>, _>>()?)
            })
            .await
            .unwrap()
    } else {
        let entries = std::fs::read_dir(s.dir().join("workspaces")).unwrap();
        entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect()
    };
    all.sort();
    all
}

mod list {
    use moot_api::Time;
    use moot_server::store::{self, newest_seq};
    use serde_json::{Value, json};

    use crate::server::{TestServer, nothing};

    /// What a server admin knows of workspaces that they are in none of: names and counts, and nothing from inside.
    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (zoo, dock) = (s.workspace("zoo").await, s.workspace("dock").await);
        for handle in ["ada", "ben"] {
            dock.member(handle).await;
        }
        // A bot is no person, and who was taken out is not in it.
        dock.bot("scout").await;
        dock.gone("gus").await;
        dock.owner().call("workspace.update", json!({"name": "Dry Dock"})).await;
        dock.owner().call("channel.create", json!({"name": "secret-plans"})).await;
        dock.owner().call("message.send", json!({"channel": "secret-plans", "text": "Nobody knows"})).await;
        // One that is still being made is not there yet.
        s.server.accounts.write(|tx, _| store::add_workspace(tx, 0, "half", "Half", Time(0), None)).await.unwrap();
        let root = s.outside("root", true).await;
        // What `gone` leaves in the server's own list, `user.deactivate` takes out.
        let out = "DELETE FROM memberships WHERE account_id = (SELECT id FROM accounts WHERE handle = 'gus')";
        s.server.accounts.write(move |tx, _| Ok(tx.execute(out, [])?)).await.unwrap();

        let at = s.clock().now();
        let one = |id: i64, address: &str, name: &str, people: u32| json!({"id": id, "address": address, "name": name, "people_count": people, "created_at": at, "deleted_at": null, "gone_at": null, "deleted_by_handle": null});
        let shown = root.call("workspace.list", nothing()).await;
        assert_eq!(
            shown,
            json!({
                "items": [one(dock.app.id, "dock", "Dry Dock", 3), one(1, "test", "Test", 1), one(zoo.app.id, "zoo", "zoo", 1)],
                "count": 3, "limit": 1000, "truncated": false, "next_cursor": null,
            })
        );
        // And none of them is there for them.
        for item in shown["items"].as_array().unwrap() {
            let e = root.at(item["address"].as_str().unwrap()).fails("client.boot", nothing()).await;
            assert_eq!(e.status, 404);
        }
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "a query writes no event");
        // Whoever is in one sees no more of it here.
        assert_eq!(s.owner().call("workspace.list", nothing()).await, shown);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let other = s.workspace("other").await;
        for (client, status, message) in [
            (s.nobody(), 401, "Sign in to go on."),
            (s.owner().with_token().await, 401, "Sign in to go on."),
            (other.owner(), 403, "Only a server admin can do this."),
            (s.admin("ben").await, 403, "Only a server admin can do this."),
        ] {
            let e = client.fails("workspace.list", nothing()).await;
            assert_eq!((e.status, e.message.as_str(), e.field), (status, message, None));
        }
        let e = s.owner().fails("workspace.list", json!({"limit": 1})).await;
        assert_eq!((e.status, e.code.as_str()), (400, "invalid"));
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM workspaces").await, Value::from(2));
    }
}

mod create {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use serde_json::{Value, json};

    use super::databases;
    use crate::ops::types;
    use crate::server::{ApiError, TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let olga = s.owner();
        let mut here = olga.events().await;
        let made = olga.call("workspace.create", json!({"name": " The  Dock ", "address": " The-Dock2 "})).await;
        assert_eq!(
            made,
            json!({
                "id": 2, "address": "the-dock2", "name": "The Dock", "people_count": 1, "created_at": s.clock().now(),
                "deleted_at": null, "gone_at": null, "deleted_by_handle": null,
            })
        );

        // Her handle and her name, and she is there at once.
        let there = olga.at("the-dock2");
        let boot = there.call("client.boot", nothing()).await;
        let user = &boot["me"]["user"];
        assert_eq!((&boot["workspace"]["id"], &boot["workspace"]["name"]), (&json!(2), &json!("The Dock")));
        assert_eq!((&user["handle"], &user["role"]), (&json!("olga"), &json!("owner")));
        let channels = boot["channels"].as_array().unwrap();
        assert_eq!((channels.len(), &channels[0]["name"]), (1, &json!("general")));
        let mut events = there.events_since(0).await.until(|e| e["type"] == "ping").await;
        events.truncate(events.len() - 2); // who is there, and the ping
        let first = ["workspace.updated", "user.created", "channel.created", "member.joined", "read.updated"];
        assert_eq!(types(&events), first);
        // A setup link makes the same: `setup.finish` tests these events in full.
        assert!(here.up_to_now().await.is_empty(), "the other workspace is told");
        let shown = olga.call("account.show", nothing()).await;
        let mine = json!({
            "id": 2, "address": "the-dock2", "name": "The Dock", "role": "owner", "unread": false, "mention_count": 0,
            "deleted_at": null, "gone_at": null, "deleted_by_handle": null,
        });
        assert!(shown["workspaces"].as_array().unwrap().contains(&mine), "{shown}");
        assert!(olga.call("workspace.list", nothing()).await["items"].as_array().unwrap().contains(&made));

        assert_eq!(databases(&s).await, ["1", "2"]);
        let mode = |path: &str| fs::metadata(s.dir().join(path)).unwrap().permissions().mode() & 0o777;
        if s.dir().join("postgres.instance").exists() {
            assert_eq!(mode("postgres.instance"), 0o600);
            let public = "SELECT 1 FROM pg_catalog.pg_namespace, aclexplode(nspacl)
                          WHERE nspname = 'moot_workspace_2' AND grantee = 0";
            assert!(!s.server.accounts.read(move |tx| Ok(tx.prepare(public)?.exists([])?)).await.unwrap());
        } else {
            assert_eq!((mode("workspaces"), mode("workspaces/2"), mode("workspaces/2/moot.db")), (0o700, 0o700, 0o600));
        }

        // And it is still there after a restart.
        let s = s.restart().await;
        let there = olga.at("THE-dock2");
        assert_eq!(there.call("client.boot", nothing()).await["workspace"]["name"], "The Dock");
        drop(s);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let other = s.workspace("other").await;
        let token = s.owner().with_token().await;
        for (client, status, message) in [
            (s.nobody(), 401, "Sign in to go on."),
            (token, 401, "Sign in to go on."),
            (other.owner(), 403, "Only a server admin can do this."),
            (s.admin("ben").await, 403, "Only a server admin can do this."),
        ] {
            // Said before anything about the input.
            for input in [json!({"name": "Dock", "address": "dock"}), nothing()] {
                let e = client.fails("workspace.create", input).await;
                assert_eq!((e.status, e.message.as_str(), e.field), (status, message, None));
            }
        }
        assert_eq!(databases(&s).await, ["1", "2"]);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let olga = s.owner();
        let long = "a".repeat(33);
        for (field, value, message) in [
            ("name", " ", "Enter a name."),
            ("name", &"é".repeat(81), "Use at most 80 characters."),
            ("address", "", "Enter an address."),
            ("address", "a", "Use 2 to 32 characters."),
            ("address", &long, "Use 2 to 32 characters."),
            ("address", "..", "Use small letters, numbers and dashes."),
            ("address", "%2e%2e", "Use small letters, numbers and dashes."),
            ("address", "a%2fb", "Use small letters, numbers and dashes."),
            ("address", "a/b", "Use small letters, numbers and dashes."),
            ("address", "2nd", "Start with a letter, and end with a letter or a number."),
            ("address", "dock-", "Start with a letter, and end with a letter or a number."),
            ("address", "api", "moot needs this address itself. Choose another."),
            ("address", "Api", "moot needs this address itself. Choose another."),
        ] {
            let mut input = json!({"name": "Dock", "address": "dock"});
            input[field] = json!(value);
            let e = olga.fails("workspace.create", input).await;
            let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
            assert_eq!(got, (400, "invalid", message, Some(field)), "{value}");
        }
        for address in ["test", " TEST "] {
            let e = olga.fails("workspace.create", json!({"name": "Test", "address": address})).await;
            let got = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
            assert_eq!(got, (409, "conflict", "There is already a workspace at this address.", Some("address")));
        }
        for wrong in [json!({"name": "Dock"}), json!({"address": "dock"}), json!({"name": 1, "address": "dock"})] {
            assert_eq!(olga.fails("workspace.create", wrong).await.code, "invalid");
        }
        assert_eq!(databases(&s).await, ["1"]);
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM workspaces").await, Value::from(1));
        for name in ["harbour-bikes", &"a".repeat(32), "a1"] {
            olga.call("workspace.create", json!({"name": "Dock", "address": name})).await;
        }
    }

    /// What was made of it goes when the rest cannot be made, and its number is not used again.
    #[tokio::test]
    async fn leaves_nothing_when_it_fails() {
        let s = TestServer::start().await;
        let olga = s.owner();
        let (stuck, release) = if s.dir().join("postgres.instance").exists() {
            // Fail inside schema creation. Once the schema commits, a restart finishes the reservation.
            (
                "CREATE FUNCTION stuck() RETURNS event_trigger LANGUAGE plpgsql AS $$
                     BEGIN RAISE EXCEPTION 'stuck'; END; $$;
                 CREATE EVENT TRIGGER stuck ON ddl_command_end WHEN TAG IN ('CREATE SCHEMA') EXECUTE FUNCTION stuck()",
                "DROP EVENT TRIGGER stuck; DROP FUNCTION stuck()",
            )
        } else {
            (
                "CREATE TRIGGER stuck BEFORE UPDATE ON workspaces BEGIN SELECT raise(ABORT, 'stuck'); END",
                "DROP TRIGGER stuck",
            )
        };
        s.server.accounts.write(move |tx, _| Ok(tx.execute_batch(stuck)?)).await.unwrap();
        let input = json!({"name": "Dock", "address": "dock"});
        let e = olga.fails("workspace.create", input.clone()).await;
        assert_eq!((e.status, e.message.as_str()), (500, "That didn’t work. Try again."));
        assert_eq!(databases(&s).await, ["1"]);
        assert_eq!(s.ask_server("SELECT json_group_array(id) FROM workspaces").await, json!([1]));
        s.server.accounts.write(move |tx, _| Ok(tx.execute_batch(release)?)).await.unwrap();
        assert_eq!(olga.call("workspace.create", input).await["id"], 3);
    }

    /// Each holds files open, and a server has room for so many. A deleted one holds none, and still holds its address.
    #[tokio::test]
    async fn many_workspaces_open_and_serve_after_a_restart() {
        let s = TestServer::start().await;
        let olga = s.owner();
        let make = |i: usize| json!({"name": format!("Dock {i}"), "address": format!("dock-{i}")});
        for i in 2..=32 {
            s.clock().advance(std::time::Duration::from_secs(60));
            olga.call("workspace.create", make(i)).await;
        }
        let full = |e: ApiError| {
            let words = "There are already 32 workspaces. Delete one first.";
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (409, "conflict", words));
        };
        full(olga.fails("workspace.create", make(33)).await);
        assert_eq!(databases(&s).await.len(), 32);

        olga.call("workspace.delete", json!({"address": "dock-2"})).await;
        let e = olga.fails("workspace.create", make(2)).await;
        let held = "A workspace that was deleted still has this address. Restore it, or pick another one.";
        assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (409, "conflict", held));
        assert_eq!(e.field.as_deref(), Some("address"));
        olga.call("workspace.create", make(33)).await;
        // Nor does one come back when its place is taken.
        full(olga.fails("workspace.restore", json!({"address": "dock-2"})).await);
        olga.call("workspace.delete", json!({"address": "dock-33"})).await;
        olga.call("workspace.restore", json!({"address": "dock-2"})).await;
        async fn all_answer(s: &TestServer) {
            let owner = s.owner();
            assert_eq!(owner.call("client.boot", nothing()).await["workspace"]["name"], "Test");
            for i in 2..=32 {
                let boot = owner.at(&format!("dock-{i}")).call("client.boot", nothing()).await;
                assert_eq!(boot["workspace"]["name"], format!("Dock {i}"));
            }
        }
        drop(olga);
        all_answer(&s).await;
        all_answer(&s.restart().await).await;
    }
}

mod delete {
    use moot_api::{May, Time};
    use moot_server::store;
    use serde_json::{Value, json};

    use crate::access::NO_WORKSPACE;
    use crate::ops::is;
    use crate::server::{TestServer, nothing};
    use crate::signing_in::{another, yes};

    const DAY: i64 = 86_400_000;

    /// A server admin who is not in it deletes it. Its people hear who it was, and another workspace hears nothing.
    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let dock = s.workspace("dock").await;
        let (ada, tom, scout) = (dock.member("ada").await, dock.member("tom").await, dock.bot("scout").await);
        s.member("tom").await;
        dock.owner().call("workspace.update", json!({"name": "Dry Dock"})).await;
        let (olga, root) = (s.owner(), s.outside("root", true).await);
        let (mut here, mut there) = (olga.events().await, ada.events().await);
        let before = olga.call("client.boot", nothing()).await;

        let deleted = root.call("workspace.delete", json!({"address": " /Dock "})).await;
        let now = s.clock().now().0;
        let expected = json!({
            "id": 2, "address": "dock", "name": "Dry Dock", "people_count": 3, "created_at": now, "deleted_at": now,
            "gone_at": now + 14 * DAY, "deleted_by_handle": "root",
        });
        assert_eq!(deleted, expected);
        assert_eq!(there.closed().await, (4401, "deactivated".into()));
        // Nobody opens it any more: not its people, not its owner, not its bot, and it says no more than an address that was never one.
        for client in [&ada, &tom, &dock.owner(), &root] {
            assert_eq!(client.at("dock").fails("client.boot", nothing()).await.message, NO_WORKSPACE);
        }
        assert_eq!(
            scout.fails("client.boot", nothing()).await,
            scout.at("nowhere").fails("client.boot", nothing()).await
        );
        // Who was in it sees that it is gone, and until when it can come back.
        let mine = json!({
            "id": 2, "address": "dock", "name": "Dry Dock", "role": null, "unread": false, "mention_count": 0,
            "deleted_at": now, "gone_at": now + 14 * DAY, "deleted_by_handle": "root",
        });
        assert_eq!(ada.call("account.show", nothing()).await["workspaces"], json!([mine]));
        let toms = tom.call("account.show", nothing()).await["workspaces"].clone();
        assert_eq!((&toms[0], &toms[1]["address"], &toms[1]["role"]), (&mine, &json!("test"), &json!("member")));
        assert_eq!(root.call("account.show", nothing()).await["workspaces"], json!([]));
        assert_eq!(root.call("workspace.list", nothing()).await["items"][0], expected);

        // Again: it is so already, and it stays with whoever was first.
        s.clock().advance(std::time::Duration::from_secs(60));
        assert_eq!(olga.call("workspace.delete", json!({"address": "dock"})).await, expected);
        assert!(here.up_to_now().await.is_empty(), "the other workspace is told");
        assert_eq!(olga.call("client.boot", nothing()).await["me"], before["me"]);

        // Nothing of it is there after a restart either.
        let s = s.restart().await;
        assert_eq!(s.server.workspaces().len(), 1);
        assert_eq!(ada.at("dock").fails("client.boot", nothing()).await.message, NO_WORKSPACE);
        assert_eq!(olga.call("workspace.list", nothing()).await["items"][0], expected);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let dock = s.workspace("dock").await;
        for (client, status, message) in [
            (s.nobody(), 401, "Sign in to go on."),
            (dock.owner().with_token_that(May::Manage).await, 401, "Sign in to go on."),
            // Its own owner: it is a thing of the server.
            (dock.owner(), 403, "Only a server admin can do this."),
            (s.admin("ben").await, 403, "Only a server admin can do this."),
        ] {
            for address in ["dock", "nowhere"] {
                is(client.fails("workspace.delete", json!({"address": address})).await, status, message);
            }
        }
        let keys = s.owner().with_server_token(May::Write).await;
        assert_eq!(keys.fails("workspace.delete", json!({"address": "dock"})).await.status, 403);
        assert_eq!(s.server.workspaces().len(), 2);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let olga = s.owner();
        for address in ["nowhere", "", "..", "%74est", "api"] {
            let e = olga.fails("workspace.delete", json!({"address": address})).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (404, "not_found", Some("address")));
            assert_eq!(e.message, "There is no workspace at this address.");
        }
        for wrong in [nothing(), json!({"address": 1}), json!({"address": "test", "sure": true})] {
            assert_eq!(olga.fails("workspace.delete", wrong).await.code, "invalid");
        }
        assert_eq!(s.server.workspaces().len(), 1);
    }

    /// The caller can wait for the writer after the final preview. The address alone is not enough.
    #[tokio::test]
    async fn delete_checks_the_approved_id_in_the_transaction() {
        let s = TestServer::start().await;
        let id = s.workspace("old").await.app.id;
        drop(s.workspace("dock").await);
        let hash = moot_server::secrets::hash(&s.owner().secret());
        let now = s.clock().now();
        let result = s
            .server
            .accounts
            .write(move |tx, out| {
                let asks = moot_server::identity::Asks { account: store::session(tx, &hash, now)?, caller: None };
                let actor = asks.actor("workspace.delete", moot_api::Noting::Always, Some(1))?;
                moot_server::directory::delete(tx, out, asks.account()?, actor, ("dock", Some(id)), now, now)
            })
            .await;
        let error = moot_api::ApiError::from(result.unwrap_err());
        assert_eq!((error.code, error.field.as_deref()), (moot_api::ErrorCode::Gone, Some("question")));
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM workspaces WHERE deleted_at IS NOT NULL").await, 0);
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM actions WHERE op = 'workspace.delete'").await, 0);
    }

    /// An agent asks, and a person sees what it is and says yes.
    #[tokio::test]
    async fn a_person_says_yes() {
        let s = TestServer::start().await;
        let dock = s.workspace("dock").await;
        let (key, _, olga) = another(&s.owner(), "Mine").await;
        let agent = olga.with_server_token(May::Manage).await;
        let input = json!({"address": "/dock"});
        let asked = agent.needs_a_yes("workspace.delete", input.clone()).await;
        assert_eq!(
            asked["about"]["lines"],
            json!(["/dock, “dock”, 1 person", "For 14 days a server admin can restore it."])
        );
        assert_eq!(asked["about"]["input"]["address"], "dock");
        let pressed = yes(&olga, &key, &asked).await;
        // Somebody joins while they look at it: it is still the same one.
        dock.member("ada").await;
        assert_eq!(s.server.workspaces().len(), 2, "it asks, and does it all the same");
        let (told, _, olga) = olga.sign_in("allow.answer", pressed).await;
        assert_eq!(told, json!({"outcome": "done", "message": null}));
        assert_eq!(s.server.workspaces().len(), 1);
        let again = json!({"address": "dock", "question": asked["question"]});
        assert_eq!(agent.call("workspace.delete", again).await["deleted_by_handle"], "olga");
        // It is so already, so nobody is asked.
        assert_eq!(agent.call("workspace.delete", input).await["deleted_by_handle"], "olga");

        // An address that somebody made another one of since is not what they said yes to.
        drop(s.workspace("zoo").await);
        let input = json!({"address": "zoo"});
        let asked = agent.needs_a_yes("workspace.delete", input.clone()).await;
        let pressed = yes(&olga, &key, &asked).await;
        s.server
            .accounts
            .write(|tx, out| {
                tx.execute("UPDATE workspaces SET address = 'old-zoo' WHERE address = 'zoo'", [])?;
                let id = store::add_workspace(tx, 0, "zoo", "zoo", Time(0), None)?;
                store::make_ready(tx, out, id)
            })
            .await
            .unwrap();
        let e = olga.fails("allow.answer", pressed).await;
        assert_eq!((e.status, e.code.as_str()), (409, "conflict"), "{e:?}");
        assert!(!e.message.contains("Look again"));
        let poll = json!({"address": "zoo", "question": asked["question"]});
        let gone = agent.fails("workspace.delete", poll).await;
        assert_eq!((gone.status, gone.code.as_str(), gone.field.as_deref()), (410, "gone", Some("question")));
        assert_eq!(
            gone.message,
            "This question is over. It may have been done: look first, and then ask again without question."
        );
        let page = json!({"secret": crate::signing_in::secret_of(&asked)});
        let shown = olga.with_session().await.call("allow.show", page).await;
        assert_eq!(shown["outcome"], "refused");
        assert!(shown["start"].is_null());
        assert_eq!(s.ask_server("SELECT json(count(*)) FROM actions WHERE op = 'workspace.delete'").await, 1);
        assert_eq!(
            s.ask_server("SELECT json(count(*)) FROM workspaces WHERE deleted_at IS NULL").await,
            Value::from(3)
        );
    }
}

mod restore {
    use moot_api::May;
    use serde_json::{Value, json};

    use crate::access::NO_WORKSPACE;
    use crate::ops::is;
    use crate::server::{Options, TestServer, nothing};

    /// All of it is there again, and whoever changed their handle meanwhile has the new one.
    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let dock = s.workspace("dock").await;
        let (ada, tom, owner) = (dock.member("ada").await, dock.member("tom").await, dock.owner());
        let (hers, bots) = (ada.with_token().await, dock.bot("ada-l").await);
        let file = ada.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await;
        ada.call("message.send", json!({"channel": "general", "text": "Hello", "file_ids": [file]})).await;
        owner.call("user.deactivate", json!({"user": "tom"})).await;
        let invite = dock.link(&owner.invite(nothing()).await);
        drop(dock);
        let (olga, input) = (s.owner(), json!({"address": "dock"}));
        olga.call("workspace.delete", input.clone()).await;
        assert_eq!(hers.fails("client.boot", nothing()).await.status, 401);
        ada.call("account.update", json!({"handle": "ada-l"})).await;

        let agent = olga.with_server_token(May::Manage).await;
        let restored = agent.call("workspace.restore", json!({"address": "/dock"})).await;
        let same = json!({
            "id": 2, "address": "dock", "name": "dock", "people_count": 2, "created_at": s.clock().now(),
            "deleted_at": null, "gone_at": null, "deleted_by_handle": null,
        });
        assert_eq!(restored, same);
        assert_eq!(hers.call("client.boot", nothing()).await["me"]["user"]["handle"], "ada-l");
        // A bot gives way to a person, as at a start.
        assert_eq!(bots.call("client.boot", nothing()).await["me"]["user"]["handle"], "ada-l-2");
        assert_eq!(tom.fails("client.boot", nothing()).await.message, NO_WORKSPACE);
        let there = ada.call("message.list", json!({"channel": "general"})).await;
        assert_eq!(there["items"][0]["text"], "Hello");
        let res = ada.raw(ada.request(axum::http::Method::GET, &format!("/dock/files/{file}/plan.pdf"))).await;
        assert_eq!(res.bytes().await.unwrap().as_ref(), b"%PDF-1.7");
        assert_eq!(ada.call("account.show", nothing()).await["workspaces"][0]["role"], "member");
        s.member("ben").await.call("invite.join", invite).await;
        // It hears again what happens.
        let mut events = ada.events().await;
        owner.call("message.send", json!({"channel": "general", "text": "We are back"})).await;
        assert_eq!(events.next("message.created").await["data"]["message"]["text"], "We are back");

        // Again, and one that was never deleted: it is so already.
        for address in ["dock", "test"] {
            assert_eq!(olga.call("workspace.restore", json!({"address": address})).await["deleted_at"], Value::Null);
        }
        let s = s.restart().await;
        assert_eq!(s.server.workspaces().len(), 2);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let owner = s.workspace("dock").await.owner();
        s.owner().call("workspace.delete", json!({"address": "dock"})).await;
        for (client, status, message) in [
            (s.nobody(), 401, "Sign in to go on."),
            (owner, 403, "Only a server admin can do this."),
            (s.admin("ben").await, 403, "Only a server admin can do this."),
        ] {
            for address in ["dock", "nowhere"] {
                is(client.fails("workspace.restore", json!({"address": address})).await, status, message);
            }
        }
        let keys = s.owner().with_server_token(May::Write).await;
        assert_eq!(keys.fails("workspace.restore", json!({"address": "dock"})).await.status, 403);
        assert_eq!(s.server.workspaces().len(), 1);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let olga = s.owner();
        for address in ["nowhere", "", ".."] {
            let e = olga.fails("workspace.restore", json!({"address": address})).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (404, "not_found", Some("address")));
            assert_eq!(e.message, "There is no workspace at this address.");
        }
        for wrong in [nothing(), json!({"address": 1}), json!({"address": "test", "sure": true})] {
            assert_eq!(olga.fails("workspace.restore", wrong).await.code, "invalid");
        }
    }

    /// Somebody removed its folder or schema by hand, or put back a backup without it.
    #[tokio::test]
    async fn without_its_folder() {
        let s = TestServer::start().await;
        drop(s.workspace("dock").await);
        let (olga, input) = (s.owner(), json!({"address": "dock"}));
        olga.call("workspace.delete", input.clone()).await;
        if s.dir().join("postgres.instance").exists() {
            let drop_schema = "DROP SCHEMA moot_workspace_2 CASCADE";
            s.server.accounts.write(move |tx, _| Ok(tx.execute_batch(drop_schema)?)).await.unwrap();
        } else {
            std::fs::remove_dir_all(s.dir().join("workspaces/2")).unwrap();
        }
        for _ in 0..2 {
            let e = olga.fails("workspace.restore", input.clone()).await;
            assert_eq!(e.code, "conflict");
            is(e, 409, "The data of /dock is not there any more.");
        }
        // It is no reason not to start either.
        let s = s.restart().await;
        assert_eq!(s.server.workspaces().len(), 1);
    }

    /// The demo is in memory, and with the last who holds it it is gone.
    #[tokio::test]
    async fn in_the_demo() {
        let s = TestServer::with(Options { demo: true, ..Default::default() }).await;
        let (root, input) = (s.outside("root", true).await, json!({"address": "canal-rowing"}));
        root.call("workspace.delete", input.clone()).await;
        let e = root.fails("workspace.restore", input).await;
        is(e, 409, "The data of /canal-rowing is not there any more.");
    }
}

mod update {
    use serde_json::json;

    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben, bot) = (s.member("ada").await, s.admin("ben").await, s.bot("bot").await);
        let mut open = [ada.events().await, ben.events().await, bot.events().await];
        let before = ada.call("client.boot", nothing()).await;

        let workspace = ben.call("workspace.update", json!({"name": "  Harbour \t Bikes\u{200b} "})).await;
        let created = &before["workspace"]["created_at"];
        assert_eq!(
            workspace,
            json!({
                "id": 1, "address": "test", "name": "Harbour Bikes", "general_channel_id": s.general, "created_at": created,
            })
        );
        let boot = ada.call("client.boot", nothing()).await;
        assert_eq!((&boot["workspace"], &boot["seq"]), (&workspace, &json!(1)));
        // The server's copy, for who has more than one workspace.
        assert_eq!(s.ask_server("SELECT json_array(name) FROM workspaces").await, json!(["Harbour Bikes"]));

        // The name it has already: that works, and there is nothing to tell.
        assert_eq!(s.owner().call("workspace.update", json!({"name": "Harbour Bikes "})).await, workspace);
        for stream in &mut open {
            let told = json!([{
                "seq": 1, "at": s.clock().now(), "type": "workspace.updated", "data": {"workspace": workspace},
            }]);
            assert_eq!(json!(stream.up_to_now().await), told);
        }
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let mut events = ada.events().await;
        for client in [ada, s.bot("bot").await] {
            let e = client.fails("workspace.update", json!({"name": "Mine"})).await;
            assert_eq!(
                (e.status, e.code.as_str(), e.message.as_str()),
                (403, "forbidden", "Only an admin can do this.")
            );
            // Said before anything about the input.
            assert_eq!(client.fails("workspace.update", json!({"name": ""})).await.status, 403);
        }
        assert_eq!(s.owner().call("client.boot", nothing()).await["workspace"]["name"], "Test");
        assert!(events.up_to_now().await.is_empty());
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let (olga, mut events) = (s.owner(), s.owner().events().await);
        for (name, message) in
            [("", "Enter a name."), (" \u{202e}\n", "Enter a name."), (&"é".repeat(81), "Use at most 80 characters.")]
        {
            let e = olga.fails("workspace.update", json!({"name": name})).await;
            assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (400, "invalid", message));
            assert_eq!(e.field.as_deref(), Some("name"));
        }
        for (input, field) in [
            (nothing(), "name"),
            (json!({"name": null}), "name"),
            (json!({"name": 1}), "name"),
            (json!({"name": "A", "general_channel_id": 2}), "general_channel_id"),
        ] {
            let e = olga.fails("workspace.update", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
        }
        assert_eq!(s.owner().call("client.boot", nothing()).await["workspace"]["name"], "Test");
        assert!(events.up_to_now().await.is_empty());

        let longest = "é".repeat(80);
        assert_eq!(olga.call("workspace.update", json!({"name": longest})).await["name"], longest);
    }
}

mod list_actions {
    use crate::server::{TestServer, nothing};
    use moot_api::May;
    use moot_server::store;
    use serde_json::json;
    use std::time::Duration;

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben, outside) = (s.admin("ada").await, s.member("ben").await, s.owner());
        let channel = s.private("surprise", &[ada.id, ben.id]).await;
        let sent = ben.call("message.send", json!({"channel":channel, "text":"Confidential"})).await;
        ada.call("message.delete", json!({"message_id":sent["id"]})).await;
        ada.call("channel.remove_member", json!({"channel":channel,"user":ben.id})).await;
        ada.call("user.update", json!({"name":"Ada Today"})).await;
        let page = ada.call("workspace.list_actions", json!({"user":"ada", "limit":1})).await;
        let from_top = json!({"limit":1, "user":"ada", "cursor":i64::MAX.to_string()});
        assert_eq!(ada.call("workspace.list_actions", from_top).await, page);
        let first = &page["items"][0];
        assert_eq!(first["target_id"], ben.id);
        assert_eq!(first["channel_id"], channel);
        assert_eq!(first["sentence"], "“Ada Today” took “ben” out of #surprise.");
        let next = ada.call("workspace.list_actions", json!({"user":ada.id, "cursor":page["next_cursor"]})).await;
        assert_eq!(next["items"][0]["sentence"], "“Ada Today” deleted a message in #surprise.");
        assert!(!next.to_string().contains("Confidential"));
        assert!(next["next_cursor"].is_null());
        let hidden = outside.call("workspace.list_actions", nothing()).await;
        assert_eq!(hidden["count"], 2);
        assert!(!hidden.to_string().contains("surprise"));
        assert!(!hidden.to_string().contains("ben"));
        for action in hidden["items"].as_array().unwrap() {
            assert!(action["channel_id"].is_null() && action["target_id"].is_null());
            assert!(action["sentence"].as_str().unwrap().contains("a private channel"));
        }
        // A restart can leave old rows on disk until the next clean-up.
        s.clock().advance(Duration::from_secs(365 * 86_400));
        let viewer = outside.with_session().await;
        assert_eq!(viewer.call("workspace.list_actions", nothing()).await["count"], 2);
        s.clock().advance(Duration::from_millis(1));
        assert_eq!(viewer.call("workspace.list_actions", nothing()).await["count"], 0);
        assert_eq!(s.ask("SELECT json(count(*)) FROM actions").await, 2);
        let old = s.clock().now();
        s.app.store.write(move |tx, out| store::clean_up(tx, out, old)).await.unwrap();
        assert_eq!(s.ask("SELECT json(count(*)) FROM actions").await, 0);
    }

    #[tokio::test]
    async fn refused() {
        let s = TestServer::start().await;
        for caller in [s.bot("bot").await, s.member("ada").await, s.owner().with_token_that(May::Write).await] {
            assert_eq!(caller.fails("workspace.list_actions", nothing()).await.status, 403);
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        assert_eq!(s.owner().fails("workspace.list_actions", json!({"cursor":"0"})).await.status, 400);
        assert_eq!(s.owner().fails("workspace.list_actions", json!({"user":"nobody"})).await.status, 404);
    }
}
