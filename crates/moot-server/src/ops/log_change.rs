//! A temporary increase in logging. Admission and the action belong to the same Server transaction.
use moot_api::{ApiError, SetLog, Time};

use crate::identity::SignedIn;
use crate::input::invalid;
use crate::log::Policy;
use crate::store::{self, Actor, Out, Transaction};

pub struct LogChange {
    pub(crate) extra: Policy,
    pub(crate) minutes: i64,
}

impl LogChange {
    pub fn of(input: &SetLog) -> Result<Self, ApiError> {
        let minutes = minutes(input)?;
        let extra = Policy::wish(input.log.as_deref().unwrap_or("error"), input.slow.as_deref().unwrap_or("off"))?;
        Ok(Self { extra, minutes })
    }

    pub fn minutes(&self) -> i64 {
        self.minutes
    }

    pub(crate) fn note(tx: &Transaction, out: &mut Out, me: &SignedIn, actor: Actor, now: Time) -> store::Result<()> {
        crate::directory::still_admin(tx, me, now)?;
        out.note(actor.on_server());
        Ok(())
    }
}

fn minutes(input: &SetLog) -> Result<i64, ApiError> {
    if input.log.is_none() && input.slow.is_none() {
        return match input.r#for {
            None => Ok(0),
            Some(_) => Err(invalid("Give a level or a time for slow requests too.").at("for")),
        };
    }
    let Some(text) = &input.r#for else { return Ok(15) };
    let text = text.trim().to_ascii_lowercase();
    let number = |suffix| text.strip_suffix(suffix)?.trim_end().parse::<u32>().ok().map(i64::from);
    number('m')
        .or_else(|| number('h').map(|n| n * 60))
        .filter(|n| (1..=1440).contains(n))
        .ok_or_else(|| invalid("Write a time from 1m to 24h, like 30m or 2h.").at("for"))
}
