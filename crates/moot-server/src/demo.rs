//! `moot serve --demo`: a made-up team, to look at moot with. Nothing is random and nothing leaves the server.

use std::cmp::Reverse;
use std::collections::HashMap;

use moot_api::{ChannelKind, ChannelRef, May, Role, Time, User, UserRef};
use reqwest::Url;
use serde_json::{Value, json};

use crate::auth::{Address, Asks, Browser, Caller, Key};
use crate::ops::{self, Cx, Place};
use crate::passkeys::New;
use crate::store::{self, Kind, Known, NewAccount, NewUser, Result, Store, Uid, Way};
use crate::{App, Clock, Server, Settings, Shared, files, push_protocol};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// When the team started, before now.
const TEAM_AGE: i64 = 300 * DAY;

/// Everyone who can still sign in, and the bot.
const EVERYONE: &[&str] =
    &["mia", "tom", "priya", "jonas", "aiko", "sam", "lucia", "omar", "lee", "maximiliane-hohenberg", "workshop-bot"];
/// How many days ago a channel was made, its name, its topic, and who is in it. The first of them made it.
type Channels = &'static [(i64, &'static str, &'static str, &'static [&'static str])];
const CHANNELS: Channels = &[
    (290, "workshop", "What is on the stand, and photos of it", &["tom", "mia", "priya", "sam", "aiko", "omar", "lee"]),
    (280, "website", "The shop’s pages, prices and texts", &["tom", "mia", "priya", "jonas", "lucia"]),
    (240, "deploys", "What went live, and when", &["jonas", "mia", "tom", "priya", "workshop-bot"]),
    (230, "random", "Anything that has nothing to do with bikes", EVERYONE),
    (
        70,
        "customer-support-and-warranty-claims-europe-2026",
        "Claims, returns and spare parts",
        &["lucia", "mia", "maximiliane-hohenberg", "omar"],
    ),
    (12, "ideas", "", &["priya", "mia", "lee"]),
    (270, "summer-fair-2025", "Our stand at the summer fair", &["priya", "mia", "tom", "sam"]),
    (60, PRIVATE, "What we earn, owe and buy", &["mia", "tom", "lucia"]),
    (90, "photography", "Pictures of bikes, and how to take them", &["aiko", "sam", "priya"]),
];

/// The one that only its people know of: whoever made it adds the others.
const PRIVATE: &str = "money";

/// What was written in each channel. [`start_of`] says how a message starts.
type Talk = &'static [(&'static str, &'static str)];
const TALK: Talk = &[
    ("general", include_str!("../demo/general.txt")),
    ("workshop", include_str!("../demo/workshop.txt")),
    ("website", include_str!("../demo/website.txt")),
    ("deploys", include_str!("../demo/deploys.txt")),
    ("random", include_str!("../demo/random.txt")),
    (
        "customer-support-and-warranty-claims-europe-2026",
        include_str!("../demo/customer-support-and-warranty-claims-europe-2026.txt"),
    ),
    ("summer-fair-2025", include_str!("../demo/summer-fair-2025.txt")),
    (PRIVATE, include_str!("../demo/money.txt")),
    ("photography", include_str!("../demo/photography.txt")),
];

/// The direct messages: who opened each, and with whom. It was opened just before the first thing in it.
const DIRECT: &[(&str, &[&str], &str)] = &[
    ("mia", &["tom"], include_str!("../demo/dm-tom.txt")),
    ("priya", &["mia", "jonas"], include_str!("../demo/dm-priya-jonas.txt")),
    ("maximiliane-hohenberg", &["mia"], include_str!("../demo/dm-maximiliane.txt")),
    ("noor", &["mia"], include_str!("../demo/dm-noor.txt")),
];

/// What they sent each other: its name in `demo/`, what is in it, its type, and the width and the height of a picture. All of it
/// is drawn, written or made for moot.
type Files = &'static [(&'static str, &'static [u8], &'static str, Option<(u16, u16)>)];
const FILES: Files = &[
    ("tandem.webp", include_bytes!("../demo/tandem.webp"), "image/webp", Some((1600, 900))),
    ("wall.webp", include_bytes!("../demo/wall.webp"), "image/webp", Some((4000, 300))),
    ("wheel.webp", include_bytes!("../demo/wheel.webp"), "image/webp", Some((900, 1200))),
    ("chain.webp", include_bytes!("../demo/chain.webp"), "image/webp", Some((1200, 900))),
    ("close.webp", include_bytes!("../demo/close.webp"), "image/webp", Some((900, 1200))),
    ("bench.webp", include_bytes!("../demo/bench.webp"), "image/webp", Some((1200, 1200))),
    ("street.webp", include_bytes!("../demo/street.webp"), "image/webp", Some((1600, 1000))),
    ("rack.pdf", include_bytes!("../demo/rack.pdf"), "application/pdf", None),
    ("rack.zip", include_bytes!("../demo/rack.zip"), "application/zip", None),
    ("tandem.wav", include_bytes!("../demo/tandem.wav"), "audio/wav", None),
    ("prices.csv", include_bytes!("../demo/prices.csv"), "text/csv", None),
];

/// How long ago Mia last read a channel in which something is new since: 3 messages, 128 and a few. Everybody has read the rest.
const LEFT_BY_MIA: &[(&str, i64)] = &[("website", DAY), ("deploys", 110 * DAY), ("random", 3 * DAY)];

/// The same three at the rowing club: 3 new messages in one channel, and one for her in the other.
const AT_THE_CLUB: Channels = &[(35, "boats", "What is free, broken or being repaired", &["vera", "tom", "mia"])];
const CLUB_TALK: Talk =
    &[("general", include_str!("../demo/canal-general.txt")), ("boats", include_str!("../demo/canal-boats.txt"))];
const LEFT_AT_THE_CLUB: &[(&str, i64)] = &[("general", DAY), ("boats", DAY)];

/// The one that Mia hears nothing of.
const QUIET: &str = "random";

/// What everybody thinks of Noor's last message, in the order in which it came.
const FOR_NOOR: &[(&str, &[&str])] = &[
    ("❤️", &["priya", "lucia", "mia", "tom", "aiko", "sam", "omar", "lee", "maximiliane-hohenberg"]),
    ("😢", &["lucia", "sam", "jonas"]),
    ("👏", &["tom", "maximiliane-hohenberg", "jonas", "omar"]),
    ("👋", &["mia", "lee"]),
    ("🙏", &["omar", "aiko"]),
    ("☕", &["jonas"]),
    ("💐", &["priya", "aiko", "lucia"]),
    ("🚲", &["sam"]),
    ("🍀", &["maximiliane-hohenberg"]),
    ("🎉", &["lee", "tom"]),
    ("💪", &["lee"]),
    ("🦆", &["sam", "aiko"]),
];

/// Who is in a workspace: handle, name and role. The first one owns it.
type People = &'static [(&'static str, &'static str, Role)];

/// Everyone at Harbour Bikes, and last the bot.
const TEAM: People = &[
    ("mia", "Mia Larsen", Role::Owner),
    ("tom", "Tom Becker", Role::Admin),
    ("priya", "Priya Nair", Role::Member),
    ("jonas", "Jonas Weber", Role::Member),
    ("aiko", "Aiko Tanaka 田中愛子", Role::Member),
    ("sam", "Sam O'Neill", Role::Member),
    ("lucia", "Lucía Fernández", Role::Member),
    ("omar", "عمر حداد", Role::Member),
    ("lee", "Lee", Role::Member),
    ("maximiliane-hohenberg", "Maximiliane von Hohenberg-Lichtenstein", Role::Member),
    ("noor", "Noor de Vries", Role::Member),
    (BOT, "Workshop bot", Role::Member),
];

/// It is the bot of the incoming webhook for `#deploys`.
const BOT: &str = "workshop-bot";

/// Who has a picture at Harbour Bikes. They are drawn: nobody looks like this.
const PICTURES: &[(&str, &[u8])] = &[
    ("mia", include_bytes!("../demo/mia.png")),
    ("tom", include_bytes!("../demo/tom.png")),
    ("priya", include_bytes!("../demo/priya.png")),
    ("jonas", include_bytes!("../demo/jonas.png")),
];

/// The other workspace, so that there is something to switch to. Two of the team are in it, and Mia has another name there.
const ROWERS: People =
    &[("vera", "Vera Lindqvist", Role::Owner), ("tom", "Tom Becker", Role::Member), ("mia", "Mia (cox)", Role::Member)];

/// Everyone with an account: the team, and who is only at the other one.
fn accounts() -> impl Iterator<Item = (&'static str, &'static str)> {
    TEAM.iter().filter(|(handle, ..)| *handle != BOT).chain(ROWERS.first()).map(|&(handle, name, _)| (handle, name))
}

/// The passkeys of Mia: what each is called, its host name, and how many days ago it was made and last used. Without a name it is that of
/// the demo itself. Nobody has their other half.
const PASSKEYS: &[(&str, Option<&str>, i64, i64)] =
    &[("Safari on Mac", None, 90, 3), ("Safari on iPhone", Some("chat.old.example"), 200, 95)];

/// Where Mia is signed in, beside whoever looks as her: what the browser says it is, whether it was with the first of the
/// passkeys, and how long ago she signed in and was last there.
const SESSIONS: &[(&str, bool, i64, i64)] = &[
    (
        "Mozilla/5.0 (iPhone; CPU iPhone OS 18_3 like Mac OS X) AppleWebKit/605.1.15 Version/18.3 Mobile/15E148 Safari/604.1",
        false,
        20 * DAY,
        20 * MINUTE,
    ),
    (
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 Version/18.3 Safari/605.1.15",
        true,
        90 * DAY,
        3 * DAY,
    ),
    ("Mozilla/5.0 (X11; Linux x86_64; rv:135.0) Gecko/20100101 Firefox/135.0", false, 40 * DAY, 10 * DAY),
];

/// The access tokens of Mia: what each is called, what it may do, how many days ago it was made, and how long ago it was last used.
const TOKENS: &[(&str, May, i64, Option<i64>)] = &[
    ("laptop", May::Write, 60, Some(2 * HOUR)),
    ("stock-count script", May::Read, 12, None),
    ("clean-up", May::Manage, 1, Some(20 * HOUR)),
];

/// What Mia is signed in with, so that her page has something to show.
fn sign_in_mia(tx: &store::Transaction, account_id: i64, here: &str, now: Time) -> Result<()> {
    let mut first = None;
    for (n, &(name, host, made, used)) in (0..).zip(PASSKEYS) {
        let mut key: Value = serde_json::from_str(include_str!("../demo/passkey.json"))?;
        // Each has an id of its own.
        key["cred"]["cred_id"] = json!(["bm90LWEtcmVhbC1wYXNza2V5", "bm90LWEtcmVhbC1vbmUtZWl0aGVy"].get(n));
        let new = New { passkey: serde_json::from_value(key)?, host: host.unwrap_or(here).into(), name: name.into() };
        let id = store::add_passkey(tx, account_id, &new, Time(now.0 - made * DAY))?;
        let known = Known { id, account_id, uid: [0; 16], passkey: new.passkey };
        store::use_passkey(tx, &known, Time(now.0 - used * DAY))?;
        first = first.or(Some(id));
    }
    for (n, &(agent, with_a_passkey, opened, used)) in (1..).zip(SESSIONS) {
        // The hash of nothing that anybody can send.
        let passkey = first.filter(|_| with_a_passkey);
        let id = store::add_session(tx, account_id, &[n; 32], passkey, agent, Time(now.0 - opened))?;
        store::use_session(tx, id, Time(now.0 - used), now)?;
    }
    Ok(())
}

/// The two webhooks. Nobody has the token of the first, and [`crate::hooks::Senders`] sends nothing for the second.
fn webhooks(tx: &store::Transaction, now: Time) -> Result<()> {
    let id = |handle: &str| store::user(tx, &UserRef::Handle(handle.into())).map(|user| user.id);
    let (mia, tom, bot) = (id("mia")?, id("tom")?, id(BOT)?);
    let channel_id = store::readable(tx, &ChannelRef::Name("deploys".into()), mia)?;
    // The hash of nothing that anybody can send.
    let incoming = Way::Incoming { channel_id, user_id: bot, hash: &[1; 32] };
    store::add_webhook(tx, "Workshop bot", incoming, mia, Time(now.0 - 240 * DAY))?;
    let outgoing = Way::Outgoing { url: "https://status.harbour-bikes.example/moot", secret: "whsec_not/a/real/key" };
    store::add_webhook(tx, "status.harbour-bikes.example", outgoing, tom, Time(now.0 - 40 * DAY))?;
    Ok(())
}

fn uid(handle: &str) -> Option<Uid> {
    accounts().zip(1..).find(|((one, _), _)| *one == handle).map(|(_, i)| [i; 16])
}

/// A server in memory with two workspaces. The people and `#general` are written straight into the databases,
/// and everything they do comes from calling operations.
pub async fn server(settings: Settings) -> Result<Server> {
    let server = Server::demo(settings)?;
    let now = server.clock.now();
    let start = Time(now.0 - TEAM_AGE);
    let url = server.url.as_deref().and_then(|url| Url::parse(url).ok());
    let here = url.as_ref().and_then(Url::host_str).unwrap_or("localhost").to_string();
    let everyone = server.accounts.write(move |tx, _| {
        for (handle, name) in accounts() {
            let Some(uid) = uid(handle) else { continue };
            let person = NewAccount { uid, handle, name, server_admin: handle == "mia" };
            let id = store::add_account(tx, &person, start)?;
            if handle == "mia" {
                sign_in_mia(tx, id, &here, now)?;
            }
        }
        Ok(())
    });
    everyone.await?;

    let bikes = workspace(&server, "harbour-bikes", "Harbour Bikes", TEAM, start).await?;
    let noor = id_of(&bikes, "noor").await?;
    let there = vec![id_of(&bikes, "tom").await?, id_of(&bikes, "priya").await?];
    bikes.streams.keep(there);
    let tokens = bikes.store.write(move |tx, _| {
        let mia = store::user(tx, &UserRef::Handle("mia".into()))?.id;
        for (n, &(name, may, made, used)) in (1..).zip(TOKENS) {
            let made = Time(now.0 - made * DAY);
            let manage_until = (may == May::Manage).then_some(Time(made.0 + 7 * DAY));
            // The hash of nothing that anybody can send.
            let hash = &[n; 32];
            let new = store::NewToken { user_id: mia, name, hash, may, manage_until, created_by: mia };
            let token = store::add_token(tx, &new, made)?;
            if let Some(used) = used {
                store::use_token(tx, token, Time(now.0 - used), now)?;
            }
        }
        Ok(())
    });
    tokens.await?;
    at_the_shop(&bikes).await?;
    bikes.store.write(move |tx, _| webhooks(tx, now)).await?;
    // Not with the operation, which takes the time of now: it was the evening of her last day.
    let left = Time(server.clock.now().0 - 21 * HOUR);
    bikes.store.write(move |tx, _| store::deactivate(tx, noor, left)).await?;
    let stayed: Vec<_> = TEAM.iter().filter_map(|&(handle, ..)| uid(handle).filter(|_| handle != "noor")).collect();
    let id = bikes.id;
    server.accounts.write(move |tx, _| store::set_memberships(tx, id, &stayed)).await?;

    let rowing = workspace(&server, "canal-rowing", "Canal Rowing Club", ROWERS, start).await?;
    at_the_club(&rowing).await?;
    server.add(bikes);
    server.add(rowing);
    Ok(server)
}

/// A workspace with these people, who are all in `general`.
async fn workspace(
    server: &Server,
    address: &'static str,
    name: &'static str,
    people: People,
    start: Time,
) -> Result<App> {
    let id = server.accounts.write(move |tx, out| {
        let id = store::add_workspace(tx, 0, address, name, start, None)?;
        store::make_ready(tx, out, id)?;
        store::set_memberships(tx, id, &people.iter().filter_map(|(handle, ..)| uid(handle)).collect::<Vec<_>>())?;
        Ok(id)
    });
    let id = id.await?;
    let app = server.app(id, address, Store::in_memory(Kind::Workspace, server.clock.clone())?);
    let inside = app.store.write(move |tx, _| {
        let mut ids = Vec::new();
        for &(handle, name, role) in people {
            ids.push(store::add_user(tx, &NewUser { account: uid(handle), handle, name, role }, start)?);
        }
        let owner = ids.first().copied().unwrap_or_default();
        let general = store::add_channel(tx, ChannelKind::Public, "general", "", owner, start)?;
        store::name_workspace(tx, name, general, start)?;
        store::set_place(tx, id, address)?;
        push_protocol::make_key(tx)?;
        ids.into_iter().try_for_each(|id| store::add_member(tx, general, id, start))
    });
    inside.await?;
    Ok(app)
}

/// How long ago, who, which operation, and its input.
type Deed = (i64, &'static str, &'static str, Value);

/// Makes the channels, and says in them what was said there.
fn channels(channels: Channels, talk: Talk) -> Vec<Deed> {
    let mut deeds: Vec<Deed> = Vec::new();
    for &(days, name, topic, people) in channels {
        for (i, handle) in people.iter().enumerate() {
            let kind = if name == PRIVATE { "private" } else { "public" };
            deeds.push(match i {
                0 => (days * DAY, handle, "channel.create", json!({"name": name, "topic": topic, "kind": kind})),
                _ if name == PRIVATE => (
                    days * DAY,
                    people[0],
                    "channel.add_member",
                    json!({"channel": name, "user": handle, "sure": true}),
                ),
                _ => (days * DAY, handle, "channel.join", json!({"channel": name})),
            });
        }
    }
    for &(channel, talk) in talk {
        for Said { ago, handle, thread, text, files } in messages(talk) {
            let input = json!({"channel": channel, "text": text, "thread_id": thread, "file_ids": files});
            deeds.push((ago, handle, "message.send", input));
        }
    }
    deeds
}

/// Everybody has read everything, but for what Mia left.
fn read(channels: Channels, everyone: &'static [&'static str], left_by_mia: &[(&str, i64)]) -> Vec<Deed> {
    let mut deeds: Vec<Deed> = Vec::new();
    for (channel, people) in channels.iter().map(|&(_, name, _, people)| (name, people)).chain([("general", everyone)])
    {
        for &handle in people {
            let left = left_by_mia.iter().find(|(name, _)| handle == "mia" && *name == channel);
            let ago = left.map_or(0, |&(_, ago)| ago);
            deeds.push((ago, handle, "channel.mark_read", json!({"channel": channel})));
        }
    }
    deeds
}

async fn id_of(app: &App, handle: &str) -> Result<i64> {
    let who = UserRef::Handle(handle.into());
    app.store.read(move |tx| Ok(store::user(tx, &who)?.id)).await
}

/// What they all did at the rowing club since.
async fn at_the_club(app: &App) -> Result<()> {
    let mut deeds = channels(AT_THE_CLUB, CLUB_TALK);
    let topic = json!({"channel": "general", "topic": "Outings, times and who is coming"});
    deeds.push((299 * DAY, "vera", "channel.update", topic));
    deeds.extend(read(AT_THE_CLUB, &["vera", "tom", "mia"], LEFT_AT_THE_CLUB));
    do_all(app, deeds).await
}

/// And at Harbour Bikes.
async fn at_the_shop(app: &App) -> Result<()> {
    let topic = "Who is where, deliveries and visitors. News for everyone at Harbour Bikes.";
    let mut deeds = channels(CHANNELS, TALK);
    deeds.push((299 * DAY, "mia", "channel.update", json!({"channel": "general", "topic": topic})));
    for &(handle, picture) in PICTURES {
        let ago = 298 * DAY;
        let (then, _, user) = back_then(app, ago, handle).await?;
        let file = files::add(&then, user.id, "me.png", picture, Some("image/png"), None).await?;
        deeds.push((ago, handle, "user.update", json!({"avatar_id": file.id})));
    }
    deeds.push((5 * HOUR, "priya", "user.update", json!({"status": "At the workshop"})));
    deeds.push((200 * DAY, "tom", "channel.archive", json!({"channel": "summer-fair-2025", "sure": true})));
    // He takes back what others have answered already.
    deeds.push((2 * HOUR, "sam", "message.delete", json!({"message_id": 2 * HOUR + 12 * MINUTE, "sure": true})));
    // Its id is known once it is there, so until then a deed has its place in `DIRECT`.
    for (i, &(opener, others, talk)) in DIRECT.iter().enumerate() {
        let talk = messages(talk);
        let start = talk.first().map_or(0, |said| said.ago);
        deeds.push((start + 1, opener, "dm.open", json!({"dm": i, "users": others})));
        for Said { ago, handle, thread, text, files } in talk {
            let input = json!({"dm": i, "text": text, "thread_id": thread, "file_ids": files});
            deeds.push((ago, handle, "message.send", input));
        }
        for handle in others.iter().copied().chain([opener]) {
            // Tom’s last one is new for her.
            let ago = if (handle, opener, i) == ("mia", "mia", 0) { 30 * MINUTE } else { 0 };
            deeds.push((ago, handle, "channel.mark_read", json!({"dm": i})));
        }
    }
    // He puts right what he said half a minute before.
    deeds.push((
        33 * MINUTE + MINUTE / 2,
        "tom",
        "message.edit",
        json!({"message_id": 34 * MINUTE, "text": "We say 15."}),
    ));
    // One each second, right after she wrote it.
    let hearts = FOR_NOOR.iter().flat_map(|&(emoji, people)| people.iter().map(move |&handle| (emoji, handle)));
    let wrote = 21 * HOUR + 49 * MINUTE;
    for (i, (emoji, handle)) in (1..).zip(hearts) {
        deeds.push((wrote - i * 1000, handle, "message.react", json!({"message_id": wrote, "emoji": emoji})));
    }
    deeds.push((DAY, "tom", "invite.create", json!({})));
    deeds.push((3 * HOUR, "priya", "invite.create", json!({"days": 1, "max_uses": 1})));
    deeds.extend(read(CHANNELS, EVERYONE, LEFT_BY_MIA));
    deeds.push((9 * DAY, "mia", "channel.set_notify", json!({"channel": QUIET, "notify": "none"})));
    do_all(app, deeds).await
}

async fn do_all(app: &App, mut deeds: Vec<Deed>) -> Result<()> {
    // In the order in which it happened: the ids of the messages are their order too.
    deeds.sort_by_key(|(ago, ..)| Reverse(*ago));
    // Which message somebody means is said with its time, until it has an id. All of those are in #general.
    let mut ids = HashMap::new();
    let mut direct = vec![Value::Null; DIRECT.len()];
    for (ago, handle, op, mut input) in deeds {
        let dm = input.as_object_mut().and_then(|input| input.remove("dm")).and_then(|i| i.as_u64());
        if let Some(channel) = dm.and_then(|i| direct.get_mut(i as usize)) {
            if op == "dm.open" {
                *channel = did(app, ago, handle, op, input).await?["id"].take();
                continue;
            }
            input["channel"] = channel.clone();
        }
        for field in ["thread_id", "message_id"] {
            if let Some(then) = input[field].as_i64() {
                input[field] = json!(ids.get(&then));
            }
        }
        // They have uploaded them just before.
        for file in input.get_mut("file_ids").and_then(Value::as_array_mut).into_iter().flatten() {
            *file = json!(uploaded(app, ago, handle, file.as_str().unwrap_or_default()).await?);
        }
        let starts = op == "message.send" && input["channel"] == "general" && input["thread_id"].is_null();
        let done = did(app, ago, handle, op, input).await?;
        if starts {
            ids.insert(ago, done["id"].as_i64());
        }
    }
    Ok(())
}

/// A message of a file: how long ago, who, when that was said which it answers, and what.
struct Said<'a> {
    ago: i64,
    handle: &'a str,
    thread: Option<i64>,
    text: String,
    /// The lines that start with `📎`, without it: which of [`FILES`], and what they call it.
    files: Vec<&'a str>,
}

/// The messages of a file. Those that start with `↳` are the replies to the last one before them that does not.
fn messages(talk: &str) -> Vec<Said<'_>> {
    let (mut all, mut root) = (Vec::<Said>::new(), None);
    for line in talk.lines() {
        if let Some((ago, handle, text)) = start_of(line) {
            let reply = text.strip_prefix("↳ ");
            root = if reply.is_some() { root } else { Some(ago) };
            all.push(Said {
                ago,
                handle,
                thread: reply.and(root),
                text: reply.unwrap_or(text).into(),
                files: Vec::new(),
            });
        } else if let (Some(said), Some(file)) = (all.last_mut(), line.strip_prefix("📎 ")) {
            said.files.push(file);
        } else if let Some(Said { text, .. }) = all.last_mut() {
            text.push('\n');
            text.push_str(line);
        }
    }
    all
}

/// A message starts with a line such as `8d 05:18 tom Morning everyone.`: 8 days, 5 hours and 18 minutes ago. Any other line
/// is the next one of the same message.
fn start_of(line: &str) -> Option<(i64, &str, &str)> {
    let mut parts = line.splitn(4, ' ');
    let days: i64 = parts.next()?.strip_suffix('d')?.parse().ok()?;
    let (hours, minutes) = parts.next()?.split_once(':')?;
    let ago = days * DAY + hours.parse::<i64>().ok()? * HOUR + minutes.parse::<i64>().ok()? * MINUTE;
    Some((ago, parts.next()?, parts.next()?))
}

/// moot as it was so long ago, and one of them.
async fn back_then(app: &App, ago: i64, handle: &str) -> Result<(App, Time, User)> {
    let then = Time(app.clock.now().0 - ago);
    let settings = Settings { clock: Clock::stopped_at(then), limits: false, ..app.settings.clone() };
    let app = App { shared: Shared { settings, ..app.shared.clone() }, ..app.clone() };
    let who = UserRef::Handle(handle.into());
    let user = app.store.read(move |tx| store::user(tx, &who)).await?;
    Ok((app, then, user))
}

/// One of them uploaded this, so long ago. `file` as in [`Said`].
async fn uploaded(app: &App, ago: i64, handle: &str, file: &str) -> Result<i64> {
    let (app, _, user) = back_then(app, ago, handle).await?;
    let (which, name) = file.split_once(' ').unwrap_or_default();
    let found = FILES.iter().find(|(one, ..)| *one == which);
    let (_, bytes, kind, shown) =
        found.ok_or_else(|| store::Error::Other("a file of the made-up team is missing".into()))?;
    Ok(files::add(&app, user.id, name, bytes, Some(kind), *shown).await?.id)
}

/// One of them called this operation, so long ago.
async fn did(app: &App, ago: i64, handle: &str, op: &str, input: Value) -> Result<Value> {
    let (app, then, user) = back_then(app, ago, handle).await?;
    let mut browser = Browser::default();
    browser.address = Some("http://localhost".into());
    let caller = Some(Caller::new(user.id, app.id, user.role, Key::Session(0), May::Manage, Some(then)));
    let cx = Cx { asks: Asks { account: None, caller }, address: Address::here(), browser };
    let row = ops::find(op).ok_or_else(|| store::Error::Other("there is no such operation".into()))?;
    Ok(ops::call(&Place::Workspace(app), &cx, row, Ok(input)).await?)
}
