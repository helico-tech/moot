mod list {
    use moot_server::store::newest_seq;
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
        let half = "INSERT INTO workspaces (address, name, created_at) VALUES ('half', 'Half', 0)";
        s.server.accounts.write(move |tx, _| Ok(tx.execute(half, [])?)).await.unwrap();
        let root = s.outside("root", true).await;
        // What `gone` leaves in the server's own list, `user.deactivate` takes out.
        let out = "DELETE FROM memberships WHERE account_id = (SELECT id FROM accounts WHERE handle = 'gus')";
        s.server.accounts.write(move |tx, _| Ok(tx.execute(out, [])?)).await.unwrap();

        let at = s.clock().now();
        let one = |id: i64, address: &str, name: &str, people: u32| json!({"id": id, "address": address, "name": name, "people_count": people, "created_at": at});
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

    use crate::ops::types;
    use crate::server::{TestServer, nothing};

    /// The folders of the workspaces.
    fn folders(s: &TestServer) -> Vec<String> {
        let all = fs::read_dir(s.dir().join("workspaces")).unwrap();
        let mut all: Vec<_> = all.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let olga = s.owner();
        let mut here = olga.events().await;
        let made = olga.call("workspace.create", json!({"name": " The  Dock ", "address": " The-Dock2 "})).await;
        assert_eq!(
            made,
            json!({
                "id": 2, "address": "the-dock2", "name": "The Dock", "role": "owner", "unread": false,
                "mention_count": 0,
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
        assert!(shown["workspaces"].as_array().unwrap().contains(&made), "{shown}");

        assert_eq!(folders(&s), ["1", "2"]);
        let mode = |path: &str| fs::metadata(s.dir().join(path)).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode("workspaces"), mode("workspaces/2"), mode("workspaces/2/moot.db")), (0o700, 0o700, 0o600));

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
        assert_eq!(folders(&s), ["1", "2"]);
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
        assert_eq!(folders(&s), ["1"]);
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
        let stuck = "CREATE TRIGGER stuck BEFORE UPDATE ON workspaces BEGIN SELECT raise(ABORT, 'stuck'); END";
        s.server.accounts.write(move |tx, _| Ok(tx.execute_batch(stuck)?)).await.unwrap();
        let input = json!({"name": "Dock", "address": "dock"});
        let e = olga.fails("workspace.create", input.clone()).await;
        assert_eq!((e.status, e.message.as_str()), (500, "That didn’t work. Try again."));
        assert_eq!(folders(&s), ["1"]);
        assert_eq!(s.ask_server("SELECT json_group_array(id) FROM workspaces").await, json!([1]));
        s.server.accounts.write(|tx, _| Ok(tx.execute_batch("DROP TRIGGER stuck")?)).await.unwrap();
        assert_eq!(olga.call("workspace.create", input).await["id"], 3);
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
