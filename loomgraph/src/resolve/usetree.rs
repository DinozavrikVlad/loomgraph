//! Rust `use` trees read as the paths they name.

/// The paths a Rust `use` tree names, each with its `as` alias:
/// `a::{b, c::{d as e}}` → `a::b`, `a::c::d as e`. `self` inside braces
/// names the module before them.
pub(super) fn expand_use(text: &str) -> Vec<(Vec<String>, Option<String>)> {
    let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = vec![];
    expand(&text, &[], &mut out);
    out
}

fn expand(text: &str, prefix: &[String], out: &mut Vec<(Vec<String>, Option<String>)>) {
    let text = text.trim().trim_start_matches("::");
    // Broken code can put `}` first: then the text stays as it is.
    if let (Some(open), Some(close)) = (text.find('{'), text.rfind('}'))
        && open < close
    {
        let mut base = prefix.to_vec();
        base.extend(segments(text[..open].trim_end_matches(':')));
        for part in split_top(&text[open + 1..close]) {
            expand(part, &base, out);
        }
        return;
    }
    let (path, alias) = match text.split_once(" as ") {
        Some((p, a)) => (p, Some(a.trim().to_owned())),
        None => (text, None),
    };
    let mut all = prefix.to_vec();
    all.extend(segments(path));
    if all.last().is_some_and(|s| s == "self") {
        all.pop();
    }
    if !all.is_empty() {
        out.push((all, alias));
    }
}

pub(super) fn segments(path: &str) -> impl Iterator<Item = String> + '_ {
    path.split("::")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Splits on the commas that are not inside braces.
fn split_top(text: &str) -> Vec<&str> {
    let mut parts = vec![];
    let mut depth = 0usize;
    let mut start = 0;
    for (at, c) in text.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            ',' if depth == 0 => {
                parts.push(&text[start..at]);
                start = at + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[start..]);
    parts.into_iter().filter(|p| !p.trim().is_empty()).collect()
}

#[cfg(test)]
mod tests {
    use super::expand_use;

    fn paths(text: &str) -> Vec<String> {
        expand_use(text)
            .into_iter()
            .map(|(s, a)| match a {
                Some(a) => format!("{} as {a}", s.join("::")),
                None => s.join("::"),
            })
            .collect()
    }

    #[test]
    fn use_trees_expand_to_paths() {
        assert_eq!(paths("std::io"), ["std::io"]);
        assert_eq!(
            paths("crate::a::{self, b, c::{d as e, *}}"),
            [
                "crate::a",
                "crate::a::b",
                "crate::a::c::d as e",
                "crate::a::c::*"
            ]
        );
        assert_eq!(paths("super::x as y"), ["super::x as y"]);
    }

    #[test]
    fn a_closing_brace_before_the_opening_one_is_left_unexpanded() {
        assert_eq!(paths("a::}b{"), ["a::}b{"]);
    }
}
