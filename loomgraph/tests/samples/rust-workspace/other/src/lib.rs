pub struct Cursor;

impl Cursor {
    pub fn next(&mut self) -> Option<u32> { // gate: named like Iterator::next on purpose
        None
    }

    pub fn join(&self) {}
}

pub fn helper() {}

pub fn from_str(_: &str) {}
