-- Written with the first owner, public channel, push key and initial events.
ALTER TABLE workspace ADD COLUMN incarnation TEXT;
ALTER TABLE workspace ADD COLUMN generation INTEGER NOT NULL DEFAULT 0;
ALTER TABLE workspace ADD COLUMN closed INTEGER NOT NULL DEFAULT 0;
ALTER TABLE workspace ADD COLUMN purging INTEGER NOT NULL DEFAULT 0;
