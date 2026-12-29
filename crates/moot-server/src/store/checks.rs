//! One writer scenario for native SQLite, PostgreSQL and local workerd. Not in distribution builds.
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
        if !same {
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
    take(1, 50)?;
    if !refused(1, 50) {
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

#[cfg(test)]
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
