//! The viewer must still be a server admin when the host reads the newest problems.
use moot_api::{ApiError, List, ListProblems, Number, Problem, Time};

use crate::identity::SignedIn;
use crate::input::Page;
use crate::store::{self, Transaction};

pub struct ProblemPage {
    page: Page,
    request: Option<Number>,
}

impl ProblemPage {
    pub fn of(input: ListProblems) -> Result<Self, ApiError> {
        Ok(Self { page: Page::of(input.limit, input.cursor.as_deref())?, request: input.request })
    }

    pub fn server(
        self,
        tx: &Transaction,
        me: &SignedIn,
        now: Time,
        newest: impl FnOnce() -> store::Result<Vec<(i64, Problem)>>,
    ) -> store::Result<List<Problem>> {
        crate::directory::still_admin(tx, me, now)?;
        let page = self.page;
        let items = newest()?
            .into_iter()
            .filter(|(seq, _)| page.after == 0 || *seq < page.after)
            .filter(|(_, one)| self.request.is_none_or(|number| one.requests.contains(&number)))
            .take(page.most() as usize)
            .collect();
        let List { items, count, limit, truncated, next_cursor } = page.list(items, |(seq, _)| *seq);
        Ok(List { items: items.into_iter().map(|(_, one)| one).collect(), count, limit, truncated, next_cursor })
    }
}
