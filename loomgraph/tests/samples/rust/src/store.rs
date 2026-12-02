use serde_json::Value;
use std::fs;

pub struct Store {
    pub path: String,
}

impl Store {
    pub fn new(path: String) -> Self {
        Self { path }
    }

    pub fn save(&self) {
        self.write();
        fs::write(&self.path, "").ok();
    }

    fn write(&self) {
        let _ = Value::Null;
    }
}

pub fn wipe() {}

#[cfg(test)]
mod tests {
    use super::Store;

    #[test]
    fn saves() {
        Store::new(String::new()).save();
    }
}
