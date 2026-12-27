ALTER TABLE workspace ADD COLUMN server_id INTEGER;  -- workspaces.id and .address in server.db, for the answers and the addresses of
ALTER TABLE workspace ADD COLUMN address   TEXT;     -- files. Null in a folder of before 0.7.0, until the server has opened it
