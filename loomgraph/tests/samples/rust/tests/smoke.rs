#[test]
fn opens() {
    sample::open(&sample::util::clean(" a "));
    std::fs::write("a", "").ok();
}
