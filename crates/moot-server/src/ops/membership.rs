//! The workspace side of membership and roles. No call to the server while a transaction is open.
use crate::access::ADMINS;
use crate::identity::Caller;
use crate::input::{Page, invalid};
use crate::preview::Asked;
use crate::store::{self, Actor, Handles, NewUser, Out, Result, Sent, Transaction, Uid};
use crate::text;
use moot_api::{
    Account, ApiError, Channel, ChannelKind, ChannelRef, CreateBot, DeactivateUser, ErrorCode, EventBody, Invite,
    InviteShown, Level, List, ListUsers, Me, MyWorkspace, Notify, OneUser, Role, SetRole, Standing, Time,
    UpdateWorkspace, User, UserKind, UserRef, Workspace,
};

/// One snapshot for the page. A later write has a later sequence and comes on the stream.
pub fn boot(tx: &Transaction, me: i64, active_user_ids: Vec<i64>, max_upload: u64) -> Result<moot_api::Boot> {
    Ok(moot_api::Boot {
        me: store::me(tx, me)?,
        workspace: store::workspace(tx)?,
        users: store::users(tx, 0, u32::MAX)?,
        channels: store::channels_of(tx, me)?,
        active_user_ids,
        seq: store::newest_seq(tx)?,
        version: crate::VERSION.into(),
        max_message: crate::text::MAX_MESSAGE as u32,
        max_upload,
    })
}

pub fn list_users(input: ListUsers) -> std::result::Result<impl FnOnce(&Transaction) -> Result<List<User>>, ApiError> {
    let page = Page::of(input.limit, input.cursor.as_deref())?;
    Ok(move |tx: &Transaction| {
        let users = store::users(tx, page.after, page.most())?;
        Ok(page.list(users, |user| user.id))
    })
}

pub fn show_user(tx: &Transaction, input: OneUser) -> Result<User> {
    store::user(tx, &input.user)
}

/// Who asks, and whom they want to do something to.
pub fn beneath(tx: &Transaction, caller: &Caller, who: &UserRef, now: Time) -> store::Result<(Caller, User)> {
    let me = store::rights(tx, caller, now)?;
    if me.role == Role::Member {
        return Err(me.refusal(ADMINS).into());
    }
    let user = store::user(tx, who)?;
    if user.role == Role::Owner && me.role != Role::Owner {
        return Err(owners_only().into());
    }
    Ok((me, user))
}

pub(crate) fn owners_only() -> ApiError {
    ApiError::new(ErrorCode::Forbidden, "Only an owner can do this.")
}

pub(crate) fn conflict(text: impl Into<String>) -> store::Error {
    ApiError::new(ErrorCode::Conflict, text).into()
}

/// Whom somebody can take out. Not themselves: so the last owner stays too, because only an owner gets here for an owner, and that is
/// another one.
fn removable(tx: &Transaction, caller: &Caller, who: &UserRef, now: Time) -> store::Result<User> {
    let (me, user) = beneath(tx, caller, who, now)?;
    if user.id == me.id { Err(conflict("You can’t deactivate yourself.")) } else { Ok(user) }
}

/// What somebody made as an admin ends when they are none any more, and does not come back with them.
pub(crate) const STOPS: &str =
    "Bots whose token they made, and webhooks they made, stop until an admin makes new ones.";

/// Whose role somebody can change to this one, as they are now.
fn who_changes(tx: &Transaction, caller: &Caller, input: &SetRole, now: Time) -> store::Result<User> {
    let (me, user) = beneath(tx, caller, &input.user, now)?;
    if input.role == Role::Owner && me.role != Role::Owner {
        return Err(owners_only().into());
    }
    if user.kind == UserKind::Bot {
        return Err(invalid("A bot can’t be an admin or an owner.").into());
    }
    if user.deactivated_at.is_some() {
        return Err(conflict(format!("{} is deactivated.", user.name)));
    }
    if user.role == Role::Owner && input.role != Role::Owner && store::is_last_owner(tx, user.id)? {
        return Err(conflict("Make someone else an owner first."));
    }
    Ok(user)
}

fn word(role: Role) -> &'static str {
    match role {
        Role::Owner => "owner",
        Role::Admin => "admin",
        Role::Member => "member",
    }
}

pub fn ask_set_role(tx: &Transaction, caller: &Caller, input: SetRole, now: Time) -> Result<(Asked, i64)> {
    let user = who_changes(tx, caller, &input, now)?;
    let (was, next) = (word(user.role), word(input.role));
    let line = format!("@{}, {}: from {was} to {next}", user.handle, text::quoted(&user.name));
    // The web app says the same in its dialogs: `the_web_app_says_the_same`.
    let means = match input.role {
        Role::Owner => Some("An owner can do everything you can, also change your role or deactivate you."),
        Role::Admin => None,
        Role::Member => Some(STOPS),
    };
    let lines = std::iter::once(line).chain(means.map(Into::into)).collect();
    let input = SetRole { user: UserRef::Id(user.id), ..input };
    let id = user.id;
    let asked = if user.role == input.role { Asked::already(input, user) } else { Asked::new(input, Some(lines)) };
    Ok((asked?, id))
}

/// Every real role change downgrades management grants. A no-op leaves them alone.
pub fn set_role(
    tx: &Transaction,
    out: &mut Out,
    caller: &Caller,
    input: SetRole,
    actor: Actor,
    now: Time,
) -> Result<(User, bool)> {
    let role = input.role;
    let user = who_changes(tx, caller, &input, now)?;
    if user.role == role {
        return Ok((user, false));
    }
    store::set_role(tx, user.id, role)?;
    out.note(actor.on("user", user.id).of(user.id).role(word(role)));
    store::forget_manage(tx, user.id)?;
    if role == Role::Member {
        // They know the secrets of those, and a member has no bots.
        out.check.extend(store::remove_tokens_for_bots(tx, user.id)?);
    }
    let user = User { role, ..user };
    out.events.push(Sent::to_everyone(EventBody::UserUpdated { user: user.clone() }));
    Ok((user, true))
}

pub fn ask_deactivate(
    tx: &Transaction,
    caller: &Caller,
    input: DeactivateUser,
    now: Time,
) -> store::Result<(Asked, User)> {
    let user = removable(tx, caller, &input.user, now)?;
    let is_in = user.deactivated_at.is_none();
    let line = format!("@{}, {}", user.handle, text::quoted(&user.name));
    let lines = match user.kind {
        UserKind::Bot => vec![line, "Its tokens stop working at once, and it can’t post any more.".into()],
        UserKind::Human => vec![
            line,
            format!("Open invite links stop working, so make new ones. {STOPS}"),
            // Who is one is not for an admin of a workspace to know.
            "If they are a server admin, they can still get in with a sign-in link. A server admin can take that \
                     away first, in Server settings, People."
                .into(),
        ],
    };
    let asked = Asked::new(DeactivateUser { user: UserRef::Id(user.id), ..input }, is_in.then_some(lines))?;
    Ok((asked, user))
}

pub fn deactivate(
    tx: &Transaction,
    out: &mut Out,
    caller: &Caller,
    input: DeactivateUser,
    actor: Actor,
    now: Time,
) -> store::Result<User> {
    let user = removable(tx, caller, &input.user, now)?;
    if user.deactivated_at.is_some() {
        return Ok(user);
    }
    store::deactivate(tx, user.id, now)?;
    out.note(actor.on("user", user.id).of(user.id));
    out.check.push(user.id);
    out.check.extend(store::remove_tokens(tx, user.id)?);
    if user.kind == UserKind::Human {
        // They may still have one, and could come in with it as somebody new. A bot never sees one.
        store::revoke_open_invites(tx, now)?;
    }
    let user = User { deactivated_at: Some(now), ..user };
    out.events.push(Sent::to_everyone(EventBody::UserDeactivated { user: user.clone() }));
    Ok(user)
}

pub fn reactivate(
    tx: &Transaction,
    out: &mut Out,
    caller: &Caller,
    input: OneUser,
    actor: Actor,
    now: Time,
) -> store::Result<User> {
    let (_, user) = beneath(tx, caller, &input.user, now)?;
    if user.deactivated_at.is_none() {
        return Ok(user);
    }
    store::reactivate(tx, user.id)?;
    out.note(actor.on("user", user.id).of(user.id).role("member"));
    let user = User { deactivated_at: None, role: Role::Member, ..user };
    out.events.push(Sent::to_everyone(EventBody::UserUpdated { user: user.clone() }));
    Ok(user)
}

pub fn workspace_name(input: UpdateWorkspace) -> std::result::Result<String, ApiError> {
    text::name(&input.name).map_err(|e| e.at("name"))
}

pub fn rename(tx: &Transaction, out: &mut Out, name: String, actor: Actor) -> Result<Workspace> {
    let before = store::workspace(tx)?;
    if before.name == name {
        return Ok(before);
    }
    store::rename_workspace(tx, &name)?;
    out.note(actor.on("workspace", before.id));
    let workspace = Workspace { name, ..before };
    out.events.push(Sent::to_everyone(EventBody::WorkspaceUpdated { workspace: workspace.clone() }));
    Ok(workspace)
}

/// The account check and the workspace write must use exactly the same handle.
#[cfg_attr(target_arch = "wasm32", derive(serde::Serialize, serde::Deserialize))]
pub struct Bot {
    pub handle: String,
    name: String,
}

impl Bot {
    pub fn new(input: CreateBot) -> std::result::Result<Self, ApiError> {
        let handle = text::handle(&input.handle).map_err(|e| e.at("handle"))?;
        let name = text::name(&input.name).map_err(|e| e.at("name"))?;
        Ok(Self { handle, name })
    }

    pub fn create(
        self,
        tx: &Transaction,
        out: &mut Out,
        of_an_account: bool,
        actor: Actor,
        now: Time,
        make: impl FnOnce(&Transaction, &mut Out) -> Result<()>,
    ) -> Result<User> {
        if of_an_account || store::is_handle_taken(tx, &self.handle, None)? {
            return Err(ApiError::new(ErrorCode::Conflict, "That handle is taken.").at("handle").into());
        }
        make(tx, out)?;
        let user = NewUser { account: None, handle: &self.handle, name: &self.name, role: Role::Member };
        let id = store::add_user(tx, &user, now)?;
        let bot = store::user(tx, &UserRef::Id(id))?;
        out.note(actor.on("user", id).of(id));
        out.events.push(Sent::to_everyone(EventBody::UserCreated { user: bot.clone() }));
        Ok(bot)
    }
}

/// What the workspace needs from the account of the owner or a person joining.
#[cfg_attr(target_arch = "wasm32", derive(serde::Serialize, serde::Deserialize))]
pub struct Person {
    pub account_id: i64,
    pub uid: Uid,
    pub handle: String,
    pub name: String,
}

impl Person {
    pub fn of(account: &Account, uid: Uid) -> Self {
        Self { account_id: account.id, uid, handle: account.handle.clone(), name: account.name.clone() }
    }
}

/// What is in a new workspace: its name, its owner and `general`.
pub fn first_things(tx: &Transaction, out: &mut Out, owner: &Person, name: &str, now: Time) -> Result<()> {
    let user = NewUser { account: Some(owner.uid), handle: &owner.handle, name: &owner.name, role: Role::Owner };
    let id = store::add_user(tx, &user, now)?;
    let general = store::add_channel(tx, ChannelKind::Public, "general", "", id, now)?;
    store::name_workspace(tx, name, general, now)?;
    crate::push_protocol::make_key(tx)?;
    let bodies = [
        EventBody::WorkspaceUpdated { workspace: store::workspace(tx)? },
        EventBody::UserCreated { user: store::me(tx, id)?.user },
        EventBody::ChannelCreated { channel: store::channel(tx, general)? },
    ];
    out.events.extend(bodies.map(Sent::to_everyone));
    enter(tx, out, general, id, id, now)
}

/// Puts somebody in a channel. The past is not unread for them.
pub fn enter(tx: &Transaction, out: &mut Out, channel_id: i64, user_id: i64, by_user_id: i64, now: Time) -> Result<()> {
    store::add_member(tx, channel_id, user_id, now)?;
    let channel = store::channel(tx, channel_id)?;
    out.events.push(Sent {
        channel_id: Some(channel_id),
        user_id: Some(user_id),
        body: EventBody::MemberJoined { channel, user_id, by_user_id },
    });
    let membership = store::membership(tx, channel_id, user_id)?;
    out.events.push(Sent { channel_id: None, user_id: Some(user_id), body: EventBody::ReadUpdated { membership } });
    Ok(())
}

pub fn seen(tx: &Transaction, channel: &ChannelRef, me: i64) -> Result<Channel> {
    store::channel_for(tx, store::readable(tx, channel, me)?, me)
}

/// What a line calls it. A direct message has no name.
pub fn called(tx: &Transaction, channel_id: i64) -> Result<String> {
    Ok(store::channel(tx, channel_id)?.name.map_or("a direct message".into(), |name| format!("#{name}")))
}

pub fn show_channel(tx: &Transaction, channel: &ChannelRef, me: i64) -> Result<Channel> {
    let channel = seen(tx, channel, me)?;
    Ok(Channel { message_count: Some(store::message_count(tx, channel.id)?), ..channel })
}

/// Whether a bot has this handle. `None` if the account has never been here. Deactivated users still count.
pub fn handle_of_bot(tx: &Transaction, uid: &Uid, handle: &str) -> Result<Option<bool>> {
    store::known_here(tx, uid)?.map(|_| store::is_handle_of_bot(tx, handle)).transpose()
}

/// Gives everybody in a workspace the handle of their account, and takes the one of somebody who is coming from whoever has it.
/// Gives the account of each user that changed, or `None` for a bot or a person the server does not know.
pub fn settle(tx: &Transaction, out: &mut Out, accounts: &Handles, coming: Option<&str>) -> Result<Vec<Option<i64>>> {
    let changes = store::handle_changes(tx, accounts, coming)?;
    store::set_handles(tx, &changes)?;
    let mut changed = Vec::new();
    for (id, _) in changes {
        let user = store::user(tx, &UserRef::Id(id))?;
        changed.push(store::uid_of(tx, id)?.and_then(|uid| accounts.ids.get(&uid).copied()));
        out.events.push(Sent::to_everyone(EventBody::UserUpdated { user }));
    }
    Ok(changed)
}

/// Check the invite before the handle: somebody without a working link learns nothing about bots.
pub fn may_join(tx: &Transaction, token: &[u8; 32], handle: &str, now: Time) -> Result<()> {
    store::invite_behind(tx, token, now)?;
    if store::is_handle_of_bot(tx, handle)? {
        return Err(ApiError::new(ErrorCode::Conflict, "That handle is taken.").at("handle").into());
    }
    Ok(())
}

/// Somebody who already joined may use the same link again, even if the invite has ended.
fn invite_for(tx: &Transaction, token: &[u8; 32], now: Time, uid: Option<&Uid>) -> Result<(Invite, Standing)> {
    let (invite, ended) = store::find_invite(tx, token, now)?;
    let known = uid.map(|uid| store::known_here(tx, uid)).transpose()?.flatten();
    match (known, ended) {
        (Some((_, true)), _) => Ok((invite, Standing::In)),
        (_, Some(why)) => Err(ApiError::new(ErrorCode::Gone, why).into()),
        (Some((_, false)), None) => Ok((invite, Standing::Out)),
        (None, None) => Ok((invite, Standing::None)),
    }
}

pub fn show_invite(tx: &Transaction, token: &[u8; 32], now: Time, uid: Option<&Uid>) -> Result<InviteShown> {
    let (invite, me) = invite_for(tx, token, now, uid)?;
    Ok(InviteShown {
        workspace_name: store::workspace(tx)?.name,
        invited_by_name: store::user(tx, &UserRef::Id(invite.created_by))?.name,
        expires_at: invite.expires_at,
        me,
    })
}

/// An existing member needs neither a use of the invite nor a write.
pub fn joining(tx: &Transaction, token: &[u8; 32], uid: &Uid, now: Time) -> Result<Option<Invite>> {
    let (invite, standing) = invite_for(tx, token, now, Some(uid))?;
    if standing == Standing::Out {
        let text = "You were taken out of this workspace. Ask an admin to let you back in.";
        return Err(ApiError::new(ErrorCode::Forbidden, text).into());
    }
    Ok((standing == Standing::None).then_some(invite))
}

pub fn bring_in(
    tx: &Transaction,
    out: &mut Out,
    token: &[u8; 32],
    who: &Person,
    handles: &Handles,
    now: Time,
) -> Result<()> {
    let Some(invite) = joining(tx, token, &who.uid, now)? else {
        // A successful retry also confirms the workspace copy after an interrupted handle change.
        settle(tx, out, handles, None)?;
        return Ok(());
    };
    settle(tx, out, handles, Some(&who.handle))?;
    let user = NewUser { account: Some(who.uid), handle: &who.handle, name: &who.name, role: Role::Member };
    let id = store::add_user(tx, &user, now)?;
    store::count_use(tx, invite.id)?;
    let user = store::me(tx, id)?.user;
    out.events.push(Sent::to_everyone(EventBody::UserCreated { user }));
    enter(tx, out, store::workspace(tx)?.general_channel_id, id, id, now)
}

pub fn mine(tx: &Transaction, uid: &Uid, id: i64, address: String) -> Result<Option<MyWorkspace>> {
    let Some((user, role)) = store::user_of_account(tx, uid)? else { return Ok(None) };
    let Me { notify, .. } = store::me(tx, user)?;
    let channels = store::channels_of(tx, user)?.into_iter().filter(|channel| channel.archived_at.is_none());
    let heard = channels.filter_map(|channel| channel.me).filter(|me| match me.notify {
        Level::Default => notify != Notify::None,
        level => level != Level::None,
    });
    let (unread, mentions) =
        heard.fold((false, 0), |(unread, sum), me| (unread || me.unread_count > 0, sum + me.mention_count));
    let name = store::workspace(tx)?.name;
    let (role, mention_count) = (Some(role), mentions.min(100));
    let (deleted_at, gone_at, deleted_by_handle) = (None, None, None);
    Ok(Some(MyWorkspace { id, address, name, role, unread, mention_count, deleted_at, gone_at, deleted_by_handle }))
}
