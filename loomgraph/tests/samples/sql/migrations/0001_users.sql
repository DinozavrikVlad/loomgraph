CREATE TABLE users (
    id bigserial PRIMARY KEY,
    email text NOT NULL
);

CREATE TABLE "Teams" (
    id bigserial PRIMARY KEY,
    owner_id bigint NOT NULL REFERENCES users (id)
);
