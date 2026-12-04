package store

// schema is the store's tables; a backtick string is SQL as written.
const schema = `
CREATE TABLE IF NOT EXISTS mail_messages (
	id bigint PRIMARY KEY
);

CREATE TABLE "Folders" (id int);
`
