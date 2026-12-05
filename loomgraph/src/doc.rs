//! What one Markdown document holds: its headings, its links and its code
//! spans. Read with a `CommonMark` parser, not a model, so the same text
//! gives the same sections. Links and code spans are not resolved here;
//! that takes the whole tree (see `resolve`).

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/// Whether a file is a Markdown document, by its extension.
#[must_use]
pub fn is_markdown(path: &str) -> bool {
    path.rsplit_once('.')
        .is_some_and(|(_, ext)| matches!(ext, "md" | "markdown" | "mdx"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// The destination as written: `../plan.md#open`, `#usage`.
    pub dest: String,
    /// The section the link sits in; `None` before the first heading.
    pub from: Option<usize>,
    pub line: u32,
}

/// Text in backticks outside a link: it may name a file or a definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mention {
    pub text: String,
    /// The section the span sits in, a heading's own span included.
    pub from: Option<usize>,
    pub line: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocFacts {
    pub sections: Vec<Section>,
    pub links: Vec<Link>,
    pub mentions: Vec<Mention>,
}

/// Each section's own text, one per section in order: from its heading's
/// line to the line before the next heading of any level, so a change in a
/// subsection leaves the section above it as it was.
#[must_use]
pub fn bodies<'t>(text: &'t str, facts: &DocFacts) -> Vec<&'t str> {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let start_of = |line: u32| {
        let at = usize::try_from(line)
            .unwrap_or(usize::MAX)
            .saturating_sub(1);
        starts.get(at).copied().unwrap_or(text.len())
    };
    let sections = &facts.sections;
    (0..sections.len())
        .map(|at| {
            let start = start_of(sections[at].line);
            let end = sections
                .get(at + 1)
                .map_or(text.len(), |next| start_of(next.line));
            text.get(start..end.max(start)).unwrap_or_default()
        })
        .collect()
}

/// The headings, links and code spans of a Markdown document. Front matter is skipped,
/// so its `---` never turns a line into a heading. Its `title` becomes the top section
/// when the text has no `#` heading of its own, as Starlight and Astro render it; that
/// section's anchor is `_top`, the one Starlight gives the page title.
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
    // The front matter's `title` and its line, if any.
    let mut front_title: Option<(String, u32)> = None;
    let mut in_link = 0usize;
    // Code spans of the open heading, kept until its section exists.
    let mut heading_spans: Vec<Mention> = vec![];
    for (event, range) in Parser::new_ext(text, options).into_offset_iter() {
        match event {
            Event::Start(Tag::MetadataBlock(_)) => metadata = true,
            Event::Text(t) if metadata && front_title.is_none() => {
                front_title = title_in(&t).map(|(title, at)| (title, line_of(range.start) + at));
            }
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
    put_on_top(&mut facts, front_title);
    facts
}

/// The top-level `title` of front matter, YAML (`title: x`) or TOML
/// (`title = "x"`), and how many lines into the block it sits.
fn title_in(block: &str) -> Option<(String, u32)> {
    block.lines().zip(0u32..).find_map(|(line, at)| {
        let rest = line.strip_prefix("title")?.trim_start();
        let value = rest
            .strip_prefix(':')
            .or_else(|| rest.strip_prefix('='))?
            .trim();
        let value = unquote(value)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        (!value.is_empty()).then_some((value, at))
    })
}

/// A quoted value without its quotes; a plain one without a trailing comment.
fn unquote(value: &str) -> String {
    if let Some(inner) = value.strip_prefix('"').and_then(|v| v.rsplit_once('"')) {
        return inner.0.replace("\\\"", "\"").replace("\\\\", "\\");
    }
    if let Some(inner) = value.strip_prefix('\'').and_then(|v| v.rsplit_once('\'')) {
        return inner.0.replace("''", "'");
    }
    // A block scalar (`|`, `>`) spans the next lines: not read.
    if value.starts_with(['|', '>']) {
        return String::new();
    }
    value.split(" #").next().unwrap_or_default().to_owned()
}

/// Makes the front matter's title section 0, unless a `#` heading is there:
/// every heading without a parent and everything before the first heading
/// now sits in it.
fn put_on_top(facts: &mut DocFacts, front_title: Option<(String, u32)>) {
    let Some((title, line)) = front_title else {
        return;
    };
    if facts.sections.iter().any(|s| s.level == 1) {
        return;
    }
    let shift = |at: Option<usize>| Some(at.map_or(0, |at| at + 1));
    for s in &mut facts.sections {
        s.parent = shift(s.parent);
    }
    for l in &mut facts.links {
        l.from = shift(l.from);
    }
    for m in &mut facts.mentions {
        m.from = shift(m.from);
    }
    facts.sections.insert(
        0,
        Section {
            title,
            slug: "_top".to_owned(),
            level: 1,
            parent: None,
            line,
        },
    );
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

/// `docs/plan.md#open`: the file and the heading's anchor, as a link writes it.
pub(crate) fn section_id(path: &str, slug: &str) -> String {
    format!("{path}#{slug}")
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
    fn a_front_matter_title_tops_a_text_without_its_own() {
        let facts = read(
            "---\nslug: x\ntitle: \"Setup: \\\"fast\\\"\" # c\n---\nSee [a](a.md).\n\n## B\n### C\n",
        );
        let got: Vec<(&str, &str, u8, Option<usize>, u32)> = facts
            .sections
            .iter()
            .map(|s| (s.title.as_str(), s.slug.as_str(), s.level, s.parent, s.line))
            .collect();
        assert_eq!(
            got,
            [
                ("Setup: \"fast\"", "_top", 1, None, 3),
                ("B", "b", 2, Some(0), 7),
                ("C", "c", 3, Some(1), 8),
            ]
        );
        assert_eq!(facts.links[0].from, Some(0));
        assert_eq!(
            read("+++\ntitle = 'It''s'\n+++\nText\n").sections[0].title,
            "It's"
        );
        assert_eq!(
            read("---\ntitle: Plain # note\n---\n").sections[0].title,
            "Plain"
        );
    }

    #[test]
    fn a_front_matter_title_gives_way_to_a_heading() {
        let facts = read("---\ntitle: Meta\n---\n# Shown\n");
        assert_eq!(facts.sections.len(), 1);
        assert_eq!(facts.sections[0].title, "Shown");
        assert_eq!(read("---\ntitle: >\n  long\n---\n").sections, []);
        assert_eq!(read("---\nsubtitle: x\n---\n").sections, []);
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
