-- A subscription id can be reused. A queued notification or a late 410 must never follow it.
CREATE TABLE push_browsers (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    subscription_id INTEGER NOT NULL UNIQUE
) STRICT;
INSERT INTO push_browsers(subscription_id) SELECT id FROM push_subscriptions WHERE NOT off;

CREATE TABLE push_queue (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message_id INTEGER NOT NULL,
    browser INTEGER NOT NULL REFERENCES push_browsers(id) ON DELETE CASCADE,
    UNIQUE(browser, message_id)
) STRICT;
CREATE TRIGGER push_insert AFTER INSERT ON push_subscriptions BEGIN
    DELETE FROM push_browsers WHERE subscription_id = NEW.id;
    INSERT INTO push_browsers(subscription_id) SELECT NEW.id WHERE NOT NEW.off;
END;
CREATE TRIGGER push_change AFTER UPDATE ON push_subscriptions BEGIN
    DELETE FROM push_browsers WHERE subscription_id = OLD.id;
    INSERT INTO push_browsers(subscription_id) SELECT NEW.id WHERE NOT NEW.off;
END;
CREATE TRIGGER push_remove AFTER DELETE ON push_subscriptions BEGIN
    DELETE FROM push_browsers WHERE subscription_id = OLD.id;
END;
CREATE TRIGGER push_cancel AFTER UPDATE OF generation, incarnation ON workspace
WHEN NEW.generation <> OLD.generation OR NEW.incarnation IS NOT OLD.incarnation BEGIN
    DELETE FROM push_queue;
END;
