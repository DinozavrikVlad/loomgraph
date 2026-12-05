mod state;

use core_lib::{Counter, shout};
use serde_json::*;
use std::path::Path;

struct App {
    counter: Counter,
    backup: Option<Counter>,
}

impl App {
    fn tick(&mut self) {
        self.counter.bump();
    }
}

fn main() {
    let mut fresh = Counter::new();
    fresh.bump();
    let mut opened = Counter::open("x").unwrap();
    opened.bump();
    let mut tried = Counter::open("y").expect("opens");
    tried.bump();
    Counter::new().bump();
    let mut declared: Counter = make();
    declared.bump();
    make().bump();
    shout();
    closures(Vec::new());
    in_tokens(&mut fresh);
}

fn chain(app: &mut App) {
    app.counter.bump();
    unwrapped(app, None);
}

fn make() -> Counter {
    Counter::new()
}

fn by_parameter(counter: &mut Counter, path: &Path) {
    counter.bump();
    path.join("x");
}

fn untyped(words: &[String]) {
    let mut it = words.iter();
    it.next();
    for w in words {
        w.len();
    }
    helper();
    from_str::<u32>("1").ok();
    let mut out = String::new();
    {
        use std::fmt::Write as _;
        let _ = write!(out, "x");
    }
    let shout = |n: u32| n;
    shout(1);
    formats();
}

fn helper() {}

fn formats() -> String {
    let shout = |n: u32| n;
    format!("{}", shout(2))
}

impl state::State {
    fn go(&mut self) {
        self.counter.bump();
    }
}

fn fallible() -> std::result::Result<(), String> {
    let mut c = Counter::open("z").map_err(|e| e)?;
    c.bump();
    Ok(())
}

async fn waits() {
    let mut c = make_later().await;
    c.bump();
}

async fn make_later() -> Counter {
    Counter::new()
}

fn closures(counters: Vec<Counter>) {
    counters.into_iter().for_each(|mut c: Counter| c.bump());
}

fn unwrapped(app: &mut App, spare: Option<Counter>) { // gate: graph sample, read by loomgraph and never run
    if let Some(mut c) = spare {
        c.bump();
    }
    if let Some(b) = app.backup.as_mut() {
        b.bump();
    }
}

fn in_tokens(counter: &mut Counter) {
    let _ = format!("{:?}", counter.bump());
}

fn renamed() { // gate: graph sample, the call inside it is what it shows
    ext::ping();
}
