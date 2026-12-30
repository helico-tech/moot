//! Storage scenarios for native databases and local workerd. Not in distribution builds.
pub mod push;
pub mod upload_metadata;
pub mod webhooks;

use moot_api::{EventBody, Time, Workspace};

use super::{Error, Out, Result, Sent, Transaction};

pub fn rename(tx: &Transaction, out: &mut Out, i: usize, refusal: Error) -> Result<()> {
    let name = format!("Team {i}");
    tx.execute("UPDATE workspace SET name = ?1", [&name])?;
    let workspace = Workspace { id: 42, address: "team".into(), name, general_channel_id: 1, created_at: Time(0) };
    out.events.push(Sent::to_everyone(EventBody::WorkspaceUpdated { workspace }));
    if i == 7 {
        return Err(refusal);
    }
    Ok(())
}

#[cfg(target_arch = "wasm32")]
pub fn values(store: &super::Store) -> Result<()> {
    use super::{QueryError, bind::params};
    let max = (1_i64 << 53) - 1;
    let blob = [0_u8, 255, 0, 127];
    let text = "Café 🦀 '); DROP TABLE workspace; --";
    store.read(|tx| {
        let same = tx.query_row(
            "SELECT ?2 AS n, ?1 AS n, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9",
            params![text, blob, None::<i64>, true, false, max, -max, u32::MAX, Vec::<u8>::new()],
            |r| {
                Ok(r.get::<_, [u8; 4]>(0)? == blob
                    && r.get::<_, String>(1)? == text
                    && r.get::<_, Vec<u8>>(2)? == blob
                    && r.get::<_, Option<i64>>(3)?.is_none()
                    && r.get::<_, bool>(4)?
                    && !r.get::<_, bool>(5)?
                    && r.get::<_, i64>(6)? == max
                    && r.get::<_, i64>(7)? == -max
                    && r.get::<_, u32>(8)? == u32::MAX
                    && r.get::<_, Vec<u8>>(9)?.is_empty())
            },
        )?;
        let exact: bool = tx.query_row(
            "SELECT CAST(?1 AS BIGINT) = 9007199254740993 AND CAST(?1 AS BIGINT) <> 9007199254740992",
            [super::bind::comparison(9_007_199_254_740_993)],
            |r| r.get(0),
        )?;
        if !same || !exact {
            return Err(Error::Value);
        }
        for n in [max + 1, -max - 1, i64::MAX, i64::MIN] {
            if !matches!(tx.query_row("SELECT ?1", [n], |_| Ok(())), Err(QueryError::Value)) {
                return Err(Error::Value);
            }
        }
        for sql in ["SELECT 9007199254740993", "SELECT -9007199254740993", "SELECT 0.5", "SELECT NULL"] {
            if !matches!(tx.query_row(sql, [], |r| r.get::<_, i64>(0)), Err(QueryError::Value)) {
                return Err(Error::Value);
            }
        }
        if tx.execute("UPDATE workspace SET name = ?1 WHERE id = 1", [text])? != 1
            || tx.execute("UPDATE workspace SET name = ?1 WHERE id = 2", [text])? != 0
        {
            return Err(Error::Value);
        }
        tx.execute("CREATE TABLE never_committed(id INTEGER)", [])?;
        Ok(())
    })
}

#[cfg(target_arch = "wasm32")]
pub fn ordered(store: &super::Store) -> Result<bool> {
    let mut frames = Vec::new();
    let mut refused = false;
    store.write(
        |tx, out| {
            rename(tx, out, 1, Error::Value)?;
            rename(tx, out, 2, Error::Value)
        },
        |item| {
            if let super::Live::Event(frame) = item {
                frames.push(frame.seq);
                if frames.len() == 1 {
                    let again = store.write(|tx, out| rename(tx, out, 3, Error::Value), |_| {});
                    refused = matches!(again, Err(Error::Storage));
                }
            }
        },
    )?;
    Ok(refused && frames == [Some(1), Some(2)] && store.read(super::newest_seq)? == 2)
}

#[cfg(target_arch = "wasm32")]
pub fn search_pages(store: &super::Store) -> Result<bool> {
    use super::{Part, Search, add_message, fts_query, messages, search};
    let second = store.write(|tx, _| add_message(tx, 1, 1, "Another arrival", None, None, Time(2)), |_| {})?;
    store.read(|tx| {
        let words = fts_query("arri").ok_or(Error::Value)?;
        let mut query = Search { words, channel: None, author: None, from: None, to: None, before: None };
        let first = search(tx, 1, &query, 1)?;
        query.before = Some(second);
        let next = search(tx, 1, &query, 1)?;
        let newest = messages(tx, 1, None, Part::Newest, 1)?;
        Ok(first.len() == 1
            && first[0].id == second
            && first[0].text == "Another arrival"
            && next.len() == 1
            && next[0].id < second
            && next[0].text == "New arrival"
            && newest.items == first
            && newest.has_older
            && !newest.has_newer)
    })
}

/// Exercise the real SQL transaction at exact millisecond boundaries, without a timer.
#[cfg(target_arch = "wasm32")]
pub fn limits(store: &super::Store, resumed: bool) -> Result<bool> {
    use crate::identity::{Asks, Caller, Key};
    use moot_api::{ErrorCode, Limit, May, Role};
    let take = |token, at| {
        let caller = Caller::new(1, 1, Role::Member, Key::Token(token), May::Read, None);
        store.charge(&Asks { account: None, caller: Some(caller) }, Limit::Others, Time(at))
    };
    let refused = |token, at| matches!(take(token, at), Err(Error::Api(e)) if e.code == ErrorCode::RateLimited && e.retry_after == Some(1));
    if !resumed {
        take(2, 120_000)?;
        for _ in 0..300 {
            take(1, 120_000)?;
        }
        // The first refusal after a clock jump must commit its correction before eviction.
        return Ok(refused(1, 120_000) && refused(1, 0));
    }
    let saved = |owner: i64| {
        store.read(|tx| {
            Ok(tx.query_row("SELECT charged_at, full_at FROM rate_buckets WHERE owner = ?1", [owner], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
            })?)
        })
    };
    // Two charges with a backwards clock in between cost exactly two tokens, not the whole bucket.
    take(2, 0)?;
    if saved(2)? != (0, 100) || saved(1)? != (0, 15_000) || !refused(1, 49) {
        return Ok(false);
    }
    // Keep the 49 ms of refill across another reversal, even though full_at did not change.
    if !refused(1, 0) {
        return Ok(false);
    }
    take(1, 1)?;
    if !refused(1, 1) {
        return Ok(false);
    }
    // The second token is full. Reclaim it, but never evict a live bucket.
    take(3, 100)?;
    store.write(
        |tx, _| {
            let kept: bool =
                tx.query_row("SELECT count(*) = 2 AND min(owner) = 1 AND max(owner) = 3 FROM rate_buckets", [], |r| {
                    r.get(0)
                })?;
            if !kept {
                return Err(Error::Value);
            }
            // Old rows have no charge time. Preserve ordinary debt, but cap a far future deadline.
            tx.execute(
                "INSERT INTO rate_buckets (kind, owner, full_at) VALUES ('token', 4, 120050), ('token', 5, 150)",
                [],
            )?;
            Ok(())
        },
        |_| {},
    )?;
    take(5, 100)?;
    if saved(5)? != (100, 200) || !refused(4, 100) || saved(4)? != (100, 15_100) || !refused(4, 149) {
        return Ok(false);
    }
    take(4, 150)?;
    Ok(true)
}

#[cfg(target_arch = "wasm32")]
fn refused(result: Result<()>, seconds: u32) -> Result<()> {
    use moot_api::ErrorCode;
    match result {
        Err(Error::Api(e)) if e.code == ErrorCode::RateLimited && e.retry_after == Some(seconds) => Ok(()),
        _ => Err(Error::Value),
    }
}

/// Strict rolling windows and address buckets survive eviction and a clock correction.
#[cfg(target_arch = "wasm32")]
pub fn public_limits(store: &super::Store, resumed: bool) -> Result<()> {
    use super::{AddressLimit, account_of_token, add_session, session};
    use crate::secrets::hash;
    use moot_api::ErrorCode;
    let now = crate::Clock.now();
    let browser = |key| store.read(|tx| session(tx, &hash(key), now))?.ok_or(Error::Value);
    let ana = browser("not-a-real-session-ana")?;
    let ben = browser("not-a-real-session-ben")?;
    let cal = browser("not-a-real-session-cal")?;
    let another = "not-a-real-second-session-ana";
    let wrong = |at| store.charge_address(AddressLimit::WrongToken, [192, 0, 2, 42].into(), Time(at));
    if !resumed {
        let token = store
            .read(|tx| account_of_token(tx, None, &hash("moot_server_not-a-real-token"), now))?
            .ok_or(Error::Value)?;
        if !matches!(store.charge_report(&token, now), Err(Error::Api(e)) if e.code == ErrorCode::Forbidden) {
            return Err(Error::Value);
        }
        store.charge_report(&ana, Time(120_000))?;
        store.charge_report(&ben, Time(120_000))?;
        store.write(
            |tx, _| {
                add_session(tx, ana.id, &hash(another), None, "check", now)?;
                // Fill the remaining 998 windows without doing hundreds of credential lookups.
                tx.execute(
                    "WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i < 998)
                        INSERT INTO report_windows SELECT 1000+i, '[3600000]', 3600000 FROM n",
                    [],
                )?;
                Ok(())
            },
            |_| {},
        )?;
        for _ in 1..20 {
            store.charge_report(&ana, Time(121_000))?;
        }
        refused(store.charge_report(&cal, Time(121_000)), 3599)?;
        refused(store.charge_report(&browser(another)?, Time(121_000)), 3599)?;
        // Each new group reclaims at most eight expired entries and no live ones.
        for id in 1..=12 {
            store.charge_address(AddressLimit::Anonymous, [198, 51, 100, id].into(), Time(119_950))?;
        }
        for _ in 0..300 {
            wrong(120_000)?;
        }
        let expired: usize = store.read(|tx| {
            Ok(tx.query_row("SELECT count(*) FROM address_buckets WHERE full_at <= 120000", [], |r| r.get(0))?)
        })?;
        if expired != 4 {
            return Err(Error::Value);
        }
        refused(wrong(120_000), 1)?;
        refused(wrong(0), 1)?;
        return Ok(());
    }
    refused(wrong(49), 1)?;
    refused(wrong(0), 1)?;
    wrong(1)?;
    refused(wrong(1), 1)?;
    // The full account and a new one wait for their own earliest possible expiry.
    refused(store.charge_report(&browser(another)?, Time(0)), 3599)?;
    refused(store.charge_report(&cal, Time(3_598_999)), 1)?;
    store.charge_report(&cal, Time(3_599_000))?;
    store.charge_report(&ana, Time(3_599_000))?;
    refused(store.charge_report(&ana, Time(3_599_000)), 1)?;
    store.charge_report(&ana, Time(3_600_000))?;
    store.read(|tx| {
        if tx.query_row("SELECT count(*) FROM report_windows", [], |r| r.get::<_, usize>(0))? != 1000 {
            return Err(Error::Value);
        }
        Ok(())
    })
}

/// Use the credentials of the routing fixture on both sides of a real object restart.
#[cfg(target_arch = "wasm32")]
pub fn special_limits(store: &super::Store, resumed: bool) -> Result<()> {
    use super::{Kind, account_of_token, session, token_caller, user_of_account};
    use crate::identity::{Asks, Caller, Key};
    use crate::secrets::hash;
    use moot_api::{Limit, May};

    // Reopen with the clock two minutes behind. No free token, no extra wait, exact refill.
    let burst = |count, every: i64, take: &dyn Fn(Time) -> Result<()>| -> Result<()> {
        if !resumed {
            for _ in 0..count {
                take(Time(120_000))?;
            }
        } else {
            let seconds = ((every + 999) / 1000) as u32;
            refused(take(Time(0)), seconds)?;
            refused(take(Time(every - 1)), 1)?;
            take(Time(every))?;
            refused(take(Time(every)), seconds)?;
        }
        Ok(())
    };
    let now = crate::Clock.now();
    if store.kind() == Kind::Server {
        let browser = store.read(|tx| session(tx, &hash("not-a-real-session-ana"), now))?.ok_or(Error::Value)?;
        let program = store
            .read(|tx| account_of_token(tx, None, &hash("moot_server_not-a-real-token"), now))?
            .ok_or(Error::Value)?;
        // Both keys have id 1. A session must not have a different bucket in each workspace.
        for account in [browser, program] {
            let caller = account.session_id().map(|id| {
                Caller::new(1, if resumed { 2 } else { 1 }, moot_api::Role::Owner, Key::Session(id), May::Manage, None)
            });
            if let Some(user) = &caller {
                let make = store.write(|tx, _| tx.charge_makes(user, now), |_| {});
                if !matches!(make, Err(Error::WrongSchema))
                    || !matches!(store.charge_upload(user, now), Err(Error::WrongSchema))
                {
                    return Err(Error::Value);
                }
            }
            let asks = Asks { account: Some(account), caller };
            burst(30, 10_000, &|at| store.charge_destroys(&asks, at))?;
        }
        return Ok(());
    }

    let member = |uid, session| {
        let (id, role) = store.read(|tx| user_of_account(tx, &[uid; 16]))?.ok_or(Error::Value)?;
        Ok::<_, Error>(Caller::new(id, 1, role, Key::Session(session), May::Manage, None))
    };
    let browser = Asks { account: None, caller: Some(member(11, 1)?) };
    let token =
        store.read(|tx| token_caller(tx, 1, None, &hash("moot_not-a-real-manager"), now))?.ok_or(Error::Value)?;
    let program = Asks { account: None, caller: Some(token) };
    let asks = if resumed { &program } else { &browser };
    let caller = asks.caller()?;
    burst(30, 1000, &|at| store.charge(asks, Limit::Messages, at))?;
    burst(20, 500, &|at| store.charge(asks, Limit::Searches, at))?;
    burst(60, 1000, &|at| store.charge_upload(caller, at))?;
    // No public hook route yet. Seed incoming hooks and resolve their ids by secret.
    let hooks = [hash("not-a-real-hook-one"), hash("not-a-real-hook-two")];
    if !resumed {
        store.write(
            |tx, _| {
                tx.execute("INSERT INTO users (kind, handle, name, created_at) VALUES ('bot', 'news', 'News', 0)", [])?;
                for key in hooks {
                    tx.execute(
                        "INSERT INTO webhooks (kind, name, channel_id, user_id, hash, created_by, created_at)
                            SELECT 'incoming', 'News', 1, id, ?1, 1, 0 FROM users WHERE handle = 'news'",
                        [key],
                    )?;
                }
                Ok(())
            },
            |_| {},
        )?;
    }
    let hook = |key| store.read(|tx| Ok(tx.query_row("SELECT id FROM webhooks WHERE hash = ?1", [key], |r| r.get(0))?));
    let first = hook(hooks[0])?;
    burst(30, 1000, &|at| store.charge_hook(1, first, at))?;
    burst(30, 10_000, &|at| store.charge_destroys(&program, at))?;
    if store.charge_destroys(&browser, Time(0)).is_ok() {
        return Err(Error::Value);
    }
    let make = |at| store.write(|tx, _| tx.charge_makes(caller, at), |_| {});
    if !resumed {
        // A later failure must roll back even a successful charge.
        let failed = store.write(
            |tx, _| {
                tx.charge_makes(caller, Time(120_000))?;
                Err::<(), _>(Error::Value)
            },
            |_| {},
        );
        if !matches!(failed, Err(Error::Value)) {
            return Err(Error::Value);
        }
        burst(30, 60_000, &make)?;
        let name = store.read(super::workspace_name)?;
        let mut calls = 0;
        let failed = store.write(
            |tx, _| {
                calls += 1;
                tx.execute("UPDATE workspace SET name = 'not committed'", [])?;
                tx.charge_makes(caller, Time(0))
            },
            |_| {},
        );
        refused(failed, 60)?;
        if calls != 1 || store.read(super::workspace_name)? != name {
            return Err(Error::Value);
        }
    } else {
        // The correction at zero survived the rollback and eviction. No second rebase.
        refused(make(Time(59_999)), 1)?;
        make(Time(60_000))?;
        refused(make(Time(60_000)), 60)?;
        // The second user and hook have independent buckets even though the first are empty.
        store.charge_upload(&member(12, 2)?, Time(1000))?;
        store.charge_hook(1, hook(hooks[1])?, Time(1000))?;
    }
    Ok(())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[tokio::test]
async fn sqlite_writers_and_replay_agree_after_rollback() {
    use super::{Clock, Kind, Live, Store, events_after};
    let dir = tempfile::tempdir().unwrap();
    let open = || Store::open(&dir.path().join("moot.db"), Kind::Workspace, Clock::default()).unwrap();
    let store = open();
    let mut live = store.subscribe();
    let mut writers = tokio::task::JoinSet::new();
    for i in 0..32 {
        let store = store.clone();
        writers.spawn(async move {
            let result = store.write(move |tx, out| rename(tx, out, i, Error::Older)).await;
            if i == 7 {
                assert!(matches!(result, Err(Error::Older)));
            } else {
                result.unwrap();
            }
        });
    }
    writers.join_all().await;
    drop(store);
    let store = open();
    let mut cursor = 0;
    loop {
        let page = store.read(move |tx| events_after(tx, 1, cursor, 3)).await.unwrap().unwrap();
        for (seq, text) in page.frames {
            cursor += 1;
            let event = live.try_recv().unwrap();
            let Live::Event(frame) = event.as_ref() else { panic!("expected a frame") };
            assert_eq!(seq, cursor);
            assert_eq!((frame.seq, &frame.text), (Some(seq), &text));
        }
        assert_eq!(page.seq, cursor);
        if !page.more {
            break;
        }
    }
    assert_eq!(cursor, 31);
    assert!(live.try_recv().is_err());
}
