//! Both action lists check the viewer again in the transaction that supplies the names.
use moot_api::{Action, ApiError, List, ListActions, Role, Time, UserRef};

use crate::access::ADMINS;
use crate::directory;
use crate::identity::{Caller, SignedIn};
use crate::input::Page;
use crate::store::{self, Transaction};

pub struct ActionPage {
    page: Page,
    user: Option<UserRef>,
}

impl ActionPage {
    pub fn of(input: ListActions) -> Result<Self, ApiError> {
        Ok(Self { page: Page::of(input.limit, input.cursor.as_deref())?, user: input.user })
    }

    pub fn server(self, tx: &Transaction, me: &SignedIn, now: Time) -> store::Result<List<Action>> {
        directory::still_admin(tx, me, now)?;
        self.list(tx, None, now)
    }

    pub fn workspace(self, tx: &Transaction, caller: &Caller, now: Time) -> store::Result<List<Action>> {
        let viewer = store::rights(tx, caller, now)?;
        if viewer.role == Role::Member {
            return Err(viewer.refusal(ADMINS).into());
        }
        self.list(tx, Some(viewer.id), now)
    }

    fn list(self, tx: &Transaction, viewer: Option<i64>, now: Time) -> store::Result<List<Action>> {
        let items = store::actions(tx, viewer, self.user, self.page.after, self.page.most(), now)?;
        Ok(self.page.list(items, |one| one.id))
    }
}
