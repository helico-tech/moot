//! Whose turn it is to go out, of all the pushes that wait. One push service that says nothing, or one person with twenty
//! browsers there, holds up nobody else: contract.md, section 6, "Who is notified".

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
#[cfg(test)]
use std::time::Duration;

use tokio::time::Instant;

pub use crate::push_turns::Whose;
use crate::push_turns::{Places, Silence, WAITING};

pub struct Turns<T>(Mutex<Line<T>>);

struct Line<T> {
    /// The oldest first.
    waiting: VecDeque<(Whose, T)>,
    /// How many are out.
    out: Places,
}

impl<T> Default for Turns<T> {
    fn default() -> Self {
        Self(Mutex::new(Line { waiting: VecDeque::new(), out: Places::default() }))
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
        if out.full() {
            return None;
        }
        let at = waiting.iter().position(|(whose, _)| out.take(*whose))?;
        let (whose, one) = waiting.remove(at)?;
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
        self.turns.lock().out.release(self.whose);
    }
}

/// The addresses that did not answer: how often in a row, and when last.
#[derive(Default)]
pub struct Silent(Mutex<Silence<Instant>>);

impl Silent {
    pub fn rests(&self, address: &str, now: Instant) -> bool {
        self.lock().rests(address, now)
    }

    pub fn note(&self, address: &str, answered: bool, now: Instant) -> bool {
        self.lock().note(address, answered, now)
    }

    fn lock(&self) -> MutexGuard<'_, Silence<Instant>> {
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
