pub fn clean(path: &str) -> String {
    path.trim().to_owned()
}

/// Each function reads its own `LIMIT`.
pub fn limited(text: &str) -> &str {
    const LIMIT: usize = 8;
    &text[..text.len().min(LIMIT)]
}

pub fn padded(text: &str) -> String {
    const LIMIT: usize = 4;
    text.repeat(LIMIT)
}

mod checks {
    const MARK: char = '#';

    pub fn marked(text: &str) -> bool {
        text.starts_with(MARK)
    }
}
