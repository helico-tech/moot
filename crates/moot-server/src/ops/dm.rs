use std::collections::BTreeSet;

use moot_api::{ApiError, Channel, ErrorCode, EventBody, OpenDm, UserRef};

use super::channel::tell;
use super::{Cx, invalid};
use crate::App;
use crate::store::{self, Out, Sent, Transaction};

/// The most people in one, whoever opens it included.
const PEOPLE: usize = 8;

pub async fn open(app: &App, cx: &Cx, input: OpenDm) -> Result<Channel, ApiError> {
    let me = cx.caller()?.id;
    if input.users.is_empty() {
        return Err(invalid("Pick at least one person.").at("users"));
    }
    if input.users.len() > PEOPLE {
        return Err(too_many());
    }
    let room = app.clone();
    let channel = app.store.write(move |tx, out| {
        let id = with(&room, tx, out, &input.users, me)?;
        store::channel_for(tx, id, me)
    });
    Ok(channel.await?)
}

fn too_many() -> ApiError {
    invalid(format!("At most {PEOPLE} people can be in it, you included.")).at("users")
}

/// The direct message of these people and whoever asks. It is made when there is none.
pub fn with(app: &App, tx: &Transaction, out: &mut Out, users: &[UserRef], me: i64) -> store::Result<i64> {
    let mut people = BTreeSet::from([me]);
    let mut gone = None;
    for user in users {
        let user = store::user(tx, user)?;
        people.insert(user.id);
        gone = gone.or(user.deactivated_at.map(|_| user.name));
    }
    if people.len() > PEOPLE {
        return Err(too_many().into());
    }
    let key = store::dm_key(&people);
    if let Some(id) = store::dm(tx, &key)? {
        return Ok(id);
    }
    if let Some(name) = gone {
        return Err(ApiError::new(ErrorCode::Conflict, format!("{name} is deactivated.")).into());
    }
    app.may_make(out, me)?;
    let now = app.clock.now();
    let id = store::add_dm(tx, &key, me, now)?;
    for &person in &people {
        store::add_member(tx, id, person, now)?;
    }
    tell(tx, out, id, |channel| EventBody::ChannelCreated { channel })?;
    for &person in &people {
        let body = EventBody::ReadUpdated { membership: store::membership(tx, id, person)? };
        out.events.push(Sent { channel_id: None, user_id: Some(person), body });
    }
    Ok(id)
}
