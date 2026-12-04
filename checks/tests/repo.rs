//! What must not get into the repository, in any tracked file or commit
//! message: text in Russian outside the Russian README, a path into
//! somebody's home folder, and tool signatures. And the facts written down
//! in several files, which must agree. Review misses these; a test does not.

use std::path::Path;
use std::process::Command;

/// The only files written in Russian: the Russian README, and the words a
/// Russian question is searched without.
const RUSSIAN: &[&str] = &["README.ru.md", "loomgraph/src/stopwords-ru.txt"];

/// Cyrillic that belongs where it is: `(file, text)`. The link to the
/// Russian README, and Russian words the tests of word matching and
/// anchors take as examples.
const CYRILLIC_DATA: &[(&str, &str)] = &[
    ("README.md", "Русский"),
    ("loomgraph/src/query.rs", "сессию"),
    ("loomgraph/src/query.rs", "сессии"),
    ("loomgraph/src/query.rs", "проекты"),
    ("loomgraph/src/query.rs", "проектов"),
    ("loomgraph/src/query.rs", "решает"),
    ("loomgraph/src/query.rs", "решение"),
    ("loomgraph/src/doc.rs", "Что берём и что нет"),
    ("loomgraph/src/doc.rs", "что-берём-и-что-нет"),
    (
        "loomgraph/tests/samples/comments/src/lib.rs",
        "Ограничение частоты: ключ по адресу клиента.",
    ),
    (
        "loomgraph/tests/samples/comments.graph",
        "ограничение частоты ключ адресу клиента",
    ),
    ("loomgraph/tests/languages.rs", "ключ по адресу клиента"),
];

/// Home folders the examples and the test data are allowed to name.
const SAMPLE_USERS: &[&str] = &["ana", "you", "user", "runner"];

/// Signatures that tools add to commits and files.
const SIGNATURES: &[&str] = &["Co-Authored-By", "Generated with", "\u{1f916}"];

const THIS_FILE: &str = "checks/tests/repo.rs";

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("the crate sits in the repository root")
}

fn git(args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(root())
        .output()
        .expect("git runs");
    assert!(out.status.success(), "git {args:?} failed");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Tracked files with their text. This file is left out: it has to spell
/// what it looks for. A file deleted from the working tree is skipped; any
/// other file that can't be read as UTF-8 fails the checks, so text in
/// another encoding can't pass them unread.
fn tracked() -> Vec<(String, String)> {
    let listed = git(&["ls-files", "-z"]);
    // Outside this repository's own tree, as in an unpacked source archive
    // inside another repository, git lists nothing or another tree's files
    assert!(
        listed.split('\0').any(|name| name == THIS_FILE),
        "git doesn't list this repository's files here"
    );
    let deleted = git(&["ls-files", "-z", "--deleted"]);
    let deleted: Vec<&str> = deleted.split('\0').collect();
    let mut files = vec![];
    let mut unread = vec![];
    for name in listed.split('\0') {
        if name.is_empty() || name == THIS_FILE || deleted.contains(&name) {
            continue;
        }
        match std::fs::read_to_string(root().join(name)) {
            Ok(text) => files.push((name.to_owned(), text)),
            Err(error) => unread.push(format!("{name}: {error}")),
        }
    }
    assert!(
        unread.is_empty(),
        "files the checks can't read: {unread:#?}"
    );
    files
}

fn read(name: &str) -> String {
    std::fs::read_to_string(root().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn has_cyrillic(text: &str) -> bool {
    text.chars().any(|c| ('\u{400}'..='\u{52f}').contains(&c))
}

/// The user a path names after `marker` (`/Users/`, `/home/`, `\Users\`), if
/// the line has such a path and the user is not a sample one.
fn real_home<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    line.match_indices(marker).find_map(|(at, _)| {
        let rest = &line[at + marker.len()..];
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_' || c == '.'))
            .unwrap_or(rest.len());
        let user = &rest[..end];
        (!user.is_empty() && !SAMPLE_USERS.contains(&user)).then_some(user)
    })
}

#[test]
fn russian_stays_in_the_russian_readme() {
    let mut found = vec![];
    for (name, text) in tracked() {
        if RUSSIAN.contains(&name.as_str()) {
            continue;
        }
        for (n, line) in text.lines().enumerate() {
            let mut line = line.to_owned();
            for (file, data) in CYRILLIC_DATA {
                if *file == name {
                    line = line.replace(data, "");
                }
            }
            if has_cyrillic(&line) {
                found.push(format!("{name}:{}", n + 1));
            }
        }
    }
    assert!(found.is_empty(), "Cyrillic text: {found:#?}");
}

#[test]
fn no_path_leads_into_a_real_home() {
    let mut found = vec![];
    for (name, text) in tracked() {
        for (n, line) in text.lines().enumerate() {
            for marker in ["/Users/", "/home/", "\\Users\\", "\\\\Users\\\\"] {
                if let Some(user) = real_home(line, marker) {
                    found.push(format!("{name}:{}: {marker}{user}", n + 1));
                }
            }
        }
    }
    assert!(found.is_empty(), "home paths: {found:#?}");
}

#[test]
fn the_home_check_tells_a_real_user_from_a_sample_one() {
    assert_eq!(real_home("/home/ana/src", "/home/"), None);
    assert_eq!(real_home("/home/bob/src", "/home/"), Some("bob"));
    assert_eq!(real_home("C:\\Users\\eve\\x", "\\Users\\"), Some("eve"));
}

#[test]
fn files_carry_no_tool_signature() {
    let found: Vec<String> = tracked()
        .into_iter()
        .filter(|(_, text)| SIGNATURES.iter().any(|mark| text.contains(mark)))
        .map(|(name, _)| name)
        .collect();
    assert!(found.is_empty(), "tool signatures in: {found:#?}");
}

#[test]
fn commit_messages_carry_no_russian_and_no_signature() {
    let log = git(&["log", "--format=%H%n%B%x00"]);
    let commits: Vec<&str> = log
        .split('\0')
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect();
    assert!(!commits.is_empty(), "no commit to read");
    let found: Vec<&str> = commits
        .into_iter()
        .filter(|message| {
            has_cyrillic(message) || SIGNATURES.iter().any(|mark| message.contains(mark))
        })
        .map(|message| message.lines().next().unwrap_or_default())
        .collect();
    assert!(found.is_empty(), "commits to reword: {found:#?}");
}

/// The `version` of the `[package]` table in a Cargo.toml.
fn package_version(manifest: &str) -> Option<String> {
    let mut table = "";
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            table = line;
        } else if table == "[package]"
            && let Some(value) = line.strip_prefix("version")
            && let Some(value) = value.trim_start().strip_prefix('=')
        {
            return Some(value.trim().trim_matches('"').to_owned());
        }
    }
    None
}

/// The newest entry of the changelog names the program's version, or
/// `Unreleased` while there is no release yet (version 0.0.0).
#[test]
fn the_changelog_names_the_version() {
    let version = package_version(&read("loomgraph/Cargo.toml"))
        .expect("loomgraph/Cargo.toml has a [package] version");
    let newest = read("CHANGELOG.md")
        .lines()
        .find_map(|line| line.strip_prefix("## "))
        .and_then(|heading| heading.split_whitespace().next())
        .unwrap_or_default()
        .to_owned();
    let want = if version == "0.0.0" {
        "Unreleased"
    } else {
        version.as_str()
    };
    assert_eq!(newest, want, "loomgraph is {version}");
}

/// The anchor GitHub gives a Markdown heading: lower case, spaces as
/// hyphens, other punctuation dropped.
fn anchor(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            c if c.is_alphanumeric() || c == '-' || c == '_' => Some(c),
            _ => None,
        })
        .collect()
}

/// The anchors of the headings in a Markdown text, outside code blocks.
fn anchors(text: &str) -> Vec<String> {
    let mut fenced = false;
    let mut found = vec![];
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        } else if !fenced && let Some(heading) = line.strip_prefix('#') {
            found.push(anchor(heading.trim_start_matches('#').trim()));
        }
    }
    found
}

/// The anchors that `text` links to after `prefix`, as in `](#install`.
fn links_after(text: &str, prefix: &str) -> Vec<String> {
    text.match_indices(prefix)
        .map(|(at, _)| {
            let rest = &text[at + prefix.len()..];
            let end = rest
                .find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '_'))
                .unwrap_or(rest.len());
            rest[..end].to_owned()
        })
        .collect()
}

/// The two READMEs link to each other on their first line, and a link to a
/// part of a README lands on the one heading of that part: GitHub gives a
/// repeated heading the anchor of the first one.
#[test]
fn readmes_link_to_each_other_and_to_one_heading() {
    let mut wrong = vec![];
    for (readme, other) in [("README.md", "README.ru.md"), ("README.ru.md", "README.md")] {
        let text = read(readme);
        let first = text.lines().next().unwrap_or_default();
        if !first.contains(&format!("]({other})")) {
            wrong.push(format!("{readme}: the first line doesn't link to {other}"));
        }
        let found = anchors(&text);
        for (n, name) in found.iter().enumerate() {
            if found[..n].contains(name) {
                wrong.push(format!("{readme}: two headings #{name}"));
            }
        }
        for link in links_after(&text, "](#") {
            if !found.contains(&link) {
                wrong.push(format!("{readme}: no heading for #{link}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn anchors_are_the_ones_github_gives() {
    assert_eq!(
        anchor("What it reads and writes"),
        "what-it-reads-and-writes"
    );
    assert_eq!(anchor("Install `loomgraph`"), "install-loomgraph");
    assert_eq!(anchor("Известные ограничения"), "известные-ограничения");
    assert_eq!(anchors("# a\n```\n# b\n```\n## C d"), ["a", "c-d"]);
}
