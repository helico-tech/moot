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
        assert_eq!(workspace, json!({"name": "Harbour Bikes", "general_id": s.general, "created_at": created}));
        let boot = ada.call("client.boot", nothing()).await;
        assert_eq!((&boot["workspace"], &boot["seq"]), (&workspace, &json!(1)));
        assert_eq!(s.nobody().call("server.info", nothing()).await["name"], "Harbour Bikes");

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
        assert_eq!(s.nobody().call("server.info", nothing()).await["name"], "Test");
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
        for input in [nothing(), json!({"name": null}), json!({"name": 1}), json!({"name": "A", "general_id": 2})] {
            let e = olga.fails("workspace.update", input).await;
            assert_eq!((e.status, e.code.as_str(), e.field), (400, "invalid", None));
        }
        assert_eq!(s.nobody().call("server.info", nothing()).await["name"], "Test");
        assert!(events.up_to_now().await.is_empty());

        let longest = "é".repeat(80);
        assert_eq!(olga.call("workspace.update", json!({"name": longest})).await["name"], longest);
    }
}
