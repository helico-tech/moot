-- workspace/0002_files.sql
CREATE TABLE files (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,      -- rows are really removed; an old link must not reach a new file
  user_id    INTEGER NOT NULL REFERENCES users (id), -- the uploader
  message_id INTEGER REFERENCES messages (id),       -- null until attached
  position   INTEGER NOT NULL DEFAULT 0,             -- its place on the message: as message.send names them
  name       TEXT    NOT NULL,
  type       TEXT    NOT NULL,                       -- decided by the server (section 7)
  size       INTEGER NOT NULL,
  sha256     TEXT    NOT NULL,                       -- 64 lower-case hex digits: where the bytes are
  width      INTEGER,                                -- a picture, as the browser measured it
  height     INTEGER,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX files_message ON files (message_id) WHERE message_id IS NOT NULL;
CREATE INDEX files_loose ON files (created_at) WHERE message_id IS NULL;
CREATE INDEX files_sha256 ON files (sha256);
ALTER TABLE users ADD COLUMN avatar_file_id INTEGER REFERENCES files (id);

CREATE VIRTUAL TABLE messages_fts USING fts5 (
  text, content = 'messages', content_rowid = 'id', tokenize = 'unicode61 remove_diacritics 2'
);
CREATE TRIGGER messages_fts_insert AFTER INSERT ON messages BEGIN
  INSERT INTO messages_fts (rowid, text) VALUES (new.id, new.text);
END;
CREATE TRIGGER messages_fts_update AFTER UPDATE OF text ON messages BEGIN
  INSERT INTO messages_fts (messages_fts, rowid, text) VALUES ('delete', old.id, old.text);
  INSERT INTO messages_fts (rowid, text) VALUES (new.id, new.text);
END;
CREATE TRIGGER messages_fts_delete AFTER DELETE ON messages BEGIN
  INSERT INTO messages_fts (messages_fts, rowid, text) VALUES ('delete', old.id, old.text);
END;
INSERT INTO messages_fts (messages_fts, rank) VALUES ('secure-delete', 1);  -- the words of a deleted message go from the file too
INSERT INTO messages_fts (messages_fts) VALUES ('rebuild');  -- messages written before this version
