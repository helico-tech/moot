use super::channels::can_read;
use super::{
    OptionalExtension, QueryResult, Result, Row, Transaction,
    bind::params,
    files::{self, file_json},
};
use crate::mentions::Named;
use moot_api::{Message, MessagePage, ThreadState, Time};

/// What a `Message` is made from, in the order `message_of` reads it.
const MESSAGE: &str =
    "m.id, m.channel_id, m.user_id, m.text, m.thread_id, m.nonce, m.created_at, m.edited_at, m.deleted_at,
    m.reply_count, m.last_reply_at";

const SQLITE_LISTS: &str = concat!(
    "iif(m.reply_count = 0, '[]', (SELECT json_group_array(user_id ORDER BY newest DESC) FROM (
      SELECT user_id, max(id) AS newest FROM messages WHERE thread_id = m.id AND deleted_at IS NULL
      GROUP BY user_id ORDER BY newest DESC LIMIT 3))),
    (SELECT json_group_array(user_id) FROM mentions WHERE message_id = m.id AND reason IN ('user', 'channel')),
    (SELECT json_group_array(user_id) FROM mentions WHERE message_id = m.id),
    (SELECT json_group_array(json_object('emoji', emoji, 'user_ids', json(users)) ORDER BY first)
     FROM (SELECT emoji, min(created_at) AS first, json_group_array(user_id ORDER BY created_at) AS users
           FROM reactions WHERE message_id = m.id GROUP BY emoji)),
    (SELECT json_group_array(",
    file_json!(),
    " ORDER BY f.position) FROM files f WHERE f.message_id = m.id)"
);

// ARRAY(SELECT ...) gives an empty array, not null, when there are no rows.
const POSTGRES_LISTS: &str = concat!(
    "CASE WHEN m.reply_count = 0 THEN '[]' ELSE array_to_json(ARRAY(
      SELECT user_id FROM messages WHERE thread_id = m.id AND deleted_at IS NULL
      GROUP BY user_id ORDER BY max(id) DESC LIMIT 3))::text END,
    array_to_json(ARRAY(SELECT user_id FROM mentions WHERE message_id = m.id AND reason IN ('user', 'channel')
                        ORDER BY user_id))::text,
    array_to_json(ARRAY(SELECT user_id FROM mentions WHERE message_id = m.id ORDER BY user_id))::text,
    array_to_json(ARRAY(
      SELECT json_build_object('emoji', emoji, 'user_ids', array_agg(user_id ORDER BY created_at))
      FROM reactions WHERE message_id = m.id GROUP BY emoji ORDER BY min(created_at)))::text,
    array_to_json(ARRAY(SELECT ",
    file_json!(postgres),
    " FROM files f WHERE f.message_id = m.id ORDER BY f.position))::text"
);

fn message_lists(tx: &Transaction) -> &'static str {
    if tx.is_postgres() { POSTGRES_LISTS } else { SQLITE_LISTS }
}

/// A deleted one still shows when it has replies.
const SHOWN: &str = "(m.deleted_at IS NULL OR m.reply_count > 0)";

fn message_of(r: &Row) -> QueryResult<Message> {
    let time = |column| r.get::<_, Option<i64>>(column).map(|value| value.map(Time));
    Ok(Message {
        id: r.get(0)?,
        channel_id: r.get(1)?,
        user_id: r.get(2)?,
        text: r.get(3)?,
        thread_id: r.get(4)?,
        nonce: r.get(5)?,
        created_at: Time(r.get(6)?),
        edited_at: time(7)?,
        deleted_at: time(8)?,
        reply_count: r.get(9)?,
        last_reply_at: time(10)?,
        reply_user_ids: r.json(11)?,
        files: r.json::<Vec<_>>(15)?.into_iter().map(files::with_url).collect(),
        reactions: r.json(14)?,
        named_user_ids: r.json(12)?,
        for_user_ids: r.json(13)?,
    })
}

/// Its id. `thread` is the root that it answers.
pub fn add_message(
    tx: &Transaction,
    channel_id: i64,
    user_id: i64,
    text: &str,
    thread: Option<i64>,
    nonce: Option<&str>,
    now: Time,
) -> Result<i64> {
    let id: i64 = tx.query_row(
        "INSERT INTO messages (channel_id, user_id, text, thread_id, nonce, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6) RETURNING id",
        params![channel_id, user_id, text, thread, nonce, now.0],
        |r| r.get(0),
    )?;
    if thread.is_some() {
        count_replies(tx, id)?;
    }
    Ok(id)
}

/// Works out again what the root of this reply shows of its thread.
fn count_replies(tx: &Transaction, reply: i64) -> Result<()> {
    tx.execute(
        "UPDATE messages SET (reply_count, last_reply_at) =
           (SELECT count(*), max(created_at) FROM messages r WHERE r.thread_id = messages.id AND r.deleted_at IS NULL)
         WHERE id = (SELECT thread_id FROM messages WHERE id = ?1)",
        [reply],
    )?;
    Ok(())
}

/// The root of the thread that this message of the channel is in, or starts. `None` when it is somewhere else, or no longer shows.
pub fn root_of(tx: &Transaction, channel_id: i64, id: i64) -> Result<Option<i64>> {
    let sql = format!(
        "SELECT m.id FROM messages m WHERE {SHOWN}
           AND m.id = (SELECT coalesce(thread_id, id) FROM messages WHERE id = CAST(?1 AS BIGINT) AND channel_id = ?2)"
    );
    Ok(tx.prepare_cached(&sql)?.query_row(params![super::bind::comparison(id), channel_id], |r| r.get(0)).optional()?)
}

/// The same, also when that root or the message no longer shows.
pub fn thread_with(tx: &Transaction, channel_id: i64, id: i64) -> Result<Option<i64>> {
    let sql = "SELECT coalesce(thread_id, id) FROM messages WHERE id = CAST(?1 AS BIGINT) AND channel_id = ?2";
    Ok(tx.prepare_cached(sql)?.query_row(params![super::bind::comparison(id), channel_id], |r| r.get(0)).optional()?)
}

pub fn edit_message(tx: &Transaction, id: i64, text: &str, now: Time) -> Result<()> {
    tx.execute("UPDATE messages SET text = ?1, edited_at = ?2 WHERE id = ?3", params![text, now.0, id])?;
    Ok(())
}

/// Works out who a message is for, in place of what it was before: contract.md, section 6, "Who a message is for". Whoever is
/// named by handle has that reason, also when the text has `@channel`. A reply (`thread` is its root) is also for whoever wrote
/// in the thread or was named there.
pub fn set_mentions(tx: &Transaction, id: i64, thread: Option<i64>, named: &Named) -> Result<()> {
    tx.execute("DELETE FROM mentions WHERE message_id = ?1", [id])?;
    let handles = if tx.is_postgres() {
        "SELECT json_array_elements_text(?2::text::json)"
    } else {
        "SELECT value FROM json_each(?2)"
    };
    let sql = format!(
        "INSERT INTO mentions (user_id, channel_id, message_id, reason)
         WITH named (handle) AS ({handles}),
           thread (id) AS (SELECT id FROM messages WHERE id = ?4 UNION SELECT id FROM messages WHERE thread_id = ?4),
           inside (id) AS (
             SELECT user_id FROM messages WHERE id IN (SELECT id FROM thread) AND (id = ?4 OR deleted_at IS NULL)
             UNION SELECT user_id FROM mentions WHERE message_id IN (SELECT id FROM thread) AND reason = 'user')
         SELECT u.id, m.channel_id, m.id, CASE
           WHEN u.handle IN (SELECT handle FROM named) THEN 'user' WHEN c.kind = 'dm' THEN 'dm'
           WHEN ?3 AND u.kind = 'human' THEN 'channel' ELSE 'thread' END
         FROM messages m JOIN channels c ON c.id = m.channel_id
           JOIN members p ON p.channel_id = m.channel_id JOIN users u ON u.id = p.user_id
         WHERE m.id = ?1 AND u.id <> m.user_id AND u.deactivated_at IS NULL
           AND (u.handle IN (SELECT handle FROM named) OR c.kind = 'dm' OR (?3 AND u.kind = 'human')
                OR u.id IN (SELECT id FROM inside))"
    );
    tx.prepare_cached(&sql)?.execute(params![id, serde_json::to_string(&named.handles)?, named.channel, thread])?;
    Ok(())
}

/// The row stays, without its text, its reactions and its files, and is for nobody any more. The thread that a reply was in counts
/// what is left. Gives the sha256 of each file: the bytes go once this is committed.
pub fn delete_message(tx: &Transaction, id: i64, now: Time) -> Result<Vec<String>> {
    tx.execute("UPDATE messages SET text = '', deleted_at = ?1 WHERE id = ?2", params![now.0, id])?;
    tx.execute("DELETE FROM mentions WHERE message_id = ?1", [id])?;
    tx.execute("DELETE FROM reactions WHERE message_id = ?1", [id])?;
    count_replies(tx, id)?;
    files::remove_files_of(tx, id)
}

/// What the thread of a reply is now. A message that stands in the channel itself has none to tell of.
pub fn thread_of(tx: &Transaction, message: &Message) -> Result<Option<ThreadState>> {
    let Some(id) = message.thread_id else { return Ok(None) };
    let Message { reply_count, last_reply_at, reply_user_ids, .. } = self::message(tx, id)?;
    Ok(Some(ThreadState { id, reply_count, last_reply_at, reply_user_ids }))
}

/// The one that somebody sent with this nonce.
pub fn message_with_nonce(tx: &Transaction, user_id: i64, nonce: &str) -> Result<Option<Message>> {
    let sql = format!("SELECT {MESSAGE}, {} FROM messages m WHERE m.user_id = ?1 AND m.nonce = ?2", message_lists(tx));
    Ok(tx.prepare_cached(&sql)?.query_row(params![user_id, nonce], message_of).optional()?)
}

/// The channel that a message is in, also when it is a reply or deleted.
pub fn channel_of_message(tx: &Transaction, id: i64) -> Result<Option<i64>> {
    let sql = "SELECT channel_id FROM messages WHERE id = CAST(?1 AS BIGINT)";
    Ok(tx.prepare_cached(sql)?.query_row([super::bind::comparison(id)], |r| r.get(0)).optional()?)
}

/// How many somebody can read in a channel, replies too.
pub fn message_count(tx: &Transaction, channel_id: i64) -> Result<u32> {
    let sql = "SELECT count(*) FROM messages WHERE channel_id = ?1 AND deleted_at IS NULL";
    Ok(tx.prepare_cached(sql)?.query_row([channel_id], |r| r.get(0))?)
}

/// The newest one of a channel, replies and deleted ones too. 0 when there is none.
pub fn newest_message(tx: &Transaction, channel_id: i64) -> Result<i64> {
    let sql = "SELECT coalesce(max(id), 0) FROM messages WHERE channel_id = ?1";
    Ok(tx.prepare_cached(sql)?.query_row([channel_id], |r| r.get(0))?)
}

/// One message as everybody sees it.
pub fn message(tx: &Transaction, id: i64) -> Result<Message> {
    let sql = format!("SELECT {MESSAGE}, {} FROM messages m WHERE m.id = ?1", message_lists(tx));
    Ok(tx.prepare_cached(&sql)?.query_row([id], message_of)?)
}

/// The same, when it still shows and this person can read its channel.
pub fn message_for(tx: &Transaction, id: i64, user_id: i64) -> Result<Option<Message>> {
    let sql =
        format!("SELECT {MESSAGE}, {} FROM messages m WHERE m.id = CAST(?1 AS BIGINT) AND {SHOWN}", message_lists(tx));
    let found = tx.prepare_cached(&sql)?.query_row([super::bind::comparison(id)], message_of).optional()?;
    let Some(message) = found else { return Ok(None) };
    Ok(can_read(tx, message.channel_id, user_id)?.then_some(message))
}

/// Which messages of a channel: contract.md, section 6, "message.list". The id is a place; there need not be a message.
#[derive(Debug, Clone, Copy)]
pub enum Part {
    Newest,
    Before(i64),
    After(i64),
    Around(i64),
}

/// The messages that stand in the channel itself, or the replies to one of them, its `thread`.
pub fn messages(tx: &Transaction, channel_id: i64, thread: Option<i64>, part: Part, limit: u32) -> Result<MessagePage> {
    // So many up to a place, and so many after it.
    let (place, older, newer) = match part {
        Part::Newest => (None, limit, 0),
        Part::Before(id) => (Some(id.saturating_sub(1)), limit, 0),
        Part::After(id) => (Some(id), 0, limit),
        Part::Around(id) => (Some(id), limit.div_ceil(2), limit / 2),
    };
    let (list, of) = match thread {
        Some(root) => (root, "m.thread_id = ?1"),
        None => (channel_id, "m.channel_id = ?1 AND m.thread_id IS NULL"),
    };
    let from = format!("FROM messages m WHERE {of} AND {SHOWN}");
    let bound = place.map(super::bind::comparison);
    let read = |sql: &str, count: u32| -> Result<Vec<Message>> {
        let sql = format!("SELECT {MESSAGE}, {} {from} {sql} LIMIT ?3", message_lists(tx));
        let mut found = tx.prepare_cached(&sql)?;
        Ok(found.query_map(params![list, bound, count], message_of)?.collect::<QueryResult<_>>()?)
    };
    let mut items = read("AND m.id <= coalesce(CAST(?2 AS BIGINT), 9223372036854775807) ORDER BY m.id DESC", older)?;
    items.reverse();
    items.extend(read("AND m.id > CAST(?2 AS BIGINT) ORDER BY m.id", newer)?);

    let there_is = |sql: &str, id: i64| -> Result<bool> {
        Ok(tx
            .prepare_cached(&format!("SELECT 1 {from} AND m.id {sql} CAST(?2 AS BIGINT) LIMIT 1"))?
            .exists(params![list, super::bind::comparison(id)])?)
    };
    let has_older = match items.first() {
        Some(first) => there_is("<", first.id)?,
        None => match place {
            Some(id) => there_is("<=", id)?,
            None => false,
        },
    };
    let has_newer = match items.last().map(|last| last.id).or(place) {
        Some(id) => there_is(">", id)?,
        None => false,
    };
    let count = items.len() as u32;
    let root = thread.map(|id| message(tx, id)).transpose()?;
    Ok(MessagePage { items, count, limit, has_older, has_newer, root })
}

/// What to look for: contract.md, section 6, "Search queries".
#[derive(Debug)]
pub struct Search {
    /// From `fts_query`.
    pub words: Vec<(String, bool)>,
    pub channel: Option<i64>,
    pub author: Option<i64>,
    /// Included; `to` is not.
    pub from: Option<Time>,
    pub to: Option<Time>,
    /// Only messages with a lower id.
    pub before: Option<i64>,
}

/// Each part and whether its last word is a prefix. Quotes never reach a part.
pub fn fts_query(typed: &str) -> Option<Vec<(String, bool)>> {
    // FTS5 stops reading at a NUL. A phone types curly quotes.
    let typed: String = typed.chars().filter(|c| c.is_whitespace() || !c.is_control()).collect();
    let typed = typed.replace(['“', '”', '„'], "\"");
    let balanced = typed.matches('"').count() / 2 * 2;
    let mut parts = Vec::new();
    for (i, piece) in typed.split('"').enumerate() {
        // Between two quotes are the odd ones. A lone quote at the end opens nothing.
        if i % 2 == 1 && i < balanced {
            parts.push((piece.to_owned(), false));
        } else {
            parts.extend(piece.split_whitespace().map(|word| (word.to_owned(), true)));
        }
    }
    parts.retain(|(part, _)| part.chars().any(char::is_alphanumeric));
    parts.truncate(10);
    (!parts.is_empty()).then_some(parts)
}

fn sqlite_query(parts: &[(String, bool)]) -> String {
    parts
        .iter()
        .map(|(part, prefix)| format!("\"{part}\"{}", if *prefix { "*" } else { "" }))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The messages with these words in the channels that this person can read (the rule of `readable`), the newest first.
pub fn search(tx: &Transaction, user_id: i64, search: &Search, most: u32) -> Result<Vec<Message>> {
    let Search { words, channel, author, from, to, before } = search;
    if tx.is_postgres() {
        // Bound parts are literal text, never tsquery operators or LIKE patterns. A space on each side
        // matches whole words. Drop the trailing space for a prefix, but never for a quoted phrase.
        let sql = format!(
            "WITH parts AS MATERIALIZED (
               SELECT ' ' || moot_words(part->>0) || CASE WHEN (part->>1)::boolean THEN '' ELSE ' ' END AS needle
               FROM json_array_elements(?1::text::json) part)
             SELECT {MESSAGE}, {POSTGRES_LISTS} FROM messages m JOIN channels c ON c.id = m.channel_id
             WHERE m.id < coalesce(?2, 9223372036854775807) AND m.deleted_at IS NULL
               AND (c.kind = 'public' OR EXISTS (SELECT 1 FROM members p WHERE p.channel_id = c.id AND p.user_id = ?3))
               AND (?4::bigint IS NULL OR c.id = ?4) AND (?5::bigint IS NULL OR m.user_id = ?5)
               AND (?6::bigint IS NULL OR m.created_at >= ?6) AND (?7::bigint IS NULL OR m.created_at < ?7)
               AND NOT EXISTS (SELECT 1 FROM parts WHERE strpos(m.search_text, needle) = 0)
             ORDER BY m.id DESC LIMIT ?8"
        );
        let parts = serde_json::to_string(words)?;
        let values = params![parts, before, user_id, channel, author, from.map(|at| at.0), to.map(|at| at.0), most];
        return Ok(tx.prepare_cached(&sql)?.query_map(values, message_of)?.collect::<QueryResult<_>>()?);
    }
    // The index gives the messages in this order, so that only one page of them is read. In the order of `m.id` SQLite would read
    // and sort all; and with a plain JOIN it may begin at the channel, and look up each of its messages in the index.
    let sql = format!(
        "SELECT {MESSAGE}, {SQLITE_LISTS} FROM messages_fts CROSS JOIN messages m ON m.id = messages_fts.rowid CROSS JOIN channels c ON c.id = m.channel_id
         WHERE messages_fts MATCH ?1 AND messages_fts.rowid < coalesce(CAST(?2 AS BIGINT), 9223372036854775807) AND m.deleted_at IS NULL
           AND (c.kind = 'public' OR EXISTS (SELECT 1 FROM members p WHERE p.channel_id = c.id AND p.user_id = ?3))
           AND (?4 IS NULL OR c.id = ?4) AND (?5 IS NULL OR m.user_id = ?5)
           AND (?6 IS NULL OR m.created_at >= CAST(?6 AS BIGINT)) AND (?7 IS NULL OR m.created_at < CAST(?7 AS BIGINT))
         ORDER BY messages_fts.rowid DESC LIMIT ?8"
    );
    let words = sqlite_query(words);
    let values = params![
        words,
        before.map(super::bind::comparison),
        user_id,
        channel,
        author,
        from.map(|at| super::bind::comparison(at.0)),
        to.map(|at| super::bind::comparison(at.0)),
        most
    ];
    Ok(tx.prepare_cached(&sql)?.query_map(values, message_of)?.collect::<QueryResult<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::fts_query;

    #[test]
    fn what_is_typed_becomes_strings() {
        for (typed, query) in [
            ("deploy", r#""deploy"*"#),
            (r#"deploy "on friday""#, r#""deploy"* "on friday""#),
            (r#""on friday"soon"#, r#""on friday" "soon"*"#),
            // Curly ones, as a phone types them.
            ("“on friday” soon", r#""on friday" "soon"*"#),
            // A lone quote is dropped.
            (r#"say "hello"#, r#""say"* "hello"*"#),
            (r#""a b" c "d e"#, r#""a b" "c"* "d"* "e"*"#),
            (r#"""a"#, r#""a"*"#),
            // No operators, columns or stars.
            ("a OR NOT b*", r#""a"* "OR"* "NOT"* "b*"*"#),
            ("NEAR(a b, 2) text:c ^d", r#""NEAR(a"* "b,"* "2)"* "text:c"* "^d"*"#),
            ("tab\tand\nline a\0b", r#""tab"* "and"* "line"* "ab"*"#),
            ("- 5 🎉 é 会", r#""5"* "é"* "会"*"#),
            ("1 2 3 4 5 6 7 8 9 10 11", r#""1"* "2"* "3"* "4"* "5"* "6"* "7"* "8"* "9"* "10"*"#),
        ] {
            assert_eq!(super::sqlite_query(&fts_query(typed).unwrap()), query, "{typed}");
        }
        for typed in ["", " ", "\"", "\"\"", "*", "\" - \"", "🎉", "\0", "()"] {
            assert_eq!(fts_query(typed), None, "{typed}");
        }
    }
}
