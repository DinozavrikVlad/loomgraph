use sample::LIMIT;

#[test]
fn opens() {
    sample::open(&sample::util::clean(" a "));
    std::fs::write("a", "").ok();
    let _ = sample::LIMIT;
}

#[test]
fn limits() {
    let _ = LIMIT + 1;
}
