CREATE INDEX files_loose_user ON files (user_id) INCLUDE (id, size) WHERE message_id IS NULL;
CREATE INDEX users_avatar ON users (avatar_file_id) WHERE avatar_file_id IS NOT NULL;
