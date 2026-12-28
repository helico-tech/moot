//! Whose turn it is to go out, of all the pushes that wait. One push service that says nothing, or one person with twenty
//! browsers there, holds up nobody else: contract.md, section 6, "Who is notified".

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

/// How many of one workspace can wait. When there are more, the oldest go.
pub const WAITING: usize = 1000;
/// After so many tries in a row without an answer an address rests for a while.
const TRIES: u32 = 3;
const REST: Duration = Duration::from_secs(5 * 60);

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

pub struct Turns<T>(Mutex<Line<T>>);

struct Line<T> {
    /// The oldest first.
    waiting: VecDeque<(Whose, T)>,
    /// How many are out.
    out: HashMap<Share, usize>,
}

impl<T> Default for Turns<T> {
    fn default() -> Self {
        Self(Mutex::new(Line { waiting: VecDeque::new(), out: HashMap::new() }))
    }
}

impl<T> Turns<T> {
    /// Puts these at the end, all of one workspace. Says how many of it had to go for that.
    pub fn add(&self, workspace: i64, more: impl Iterator<Item = (Whose, T)>) -> usize {
        let mut line = self.lock();
        line.waiting.extend(more);
        let count = line.waiting.iter().filter(|(whose, _)| whose.workspace == workspace).count();
        let too_many = count.saturating_sub(WAITING);
        let mut left = too_many;
        line.waiting.retain(|(whose, _)| {
            let goes = left > 0 && whose.workspace == workspace;
            left -= usize::from(goes);
            !goes
        });
        too_many
    }

    /// Drops what waits in this workspace.
    pub fn forget(&self, workspace: i64) {
        self.lock().waiting.retain(|(whose, _)| whose.workspace != workspace);
    }

    /// The oldest one for which there is a place. It is out until the first of the two is dropped.
    pub fn next(self: &Arc<Self>) -> Option<(Turn<T>, T)> {
        let mut line = self.lock();
        let Line { waiting, out } = &mut *line;
        let full = |share: &Share| out.get(share).is_some_and(|count| *count >= share.most());
        if full(&Share::All) {
            return None;
        }
        let at = waiting.iter().position(|(whose, _)| !whose.shares().iter().any(full))?;
        let (whose, one) = waiting.remove(at)?;
        for share in whose.shares() {
            *out.entry(share).or_default() += 1;
        }
        Some((Turn { turns: self.clone(), whose }, one))
    }

    fn lock(&self) -> MutexGuard<'_, Line<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A place, for as long as it is held.
pub struct Turn<T> {
    turns: Arc<Turns<T>>,
    whose: Whose,
}

impl<T> Drop for Turn<T> {
    fn drop(&mut self) {
        let mut line = self.turns.lock();
        for share in self.whose.shares() {
            if let Some(count) = line.out.get_mut(&share) {
                *count -= 1;
                if *count == 0 {
                    line.out.remove(&share);
                }
            }
        }
    }
}

/// The addresses that did not answer: how often in a row, and when last.
#[derive(Default)]
pub struct Silent(Mutex<HashMap<String, (u32, Instant)>>);

impl Silent {
    /// Whether nothing goes there for now.
    pub fn rests(&self, address: &str, now: Instant) -> bool {
        self.lock().get(address).is_some_and(|(tries, last)| *tries >= TRIES && now - *last < REST)
    }

    /// Notes how a try has ended. Whether the address rests from here on.
    pub fn note(&self, address: &str, answered: bool, now: Instant) -> bool {
        let mut all = self.lock();
        if answered {
            all.remove(address);
            return false;
        }
        all.retain(|_, (_, last)| now - *last < REST);
        let (tries, last) = all.entry(address.into()).or_insert((0, now));
        (*tries, *last) = (*tries + 1, now);
        *tries == TRIES
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<String, (u32, Instant)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whose(service: &'static str, workspace: i64, user: i64) -> Whose {
        Whose { service, workspace, user }
    }

    /// Everything that can go out now, by its number.
    fn all(turns: &Arc<Turns<usize>>) -> Vec<(Turn<usize>, usize)> {
        std::iter::from_fn(|| turns.next()).collect()
    }

    #[test]
    fn what_is_forgotten_never_goes_out() {
        let turns = Arc::new(Turns::default());
        for workspace in [1, 2] {
            turns.add(workspace, (0..6).map(|i| (whose("a", workspace, 1), i)));
        }
        let first = turns.next();
        turns.forget(1);
        assert!(first.is_some_and(|(turn, _)| turn.whose.workspace == 1));
        assert!(all(&turns).iter().all(|(turn, _)| turn.whose.workspace == 2) && turns.lock().waiting.len() == 2);
    }

    #[test]
    fn everybody_has_only_a_part_of_the_places() {
        let turns = Arc::new(Turns::default());
        // One person, with an address that never answers.
        turns.add(1, (0..20).map(|i| (whose("a", 1, 1), i)));
        let hers = all(&turns);
        assert_eq!(hers.len(), 4);
        // The others of her workspace have places left, and so have those of another one there.
        turns.add(1, (0..20).map(|i| (whose("a", 1, i as i64 + 2), i)));
        let theirs = all(&turns);
        assert_eq!(theirs.len(), 4);
        let mut out = Vec::new();
        for workspace in 2..9 {
            turns.add(workspace, (0..20).map(|i| (whose("a", workspace, i as i64), i)));
            out.extend(all(&turns));
        }
        assert_eq!(out.len(), 8, "one service has half of the places");
        for (service, workspace) in [("b", 9), ("b", 10), ("c", 11), ("c", 12)] {
            turns.add(workspace, (0..20).map(|i| (whose(service, workspace, i as i64), i)));
            out.extend(all(&turns));
        }
        assert_eq!(hers.len() + theirs.len() + out.len(), 32);
        // The first place that is free is for the oldest that may have it, and that is hers.
        drop(theirs);
        assert_eq!(all(&turns).iter().map(|(_, i)| *i).collect::<Vec<_>>(), [4, 5, 6, 7]);
        drop((hers, out));
        while !all(&turns).is_empty() {}
        assert!(turns.lock().waiting.is_empty() && turns.lock().out.is_empty());
    }

    #[test]
    fn when_too_many_wait_the_oldest_of_that_workspace_go() {
        let turns = Arc::new(Turns::default());
        assert_eq!(turns.add(2, [(whose("a", 2, 1), 7)].into_iter()), 0);
        assert_eq!(turns.add(1, (0..WAITING).map(|i| (whose("a", 1, 1), i))), 0);
        assert_eq!(turns.add(1, (0..3).map(|i| (whose("a", 1, 1), i))), 3);
        let first: Vec<_> = all(&turns).iter().map(|(_, i)| *i).collect();
        assert_eq!(first, [7, 3, 4, 5, 6]);
        assert_eq!(turns.lock().waiting.len(), WAITING - 4);
    }

    #[test]
    fn an_address_that_never_answers_rests_for_a_while() {
        let (silent, start) = (Silent::default(), Instant::now());
        let at = |seconds| start + Duration::from_secs(seconds);
        assert!(!silent.note("a", false, at(0)) && !silent.note("a", false, at(10)));
        // An answer, whatever it says, starts the count over.
        assert!(!silent.note("a", true, at(20)));
        assert!(!silent.note("a", false, at(30)) && !silent.note("a", false, at(40)));
        assert!(!silent.rests("a", at(40)));
        assert!(silent.note("a", false, at(50)));
        assert!(silent.rests("a", at(349)) && !silent.rests("b", at(50)));
        assert!(!silent.rests("a", at(350)));
        // Another one meanwhile, and nothing is kept for longer than it counts.
        assert!(!silent.note("b", false, at(400)));
        assert_eq!(silent.lock().len(), 1);
    }
}
