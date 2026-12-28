-- A workspace must not silently open with a different server's uploads, or switch back to local files.
CREATE TABLE upload_namespace (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  prefix TEXT NOT NULL
) STRICT;

-- Remote files with the same digest share one object. Local files need no row.
CREATE TABLE upload_objects (
  sha256     TEXT PRIMARY KEY,
  object_key TEXT NOT NULL UNIQUE
) STRICT, WITHOUT ROWID;
