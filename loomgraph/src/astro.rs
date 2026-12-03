//! An Astro component as the TSX a parser can read: the frontmatter, the
//! bodies of `<script>` tags and the `{…}` expressions of the template stay,
//! everything else becomes spaces, so lines and columns still match the
//! file. The template's component tags (`<Header />`) and the classes its
//! `class` attributes name come out separately: as markup they can't be
//! parsed.

/// A component tag in the template: `Header` in `<Header />`, or `Icons`
/// and `Check` in `<Icons.Check />`.
#[derive(Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub owner: Option<String>,
    pub line: u32,
}

/// The readable TSX of `source`, the component tags of its template and
/// the classes of its `class` attributes, each named without its dot.
#[must_use]
pub fn script(source: &str) -> (String, Vec<Tag>, Vec<Tag>) {
    let mut s = Scan {
        src: source.as_bytes(),
        out: source.as_bytes().to_vec(),
        at: 0,
        tags: vec![],
        classes: vec![],
    };
    s.frontmatter();
    s.template();
    // Only ASCII bytes were replaced, by ASCII bytes.
    let text = String::from_utf8(s.out).unwrap_or_default();
    (text, s.tags, s.classes)
}

struct Scan<'a> {
    src: &'a [u8],
    out: Vec<u8>,
    at: usize,
    tags: Vec<Tag>,
    classes: Vec<Tag>,
}

impl Scan<'_> {
    fn rest(&self) -> &[u8] {
        &self.src[self.at.min(self.src.len())..]
    }

    /// Blanks `from..to`, keeping line breaks. Bytes of a multibyte
    /// character are blanked one by one, which keeps every offset.
    fn blank(&mut self, from: usize, to: usize) {
        for b in &mut self.out[from..to.min(self.src.len())] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
    }

    fn line(&self, at: usize) -> u32 {
        let lines = self.src[..at].split(|&b| b == b'\n').count();
        u32::try_from(lines).unwrap_or(u32::MAX)
    }

    /// The code between the `---` fences at the head of the file stays.
    fn frontmatter(&mut self) {
        let lead = self
            .src
            .iter()
            .take_while(|b| b.is_ascii_whitespace())
            .count();
        if !self.src[lead..].starts_with(b"---") {
            return;
        }
        let open_end = lead + 3;
        let close = self.src[open_end..]
            .windows(4)
            .position(|w| w == b"\n---")
            .map(|p| open_end + p + 1);
        let Some(close) = close else { return };
        self.blank(lead, open_end);
        self.blank(close, close + 3);
        self.at = close + 3;
    }

    fn template(&mut self) {
        let start = self.at;
        self.blank(start, self.src.len());
        while self.at < self.src.len() {
            let rest = self.rest();
            if rest.starts_with(b"<!--") {
                self.at = find(self.src, self.at, b"-->").map_or(self.src.len(), |e| e + 3);
            } else if starts_with_tag(rest, b"script") {
                self.raw("script", true);
            } else if starts_with_tag(rest, b"style") {
                self.raw("style", false);
            } else if rest.first() == Some(&b'<')
                && rest.get(1).is_some_and(u8::is_ascii_alphabetic)
            {
                self.tag();
            } else if rest.first() == Some(&b'{') {
                self.expression();
            } else {
                self.at += 1;
            }
        }
    }

    /// An opening tag: its name, if a component's, and its attribute
    /// expressions.
    fn tag(&mut self) {
        let name_start = self.at + 1;
        let name_len = self.src[name_start..]
            .iter()
            .take_while(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-' | b':'))
            .count();
        let name = String::from_utf8_lossy(&self.src[name_start..name_start + name_len]);
        if name.starts_with(|c: char| c.is_ascii_uppercase()) && !name.contains([':', '-']) {
            let mut parts: Vec<&str> = name.split('.').collect();
            let last = parts.pop().unwrap_or_default().to_owned();
            self.tags.push(Tag {
                name: last,
                owner: parts.last().map(|o| (*o).to_owned()),
                line: self.line(self.at),
            });
        }
        self.at = name_start + name_len;
        self.attributes();
    }

    /// Moves past the attributes of a tag and its `>`, keeping `{…}`.
    fn attributes(&mut self) {
        while let Some(&b) = self.src.get(self.at) {
            match b {
                b'>' => {
                    self.at += 1;
                    return;
                }
                b'"' | b'\'' => {
                    let end = self.src[self.at + 1..]
                        .iter()
                        .position(|&c| c == b)
                        .map_or(self.src.len(), |p| self.at + p + 1);
                    let head = &self.src[..self.at];
                    if head.ends_with(b"class=")
                        && head.len() > 6
                        && head[head.len() - 7].is_ascii_whitespace()
                    {
                        self.class_words(self.at + 1, end);
                    }
                    self.at = (end + 1).min(self.src.len());
                }
                b'{' => self.expression(),
                _ => self.at += 1,
            }
        }
    }

    /// The words of a `class` attribute's value at `from..to`.
    fn class_words(&mut self, from: usize, to: usize) {
        let mut line = self.line(from);
        let mut word = String::new();
        for &b in &self.src[from..to] {
            if b.is_ascii_whitespace() {
                if !word.is_empty() {
                    let name = std::mem::take(&mut word);
                    self.classes.push(Tag {
                        name,
                        owner: None,
                        line,
                    });
                }
                line += u32::from(b == b'\n');
            } else {
                word.push(char::from(b));
            }
        }
        if !word.is_empty() {
            self.classes.push(Tag {
                name: word,
                owner: None,
                line,
            });
        }
    }

    /// A `<script>` or `<style>` element. A script's body stays when it is
    /// JavaScript: no `type`, or a module.
    fn raw(&mut self, name: &str, script: bool) {
        let open = self.at;
        self.at += 1 + name.len();
        self.attributes();
        let head = String::from_utf8_lossy(&self.src[open..self.at]).to_ascii_lowercase();
        let close = format!("</{name}");
        let end = find(self.src, self.at, close.as_bytes()).unwrap_or(self.src.len());
        let js = !head.contains("type=") || head.contains("module") || head.contains("javascript");
        if script && js {
            let body = self.at;
            self.out[body..end].copy_from_slice(&self.src[body..end]);
        }
        self.at = end;
    }

    /// A `{…}` expression stays, its braces turned into `;` so that each
    /// reads as a statement of its own. One that never closes stays blank.
    fn expression(&mut self) {
        let open = self.at;
        let mut depth = 0usize;
        let mut i = open;
        while let Some(&b) = self.src.get(i) {
            match b {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth == 0 {
                        self.out[open + 1..i].copy_from_slice(&self.src[open + 1..i]);
                        self.out[open] = b';';
                        self.out[i] = b';';
                        self.at = i + 1;
                        return;
                    }
                }
                b'"' | b'\'' | b'`' => {
                    i = self.src[i + 1..]
                        .iter()
                        .position(|&c| c == b)
                        .map_or(self.src.len(), |p| i + p + 1);
                }
                _ => {}
            }
            i += 1;
        }
        self.at = self.src.len();
    }
}

fn starts_with_tag(rest: &[u8], name: &[u8]) -> bool {
    rest.first() == Some(&b'<')
        && rest.len() > name.len() + 1
        && rest[1..=name.len()].eq_ignore_ascii_case(name)
        && !rest[name.len() + 1].is_ascii_alphanumeric()
}

fn find(src: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    src.get(from..)?
        .windows(needle.len())
        .position(|w| w.eq_ignore_ascii_case(needle))
        .map(|p| from + p)
}

#[cfg(test)]
mod tests {
    use super::{Tag, script};

    #[test]
    fn keeps_code_and_lines() {
        let src = "---\nimport Card from './Card.astro';\n---\n<h1 class=\"a{b}\">{title(x)}</h1>\n<!-- {no()} -->\n<style>p { color: red }</style>\n<Icons.Check size={n} />\n<script>run();</script>\n";
        let (text, tags, classes) = script(src);
        assert_eq!(text.lines().count(), src.lines().count());
        assert_eq!(text.len(), src.len());
        assert!(text.contains("import Card from './Card.astro';"));
        assert!(text.contains(";title(x);"));
        assert!(text.contains(";n;"));
        assert!(text.contains("run();"));
        assert!(!text.contains("no()"));
        assert!(!text.contains("color"));
        assert!(!text.contains("{b}"));
        assert_eq!(
            tags,
            vec![Tag {
                name: "Check".into(),
                owner: Some("Icons".into()),
                line: 7
            }]
        );
        assert_eq!(
            classes,
            vec![Tag {
                name: "a{b}".into(),
                owner: None,
                line: 4
            }]
        );
    }

    #[test]
    fn an_unclosed_expression_stays_blank() {
        let (text, _, _) = script("<p>{open(</p>\n");
        assert!(!text.contains("open"));
    }
}
