use moot_api::{EventBody, Time};

use crate::store::{self, Out, Result, Sent, Transaction};

/// Puts somebody in a channel. The past is not unread for them.
pub fn join(tx: &Transaction, out: &mut Out, channel_id: i64, user_id: i64, by_id: i64, now: Time) -> Result<()> {
    store::add_member(tx, channel_id, user_id, now)?;
    let channel = store::channel(tx, channel_id)?;
    out.events.push(Sent {
        channel_id: Some(channel_id),
        user_id: Some(user_id),
        body: EventBody::MemberJoined { channel, user_id, by_id },
    });
    let membership = store::membership(tx, channel_id, user_id)?;
    out.events.push(Sent { channel_id: None, user_id: Some(user_id), body: EventBody::ReadUpdated { membership } });
    Ok(())
}
