//! The Claude Code plugin: its hooks and the files that run them.

mod common;

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use common::Scratch;
use loomgraph::hook::{pre_tool_use, refresh, session_start};
use serde_json::{Value, json};

fn event(cwd: &Path, session: &str, tool: &str, input: &Value) -> String {
    json!({
        "session_id": session,
        "cwd": cwd,
        "hook_event_name": "PreToolUse",
        "tool_name": tool,
        "tool_input": input,
    })
    .to_string()
}

fn told(marks: &Path, event: &str) -> bool {
    match pre_tool_use(event.as_bytes(), marks) {
        Some(answer) => {
            let answer: Value = serde_json::from_str(&answer).unwrap();
            let out = &answer["hookSpecificOutput"];
            assert_eq!(out["hookEventName"], "PreToolUse");
            assert!(
                out["additionalContext"]
                    .as_str()
                    .unwrap()
                    .contains("loomgraph query")
            );
            true
        }
        None => false,
    }
}

#[test]
fn the_agent_is_told_once_a_session_when_it_searches_code() {
    let repo = Scratch::new();
    let marks = Scratch::new();
    let src = repo.0.join("src");
    let grep = json!({ "pattern": "save" });

    assert!(told(&marks.0, &event(&src, "s1", "Grep", &grep)));
    assert!(!told(&marks.0, &event(&src, "s1", "Grep", &grep)), "once");
    assert!(!told(
        &marks.0,
        &event(&src, "s1", "Read", &json!({ "file_path": "src/a.rs" }))
    ));

    let mut subagent: Value = serde_json::from_str(&event(&src, "s1", "Grep", &grep)).unwrap();
    subagent["agent_id"] = json!("a7");
    assert!(told(&marks.0, &subagent.to_string()), "a subagent too");

    let read = |file: &str| json!({ "file_path": repo.0.join(file) });
    assert!(told(
        &marks.0,
        &event(&src, "s2", "Read", &read("src/a.rs"))
    ));
    assert!(!told(
        &marks.0,
        &event(&src, "s3", "Read", &read("README.md"))
    ));
    assert!(!told(
        &marks.0,
        &event(&src, "s3", "Bash", &json!({ "command": "git status" }))
    ));
    assert!(told(
        &marks.0,
        &event(
            &src,
            "s3",
            "Bash",
            &json!({ "command": "cd src && rg save" })
        )
    ));
}

#[test]
fn outside_a_project_the_agent_is_not_told() {
    let dir = Scratch::new();
    std::fs::remove_dir(dir.0.join(".git")).unwrap();
    let marks = Scratch::new();
    let grep = event(&dir.0, "s1", "Grep", &json!({ "pattern": "x" }));
    assert!(!told(&marks.0, &grep));
}

#[test]
fn a_session_in_a_project_starts_told_of_the_graph_and_with_it_up_to_date() {
    let repo = Scratch::new();
    repo.save("src/a.rs", "fn one() {}\n", 1);
    let start = json!({ "session_id": "s1", "cwd": repo.0.join("src"), "source": "startup" });
    let answer: Value =
        serde_json::from_str(&session_start(start.to_string().as_bytes()).unwrap()).unwrap();
    assert_eq!(
        answer["hookSpecificOutput"]["hookEventName"],
        "SessionStart"
    );
    assert!(
        answer["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("loomgraph explain")
    );
    assert!(
        !repo.0.join("loomgraph-out").exists(),
        "the session doesn't wait for a build"
    );
    refresh(start.to_string().as_bytes());
    assert!(repo.0.join("loomgraph-out/graph.json").is_file());

    let elsewhere = Scratch::new();
    std::fs::remove_dir(elsewhere.0.join(".git")).unwrap();
    let start = json!({ "session_id": "s2", "cwd": elsewhere.0 });
    assert!(session_start(start.to_string().as_bytes()).is_none());
}

/// The agent sees neither the build's stderr nor a file it never parsed:
/// "no node is named" would be all it hears of one.
#[test]
fn the_agent_is_told_what_the_last_build_left_unread() {
    let repo = Scratch::new();
    repo.save("src/a.rs", "fn one() {}\n", 1);
    repo.save("src/big.rs", &"// filler\n".repeat(120_000), 1);
    let start = json!({ "session_id": "s1", "cwd": repo.0 });
    let context = |answer: Option<String>| -> String {
        let answer: Value = serde_json::from_str(&answer.unwrap()).unwrap();
        answer["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let before = context(session_start(start.to_string().as_bytes()));
    assert!(!before.contains("unread"), "{before}");

    refresh(start.to_string().as_bytes());
    let note = "left 1 file unread";
    let after = context(session_start(start.to_string().as_bytes()));
    assert!(after.contains(note), "{after}");
    let marks = Scratch::new();
    let grep = event(&repo.0, "s1", "Grep", &json!({ "pattern": "x" }));
    let nudge = context(pre_tool_use(grep.as_bytes(), &marks.0));
    assert!(nudge.contains(note), "{nudge}");
}

#[test]
fn a_session_of_antigravity_is_told_in_its_own_form() {
    let repo = Scratch::new();
    repo.save("src/a.rs", "fn one() {}\n", 1);
    let start = json!({
        "conversationId": "c1",
        "workspacePaths": [repo.0],
        "hookEventName": "SessionStart",
        "cwd": repo.0.join("src"),
    });
    let answer: Value =
        serde_json::from_str(&session_start(start.to_string().as_bytes()).unwrap()).unwrap();
    assert_eq!(answer.as_object().unwrap().len(), 1, "{answer}");
    // Its MCP server runs loomgraph by its full path; a bare `loomgraph` in
    // a shell may not be on PATH.
    let told = answer["injectSteps"][0]["systemMessage"]["systemMessage"]
        .as_str()
        .unwrap();
    assert!(
        told.contains("MCP server") && told.contains("`explain`"),
        "{told}"
    );
    assert!(!told.contains("`loomgraph "), "{told}");

    let elsewhere = Scratch::new();
    std::fs::remove_dir(elsewhere.0.join(".git")).unwrap();
    let start = json!({ "conversationId": "c2", "cwd": elsewhere.0 });
    assert!(session_start(start.to_string().as_bytes()).is_none());

    // Without `cwd`, the folder of the workspace, wherever the hook runs.
    let start = json!({ "conversationId": "c3", "workspacePaths": [repo.0] });
    let mut child = Command::new(env!("CARGO_BIN_EXE_loomgraph"))
        .args(["hook", "session-start"])
        .current_dir(&elsewhere.0)
        .env_remove("CLAUDE_PROJECT_DIR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(start.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("injectSteps"),
        "{out:?}"
    );
}

/// The plugin's directory in the repository.
fn plugin() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../plugin"))
}

fn json_file(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn every_hook_of_the_plugin_is_a_command_this_program_runs() {
    let repo = Scratch::new();
    let cache = Scratch::new();
    let hooks = json_file(&plugin().join("hooks/hooks.json"));
    let mut commands = vec![];
    for (name, groups) in hooks["hooks"].as_object().unwrap() {
        for group in groups.as_array().unwrap() {
            for hook in group["hooks"].as_array().unwrap() {
                commands.push((name.clone(), hook["command"].as_str().unwrap().to_owned()));
            }
        }
    }
    assert_eq!(commands.len(), 3, "{commands:?}");
    for (name, command) in commands {
        let args: Vec<&str> = command
            .strip_prefix("loomgraph ")
            .unwrap_or_else(|| panic!("{command} doesn't run loomgraph"))
            .split(' ')
            .collect();
        let mut child = Command::new(env!("CARGO_BIN_EXE_loomgraph"))
            .args(&args)
            .env("XDG_CACHE_HOME", &cache.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let input =
            event(&repo.0, "s1", "Grep", &json!({ "pattern": "x" })).replace("PreToolUse", &name);
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "{command}: {out:?}");
        assert!(out.stderr.is_empty(), "{command}: {out:?}");
        if !out.stdout.is_empty() {
            let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(answer["hookSpecificOutput"]["hookEventName"], *name);
        }
    }
}

#[test]
fn the_plugin_has_the_programs_version_and_the_marketplace_lists_it() {
    let manifest = json_file(&plugin().join(".claude-plugin/plugin.json"));
    assert_eq!(manifest["name"], "loomgraph");
    assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"));
    let market = json_file(&plugin().join("../.claude-plugin/marketplace.json"));
    assert_eq!(market["plugins"][0]["name"], "loomgraph");
    assert_eq!(market["plugins"][0]["source"], "./plugin");
    assert_eq!(
        market["plugins"][0]["description"], manifest["description"],
        "one description"
    );
    assert!(plugin().join("skills/loomgraph/SKILL.md").is_file());
}
