mod common;

use common::make;

#[test]
fn runs() {
    common::setup();
    make();
}
