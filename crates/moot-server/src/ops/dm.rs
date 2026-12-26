use std::collections::BTreeSet;

use moot_api::{ApiError, Channel, ErrorCode, EventBody, OpenDm};

use super::channel::tell;
use super::{Cx, invalid};
use crate::App;
use crate::store::{self, Sent};

/// The most people in one, whoever opens it included.
const PEOPLE: usize = 8;

pub async fn open(app: &App, cx: &Cx, input: OpenDm) -> Result<Channel, ApiError> {
    let me = cx.caller()?.id;
    if input.users.is_empty() {
        return Err(invalid("Pick at least one person.").at("users"));
    }
    let too_many = || invalid(format!("At most {PEOPLE} people can be in it, you included.")).at("users");
    if input.users.len() > PEOPLE {
        return Err(too_many());
    }
    let now = app.clock.now();
    let channel = app.store.write(move |tx, out| {
        let mut people = BTreeSet::from([me]);
        let mut gone = None;
        for user in &input.users {
            let user = store::user(tx, user)?;
            people.insert(user.id);
            gone = gone.or(user.deactivated_at.map(|_| user.name));
        }
        if people.len() > PEOPLE {
            return Err(too_many().into());
        }
        let key = people.iter().map(i64::to_string).collect::<Vec<_>>().join("-");
        if let Some(id) = store::dm(tx, &key)? {
            return store::channel_for(tx, id, me);
        }
        if let Some(name) = gone {
            return Err(ApiError::new(ErrorCode::Conflict, format!("{name} is deactivated.")).into());
        }
        let id = store::add_dm(tx, &key, me, now)?;
        for &person in &people {
            store::add_member(tx, id, person, now)?;
        }
        tell(tx, out, id, |channel| EventBody::ChannelCreated { channel })?;
        for &person in &people {
            let body = EventBody::ReadUpdated { membership: store::membership(tx, id, person)? };
            out.events.push(Sent { channel_id: None, user_id: Some(person), body });
        }
        store::channel_for(tx, id, me)
    });
    Ok(channel.await?)
}
