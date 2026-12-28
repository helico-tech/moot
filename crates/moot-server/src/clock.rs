use std::sync::{
    Arc, LazyLock, Mutex, PoisonError,
    atomic::{AtomicI64, Ordering},
};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use moot_api::Time;

const DAY: i64 = 86_400_000;
/// The time of day is put right by a little now and then. What is less than this is no jump.
const A_LITTLE: i64 = 1000;

/// The one place that reads the time of day. A test's clock stands still until it is told to move.
#[derive(Debug, Clone, Default)]
pub struct Clock(Option<Arc<Stopped>>);

#[derive(Debug)]
struct Stopped {
    now: AtomicI64,
    ran: AtomicI64,
}

impl Clock {
    pub fn stopped_at(now: Time) -> Self {
        Self(Some(Arc::new(Stopped { now: now.0.into(), ran: 0.into() })))
    }

    pub fn now(&self) -> Time {
        Time(match &self.0 {
            Some(stopped) => stopped.now.load(Ordering::Relaxed),
            None => millis(SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default()),
        })
    }

    /// For how long this program ran, in milliseconds, from some moment on: it never jumps, and stands still while the machine sleeps.
    pub(crate) fn ran(&self) -> i64 {
        static START: LazyLock<Instant> = LazyLock::new(Instant::now);
        match &self.0 {
            Some(stopped) => stopped.ran.load(Ordering::Relaxed),
            None => millis(START.elapsed()),
        }
    }

    /// Whether it is a test's.
    pub fn is_stopped(&self) -> bool {
        self.0.is_some()
    }

    /// Moves a stopped clock on; the real one takes no orders.
    pub fn advance(&self, by: Duration) {
        self.jump(by);
        if let Some(stopped) = &self.0 {
            stopped.ran.fetch_add(millis(by), Ordering::Relaxed);
        }
    }

    /// The same without that any time goes by: somebody sets the clock of the machine, or it was asleep.
    pub fn jump(&self, by: Duration) {
        if let Some(stopped) = &self.0 {
            stopped.now.fetch_add(millis(by), Ordering::Relaxed);
        }
    }
}

fn millis(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

/// When a server has run for a day, for what must not go because the clock is wrong or was wrong: contract.md, section 2, "A deleted
/// workspace".
#[derive(Debug)]
pub struct Running {
    clock: Clock,
    at: Mutex<At>,
}

/// What the clock said last, and how long the program had run by then.
#[derive(Debug, Clone, Copy)]
struct At {
    now: i64,
    ran: i64,
    a_day_over: i64,
}

impl Running {
    /// From now on.
    pub fn new(clock: &Clock) -> Self {
        let now = clock.now().0;
        let at = At { now, ran: clock.ran(), a_day_over: now + DAY };
        Self { clock: clock.clone(), at: Mutex::new(at) }
    }

    /// The moment at which it has run for a day, by the clock as it is now. A clock that moved a day or more by itself starts the day again.
    pub fn a_day_over(&self) -> Time {
        let mut at = self.at.lock().unwrap_or_else(PoisonError::into_inner);
        let (now, ran) = (self.clock.now().0, self.clock.ran());
        let jumped = (now - at.now) - (ran - at.ran);
        if jumped.abs() >= DAY {
            *at = At { now, ran, a_day_over: now + DAY };
        } else if jumped.abs() > A_LITTLE {
            *at = At { now, ran, a_day_over: at.a_day_over + jumped };
        }
        Time(at.a_day_over)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_time_that_it_ran() {
        let (clock, hour) = (Clock::stopped_at(Time(1_773_325_800_000)), Duration::from_secs(3600));
        let running = Running::new(&clock);
        let left = || (running.a_day_over().0 - clock.now().0) / 3_600_000;
        assert_eq!(left(), 24);
        clock.advance(hour);
        assert_eq!(left(), 23);
        // Asleep for a night: that is no time that it ran, and what it ran before still counts.
        clock.jump(10 * hour);
        assert_eq!(left(), 23);
        clock.advance(20 * hour);
        assert_eq!(left(), 3);
        clock.jump(30 * hour);
        assert_eq!(left(), 24, "it starts again");
        clock.advance(100 * hour);
        assert_eq!(left(), -76);
        clock.jump(24 * 30 * hour);
        assert_eq!(left(), 24);
    }

    /// The real one says the same each time, as long as nobody sets it.
    #[test]
    fn it_stands_still() {
        let running = Running::new(&Clock::default());
        let first = running.a_day_over();
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(running.a_day_over(), first);
    }
}
