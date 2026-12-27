mod show {
    use serde_json::json;

    use crate::ops::{is, refused_without_a_session};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let id = ada.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await;
        let mut events = ben.events().await;
        let loose = json!({
            "id": id, "user_id": ada.id, "message_id": null, "name": "plan.pdf", "type": "application/pdf", "size": 8,
            "width": null, "height": null, "url": format!("/test/files/{id}/plan.pdf"), "created_at": s.clock().now(),
        });
        assert_eq!(ada.call("file.show", json!({"file_id": id})).await, loose);
        assert!(events.up_to_now().await.is_empty(), "nobody hears of a file before it is sent");
        let sent = ada.call("message.send", json!({"channel": "general", "text": "Here", "file_ids": [id]})).await;
        for client in [&ada, &ben, &s.bot("bot").await] {
            let file = client.call("file.show", json!({"file_id": id})).await;
            assert_eq!((&file["message_id"], json!([file])), (&sent["id"], sent["files"].clone()));
        }
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("file.show", json!({"file_id": 1})).await;
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let (loose, hidden) = (ada.upload("a", "text/plain", b"a").await, ada.upload("b", "text/plain", b"b").await);
        let secret = s.private("secret", &[ada.id, ben.id]).await;
        ada.call("message.send", json!({"channel": secret, "file_ids": [hidden]})).await;
        ben.call("file.show", json!({"file_id": hidden})).await;
        ben.call("channel.leave", json!({"channel": secret})).await;
        // Who left has no more access, and no admin has more than others.
        for client in [&ben, &s.admin("cleo").await, &s.owner()] {
            for id in [loose, hidden] {
                is(client.fails("file.show", json!({"file_id": id})).await, 404, "That file is gone.");
            }
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for id in [0, -1, 999] {
            is(ada.fails("file.show", json!({"file_id": id})).await, 404, "That file is gone.");
        }
        for (input, field) in
            [(nothing(), "file_id"), (json!({"file_id": "1"}), "file_id"), (json!({"file_id": 1, "name": "a"}), "name")]
        {
            let e = ada.fails("file.show", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
        }
    }
}

mod delete {
    use std::time::Duration;

    use serde_json::{Value, json};

    use crate::ops::{is, refused_without_a_session, types};
    use crate::server::{TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let file = async |name: &str| ada.upload(name, "text/plain", name.as_bytes()).await;
        let (loose, one, two, alone) = (file("loose").await, file("one").await, file("two").await, file("alone").await);
        let mut his = ben.events().await;
        assert_eq!(ada.call("file.delete", json!({"file_id": loose})).await, nothing());
        is(ada.fails("file.show", json!({"file_id": loose})).await, 404, "That file is gone.");
        assert!(his.up_to_now().await.is_empty(), "nobody has heard of it");

        let sent = ada.call("message.send", json!({"channel": "general", "text": "Hi", "file_ids": [one, two]})).await;
        s.clock().advance(Duration::from_secs(60));
        ada.call("file.delete", json!({"file_id": one})).await;
        let heard = his.up_to_now().await;
        assert_eq!(types(&heard), ["message.created", "message.updated"]);
        // The rest of the message is as it was, and nobody has edited it.
        let mut left = sent.clone();
        left["files"].as_array_mut().unwrap().remove(0);
        assert_eq!((&left["files"][0]["name"], &left["edited_at"]), (&json!("two"), &Value::Null));
        assert_eq!(heard[1]["data"], json!({"message": left, "thread": null}));
        assert_eq!(ben.call("message.show", json!({"message_id": sent["id"]})).await, left);
        for client in [&ada, &ben] {
            is(client.fails("file.delete", json!({"file_id": one})).await, 404, "That file is gone.");
        }

        // Its text is enough to stay. Without one the message goes with its last file.
        ada.call("file.delete", json!({"file_id": two})).await;
        let reply = json!({"channel": "general", "thread_id": sent["id"], "file_ids": [alone]});
        let reply = ada.call("message.send", reply).await;
        assert_eq!(types(&his.up_to_now().await), ["message.updated", "message.created"]);
        ada.call("file.delete", json!({"file_id": alone})).await;
        let heard = his.up_to_now().await;
        let (gone, thread) = (&heard[0]["data"]["message"], &heard[0]["data"]["thread"]);
        assert_eq!((types(&heard), &gone["id"]), (vec!["message.deleted"], &reply["id"]));
        assert_eq!((&gone["deleted_at"], &gone["files"]), (&json!(s.clock().now()), &json!([])));
        assert_eq!((&thread["id"], &thread["reply_count"]), (&sent["id"], &json!(0)));
        is(ben.fails("message.show", json!({"message_id": reply["id"]})).await, 404, "That message is gone.");

        // Whoever was away hears of no file either.
        let missed = ben.events_since(0).await.until(|e| e["type"] == "ping").await;
        let about: Vec<_> = missed.iter().filter(|e| e["data"]["message"].is_object()).collect();
        assert_eq!(about.len(), 5);
        assert!(about.iter().all(|e| e["data"]["message"]["files"] == json!([])), "{about:?}");
    }

    /// A browser that takes a file off a message it is writing: another tab can have sent the same one.
    #[tokio::test]
    async fn only_while_nobody_has_sent_it() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let id = ada.upload("plan.txt", "text/plain", b"plan").await;
        let sent = ada.call("message.send", json!({"channel": "general", "file_ids": [id]})).await;
        let input = json!({"file_id": id, "only_unsent": true});
        is(ada.fails("file.delete", input).await, 409, "This file is on a message now, so it stays.");
        assert_eq!(ada.call("message.show", json!({"message_id": sent["id"]})).await, sent);
        let loose = ada.upload("plan.txt", "text/plain", b"plan").await;
        ada.call("file.delete", json!({"file_id": loose, "only_unsent": true})).await;
        is(ada.fails("file.show", json!({"file_id": loose})).await, 404, "That file is gone.");
    }

    /// An admin that of somebody else, also in an archived channel, and without being in it.
    #[tokio::test]
    async fn an_admin_takes_away_what_must_not_be_there() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        ada.call("channel.create", json!({"name": "plans"})).await;
        let id = ada.upload("plan.txt", "text/plain", b"plan").await;
        ada.call("message.send", json!({"channel": "plans", "file_ids": [id]})).await;
        ada.call("channel.archive", json!({"channel": "plans"})).await;
        s.admin("cleo").await.call("file.delete", json!({"file_id": id})).await;
        assert_eq!(ada.call("message.list", json!({"channel": "plans"})).await["count"], 0);
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("file.delete", json!({"file_id": 1})).await;
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let (loose, sent) = (ada.upload("a", "text/plain", b"a").await, ada.upload("b", "text/plain", b"b").await);
        let hidden = ada.upload("c", "text/plain", b"c").await;
        ada.call("message.send", json!({"channel": "general", "file_ids": [sent]})).await;
        let secret = s.private("secret", &[ada.id]).await;
        ada.call("message.send", json!({"channel": secret, "file_ids": [hidden]})).await;
        let only = "Only an admin can do this, or the person who uploaded it.";
        is(ben.fails("file.delete", json!({"file_id": sent})).await, 403, only);
        // Nor does an admin learn of what they cannot read.
        for client in [&ben, &s.admin("cleo").await, &s.owner()] {
            for id in [loose, hidden] {
                is(client.fails("file.delete", json!({"file_id": id})).await, 404, "That file is gone.");
            }
        }
        for id in [loose, sent, hidden] {
            ada.call("file.show", json!({"file_id": id})).await;
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for id in [0, -1, 999] {
            is(ada.fails("file.delete", json!({"file_id": id})).await, 404, "That file is gone.");
        }
        for (input, field) in
            [(nothing(), "file_id"), (json!({"file_id": "1"}), "file_id"), (json!({"file_id": 1, "name": "a"}), "name")]
        {
            let e = ada.fails("file.delete", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
        }
        let (picture, me) = (ada.upload("me.png", "image/png", b"\x89PNG\r\n\x1a\n").await, ada.id);
        let sql = "UPDATE users SET avatar_file_id = ?1 WHERE id = ?2";
        s.app.store.write(move |tx, _| Ok(tx.execute(sql, [picture, me])?)).await.unwrap();
        let words = "This is somebody’s picture. Change it in their profile.";
        is(ada.fails("file.delete", json!({"file_id": picture})).await, 400, words);
        ada.call("file.show", json!({"file_id": picture})).await;
    }
}
