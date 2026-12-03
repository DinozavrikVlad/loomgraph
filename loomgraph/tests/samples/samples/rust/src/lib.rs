mod store;
pub mod util;

use crate::store::Store;
pub use store::*;
pub use util::clean;

pub trait Named {
    fn name(&self) -> String;
}

pub fn open(path: &str) -> Store {
    let store = Store::new(clean(path));
    store.save();
    store
}

impl Named for Store {
    fn name(&self) -> String {
        self.path.clone()
    }
}

macro_rules! twice {
    ($e:expr) => {
        $e;
        $e
    };
}

pub const LIMIT: usize = 10;

pub fn both() {
    twice!(open("a"));
}

macro_rules! getter {
    ($t:ty) => {
        fn wipe(&self) -> $t {
            Default::default()
        }
    };
}
