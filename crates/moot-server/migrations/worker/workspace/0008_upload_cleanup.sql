-- Index just the unsent files, so an arbitrary number of avatars cannot hide the next deadline.
CREATE TABLE loose_uploads (
  file_id INTEGER PRIMARY KEY REFERENCES files(id) ON DELETE CASCADE,
  created_at INTEGER NOT NULL
) STRICT;
CREATE INDEX loose_uploads_created ON loose_uploads(created_at);
INSERT INTO loose_uploads SELECT id, created_at FROM files f WHERE message_id IS NULL
  AND NOT EXISTS (SELECT 1 FROM users WHERE avatar_file_id = f.id);
CREATE TRIGGER loose_upload AFTER INSERT ON files WHEN NEW.message_id IS NULL BEGIN
  INSERT INTO loose_uploads VALUES (NEW.id, NEW.created_at);
END;
CREATE TRIGGER sent_upload AFTER UPDATE OF message_id ON files WHEN NEW.message_id IS NOT NULL BEGIN
  DELETE FROM loose_uploads WHERE file_id = NEW.id;
END;
-- Changing the picture also removes the old file, in the same transaction.
CREATE TRIGGER avatar_upload AFTER UPDATE OF avatar_file_id ON users BEGIN
  DELETE FROM loose_uploads WHERE file_id = NEW.avatar_file_id;
END;

-- Only a staging row admits publication. Its id cannot be reissued after deletion.
CREATE TABLE upload_cleanup (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  object_key TEXT NOT NULL UNIQUE,
  generation INTEGER,
  sha256 TEXT,
  state TEXT NOT NULL CHECK(state IN ('staging', 'uncertain', 'retired')),
  attempt INTEGER NOT NULL DEFAULT 0,
  due INTEGER NOT NULL
) STRICT;
CREATE INDEX upload_cleanup_due ON upload_cleanup(due);
INSERT INTO upload_cleanup(object_key, state, due)
  SELECT object_key, 'retired', 0 FROM upload_objects o
  WHERE NOT EXISTS (SELECT 1 FROM files WHERE sha256 = o.sha256);
DELETE FROM upload_objects WHERE object_key IN (SELECT object_key FROM upload_cleanup);
