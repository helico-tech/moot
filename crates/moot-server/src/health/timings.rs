//! One high-water mark per UTC minute. A measured zero still has an operation.
use std::time::Duration;

use moot_api::Time;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Minute {
    pub at: i64,
    pub slowest: Option<(&'static str, Duration)>,
    pub wait: Duration,
}

#[cfg_attr(target_arch = "wasm32", derive(serde::Serialize))]
pub struct Highs {
    pub slowest_op: &'static str,
    pub slowest_ms: u64,
    pub longest_wait_ms: u64,
}

impl Minute {
    pub fn at(now: Time) -> i64 {
        now.0.div_euclid(60_000)
    }

    pub fn slot(at: i64) -> usize {
        at.rem_euclid(60) as usize
    }

    pub fn add(&mut self, at: i64, op: &'static str, took: Duration, wait: Duration) {
        if self.at != at {
            *self = Self { at, ..Default::default() };
        }
        if self.slowest.is_none_or(|(_, old)| took > old) {
            self.slowest = Some((op, took));
        }
        self.wait = self.wait.max(wait);
    }

    pub fn highs(hour: &[Self], now: Time) -> Option<Highs> {
        let minute = Self::at(now);
        let recent = hour.iter().filter(|one| (0..60).contains(&(minute - one.at)));
        let (op, took) = recent.clone().filter_map(|one| one.slowest).max_by_key(|(_, took)| *took)?;
        Some(Highs {
            slowest_op: op,
            slowest_ms: took.as_millis() as u64,
            longest_wait_ms: recent.map(|one| one.wait.as_millis() as u64).max().unwrap_or(0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duration_and_wait_are_independent_and_only_round_for_the_report() {
        let mut hour = [Minute::default(); 60];
        hour[0].add(0, "channel.show", Duration::ZERO, Duration::ZERO);
        assert_eq!(Minute::highs(&hour, Time(0)).unwrap().slowest_op, "channel.show");
        hour[0].add(0, "channel.show", Duration::from_micros(1700), Duration::from_micros(1500));
        hour[0].add(0, "message.send", Duration::from_micros(1800), Duration::ZERO);
        hour[0].add(0, "client.boot", Duration::from_micros(1800), Duration::ZERO);
        hour[1].add(1, "channel.show", Duration::from_millis(4), Duration::ZERO);
        let first = Minute::highs(&hour, Time(59_999)).unwrap();
        assert_eq!((first.slowest_op, first.slowest_ms, first.longest_wait_ms), ("message.send", 1, 1));
        let both = Minute::highs(&hour, Time(3_599_999)).unwrap();
        assert_eq!((both.slowest_op, both.slowest_ms, both.longest_wait_ms), ("channel.show", 4, 1));
        assert_eq!(Minute::highs(&hour, Time(3_600_000)).unwrap().longest_wait_ms, 0);
        assert!(Minute::highs(&hour, Time(3_660_000)).is_none());
    }
}
