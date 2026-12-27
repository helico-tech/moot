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

mod upload {
    use base64::Engine;
    use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD};
    use moot_api::May;
    use serde_json::{Value, json};

    use crate::ops::refused_without_a_session;
    use crate::server::{Options, TestServer};

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nand so on";

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await.with_token().await;
        let mut events = s.owner().events().await;

        // In the call itself.
        let input = json!({
            "name": "../plans/Frame.png", "content": STANDARD.encode(PNG), "type": "text/plain", "width": 1600, "height": 1200,
        });
        let made = ada.call("file.upload", input).await;
        let file = json!({
            "id": 1, "user_id": ada.id, "message_id": null, "name": "Frame.png", "type": "image/png", "size": PNG.len(),
            "width": 1600, "height": 1200, "url": "/test/files/1/Frame.png", "created_at": s.clock().now(),
        });
        assert_eq!(made, json!({"file": file, "upload_url": null, "expires_at": null}));
        let sent = ada.call("message.send", json!({"channel": "general", "file_ids": [1]})).await;
        assert_eq!(sent["files"][0]["id"], 1);
        let res = s.owner().raw(s.owner().request(axum::http::Method::GET, "/test/files/1/x")).await;
        assert_eq!(res.bytes().await.unwrap(), PNG);

        // The type and the size of a picture, as for an upload of a browser.
        for (bytes, more, kind, width) in [
            (PNG, json!({}), "image/png", None),
            (PNG, json!({"width": 5}), "image/png", None),
            (b"hi", json!({"type": "Text/Plain; charset=utf-8", "width": 5, "height": 5}), "text/plain", None),
            (b"hi", json!({"type": "image/png"}), "application/octet-stream", None),
            (b"hi", json!({"type": "text/html"}), "application/octet-stream", None),
            (b"hi", json!({"type": "no type"}), "application/octet-stream", None),
            (b"hi", json!({}), "application/octet-stream", None),
            (b"<svg>", json!({"type": "image/svg+xml", "width": 5, "height": 6}), "image/svg+xml", Some(5)),
        ] {
            let mut input = json!({"name": "a", "content": STANDARD.encode(bytes)});
            input.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
            let file = ada.call("file.upload", input.clone()).await["file"].clone();
            assert_eq!((&file["type"], &file["width"]), (&json!(kind), &json!(width)), "{input}");
        }

        // An address, for more than fits. Whole, so that `curl` takes it as it is.
        let made = ada.call("file.upload", json!({"name": "a"})).await;
        let start = format!("http://{}/test/api/v1/files?key=", ada.header("host"));
        assert!(made["upload_url"].as_str().unwrap().starts_with(&start), "{made}");
        assert_eq!((&made["file"], &made["expires_at"]), (&Value::Null, &json!(s.clock().now().0 + 600_000)));
        let created = events.up_to_now().await;
        assert_eq!(created.iter().filter(|e| e["type"] == "message.created").count(), 1);
        assert_eq!(created.len(), 1, "nobody hears of a file before it is sent: {created:?}");

        let s = TestServer::with(Options { url: Some("https://chat.example.com".into()), ..Default::default() }).await;
        let made = s.member("ada").await.with_token().await.call("file.upload", json!({"name": "a"})).await;
        let start = "https://chat.example.com/test/api/v1/files?key=";
        assert!(made["upload_url"].as_str().unwrap().starts_with(start), "{made}");
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("file.upload", json!({"name": "a"})).await;
        let s = TestServer::start().await;
        let reader = s.member("ada").await.with_token_that(May::Read).await;
        for input in [json!({"name": "a"}), json!({"name": "a", "content": "aGk="})] {
            let e = reader.fails("file.upload", input).await;
            assert_eq!((e.status, e.code.as_str()), (403, "forbidden"));
        }
        assert_eq!(s.ask("SELECT json(count(*)) FROM files").await, 0);
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        // Broken into lines, and without its end.
        let most = STANDARD_NO_PAD.encode(vec![b'a'; 180_000]);
        let lines = most.as_bytes().chunks(76).map(|line| std::str::from_utf8(line).unwrap()).collect::<Vec<_>>();
        let made = ada.call("file.upload", json!({"name": "a", "content": lines.join("\r\n")})).await;
        assert_eq!(made["file"]["size"], 180_000);
        let made = ada.call("file.upload", json!({"name": "a", "content": "aGk"})).await;
        assert_eq!(made["file"]["size"], 2);

        let too_much = "content takes a file of up to 180 KB. Leave it out, and send the bytes to the upload_url.";
        for (content, status, code, message) in [
            (STANDARD.encode(vec![b'a'; 180_001]), 413, "too_large", too_much),
            ("!".into(), 400, "invalid", "This is not base64."),
            ("a".into(), 400, "invalid", "This is not base64."),
            ("aGk-_w==".into(), 400, "invalid", "This is not base64."),
            ("data:text/plain;base64,aGk=".into(), 400, "invalid", "This is not base64."),
            (String::new(), 400, "invalid", "This file is empty."),
            (" \n".into(), 400, "invalid", "This file is empty."),
        ] {
            let e = ada.fails("file.upload", json!({"name": "a", "content": content})).await;
            let said = (e.status, e.code.as_str(), e.message.as_str(), e.field.as_deref());
            assert_eq!(said, (status, code, message, Some("content")));
        }
        assert_eq!(s.ask("SELECT json(count(*)) FROM files").await, 2);

        // The limit of whoever hosts counts too.
        let s = TestServer::with(Options { max_upload: 5, ..Default::default() }).await;
        let input = json!({"name": "a.txt", "content": STANDARD.encode("123456")});
        let e = s.member("ada").await.fails("file.upload", input).await;
        assert_eq!((e.status, e.message.as_str()), (413, "a.txt is too big. The limit is 5 bytes."));
    }
}

mod download {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    use serde_json::json;

    use crate::ops::{is, refused_without_a_session};
    use crate::server::{Client, TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await.with_token().await);
        let id = ada.upload("Frame plan.pdf", "", b"%PDF-1.7").await;
        ada.call("message.send", json!({"channel": "general", "file_ids": [id]})).await;
        let got = ben.call("file.download", json!({"file_id": id})).await;
        assert_eq!(got["file"], ben.call("file.show", json!({"file_id": id})).await);
        let start = format!("http://{}/test/files/{id}/Frame%20plan.pdf?key=", ada.header("host"));
        assert!(got["download_url"].as_str().unwrap().starts_with(&start), "{got}");
        assert_eq!(got["expires_at"], json!(s.clock().now().0 + 600_000));
        assert_eq!((&got["content"], &got["content_is_base64"]), (&json!(null), &json!(false)));
    }

    /// What `inline` gives of a file with these bytes: the text, whether it is base64, or that it is too big.
    async fn inline(ada: &Client, kind: &str, bytes: &[u8]) -> Option<(String, bool)> {
        let id = ada.upload("a", kind, bytes).await;
        let input = json!({"file_id": id, "inline": true});
        let res = ada.raw(ada.request(axum::http::Method::POST, &ada.path("file.download")).json(&input)).await;
        if res.status() == 200 {
            let got = res.json::<serde_json::Value>().await.unwrap();
            return Some((got["content"].as_str().unwrap().into(), got["content_is_base64"].as_bool().unwrap()));
        }
        let e = ada.fails("file.download", input).await;
        let why = "This file is too big for that. Use the download_url.";
        assert_eq!((e.status, e.message.as_str(), e.field.as_deref()), (400, why, Some("inline")));
        None
    }

    #[tokio::test]
    async fn puts_the_file_in_the_answer() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        let base64 = |bytes: &[u8]| Some((STANDARD.encode(bytes), true));
        let text = |text: &str| Some((text.to_string(), false));

        // Whatever its type says.
        for (kind, bytes) in [
            ("text/plain", "Tea\r\n\tand 漬物 🎉"),
            ("application/x-www-form-urlencoded", "a,b"),
            ("application/json", "{}"),
            ("image/svg+xml", "<svg>"),
        ] {
            assert_eq!(inline(&ada, kind, bytes.as_bytes()).await, text(bytes), "{kind}");
        }
        for bytes in [&b"a\0b"[..], b"\x1b[2J", b"\xff\xfe", "a\u{85}b".as_bytes()] {
            assert_eq!(inline(&ada, "text/plain", bytes).await, base64(bytes), "{bytes:?}");
        }

        // As much as an agent can take, and one more.
        for (letter, most) in [("a", 40_000), ("茶", 40_000), ("🎉", 20_000)] {
            let long = letter.repeat(most);
            assert_eq!(inline(&ada, "text/plain", long.as_bytes()).await, text(&long), "{letter}");
            assert_eq!(inline(&ada, "text/plain", (long + "a").as_bytes()).await, None, "{letter}");
        }
        let of = |start: &[u8], size: usize| [start, &vec![0; size - start.len()]].concat();
        let pdf = of(b"%PDF-", 30_000);
        assert_eq!(inline(&ada, "", &pdf).await, base64(&pdf));
        assert_eq!(inline(&ada, "", &of(b"%PDF-", 30_001)).await, None);
        for start in [&b"\x89PNG\r\n\x1a\n"[..], b"\xff\xd8\xff", b"GIF89a", b"RIFF\0\0\0\0WEBP"] {
            let picture = of(start, 1_000_000);
            assert_eq!(inline(&ada, "", &picture).await, base64(&picture));
            assert_eq!(inline(&ada, "", &of(start, 1_000_001)).await, None);
        }
        // No agent can look at this one, so it is as any other file.
        assert_eq!(inline(&ada, "", &of(b"\0\0\0\x1cftypavif", 30_001)).await, None);
    }

    #[tokio::test]
    async fn refused() {
        refused_without_a_session("file.download", json!({"file_id": 1})).await;
        let s = TestServer::start().await;
        let (ada, ben) = (s.member("ada").await, s.member("ben").await);
        let loose = ada.upload("a", "text/plain", b"a").await;
        for inline in [false, true] {
            for id in [loose, 999] {
                let input = json!({"file_id": id, "inline": inline});
                is(ben.fails("file.download", input).await, 404, "That file is gone.");
            }
        }
    }

    #[tokio::test]
    async fn bad_input() {
        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for (input, field) in [(nothing(), "file_id"), (json!({"file_id": 1, "inline": "yes"}), "inline")] {
            let e = ada.fails("file.download", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field.as_deref()), (400, "invalid", Some(field)));
        }
    }
}
