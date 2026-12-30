-- One private receipt for a bot renamed by its old handle. Neither digest is an alias.
CREATE TABLE bot_renames (
  bot_id   BIGINT  PRIMARY KEY REFERENCES users (id),
  by_id    BIGINT  NOT NULL REFERENCES users (id),
  selector BYTEA   NOT NULL UNIQUE CHECK (length(selector) = 32),
  proof    BYTEA   NOT NULL CHECK (length(proof) = 32)
);
CREATE INDEX bot_renames_by ON bot_renames (by_id);
