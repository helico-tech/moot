-- Turned off for all browsers of its person: contract.md, section 4, "push". Nothing goes there, and its browser hears so when it comes again.
ALTER TABLE push_subscriptions ADD COLUMN off INTEGER NOT NULL DEFAULT 0;
