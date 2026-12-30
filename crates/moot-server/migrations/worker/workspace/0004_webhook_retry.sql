-- tries counts failures until success. Only failures of this event count towards its next delay.
ALTER TABLE webhooks ADD COLUMN retry_seq INTEGER;
ALTER TABLE webhooks ADD COLUMN retry_stage INTEGER NOT NULL DEFAULT 0;

-- Delivery, pass-over and cleanup all move the cursor in the same transaction.
CREATE TRIGGER webhook_retry_reset AFTER UPDATE OF cursor_seq ON webhooks
WHEN NEW.cursor_seq >= OLD.retry_seq OR NEW.cursor_seq < OLD.cursor_seq
BEGIN
  UPDATE webhooks SET retry_seq = NULL, retry_stage = 0 WHERE id = NEW.id;
END;
