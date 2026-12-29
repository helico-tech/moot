//! What the host asked for stays the floor. A temporary change belongs to this run only.

use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use moot_api::{LogLevels, Time};

use super::{LOG, Level, Levels, Log, PARTS, Settings};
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

    pub(super) fn change(
        &self,
        clock: &Clock,
        by: i64,
        levels: Option<Levels>,
        slow: Option<Duration>,
        minutes: i64,
    ) -> LogLevels {
        let mut settings = self.base;
        let mut temporary = self.temporary.lock().unwrap_or_else(PoisonError::into_inner);
        if minutes == 0 {
            *temporary = None;
            return show(settings, None);
        }
        if let Some(levels) = levels {
            for (base, wish) in settings.levels.0.iter_mut().zip(levels.0) {
                *base = wish.max(*base);
            }
        }
        settings.slow = settings.slow.into_iter().chain(slow).min();
        let until = Time(clock.now().0.saturating_add(minutes * 60_000));
        *temporary = Some(Temporary { clock: clock.clone(), until, by, settings });
        show(settings, Some((by, until)))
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

pub(crate) fn change(
    clock: &Clock,
    by: i64,
    levels: Option<Levels>,
    slow: Option<Duration>,
    minutes: i64,
) -> LogLevels {
    control().change(clock, by, levels, slow, minutes)
}

/// The same answer for server.check and server.set_log.
pub fn effective() -> LogLevels {
    let (settings, who) = control().current();
    show(settings, who)
}

fn show(settings: Settings, who: Option<(i64, Time)>) -> LogLevels {
    let levels = settings.levels.0;
    let most =
        Level::ALL.into_iter().max_by_key(|level| levels.iter().filter(|l| *l == level).count()).unwrap_or(Level::Info);
    let mut parts = vec![most.word().to_string()];
    for (name, level) in PARTS.iter().zip(levels) {
        if level != most {
            parts.push(format!("{name}={}", level.word()));
        }
    }
    let slow = match settings.slow {
        None => "off".into(),
        Some(d) if d.subsec_millis() == 0 => format!("{}s", d.as_secs()),
        Some(d) => format!("{}ms", d.as_millis()),
    };
    let (by_id, expires_at) = who.unzip();
    LogLevels { log: parts.join(","), slow, by_id, expires_at }
}
