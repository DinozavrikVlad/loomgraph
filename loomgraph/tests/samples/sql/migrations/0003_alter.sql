ALTER TABLE users ADD COLUMN name text;
INSERT INTO "Teams" (owner_id) SELECT id FROM users;
