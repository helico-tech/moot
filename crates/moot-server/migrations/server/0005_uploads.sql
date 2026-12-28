-- Only startup can choose the upload store. An upgrade leaves the choice open.
CREATE TABLE upload_binding (
  id       INTEGER PRIMARY KEY CHECK (id = 1),
  location TEXT    NOT NULL,
  identity TEXT    NOT NULL,
  ready    INTEGER NOT NULL DEFAULT 0 CHECK (ready IN (0, 1))  -- 0 until the store's ownership is confirmed
) STRICT;
