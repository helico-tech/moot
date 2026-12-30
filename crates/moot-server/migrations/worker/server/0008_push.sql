-- Set before the message RPC. Only a confirmed empty queue clears the wake.
ALTER TABLE workspaces ADD COLUMN push_due INTEGER;
ALTER TABLE workspaces ADD COLUMN push_after INTEGER NOT NULL DEFAULT 0;
CREATE TRIGGER push_cancel AFTER UPDATE OF generation, incarnation ON workspaces
WHEN NEW.generation <> OLD.generation OR NEW.incarnation IS NOT OLD.incarnation BEGIN
    UPDATE workspaces SET push_due = NULL, push_after = 0 WHERE id = NEW.id;
END;
