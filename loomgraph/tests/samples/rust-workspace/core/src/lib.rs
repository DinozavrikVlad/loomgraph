mod util;

pub use util::*;

pub struct Counter {
    pub value: u32,
}

impl Counter {
    pub fn new() -> Self {
        Self { value: 0 }
    }

    pub fn open(path: &str) -> Result<Counter, String> {
        Ok(Self { value: path.len() as u32 })
    }

    pub fn bump(&mut self) {
        self.value += 1;
    }
}

pub struct Words;

impl Words {
    pub fn next(&mut self) -> Option<u32> {
        None
    }

    pub fn join(&self) {}

    pub fn len(&self) -> usize {
        0
    }
}

pub fn helper() -> u32 {
    0
}
