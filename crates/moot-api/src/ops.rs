//! The operation table. HTTP, OpenAPI, MCP, the CLI and the web app's types all come from its rows.

use schemars::generate::SchemaSettings;
use schemars::{Schema, SchemaGenerator};
use serde_json::{Map, Value};

use crate::{
    Account, AccountShown, Boot, Channel, CreateBot, CreateChannel, CreateInvite, CreateToken, CreateWebhook,
    CreateWorkspace, DeleteFile, DeleteWebhook, EditMessage, EventPage, File, Finish, FinishPasskey, Invite,
    InviteShown, JoinInvite, List, ListAccounts, ListChannels, ListEvents, ListMembers, ListMessages, ListTokens,
    ListUsers, MakeSignInLink, MarkRead, Me, Member, Membership, Message, MessagePage, MyWorkspace, NewInvite,
    NewToken, NewWebhook, Nothing, OneChannel, OneFile, OneMember, OneMessage, OneUser, OpenDm, Passkey,
    PickDemoPerson, PushKey, ReactToMessage, RemovePasskey, RenamePasskey, RevokeInvite, RevokeSession, RevokeToken,
    SearchMessages, SendMessage, ServerAccount, ServerInfo, ServerWorkspace, Session, SetNotify, SetPresence, SetRole,
    SetServerAdmin, SetupDone, ShowInvite, SignInLink, Start, StartInvite, StartSetup, SubscribePush, ToProvider,
    Token, UnsubscribePush, UpdateAccount, UpdateChannel, UpdateUser, UpdateWorkspace, UseProvider, UseSignInLink,
    User, Webhook, Workspace,
};

/// The table. Give it the name of a macro; that macro gets every row, those of the server and those of a workspace apart.
///
/// A row: what it does, an example, `noun.verb(what the CLI takes without a flag, in order)`,
/// the kind, who may call it, whether it is an MCP tool, the input and the output. The CLI has the operations of a workspace
/// and `server.info`; the example of any other one is its id and its input.
#[macro_export]
macro_rules! operations {
    ($with:ident) => {
        $with! {
            server {
                /// Version, whether setup is needed, and where one can sign in.
                /// moot server info
                server.info(): Query, Anyone, mcp: true, Nothing => ServerInfo;
                /// What the browser needs to make the first passkey.
                /// setup.start {"token": "6Yx…", "workspace_name": "Harbour Bikes", "workspace_address": "harbour-bikes", "name": "Mia Larsen", "handle": "mia"}
                setup.start(): Edit, Anyone, mcp: false, StartSetup => Start;
                /// Makes the first account with that passkey, and the first workspace, and signs this browser in.
                /// setup.finish {"attempt": "8sK…", "credential": {"id": "…"}, "name": "Safari on Mac"}
                setup.finish(): Edit, Anyone, mcp: false, FinishPasskey => SetupDone;
                /// What the browser needs to use a passkey.
                /// auth.start {}
                auth.start(): Edit, Anyone, mcp: false, Nothing => Start;
                /// Signs this browser in with a passkey.
                /// auth.finish {"attempt": "8sK…", "credential": {"id": "…"}}
                auth.finish(): Edit, Anyone, mcp: false, Finish => Account;
                /// Signs this browser in with a sign-in link, which then no longer works.
                /// auth.use_link {"token": "6Yx…"}
                auth.use_link(): Edit, Anyone, mcp: false, UseSignInLink => Account;
                /// The way to the login provider, to sign this browser in with the account there.
                /// auth.use_provider {"to": "/harbour-bikes/c/7"}
                auth.use_provider(): Edit, Anyone, mcp: false, UseProvider => ToProvider;
                /// Signs this browser in as somebody of the made-up team. Only `moot serve --demo` has it.
                /// auth.demo {"handle": "mia"}
                auth.demo(handle): Edit, Anyone, mcp: false, PickDemoPerson => Account;
                /// Signs this browser out of all workspaces.
                /// auth.logout {}
                auth.logout(): Edit, Account, mcp: false, Nothing => Nothing;
                /// Where you are signed in.
                /// auth.sessions {}
                auth.sessions(): Query, Account, mcp: false, Nothing => List<Session>;
                /// Signs one of your browsers out of all workspaces. A sign-in link of yours stops working too.
                /// auth.revoke_session {"session_id": 12}
                auth.revoke_session(session_id): Destructive, Account, mcp: false, RevokeSession => Nothing;
                /// Who you are, and your workspaces with what is new in each.
                /// account.show {}
                account.show(): Query, Account, mcp: false, Nothing => AccountShown;
                /// Changes your handle, in all your workspaces.
                /// account.update {"handle": "mia"}
                account.update(handle): Edit, Account, mcp: false, UpdateAccount => Account;
                /// Makes a link that signs one browser in, once, within an hour. The one before stops working.
                /// account.sign_in_link {"account_id": 7}
                account.sign_in_link(account_id): Edit, Account, mcp: false, MakeSignInLink => SignInLink;
                /// Everyone with an account on this server, and which workspaces they are in.
                /// account.list {}
                account.list(): Query, ServerAdmin, mcp: false, ListAccounts => List<ServerAccount>;
                /// Makes somebody a server admin, or takes it away. Then every open sign-in link of the server stops working.
                /// account.set_admin {"account_id": 7, "server_admin": true}
                account.set_admin(account_id, server_admin): Edit, ServerAdmin, mcp: false, SetServerAdmin => Account;
                /// What the browser needs to make you one more passkey.
                /// passkey.start {}
                passkey.start(): Edit, Account, mcp: false, Nothing => Start;
                /// Keeps the passkey that the browser made.
                /// passkey.finish {"attempt": "8sK…", "credential": {"id": "…"}, "name": "Safari on Mac"}
                passkey.finish(): Edit, Account, mcp: false, FinishPasskey => Passkey;
                /// Your passkeys.
                /// passkey.list {}
                passkey.list(): Query, Account, mcp: false, Nothing => List<Passkey>;
                /// Gives a passkey another name.
                /// passkey.rename {"passkey_id": 3, "name": "The old laptop"}
                passkey.rename(passkey_id, name): Edit, Account, mcp: false, RenamePasskey => Passkey;
                /// Takes a passkey away, and signs out everywhere but here. One that works here is always left.
                /// passkey.remove {"passkey_id": 3}
                passkey.remove(passkey_id): Destructive, Account, mcp: false, RemovePasskey => Nothing;
                /// The way to the login provider, to connect your account there: then you can sign in with it too.
                /// provider.connect {"to": "/harbour-bikes/settings/account"}
                provider.connect(): Edit, Account, mcp: false, UseProvider => ToProvider;
                /// The way to the login provider, to show that it is you.
                /// provider.again {"to": "/harbour-bikes/settings/account"}
                provider.again(): Edit, Account, mcp: false, UseProvider => ToProvider;
                /// Forgets your account at the login provider, and signs out everywhere but here. A passkey is always left.
                /// provider.disconnect {}
                provider.disconnect(): Destructive, Account, mcp: false, Nothing => Nothing;
                /// Every workspace: its name, its address and how many people are in it.
                /// workspace.list {}
                workspace.list(): Query, ServerAdmin, mcp: false, Nothing => List<ServerWorkspace>;
                /// Makes a workspace, with you as its owner.
                /// workspace.create {"name": "Harbour Bikes", "address": "harbour-bikes"}
                workspace.create(name, address): Edit, ServerAdmin, mcp: false, CreateWorkspace => MyWorkspace;
            }
            workspace {
                /// Who you are, everyone, and your channels, as they are at one moment.
                /// moot client boot
                client.boot(): Query, Member, mcp: true, Nothing => Boot;
                /// What happened after a place, for you to see. Without a place: where to start from.
                /// moot event list --since 812
                event.list(): Query, Member, mcp: true, ListEvents => EventPage;
                /// Gives the workspace another name.
                /// moot workspace update "Harbour Bikes"
                workspace.update(name): Edit, Admin, mcp: true, UpdateWorkspace => Workspace;
                /// Everyone who has or had an account, bots too.
                /// moot user list
                user.list(): Query, Member, mcp: true, ListUsers => List<User>;
                /// One person or bot.
                /// moot user show mia
                user.show(user): Query, Member, mcp: true, OneUser => User;
                /// Changes your name, status, picture or what you hear of. An admin can change a bot, and its handle.
                /// moot user update --status "At the workshop"
                user.update(): Edit, Member, mcp: true, UpdateUser => Me;
                /// Makes somebody an owner, an admin or a member. The last owner stays one.
                /// moot user set-role ben admin
                user.set_role(user, role): Edit, Admin, mcp: false, SetRole => User;
                /// Takes somebody out of this workspace, and cancels every open invite. What they wrote stays.
                /// moot user deactivate ben
                user.deactivate(user): Destructive, Admin, mcp: false, OneUser => User;
                /// Lets somebody who was taken out back in.
                /// moot user reactivate ben
                user.reactivate(user): Edit, Admin, mcp: false, OneUser => User;
                /// Makes a bot: a user for a program, without an account. It is in no channel yet.
                /// moot user create-bot stock-bot "Stock bot"
                user.create_bot(handle, name): Edit, Admin, mcp: false, CreateBot => User;
                /// Makes an access token: a program that has it acts as you, in this workspace. It is told only once.
                /// moot token create laptop
                token.create(name): Edit, Member, mcp: false, CreateToken => NewToken;
                /// Your access tokens, and when each was last used.
                /// moot token list
                token.list(): Query, Member, mcp: false, ListTokens => List<Token>;
                /// Takes an access token away. Whatever uses it stops working at once.
                /// moot token revoke 3
                token.revoke(token_id): Destructive, Member, mcp: false, RevokeToken => Nothing;
                /// Makes a channel, with you in it.
                /// moot channel create plans --topic "What we build next"
                channel.create(name): Edit, Member, mcp: true, CreateChannel => Channel;
                /// Every public channel, and the private ones you are in.
                /// moot channel list
                channel.list(): Query, Member, mcp: true, ListChannels => List<Channel>;
                /// One channel.
                /// moot channel show plans
                channel.show(channel): Query, Member, mcp: true, OneChannel => Channel;
                /// Changes the name of a channel, or its topic.
                /// moot channel update plans --name roadmap
                channel.update(channel): Edit, Member, mcp: true, UpdateChannel => Channel;
                /// Closes a channel: nobody can write in it, and everyone who could read it still can.
                /// moot channel archive plans
                channel.archive(channel): Destructive, Member, mcp: true, OneChannel => Channel;
                /// Opens an archived channel again.
                /// moot channel unarchive plans
                channel.unarchive(channel): Edit, Admin, mcp: true, OneChannel => Channel;
                /// Puts you in a public channel.
                /// moot channel join plans
                channel.join(channel): Edit, Member, mcp: true, OneChannel => Channel;
                /// Takes you out of a channel.
                /// moot channel leave plans
                channel.leave(channel): Edit, Member, mcp: true, OneChannel => Nothing;
                /// Who is in a channel.
                /// moot channel members general
                channel.members(channel): Query, Member, mcp: true, ListMembers => List<Member>;
                /// Puts somebody in a channel that you are in. They can read all of its past.
                /// moot channel add-member plans ben
                channel.add_member(channel, user): Edit, Member, mcp: true, OneMember => Member;
                /// Takes somebody out of a channel. You made it, or you are an admin.
                /// moot channel remove-member plans ben
                channel.remove_member(channel, user): Destructive, Member, mcp: true, OneMember => Nothing;
                /// Marks what is in a channel as read, up to a message. It never goes back.
                /// moot channel mark-read general
                channel.mark_read(channel): Edit, Member, mcp: true, MarkRead => Membership;
                /// Says which messages of a channel you hear of: all, mentions or none.
                /// moot channel set-notify general mentions
                channel.set_notify(channel, notify): Edit, Member, mcp: true, SetNotify => Membership;
                /// The direct message with these people, made if it is new.
                /// moot dm open ben cara
                dm.open(users): Edit, Member, mcp: true, OpenDm => Channel;
                /// Writes a message in a channel that you are in.
                /// moot message send --channel plans "The new rack is in."
                message.send(text): Edit, Member, mcp: true, SendMessage => Message;
                /// The newest messages of a channel, or those around, before or after one of them.
                /// moot message list --channel plans --limit 20
                message.list(): Query, Member, mcp: true, ListMessages => MessagePage;
                /// One message.
                /// moot message show 4210
                message.show(message_id): Query, Member, mcp: true, OneMessage => Message;
                /// Changes the text of a message that you wrote.
                /// moot message edit 4210 "The new rack is in, and it fits."
                message.edit(message_id, text): Edit, Member, mcp: true, EditMessage => Message;
                /// Deletes a message for everyone. You wrote it, or you are an admin.
                /// moot message delete 4210
                message.delete(message_id): Destructive, Member, mcp: true, OneMessage => Nothing;
                /// Adds an emoji to a message, as you. Once it is there nothing changes.
                /// moot message react 4210 🎉
                message.react(message_id, emoji): Edit, Member, mcp: true, ReactToMessage => Message;
                /// Takes your emoji off a message.
                /// moot message unreact 4210 🎉
                message.unreact(message_id, emoji): Edit, Member, mcp: true, ReactToMessage => Message;
                /// Finds messages by their words, the newest first, in every channel that you can read.
                /// moot search messages "bike rack" --channel plans
                search.messages(query): Query, Member, mcp: true, SearchMessages => List<Message>;
                /// One file: its name, its type, its size and where to download it.
                /// moot file show 12
                file.show(file_id): Query, Member, mcp: true, OneFile => File;
                /// Deletes a file for everyone. You uploaded it, or you are an admin. A message that has nothing else goes with it.
                /// moot file delete 12
                file.delete(file_id): Destructive, Member, mcp: true, DeleteFile => Nothing;
                /// Tells the others in a channel that you are writing there, for 5 seconds.
                /// moot typing start general
                typing.start(channel): Edit, Member, mcp: false, OneChannel => Nothing;
                /// Says whether you are there: active or away.
                /// moot presence set away
                presence.set(state): Edit, Member, mcp: false, SetPresence => Nothing;
                /// The public key that a browser subscribes to this workspace's pushes with.
                /// moot push key
                push.key(): Query, Member, mcp: false, Nothing => PushKey;
                /// Sends pushes to this browser, for as long as you are signed in there.
                /// moot push subscribe --endpoint https://fcm.googleapis.com/fcm/send/… --p256dh BNc… --auth tBH…
                push.subscribe(): Edit, Member, mcp: false, SubscribePush => Nothing;
                /// Sends no more pushes to this browser.
                /// moot push unsubscribe --endpoint https://fcm.googleapis.com/fcm/send/…
                push.unsubscribe(): Edit, Member, mcp: false, UnsubscribePush => Nothing;
                /// Makes a link that lets people in.
                /// moot invite create --days 7 --max-uses 10
                invite.create(): Edit, Member, mcp: false, CreateInvite => NewInvite;
                /// The invites that still work: yours, or everyone's when you are an admin.
                /// moot invite list
                invite.list(): Query, Member, mcp: true, Nothing => List<Invite>;
                /// Cancels an invite: nobody can join with it any more.
                /// moot invite revoke 12
                invite.revoke(invite_id): Destructive, Member, mcp: true, RevokeInvite => Nothing;
                /// What an invite link is for.
                /// moot invite show --token 6Yx…
                invite.show(): Query, Anyone, mcp: false, ShowInvite => InviteShown;
                /// What the browser needs to make a passkey for a new account.
                /// moot invite start --token 6Yx… --handle ben --name "Ben Okafor"
                invite.start(): Edit, Anyone, mcp: false, StartInvite => Start;
                /// Makes the account with that passkey, puts it in the workspace, and signs this browser in to it.
                /// moot invite finish --attempt 8sK… --credential {}
                invite.finish(): Edit, Anyone, mcp: false, FinishPasskey => Account;
                /// The way to the login provider, to make a new account with the one there.
                /// moot invite use-provider --token 6Yx… --handle ben --name "Ben Okafor"
                invite.use_provider(): Edit, Anyone, mcp: false, StartInvite => ToProvider;
                /// Puts you in the workspace with the account that you have.
                /// moot invite join --token 6Yx…
                invite.join(): Edit, Account, mcp: false, JoinInvite => User;
                /// Makes an address where another tool posts into a channel, or sends the events of the workspace to one. Its secret is told only once.
                /// moot webhook create incoming --name Deploys --channel deploys
                webhook.create(kind): Edit, Admin, mcp: false, CreateWebhook => NewWebhook;
                /// The webhooks, without their secrets.
                /// moot webhook list
                webhook.list(): Query, Admin, mcp: false, Nothing => List<Webhook>;
                /// Deletes a webhook. It stops at once, and what an incoming one wrote stays.
                /// moot webhook delete 3
                webhook.delete(webhook_id): Destructive, Admin, mcp: false, DeleteWebhook => Nothing;
            }
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Query,
    Edit,
    Destructive,
}

/// Where an operation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// `/api/v1/<id>`: about accounts, for a browser with its session. A token is nobody there.
    Server,
    /// `/<workspace>/api/v1/<id>`
    Workspace,
}

/// Who may call it. The handler adds the checks on the thing itself: the channel, the author.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    /// Also without signing in.
    Anyone,
    /// Everyone who has an account and a session.
    Account,
    /// Whoever runs the server.
    ServerAdmin,
    /// Everyone in the workspace, bots too.
    Member,
    /// An owner or an admin of the workspace.
    Admin,
}

pub struct Op {
    /// `message.send`
    pub id: &'static str,
    /// `message_send`
    pub tool: &'static str,
    summary: &'static str,
    example: &'static str,
    /// Input fields that the CLI takes without a flag, in order.
    pub positional: &'static [&'static str],
    pub kind: Kind,
    pub scope: Scope,
    pub who: Who,
    pub mcp: bool,
    pub(crate) input: fn(&mut SchemaGenerator) -> Schema,
    pub(crate) output: fn(&mut SchemaGenerator) -> Schema,
}

impl Op {
    /// Whether the command line has it. The rest of the server's needs a browser's session.
    pub fn cli(&self) -> bool {
        self.scope == Scope::Workspace || self.id == "server.info"
    }

    // A doc comment reaches the macro with the space after `///`.
    pub fn summary(&self) -> &'static str {
        self.summary.trim()
    }

    /// How to run it on a command line, or what to send when it is not there.
    pub fn example(&self) -> &'static str {
        self.example.trim()
    }

    /// The input as one JSON Schema object without references: what MCP and the CLI read.
    pub fn input_schema(&self) -> Map<String, Value> {
        let settings = SchemaSettings::draft2020_12().with(|s| {
            s.inline_subschemas = true;
            s.meta_schema = None;
        });
        let mut schema = (self.input)(&mut settings.into_generator());
        std::mem::take(schema.ensure_object())
    }
}

macro_rules! scope {
    (server) => {
        Scope::Server
    };
    (workspace) => {
        Scope::Workspace
    };
}

macro_rules! table {
    ($($scope:ident {$(
        #[doc = $summary:literal]
        #[doc = $example:literal]
        $noun:ident . $verb:ident ($($positional:ident),*): $kind:ident, $who:ident, mcp: $mcp:literal, $in:ty => $out:ty;
    )*})*) => {
        /// Every operation, in the order of the table.
        pub static OPS: &[Op] = &[$($(Op {
            id: concat!(stringify!($noun), ".", stringify!($verb)),
            tool: concat!(stringify!($noun), "_", stringify!($verb)),
            summary: $summary,
            example: $example,
            scope: scope!($scope),
            positional: &[$(stringify!($positional)),*],
            kind: Kind::$kind,
            who: Who::$who,
            mcp: $mcp,
            input: |g| g.subschema_for::<$in>(),
            output: |g| g.subschema_for::<$out>(),
        }),*),*];
    };
}
operations!(table);

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn rows_are_sound() {
        let mut ids = HashSet::new();
        for op in OPS {
            let id = op.id;
            assert!(ids.insert(id), "{id} is in the table twice");
            assert!(op.summary().ends_with('.'), "{id}: the first line says what it does, in a sentence");
            let command = format!("moot {}", id.replace('.', " ").replace('_', "-"));
            let command = if op.cli() { command } else { format!("{id} {{") };
            assert!(op.example().starts_with(&command), "{id}: the example starts with `{command}`");

            // A workspace knows users, and the server accounts. Only whoever joins is not a user there yet.
            let of_the_server = matches!(op.who, Who::Account | Who::ServerAdmin) && id != "invite.join";
            assert!(op.who == Who::Anyone || of_the_server == (op.scope == Scope::Server), "{id}: {:?}", op.who);

            let input = op.input_schema();
            assert_eq!(input["type"], "object", "{id}: the input is an object");
            assert_eq!(input["additionalProperties"], false, "{id}: the input needs #[serde(deny_unknown_fields)]");
            for name in op.positional {
                assert!(input["properties"].get(name).is_some(), "{id}: the input has no field {name}");
            }
        }
    }
}
