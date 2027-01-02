//! The operation table. HTTP, OpenAPI, MCP, the CLI and the web app's types all come from its rows. Beside it the steps: what a page
//! of moot and the browser say to each other on the way.

use schemars::generate::SchemaSettings;
use schemars::{Schema, SchemaGenerator};
use serde_json::{Map, Value};

use crate::limits::{Limit, limit_of};
use crate::{
    Account, AccountShown, AccountToken, Action, AllowDone, AllowShown, AnswerAllow, ArchiveChannel, AskProvider, Boot,
    Channel, CreateAccountToken, CreateBot, CreateChannel, CreateInvite, CreatePasskey, CreateToken, CreateWebhook,
    CreateWorkspace, DeactivateUser, DeleteFile, DeleteMessage, DeletePasskey, DeleteWebhook, DeleteWorkspace, Done,
    DownloadFile, EditMessage, ErrorCode, EventPage, File, FileDownload, FileUpload, Finish, FinishPasskey, Invite,
    InviteLink, InviteShown, KeepPasskey, KeepPush, LeaveChannel, List, ListAccounts, ListActions, ListChannels,
    ListEvents, ListMembers, ListMessages, ListProblems, ListTokens, ListUsers, LogLevels, MakeSignInLink, MarkRead,
    Me, Member, Membership, Message, MessagePage, MyWorkspace, NewAccountToken, NewInvite, NewToken, NewWebhook,
    Nothing, OneChannel, OneChat, OneFile, OneMember, OneMessage, OneUser, OnlyQuestion, OpenDm, Passkey,
    PickDemoPerson, Problem, PushKey, ReactToMessage, ReportFailure, RestoreWorkspace, RevokeAccountToken,
    RevokeInvite, RevokeSession, RevokeToken, SearchMessages, SendMessage, ServerAccount, ServerCheck, ServerInfo,
    ServerWorkspace, Session, SetLog, SetNotify, SetPresence, SetRole, SetServerAdmin, SetupDone, ShowAllow,
    SignInLink, Start, StartInvite, StartSetup, ToProvider, Token, UnsubscribePush, UpdateAccount, UpdateChannel,
    UpdatePasskey, UpdateUser, UpdateWorkspace, UploadFile, UseProvider, UseSignInLink, User, Webhook, Workspace,
};

/// The table. Give it the name of a macro; that macro gets every row, those of the server and those of a workspace apart.
///
/// A row: a line that says what it does, from its first word, a verb; a line with what else one has to know, when there is something;
/// a line for each example, with `$` before it; one for each error of its own, `! <code>: <a command that causes it>`; and then
/// `noun.verb(what the CLI takes without a flag, in order)`, the kind, who may call it, what a token needs for it, what a second call does,
/// the input and the output, and for what belongs in Who did what, `noted` or `noted_for_others`. A test runs these commands on the demo. Contract.md, section 1, has the rules for the texts and what the
/// words mean.
#[macro_export]
macro_rules! operations {
    ($with:ident) => {
        $with! {
            server {
                /// List every workspace on the server
                /// Only server admins can. You see names, addresses and how many people there are, not what is in them. One that was deleted stays in the list until it is gone.
                /// $ moot workspace list
                workspace.list(): Query, ServerAdmin, manage, same, Nothing => List<ServerWorkspace>;
                /// Create a workspace, with you as its owner
                /// Only server admins can. To write in it from a terminal, create an access token there first: that of the server opens no workspace.
                /// $ moot workspace create "Beta Testers" beta-testers
                /// ! conflict: moot workspace create "Stroopwafel Software" stroopwafel
                workspace.create(name, address): Edit, ServerAdmin, manage, refused, CreateWorkspace => ServerWorkspace, noted;
                /// Delete a workspace, with everything in it
                /// Only server admins can. It closes for everyone at once, and its people see that you did it. For 14 days it can be restored, and after that nobody can bring it back.
                /// $ moot workspace delete canal-rowing
                /// ! not_found: moot workspace delete nowhere
                workspace.delete(address): Destructive, ServerAdmin, passkey, same, DeleteWorkspace => ServerWorkspace, noted;
                /// Bring a deleted workspace back
                /// Only server admins can, within 14 days. Its people, messages, files and tokens are there again.
                /// $ moot workspace restore canal-rowing
                /// ! not_found: moot workspace restore nowhere
                /// ! conflict
                workspace.restore(address): Edit, ServerAdmin, manage, same, RestoreWorkspace => ServerWorkspace, noted;
                /// Show which workspace an invite link is for
                /// $ moot invite show "https://chat.example.com/stroopwafel/invite#not-a-real-invite"
                /// ! not_found: moot invite show https://chat.example.com/stroopwafel/invite#nobody-made-this
                /// ! gone
                invite.show(url): Query, Anyone, read, same, InviteLink => InviteShown;
                /// Join a workspace with an invite link
                /// You join with the account that you have. Without one, open the link in the browser and make it there.
                /// $ moot invite join "https://chat.example.com/stroopwafel/invite#not-a-real-invite"
                /// ! not_found: moot invite join https://chat.example.com/stroopwafel/invite#nobody-made-this
                /// ! gone
                /// ! forbidden
                invite.join(url): Edit, Account, manage, same, InviteLink => MyWorkspace;
                /// List everyone with an account on the server
                /// Only server admins can.
                /// $ moot account list
                account.list(): Query, ServerAdmin, manage, same, ListAccounts => List<ServerAccount>;
                /// Show who you are, and your workspaces
                /// It says what is new in each, and which one was deleted.
                /// $ moot account show
                account.show(): Query, Account, read, same, Nothing => AccountShown;
                /// Change your handle, in all your workspaces
                /// For 30 days nobody else can take the old one, and you can take it back.
                /// $ moot account update --handle sanne-de-vries
                /// ! conflict: moot account update --handle daan
                account.update(): Edit, Account, write, same, UpdateAccount => Account;
                /// Create a link that signs one browser in, once
                /// It works for an hour, or for 10 minutes when a program asked for it. The one before stops working. A server admin can create one for anybody.
                /// $ moot account sign-in-link daan
                /// ! not_found: moot account sign-in-link nobody
                /// ! forbidden
                account.sign_in_link(account): Edit, Account, passkey, another, MakeSignInLink => SignInLink, noted_for_others;
                /// Make somebody a server admin, or take that away
                /// Only server admins can. One creates and deletes workspaces, and creates sign-in links, with which one can sign in as anybody. The last one stays one. Their tokens that may manage can only write from then on. Taking it away also ends every open sign-in link of the server.
                /// $ moot account set-admin daan yes
                /// ! not_found: moot account set-admin nobody yes
                /// ! conflict: moot account set-admin sanne no
                account.set_admin(account, server_admin): Edit, ServerAdmin, passkey, same, SetServerAdmin => Account, noted;
                /// List your access tokens of the server
                /// It says when each was last used, and never shows the token itself.
                /// $ moot account list-tokens
                account.list_tokens(): Query, Account, read, same, Nothing => List<AccountToken>;
                /// Create an access token of the server
                /// A program that has it acts as you at the server, as far as you choose with may. It opens no workspace. It is shown only once. It ends when nobody uses it for 90 days.
                /// $ moot account create-token laptop --may manage
                /// ! conflict
                account.create_token(name): Edit, Account, passkey, another, CreateAccountToken => NewAccountToken;
                /// Revoke an access token of the server
                /// Whatever uses it stops working at once.
                /// $ moot account revoke-token 2
                /// ! not_found: moot account revoke-token 99
                account.revoke_token(token_id): Destructive, Account, manage, refused, RevokeAccountToken => Done;
                /// List the browsers where you are signed in
                /// The one that was used last comes first.
                /// $ moot auth list-sessions
                auth.list_sessions(): Query, Account, read, same, Nothing => List<Session>;
                /// Sign one of your browsers out
                /// It is then signed out of all workspaces. An open sign-in link of yours stops working too.
                /// $ moot auth revoke-session 3
                /// ! not_found: moot auth revoke-session 99
                auth.revoke_session(session_id): Destructive, Account, passkey, refused, RevokeSession => Done;
                /// End what you are signed in with here
                /// A browser is then signed out of all workspaces. A token of the server ends, and those of your workspaces go on working.
                /// $ moot auth logout
                auth.logout(): Edit, Account, read, refused, Nothing => Done;
                /// List your passkeys
                /// The one that was used last comes first.
                /// $ moot passkey list
                passkey.list(): Query, Account, read, same, Nothing => List<Passkey>;
                /// Make one more passkey
                /// $ moot passkey create
                /// ! conflict
                passkey.create(): Edit, Account, browser, another, CreatePasskey => Passkey;
                /// Change the name of a passkey
                /// $ moot passkey update 2 --name "Old iPhone"
                /// ! not_found: moot passkey update 99 --name "Old iPhone"
                passkey.update(passkey_id): Edit, Account, write, same, UpdatePasskey => Passkey;
                /// Delete a passkey, and sign out everywhere else
                /// One that works at the address where you say yes always stays. Your access tokens of the server end, also the one that asked. Those of your workspaces go on working.
                /// $ moot passkey delete 2
                /// ! not_found: moot passkey delete 99
                /// ! conflict: moot passkey delete 1
                passkey.delete(passkey_id): Destructive, Account, passkey, refused, DeletePasskey => Done;
                /// Connect your account with the login provider
                /// Then you can sign in with it too.
                /// $ moot provider connect
                /// ! not_found
                /// ! conflict
                provider.connect(): Edit, Account, browser, same, OnlyQuestion => Done;
                /// Forget your account at the login provider
                /// It signs you out everywhere else, and ends your access tokens of the server, also the one that asked. You need a passkey first.
                /// $ moot provider disconnect
                /// ! not_found
                /// ! conflict
                provider.disconnect(): Destructive, Account, passkey, same, OnlyQuestion => Done;
                /// Show how the server is
                /// Only server admins can. See what takes up disk space, what is slow and what is wrong now. The report has ids and no names, so you can paste it into a bug report.
                /// $ moot server check
                server.check(): Query, ServerAdmin, manage, same, Nothing => ServerCheck;
                /// List the last warnings and errors
                /// Only server admins can. See what went wrong since moot started, newest first, with a count for repeats. Give the number shown under an error to find what happened.
                /// $ moot server list-problems --request 7k2m9xqd
                server.list_problems(): Query, ServerAdmin, manage, same, ListProblems => List<Problem>;
                /// Log more for a while
                /// Only server admins can. You can only raise a log level or shorten the time that counts as slow. It goes back after at most a day, on restart or when you give no arguments. With http=debug the log says what is asked and when, and not by whom. No level shows what people write.
                /// $ moot server set-log push=debug --slow 200ms --for 30m
                server.set_log(log): Edit, ServerAdmin, manage, another, SetLog => LogLevels, noted;
                /// List what was done to the server
                /// Only server admins can. The last year, newest first. Give a user to see only what they did.
                /// $ moot server list-actions
                /// ! not_found: moot server list-actions --user nobody
                server.list_actions(): Query, ServerAdmin, manage, same, ListActions => List<Action>;
                /// Show the version of a server, and whether it is set up
                /// $ moot server info --server https://chat.example.com
                server.info(): Query, Anyone, read, same, Nothing => ServerInfo;
            }
            workspace {
                /// List what admins did in this workspace
                /// Only admins can. The last year, newest first. Give a user to see only what they did.
                /// $ moot workspace list-actions --user daan
                /// ! not_found: moot workspace list-actions --user nobody
                workspace.list_actions(): Query, Admin, manage, same, ListActions => List<Action>;
                /// List the messages of a channel, or of one thread
                /// It gives the newest ones, the oldest of them first. This marks nothing as read. Use at most one of before, after and around.
                /// $ moot message list website --limit 20
                /// $ moot message list website --thread 562
                /// ! not_found: moot message list nowhere
                message.list(channel): Query, Member, read, same, ListMessages => MessagePage;
                /// Find messages by their words
                /// It looks in every channel that you can read, and gives the newest first. A message has to have all the words. A word also finds longer ones that start with it: invo finds invoices.
                /// $ moot message search pdf export --channel general
                /// $ moot message search export --author daan --from 7d
                /// ! not_found: moot message search export --channel nowhere
                message.search(query): Query, Member, read, same, SearchMessages => List<Message>;
                /// Show one message
                /// $ moot message show 562
                /// ! not_found: moot message show 99999
                message.show(message_id): Query, Member, read, same, OneMessage => Message;
                /// Send a message to a channel or a person
                /// You have to be in the channel. To answer a message, name it with thread. Give each message a nonce of its own, and the same one again when you try again: then nothing is sent twice.
                /// $ moot message send website "Version 2.4 is live."
                /// $ moot message send website "The price page tells it too." --thread 562
                /// $ moot message send website "The plan for May." --files plan.pdf
                /// $ git log -1 | moot message send @daan -
                /// ! not_found: moot message send nowhere "Hello"
                /// ! forbidden: moot message send design "Hello"
                /// ! conflict: moot message send hackathon-2025 "Hello"
                message.send(channel, text): Edit, Member, write, another, SendMessage => Message;
                /// Change the text of a message that you wrote
                /// It then says that it was edited, and the old text is not kept. Nobody hears of it again.
                /// $ moot message edit 562 "Version 2.4 is live, with the new export."
                /// ! not_found: moot message edit 99999 "Hello"
                /// ! forbidden: moot message edit 396 "Hello"
                /// ! conflict: moot message edit 19 "Hello"
                message.edit(message_id, text): Overwrite, Member, write, same, EditMessage => Message;
                /// Add an emoji to a message
                /// If you added it before, nothing changes.
                /// $ moot message react 562 🎉
                /// ! not_found: moot message react 99999 🎉
                /// ! forbidden: moot message react 396 🎉
                /// ! conflict: moot message react 19 🎉
                message.react(message_id, emoji): Edit, Member, write, same, ReactToMessage => Message;
                /// Take your emoji off a message
                /// $ moot message unreact 562 🎉
                /// ! not_found: moot message unreact 99999 🎉
                /// ! forbidden: moot message unreact 396 🎉
                /// ! conflict: moot message unreact 19 🎉
                message.unreact(message_id, emoji): Edit, Member, write, same, ReactToMessage => Message;
                /// Delete a message for everyone
                /// Only who wrote it and admins can. Its files go too, and nobody can bring it back.
                /// $ moot message delete 562
                /// ! not_found: moot message delete 99999
                /// ! forbidden
                message.delete(message_id): Destructive, Member, write, refused, DeleteMessage => Done, noted_for_others;
                /// List the channels and direct messages that you can open
                /// These are every public channel, the private ones that you are in, and your direct messages.
                /// $ moot channel list
                channel.list(): Query, Member, read, same, ListChannels => List<Channel>;
                /// Show one channel
                /// $ moot channel show website
                /// ! not_found: moot channel show nowhere
                channel.show(channel): Query, Member, read, same, OneChat => Channel;
                /// Create a channel, with you in it
                /// $ moot channel create plans --topic "What we build next"
                /// $ moot channel create contracts --kind private
                /// ! conflict: moot channel create website
                channel.create(name): Edit, Member, write, refused, CreateChannel => Channel;
                /// Change the name or the topic of a channel
                /// You have to be in it. What you leave out stays as it is.
                /// $ moot channel update plans --name roadmap
                /// ! not_found: moot channel update nowhere --name somewhere
                /// ! forbidden: moot channel update design --topic "Icons only"
                /// ! conflict: moot channel update ideas --name website
                channel.update(channel): Edit, Member, write, same, UpdateChannel => Channel;
                /// Join a public channel
                /// $ moot channel join design
                /// ! not_found: moot channel join nowhere
                /// ! conflict: moot channel join hackathon-2025
                channel.join(channel): Edit, Member, write, same, OneChannel => Channel;
                /// Leave a channel
                /// You cannot come back to a private one by yourself, so that one asks for sure. When you are the last one in it, nobody can ever read it again.
                /// $ moot channel leave design
                /// $ moot channel leave money
                /// ! not_found: moot channel leave nowhere
                /// ! conflict: moot channel leave general
                channel.leave(channel): Destructive, Member, write, same, LeaveChannel => Done;
                /// List who is in a channel
                /// $ moot channel list-members website
                /// ! not_found: moot channel list-members nowhere
                channel.list_members(channel): Query, Member, read, same, ListMembers => List<Member>;
                /// Add somebody to a channel that you are in
                /// They can then read all of its past. A private one asks for sure, and needs a token that may manage.
                /// $ moot channel add-member website aiko
                /// $ moot channel add-member contracts priya
                /// ! not_found: moot channel add-member nowhere aiko
                /// ! forbidden: moot channel add-member design daan
                /// ! conflict: moot channel add-member hackathon-2025 aiko
                channel.add_member(channel, user): Destructive, Member, write, same, OneMember => Member;
                /// Take somebody out of a channel
                /// Only who created the channel and admins can.
                /// $ moot channel remove-member website aiko
                /// ! not_found: moot channel remove-member nowhere aiko
                /// ! forbidden
                /// ! conflict: moot channel remove-member general aiko
                channel.remove_member(channel, user): Destructive, Member, write, same, OneMember => Done, noted;
                /// Mark a channel as read
                /// Up to the newest message, or up to the one that you name. It never goes back.
                /// $ moot channel mark-read website
                /// ! not_found: moot channel mark-read nowhere
                /// ! forbidden: moot channel mark-read design
                channel.mark_read(channel): Edit, Member, write, same, MarkRead => Membership;
                /// Choose what you hear of a channel
                /// all: every message. mentions: only what is for you. none: nothing. default: the level that you have for all channels.
                /// $ moot channel set-notify website mentions
                /// ! not_found: moot channel set-notify nowhere none
                /// ! forbidden: moot channel set-notify design none
                channel.set_notify(channel, notify): Edit, Member, write, same, SetNotify => Membership;
                /// Archive a channel
                /// Nobody can write in it any more. Everyone who could read it still can. Only who created it and admins can do this.
                /// $ moot channel archive ideas
                /// ! not_found: moot channel archive nowhere
                /// ! forbidden
                /// ! conflict: moot channel archive general
                channel.archive(channel): Destructive, Member, write, same, ArchiveChannel => Channel, noted;
                /// Open an archived channel again
                /// Only admins can.
                /// $ moot channel unarchive ideas
                /// ! not_found: moot channel unarchive nowhere
                channel.unarchive(channel): Edit, Admin, manage, same, OneChannel => Channel, noted;
                /// Open a direct message with one or more people
                /// The same people always share the same one. It is created when it is new.
                /// $ moot dm open daan priya
                /// $ moot dm open sanne
                /// ! not_found: moot dm open nobody
                /// ! conflict: moot dm open noor daan
                dm.open(users): Edit, Member, write, same, OpenDm => Channel;
                /// Show the name, type, size and address of a file
                /// To get the file itself, download it.
                /// $ moot file show 12
                /// ! not_found: moot file show 99
                file.show(file_id): Query, Member, read, same, OneFile => File;
                /// Upload a file, to send it with a message
                /// You can have up to 1 GB of unsent files per workspace. Each copy counts. Avatars do not count.
                /// To make room, send or delete unsent files or wait for them to expire after 24 hours.
                /// A small file can be in the call itself. Else the answer has an address: POST the bytes of the file there, once, within 10 minutes.
                /// $ moot file upload plan.pdf
                file.upload(name): Edit, Member, write, another, UploadFile => FileUpload;
                /// Get a file
                /// The answer has an address that gives the file, for 10 minutes. The id of a file stands with it in its message.
                /// $ moot file download 12 plan.pdf
                /// $ moot file download 12 plans/new.pdf
                /// ! not_found: moot file download 99 plan.pdf
                file.download(file_id): Query, Member, read, same, DownloadFile => FileDownload;
                /// Delete a file for everyone
                /// Only who uploaded it and admins can. A message with nothing else in it goes too, and nobody can bring it back.
                /// $ moot file delete 12
                /// ! not_found: moot file delete 99
                /// ! forbidden
                /// ! conflict: moot file delete 12 --only-unsent
                file.delete(file_id): Destructive, Member, write, refused, DeleteFile => Done, noted_for_others;
                /// List the people and bots of the workspace
                /// Those who were taken out are in the list too, with the time.
                /// $ moot user list
                user.list(): Query, Member, read, same, ListUsers => List<User>;
                /// Show one person or bot
                /// $ moot user show daan
                /// ! not_found: moot user show nobody
                user.show(user): Query, Member, read, same, OneUser => User;
                /// Create a bot: a user for a program
                /// Only admins can. It is in no channel yet, and it needs a token to sign in.
                /// $ moot user create-bot report-bot "Report bot"
                /// $ moot token create server --user report-bot
                /// ! conflict: moot user create-bot daan "Daan’s bot"
                user.create_bot(handle, name): Edit, Admin, manage, refused, CreateBot => User, noted;
                /// Change your name, status, picture or notifications
                /// What you leave out stays as it is. An admin can also change a bot.
                /// $ moot user update --status "In the office"
                /// $ moot user update --user report-bot --name "Reports"
                /// ! not_found: moot user update --user nobody --name "Nobody"
                /// ! forbidden: moot user update --user daan --name "Daan"
                /// ! conflict: moot user update --user deploys-bot --handle daan
                user.update(): Edit, Member, write, same, UpdateUser => Me, noted_for_others;
                /// Change somebody’s role
                /// An owner, an admin or a member. Only admins can, and only an owner can make another owner. The last owner stays one. Their tokens that may manage can only write from then on. Whoever becomes a member also loses the tokens that they made for bots, for good, and their webhooks stop.
                /// $ moot user set-role priya admin
                /// ! not_found: moot user set-role nobody admin
                /// ! forbidden
                /// ! conflict: moot user set-role sanne member
                user.set_role(user, role): Edit, Admin, passkey, same, SetRole => User, noted;
                /// Take somebody out of the workspace
                /// Only admins can. What they wrote stays. Their tokens stop working, also those that they made for bots, and so do their webhooks and every open invite. A server admin stays one, and can still get in with a sign-in link: take that away first.
                /// $ moot user deactivate priya
                /// ! not_found: moot user deactivate nobody
                /// ! forbidden
                /// ! conflict: moot user deactivate sanne
                user.deactivate(user): Destructive, Admin, manage, same, DeactivateUser => User, noted;
                /// Let somebody back in who was taken out
                /// Only admins can. They come back as a member, whatever they were before, and their old tokens do not come back.
                /// $ moot user reactivate priya
                /// ! not_found: moot user reactivate nobody
                /// ! forbidden
                user.reactivate(user): Edit, Admin, manage, same, OneUser => User, noted;
                /// List the invites that still work
                /// You see your own. An admin sees those of everyone. The newest comes first.
                /// $ moot invite list
                invite.list(): Query, Member, read, same, Nothing => List<Invite>;
                /// Create a link that lets people in
                /// It is shown only once. Whoever has it can join, and read every public channel.
                /// $ moot invite create
                /// $ moot invite create --days 1 --max-uses 1
                /// ! conflict
                invite.create(): Edit, Member, passkey, another, CreateInvite => NewInvite, noted;
                /// Revoke an invite, so that nobody can join with it
                /// You can revoke your own. An admin can revoke any.
                /// $ moot invite revoke 2
                /// ! not_found: moot invite revoke 99
                invite.revoke(invite_id): Destructive, Member, manage, same, RevokeInvite => Done, noted;
                /// Change the name of the workspace
                /// Only admins of the workspace can. The address stays.
                /// $ moot workspace update --name "Stroopwafel Apps"
                workspace.update(): Edit, Admin, manage, same, UpdateWorkspace => Workspace, noted;
                /// List your access tokens
                /// It says when each was last used, and never shows the token itself.
                /// $ moot token list
                /// ! not_found: moot token list --user nobody
                /// ! forbidden: moot token list --user daan
                token.list(): Query, Member, read, same, ListTokens => List<Token>;
                /// Create an access token
                /// A program that has it acts as you in this workspace, as far as you choose with may. A bot’s can read or write. It is shown only once. Yours ends when nobody uses it for 90 days.
                /// $ moot token create laptop
                /// $ moot token create clean-up --may manage --manage-days 1
                /// $ moot token create daily-report --may read
                /// ! not_found: moot token create laptop --user nobody
                /// ! forbidden: moot token create laptop --user daan
                /// ! conflict
                token.create(name): Edit, Member, passkey, another, CreateToken => NewToken, noted_for_others;
                /// Revoke an access token
                /// Whatever uses it stops working at once.
                /// $ moot token revoke 3
                /// ! not_found: moot token revoke 99
                token.revoke(token_id): Destructive, Member, manage, refused, RevokeToken => Done, noted_for_others;
                /// List the webhooks
                /// See what arrived, what failed and how many events wait. Only admins can. Secrets are not shown, and of an address only the host.
                /// $ moot webhook list
                webhook.list(): Query, Admin, manage, same, Nothing => List<Webhook>;
                /// Create a webhook
                /// Only admins can. incoming: another tool posts into a channel. outgoing: moot sends what happens in public channels to an address. The secret is shown only once. One that no server admin made goes to public addresses only.
                /// $ moot webhook create incoming --name Deploys --channel deploys
                /// $ moot webhook create outgoing --url https://status.example.com/moot
                /// ! not_found: moot webhook create incoming --name Deploys --channel nowhere
                /// ! forbidden: moot webhook create incoming --name Deploys --channel design
                /// ! conflict: moot webhook create incoming --name Deploys --channel hackathon-2025
                webhook.create(kind): Edit, Admin, passkey, another, CreateWebhook => NewWebhook, noted;
                /// Delete a webhook
                /// Only admins can. It stops at once. What it wrote stays.
                /// $ moot webhook delete 3
                /// ! not_found: moot webhook delete 99
                webhook.delete(webhook_id): Destructive, Admin, manage, refused, DeleteWebhook => Done, noted;
                /// Show who you are, everyone, and your channels, at one moment
                /// A program calls this first. The seq in it is where the events go on.
                /// $ moot client boot --json
                client.boot(): Query, Member, read, same, Nothing => Boot;
                /// List what happened since an earlier answer
                /// For programs that cannot stay connected. Without since there are no events, only the seq to start from.
                /// $ moot event list
                /// $ moot event list --since 715
                event.list(): Query, Member, read, same, ListEvents => EventPage;
                /// Tell a channel that you are writing, for 5 seconds
                /// A bot can use it while it works on an answer.
                /// $ moot typing start website
                /// ! not_found: moot typing start nowhere
                /// ! forbidden: moot typing start design
                /// ! conflict: moot typing start hackathon-2025
                typing.start(channel): Edit, Member, write, same, OneChat => Done;
                /// Send notifications to a browser
                /// They come for as long as you are signed in there.
                /// $ moot push subscribe
                push.subscribe(): Edit, Member, browser, same, OnlyQuestion => Done;
                /// Send no more notifications to your browsers
                /// Without an address it is for all of them: each stays off until you turn them on there.
                /// $ moot push unsubscribe
                push.unsubscribe(): Edit, Member, write, same, UnsubscribePush => Done;
            }
        }
    };
}

/// What a page of moot and the browser say to each other on the way, and nobody could want by itself. HTTP only. The list is closed.
///
/// A step: what it does, `noun.verb`, who may call it, the input and the output, and what it is of: an operation, or a page.
#[macro_export]
macro_rules! steps {
    ($with:ident) => {
        $with! {
            server {
                /// Tell this server what broke in the web app
                client.report: Account, ReportFailure => Done, of "/";
                /// Give the browser what it needs to make the first passkey
                setup.start: Anyone, StartSetup => Start, of "/setup";
                /// Make the first account and workspace, and sign this browser in
                setup.finish: Anyone, FinishPasskey => SetupDone, of "/setup";
                /// Give the browser what it needs to use a passkey
                auth.start: Anyone, Nothing => Start, of "/login";
                /// Sign this browser in with a passkey
                auth.finish: Anyone, Finish => Account, of "/login";
                /// Sign this browser in with a sign-in link, which then ends
                auth.use_link: Anyone, UseSignInLink => Account, of "/link";
                /// Give the way to the login provider, to sign this browser in
                auth.use_provider: Anyone, UseProvider => ToProvider, of "/login";
                /// Sign this browser in as somebody of the made-up team
                auth.demo: Anyone, PickDemoPerson => Account, of "/login";
                /// Show what a program asks for, to whom it asks
                allow.show: Account, ShowAllow => AllowShown, of "/account/allow";
                /// Say yes or no to what a program asks for. A yes does it
                allow.answer: Account, AnswerAllow => AllowDone, of "/account/allow";
                /// Give the browser what it needs to make one more passkey
                passkey.start: Account, Nothing => Start, of "passkey.create";
                /// Keep the passkey that the browser made
                passkey.finish: Account, KeepPasskey => Passkey, of "passkey.create";
                /// Give the way to the login provider, to connect the account
                provider.start: Account, AskProvider => ToProvider, of "provider.connect";
                /// Give the way to the login provider, to show that it is you
                provider.again: Account, AskProvider => ToProvider, of "provider.connect";
            }
            workspace {
                /// Give the browser what it needs to make a new account
                invite.start: Anyone, StartInvite => Start, of "invite.join";
                /// Make the account, put it in the workspace, and sign it in
                invite.finish: Anyone, FinishPasskey => Account, of "invite.join";
                /// Give the way to the login provider, to make a new account
                invite.use_provider: Anyone, StartInvite => ToProvider, of "invite.join";
                /// Give the key that a browser subscribes with
                push.key: Member, Nothing => PushKey, of "push.subscribe";
                /// Keep what the browser subscribed with
                push.keep: Member, KeepPush => Done, of "push.subscribe";
                /// Say whether somebody is at this page
                presence.set: Member, SetPresence => Done, of "/";
            }
        }
    };
}

/// What an operation does to what is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Query,
    Edit,
    /// An edit, and nobody keeps what was there.
    Overwrite,
    Destructive,
}

/// Where an operation is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// `/api/v1/<id>`: about accounts, for a browser with its session and for a token of the server. One of a workspace is nobody there.
    Server,
    /// `/<workspace>/api/v1/<id>`
    Workspace,
}

/// Who may call it. The handler adds the checks on the thing itself: the channel, the author.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    /// Also without signing in.
    Anyone,
    /// Everyone who has an account.
    Account,
    /// Whoever runs the server.
    ServerAdmin,
    /// Everyone in the workspace, bots too.
    Member,
    /// An owner or an admin of the workspace.
    Admin,
}

/// What a token needs for it. There is no word for "not here": every operation is in the web app, on the command line and a tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Right {
    /// Every token has it.
    Read,
    Write,
    Manage,
    /// Manage, and a person says yes in the browser with a passkey.
    Passkey,
    /// Manage, and a person does it in the browser: nothing else can.
    Browser,
}

impl Right {
    /// The last sentence of the details.
    fn sentence(self) -> Option<&'static str> {
        match self {
            Self::Read | Self::Write => None,
            Self::Manage => Some("Needs a token that may manage."),
            Self::Passkey => {
                Some("Needs a token that may manage, and a person who says yes in the browser with a passkey.")
            }
            Self::Browser => Some("Needs a token that may manage, and a person who does it in the browser."),
        }
    }
}

/// What the same call does when it comes a second time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Again {
    /// Nothing changes, and the answer is that of the first.
    Same,
    /// It is an error: it was done.
    Refused,
    /// There is one more.
    Another,
}

/// Whether the change belongs in Who did what.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Noting {
    Always,
    ForOthers,
}

#[macro_export]
macro_rules! noting {
    (noted) => {
        $crate::Noting::Always
    };
    (noted_for_others) => {
        $crate::Noting::ForOthers
    };
}

pub struct Op {
    /// `message.send`
    pub id: &'static str,
    /// `message_send`
    pub tool: &'static str,
    texts: &'static [&'static str],
    /// Input fields that the CLI takes without a flag, in order.
    pub positional: &'static [&'static str],
    pub kind: Kind,
    pub scope: Scope,
    pub who: Who,
    pub right: Right,
    pub again: Again,
    pub noting: Option<Noting>,
    pub(crate) input: fn(&mut SchemaGenerator) -> Schema,
    pub(crate) output: fn(&mut SchemaGenerator) -> Schema,
}

impl Op {
    /// `message` and `send`.
    pub fn parts(&self) -> (&'static str, &'static str) {
        self.id.split_once('.').unwrap_or((self.id, ""))
    }

    /// `moot message send`, without what it takes.
    pub fn command(&self) -> String {
        format!("moot {}", self.id.replace('.', " ").replace('_', "-"))
    }

    // A doc comment reaches the macro with the space after `///`.
    fn lines(&self) -> impl Iterator<Item = &'static str> {
        self.texts.iter().map(|text| text.trim())
    }

    /// What it does, without a full stop.
    pub fn summary(&self) -> &'static str {
        self.lines().next().unwrap_or_default()
    }

    /// What else one has to know, in whole sentences. Empty when there is nothing.
    pub fn details(&self) -> String {
        let own = self.lines().skip(1).filter(|line| !line.starts_with(['$', '!']));
        own.chain(self.right.sentence()).collect::<Vec<_>>().join(" ")
    }

    /// Both, as a program reads them.
    pub fn text(&self) -> String {
        format!("{}. {}", self.summary(), self.details()).trim_end().to_string()
    }

    /// How to run it on a command line. The first is of this operation, and one after it can be what comes next.
    pub fn examples(&self) -> impl Iterator<Item = &'static str> {
        self.lines().filter_map(|line| line.strip_prefix("$ "))
    }

    /// The errors of its own: the code, and the command that causes it in the demo. `None`: nothing there does.
    pub fn own_errors(&self) -> impl Iterator<Item = (ErrorCode, Option<&'static str>)> {
        self.lines().filter_map(|line| {
            let line = line.strip_prefix("! ")?;
            let (code, command) = line.split_once(": ").map_or((line, None), |(code, command)| (code, Some(command)));
            Some((ErrorCode::named(code)?, command))
        })
    }

    /// Every code that it can answer with: those of its own, and those that follow from the rest of the row.
    pub fn errors(&self) -> Vec<ErrorCode> {
        let is_admins = matches!(self.who, Who::Admin | Who::ServerAdmin);
        let asks_a_person = matches!(self.right, Right::Passkey | Right::Browser);
        let follows = |code| match code {
            ErrorCode::Invalid
            | ErrorCode::TooLarge
            | ErrorCode::RateLimited
            | ErrorCode::Internal
            | ErrorCode::Unavailable => true,
            ErrorCode::Unauthorized => self.who != Who::Anyone,
            // There is no such workspace, or they are not in it.
            ErrorCode::NotFound => matches!(self.who, Who::Member | Who::Admin),
            // Too low a role, a token that may not do it, or somebody who said no.
            ErrorCode::Forbidden => self.who != Who::Anyone && (is_admins || self.right != Right::Read),
            // And a question can be over.
            ErrorCode::NeedsPerson | ErrorCode::Gone => asks_a_person,
            ErrorCode::NoOperation | ErrorCode::Conflict => false,
        };
        let is_own = |code| self.own_errors().any(|(own, _)| own == code);
        ErrorCode::ALL.into_iter().filter(|code| follows(*code) || is_own(*code)).collect()
    }

    /// The input as one JSON Schema object without references: what MCP and the CLI read.
    pub fn input_schema(&self) -> Map<String, Value> {
        schema_of(self.input)
    }
}

pub struct Step {
    /// `passkey.start`
    pub id: &'static str,
    text: &'static str,
    pub scope: Scope,
    pub who: Who,
    /// The operation that it is a part of, or the page: `passkey.create`, `/login`.
    pub of: &'static str,
    pub(crate) input: fn(&mut SchemaGenerator) -> Schema,
    pub(crate) output: fn(&mut SchemaGenerator) -> Schema,
}

impl Step {
    /// What it does, without a full stop.
    pub fn summary(&self) -> &'static str {
        self.text.trim()
    }

    pub fn limit(&self) -> Limit {
        limit_of(self.id)
    }

    pub fn input_schema(&self) -> Map<String, Value> {
        schema_of(self.input)
    }
}

fn schema_of(input: fn(&mut SchemaGenerator) -> Schema) -> Map<String, Value> {
    let settings = SchemaSettings::draft2020_12().with(|s| {
        s.inline_subschemas = true;
        s.meta_schema = None;
    });
    let mut schema = input(&mut settings.into_generator());
    std::mem::take(schema.ensure_object())
}

macro_rules! scope {
    (server) => {
        Scope::Server
    };
    (workspace) => {
        Scope::Workspace
    };
}

macro_rules! right {
    (read) => {
        Right::Read
    };
    (write) => {
        Right::Write
    };
    (manage) => {
        Right::Manage
    };
    (passkey) => {
        Right::Passkey
    };
    (browser) => {
        Right::Browser
    };
}

macro_rules! again {
    (same) => {
        Again::Same
    };
    (refused) => {
        Again::Refused
    };
    (another) => {
        Again::Another
    };
}

macro_rules! noting_option {
    () => {
        None
    };
    ($note:ident) => {
        Some(noting!($note))
    };
}

macro_rules! table {
    ($($scope:ident {$(
        $(#[doc = $text:literal])+
        $noun:ident . $verb:ident ($($positional:ident),*):
            $kind:ident, $who:ident, $right:ident, $again:ident, $in:ty => $out:ty $(, $note:ident)?;
    )*})*) => {
        /// Every operation, in the order of the table.
        pub static OPS: &[Op] = &[$($(Op {
            id: concat!(stringify!($noun), ".", stringify!($verb)),
            tool: concat!(stringify!($noun), "_", stringify!($verb)),
            texts: &[$($text),+],
            scope: scope!($scope),
            positional: &[$(stringify!($positional)),*],
            kind: Kind::$kind,
            who: Who::$who,
            right: right!($right),
            again: again!($again),
            noting: noting_option!($($note)?),
            input: |g| g.subschema_for::<$in>(),
            output: |g| g.subschema_for::<$out>(),
        }),*),*];
    };
}
operations!(table);

macro_rules! small_table {
    ($($scope:ident {$(
        #[doc = $text:literal]
        $noun:ident . $verb:ident: $who:ident, $in:ty => $out:ty, of $of:literal;
    )*})*) => {
        /// Every step, in the order of the table.
        pub static STEPS: &[Step] = &[$($(Step {
            id: concat!(stringify!($noun), ".", stringify!($verb)),
            text: $text,
            scope: scope!($scope),
            who: Who::$who,
            of: $of,
            input: |g| g.subschema_for::<$in>(),
            output: |g| g.subschema_for::<$out>(),
        }),*),*];
    };
}
steps!(small_table);

/// Under which title something stands on the first page of the help, in the order of that page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Title {
    Chat,
    People,
    Tools,
    SigningIn,
    Server,
    Programs,
}

impl Title {
    pub const ALL: [Self; 6] = [Self::Chat, Self::People, Self::Tools, Self::SigningIn, Self::Server, Self::Programs];

    pub fn text(self) -> &'static str {
        match self {
            Self::Chat => "Chat",
            Self::People => "People and workspaces",
            Self::Tools => "Bots and tools",
            Self::SigningIn => "Signing in",
            Self::Server => "This server",
            Self::Programs => "For programs",
        }
    }
}

pub struct Noun {
    pub name: &'static str,
    /// What one can do there. Never the list of its verbs.
    pub text: &'static str,
    pub title: Title,
}

const fn noun(name: &'static str, title: Title, text: &'static str) -> Noun {
    Noun { name, text, title }
}

/// What the operations are about, in the order of the first page of the help.
pub static NOUNS: &[Noun] = &[
    noun("message", Title::Chat, "Write, read, find and change messages"),
    noun("channel", Title::Chat, "Create, join, change and archive channels"),
    noun("dm", Title::Chat, "Open direct messages"),
    noun("file", Title::Chat, "Send, get and delete files"),
    noun("user", Title::People, "See who is here, and change people and bots"),
    noun("invite", Title::People, "Let people in with a link"),
    noun("workspace", Title::People, "Create, list, rename and delete workspaces"),
    noun("token", Title::Tools, "Let a program act as you, or as a bot"),
    noun("webhook", Title::Tools, "Connect other tools"),
    noun("account", Title::SigningIn, "Look after your account, and see who is on the server"),
    noun("auth", Title::SigningIn, "See where you are signed in, and sign out there"),
    noun("passkey", Title::SigningIn, "Look after your passkeys"),
    noun("provider", Title::SigningIn, "Sign in with the login provider of your organisation"),
    noun("server", Title::Server, "Check the server and change how much it logs"),
    noun("client", Title::Programs, "Start a client"),
    noun("event", Title::Programs, "Read what happened, for programs"),
    noun("typing", Title::Programs, "Say that you are writing"),
    noun("push", Title::Programs, "Choose which browsers get notifications"),
];

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashSet};

    use super::*;

    /// What a first line can start with. A new one says what somebody does.
    const VERBS: &[&str] = &[
        "Add", "Archive", "Bring", "Change", "Choose", "Connect", "Create", "Delete", "End", "Find", "Forget", "Get",
        "Join", "Leave", "Let", "List", "Log", "Make", "Mark", "Open", "Revoke", "Send", "Show", "Sign", "Take",
        "Tell", "Upload",
    ];
    /// What the word after the dot can start with.
    const SECOND: &[&str] = &[
        "add",
        "archive",
        "check",
        "connect",
        "create",
        "deactivate",
        "delete",
        "disconnect",
        "download",
        "edit",
        "join",
        "leave",
        "list",
        "logout",
        "mark",
        "open",
        "react",
        "reactivate",
        "remove",
        "restore",
        "revoke",
        "search",
        "send",
        "set",
        "show",
        "sign",
        "start",
        "subscribe",
        "unarchive",
        "unreact",
        "unsubscribe",
        "update",
        "upload",
    ];
    /// The public server description and the client's initial snapshot have established names.
    const NO_VERB: &[&str] = &["server.info", "client.boot"];

    #[test]
    fn rows_are_sound() {
        let mut ids = HashSet::new();
        for op in OPS {
            let id = op.id;
            assert!(ids.insert(id), "{id} is in the table twice");
            // A workspace knows users, and the server accounts.
            let of_the_server = matches!(op.who, Who::Account | Who::ServerAdmin);
            assert!(op.who == Who::Anyone || of_the_server == (op.scope == Scope::Server), "{id}: {:?}", op.who);
            // Else a token that only writes does what an admin does.
            let little = matches!(op.right, Right::Read | Right::Write);
            assert!(!little || !matches!(op.who, Who::Admin | Who::ServerAdmin), "{id} is for admins: {:?}", op.right);
            assert!(op.kind != Kind::Query || op.again == Again::Same, "{id} only reads");

            let input = op.input_schema();
            assert_eq!(input["type"], "object", "{id}: the input is an object");
            assert_eq!(input["additionalProperties"], false, "{id}: the input needs #[serde(deny_unknown_fields)]");
            for name in op.positional {
                assert!(input["properties"].get(name).is_some(), "{id}: the input has no field {name}");
            }
            // What one may change has a flag: contract.md, section 1, "The texts".
            if id.ends_with(".update") {
                assert!(op.positional.iter().all(|name| name.ends_with("_id") || *name == "channel"), "{id}");
            }
        }
        for step in STEPS {
            assert!(ids.insert(step.id), "{} is an operation too, or twice a step", step.id);
            assert_eq!(step.input_schema()["additionalProperties"], false, "{}", step.id);
        }
    }

    fn check_line(id: &str, line: &str) {
        assert!((1..=62).contains(&line.chars().count()), "{id}: at most 62 characters: {line}");
        assert!(!line.ends_with('.'), "{id}: no full stop at the end: {line}");
    }

    fn check_fields(id: &str, input: &Map<String, Value>) {
        for (field, schema) in input.get("properties").and_then(Value::as_object).into_iter().flatten() {
            let text = schema["description"].as_str().unwrap_or_else(|| panic!("{id}: {field} has no text"));
            assert!(text.chars().count() <= 125, "{id}, {field}: at most 125 characters: {text}");
            assert!(!text.ends_with('.') && !text.contains('`'), "{id}, {field}: no full stop, no backtick: {text}");
        }
    }

    /// Every field, parameter and header that is somewhere in an answer, an event or a route. Those of an input have a form of their own.
    fn check_answers(at: &str, schema: &Value) {
        let check = |name: &str, one: &Value| {
            // It has its text in the one place where it stands.
            if one["$ref"].as_str().is_some_and(|to| to.starts_with("#/components/headers/")) {
                return;
            }
            let text = one["description"].as_str().unwrap_or_else(|| panic!("{at}: {name} has no text"));
            assert!(text.ends_with('.') || text == "`ok`", "{at}: {name}: whole sentences: {text}");
            let own = text.split(" Today: ").next().unwrap_or_default();
            assert!((1..=160).contains(&own.chars().count()), "{at}: {name}: at most 160 characters: {own}");
            // A list of values that is not closed.
            assert!(one.get("x-values").is_none() || text.contains("do not know"), "{at}: {name}: {text}");
        };
        if schema["additionalProperties"] == false {
            return;
        }
        match schema {
            Value::Object(all) => {
                for (name, one) in
                    ["properties", "headers"].iter().filter_map(|key| all.get(*key)?.as_object()).flatten()
                {
                    check(name, one);
                }
                for one in all.get("parameters").and_then(Value::as_array).into_iter().flatten() {
                    check(one["name"].as_str().unwrap_or_default(), one);
                }
                all.iter().for_each(|(key, one)| check_answers(&format!("{at}/{key}"), one));
            }
            Value::Array(all) => all.iter().for_each(|one| check_answers(at, one)),
            _ => {}
        }
    }

    /// Contract.md, section 1, "The texts".
    #[test]
    fn every_text_has_the_form() {
        let document: Value = serde_json::from_str(&crate::openapi()).unwrap();
        check_answers("", &document);
        for (path, one) in document["paths"].as_object().unwrap() {
            let one = one.as_object().unwrap().values().find(|one| one.is_object()).unwrap();
            check_line(path, one["summary"].as_str().unwrap());
        }
        for op in OPS {
            let (id, line, (_, verb)) = (op.id, op.summary(), op.parts());
            check_line(id, line);
            let first = line.split(' ').next().unwrap_or_default();
            assert!(VERBS.contains(&first), "{id} starts with a verb, as one tells somebody: {line}");
            let second = verb.split('_').next().unwrap_or_default();
            assert!(NO_VERB.contains(&id) || SECOND.contains(&second), "{id}: {second} is not in the list of verbs");
            assert!(op.lines().all(|text| !text.is_empty()), "{id} has an empty line");
            let details = op.details();
            assert!(details.is_empty() || details.ends_with('.'), "{id}: whole sentences: {details}");
            let example = op.examples().next().unwrap_or_else(|| panic!("{id} has no example"));
            assert!(example.starts_with(&op.command()), "{id}: the first example is of this operation: {example}");
            let wrong: Vec<_> = op.lines().filter(|text| text.starts_with('!')).collect();
            assert_eq!(
                op.own_errors().count(),
                wrong.len(),
                "{id}: `! <code>: moot …`, or `! <code>` alone: {wrong:?}"
            );
            assert!(op.own_errors().all(|(_, command)| command.is_none_or(|it| it.starts_with("moot "))), "{id}");
            check_fields(id, &op.input_schema());
        }
        for step in STEPS {
            check_line(step.id, step.summary());
            check_fields(step.id, &step.input_schema());
        }
        let nouns: Vec<_> = NOUNS.iter().map(|noun| noun.name).collect();
        let used: BTreeSet<_> = OPS.iter().map(|op| op.parts().0).collect();
        assert_eq!(nouns.iter().copied().collect::<BTreeSet<_>>(), used, "NOUNS has the nouns of the table");
        assert_eq!(nouns.len(), used.len(), "each once");
        for noun in NOUNS {
            check_line(noun.name, noun.text);
        }
        let mut titles: Vec<_> = NOUNS.iter().map(|noun| noun.title as usize).collect();
        titles.dedup();
        assert!(titles.is_sorted(), "the nouns are in the order of the first page");
    }
}
