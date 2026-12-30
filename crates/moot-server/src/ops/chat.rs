use crate::input::invalid;
use crate::membership::seen;
use crate::store::{self, Door, Transaction};
use moot_api::{ApiError, Channel, ChannelRef, ErrorCode};

/// The same with its name, for what cannot be done to a direct message.
pub fn named(tx: &Transaction, channel: &ChannelRef, me: i64) -> store::Result<(Channel, String)> {
    let channel = seen(tx, channel, me)?;
    let name = channel.name.clone().ok_or_else(|| invalid("This is a direct message."))?;
    Ok((channel, name))
}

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
