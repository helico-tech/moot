-- The index also holds each file's id (its rowid), for the avatar check.
CREATE INDEX files_loose_user ON files (user_id, size) WHERE message_id IS NULL;
CREATE INDEX users_avatar ON users (avatar_file_id) WHERE avatar_file_id IS NOT NULL;
