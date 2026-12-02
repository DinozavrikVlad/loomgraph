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

    pub fn id(&self) -> u32 {
        0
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

pub fn describe(store: &Store) -> String {
    format!("{} {:?}", store.path, Store::new(String::new()).path)
}

pub fn check() {
    debug_assert!(matches!(wipe(), ()));
}

pub fn joined(path: &std::path::Path) {
    assert!(path.join("x").exists(), "{}", describe(&Store::new(String::new())));
}

pub fn pid() -> String {
    format!("{}", std::process::id())
}
