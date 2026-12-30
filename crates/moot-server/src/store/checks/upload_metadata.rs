//! The same workspace transactions on native SQLite and across a local workerd restart.
use crate::attachments;
use crate::identity::{Asks, Caller, Key};
use crate::store::uploads::{Object, key, record, retire, retire_orphan};
use crate::store::{self, Error, NewFile, NewUser, Out, Result, Transaction};
use moot_api::{ChannelKind, DeleteFile, ErrorCode, May, Noting, Role, Time};

fn file(sha: &str, size: u64) -> NewFile {
    NewFile { name: "photo.png".into(), kind: "image/png".into(), size, sha256: sha.into(), shown: Some((2, 3)) }
}

fn fresh(name: &str, missing: Option<&str>) -> Object {
    Object::Fresh { name: name.into(), missing: missing.map(str::to_owned) }
}

fn caller(id: i64) -> Caller {
    Caller::new(id, 1, Role::Member, Key::Session(id), May::Manage, None)
}

/// One write per step. In particular, do not catch a quota refusal inside its transaction.
pub fn step(tx: &Transaction, out: &mut Out, step: &str) -> Result<bool> {
    let now = Time(0);
    let photo = file("photo", 1);
    let copy = |user, object| record(tx, user, &photo, &object, now);
    match step {
        "seed" => {
            store::set_place(tx, 1, "team")?;
            for (id, handle) in [(1, "ada"), (2, "ben")] {
                let user = NewUser { account: Some([id; 16]), handle, name: handle, role: Role::Member };
                store::add_user(tx, &user, now)?;
            }
            // Synthetic sizes only. One more copy fits, even if two writers try.
            let first = copy(1, fresh("first", None))?;
            let large = record(tx, 1, &file("large", 999_999_998), &fresh("bulk", None), now)?;
            Ok(first.is_some_and(|f| f.id == 1) && large.is_some_and(|f| f.id == 2))
        }
        "copy" => Ok(copy(1, Object::Shared("first".into()))?.is_some_and(|f| f.id == 3)),
        "over-new" => Ok(record(tx, 1, &file("other", 1), &fresh("extra", None), now)?.is_some()),
        "over-repair" => Ok(copy(1, fresh("refused", Some("first")))?.is_some()),
        "rollback" => Ok(key(tx, "photo")?.as_deref() == Some("first")
            && key(tx, "other")?.is_none()
            && !store::is_named(tx, "other")?
            && retire_orphan(tx, "refused")?
            && !retire_orphan(tx, "first")?),
        "repair" => Ok(copy(2, fresh("second", Some("first")))?.is_some_and(|f| f.id == 4)),
        "restart" => {
            // A delayed check may neither share nor replace the old name after the repair.
            for stale in [Object::Shared("first".into()), fresh("late", Some("first")), fresh("late", None)] {
                if copy(2, stale)?.is_some() {
                    return Ok(false);
                }
            }
            for (user, id) in [(1, 1), (1, 3), (2, 4)] {
                let (file, sha) = attachments::find(tx, user, id)?;
                if file.size != 1 || key(tx, &sha)?.as_deref() != Some("second") {
                    return Ok(false);
                }
            }
            Ok(retire_orphan(tx, "first")? && !retire_orphan(tx, "second")? && retire(tx, "photo")?.is_none())
        }
        "attach" => {
            let private = store::add_channel(tx, ChannelKind::Private, "plans", "", 1, now)?;
            store::add_member(tx, private, 1, now)?;
            let message = store::add_message(tx, private, 1, "", None, None, now)?;
            let refused = |user, file_id, only_unsent, code| {
                let input = DeleteFile { file_id, only_unsent, sure: true };
                matches!(attachments::deletable(tx, &input, &caller(user)), Err(Error::Api(e)) if e.code == code)
            };
            if !refused(2, 1, false, ErrorCode::NotFound)
                || !store::attach(tx, message, 1, &[1])?
                || !refused(2, 1, false, ErrorCode::NotFound)
                || !refused(1, 1, true, ErrorCode::Conflict)
            {
                return Ok(false);
            }
            store::add_member(tx, private, 2, now)?;
            store::set_avatar(tx, 1, Some(3))?;
            Ok(attachments::find(tx, 2, 1)?.0.message_id == Some(message)
                && refused(2, 1, false, ErrorCode::Forbidden)
                && attachments::find(tx, 2, 3)?.0.message_id.is_none()
                && refused(1, 3, false, ErrorCode::Invalid)
                && record(tx, 1, &photo, &Object::Shared("second".into()), Time(1))?.is_some_and(|f| f.id == 5))
        }
        "expire" => {
            let mut expired = store::files::remove_loose_files(tx, Time(86_400_000))?;
            expired.sort();
            Ok(expired == ["large", "photo"]
                && retire(tx, "large")?.as_deref() == Some("bulk")
                && retire(tx, "large")?.is_none()
                && store::files::remove_loose_files(tx, Time(86_400_001))? == ["photo"]
                && retire(tx, "photo")?.is_none()
                && store::is_avatar(tx, 3)?
                && store::file_for(tx, 1, 1)?.is_some())
        }
        "delete" => {
            let asks = Asks { caller: Some(caller(1)), account: None };
            let actor = asks.actor("file.delete", Noting::ForOthers, None)?;
            let input = DeleteFile { file_id: 1, only_unsent: false, sure: true };
            let sha = attachments::delete(tx, out, &input, asks.caller()?, actor, now)?;
            Ok(sha == "photo" && retire(tx, &sha)?.is_none() && store::is_avatar(tx, 3)?)
        }
        "last" => Ok(store::newest_seq(tx)? == 1
            && store::set_avatar(tx, 1, None)? == ["photo"]
            && retire(tx, "photo")?.as_deref() == Some("second")),
        "reupload" => Ok(copy(2, Object::Shared("second".into()))?.is_none()
            && copy(1, fresh("third", None))?.is_some()
            && retire_orphan(tx, "second")?
            && !retire_orphan(tx, "third")?
            && key(tx, "photo")?.as_deref() == Some("third")),
        #[cfg(target_arch = "wasm32")]
        "last references" | "rollback removal" => {
            use store::upload_cleanup;
            let queued = |name| {
                tx.prepare("SELECT 1 FROM upload_cleanup WHERE object_key = ?1 AND state = 'retired'")?.exists([name])
            };
            // File removal must leave an attached copy alone. Removing that message then
            // removes the mapping and queues the one exact name, even on a lost reply.
            let message = store::add_message(tx, 1, 1, "", None, None, now)?;
            let Some(extra) = copy(1, Object::Shared("third".into()))? else { return Ok(false) };
            if !store::attach(tx, message, 1, &[extra.id])? {
                return Ok(false);
            }
            let asks = Asks { caller: Some(caller(1)), account: None };
            let actor = asks.actor("file.delete", Noting::ForOthers, None)?;
            let input = DeleteFile { file_id: 6, only_unsent: true, sure: true };
            let sha = attachments::delete(tx, out, &input, asks.caller()?, actor, now)?;
            upload_cleanup::retire(tx, &[sha], now)?;
            if queued("third")? || key(tx, "photo")?.as_deref() != Some("third") {
                return Ok(false);
            }
            upload_cleanup::retire(tx, &store::delete_message(tx, message, now)?, now)?;
            if step == "rollback removal" {
                return Err(Error::Storage);
            }
            let Some(picture) = copy(1, fresh("fourth", None))? else { return Ok(false) };
            store::set_avatar(tx, 1, Some(picture.id))?;
            if tx.prepare("SELECT 1 FROM loose_uploads")?.exists([])? {
                return Ok(false);
            }
            upload_cleanup::retire(tx, &store::set_avatar(tx, 1, None)?, now)?;
            let Some(loose) = copy(1, fresh("fifth", None))? else { return Ok(false) };
            let input = DeleteFile { file_id: loose.id, ..input };
            let actor = asks.actor("file.delete", Noting::ForOthers, None)?;
            let sha = attachments::delete(tx, out, &input, asks.caller()?, actor, now)?;
            upload_cleanup::retire(tx, &[sha], now)?;
            Ok(queued("third")? && queued("fourth")? && queued("fifth")? && key(tx, "photo")?.is_none())
        }
        _ => Ok(false),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[tokio::test]
async fn upload_metadata_survives_reopen() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let open = || store::Store::open(&dir.path().join("moot.db"), store::Kind::Workspace, crate::Clock::default());
    let db = open()?;
    for name in ["seed", "copy"] {
        assert!(db.write(move |tx, out| step(tx, out, name)).await?, "{name}");
    }
    for name in ["copy", "over-new", "over-repair"] {
        let result = db.write(move |tx, out| step(tx, out, name)).await;
        assert!(matches!(result, Err(Error::Api(e)) if e.code == ErrorCode::TooLarge), "{name}");
    }
    for name in ["rollback", "repair"] {
        assert!(db.write(move |tx, out| step(tx, out, name)).await?, "{name}");
    }
    drop(db);
    let db = open()?;
    for name in ["restart", "attach", "expire", "delete", "last", "reupload"] {
        assert!(db.write(move |tx, out| step(tx, out, name)).await?, "{name}");
    }
    Ok(())
}
