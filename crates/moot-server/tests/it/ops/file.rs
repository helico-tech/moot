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
            "width": null, "height": null, "url": format!("/files/{id}/plan.pdf"), "created_at": s.clock().now(),
        });
        assert_eq!(ada.call("file.show", json!({"file_id": id})).await, loose);
        assert!(events.up_to_now().await.is_empty(), "nobody hears of a file before it is sent");
        let sent = ada.call("message.send", json!({"channel": "general", "text": "Here", "files": [id]})).await;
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
        ada.call("message.send", json!({"channel": secret, "files": [hidden]})).await;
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
        for input in [nothing(), json!({"file_id": "1"}), json!({"file_id": 1, "name": "a"})] {
            let e = ada.fails("file.show", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field), (400, "invalid", None));
        }
    }
}
