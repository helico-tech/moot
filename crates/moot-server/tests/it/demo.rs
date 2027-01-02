//! The made-up team of `moot serve --demo`.

use moot_api::{ChannelKind, ChannelRef, EventBody, Message, Time, Workspace};
use moot_server::store::{self, Part, Sent, newest_seq};
use moot_server::{App, Clock, Server, Settings, demo};

/// 2026-03-12 14:30 UTC, as for the screenshots.
const NOW: i64 = 1_773_325_800_000;

async fn server() -> Server {
    let settings = Settings { clock: Clock::stopped_at(Time(NOW)), ..Default::default() };
    demo::server(settings).await.unwrap()
}

async fn filled() -> App {
    server().await.at("stroopwafel")
}

/// Everyone in a workspace, in the order of their ids.
async fn people(app: &App) -> Vec<String> {
    let people = app.store.read(|tx| {
        let sql = "SELECT concat_ws('|', handle, name, kind, role, status, deactivated_at IS NOT NULL) FROM users";
        Ok(tx.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?)
    });
    people.await.unwrap()
}

/// So that the switcher has something to show: testing.md, section 5.
#[tokio::test]
async fn the_other_workspace() {
    let server = server().await;
    let all = server.accounts.read(move |tx| store::all_workspaces(tx, Time(0))).await.unwrap();
    let all: Vec<_> = all.iter().map(|one| (one.address.as_str(), one.name.as_str(), one.people_count)).collect();
    // Noor is in none any more, and the bot is no person.
    assert_eq!(all, [("stroopwafel", "Stroopwafel Software", 10), ("canal-rowing", "Canal Rowing Club", 3)]);

    let app = server.at("canal-rowing");
    let club =
        ["vera|Vera Lindqvist|human|owner||0", "daan|Daan Visser|human|member||0", "sanne|Sanne (cox)|human|member||0"];
    assert_eq!(people(&app).await, club);
    let (sanne, vera, messages) = app
        .store
        .read(|tx| {
            let general = store::messages(tx, 1, None, Part::Newest, 100)?.items;
            Ok((store::channels_of(tx, 3)?, store::channels_of(tx, 1)?, general))
        })
        .await
        .unwrap();
    let counts = |channels: Vec<moot_api::Channel>| -> Vec<_> {
        let count = |me: moot_api::Membership| (me.unread_count, me.mention_count);
        channels.into_iter().map(|c| (c.name.unwrap(), count(c.me.unwrap()))).collect()
    };
    assert_eq!(counts(sanne), [("general".to_string(), (2, 1)), ("boats".to_string(), (3, 0))]);
    assert_eq!(counts(vera), [("general".to_string(), (0, 0)), ("boats".to_string(), (0, 0))]);
    assert_eq!((messages.len(), messages.iter().filter(|m| m.text.contains("@sanne")).count()), (12, 1));
}

#[tokio::test]
async fn the_team() {
    // Two at once: each has a database of its own.
    let (app, _other) = (filled().await, filled().await);
    let team = [
        "sanne|Sanne de Vries|human|owner||0",
        "daan|Daan Visser|human|admin||0",
        "priya|Priya Nair|human|member|In the office|0",
        "bram|Bram Jansen|human|member||0",
        "aiko|Aiko Tanaka 田中愛子|human|member||0",
        "sam|Sam O'Neill|human|member||0",
        "fleur|Fleur Daniëls|human|member||0",
        "omar|عمر حداد|human|member||0",
        "lee|Lee|human|member||0",
        "jeroen-van-oldenbarnevelt|Jeroen van Oldenbarnevelt-Hoogendoorn|human|member||0",
        "noor|Noor el Amrani|human|member||1",
        "deploys-bot|Deploys|bot|member||0",
    ];
    assert_eq!(people(&app).await, team);
    // Daan and Priya are there, though nobody has a page open. At the other workspace nobody is.
    assert_eq!((app.active(), server().await.at("canal-rowing").active()), (vec![2, 3], vec![]));

    // Four have a drawn picture, which everybody may read.
    let pictured = app.store.read(|tx| {
        let all = store::users(tx, 0, 100)?.into_iter().filter(|user| user.avatar_url.is_some());
        let mut found = Vec::new();
        for user in all {
            let (file, _) = store::file_for(tx, store::avatar_of(tx, user.id)?.unwrap(), 9)?.unwrap();
            found.push((user.handle, file.r#type));
        }
        Ok(found)
    });
    let png = |handle: &str| (handle.to_string(), "image/png".to_string());
    assert_eq!(pictured.await.unwrap(), ["sanne", "daan", "priya", "bram"].map(png));

    // Everyone has an account, the bot aside. Sanne runs the server, and Noor is in no workspace any more. Sanne and Daan are in
    // the other one too, and Vera only there.
    let accounts = app.accounts.read(|tx| {
        let sql = "SELECT concat_ws('|', handle, name, server_admin,
                                    (SELECT count(*) FROM memberships WHERE account_id = accounts.id)) FROM accounts";
        Ok(tx.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?)
    });
    let expected: Vec<_> = team[..11]
        .iter()
        .map(|line| line.split('|').collect::<Vec<_>>())
        .map(|line| {
            let workspaces = match line[0] {
                "noor" => 0,
                "sanne" | "daan" => 2,
                _ => 1,
            };
            format!("{}|{}|{}|{workspaces}", line[0], line[1], i32::from(line[0] == "sanne"))
        })
        .chain(["vera|Vera Lindqvist|0|1".to_string()])
        .collect();
    assert_eq!(accounts.await.unwrap(), expected);

    let general = app.store.read(|tx| {
        let general = store::workspace(tx)?.general_channel_id;
        Ok((store::channel(tx, general)?, store::channels_of(tx, 11)?))
    });
    let (general, of_noor) = general.await.unwrap();
    assert_eq!((general.name.as_deref(), general.kind, general.created_by), (Some("general"), ChannelKind::Public, 1));
    // Everyone is in it. Noor is not counted, because she is deactivated.
    assert_eq!((general.member_count, of_noor.len()), (11, 2));
    assert!(!general.topic.is_empty());

    // All of them as Sanne sees them: how many are in each, whether she is, and whether it is archived.
    let channels = app.store.read(|tx| store::channels(tx, 1, true, 0, 100)).await.unwrap();
    let direct: Vec<_> = channels.iter().filter_map(|c| c.member_ids.clone()).collect();
    // Daan, Noor, Jeroen, and Priya with Bram: in the order in which they were opened.
    assert_eq!(direct, [vec![1, 2], vec![1, 11], vec![1, 10], vec![1, 3, 4]]);
    let channels: Vec<_> = channels
        .iter()
        .filter(|c| c.kind != ChannelKind::Dm)
        .map(|c| (c.name.as_deref().unwrap(), c.member_count, c.me.is_some(), c.archived_at.is_some()))
        .collect();
    let long = "customer-support-and-refund-requests-europe-2026";
    // In the order in which they were made.
    let expected = [
        ("general", 11, true, false),
        ("platform", 7, true, false),
        ("website", 5, true, false),
        ("hackathon-2025", 4, true, true),
        ("deploys", 5, true, false),
        ("random", 11, true, false),
        ("design", 3, false, false),
        (long, 4, true, false),
        ("money", 3, true, false),
        ("ideas", 3, true, false),
    ];
    assert_eq!(channels, expected);
    // What is new for her: testing.md, section 5. Everybody else has read all of it.
    let unread = app.store.read(|tx| {
        let mut all = Vec::new();
        for user in 1..=12 {
            for channel in store::channels_of(tx, user)? {
                let count = channel.me.map_or((0, 0), |me| (me.unread_count, me.mention_count));
                // Noor has gone. A count stops at 100, so the bot's messages are counted below.
                if count > (0, 0) && user != 11 {
                    all.push((user, channel.name.unwrap_or("dm".into()), count));
                }
            }
        }
        let sql =
            "SELECT count(*) FROM messages m JOIN members me USING (channel_id) JOIN channels c ON c.id = channel_id
                   WHERE c.name = 'deploys' AND me.user_id = 1 AND m.id > me.last_read_id AND m.user_id = 12";
        Ok((all, tx.query_row(sql, [], |r| r.get::<_, i64>(0))?))
    });
    let new = [(1, "website", (3, 1)), (1, "deploys", (100, 0)), (1, "random", (6, 0)), (1, "dm", (1, 1))]
        .map(|(id, name, n)| (id, name.to_string(), n));
    assert_eq!(unread.await.unwrap(), (new.to_vec(), 128));

    // And what each hears of: `random` is quiet for her.
    let sql = "SELECT group_concat(u.handle || ' ' || c.name || ' ' || m.notify) FROM members m
               JOIN users u ON u.id = user_id JOIN channels c ON c.id = channel_id WHERE m.notify IS NOT NULL";
    let levels = app.store.read(|tx| Ok(tx.query_row(sql, [], |r| r.get::<_, String>(0))?)).await.unwrap();
    assert_eq!(levels, "sanne random none");

    let with_bot = app.store.read(|tx| store::channels_of(tx, 12)).await.unwrap();
    let with_bot: Vec<_> = with_bot.iter().filter_map(|c| c.name.as_deref()).collect();
    assert_eq!(with_bot, ["general", "deploys", "random"]);

    // Three people know of the private one, and Priya is not among them.
    let private = app.store.read(|tx| {
        let id = store::readable(tx, &ChannelRef::Name("money".into()), 1)?;
        let people: Vec<_> = store::members(tx, id, 0, 10)?.iter().map(|member| member.user_id).collect();
        Ok((store::channel(tx, id)?.kind, people, store::can_read(tx, id, 3)?))
    });
    assert_eq!(private.await.unwrap(), (ChannelKind::Private, vec![1, 2, 7], false));

    let hours = |n: i64| Time(NOW + n * 3_600_000);
    let invites = app.store.read(|tx| store::open_invites(tx, None, Time(NOW))).await.unwrap();
    let invites: Vec<_> = invites.iter().map(|i| (i.created_by, i.created_at, i.expires_at, i.max_uses)).collect();
    assert_eq!(invites, [(3, hours(-3), hours(21), 1), (2, hours(-24), hours(6 * 24), 10)]);
}

/// testing.md, section 5: what the screens and later stories count on.
#[tokio::test]
async fn the_messages() {
    let app = filled().await;
    let of = async |name: &str| {
        let channel = ChannelRef::Name(name.into());
        let read = app.store.read(move |tx| {
            let id = store::readable(tx, &channel, 1)?;
            store::messages(tx, id, None, Part::Newest, 1000)
        });
        read.await.unwrap().items
    };
    let general = of("general").await;
    assert_eq!(general.len(), 240);
    assert!((8 * 86_400_000..9 * 86_400_000).contains(&(NOW - general[0].created_at.0)), "over nine days");

    let newest = &general[180..];
    let has = |what: &str, fits: &dyn Fn(&Message) -> bool| assert!(newest.iter().any(fits), "{what}");
    has("a link", &|m| m.text.split_whitespace().any(|word| word.starts_with("https://") && word.len() == 300));
    has("only emoji", &|m| !m.text.is_empty() && m.text.chars().all(|c| c > '\u{2000}'));
    has("a long one", &|m| (3000..3100).contains(&m.text.chars().count()));
    has("Japanese", &|m| m.text.contains('の'));
    has("Arabic", &|m| m.text.contains('ا'));
    has("a script", &|m| m.text.contains("<script>alert(1)</script>"));
    has("an edited one", &|m| {
        m.edited_at.is_some_and(|at| at > m.created_at) && m.text == "No new errors, and memory use is the same."
    });
    has("a mention of Sanne", &|m| m.text.contains("@sanne"));
    has("a mention of Daan", &|m| m.text.contains("@daan"));
    has("a thread of 14", &|m| m.user_id == 1 && m.reply_count == 14);
    has("a thread of one", &|m| m.deleted_at.is_none() && m.reply_count == 1);
    has("a deleted one whose thread remains", &|m| m.deleted_at.is_some() && m.reply_count == 2);
    has("one of Noor’s", &|m| m.user_id == 11);
    has("twelve reactions, two of them Sanne’s", &|m| {
        m.user_id == 11
            && m.reactions.len() == 12
            && m.reactions.iter().filter(|r| r.user_ids.contains(&1)).count() == 2
    });
    let marks = [
        "\n# ",
        "**",
        "*less than a minute*",
        "~~",
        "`Export`",
        "\n```\n",
        "\n> ",
        "\n- ",
        "\n1. ",
        "](https://",
        "\n|---",
    ];
    has("every mark", &|m| marks.iter().all(|mark| format!("\n{}", m.text).contains(mark)));
    let five = 300_000;
    let row = newest
        .windows(2)
        .filter(|two| two[0].user_id == two[1].user_id && two[1].created_at.0 - two[0].created_at.0 < five);
    assert!(row.count() >= 3, "several in a row by one person");

    let code = of("website").await.into_iter().map(|m| m.text).find(|text| text.contains("```")).unwrap();
    let code: Vec<_> = code.lines().filter(|line| !line.contains("```")).collect();
    assert_eq!(
        (code.len(), code.iter().map(|line| line.chars().count()).max()),
        (20 + 1, Some(140)),
        "with the line above it"
    );
    assert!(of("deploys").await.iter().filter(|m| m.user_id == 12).count() >= 128);
    assert!(of("ideas").await.is_empty());
    assert_eq!(of("hackathon-2025").await.len(), 12);
    let mut exports = Vec::new();
    for name in ["general", "website", "platform", "design"] {
        exports.extend(of(name).await.into_iter().filter(|m| m.text.contains("export")));
    }
    assert!(exports.len() >= 5);
    assert!(exports.iter().any(|m| m.user_id == 2 && NOW - m.created_at.0 < 30 * 86_400_000));

    // The ids are in the order of time, over all channels.
    let order = app.store.read(|tx| {
        let sql =
            "SELECT count(*) FROM messages a JOIN messages b ON b.id = a.id + 1 WHERE b.created_at < a.created_at";
        Ok(tx.query_row(sql, [], |r| r.get::<_, i64>(0))?)
    });
    assert_eq!(order.await.unwrap(), 0);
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
                let workspace = Workspace {
                    id: 1,
                    address: "test".into(),
                    name: i.to_string(),
                    general_channel_id: 1,
                    created_at: Time(0),
                };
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

/// So that her page has something to show: ui.md, section 5.13, "Account". Nobody can sign in with any of it.
#[tokio::test]
async fn what_sanne_is_signed_in_with() {
    let server = server().await;
    let kept = server.accounts.read(|tx| {
        let texts = |sql: &str| -> store::Result<Vec<String>> {
            Ok(tx.prepare(sql)?.query_map([], |r| r.get(0))?.collect::<Result<_, _>>()?)
        };
        let whose = "(SELECT handle FROM accounts WHERE id = account_id)";
        let passkeys = texts(&format!("SELECT concat_ws('|', {whose}, name, host) FROM passkeys ORDER BY id"))?;
        let sessions = texts(&format!(
            "SELECT concat_ws('|', {whose}, passkey_id, ({NOW} - last_used_at) / 60000) FROM sessions ORDER BY id"
        ))?;
        Ok((passkeys, sessions))
    });
    let (passkeys, sessions) = kept.await.unwrap();
    assert_eq!(passkeys, ["sanne|Safari on Mac|localhost", "sanne|Safari on iPhone|chat.old.example"]);
    // Now, three days ago and ten days ago.
    assert_eq!(sessions, ["sanne|20", "sanne|1|4320", "sanne|14400"]);
    let company = server.at("stroopwafel");
    let tokens = company.store.read(|tx| {
        let sql = "SELECT concat_ws('|', handle, t.name, may, (? - last_used_at) / 60000) FROM tokens t JOIN users u ON u.id = user_id
                   ORDER BY t.id";
        Ok(tx.prepare(sql)?.query_map([NOW], |r| r.get(0))?.collect::<Result<Vec<String>, _>>()?)
    });
    assert_eq!(
        tokens.await.unwrap(),
        ["sanne|laptop|write|120", "sanne|daily report|read", "sanne|clean-up|manage|1200"]
    );
}

/// Pictures of every shape, and each kind of file: testing.md, section 5.
#[tokio::test]
async fn the_files() {
    let app = filled().await;
    let sent = app.store.read(|tx| {
        let mut sent = Vec::new();
        for channel in store::channels_of(tx, 1)? {
            for message in store::messages(tx, channel.id, None, Part::Newest, 1000)?.items {
                if !message.files.is_empty() {
                    sent.push((channel.name.clone().unwrap_or("dm".into()), message));
                }
            }
        }
        Ok(sent)
    });
    let sent = sent.await.unwrap();
    let of = |name: &'static str| sent.iter().filter(move |(channel, _)| channel == name).map(|(_, message)| message);
    let sizes = |m: &Message| m.files.iter().map(|f| f.width.zip(f.height).unwrap()).collect::<Vec<_>>();
    let four = vec![(1600, 1000), (1200, 900), (900, 1200), (1200, 1200)];
    let pictures: Vec<_> = of("platform").map(sizes).collect();
    assert_eq!(pictures, [vec![(1600, 900)], vec![(4000, 300)], vec![(900, 1200)], four]);
    let mut kinds: Vec<Vec<_>> = of("dm").map(|m| m.files.iter().map(|f| f.r#type.as_str()).collect()).collect();
    kinds.sort();
    assert_eq!(kinds, [vec!["application/pdf", "application/zip", "audio/wav"], vec!["text/csv"]]);
    assert!(of("dm").any(|m| m.files[0].name.chars().count() == 120));
    // Whoever sent it uploaded it, just then.
    assert!(sent.iter().all(|(_, m)| m.files.iter().all(|f| (f.user_id, f.created_at) == (m.user_id, m.created_at))));

    // All of it is in the program.
    let demo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo");
    let size: u64 = std::fs::read_dir(demo).unwrap().map(|file| file.unwrap().metadata().unwrap().len()).sum();
    assert!(size < 500_000, "the demo is {size} bytes");
}

/// testing.md, section 5: the bot has a webhook for `#deploys`, and Daan made one that would send what happens.
#[tokio::test]
async fn the_webhooks() {
    let app = filled().await;
    let (all, deploys) = app
        .store
        .read(|tx| Ok((store::webhooks(tx)?, store::readable(tx, &ChannelRef::Name("deploys".into()), 1)?)))
        .await
        .unwrap();
    let all: Vec<_> =
        all.iter().map(|w| (w.name.as_str(), w.channel_id, w.user_id, w.host.as_deref(), w.created_by)).collect();
    let host = "status.stroopwafel.example";
    assert_eq!(all, [("Deploys", Some(deploys), Some(12), None, 1), (host, None, None, Some(host), 2)]);
}
