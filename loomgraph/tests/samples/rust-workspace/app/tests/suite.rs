mod common;
#[path = "suite/part.rs"]
mod part;

#[test]
fn all() {
    part::piece();
}
