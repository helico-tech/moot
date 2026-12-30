//! How much somebody did in the last hour: `last_hour` in an answer, and `http.busy`. docs/design/log.md, section 3.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use moot_api::Time;

const MINUTE: i64 = 60_000;
const HOUR: usize = 60;
/// With more than this many, those of an hour ago go.
const MANY: usize = 1000;

/// By the workspace, and the token in it. Only one that works gets here, so a stranger cannot make it grow.
#[derive(Debug, Default)]
pub struct Counts(Mutex<HashMap<(i64, i64), Minutes>>);

/// One number for each minute of the last hour, at the place of the minute in its hour.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
pub struct Minutes {
    newest: i64,
    #[serde(with = "bins")]
    each: [u32; HOUR],
}

// Serde implements fixed arrays only up to length 32. Reject any other ring size on read.
mod bins {
    use super::HOUR;
    use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error};

    pub fn serialize<S: Serializer>(bins: &[u32; HOUR], serializer: S) -> Result<S::Ok, S::Error> {
        bins.as_slice().serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[u32; HOUR], D::Error> {
        Vec::deserialize(deserializer)?.try_into().map_err(|_| D::Error::custom("Expected one hour of counts"))
    }
}

impl Minutes {
    pub fn new(now: Time) -> Self {
        Self { newest: now.0.div_euclid(MINUTE), each: [0; HOUR] }
    }

    pub fn record(&mut self, now: Time) {
        self.go_to(now.0.div_euclid(MINUTE));
        let here = &mut self.each[place(self.newest)];
        *here = here.saturating_add(1);
    }

    pub fn last_hour(&mut self, now: Time) -> u32 {
        self.go_to(now.0.div_euclid(MINUTE));
        self.in_the_last(HOUR)
    }

    /// Whatever stands there is of the last hour after this.
    fn go_to(&mut self, minute: i64) {
        // When the clock goes back, it goes on in the newest one.
        let passed = minute.saturating_sub(self.newest).clamp(0, HOUR as i64);
        for n in 1..=passed {
            self.each[place(self.newest + n)] = 0;
        }
        // After a longer while all of them are empty, so any place is right.
        self.newest = self.newest.max(minute);
    }

    /// In so many minutes, this one too.
    pub fn in_the_last(&self, minutes: usize) -> u32 {
        (0..minutes.min(HOUR) as i64).map(|n| self.each[place(self.newest - n)]).fold(0, u32::saturating_add)
    }
}

fn place(minute: i64) -> usize {
    minute.rem_euclid(HOUR as i64) as usize
}

impl Counts {
    fn all(&self) -> MutexGuard<'_, HashMap<(i64, i64), Minutes>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One more. Gives how many there were in so many minutes.
    pub fn add(&self, key: (i64, i64), now: Time, minutes: usize) -> u32 {
        let (minute, mut all) = (now.0.div_euclid(MINUTE), self.all());
        if all.len() >= MANY && !all.contains_key(&key) {
            all.retain(|_, one| minute - one.newest < HOUR as i64);
        }
        let one = all.entry(key).or_insert_with(|| Minutes::new(now));
        one.record(now);
        one.in_the_last(minutes)
    }

    pub fn last_hour(&self, key: (i64, i64), now: Time) -> u32 {
        self.in_the_last(key, now, HOUR)
    }

    pub fn in_the_last(&self, key: (i64, i64), now: Time, minutes: usize) -> u32 {
        self.all().get_mut(&key).map_or(0, |one| {
            one.go_to(now.0.div_euclid(MINUTE));
            one.in_the_last(minutes)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_hour_passes() {
        let (counts, at) = (Counts::default(), |minute: i64| Time(1_798_383_046_945 + minute * MINUTE));
        assert_eq!(counts.last_hour((1, 2), at(0)), 0);
        for minute in 0..60 {
            assert_eq!(counts.add((1, 2), at(minute), 10), (minute + 1).min(10) as u32);
        }
        // Somebody else's, and the same number in another workspace.
        assert_eq!((counts.last_hour((1, 3), at(59)), counts.last_hour((2, 2), at(59))), (0, 0));
        assert_eq!(counts.last_hour((1, 2), at(59)), 60);
        assert_eq!(counts.last_hour((1, 2), at(60)), 59);
        assert_eq!(counts.last_hour((1, 2), at(100)), 19);
        assert_eq!(counts.last_hour((1, 2), at(119)), 0);
        assert_eq!(counts.add((1, 2), at(100_000), 60), 1);
        // The clock went back.
        assert_eq!(counts.add((1, 2), at(99_990), 60), 2);
    }

    #[test]
    fn who_did_nothing_for_an_hour_takes_no_room() {
        let counts = Counts::default();
        for id in 0..5000 {
            counts.add((1, id), Time(id * MINUTE), 60);
            assert!(counts.all().len() <= MANY);
        }
    }
}
