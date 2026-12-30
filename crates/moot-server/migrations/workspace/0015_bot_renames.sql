-- One private receipt for a bot renamed by its old handle. Neither digest is an alias.
CREATE TABLE bot_renames (
  bot_id   INTEGER PRIMARY KEY REFERENCES users (id),
  by_id    INTEGER NOT NULL REFERENCES users (id),
  selector BLOB    NOT NULL UNIQUE CHECK (length(selector) = 32),
  proof    BLOB    NOT NULL CHECK (length(proof) = 32)
) STRICT;
CREATE INDEX bot_renames_by ON bot_renames (by_id);
