CREATE TABLE posts (
    id bigserial PRIMARY KEY,
    author_id bigint NOT NULL,
    team_id bigint REFERENCES "Teams" ON DELETE CASCADE,
    body text,
    CONSTRAINT posts_author FOREIGN KEY (author_id) REFERENCES Users (id)
);

CREATE INDEX posts_by_author ON posts (author_id);

CREATE FUNCTION post_count(uid bigint) RETURNS bigint
    LANGUAGE sql
    AS 'SELECT count(*) FROM posts WHERE author_id = uid';

CREATE VIEW authors AS
    SELECT u.id, u.email, post_count(u.id) AS posts
    FROM users u
    JOIN posts p ON p.author_id = u.id;
