//! What the host asked for stays the floor. A temporary change belongs to this run only.

use std::sync::{LazyLock, Mutex, PoisonError};

use moot_api::{LogLevels, Time};

use super::{LOG, Log, Policy, Settings};
use crate::Clock;

pub(super) struct Control {
    base: Settings,
    temporary: Mutex<Option<Temporary>>,
}

struct Temporary {
    clock: Clock,
    until: Time,
    by: i64,
    settings: Settings,
}

impl Control {
    pub(super) fn new(base: Settings) -> Self {
        Self { base, temporary: Mutex::default() }
    }

    pub(super) fn current(&self) -> (Settings, Option<(i64, Time)>) {
        let mut temporary = self.temporary.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(one) = &*temporary {
            if one.clock.now() < one.until {
                return (one.settings, Some((one.by, one.until)));
            }
            *temporary = None;
        }
        (self.base, None)
    }

    pub(super) fn change(&self, clock: &Clock, by: i64, extra: Policy, minutes: i64) -> LogLevels {
        let mut settings = self.base;
        let mut temporary = self.temporary.lock().unwrap_or_else(PoisonError::into_inner);
        if minutes == 0 {
            *temporary = None;
            return settings.policy().show(None);
        }
        let policy = settings.policy().raised(extra);
        settings.levels = policy.levels;
        settings.slow = policy.slow;
        let until = Time(clock.now().0.saturating_add(minutes * 60_000));
        *temporary = Some(Temporary { clock: clock.clone(), until, by, settings });
        settings.policy().show(Some((by, until)))
    }
}

impl Log {
    pub(super) fn effective(&self) -> Settings {
        self.control.current().0
    }
}

fn control() -> &'static Control {
    // A server started without the binary (for example by a test) need not have a writer.
    static WITHOUT_WRITER: LazyLock<Control> = LazyLock::new(|| Control::new(Settings::default()));
    LOG.get().map_or_else(|| &*WITHOUT_WRITER, |log| &log.control)
}

pub(crate) async fn change_turn() -> tokio::sync::MutexGuard<'static, ()> {
    static TURN: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    TURN.lock().await
}

pub(crate) fn change(clock: &Clock, by: i64, extra: Policy, minutes: i64) -> LogLevels {
    control().change(clock, by, extra, minutes)
}

/// The same answer for server.check and server.set_log.
pub fn effective() -> LogLevels {
    let (settings, who) = control().current();
    settings.policy().show(who)
}

impl Settings {
    fn policy(self) -> Policy {
        Policy { levels: self.levels, slow: self.slow }
    }
}
