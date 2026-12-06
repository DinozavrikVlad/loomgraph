//! `loomgraph install` and `uninstall` against stand-ins for the agents'
//! commands, in a home folder of the test's own.
#![cfg(unix)]

mod common;

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use common::Scratch;
use serde_json::{Value, json};

/// A home with Cursor's folder and a `mcp.json` of the user's, and a `PATH`
/// of stand-ins that write their arguments to `calls`.
struct Machine {
    home: Scratch,
    bin: Scratch,
}

impl Machine {
    fn new(agents: &[&str]) -> Machine {
        let machine = Machine {
            home: Scratch::new(),
            bin: Scratch::new(),
        };
        for agent in agents {
            machine.stand_in(agent, "exit 0");
        }
        machine
    }

    fn stand_in(&self, agent: &str, then: &str) {
        let calls = self.home.0.join("calls");
        let path = self.bin.0.join(agent);
        fs::write(
            &path,
            format!(
                "#!/bin/sh\necho \"{agent} $*\" >> '{}'\n{then}\n",
                calls.display()
            ),
        )
        .unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn run(&self, command: &str) -> Output {
        Command::new(env!("CARGO_BIN_EXE_loomgraph"))
            .arg(command)
            .env_clear()
            .env("PATH", &self.bin.0)
            .env("HOME", &self.home.0)
            .output()
            .unwrap()
    }

    fn calls(&self) -> Vec<String> {
        fs::read_to_string(self.home.0.join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    fn cursor(&self) -> Value {
        let text = fs::read_to_string(self.home.0.join(".cursor/mcp.json")).unwrap();
        serde_json::from_str(&text).unwrap()
    }
}

fn exe() -> String {
    fs::canonicalize(env!("CARGO_BIN_EXE_loomgraph"))
        .unwrap()
        .display()
        .to_string()
}

#[test]
fn every_agent_found_is_connected_and_a_second_run_changes_nothing() {
    let machine = Machine::new(&["claude", "codex", "gemini", "agy"]);
    fs::create_dir_all(machine.home.0.join(".cursor")).unwrap();
    fs::write(
        machine.home.0.join(".cursor/mcp.json"),
        r#"{"mcpServers": {"other": {"command": "x"}}, "theme": 1}"#,
    )
    .unwrap();
    let plugin = machine.home.0.join(".local/share/loomgraph/claude");

    for round in 0..2 {
        let out = machine.run("install");
        assert!(out.status.success(), "round {round}: {out:?}");
        let said = String::from_utf8_lossy(&out.stdout);
        for agent in [
            "Claude Code",
            "Codex",
            "Gemini CLI",
            "Antigravity",
            "Cursor",
        ] {
            assert!(said.contains(&format!("{agent}: ")), "{said}");
        }
    }

    let exe = exe();
    let install = format!(
        "claude plugin install loomgraph --marketplace {} --scope user",
        plugin.display()
    );
    let calls = machine.calls();
    assert_eq!(
        calls.iter().filter(|c| **c == install).count(),
        2,
        "{calls:#?}"
    );
    assert!(calls.contains(&format!("codex mcp add loomgraph -- {exe} mcp")));
    assert!(calls.contains(&format!("gemini mcp add --scope user loomgraph {exe} mcp")));
    // Antigravity adds or updates the server, and installs a plugin of its
    // own form over the one before.
    assert!(calls.contains(&format!("agy mcp add loomgraph {exe} mcp")));
    let own = machine.home.0.join(".local/share/loomgraph/antigravity");
    let agy = format!("agy plugin install {}", own.display());
    assert_eq!(calls.iter().filter(|c| **c == agy).count(), 2, "{calls:#?}");
    // A second run replaces the server rather than adding it twice.
    assert!(calls.contains(&"codex mcp remove loomgraph".to_owned()));

    for (path, repo) in [
        (
            ".claude-plugin/marketplace.json",
            "../.claude-plugin/marketplace.json",
        ),
        ("plugin/hooks/hooks.json", "../plugin/hooks/hooks.json"),
        (
            "plugin/skills/loomgraph/SKILL.md",
            "../plugin/skills/loomgraph/SKILL.md",
        ),
    ] {
        let written = fs::read_to_string(plugin.join(path)).unwrap();
        let source = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(repo)).unwrap();
        assert_eq!(written, source, "{path}");
    }

    let cursor = machine.cursor();
    let keys: Vec<&String> = cursor.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["mcpServers", "theme"], "the user's order stays");
    let servers: Vec<&String> = cursor["mcpServers"].as_object().unwrap().keys().collect();
    assert_eq!(servers, ["other", "loomgraph"]);
    assert_eq!(cursor["mcpServers"]["loomgraph"]["command"], exe.as_str());
    assert_eq!(cursor["mcpServers"]["loomgraph"]["args"][0], "mcp");
}

#[test]
fn uninstall_takes_back_what_install_did() {
    let machine = Machine::new(&["claude", "codex", "gemini", "agy"]);
    fs::create_dir_all(machine.home.0.join(".cursor")).unwrap();
    assert!(machine.run("install").status.success());

    let out = machine.run("uninstall");
    assert!(out.status.success(), "{out:?}");
    let calls = machine.calls();
    for call in [
        "claude plugin uninstall loomgraph@loomgraph --scope user --json",
        "claude plugin marketplace remove loomgraph --json",
        "codex mcp remove loomgraph",
        "gemini mcp remove --scope user loomgraph",
        "agy mcp remove loomgraph",
        "agy plugin uninstall loomgraph",
    ] {
        assert!(calls.contains(&call.to_owned()), "{call}: {calls:#?}");
    }
    assert!(!machine.home.0.join(".local/share/loomgraph").exists());
    assert!(machine.cursor()["mcpServers"].get("loomgraph").is_none());
}

#[test]
fn an_agent_that_refuses_is_named_with_its_words() {
    let machine = Machine::new(&["claude"]);
    machine.stand_in("codex", "echo 'config is locked' >&2; exit 3");
    let out = machine.run("install");
    assert!(!out.status.success());
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.contains("Claude Code: plugin installed"), "{said}");
    assert!(
        said.contains("Codex: failed:") && said.contains("config is locked"),
        "{said}"
    );
}

#[test]
fn with_no_agent_install_says_what_it_looked_for() {
    let machine = Machine::new(&[]);
    let out = machine.run("install");
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("no agent found"));
}

#[test]
fn a_cursor_file_that_isnt_json_is_left_as_it_is() {
    let machine = Machine::new(&[]);
    fs::create_dir_all(machine.home.0.join(".cursor")).unwrap();
    fs::write(machine.home.0.join(".cursor/mcp.json"), "{ broken").unwrap();
    let out = machine.run("install");
    assert!(!out.status.success());
    assert_eq!(
        fs::read_to_string(machine.home.0.join(".cursor/mcp.json")).unwrap(),
        "{ broken"
    );
}

/// Antigravity reads a plugin of its own form: `plugin.json` and
/// `hooks.json` at the top, hooks named and flat under `SessionStart`, and an
/// answer with `injectSteps`. A Claude Code plugin it copies as it is, and
/// its hooks never run.
#[test]
fn antigravity_gets_a_plugin_of_its_own_form_whose_hook_it_can_read() {
    let machine = Machine::new(&["agy"]);
    let out = machine.run("install");
    assert!(out.status.success(), "{out:?}");
    let plugin = machine.home.0.join(".local/share/loomgraph/antigravity");
    assert!(
        machine
            .calls()
            .contains(&format!("agy plugin install {}", plugin.display()))
    );

    let manifest = read_json(&plugin.join("plugin.json"));
    assert_eq!(manifest["name"], "loomgraph");
    assert_eq!(manifest["version"], env!("CARGO_PKG_VERSION"));
    // Its skill sends the agent to the MCP server, which runs loomgraph by
    // its full path, and not to a bare `loomgraph` in a shell, which may not
    // be on PATH.
    let skill = fs::read_to_string(plugin.join("skills/loomgraph/SKILL.md")).unwrap();
    assert!(skill.starts_with("---\nname: loomgraph\n"), "{skill}");
    for tool in ["`query`", "`explain`", "`path`"] {
        assert!(skill.contains(tool), "{tool} missing:\n{skill}");
    }
    assert!(!skill.contains("Bash("), "{skill}");
    assert!(!skill.contains("`loomgraph "), "{skill}");

    let hooks = read_json(&plugin.join("hooks.json"));
    let start = hooks["loomgraph"]["SessionStart"].as_array().unwrap();
    assert_eq!(start.len(), 1, "{hooks}");
    let command = start[0]["command"].as_str().unwrap();
    assert!(command.contains(&exe()), "{command}");

    // The hook as Antigravity runs it: through the shell, in the plugin's
    // folder, with the session's event on stdin.
    let repo = Scratch::new();
    let event = json!({
        "conversationId": "c1",
        "workspacePaths": [repo.0],
        "hookEventName": "SessionStart",
        "cwd": repo.0,
    });
    let mut child = Command::new("sh")
        .args(["-c", command])
        .current_dir(&plugin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(event.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{out:?}");
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    let told = answer["injectSteps"][0]["systemMessage"]["systemMessage"]
        .as_str()
        .unwrap_or_else(|| panic!("{answer}"));
    assert!(told.contains("`explain`"), "{told}");

    assert!(machine.run("uninstall").status.success());
    assert!(!machine.home.0.join(".local/share/loomgraph").exists());
}

/// Without a person to ask, as in `agy -p`, Antigravity refuses a call to
/// an MCP server that no rule allows; `install` allows the graph's three
/// tools, and only them, as the skill does for Claude Code.
#[test]
fn antigravity_may_call_the_graph_without_asking_and_keeps_the_rest_of_its_settings() {
    let machine = Machine::new(&["agy"]);
    let settings = machine.home.0.join(".gemini/antigravity-cli/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(
        &settings,
        r#"{"colorScheme": "light", "permissions": {"allow": ["command(ls)"], "deny": []}, "z": 1}"#,
    )
    .unwrap();
    let ours = [
        "mcp(loomgraph/query)",
        "mcp(loomgraph/explain)",
        "mcp(loomgraph/path)",
    ];

    for _ in 0..2 {
        assert!(machine.run("install").status.success());
    }
    let read = read_json(&settings);
    let keys: Vec<&String> = read.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["colorScheme", "permissions", "z"]);
    let allow: Vec<&str> = read["permissions"]["allow"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    let mut want = vec!["command(ls)"];
    want.extend(ours);
    assert_eq!(allow, want, "once each, after the user's");

    assert!(machine.run("uninstall").status.success());
    let read = read_json(&settings);
    assert_eq!(read["permissions"]["allow"], json!(["command(ls)"]));
    assert_eq!(read["colorScheme"], "light");

    // With no settings yet, install writes them.
    let fresh = Machine::new(&["agy"]);
    assert!(fresh.run("install").status.success());
    let file = fresh.home.0.join(".gemini/antigravity-cli/settings.json");
    assert_eq!(read_json(&file)["permissions"]["allow"], json!(ours));
    // And uninstall leaves no empty list.
    assert!(fresh.run("uninstall").status.success());
    assert_eq!(read_json(&file), json!({}));
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

/// A crash in the middle of writing the user's config leaves the config as
/// it was: here the write is cut off by a limit on file size, which kills
/// the process as a crash would.
#[test]
fn a_config_cut_off_mid_write_keeps_its_old_text() {
    let machine = Machine::new(&[]);
    let file = machine.home.0.join(".cursor/mcp.json");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    let before = json!({ "mcpServers": { "other": { "command": "x".repeat(4000) } } }).to_string();
    fs::write(&file, &before).unwrap();
    let out = Command::new("/bin/sh")
        .args(["-c", "ulimit -f 1; exec \"$0\" install"])
        .arg(env!("CARGO_BIN_EXE_loomgraph"))
        .env_clear()
        .env("PATH", &machine.bin.0)
        .env("HOME", &machine.home.0)
        .output()
        .unwrap();
    assert!(!out.status.success(), "the write was not cut off: {out:?}");
    let after = fs::read_to_string(&file).unwrap();
    assert!(after == before, "left cut off at {} bytes", after.len());
}

/// A config that is a link, as dotfile managers make them, stays a link:
/// the file it points to gets the new text and keeps its mode.
#[test]
fn a_config_behind_a_link_stays_a_link_and_keeps_its_mode() {
    let machine = Machine::new(&[]);
    let target = machine.home.0.join("dotfiles/mcp.json");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, r#"{"mcpServers": {}}"#).unwrap();
    fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
    let link = machine.home.0.join(".cursor/mcp.json");
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("../dotfiles/mcp.json", &link).unwrap();

    assert!(machine.run("install").status.success());
    assert!(
        fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        read_json(&target)["mcpServers"]["loomgraph"]["command"],
        exe().as_str()
    );
    let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

/// `claude` as it answers `--json`: a plugin or a marketplace that isn't
/// there is a failure with a code of its own.
const CLAUDE_WITHOUT_THE_PLUGIN: &str = r#"case "$2" in
uninstall) echo '{"outcome":"failed","failureCode":"not_installed"}'; exit 1;;
marketplace) echo '{"outcome":"failed","failureCode":"not_configured"}'; exit 1;;
esac"#;

#[test]
fn claude_failing_to_uninstall_the_plugin_is_reported() {
    let machine = Machine::new(&[]);
    machine.stand_in(
        "claude",
        r#"case "$2" in uninstall) echo 'settings are locked' >&2; exit 1;; esac"#,
    );
    let out = machine.run("uninstall");
    assert!(!out.status.success(), "{out:?}");
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        said.contains("Claude Code: failed:") && said.contains("settings are locked"),
        "{said}"
    );
}

#[test]
fn claude_without_the_plugin_is_left_quietly() {
    let machine = Machine::new(&[]);
    machine.stand_in("claude", CLAUDE_WITHOUT_THE_PLUGIN);
    let out = machine.run("uninstall");
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        said.contains("Claude Code: ") && !said.contains("failed"),
        "{said}"
    );
}

#[test]
fn agents_without_the_server_are_left_quietly_and_the_rest_still_goes() {
    // As each agent words it when the server isn't there: Codex and Gemini
    // CLI exit with 0, Antigravity with 1.
    let machine = Machine::new(&[]);
    machine.stand_in("codex", r#"echo "No MCP server named 'loomgraph' found.""#);
    machine.stand_in(
        "gemini",
        r#"echo 'Server "loomgraph" not found in user settings.'"#,
    );
    machine.stand_in(
        "agy",
        r#"case "$1" in mcp) echo 'Error: MCP server "loomgraph" not found' >&2; exit 1;; esac"#,
    );
    let out = machine.run("uninstall");
    assert!(out.status.success(), "{out:?}");
    let said = String::from_utf8_lossy(&out.stdout);
    for agent in ["Codex", "Gemini CLI"] {
        let line = said
            .lines()
            .find(|l| l.starts_with(agent))
            .unwrap_or_default();
        assert!(line.contains("was not added"), "{said}");
    }
    assert!(!said.contains("failed"), "{said}");
    let calls = machine.calls();
    assert!(
        calls.contains(&"agy plugin uninstall loomgraph".to_owned()),
        "{calls:#?}"
    );
}

#[test]
fn a_plugin_folder_that_cant_be_removed_is_reported() {
    let machine = Machine::new(&[]);
    machine.stand_in("claude", CLAUDE_WITHOUT_THE_PLUGIN);
    let locked = machine.home.0.join(".local/share/loomgraph/claude/plugin");
    fs::create_dir_all(&locked).unwrap();
    fs::write(locked.join("plugin.json"), "{}").unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    let out = machine.run("uninstall");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!out.status.success(), "{out:?}");
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.contains("Claude Code: failed: can't remove"), "{said}");
}

#[test]
fn with_no_agent_uninstall_says_what_it_looked_for() {
    let machine = Machine::new(&[]);
    let out = machine.run("uninstall");
    assert!(
        String::from_utf8_lossy(&out.stdout).contains("no agent found"),
        "{out:?}"
    );
}

/// The plugin's hooks run a bare `loomgraph`: `install` says when `PATH`
/// doesn't lead to this program.
#[test]
fn install_says_when_the_hooks_wont_find_loomgraph_on_path() {
    let claude_line = |machine: &Machine| {
        let out = machine.run("install");
        assert!(out.status.success(), "{out:?}");
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .find(|l| l.starts_with("Claude Code: "))
            .unwrap()
            .to_owned()
    };

    let machine = Machine::new(&["claude"]);
    let said = claude_line(&machine);
    assert!(said.contains("isn't on PATH"), "{said}");

    machine.stand_in("loomgraph", "exit 0");
    let said = claude_line(&machine);
    assert!(said.contains("not this program"), "{said}");

    fs::remove_file(machine.bin.0.join("loomgraph")).unwrap();
    std::os::unix::fs::symlink(
        env!("CARGO_BIN_EXE_loomgraph"),
        machine.bin.0.join("loomgraph"),
    )
    .unwrap();
    let said = claude_line(&machine);
    assert!(
        !said.contains("PATH") && said.contains("plugin installed"),
        "{said}"
    );
}
