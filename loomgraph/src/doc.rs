//! What one Markdown document holds: its headings, its links and its code
//! spans. Read with a `CommonMark` parser, not a model, so the same text
//! gives the same sections. Links and code spans are not resolved here;
//! that takes the whole tree (see `resolve`).

use std::collections::HashSet;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// Whether a file is a Markdown document, by its extension.
#[must_use]
pub fn is_markdown(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, ext)| matches!(ext, "md" | "markdown" | "mdx"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The heading as it reads, formatting dropped.
    pub title: String,
    /// The anchor a link uses to point here, made the way GitHub makes it.
    pub slug: String,
    /// 1 for `#`, 6 for `######`.
    pub level: u8,
    /// The section this one sits in, as an index into `sections`.
    pub parent: Option<usize>,
    /// 1-based.
    pub line: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// The destination as written: `../plan.md#open`, `#usage`.
    pub dest: String,
    /// The section the link sits in; `None` before the first heading.
    pub from: Option<usize>,
    pub line: u32,
}

/// Text in backticks outside a link: it may name a file or a definition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    pub text: String,
    /// The section the span sits in, a heading's own span included.
    pub from: Option<usize>,
    pub line: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DocFacts {
    pub sections: Vec<Section>,
    pub links: Vec<Link>,
    pub mentions: Vec<Mention>,
}

/// The headings, links and code spans of a Markdown document. Front matter is skipped,
/// so its `---` never turns a line into a heading.
#[must_use]
pub fn read(text: &str) -> DocFacts {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_PLUSES_DELIMITED_METADATA_BLOCKS;
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let line_of = |offset: usize| -> u32 {
        let line = starts.partition_point(|&s| s <= offset);
        u32::try_from(line).unwrap_or(u32::MAX)
    };
    let mut facts = DocFacts::default();
    let mut slugs = HashSet::new();
    // The open heading: its level, first line and text so far.
    let mut heading: Option<(u8, u32, String)> = None;
    // The innermost section at each level, outermost first.
    let mut open: Vec<usize> = vec![];
    let mut metadata = false;
    let mut in_link = 0usize;
    // Code spans of the open heading, kept until its section exists.
    let mut heading_spans: Vec<Mention> = vec![];
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::MetadataBlock(_)) => metadata = true,
            Event::End(TagEnd::MetadataBlock(_)) => metadata = false,
            Event::Start(Tag::Heading { level, .. }) => {
                heading = Some((depth(level), line_of(range.start), String::new()));
            }
            Event::End(TagEnd::Heading(_)) => {
                let Some((level, line, title)) = heading.take() else {
                    continue;
                };
                let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
                if title.is_empty() {
                    heading_spans.clear();
                    continue;
                }
                while open
                    .last()
                    .is_some_and(|&s| facts.sections[s].level >= level)
                {
                    open.pop();
                }
                let slug = unique(&mut slugs, &slug(&title));
                open.push(facts.sections.len());
                facts.sections.push(Section {
                    title,
                    slug,
                    level,
                    parent: open.len().checked_sub(2).map(|at| open[at]),
                    line,
                });
                let from = open.last().copied();
                facts
                    .mentions
                    .extend(heading_spans.drain(..).map(|m| Mention { from, ..m }));
            }
            Event::Code(t) if !metadata && in_link == 0 => {
                let mention = Mention {
                    text: t.to_string(),
                    from: open.last().copied(),
                    line: line_of(range.start),
                };
                if let Some((_, _, title)) = &mut heading {
                    title.push_str(&t);
                    heading_spans.push(mention);
                } else {
                    facts.mentions.push(mention);
                }
            }
            Event::Text(t) | Event::Code(t) if !metadata => {
                if let Some((_, _, title)) = &mut heading {
                    title.push_str(&t);
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if let Some((_, _, title)) = &mut heading {
                    title.push(' ');
                }
            }
            Event::Start(Tag::Link { dest_url, .. }) => {
                in_link += 1;
                if !dest_url.is_empty() {
                    facts.links.push(Link {
                        dest: dest_url.into_string(),
                        from: open.last().copied(),
                        line: line_of(range.start),
                    });
                }
            }
            Event::End(TagEnd::Link) => in_link = in_link.saturating_sub(1),
            _ => {}
        }
    }
    facts
}

fn depth(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

/// The anchor GitHub gives a heading: lowercase, punctuation and symbols
/// dropped, each space a hyphen. `Usage: build & query` → `usage-build--query`.
#[must_use]
pub fn slug(title: &str) -> String {
    title
        .chars()
        .flat_map(char::to_lowercase)
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .collect()
}

/// A repeated heading gets `-1`, `-2` and so on, as on GitHub.
fn unique(taken: &mut HashSet<String>, slug: &str) -> String {
    let mut candidate = slug.to_owned();
    let mut n = 0;
    while !taken.insert(candidate.clone()) {
        n += 1;
        candidate = format!("{slug}-{n}");
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::{read, slug};

    #[test]
    fn slugs_follow_github() {
        assert_eq!(slug("Usage: build & query"), "usage-build--query");
        assert_eq!(slug("`loomgraph build`"), "loomgraph-build");
        assert_eq!(slug("Что берём и что нет"), "что-берём-и-что-нет");
        assert_eq!(slug("API v2.0 (beta)"), "api-v20-beta");
    }

    #[test]
    fn sections_nest_by_level_and_repeats_get_a_number() {
        let facts = read("---\ntitle: x\n---\n# A\n## B\n### C\n## B\n# D\n");
        let got: Vec<(&str, &str, Option<usize>, u32)> = facts
            .sections
            .iter()
            .map(|s| (s.title.as_str(), s.slug.as_str(), s.parent, s.line))
            .collect();
        assert_eq!(
            got,
            [
                ("A", "a", None, 4),
                ("B", "b", Some(0), 5),
                ("C", "c", Some(1), 6),
                ("B", "b-1", Some(0), 7),
                ("D", "d", None, 8),
            ]
        );
    }

    #[test]
    fn code_spans_know_their_section_and_skip_links() {
        let facts = read("`a`\n\n# Use `b`\n\n`c` and [`d`](d.md)\n\n```\ne\n```\n");
        let got: Vec<(&str, Option<usize>, u32)> = facts
            .mentions
            .iter()
            .map(|m| (m.text.as_str(), m.from, m.line))
            .collect();
        assert_eq!(got, [("a", None, 1), ("b", Some(0), 3), ("c", Some(0), 5)]);
        assert_eq!(facts.sections[0].title, "Use b");
    }

    #[test]
    fn links_know_their_section() {
        let facts = read("[top](a.md)\n\n# A\n\nSee [b](b.md#x) and [ref].\n\n[ref]: c.md\n");
        let got: Vec<(&str, Option<usize>, u32)> = facts
            .links
            .iter()
            .map(|l| (l.dest.as_str(), l.from, l.line))
            .collect();
        assert_eq!(
            got,
            [
                ("a.md", None, 1),
                ("b.md#x", Some(0), 5),
                ("c.md", Some(0), 5)
            ]
        );
    }
}
