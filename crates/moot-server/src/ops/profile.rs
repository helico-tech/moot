//! The profile belongs to the workspace. The account only gets a copy of a person's name.
use crate::access::ADMINS;
use crate::identity::Caller;
use crate::input::invalid;
use crate::store::{self, Actor, Out, Sent, Transaction};
use crate::{attachments, download::PICTURES, text};
use moot_api::{ApiError, ErrorCode, EventBody, File, Me, Notify, Role, UpdateUser, User, UserKind, UserRef};
use sha2::{Digest, Sha256};

const MAX_PICTURE: u64 = 2_000_000;

pub struct Target {
    pub me: Me,
    pub replay: bool,
}

#[derive(serde::Serialize)]
#[cfg_attr(target_arch = "wasm32", derive(serde::Deserialize))]
pub struct Update {
    pub name: Option<String>,
    pub handle: Option<String>,
    status: Option<String>,
    avatar_id: Option<i64>,
    remove_avatar: bool,
    notify: Option<Notify>,
    user: Option<UserRef>,
}

impl Update {
    pub fn new(input: UpdateUser) -> Result<Self, ApiError> {
        let UpdateUser { name, handle, status, avatar_id, remove_avatar, notify, mut user } = input;
        let name = name.map(|name| text::name(&name).map_err(|e| e.at("name"))).transpose()?;
        let handle = handle.map(|handle| text::handle(&handle).map_err(|e| e.at("handle"))).transpose()?;
        let status = status.map(|status| text::status(&status).map_err(|e| e.at("status"))).transpose()?;
        if avatar_id.is_some() && remove_avatar {
            return Err(invalid("Give a picture, or take it away. Not both.").at("remove_avatar"));
        }
        // Numeric strings are ids, not old handles. Keep the usual lookup for them.
        if let Some(UserRef::Handle(selector)) = &mut user
            && let Ok(old) = text::handle(selector)
        {
            *selector = old;
        }
        Ok(Self { name, handle, status, avatar_id, remove_avatar, notify, user })
    }

    pub fn target(&self, tx: &Transaction, caller: &Caller) -> store::Result<Target> {
        let id = match &self.user {
            Some(who) => match store::find_user(tx, who)? {
                Some(user) => changeable(&user, caller)?,
                None => return self.retry(tx, caller),
            },
            None => caller.id,
        };
        let me = store::me(tx, id)?;
        if self.handle.is_some() && me.user.kind == UserKind::Human {
            return Err(invalid("Change your handle in your account.").at("handle").into());
        }
        Ok(Target { me, replay: false })
    }

    /// Both the normalized call (including both handles) and the whole answer must still match.
    fn proof(&self, by: i64, after: &Me) -> store::Result<[u8; 32]> {
        Ok(Sha256::digest(serde_json::to_vec(&(by, self, after))?).into())
    }

    /// The caller lost the answer to a rename. Never look up the requested *new* handle,
    /// and never distinguish a failed check from an unknown user.
    fn retry(&self, tx: &Transaction, caller: &Caller) -> store::Result<Target> {
        if let (Some(UserRef::Handle(old)), Some(new)) = (&self.user, &self.handle)
            && text::handle(old).is_ok()
            && let Some((id, proof)) = store::bot_rename(tx, caller.id, old)?
        {
            let me = store::me(tx, id)?;
            if me.user.kind == UserKind::Bot
                && me.user.handle == *new
                && changeable(&me.user, caller).is_ok()
                && self.proof(caller.id, &me)? == proof
            {
                return Ok(Target { me, replay: true });
            }
        }
        Err(store::no_user().into())
    }

    /// A replay or a repeated choice does not append an event or retire a file.
    pub fn changes_profile(&self, before: &Me) -> bool {
        self.name.as_ref().is_some_and(|name| *name != before.user.name)
            || self.handle.as_ref().is_some_and(|handle| *handle != before.user.handle)
            || self.status.as_ref().is_some_and(|status| *status != before.user.status)
            || self.notify.is_some_and(|notify| notify != before.notify)
    }

    /// Use the target checked in this transaction. A repeated choice keeps the current file.
    pub fn changes_avatar(&self, tx: &Transaction, id: i64) -> store::Result<bool> {
        if !self.remove_avatar && self.avatar_id.is_none() {
            return Ok(false);
        }
        Ok(store::avatar_of(tx, id)? != self.avatar_id)
    }

    pub fn apply(
        self,
        tx: &Transaction,
        out: &mut Out,
        caller: &Caller,
        actor: Actor,
        target: Target,
        of_an_account: bool,
    ) -> store::Result<(Me, Vec<String>)> {
        let before = target.me;
        if target.replay {
            return Ok((before, Vec::new()));
        }
        let id = before.user.id;
        let changing = self.changes_avatar(tx, id)?;
        let mut next = before.clone();
        if let Some(handle) = &self.handle {
            // It keeps the one that it has, also when somebody elsewhere has taken that for their account since.
            if *handle != before.user.handle && (of_an_account || store::is_handle_taken(tx, handle, Some(id))?) {
                return Err(ApiError::new(ErrorCode::Conflict, "That handle is taken.").at("handle").into());
            }
            next.user.handle.clone_from(handle);
        }
        if let Some(name) = &self.name {
            next.user.name.clone_from(name);
        }
        if let Some(status) = &self.status {
            next.user.status.clone_from(status);
        }
        next.notify = self.notify.unwrap_or(next.notify);
        if next != before {
            store::set_profile(tx, &next)?;
        }
        if let Some(file) = self.avatar_id.filter(|_| changing) {
            fits(&store::loose_file(tx, file, caller.id)?.ok_or_else(|| attachments::gone().at("avatar_id"))?)?;
        }
        let old = if changing { store::set_avatar(tx, id, self.avatar_id)? } else { Vec::new() };
        let after = store::me(tx, id)?;
        tell(out, &before, &after);
        if after != before {
            if after.user.kind == UserKind::Bot {
                store::forget_rename(tx, id, &after.user.handle)?;
                if after.user.handle != before.user.handle
                    && let Some(UserRef::Handle(old)) = &self.user
                    && *old == before.user.handle
                {
                    store::remember_rename(tx, id, caller.id, old, self.proof(caller.id, &after)?)?;
                }
            }
            out.note(actor.on("user", id).of(id));
        }
        Ok((after, old))
    }
}

/// The id of somebody whom the caller may change: themselves, and for an admin a bot.
fn changeable(user: &User, caller: &Caller) -> Result<i64, ApiError> {
    match user.kind {
        _ if user.id == caller.id => Ok(user.id),
        UserKind::Human => Err(ApiError::new(ErrorCode::Forbidden, "Only they can change this.")),
        UserKind::Bot if caller.role == Role::Member => Err(caller.refusal(ADMINS)),
        UserKind::Bot => Ok(user.id),
    }
}

fn fits(picture: &File) -> Result<(), ApiError> {
    if !PICTURES.contains(&picture.r#type.as_str()) {
        return Err(invalid("Use a PNG, JPEG, GIF or WebP picture.").at("avatar_id"));
    }
    if picture.size > MAX_PICTURE {
        return Err(invalid("That picture is too big. The limit is 2 MB.").at("avatar_id"));
    }
    Ok(())
}

/// Everybody hears what they can see, and only whose it is what they want to hear of.
fn tell(out: &mut Out, before: &Me, after: &Me) {
    if after.user != before.user {
        out.events.push(Sent::to_everyone(EventBody::UserUpdated { user: after.user.clone() }));
    }
    if after.notify != before.notify {
        let body = EventBody::NotifyUpdated { notify: after.notify, membership: None };
        out.events.push(Sent { channel_id: None, user_id: Some(after.user.id), body });
    }
}
