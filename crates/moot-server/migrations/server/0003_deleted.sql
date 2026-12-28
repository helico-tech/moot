-- The contract is docs/design/contract.md, section 2.
ALTER TABLE workspaces ADD COLUMN deleted_at INTEGER;  -- null: it is there. Else it is closed, and goes 14 days later
ALTER TABLE workspaces ADD COLUMN deleted_by INTEGER REFERENCES accounts (id);
