-- Server never stores an endpoint. A watch precedes the Workspace commit, so even
-- a lost reply leaves a way to find the browser when its session ends.
CREATE TABLE push_watch (
    workspace INTEGER NOT NULL,
    session INTEGER NOT NULL,
    due INTEGER NOT NULL,
    PRIMARY KEY (workspace, session)
) STRICT, WITHOUT ROWID;
CREATE INDEX push_watch_due ON push_watch(workspace, due, session);

-- One recovery deadline per object, independent of delivery reservations.
CREATE TABLE push_cleanup (
    workspace INTEGER PRIMARY KEY,
    due INTEGER NOT NULL,
    retry INTEGER NOT NULL DEFAULT 0,
    after_id INTEGER,
    through_id INTEGER
) STRICT;
CREATE INDEX push_cleanup_due ON push_cleanup(max(due, retry), workspace);
CREATE INDEX push_open ON workspaces(id) WHERE deleted_at IS NULL;
INSERT INTO push_cleanup(workspace, due, after_id)
    SELECT id, 0, 0 FROM workspaces WHERE deleted_at IS NULL AND ready;

-- Restoring also recovers watches for sessions that ended during closure.
CREATE TRIGGER push_restore AFTER UPDATE OF opening ON workspaces
WHEN OLD.opening AND NOT NEW.opening AND NEW.deleted_at IS NULL BEGIN
    INSERT INTO push_cleanup(workspace, due, after_id) VALUES (NEW.id, 0, 0)
    ON CONFLICT(workspace) DO UPDATE SET due = 0, retry = 0, after_id = 0, through_id = NULL;
END;

-- directory::room bounds the open set, including reservations, to ten.
-- Look up a single watch per open workspace, never all former memberships.
CREATE TRIGGER push_retire AFTER DELETE ON sessions BEGIN
    UPDATE push_watch SET due = 0 WHERE (workspace, session) IN
        (SELECT id, OLD.id FROM workspaces INDEXED BY push_open WHERE deleted_at IS NULL);
END;
CREATE TRIGGER push_retired AFTER UPDATE OF due ON push_watch WHEN NEW.due = 0 BEGIN
    UPDATE push_cleanup SET due = 0 WHERE workspace = NEW.workspace;
END;
