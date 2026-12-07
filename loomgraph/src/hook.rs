//! `loomgraph hook`: what the Claude Code plugin runs on its events. Each
//! reads the event's JSON on stdin and answers in a way that never stops the
//! agent: a hook that fails only says so on stderr.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use crate::answer;
use crate::fresh;
use crate::lang::Lang;

/// Commands that search files: the agent is looking for code the graph
/// could have pointed at.
const SEARCHES: &[&str] = &["grep", "rg", "ripgrep", "find", "fd", "ack", "ag"];

/// Marks older than this are removed, so the folder doesn't grow.
const KEEP_MARKS: Duration = Duration::from_hours(7 * 24);

const START: &str = "This project has a code graph, loomgraph. `loomgraph explain <name>` shows \
where a function, type or file is defined, what it calls and what calls it; `loomgraph query \
\"<question>\"` finds the code a question is about; `loomgraph path <a> <b>` shows how two parts \
connect. Each answers in one call what takes several searches and reads, so a question about the \
code starts there, and files are read after it for the lines to change. A subagent sent to search \
the code is told the same.";

/// [`START`] for Antigravity, which has the graph's MCP server: the server
/// runs loomgraph by its full path, a bare `loomgraph` in a shell may not be
/// on `PATH`.
const AGY_START: &str = "This project has a code graph, loomgraph, and its MCP server. The \
tool `explain` shows where a function, type or file is defined, what it calls and what calls it; \
`query` finds the code a question is about; `path` shows how two parts connect. Each answers in \
one call what takes several searches and reads, so a question about the code starts there, and \
files are read after it for the lines to change.";

const NUDGE: &str = "This project has a code graph: ask it before searching or reading its \
files. `loomgraph explain <name>` and `loomgraph query \"<question>\"` answer where something is \
defined and what calls it in one call, and bring the graph up to date first. This note comes once \
a session, and once to each subagent.";

/// `session-start`: in a project, the hook's output that tells the agent
/// about the graph before its first step, in the form of the agent that
/// asks: Claude Code, or Antigravity, whose events name the conversation in
/// camelCase. It builds nothing, so the session doesn't wait: `refresh`
/// does that in the background.
#[must_use]
pub fn session_start(input: impl Read) -> Option<String> {
    let event = read(input);
    let root = fresh::project(&folder(&event)).ok()?;
    if event.get("conversationId").is_some() {
        let told = with_unread(AGY_START, &root);
        let step = json!({ "systemMessage": { "systemMessage": told } });
        return Some(json!({ "injectSteps": [step] }).to_string());
    }
    Some(context("SessionStart", &with_unread(START, &root)))
}

/// `refresh`: brings the graph of the session's project up to date, so the
/// first question doesn't wait for a build. Outside a project it does
/// nothing.
pub fn refresh(input: impl Read) {
    let event = read(input);
    let Ok(root) = fresh::project(&folder(&event)) else {
        return;
    };
    if let Err(e) = fresh::ensure(&root) {
        eprintln!("loomgraph: {e}");
    }
}

/// `text`, and what the last build of `root` left unread, if anything.
fn with_unread(text: &str, root: &Path) -> String {
    match answer::left_unread(fresh::unread(root).len()) {
        Some(note) => format!("{text} The graph's last build {note}"),
        None => text.to_owned(),
    }
}

fn context(event: &str, text: &str) -> String {
    json!({
        "hookSpecificOutput": {
            "hookEventName": event,
            "additionalContext": text,
        }
    })
    .to_string()
}

/// `pre-tool-use`: the first time in a session that the agent searches the
/// files of a project, or reads one in a language the graph knows, the
/// answer tells it about the graph. Returns the hook's output, if any.
/// `marks` holds a file per session that was told.
#[must_use]
pub fn pre_tool_use(input: impl Read, marks: &Path) -> Option<String> {
    let event = read(input);
    if !searches(&event) {
        return None;
    }
    let root = fresh::project(&folder(&event)).ok()?;
    // A subagent has its own context: it is told once too.
    let who: String = [&event["session_id"], &event["agent_id"]]
        .iter()
        .filter_map(|v| v.as_str())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    let who = if who.is_empty() { "session" } else { &who };
    std::fs::create_dir_all(marks).ok()?;
    let mark = marks.join(who);
    // `create_new` both checks and marks: two tool calls at once tell once.
    std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(&mark)
        .ok()?;
    prune(marks);
    Some(context("PreToolUse", &with_unread(NUDGE, &root)))
}

/// Where the marks of `pre-tool-use` live: the user's cache folder.
#[must_use]
pub fn marks() -> Option<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".cache")))?;
    Some(cache.join("loomgraph").join("told"))
}

fn read(mut input: impl Read) -> Value {
    let mut text = String::new();
    let _ = input.read_to_string(&mut text);
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// The folder the agent works in: where it is now, else where the session
/// started, or Antigravity's first workspace.
fn folder(event: &Value) -> PathBuf {
    event["cwd"]
        .as_str()
        .or_else(|| event["workspacePaths"][0].as_str())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("CLAUDE_PROJECT_DIR").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Whether the tool call looks for code.
fn searches(event: &Value) -> bool {
    let input = &event["tool_input"];
    match event["tool_name"].as_str().unwrap_or_default() {
        "Grep" | "Glob" => true,
        "Read" => input["file_path"].as_str().is_some_and(|p| {
            Lang::of_file(p, std::path::Path::new(p)).is_some()
                && !p.contains(crate::build::OUT_DIR)
        }),
        "Bash" => input["command"].as_str().is_some_and(runs_search),
        _ => false,
    }
}

/// Whether a shell command runs a search program, alone or in a pipeline
/// or list: `cd src && rg foo`, `git grep foo`.
fn runs_search(command: &str) -> bool {
    command.split(['|', ';', '&', '\n', '(', ')']).any(|part| {
        let mut words = part
            .split_whitespace()
            .skip_while(|w| w.contains('=') && !w.starts_with('-'));
        let first = words.next().unwrap_or_default();
        let program = first.rsplit('/').next().unwrap_or_default();
        SEARCHES.contains(&program) || (program == "git" && words.next() == Some("grep"))
    })
}

fn prune(marks: &Path) {
    let Ok(entries) = std::fs::read_dir(marks) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age > KEEP_MARKS);
        if old {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::runs_search;

    #[test]
    fn a_search_is_found_anywhere_in_a_command() {
        for command in [
            "grep -rn foo .",
            "cd src && rg foo",
            "cat x | grep y",
            "LC_ALL=C find . -name '*.rs'",
            "/usr/bin/fd main",
            "git grep -n save",
            "(cd a; ag x)",
        ] {
            assert!(runs_search(command), "{command}");
        }
        for command in [
            "git status",
            "cargo test --test find",
            "echo grep",
            "ls -la",
            "git log --grep x",
        ] {
            assert!(!runs_search(command), "{command}");
        }
    }
}
