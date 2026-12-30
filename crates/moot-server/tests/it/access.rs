//! Who may call what: every operation, called by every kind of caller.

mod worker;

use axum::http::Method;
use moot_api::{ChannelKind, Kind, May, OPS, Right, Role, STEPS, Scope, Who};
use moot_server::VERSION;
use moot_server::store::{self, NewToken, newest_seq};
use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use serde_json::{Value, json};

use crate::hooks;
use crate::mcp;
use crate::samples::sample;
use crate::server::{ApiError, Client, Events, Options, TestServer, nothing, numberless, sure, without_number};

const BROWSER: &str = "Only a browser can do this.";

const NO_BOTS: &str = "A bot cannot do this.";

const ADMINS: &str = "Only an admin can do this.";

/// What the token of a bot hears that may not do something. That of a person has the page where they make one.
const BOTS_KEY: &str = "This token may not do that. An admin makes another one under Settings, Bots.";

/// The same for the token of a person.
fn key_may_not(caller: &Client) -> String {
    format!("This token may not do that. Make one that can: http://{}/test/settings/tokens", caller.header("host"))
}

pub const NO_WORKSPACE: &str = "There is no workspace here, or you are not in it.";

/// Who may call an operation: testing.md, section 9.1.
#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(tag = "rule", content = "refusal")]
enum Rule {
    Anyone,
    /// Who has a session, in no matter which workspace or in none.
    Account,
    /// The same, and it is refused for another reason than who they are: this is how that begins.
    AccountWith(&'static str),
    ServerAdmin,
    /// Everyone, and all are told the same: it asks for a secret that the sample has not got. Section 9.5 has the right one.
    AnyoneWith(&'static str),
    SignedIn,
    Admin,
    /// In a public channel everyone who is signed in. In a private one those who are in it, and no admin more.
    CanRead,
    /// Who is in the channel.
    InChannel,
    /// An admin. In a private channel only one who is in it.
    AdminWhoCanRead,
    /// Who made the channel or uploaded the file, and an admin who can read it.
    CreatorOrAdmin,
    /// Who wrote the message. An admin does not either.
    Author,
    /// Who wrote the message, and an admin who can read it.
    AuthorOrAdmin,
    /// Who is signed in with a browser. A token gets nowhere, and so a bot does not either. Only for a step: of an operation the word
    /// of its row says it.
    WithASession,
    /// Every person, and all have to say yes to it in the browser first, with whatever they came. Of the rows with `passkey` a session needs no
    /// line: the test looks at the token too.
    PersonInTheBrowser,
    /// Everyone who is signed in and is no bot.
    Person,
    /// Everyone who is signed in, about what they made themselves. An admin about everybody's.
    Own,
    /// Everyone who is signed in, about their own token. An admin also about that of a bot, and nobody about that of another
    /// person.
    OwnToken,
}

/// One line per operation and per step. An id without one fails the test, so nobody forgets to say who may call a new operation.
fn rule(id: &str) -> Rule {
    match id {
        "server.info" | "auth.start" => Rule::Anyone,
        "setup.start" => Rule::AnyoneWith("moot is already set up."),
        "setup.finish" | "auth.finish" | "invite.finish" => Rule::AnyoneWith("That took too long. Try again."),
        "auth.use_link" => Rule::AnyoneWith("This link doesn’t work."),
        "auth.demo" => Rule::AnyoneWith("This moot (VERSION) has no auth.demo. It may be older than your program."),
        "auth.use_provider" | "invite.use_provider" => Rule::AnyoneWith("This server has no login provider."),
        "provider.connect" | "provider.start" | "provider.again" | "provider.disconnect" => {
            Rule::AccountWith("This server has no login provider.")
        }
        "account.sign_in_link" | "passkey.start" | "passkey.list" | "account.create_token" | "account.list_tokens" => Rule::Account,
        "account.revoke_token" => Rule::AccountWith("That token doesn’t exist."),
        "passkey.create" => Rule::AccountWith("Somebody has to say yes to this in the browser. "),
        "allow.show" | "allow.answer" => Rule::AccountWith("This question is over. Ask again from where you came."),
        "passkey.finish" => Rule::AccountWith("That took too long. Try again."),
        "passkey.update" | "passkey.delete" => Rule::AccountWith("You have no such passkey."),
        "auth.revoke_session" => Rule::AccountWith("You are not signed in there."),
        "invite.join" => Rule::AccountWith("This invite link doesn’t work."),
        "auth.logout" | "auth.list_sessions" | "account.show" | "account.update" | "client.report" => Rule::Account,
        "account.list" | "account.set_admin" => Rule::ServerAdmin,
        "server.check" | "server.list_problems" | "server.set_log" | "server.list_actions" => Rule::ServerAdmin,
        "workspace.list" | "workspace.create" | "workspace.delete" | "workspace.restore" => Rule::ServerAdmin,
        "push.subscribe" => Rule::PersonInTheBrowser,
        "push.keep" => Rule::WithASession,
        "token.list" | "token.revoke" => Rule::OwnToken,
        // Themselves: who may change whom is in `ops/user.rs`.
        "user.update" => Rule::SignedIn,
        "client.boot" | "event.list" | "user.list" | "user.show" | "channel.create" | "channel.list" | "dm.open"
        | "message.search" | "push.key" | "invite.create" | "token.create" | "file.upload"
        // Of one that is not theirs it says the same, and changes nothing: `ops/push.rs`.
        | "push.unsubscribe" => Rule::SignedIn,
        "presence.set" => Rule::Person,
        "workspace.list_actions" | "workspace.update" | "user.create_bot" | "user.deactivate" | "user.reactivate" => Rule::Admin,
        "user.set_role" | "webhook.create" | "webhook.list" | "webhook.delete" => Rule::Admin,
        "channel.show" | "channel.list_members" | "channel.join" | "channel.leave" | "message.list" | "message.show"
        | "file.show" | "file.download" => Rule::CanRead,
        "channel.update" | "channel.add_member" | "channel.mark_read" | "channel.set_notify" | "message.send"
        | "message.react" | "message.unreact" | "typing.start" => Rule::InChannel,
        "channel.archive" | "channel.remove_member" | "file.delete" => Rule::CreatorOrAdmin,
        "message.edit" => Rule::Author,
        "message.delete" => Rule::AuthorOrAdmin,
        "channel.unarchive" => Rule::AdminWhoCanRead,
        "invite.list" | "invite.revoke" => Rule::Own,
        "invite.show" | "invite.start" => Rule::AnyoneWith("This invite link doesn’t work."),
        _ => panic!("access.rs has no rule for {id}: add its line, from contract.md, section 9"),
    }
}

/// An operation, or a step.
struct One {
    id: &'static str,
    scope: Scope,
    who: Who,
    right: Option<Right>,
    reads: bool,
}

fn all() -> impl Iterator<Item = One> {
    let ops = OPS.iter().map(|op| One {
        id: op.id,
        scope: op.scope,
        who: op.who,
        right: Some(op.right),
        reads: op.kind == Kind::Query,
    });
    let step = |step: &moot_api::Step| One { id: step.id, scope: step.scope, who: step.who, right: None, reads: false };
    ops.chain(STEPS.iter().map(step))
}

/// The input of [`sample`], with a link of this server.
fn sample_at(s: &TestServer, id: &str) -> Value {
    if ["invite.show", "invite.join"].contains(&id) { s.link("nothing") } else { sample(id) }
}

#[tokio::test]
async fn every_operation_lets_in_who_may_call_it() {
    let s = TestServer::start().await;
    // The one who set the server up is out of the workspace, so there is another owner.
    let owner = s.person("ola", Role::Owner).await;
    let elsewhere = s.workspace("elsewhere").await;
    let theirs = elsewhere.bot("scout").await;
    // One that was deleted. Who was in it, and its bot, get there what they get where nothing ever was.
    let deleted = s.workspace("deleted").await;
    let ida = deleted.member("ida").await;
    let was_in = [deleted.owner(), ida.with_token().await, ida, deleted.bot("ghost").await];
    drop(deleted);
    s.owner().call("workspace.delete", json!({"address": "deleted"})).await;
    let callers = [
        ("nobody", s.nobody()),
        ("foreign", theirs.at("test")),
        ("elsewhere", elsewhere.owner().at("test")),
        ("server_admin", s.outside("root", true).await),
        ("gone", s.gone("gus").await),
        ("author", s.member("dan").await),
        ("inside", s.member("ada").await),
        ("bot", s.bot("bot").await),
        ("outsider", s.member("eve").await),
        ("admin", s.admin("ben").await),
        ("owner", owner),
    ];
    let author = callers.iter().find(|(name, _)| *name == "author").unwrap().1.clone();
    let inside = ["author", "inside", "bot"];
    let ids: Vec<_> = callers.iter().filter(|(name, _)| inside.contains(name)).map(|(_, caller)| caller.id).collect();
    let (other, robot) = (s.member("cara").await, s.bot("robot").await);
    for op in all() {
        let rule = rule(op.id);
        let who = match rule {
            Rule::Anyone | Rule::AnyoneWith(_) => Who::Anyone,
            Rule::Account | Rule::AccountWith(_) => Who::Account,
            Rule::ServerAdmin => Who::ServerAdmin,
            Rule::Admin | Rule::AdminWhoCanRead => Who::Admin,
            _ => Who::Member,
        };
        assert_eq!(who, op.who, "{}: the rule here and the one in the table", op.id);
        let sample = |id: &str| sample_at(&s, id);
        // New ones for each operation: what it does to them lasts. The author made both.
        let public = s.channel(ChannelKind::Public, &format!("open-{}", op.id.replace('.', "_")), &ids).await;
        let secret = s.private(&format!("secret-{}", op.id.replace('.', "_")), &ids).await;
        let of_message = sample(op.id).get("message_id").is_some();
        let of_file = sample(op.id).get("file_id").is_some();
        for caller in was_in.iter().filter(|_| op.scope == Scope::Workspace && !matches!(rule, Rule::AnyoneWith(_))) {
            let e = caller.fails(op.id, sample(op.id)).await;
            assert_eq!(
                caller.at("nowhere").fails(op.id, sample(op.id)).await,
                e,
                "{}: it says that it was there",
                op.id
            );
            assert!([401, 404].contains(&e.status), "{}: {e:?}", op.id);
        }
        for (name, caller) in &callers {
            println!("{} as {name}", op.id); // shown when the call below fails
            // What asks for a message gets a new one in each of them: a deleted one is gone for the next caller. The author
            // wrote both.
            let (mut messages, mut files) = (Vec::new(), Vec::new());
            for channel in [public, secret].into_iter().filter(|_| of_file) {
                let id = author.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await;
                author.call("message.send", json!({"channel": channel, "file_ids": [id]})).await;
                files.push((channel, id));
            }
            for channel in [public, secret].into_iter().filter(|_| of_message) {
                let sent = author.call("message.send", json!({"channel": channel, "text": "Hello"})).await;
                messages.push((channel, sent["id"].as_i64().unwrap()));
            }
            let before = s.app.store.read(newest_seq).await.unwrap();
            // Who has no session, or a token of another workspace, and who has a session and is not in this workspace.
            let (nobody, out) =
                (["nobody", "foreign"].contains(name), ["gone", "elsewhere", "server_admin"].contains(name));
            let no_session = nobody || *name == "bot";
            let admin = ["admin", "owner"].contains(name);
            let about = |channel: i64| {
                let mut input = sample(op.id);
                if of_message {
                    input["message_id"] = json!(messages.iter().find(|m| m.0 == channel).map_or(999, |m| m.1));
                } else if of_file {
                    input["file_id"] = json!(files.iter().find(|f| f.0 == channel).map_or(999, |f| f.1));
                } else {
                    input["channel"] = json!(channel);
                }
                // Somebody who is none of the callers.
                if input.get("user").is_some() {
                    input["user"] = json!(other.id);
                }
                input
            };
            // A token of who is in the workspace: as far as the word of the row, and the role before that. What each of the three may is
            // in `mcp_says_what_http_says`.
            let asks_a_person = matches!(op.right, Some(Right::Passkey | Right::Browser));
            let shut = asks_a_person || op.right == Some(Right::Manage);
            if op.scope == Scope::Workspace && shut && !nobody && !out && rule != Rule::OwnToken {
                let e = refused(&s, &caller.with_token().await, op.id, sample(op.id)).await;
                let why = match *name {
                    _ if op.who == Who::Admin && !admin => ADMINS.into(),
                    "bot" if asks_a_person => NO_BOTS.into(),
                    "bot" => BOTS_KEY.into(),
                    _ => key_may_not(caller),
                };
                assert_eq!((e.status, e.code.as_str(), e.message), (403, "forbidden", why));
                if asks_a_person {
                    let manages = caller.with_token_that(May::Manage).await;
                    let mut input = sample(op.id);
                    // One of whom something would change.
                    if op.id == "user.set_role" {
                        input = json!({"user": other.id, "role": if *name == "owner" { "member" } else { "admin" }});
                    }
                    if *name == "bot" || op.who == Who::Admin && !admin {
                        let e = refused(&s, &manages, op.id, input).await;
                        let why = if op.who == Who::Admin { ADMINS } else { NO_BOTS };
                        assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (403, "forbidden", why));
                    } else {
                        manages.needs_a_yes(op.id, input).await;
                        assert_eq!(
                            s.app.store.read(newest_seq).await.unwrap(),
                            before,
                            "it asks, and does it all the same"
                        );
                    }
                }
                // It has nothing else.
                if *name == "bot" {
                    continue;
                }
            }
            match rule {
                Rule::AnyoneWith(refusal) => {
                    assert_eq!(
                        refused(&s, caller, op.id, sample(op.id)).await.message,
                        refusal.replace("VERSION", VERSION)
                    )
                }
                Rule::Anyone => drop(caller.call(op.id, sample(op.id)).await),
                Rule::Account | Rule::AccountWith(_) | Rule::ServerAdmin if no_session => {
                    let e = refused(&s, caller, op.id, sample(op.id)).await;
                    // To the server a token of a workspace is nobody.
                    let why = (401, "unauthorized", "Sign in to go on.");
                    assert_eq!((e.status, e.code.as_str(), e.message.as_str()), why);
                }
                Rule::ServerAdmin if *name != "server_admin" => {
                    let e = refused(&s, caller, op.id, sample(op.id)).await;
                    let admins = "Only a server admin can do this.";
                    assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (403, "forbidden", admins));
                }
                Rule::AccountWith(refusal) => {
                    let e = refused(&s, caller, op.id, sample(op.id)).await;
                    assert!(e.message.starts_with(&refusal.replace("VERSION", VERSION)), "{}", e.message);
                }
                Rule::Account | Rule::ServerAdmin => {
                    // In a session of its own: what this does may end it. A token of the same person gets nowhere.
                    let mut input = sample(op.id);
                    // Two people cannot have one handle.
                    if op.id == "account.update" {
                        input["handle"] = json!(format!("by-{}", name.replace('_', "-")));
                    }
                    let answer = caller.with_session().await.call(op.id, input).await;
                    if op.id == "account.show" {
                        if *name == "server_admin" {
                            assert!(answer["server_wrong"].is_boolean());
                        } else {
                            assert!(answer.get("server_wrong").is_none());
                        }
                    }
                    if !out {
                        let e = refused(&s, &caller.with_token().await, op.id, sample(op.id)).await;
                        assert_eq!((e.status, e.message.as_str()), (401, "Sign in to go on."));
                    }
                }
                _ if nobody => {
                    let e = refused(&s, caller, op.id, sample(op.id)).await;
                    assert_eq!(
                        (e.status, e.code.as_str(), e.message.as_str()),
                        (401, "unauthorized", "Sign in to go on.")
                    );
                }
                _ if out => {
                    let e = refused(&s, caller, op.id, sample(op.id)).await;
                    assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (404, "not_found", NO_WORKSPACE));
                    let nowhere = caller.at("nowhere");
                    assert_eq!(nowhere.fails(op.id, sample(op.id)).await, e, "it says that the workspace exists");
                }
                Rule::Admin if !admin => {
                    let e = refused(&s, caller, op.id, sample(op.id)).await;
                    let admins = "Only an admin can do this.";
                    assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (403, "forbidden", admins));
                }
                Rule::CanRead
                | Rule::InChannel
                | Rule::AdminWhoCanRead
                | Rule::CreatorOrAdmin
                | Rule::Author
                | Rule::AuthorOrAdmin => {
                    let is_in = inside.contains(name);
                    let (may, why) = match rule {
                        Rule::InChannel => (is_in, "Join #"),
                        Rule::AdminWhoCanRead => (admin, "Only an admin can do this."),
                        Rule::CreatorOrAdmin => {
                            (admin || *name == "author", "Only an admin can do this, or the person")
                        }
                        Rule::Author => (*name == "author", "Only the person who wrote it can do this."),
                        Rule::AuthorOrAdmin => {
                            (admin || *name == "author", "Only an admin can do this, or the person who wrote it.")
                        }
                        _ => (true, ""),
                    };
                    for channel in [public, secret] {
                        // The role comes first, and it is the same whatever the channel is.
                        if channel == secret && !is_in && (may || rule != Rule::AdminWhoCanRead) {
                            let hidden = refused(&s, caller, op.id, about(secret)).await;
                            assert_eq!((hidden.status, hidden.code.as_str()), (404, "not_found"));
                            let none = refused(&s, caller, op.id, about(999)).await;
                            assert_eq!(hidden, none, "it says that the channel exists");
                        } else if op.id == "channel.add_member" && *name == "bot" && channel == secret {
                            // Their past is not for a token that only writes.
                            assert_eq!(refused(&s, caller, op.id, about(secret)).await.message, BOTS_KEY);
                        } else if may {
                            caller.call(op.id, about(channel)).await;
                        } else {
                            let e = refused(&s, caller, op.id, about(channel)).await;
                            assert_eq!((e.status, e.code.as_str()), (403, "forbidden"));
                            assert!(e.message.starts_with(why), "{}", e.message);
                        }
                    }
                }
                Rule::WithASession => {
                    let e = refused(&s, &caller.with_token().await, op.id, sample(op.id)).await;
                    assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (403, "forbidden", BROWSER));
                    if *name != "bot" {
                        caller.with_session().await.call(op.id, sample(op.id)).await;
                    }
                }
                Rule::PersonInTheBrowser => {
                    caller.needs_a_yes(op.id, sample(op.id)).await;
                    assert_eq!(
                        s.app.store.read(newest_seq).await.unwrap(),
                        before,
                        "it asks, and does it all the same"
                    );
                }
                Rule::Own => {
                    let theirs = made(&other).await;
                    // A bot makes none.
                    let own = if *name == "bot" { None } else { Some(made(caller).await) };
                    if op.id == "invite.list" {
                        let list = caller.call(op.id, sample(op.id)).await;
                        let ids: Vec<_> = list["items"].as_array().unwrap().iter().map(|i| i["id"].as_i64()).collect();
                        assert_eq!((ids.contains(&own), ids.contains(&Some(theirs))), (own.is_some(), admin), "{list}");
                    } else if let Some(own) = own {
                        caller.call(op.id, json!({"invite_id": own})).await;
                    }
                    if op.id == "invite.list" {
                        // Said above.
                    } else if admin {
                        caller.call(op.id, json!({"invite_id": theirs})).await;
                    } else {
                        let hidden = refused(&s, caller, op.id, json!({"invite_id": theirs})).await;
                        assert_eq!((hidden.status, hidden.code.as_str()), (404, "not_found"));
                        assert_eq!(
                            hidden,
                            caller.fails(op.id, json!({"invite_id": 999})).await,
                            "it says that it exists"
                        );
                    }
                }
                Rule::OwnToken => {
                    for (user, may) in [(caller.id, true), (robot.id, admin), (other.id, false)] {
                        let id = token_of(&s, user).await;
                        let list = op.id == "token.list";
                        // Here a bot comes with its token, which ends none but itself.
                        if !list && *name == "bot" {
                            let e = refused(&s, caller, op.id, json!({"token_id": id})).await;
                            assert_eq!((e.status, e.message.as_str()), (403, BOTS_KEY));
                            continue;
                        }
                        let input = if list { json!({"user": user}) } else { json!({"token_id": id}) };
                        if may {
                            let answer = caller.call(op.id, input).await;
                            let ids = answer["items"].as_array().into_iter().flatten().map(|one| one["id"].as_i64());
                            assert!(!list || ids.max() == Some(Some(id)), "{answer}");
                            continue;
                        }
                        let e = refused(&s, caller, op.id, input).await;
                        if list {
                            assert_eq!((e.status, e.code.as_str()), (403, "forbidden"));
                        } else {
                            assert_eq!((e.status, e.code.as_str()), (404, "not_found"));
                            let none = caller.fails(op.id, json!({"token_id": 999_999})).await;
                            assert_eq!(e, none, "it says that it exists");
                        }
                    }
                }
                Rule::Person if *name == "bot" => {
                    let e = refused(&s, caller, op.id, sample(op.id)).await;
                    let people = "Only a person can do this.";
                    assert_eq!((e.status, e.code.as_str(), e.message.as_str()), (403, "forbidden", people));
                }
                Rule::SignedIn | Rule::Admin | Rule::Person => {
                    let mut input = sample(op.id);
                    // An admin does nothing to the owner of the sample. Whoever is taken out here is let in again by the next one.
                    if rule == Rule::Admin && input.get("user").is_some() {
                        input["user"] = json!(other.id);
                    }
                    // Two channels cannot have one name, and two bots not one handle. An owner is not for an admin to make.
                    match op.id {
                        "user.set_role" => input["role"] = json!(if *name == "admin" { "admin" } else { "member" }),
                        "channel.create" => input["name"] = json!(format!("by-{name}")),
                        "user.create_bot" => input["handle"] = json!(format!("bot-of-{name}")),
                        _ => {}
                    }
                    // It takes one away, so there is one first.
                    if op.id == "webhook.delete" {
                        let made = caller.with_session().await.call("webhook.create", sample("webhook.create")).await;
                        input["webhook_id"] = made["webhook"]["id"].clone();
                    }
                    // In a session of its own: what this does may end one.
                    let own = if *name == "bot" { caller.clone() } else { caller.with_session().await };
                    own.call(op.id, input).await;
                }
            }
            if op.reads {
                assert_eq!(s.app.store.read(newest_seq).await.unwrap(), before, "{} writes an event", op.id);
            }
        }
    }
}

/// Where somebody asks makes no difference: whoever has a token, and who has none, hears over MCP what HTTP says, and what works in one
/// works in the other.
#[tokio::test]
async fn mcp_says_what_http_says() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let bot = s.bot("bot").await;
    let mut callers = vec![
        ("nobody", May::Read, s.nobody()),
        ("author", May::Write, ada.with_token().await),
        ("bot", May::Read, bot.with_token_that(May::Read).await),
        ("bot", May::Write, bot),
    ];
    for (name, person) in [("member", s.member("eve").await), ("admin", s.admin("ben").await), ("owner", s.owner())] {
        for may in [May::Read, May::Write, May::Manage] {
            callers.push((name, may, person.with_token_that(may).await));
        }
    }
    let (mut worked, mut refused, mut by_the_key, mut asked) = (0, 0, 0, 0);
    for (name, may, caller) in &callers {
        // At the address that rmcp's client asks: an answer has it in it.
        let host = s.addr.to_string();
        let caller = caller.clone().with("host", &host);
        let mut places = vec![(Scope::Workspace, mcp::connect(&caller).await)];
        // To the server each of these is a wrong one: the next test has the right ones.
        if *name == "nobody" {
            places.push((Scope::Server, mcp::connect_to(&caller, "/mcp").await));
        }
        for op in OPS {
            let Some((_, tools)) = places.iter().find(|(scope, _)| *scope == op.scope) else { continue };
            println!("{} as {name} with {may:?}", op.id); // shown when it fails
            // New ones for each call: what the first one did lasts.
            let input = async || {
                let mut input = sample(op.id);
                if input.get("message_id").is_some() {
                    let sent = ada.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
                    input["message_id"] = sent["id"].clone();
                }
                if input.get("file_id").is_some() {
                    let id = ada.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await;
                    ada.call("message.send", json!({"channel": "general", "file_ids": [id]})).await;
                    input["file_id"] = json!(id);
                }
                if op.id == "channel.create" {
                    input["name"] = json!(format!("plans-{}", s.app.store.read(newest_seq).await.unwrap()));
                }
                if op.id == "user.create_bot" {
                    input["handle"] = json!(format!("bot-{}", s.app.store.read(newest_seq).await.unwrap()));
                }
                if op.scope == Scope::Server && input.get("url").is_some() {
                    input["url"] = json!(format!("http://{host}/test/invite#nothing"));
                }
                sure(op.id, input)
            };
            let http = caller.raw(caller.request(Method::POST, &caller.path(op.id)).json(&input().await)).await;
            let (status, http) = (http.status(), http.json::<Value>().await.unwrap());
            let before = s.app.store.read(newest_seq).await.unwrap();
            let over_mcp = tool(tools, op.tool, input().await).await;
            assert_eq!(over_mcp["isError"], status != 200, "{http}, {over_mcp}");
            // The levels: first what the person is, and then what the key may.
            let least = match op.right {
                Right::Read => May::Read,
                Right::Write => May::Write,
                Right::Manage | Right::Passkey | Right::Browser => May::Manage,
            };
            let asks_a_person = matches!(op.right, Right::Passkey | Right::Browser);
            let admin = ["admin", "owner"].contains(name);
            let says = http["error"]["message"].as_str().unwrap_or_default();
            if http["error"]["code"] == "needs_person" {
                assert!(asks_a_person && *may == May::Manage && *name != "bot", "{http}");
                assert!(admin || op.who == Who::Member, "{http}");
                // Each call has a question of its own.
                let (mut one, mut other) =
                    (without_number(http["error"].clone()), over_mcp["structuredContent"]["error"].clone());
                for secret in ["open_url", "question"] {
                    let (one, other) = (one[secret].take(), other[secret].take());
                    assert!(one.is_string() && other.is_string() && one != other, "{http}");
                }
                assert_eq!(one, other);
                assert_eq!(s.app.store.read(newest_seq).await.unwrap(), before, "it asks, and does it all the same");
                // So that there is room for the next.
                s.clock().advance(std::time::Duration::from_secs(600));
                asked += 1;
                continue;
            }
            if op.scope == Scope::Workspace && *name != "nobody" {
                let expected = match *name {
                    _ if op.who == Who::Admin && !admin => ADMINS.into(),
                    "bot" if asks_a_person => NO_BOTS.into(),
                    _ if *may >= least => says.to_string(),
                    "bot" => BOTS_KEY.into(),
                    _ => key_may_not(&caller),
                };
                assert_eq!(says, expected);
                // A key that is good enough is never what stands in the way, but for what somebody else made: the next test.
                let by_key = says.starts_with("This token may not");
                let theirs = ["message.delete", "file.delete", "channel.remove_member", "channel.archive"]
                    .contains(&op.id)
                    && admin
                    && *may < May::Manage;
                let other = says.starts_with(ADMINS) || says == NO_BOTS;
                assert_eq!(by_key, status == 403 && !other && (*may < least || theirs), "{http}");
                assert_eq!(http["error"]["open_url"].is_string(), by_key && *name != "bot", "{http}");
                by_the_key += i32::from(by_key);
                if *may == May::Manage && op.right == Right::Manage && (admin || op.who == Who::Member) {
                    // The ones that say no have the owner in the sample, or a thing that nobody has.
                    let wrong =
                        ["user.deactivate", "user.set_role", "user.reactivate", "token.revoke", "invite.revoke"];
                    let wrong = wrong.contains(&op.id) || op.id == "webhook.delete";
                    assert!(status == 200 || wrong, "{http}");
                }
            }
            if status == 200 {
                worked += 1;
                continue;
            }
            refused += 1;
            assert_eq!(over_mcp["structuredContent"], without_number(http.clone()));
            if op.kind != Kind::Query && !["message_id", "file_id"].iter().any(|id| sample(op.id).get(id).is_some()) {
                assert_eq!(s.app.store.read(newest_seq).await.unwrap(), before, "it says no, and changes something");
            }
        }
    }
    assert!(worked > 250 && refused > 100, "{worked} worked and {refused} did not: that is not every kind of caller");
    assert!(by_the_key > 60, "only {by_the_key} times the key was what said no");
    // Three rows that a member may ask for, and the two of an admin, where the owner in the sample is not for an admin to change.
    assert_eq!(asked, 3 + 4 + 4, "somebody has to say yes");
}

/// The same for a token of the server, of somebody who runs it and of somebody who does not: every row and every step there, and every one
/// of a workspace, where it is nobody.
#[tokio::test]
async fn a_token_of_the_server_does_what_its_level_may() {
    let s = TestServer::start().await;
    let host = s.addr.to_string();
    let (mut worked, mut by_the_key, mut asked) = (0, 0, 0);
    // The second is an owner of the workspace too, and that opens nothing there.
    for (admin, person) in [(false, s.member("ada").await), (true, s.owner())] {
        for may in [May::Read, May::Write, May::Manage] {
            for op in all() {
                println!("{} as {admin} with {may:?}", op.id); // shown when it fails
                let mut input = sample(op.id);
                if input.get("url").is_some() && op.scope == Scope::Server {
                    input["url"] = json!(format!("http://{host}/test/invite#nothing"));
                }
                match op.id {
                    "account.set_admin" => input["account"] = json!("ada"),
                    "account.update" => input["handle"] = json!(if admin { "olga" } else { "ada" }),
                    "workspace.create" => input["address"] = json!(format!("w-{worked}")),
                    "workspace.delete" => input["address"] = json!("test"),
                    // A deleted one. Without a yes this token does not delete it.
                    "workspace.restore" if admin && may == May::Manage => {
                        input["address"] = json!("elsewhere");
                        drop(s.workspace("elsewhere").await);
                        person.call("workspace.delete", input.clone()).await;
                    }
                    _ => {}
                }
                let input = sure(op.id, input);
                // A new one each time: some end it.
                let caller = person.with_server_token(may).await.with("host", &host);
                let res = caller.raw(caller.request(Method::POST, &caller.path(op.id)).json(&input)).await;
                let (status, http) = (res.status().as_u16(), res.json::<Value>().await.unwrap());
                let (code, says) = (&http["error"]["code"], http["error"]["message"].as_str().unwrap_or_default());
                let Some(right) = op.right else {
                    if op.scope == Scope::Server {
                        assert_eq!((status, says), (403, BROWSER));
                    } else {
                        // `invite.start` is for whoever has the link, and that is wrong here.
                        assert!(status == 401 || op.who == Who::Anyone, "{http}");
                    }
                    continue;
                };
                if op.scope == Scope::Workspace {
                    assert_eq!((status, says), (401, "Sign in to go on."));
                    continue;
                }
                let least = match right {
                    Right::Read => May::Read,
                    Right::Write => May::Write,
                    Right::Manage | Right::Passkey | Right::Browser => May::Manage,
                };
                let page = format!("http://{host}/account/tokens");
                let rule = rule(op.id);
                match status {
                    _ if op.who == Who::ServerAdmin && !admin => {
                        assert_eq!((status, says), (403, "Only a server admin can do this."));
                    }
                    _ if may < least && op.who != Who::Anyone => {
                        assert_eq!(says, format!("This token may not do that. Make one that can: {page}"));
                        assert_eq!((status, &http["error"]["open_url"]), (403, &json!(page)));
                        by_the_key += 1;
                    }
                    403 if code == "needs_person" => {
                        assert!(matches!(right, Right::Passkey | Right::Browser), "{http}");
                        asked += 1;
                    }
                    200 => {
                        assert!(!matches!(right, Right::Passkey | Right::Browser), "it was done without a yes: {http}");
                        assert!(matches!(rule, Rule::Anyone | Rule::Account | Rule::ServerAdmin), "{rule:?}");
                        worked += 1;
                    }
                    _ => match rule {
                        Rule::AccountWith(why) | Rule::AnyoneWith(why) => assert!(says.starts_with(why), "{http}"),
                        _ => panic!("{http}"),
                    },
                }
                if op.id == "account.update" || op.id == "auth.logout" || code == "needs_person" {
                    continue;
                }
                // And the same as a tool: contract.md, section 1, "The same in all three".
                let caller = person.with_server_token(may).await.with("host", &host);
                let mut input = input;
                if op.id == "workspace.create" {
                    input["address"] = json!(format!("m-{worked}"));
                }
                let over_mcp = tool(&mcp::connect_to(&caller, "/mcp").await, op_tool(op.id), input).await;
                assert_eq!(over_mcp["isError"], status != 200, "{http}, {over_mcp}");
                if status != 200 {
                    assert_eq!(over_mcp["structuredContent"], without_number(http));
                }
                // There is room for 10.
                s.server.accounts.write(|tx, _| Ok(tx.execute_batch("DELETE FROM tokens")?)).await.unwrap();
            }
        }
    }
    assert!(worked > 40 && by_the_key > 25 && asked >= 6, "{worked}, {by_the_key}, {asked}");
}

fn op_tool(id: &str) -> &'static str {
    OPS.iter().find(|op| op.id == id).unwrap().tool
}

/// What an admin may do because they are one, to a thing of somebody else. Without a key that may manage they are a member, and hear that
/// it is the key. A member hears what they always heard, whatever their key may.
#[tokio::test]
async fn a_token_does_to_the_things_of_others_what_it_may() {
    let s = TestServer::start().await;
    let (ada, ben, eve) = (s.member("ada").await, s.admin("ben").await, s.member("eve").await);
    let robot = s.bot("robot").await;
    let message = async || {
        let id = ada.upload("plan.pdf", "application/pdf", b"%PDF-1.7").await;
        let sent = ada.call("message.send", json!({"channel": "general", "text": "Hello", "file_ids": [id]})).await;
        (json!({"message_id": sent["id"]}), json!({"file_id": id}))
    };
    let mut n = 0;
    let mut channel = async || {
        n += 1;
        s.channel(ChannelKind::Public, &format!("plans-{n}"), &[ada.id, ben.id, eve.id]).await
    };
    for (admin, person) in [(true, &ben), (false, &eve)] {
        for may in [May::Read, May::Write, May::Manage] {
            let caller = person.with_token_that(may).await;
            let (one, _) = message().await;
            let (_, file) = message().await;
            let (closing, leaving) = (channel().await, channel().await);
            let invite = json!({"invite_id": made(&ada).await});
            let bots_token = json!({"token_id": token_of(&s, robot.id).await});
            for (id, input, least, text) in [
                ("message.delete", one, May::Write, "Only an admin can do this, or the person who wrote it."),
                ("file.delete", file, May::Write, "Only an admin can do this, or the person who uploaded it."),
                (
                    "channel.archive",
                    json!({"channel": closing}),
                    May::Write,
                    "Only an admin can do this, or the person who",
                ),
                (
                    "channel.remove_member",
                    json!({"channel": leaving, "user": ada.id}),
                    May::Write,
                    "Only an admin can do this, or the person who",
                ),
                ("invite.revoke", invite, May::Manage, "That invite doesn’t exist."),
                ("token.revoke", bots_token, May::Manage, "That token doesn’t exist."),
                ("token.list", json!({"user": robot.id}), May::Read, ADMINS),
                ("user.update", json!({"user": robot.id, "status": "Away"}), May::Write, ADMINS),
            ] {
                println!("{id} as {admin} with {may:?}"); // shown when it fails
                if admin && may == May::Manage {
                    caller.call(id, input).await;
                    continue;
                }
                let e = refused(&s, &caller, id, input).await;
                if admin || may < least {
                    assert_eq!((e.status, e.message), (403, key_may_not(&caller)));
                } else {
                    assert!(e.message.starts_with(text), "{}", e.message);
                }
            }
        }
    }
    // What the handler looks up again is the role of the person: a member who has the wrong key too is no admin.
    for may in [May::Read, May::Write, May::Manage] {
        let caller = eve.with_token_that(may).await;
        assert_eq!(caller.fails("webhook.list", json!({})).await.message, ADMINS);
    }
    assert_eq!(ben.with_token().await.fails("webhook.list", json!({})).await.message, key_may_not(&ben));
}

/// What a tool answers.
/// What a tool answers, without the number of the request.
async fn tool(tools: &RunningService<rmcp::RoleClient, ()>, name: &'static str, input: Value) -> Value {
    let input = input.as_object().cloned().unwrap();
    without_number(json!(tools.call_tool(CallToolRequestParams::new(name).with_arguments(input)).await.unwrap()))
}

/// What a refusal says. It changes nothing.
async fn refused(s: &TestServer, caller: &Client, id: &str, input: Value) -> ApiError {
    let before = s.app.store.read(newest_seq).await.unwrap();
    let e = caller.fails(id, input).await;
    assert_eq!(s.app.store.read(newest_seq).await.unwrap(), before, "{id} says no, and still changes something");
    e
}

/// It is not there for anyone who is not in it, whatever their role is: not in a list, not at the start,
/// not in the stream and not for an agent.
#[tokio::test]
async fn a_private_channel_leaves_no_trace() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let outsiders = [ben.clone(), s.admin("cleo").await, s.owner(), s.bot("bot").await];
    let mut heard = Vec::new();
    for outsider in &outsiders {
        heard.push(outsider.events().await);
    }
    let dan = s.member("dan").await;
    let mut hers = ada.events().await;

    let made = json!({"name": "takeover", "kind": "private", "topic": "Nobody may know"});
    let id = ada.call("channel.create", made).await["id"].clone();
    ada.call("channel.update", json!({"channel": id, "name": "merger", "topic": "Still nobody"})).await;
    ada.call("typing.start", json!({"channel": id})).await;
    let file = ada.upload("merger.pdf", "application/pdf", b"%PDF-1.7 nobody").await;
    let input = json!({"channel": id, "text": "Nobody hears this", "file_ids": [file]});
    let message = ada.call("message.send", input).await;
    assert_eq!(message["files"][0]["url"], format!("/test/files/{file}/merger.pdf"));
    let said = message["id"].clone();
    ada.call("channel.add_member", json!({"channel": id, "user": dan.id})).await;
    assert_eq!(download(&dan, file).await, (200, "%PDF-1.7 nobody".into()));
    let part = dan.clone().with("range", "bytes=9-14");
    assert_eq!(download(&part, file).await, (206, "nobody".into()));
    ada.call("channel.remove_member", json!({"channel": id, "user": dan.id})).await;
    let hidden = download(&part, file).await;
    assert_eq!((hidden.0, &hidden), (404, &download(&part, 999).await));
    let input = json!({"channel": id, "text": "Nor this", "file_ids": [ada.upload("nobody.txt", "text/plain", b"nobody").await]});
    let second = ada.call("message.send", input).await;
    ada.call("file.delete", json!({"file_id": second["files"][0]["id"]})).await;
    ada.call("channel.archive", json!({"channel": id})).await;

    let told = hers.up_to_now().await;
    let told: Vec<_> = told.iter().map(|e| e["type"].as_str().unwrap()).collect();
    let all = [
        "channel.created",
        "member.joined",
        "read.updated",
        "channel.updated",
        "message.created",
        "member.joined",
        "member.left",
        "message.created",
        "message.updated",
        "channel.archived",
    ];
    assert_eq!(told, all);
    no_trace(&outsiders, heard, &[id.clone(), json!("merger")], &said, &["takeover", "merger", "nobody"]).await;
    // Dan could read it, and has none of it any more.
    for outsider in outsiders.iter().chain([&dan]) {
        for client in [outsider, &outsider.with_token().await] {
            let hidden = download(client, file).await;
            assert_eq!((hidden.0, &hidden), (404, &download(client, 999).await), "it says that the file exists");
            let none = client.fails("file.show", json!({"file_id": 999})).await;
            assert_eq!(client.fails("file.show", json!({"file_id": file})).await, none);
            assert_eq!(client.call("message.search", json!({"query": "nobody hears"})).await["count"], 0);
        }
    }
    assert_eq!(download(&s.nobody(), file).await.0, 401);
    assert_eq!(download(&ada, file).await.0, 200);
    assert_eq!(ada.call("message.search", json!({"query": "nobody hears"})).await["items"][0]["id"], said);

    // And when she has left it, it is gone for her too: nobody can reach it any more.
    ada.call("channel.leave", json!({"channel": id})).await;
    let none = ada.fails("channel.show", json!({"channel": 999})).await;
    assert_eq!((none.status, none.code.as_str()), (404, "not_found"));
    for channel in [id, json!("merger")] {
        assert_eq!(ada.fails("channel.show", json!({"channel": channel})).await, none);
        assert_eq!(ada.fails("message.list", json!({"channel": channel})).await, none);
    }
    let gone = ada.fails("message.show", json!({"message_id": said})).await;
    assert_eq!(gone, ada.fails("message.show", json!({"message_id": 999})).await);
    assert_eq!(ada.call("channel.list", json!({"include_archived": true})).await["count"], 1);
    assert_eq!(download(&ada, file).await.0, 404);
    assert_eq!(ada.call("message.search", json!({"query": "nobody hears"})).await["count"], 0);
}

/// The address of an outgoing webhook is often a secret itself. After whoever typed it nobody hears more of it than the host.
#[tokio::test]
async fn the_address_of_a_webhook_is_told_to_nobody() {
    // The time of this machine can have the 8443 of the port in it, for 17 minutes at a time.
    let s = TestServer::with(Options { now: Some(1_798_383_046_945), ..Default::default() }).await;
    let ben = s.admin("ben").await;
    let mut heard = ben.events().await;
    let url =
        "https://key-in-front:key-behind@hooks.example.com:8443/key-in-the-path?key-in-the-query=1#key-at-the-end";
    let made = ben.call("webhook.create", json!({"kind": "outgoing", "url": url})).await;
    assert_eq!(made["webhook"]["host"], "hooks.example.com");
    assert_eq!(s.ask("SELECT json_array(url) FROM webhooks").await, json!([url]), "else this looks for nothing");
    ben.call("message.send", json!({"channel": "general", "text": "Hello"})).await;
    let secret = made["secret"].as_str().unwrap().to_string();
    let callers = [
        s.nobody(),
        s.member("ada").await,
        s.bot("bot").await,
        s.outside("root", true).await,
        s.admin("cleo").await,
        s.owner(),
        ben,
    ];
    let mut answers = vec![json!(heard.up_to_now().await).to_string()];
    for caller in &callers {
        let mut keys = vec![caller.clone()];
        if caller.id != 0 {
            keys.push(caller.with_token().await);
            let tools = mcp::connect(&keys[1]).await;
            for op in OPS.iter().filter(|op| op.scope == Scope::Workspace && op.kind == Kind::Query) {
                let input = sample(op.id).as_object().cloned().unwrap();
                let call = CallToolRequestParams::new(op.tool).with_arguments(input);
                answers.push(json!(tools.call_tool(call).await.unwrap()).to_string());
            }
        }
        for op in OPS.iter().filter(|op| op.kind == Kind::Query) {
            for caller in &keys {
                let res = caller.raw(caller.request(Method::POST, &caller.path(op.id)).json(&sample(op.id))).await;
                answers.push(res.text().await.unwrap());
            }
        }
    }
    // The last one takes it away, and then it is not there.
    let ben = callers.last().unwrap();
    let delete = ben.path("webhook.delete");
    for status in [200, 404] {
        let res = ben
            .raw(ben.request(Method::POST, &delete).json(&json!({"webhook_id": made["webhook"]["id"], "sure": true})))
            .await;
        assert_eq!(res.status(), status);
        answers.push(res.text().await.unwrap());
    }
    assert!(answers.iter().any(|text| text.contains("hooks.example.com")));
    for text in answers {
        assert!(!text.contains("key-") && !text.contains("8443") && !text.contains(&secret), "{text}");
    }
}

/// Who was deactivated gets no file and brings none: the two routes outside the table ask who it is by themselves.
#[tokio::test]
async fn the_files_are_closed_to_who_has_gone() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let file = ada.upload("merger.pdf", "application/pdf", b"%PDF-1.4").await;
    ada.call("message.send", json!({"channel": "general", "file_ids": [file]})).await;
    assert_eq!(download(&s.member("ben").await, file).await.0, 200);
    let gus = s.gone("gus").await;
    let rows = async || s.ask("SELECT json(count(*)) FROM files").await;
    let before = rows().await;
    for (client, status) in [(gus.clone(), 404), (gus.with_token().await, 401)] {
        let ask = async |method, path: &str, header: (&str, &str)| {
            let res = client.raw(client.request(method, path).header(header.0, header.1).body("hi")).await;
            (res.status().as_u16(), numberless(&res.text().await.unwrap()))
        };
        let zip = ("content-type", "application/zip");
        // As the workspace that is not there for them, also when they say that they have the file already.
        let none = ask(Method::GET, "/nowhere/files/1/merger.pdf", zip).await;
        assert_eq!(none.0, status);
        // The way in has the address that was asked, and that is all that differs.
        let none = (none.0, none.1.replace("/nowhere/", "/test/"));
        for header in [zip, ("if-none-match", "*")] {
            assert_eq!(ask(Method::GET, &format!("/test/files/{file}/merger.pdf"), header).await, none);
        }
        assert_eq!(ask(Method::POST, "/test/api/v1/files?name=a.zip", zip).await, none);
    }
    assert_eq!(rows().await, before);
}

/// The routes outside the table say nothing of a deleted workspace either: word for word what an address answers that nobody has.
#[tokio::test]
async fn the_routes_of_a_deleted_workspace_are_gone() {
    let s = TestServer::start().await;
    let old = s.workspace("deleted").await;
    let ada = old.member("ada").await;
    let file = ada.upload("merger.pdf", "application/pdf", b"%PDF-1.7").await;
    ada.call("message.send", json!({"channel": "general", "file_ids": [file]})).await;
    let link = ada.call("file.download", json!({"file_id": file})).await["download_url"].take();
    let with_key = link.as_str().unwrap().split_once("/deleted").unwrap().1.to_string();
    let hook = hooks::incoming(&old.owner(), json!("general")).await.0.replacen("/deleted", "", 1);
    let callers = [
        ("a session", ada.clone()),
        ("a token", ada.with_token().await),
        ("a bot", old.bot("scout").await),
        ("nobody", s.nobody()),
    ];
    drop(old);
    let tool =
        json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "message_list", "arguments": {}}});
    let routes = [
        (Method::GET, format!("/files/{file}/merger.pdf"), String::new()),
        (Method::GET, with_key, String::new()),
        (Method::POST, "/api/v1/files?name=a.txt".into(), "hi".into()),
        (Method::POST, hook, r#"{"text": "built"}"#.into()),
        (Method::POST, "/mcp".into(), tool.to_string()),
        (Method::GET, "/api/v1/events".into(), String::new()),
    ];
    let ask = async |caller: &Client, address: &str, (method, path, body): &(Method, String, String)| {
        let request = caller.request(method.clone(), &format!("/{address}{path}"));
        let request = request.header("accept", "application/json, text/event-stream");
        let res = caller.raw(request.header("content-type", "application/json").body(body.clone())).await;
        let mut headers = res.headers().clone();
        headers.remove("date");
        let number = headers.remove("x-request-id").unwrap().to_str().unwrap().to_string();
        let (status, text) = (res.status().as_u16(), res.text().await.unwrap());
        assert!(!text.contains("\"request\"") || text.contains(&number), "{number}: {text}");
        // The way in has the address that was asked, and that is all that differs, but for the number.
        (status, headers, numberless(&text).replace(&format!("/{address}/"), "/…/"))
    };
    // They are there, for one of them at least.
    for route in &routes[..5] {
        assert_eq!(ask(&callers[1].1, "deleted", route).await.0, 200, "{}", route.1);
    }
    s.owner().call("workspace.delete", json!({"address": "deleted"})).await;
    for (name, caller) in &callers {
        for route in &routes {
            let (mut got, mut none) = (ask(caller, "deleted", route).await, ask(caller, "nowhere", route).await);
            // It is as long as the address.
            let lengths = [&mut got, &mut none].map(|answer| answer.1.remove("content-length"));
            assert_eq!(lengths.iter().filter(|length| length.is_some()).count(), 2, "{}", route.1);
            assert_eq!(got, none, "{} as {name}", route.1);
            assert!(got.0 >= 400 || got.2.contains("\"isError\":true"), "{} as {name}: {got:?}", route.1);
        }
        let streams = [
            caller.at("deleted").events_since(0).await.closed().await,
            caller.at("nowhere").events_since(0).await.closed().await,
        ];
        assert_eq!(streams[0], streams[1], "the stream as {name}");
    }
}

/// A file goes up beside the table, and that is writing all the same. A stream and a download are reading.
#[tokio::test]
async fn a_token_that_reads_brings_no_file() {
    let s = TestServer::start().await;
    let ada = s.member("ada").await;
    let file = ada.upload("merger.pdf", "application/pdf", b"%PDF-1.7").await;
    let reads = ada.with_token_that(May::Read).await;
    let up = |client: &Client| client.request(Method::POST, "/test/api/v1/files?name=a.txt").body("hi");
    let res = reads.raw(up(&reads)).await;
    let (status, body) = (res.status(), res.json::<Value>().await.unwrap());
    assert_eq!((status.as_u16(), &body["error"]["message"]), (403, &json!(key_may_not(&reads))));
    assert_eq!(s.ask("SELECT json(count(*)) FROM files").await, 1);
    assert_eq!(download(&reads, file).await.0, 200);
    reads.events().await;
    let writes = ada.with_token().await;
    assert_eq!(writes.raw(up(&writes)).await.status(), 200);
}

/// What the address of a file says, but for its headers.
async fn download(client: &Client, id: i64) -> (u16, String) {
    let res = client.raw(client.request(Method::GET, &format!("/test/files/{id}/merger.pdf"))).await;
    (res.status().as_u16(), numberless(&res.text().await.unwrap()))
}

/// The same for a direct message: it does not exist for anyone who is not in it, an admin and the owner too.
#[tokio::test]
async fn a_direct_message_leaves_no_trace() {
    let s = TestServer::start().await;
    let (ada, ben) = (s.member("ada").await, s.member("ben").await);
    let outsiders = [s.member("cara").await, s.admin("cleo").await, s.owner(), s.bot("bot").await];
    let mut heard = Vec::new();
    for outsider in &outsiders {
        heard.push(outsider.events().await);
    }
    let id = ada.call("dm.open", json!({"users": ["ben"]})).await["id"].clone();
    let said = ada.call("message.send", json!({"channel": id, "text": "Nobody hears this"})).await["id"].clone();
    ada.call("message.edit", json!({"message_id": said, "text": "Still nobody"})).await;
    ben.call("typing.start", json!({"channel": id})).await;
    ben.call("message.react", json!({"message_id": said, "emoji": "👍"})).await;
    ben.call("channel.mark_read", json!({"channel": id})).await;
    no_trace(&outsiders, heard, std::slice::from_ref(&id), &said, &["\"dm\"", "nobody"]).await;

    // Who asks for the same two people is in what they get, so it is another one.
    for outsider in &outsiders {
        let theirs = outsider.call("dm.open", json!({"users": ["ada", "ben"]})).await;
        assert_ne!(theirs["id"], id);
        assert_eq!(outsider.call("message.list", json!({"channel": theirs["id"]})).await["count"], 0);
    }
}

/// Nothing of a channel shows for these people: not in what they heard, nor at the start, in a list, or for an agent.
/// `names`: what one can call it. `words`: what only those in it know.
async fn no_trace(outsiders: &[Client], heard: Vec<Events>, names: &[Value], said: &Value, words: &[&str]) {
    for (outsider, mut live) in outsiders.iter().zip(heard) {
        assert_eq!(json!(live.up_to_now().await), json!([]));
        let missed = outsider.events_since(0).await.until(|e| e["type"] == "ping").await;
        let boot = outsider.call("client.boot", nothing()).await;
        let list = outsider.call("channel.list", json!({"include_archived": true})).await;
        let mut answers = vec![json!(missed), boot, list];
        // What was said there is not found either, and one cannot look only there.
        let search = async |input: Value| outsider.fails("message.search", input).await;
        let none = search(json!({"query": "nobody", "channel": 999})).await;
        for channel in names {
            assert_eq!(search(json!({"query": "nobody", "channel": channel})).await, none);
        }
        for word in words {
            let found = outsider.call("message.search", json!({"query": word})).await;
            assert_eq!(found["items"], json!([]), "a search finds {word}");
        }
        // Every tool that an agent has: the same words about it as about one that never was.
        let tools = mcp::connect(&outsider.with_token().await).await;
        for op in OPS.iter().filter(|op| op.scope == Scope::Workspace) {
            let ask = async |channel: &Value, message: &Value| {
                let mut input = sample(op.id);
                for (key, about) in [("channel", channel), ("message_id", message)] {
                    if input.get(key).is_some() {
                        input[key] = about.clone();
                    }
                }
                tool(&tools, op.tool, input).await
            };
            let input = sample(op.id);
            if input.get("channel").or(input.get("message_id")).is_some() {
                let none = ask(&json!(999), &json!(999)).await;
                assert_eq!(none["isError"], true, "{none}");
                for channel in names {
                    assert_eq!(ask(channel, said).await, none, "{}", op.id);
                }
            } else if op.kind == Kind::Query {
                answers.push(ask(&Value::Null, &Value::Null).await);
            }
        }
        for text in answers.iter().map(Value::to_string) {
            for word in words {
                assert!(!text.to_lowercase().contains(word), "{word} is in {text}");
            }
        }
    }
}

/// The id of a new token of this person or bot.
async fn token_of(s: &TestServer, user: i64) -> i64 {
    let (hash, now) = (moot_server::auth::hash(&moot_server::auth::secret().unwrap()), s.clock().now());
    let add = move |tx: &store::Transaction, _: &mut store::Out| {
        let may = May::Read;
        let new = NewToken { user_id: user, name: "a test", hash: &hash, may, manage_until: None, created_by: user };
        store::add_token(tx, &new, now)
    };
    s.app.store.write(add).await.unwrap()
}

/// The id of a new invite by this person.
async fn made(by: &Client) -> i64 {
    by.with_session().await.call("invite.create", json!({})).await["invite"]["id"].as_i64().unwrap()
}
