//! The crate's own comment belongs to no item.
/// Keeps the ledger on disk.
#[derive(Debug)]
pub struct Ledger;

impl Ledger {
    /// Writes every entry, oldest first.
    pub fn flush(&self) {}

    // A plain comment counts too.
    pub fn close(&self) {}
}

/// A blank line below, so it names nothing.

pub fn orphan() {}

/// Ограничение частоты: ключ по адресу клиента. gate: Russian sample text that query must match
pub const RATE_KEY: &str = "ip";
