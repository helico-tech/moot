-- Reactivation keeps the user id, but must not revive grants from an earlier membership.
ALTER TABLE users ADD COLUMN membership_epoch INTEGER NOT NULL DEFAULT 0;
CREATE TRIGGER end_membership AFTER UPDATE OF deactivated_at ON users
WHEN OLD.deactivated_at IS NULL AND NEW.deactivated_at IS NOT NULL
BEGIN
  UPDATE users SET membership_epoch = membership_epoch + 1 WHERE id = NEW.id;
END;
