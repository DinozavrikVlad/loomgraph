//! `loomgraph install` and `uninstall`: connect loomgraph to the agents on
//! this machine, so that each asks the graph wherever it works. Claude Code
//! gets the plugin, through its own command; Codex and Gemini CLI get the MCP
//! server through theirs; Cursor, which has no such command, through its
//! `mcp.json`. An agent that isn't here is skipped.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// The plugin as a marketplace of one: the files of `plugin/` and the
/// catalog that names it, as this build of loomgraph has them.
const PLUGIN: &[(&str, &str)] = &[
    (
        ".claude-plugin/marketplace.json",
        include_str!("../../.claude-plugin/marketplace.json"),
    ),
    (
        "plugin/.claude-plugin/plugin.json",
        include_str!("../../plugin/.claude-plugin/plugin.json"),
    ),
    (
        "plugin/hooks/hooks.json",
        include_str!("../../plugin/hooks/hooks.json"),
    ),
    (
        "plugin/skills/loomgraph/SKILL.md",
        include_str!("../../plugin/skills/loomgraph/SKILL.md"),
    ),
];

/// The name the plugin, its marketplace and the MCP server go by.
const NAME: &str = "loomgraph";

/// What was done for each agent, and whether anything failed.
#[derive(Debug, Default)]
pub struct Report {
    pub text: String,
    pub failed: bool,
}

impl Report {
    fn line(&mut self, agent: &str, outcome: Result<String, String>) {
        let text = match outcome {
            Ok(done) => done,
            Err(why) => {
                self.failed = true;
                format!("failed: {why}")
            }
        };
        let _ = writeln!(self.text, "{agent}: {text}");
    }
}

/// Connects every agent found. `exe` is the program the MCP servers run.
#[must_use]
pub fn install(exe: &Path) -> Report {
    let mut report = Report::default();
    let mut found = false;
    let server = exe.to_string_lossy();
    if let Some(claude) = program("claude") {
        found = true;
        report.line("Claude Code", install_claude(&claude));
    }
    if let Some(codex) = program("codex") {
        found = true;
        let _ = run(&codex, &["mcp", "remove", NAME]);
        let added = run(&codex, &["mcp", "add", NAME, "--", &server, "mcp"]);
        report.line("Codex", added.map(|()| "MCP server added".into()));
    }
    if let Some(gemini) = program("gemini") {
        found = true;
        let _ = run(&gemini, &["mcp", "remove", "--scope", "user", NAME]);
        let added = run(
            &gemini,
            &["mcp", "add", "--scope", "user", NAME, &server, "mcp"],
        );
        report.line("Gemini CLI", added.map(|()| "MCP server added".into()));
    }
    if let Some(file) = cursor() {
        found = true;
        let entry = json!({ "command": server, "args": ["mcp"] });
        let done = edit_cursor(&file, Some(entry))
            .map(|()| format!("MCP server added to {}", file.display()));
        report.line("Cursor", done);
    }
    if !found {
        report.failed = true;
        report.text = "no agent found: looked for claude, codex and gemini on PATH and for \
                       ~/.cursor\n"
            .into();
    }
    report
}

/// Disconnects every agent found; what was never connected is left as is.
#[must_use]
pub fn uninstall() -> Report {
    let mut report = Report::default();
    if let Some(claude) = program("claude") {
        let plugin = format!("{NAME}@{NAME}");
        let _ = run(
            &claude,
            &["plugin", "uninstall", &plugin, "--scope", "user"],
        );
        let removed = run(&claude, &["plugin", "marketplace", "remove", NAME]);
        if let Some(dir) = marketplace() {
            let _ = std::fs::remove_dir_all(&dir);
            // loomgraph's own folder goes too, unless something else is in it.
            if let Some(parent) = dir.parent() {
                let _ = std::fs::remove_dir(parent);
            }
        }
        report.line("Claude Code", removed.map(|()| "plugin removed".into()));
    }
    if let Some(codex) = program("codex") {
        let removed = run(&codex, &["mcp", "remove", NAME]);
        report.line("Codex", removed.map(|()| "MCP server removed".into()));
    }
    if let Some(gemini) = program("gemini") {
        let removed = run(&gemini, &["mcp", "remove", "--scope", "user", NAME]);
        report.line("Gemini CLI", removed.map(|()| "MCP server removed".into()));
    }
    if let Some(file) = cursor().filter(|f| f.is_file()) {
        let done = edit_cursor(&file, None).map(|()| "MCP server removed".into());
        report.line("Cursor", done);
    }
    report
}

/// Writes the plugin where it will stay and has Claude Code install it from
/// there. Claude Code reads a plugin from a folder in place, so writing the
/// files again is all an upgrade takes.
fn install_claude(claude: &Path) -> Result<String, String> {
    let dir = marketplace().ok_or("no home folder to keep the plugin in")?;
    for (path, text) in PLUGIN {
        let file = dir.join(path);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("can't create {}: {e}", parent.display()))?;
        }
        std::fs::write(&file, text).map_err(|e| format!("can't write {}: {e}", file.display()))?;
    }
    let source = dir.to_string_lossy();
    run(
        claude,
        &[
            "plugin",
            "install",
            NAME,
            "--marketplace",
            &source,
            "--scope",
            "user",
        ],
    )?;
    Ok(format!("plugin installed from {}", dir.display()))
}

/// Where the plugin is kept: the user's data folder.
fn marketplace() -> Option<PathBuf> {
    let data = env_path("XDG_DATA_HOME")
        .or_else(|| env_path("LOCALAPPDATA"))
        .or_else(|| env_path("HOME").map(|h| h.join(".local/share")))?;
    Some(data.join(NAME).join("claude"))
}

/// Cursor's file of MCP servers, when Cursor has its folder here.
fn cursor() -> Option<PathBuf> {
    let home = env_path("HOME").or_else(|| env_path("USERPROFILE"))?;
    let dir = home.join(".cursor");
    dir.is_dir().then(|| dir.join("mcp.json"))
}

/// Puts `entry` under `mcpServers.loomgraph` in Cursor's file, or takes it
/// out with `None`; the rest of the file keeps its content and order.
fn edit_cursor(file: &Path, entry: Option<Value>) -> Result<(), String> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => "{}".into(),
        Err(e) => return Err(format!("can't read {}: {e}", file.display())),
    };
    let mut config: Value = serde_json::from_str(&text)
        .map_err(|e| format!("{} is not JSON, left as it is: {e}", file.display()))?;
    let Some(root) = config.as_object_mut() else {
        return Err(format!("{} is not a JSON object", file.display()));
    };
    let servers = root
        .entry("mcpServers")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| format!("`mcpServers` in {} is not an object", file.display()))?;
    match entry {
        Some(entry) => {
            servers.insert(NAME.into(), entry);
        }
        None => {
            servers.remove(NAME);
        }
    }
    let mut text = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    text.push('\n');
    std::fs::write(file, text).map_err(|e| format!("can't write {}: {e}", file.display()))
}

fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// `name` as the shell would find it on `PATH`.
fn program(name: &str) -> Option<PathBuf> {
    let names: Vec<String> = if cfg!(windows) {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|ext| format!("{name}.{ext}"))
            .collect()
    } else {
        vec![name.to_owned()]
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
        .find(|p| p.is_file())
}

/// Runs an agent's command; its own words when it fails.
fn run(program: &Path, args: &[&str]) -> Result<(), String> {
    let out = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("can't run {}: {e}", program.display()))?;
    if out.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&out.stderr);
    let said = if said.trim().is_empty() {
        String::from_utf8_lossy(&out.stdout)
    } else {
        said
    };
    Err(format!(
        "`{} {}` exited with {}: {}",
        program.file_name().unwrap_or_default().to_string_lossy(),
        args.join(" "),
        out.status,
        said.trim()
    ))
}
