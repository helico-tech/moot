//! A push needs a free place in all four groups. Both hosts scan from the oldest waiting push.
use std::{collections::HashMap, ops::Sub, time::Duration};

use crate::secrets::hash;

/// How many of one workspace can wait. When there are more, the oldest go.
pub const WAITING: usize = 1000;

/// What a push counts in. Each has only some of the places, so that there is always one left for the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Share {
    /// Each is an open connection.
    All,
    /// One of the makers of browsers.
    Service(&'static str),
    Workspace(i64),
    /// The workspace, and the user in it.
    Person(i64, i64),
}

impl Share {
    /// How many go out at once.
    fn most(self) -> usize {
        match self {
            Self::All => 32,
            Self::Service(_) => 16,
            Self::Workspace(_) => 8,
            Self::Person(..) => 4,
        }
    }
}

/// Where a push goes, and whose it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Whose {
    pub service: &'static str,
    pub workspace: i64,
    pub user: i64,
}

impl Whose {
    fn shares(self) -> [Share; 4] {
        let Self { service, workspace, user } = self;
        [Share::All, Share::Service(service), Share::Workspace(workspace), Share::Person(workspace, user)]
    }
}

#[derive(Default)]
pub struct Places(HashMap<Share, usize>);

impl Places {
    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn full(&self) -> bool {
        self.filled(Share::All)
    }

    fn filled(&self, share: Share) -> bool {
        self.0.get(&share).is_some_and(|count| *count >= share.most())
    }

    /// One full share is enough to keep this offer waiting. Prefer the narrowest one:
    /// if a person is at their limit, another person finishing in their workspace cannot help.
    pub fn blocks(&self, running: Whose, waiting: Whose) -> bool {
        waiting
            .shares()
            .into_iter()
            .rev()
            .find(|share| self.filled(*share))
            .is_some_and(|share| running.shares().contains(&share))
    }

    pub fn take(&mut self, whose: Whose) -> bool {
        if whose.shares().into_iter().any(|share| self.filled(share)) {
            return false;
        }
        for share in whose.shares() {
            *self.0.entry(share).or_default() += 1;
        }
        true
    }

    pub fn release(&mut self, whose: Whose) {
        for share in whose.shares() {
            if let Some(count) = self.0.get_mut(&share) {
                *count -= 1;
                if *count == 0 {
                    self.0.remove(&share);
                }
            }
        }
    }
}

/// The process uses a monotonic clock. The Worker supplies milliseconds since the epoch.
/// Neither host needs to retain an address to count consecutive timeouts.
pub struct Silence<T>(HashMap<[u8; 32], (u32, T)>);

impl<T> Default for Silence<T> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

const TRIES: u32 = 3;
const REST: Duration = Duration::from_secs(5 * 60);

impl<T: Copy + Ord + Sub<Output = Duration>> Silence<T> {
    fn recent(now: T, last: T) -> bool {
        now >= last && now - last < REST
    }

    pub fn rests(&self, address: &str, now: T) -> bool {
        self.0.get(&hash(address)).is_some_and(|(tries, last)| *tries >= TRIES && Self::recent(now, *last))
    }

    /// Whether this timeout starts a rest. Any answer ends it.
    pub fn note(&mut self, address: &str, answered: bool, now: T) -> bool {
        let address = hash(address);
        if answered {
            self.0.remove(&address);
            return false;
        }
        self.0.retain(|_, (_, last)| Self::recent(now, *last));
        // Bound the Server object's in-memory history even during a service outage.
        #[cfg(target_arch = "wasm32")]
        if self.0.len() >= WAITING
            && !self.0.contains_key(&address)
            && let Some(oldest) = self.0.iter().min_by_key(|(_, (_, last))| *last).map(|(key, _)| *key)
        {
            self.0.remove(&oldest);
        }
        let (tries, last) = self.0.entry(address).or_insert((0, now));
        (*tries, *last) = (tries.saturating_add(1), now);
        *tries == TRIES
    }

    #[cfg(all(test, not(target_arch = "wasm32")))]
    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_at_the_limit_waits_for_their_own_places() {
        let mut places = Places::default();
        let first = Whose { service: "a", workspace: 1, user: 1 };
        let second = Whose { user: 2, ..first };
        let other = Whose { workspace: 2, ..first };
        for out in [first, second, other, Whose { user: 2, ..other }] {
            for _ in 0..4 {
                assert!(places.take(out));
            }
        }
        assert!(places.blocks(first, first));
        assert!(!places.blocks(second, first));
        assert!(!places.blocks(other, first));
        assert!(places.blocks(second, Whose { service: "b", user: 3, ..first }));
        assert!(places.blocks(other, Whose { workspace: 3, ..first }));
        places.release(other);
        assert!(!places.blocks(other, Whose { workspace: 3, ..first }));
    }
}
