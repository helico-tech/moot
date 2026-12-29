-- The owner is not necessarily the actor: setup makes a workspace without workspace.create.
ALTER TABLE workspaces ADD COLUMN incarnation TEXT;
ALTER TABLE workspaces ADD COLUMN first_owner INTEGER REFERENCES accounts(id);
ALTER TABLE workspaces ADD COLUMN generation INTEGER NOT NULL DEFAULT 0;
ALTER TABLE workspaces ADD COLUMN dirty INTEGER NOT NULL DEFAULT 0;
ALTER TABLE workspaces ADD COLUMN opening INTEGER NOT NULL DEFAULT 0;
ALTER TABLE workspaces ADD COLUMN purging INTEGER NOT NULL DEFAULT 0;
ALTER TABLE workspaces ADD COLUMN files_gone INTEGER NOT NULL DEFAULT 0;

-- An object waking from eviction is not a restarted installation.
CREATE TABLE cleanup_clock (
    id INTEGER PRIMARY KEY CHECK(id = 1),
    seen INTEGER NOT NULL,
    soonest INTEGER NOT NULL,
    after_id INTEGER NOT NULL DEFAULT 0
) STRICT;
