//! Who may write in a conversation and who sees them typing.
use crate::store::{self, Door, Transaction};
use moot_api::{ApiError, ErrorCode, EventBody, OneChat};

/// Fails when the caller only looks at it, or when it is archived. Nobody can look at a direct message that they are not in.
pub fn can_write(tx: &Transaction, channel_id: i64, me: i64) -> store::Result<()> {
    let door = store::door(tx, channel_id, me)?;
    is_in(&door)?;
    Ok(open(door.name.as_deref(), door.is_archived)?)
}

/// Fails when the caller only looks at it.
pub fn is_in(door: &Door) -> Result<(), ApiError> {
    let name = door.name.as_deref().unwrap_or_default();
    if door.is_in { Ok(()) } else { Err(ApiError::new(ErrorCode::Forbidden, format!("Join #{name} first."))) }
}

/// Fails when it is archived. A direct message never is.
pub fn open(name: Option<&str>, is_archived: bool) -> Result<(), ApiError> {
    match name {
        Some(name) if is_archived => Err(ApiError::new(ErrorCode::Conflict, format!("#{name} is archived."))),
        _ => Ok(()),
    }
}

pub fn typing(tx: &Transaction, me: i64, input: OneChat) -> store::Result<(EventBody, Vec<i64>)> {
    let channel_id = store::readable(tx, &input.channel, me)?;
    can_write(tx, channel_id, me)?;
    let others = store::members(tx, channel_id, 0, u32::MAX)?.into_iter().map(|one| one.user_id);
    Ok((EventBody::Typing { channel_id, user_id: me }, others.filter(|id| *id != me).collect()))
}
