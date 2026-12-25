//! The made-up team of `moot serve --demo`.

use argon2::{Argon2, PasswordVerifier};
use moot_api::{ChannelKind, EventBody, Time, Workspace};
use moot_server::store::{self, Sent, Store, newest_seq};
use moot_server::{App, Clock, demo};

/// 2026-03-12 14:30 UTC, as for the screenshots.
const NOW: i64 = 1_773_325_800_000;

async fn filled() -> App {
    let clock = Clock::stopped_at(Time(NOW));
    let app = App::new(Store::in_memory(clock.clone()).unwrap(), clock);
    demo::fill(&app).await.unwrap();
    app
}

#[tokio::test]
async fn the_team() {
    // Two at once: each has a database of its own.
    let (app, _other) = (filled().await, filled().await);
    let people = app.store.read(|tx| {
        let sql = "SELECT concat_ws('|', handle, name, kind, role, status, deactivated_at IS NOT NULL) FROM users";
        Ok(tx.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?)
    });
    let team = [
        "mia|Mia Larsen|human|owner||0",
        "tom|Tom Becker|human|admin||0",
        "priya|Priya Nair|human|member|At the workshop|0",
        "jonas|Jonas Weber|human|member||0",
        "aiko|Aiko Tanaka 田中愛子|human|member||0",
        "sam|Sam O'Neill|human|member||0",
        "lucia|Lucía Fernández|human|member||0",
        "omar|عمر حداد|human|member||0",
        "lee|Lee|human|member||0",
        "maximiliane-hohenberg|Maximiliane von Hohenberg-Lichtenstein|human|member||0",
        "noor|Noor de Vries|human|member||1",
        "workshop-bot|Workshop bot|bot|member||0",
    ];
    assert_eq!(people.await.unwrap(), team);

    let hashes = app.store.read(|tx| {
        let sql = "SELECT DISTINCT password_hash FROM users WHERE password_hash IS NOT NULL";
        Ok(tx.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?)
    });
    let hashes = hashes.await.unwrap();
    assert_eq!(hashes.len(), 1, "one for all of them");
    Argon2::default().verify_password(b"demo-team", hashes[0].as_str()).unwrap();

    let general = app.store.read(|tx| {
        let general = store::workspace(tx)?.general_id;
        Ok((store::channel(tx, general)?, store::channels_of(tx, 11)?.len()))
    });
    let (general, of_noor) = general.await.unwrap();
    assert_eq!((general.name.as_deref(), general.kind, general.created_by), (Some("general"), ChannelKind::Public, 1));
    // Everyone is in it. Noor is not counted, because she is deactivated.
    assert_eq!((general.member_count, of_noor), (11, 1));
    assert!(!general.topic.is_empty());

    // The public ones as Mia sees them: how many are in each, whether she is, and whether it is archived.
    let channels = app.store.read(|tx| store::channels(tx, 1, true, 0, 100)).await.unwrap();
    let channels: Vec<_> = channels
        .iter()
        .map(|c| (c.name.as_deref().unwrap(), c.member_count, c.me.is_some(), c.archived_at.is_some()))
        .collect();
    let long = "customer-support-and-warranty-claims-europe-2026";
    let expected = [
        ("general", 11, true, false),
        ("workshop", 7, true, false),
        ("website", 5, true, false),
        ("deploys", 5, true, false),
        ("random", 11, true, false),
        (long, 4, true, false),
        ("ideas", 3, true, false),
        ("summer-fair-2025", 4, true, true),
        ("photography", 3, false, false),
    ];
    assert_eq!(channels, expected);
    let with_bot = app.store.read(|tx| store::channels_of(tx, 12)).await.unwrap();
    let with_bot: Vec<_> = with_bot.iter().filter_map(|c| c.name.as_deref()).collect();
    assert_eq!(with_bot, ["general", "deploys", "random"]);

    let hours = |n: i64| Time(NOW + n * 3_600_000);
    let invites = app.store.read(|tx| store::open_invites(tx, None, Time(NOW))).await.unwrap();
    let invites: Vec<_> = invites.iter().map(|i| (i.created_by, i.created_at, i.expires_at, i.max_uses)).collect();
    assert_eq!(invites, [(Some(3), hours(-3), hours(21), 1), (Some(2), hours(-24), hours(6 * 24), 10)]);
}

/// The database in memory has no write-ahead log, so readers and the writer wait for each other. None may give up.
#[tokio::test(flavor = "multi_thread")]
async fn many_at_once() {
    let app = filled().await;
    let before = app.store.read(newest_seq).await.unwrap();
    let write = |i: i64| {
        let store = app.store.clone();
        tokio::spawn(async move {
            let write = store.write(move |_, out| {
                let workspace = Workspace { name: i.to_string(), general_id: 1, created_at: Time(0) };
                out.events.push(Sent {
                    channel_id: None,
                    user_id: None,
                    body: EventBody::WorkspaceUpdated { workspace },
                });
                Ok(())
            });
            write.await.unwrap();
            store.read(newest_seq).await.unwrap()
        })
    };
    let all: Vec<_> = (0..200).map(write).collect();
    for one in all {
        one.await.unwrap();
    }
    assert_eq!(app.store.read(newest_seq).await.unwrap(), before + 200);
}
