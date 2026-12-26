mod info {
    use moot_server::store::newest_seq;
    use serde_json::json;

    use crate::server::{Options, TestServer, nothing};

    #[tokio::test]
    async fn works() {
        let version = env!("CARGO_PKG_VERSION");
        let s = TestServer::with(Options { empty: true, ..Default::default() }).await;
        let info = s.nobody().call("server.info", nothing()).await;
        assert_eq!(
            info,
            json!({"version": version, "needs_setup": true, "open_at": null, "demo": null, "min_password": 10})
        );

        let s = TestServer::start().await;
        let ada = s.member("ada").await;
        for caller in [&s.nobody(), &ada] {
            let info = caller.call("server.info", nothing()).await;
            assert_eq!(
                info,
                json!({"version": version, "needs_setup": false, "open_at": null, "demo": null, "min_password": 10})
            );
        }
        assert_eq!(s.app.store.read(newest_seq).await.unwrap(), 0, "a query writes no event");

        // A web app that is open sees in the next ping that the server is another version.
        let ping = ada.stream("").await.next("ping").await;
        assert_eq!(ping["data"]["version"], version);
    }
}
