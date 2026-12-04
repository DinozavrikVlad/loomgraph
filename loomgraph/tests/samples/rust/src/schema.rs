pub const SCHEMA: &str = "CREATE TABLE notes (id int);\nCREATE VIEW recent AS SELECT * FROM notes;";

/// Mentions CREATE TABLE in a comment only, so no table.
pub fn none() {}
