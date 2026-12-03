mod common;

use common::make;
use core_lib::Counter;

macro_rules! check {
    ($name:ident, $fun:expr) => {
        #[test]
        fn $name() {
            $fun(Counter::new());
        }
    };
}

#[test]
fn runs() {
    common::setup();
    make();
}

check!(bumps, |mut c: Counter| {
    c.bump();
    common::setup();
});
