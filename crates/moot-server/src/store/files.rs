use std::collections::HashSet;

use moot_api::{ApiError, ErrorCode, File, Time};

use super::channels::can_read;
use super::{OptionalExtension, QueryResult, Result, Row, Transaction, bind::params};
use crate::text;

/// What was uploaded: the server has looked at all of it.
pub struct NewFile {
    pub name: String,
    pub kind: String,
    pub size: u64,
    /// In 64 hex digits: where the bytes are.
    pub sha256: String,
    /// Of a picture: its width and its height.
    pub shown: Option<(u16, u16)>,
}

/// A `File` in JSON. In the place of its `url` stands the address of the workspace: see [`with_url`]. A macro, so that it can stand in a constant.
macro_rules! file_json {
    () => {
        concat!("json_object", file_json!(arguments))
    };
    (postgres) => {
        concat!("json_build_object", file_json!(arguments))
    };
    (arguments) => {
        "('id', f.id, 'user_id', f.user_id, 'message_id', f.message_id, 'name', f.name,
    'type', f.type, 'size', f.size, 'width', f.width, 'height', f.height,
    'url', (SELECT address FROM workspace), 'created_at', f.created_at)"
    };
}
pub(super) use file_json;

// A standalone file is read as text. Inside a message it must stay JSON until the whole array is built.
fn file_column(tx: &Transaction) -> &'static str {
    if tx.is_postgres() { concat!(file_json!(postgres), "::text") } else { file_json!() }
}

/// Somebody's picture. It is on no message, and still not loose.
const AVATAR: &str = "EXISTS (SELECT 1 FROM users WHERE avatar_file_id = f.id)";

pub(super) fn with_url(file: File) -> File {
    File { url: file_url(&file.url, file.id, &file.name), ..file }
}

/// From the root of the server. `address` is that of the workspace.
pub(super) fn file_url(address: &str, id: i64, name: &str) -> String {
    format!("/{address}/files/{id}/{}", text::percent_encoded(name))
}

fn file_of(r: &Row) -> QueryResult<File> {
    r.json(0).map(with_url)
}

/// The most a workspace user can have waiting to be sent, even when several files share the same bytes.
pub(crate) const MAX_LOOSE_BYTES: u64 = 1_000_000_000;

/// The Worker also checks before writing to R2. Only the check inside `add_file` reserves the space.
pub fn check_upload_size(tx: &Transaction, user_id: i64, size: u64) -> Result<()> {
    let sql = format!(
        "SELECT CAST(coalesce(sum(f.size), 0) AS BIGINT) FROM files f
         WHERE f.user_id = ?1 AND f.message_id IS NULL AND NOT {AVATAR}"
    );
    let used: i64 = tx.prepare_cached(&sql)?.query_row([user_id], |r| r.get(0))?;
    if (used as u64).saturating_add(size) > MAX_LOOSE_BYTES {
        let text = "You can have up to 1 GB of unsent files here. Send or delete some files, then try again.";
        return Err(ApiError::new(ErrorCode::TooLarge, text).into());
    }
    Ok(())
}

/// Its bytes are in their place already. Count in this write so two uploads cannot take the same space.
pub fn add_file(tx: &Transaction, user_id: i64, file: &NewFile, now: Time) -> Result<File> {
    check_upload_size(tx, user_id, file.size)?;
    let (width, height) = file.shown.unzip();
    let id: i64 = tx.query_row(
        "INSERT INTO files (user_id, name, type, size, sha256, width, height, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) RETURNING id",
        params![user_id, file.name, file.kind, file.size as i64, file.sha256, width, height, now.0],
        |r| r.get(0),
    )?;
    let sql = format!("SELECT {} FROM files f WHERE id = ?1", file_column(tx));
    Ok(tx.query_row(&sql, [id], file_of)?)
}

/// A file and the sha256 of its bytes, when this person may read it: whoever can read the channel of its message, before it is
/// sent whoever uploaded it, and everybody when it is somebody's picture.
pub fn file_for(tx: &Transaction, id: i64, user_id: i64) -> Result<Option<(File, String)>> {
    let sql = format!(
        "SELECT {}, f.sha256, {AVATAR}, m.channel_id FROM files f LEFT JOIN messages m ON m.id = f.message_id
         WHERE f.id = ?1",
        file_column(tx)
    );
    let found = tx.prepare_cached(&sql)?.query_row([id], |r| Ok((file_of(r)?, r.get(1)?, r.get(2)?, r.get(3)?)));
    let Some((file, sha256, avatar, channel)) = found.optional()? else { return Ok(None) };
    let may = match channel {
        Some(channel) => can_read(tx, channel, user_id)?,
        None => avatar || file.user_id == user_id,
    };
    Ok(may.then_some((file, sha256)))
}

/// Puts files on a message, in this order. `false`: one of them is not a loose upload of this person, and then the message must not be sent.
pub fn attach(tx: &Transaction, message_id: i64, user_id: i64, files: &[i64]) -> Result<bool> {
    let sql = format!(
        "UPDATE files AS f SET message_id = ?1, position = ?4
         WHERE id = CAST(?2 AS BIGINT) AND user_id = ?3 AND message_id IS NULL AND NOT {AVATAR}"
    );
    let mut attach = tx.prepare_cached(&sql)?;
    for (id, position) in files.iter().zip(0_i64..) {
        if attach.execute(params![message_id, super::bind::comparison(*id), user_id, position])? == 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether somebody has it as their picture.
pub fn is_avatar(tx: &Transaction, id: i64) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM users WHERE avatar_file_id = ?1")?.exists([id])?)
}

/// Its bytes go when no other row names them.
pub fn remove_file(tx: &Transaction, id: i64) -> Result<()> {
    tx.execute("DELETE FROM files WHERE id = ?1", [id])?;
    Ok(())
}

/// An upload of this person that is on no message and is nobody's picture.
pub fn loose_file(tx: &Transaction, id: i64, user_id: i64) -> Result<Option<File>> {
    let sql = format!(
        "SELECT {} FROM files f WHERE id = CAST(?1 AS BIGINT) AND user_id = ?2 AND message_id IS NULL AND NOT {AVATAR}",
        file_column(tx)
    );
    Ok(tx.prepare_cached(&sql)?.query_row(params![super::bind::comparison(id), user_id], file_of).optional()?)
}

/// Whether this person uploaded it and it is still there, on a message or not.
pub fn is_upload_of(tx: &Transaction, id: i64, user_id: i64) -> Result<bool> {
    Ok(tx
        .prepare_cached("SELECT 1 FROM files WHERE id = CAST(?1 AS BIGINT) AND user_id = ?2")?
        .exists(params![super::bind::comparison(id), user_id])?)
}

/// The id of somebody's picture.
pub fn avatar_of(tx: &Transaction, user_id: i64) -> Result<Option<i64>> {
    let sql = "SELECT avatar_file_id FROM users WHERE id = ?1";
    Ok(tx.prepare_cached(sql)?.query_row([user_id], |r| r.get(0))?)
}

/// Gives somebody another picture, or none. The one before is removed, and `remove_files_of` says what comes back.
pub fn set_avatar(tx: &Transaction, user_id: i64, file: Option<i64>) -> Result<Vec<String>> {
    let old = avatar_of(tx, user_id)?.filter(|old| Some(*old) != file);
    tx.execute("UPDATE users SET avatar_file_id = ?2 WHERE id = ?1", params![user_id, file])?;
    let mut remove = tx.prepare_cached("DELETE FROM files WHERE id = ?1 RETURNING sha256")?;
    Ok(remove.query_map([old], |r| r.get(0))?.collect::<QueryResult<_>>()?)
}

/// Gives the sha256 of each: their bytes go when no other row names them.
pub(super) fn remove_files_of(tx: &Transaction, message_id: i64) -> Result<Vec<String>> {
    let mut remove = tx.prepare_cached("DELETE FROM files WHERE message_id = ?1 RETURNING sha256")?;
    Ok(remove.query_map([message_id], |r| r.get(0))?.collect::<QueryResult<_>>()?)
}

/// How long an upload waits for its message: a day.
pub(super) const LOOSE: i64 = 86_400_000;

/// What nobody sent. The same as above for their bytes.
pub fn remove_loose_files(tx: &Transaction, now: Time) -> Result<Vec<String>> {
    let sql = format!(
        "DELETE FROM files AS f WHERE message_id IS NULL AND created_at <= ?1 AND NOT {AVATAR} RETURNING sha256"
    );
    let mut remove = tx.prepare(&sql)?;
    Ok(remove.query_map([now.0 - LOOSE], |r| r.get(0))?.collect::<QueryResult<_>>()?)
}

/// Whether a row still needs these bytes.
pub fn is_named(tx: &Transaction, sha256: &str) -> Result<bool> {
    Ok(tx.prepare_cached("SELECT 1 FROM files WHERE sha256 = ?1")?.exists([sha256])?)
}

/// The sha256 of all bytes that a row needs.
pub fn all_named(tx: &Transaction) -> Result<HashSet<String>> {
    let mut all = tx.prepare("SELECT DISTINCT sha256 FROM files")?;
    Ok(all.query_map([], |r| r.get(0))?.collect::<QueryResult<_>>()?)
}
