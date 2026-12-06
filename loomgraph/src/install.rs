//! `loomgraph install` and `uninstall`: connect loomgraph to the agents on
//! this machine, so that each asks the graph wherever it works. Claude Code
//! gets the plugin, through its own command; Codex and Gemini CLI get the MCP
//! server through theirs; Antigravity gets both, the plugin in its own form;
//! Cursor, which has no such command, gets the server through its
//! `mcp.json`. An agent that isn't here is skipped.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::{Value, json};

/// The plugin as a marketplace of one: the files of `plugin/` and the
/// catalog that names it, as this build of loomgraph has them.
const PLUGIN: &[(&str, &str)] = &[
    (
        ".claude-plugin/marketplace.json",
        include_str!("../../.claude-plugin/marketplace.json"),
    ),
    ("plugin/.claude-plugin/plugin.json", MANIFEST),
    (
        "plugin/hooks/hooks.json",
        include_str!("../../plugin/hooks/hooks.json"),
    ),
    ("plugin/skills/loomgraph/SKILL.md", SKILL),
];

const MANIFEST: &str = include_str!("../../plugin/.claude-plugin/plugin.json");
const SKILL: &str = include_str!("../../plugin/skills/loomgraph/SKILL.md");

/// The skill for Antigravity, which names the MCP tools: the server runs
/// loomgraph by its full path, a bare `loomgraph` in a shell may not be on
/// `PATH`.
const AGY_SKILL: &str = include_str!("antigravity-skill.md");

/// The name the plugin, its marketplace and the MCP server go by.
const NAME: &str = "loomgraph";

/// Under loomgraph's data folder, the plugin of each agent that takes one.
const CLAUDE: &str = "claude";
const ANTIGRAVITY: &str = "antigravity";

const NO_HOME: &str = "no home folder to keep the plugin in";

/// The agents' programs, as `PATH` names them.
const AGENTS: [&str; 4] = ["claude", "codex", "gemini", "agy"];

const NO_AGENT: &str =
    "no agent found: looked for claude, codex, gemini and agy on PATH and for ~/.cursor";

/// The tools of the MCP server.
const TOOLS: [&str; 3] = ["query", "explain", "path"];

/// The plugin's description, as Antigravity shows it: the agent there is
/// not Claude.
const AGY_DESCRIPTION: &str = "The agent asks the project's code graph before searching files: \
where things are defined, what calls what, how two parts connect. The graph builds itself in any \
git repository.";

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

    /// An agent's line with the removal of its plugin's folder, which goes
    /// even when the agent itself is gone from this machine.
    fn with_folder(
        &mut self,
        agent: &str,
        done: Option<Result<String, String>>,
        folder: Result<(), String>,
    ) {
        match (done, folder) {
            (Some(Err(a)), Err(b)) => self.line(agent, Err(format!("{a}; {b}"))),
            (Some(done), folder) => self.line(agent, folder.and(done)),
            (None, Err(why)) => self.line(agent, Err(why)),
            (None, Ok(())) => {}
        }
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
        let done = install_claude(&claude).map(|done| done + &hooks_find(exe));
        report.line("Claude Code", done);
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
    if let Some(agy) = program("agy") {
        found = true;
        report.line("Antigravity", install_agy(&agy, &server));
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
        report.text = format!("{NO_AGENT}\n");
    }
    report
}

/// Disconnects every agent found; what was never connected is left as is.
#[must_use]
pub fn uninstall() -> Report {
    let mut report = Report::default();
    let found = AGENTS.iter().any(|agent| program(agent).is_some()) || cursor().is_some();
    let claude = program("claude").map(|claude| uninstall_claude(&claude));
    report.with_folder("Claude Code", claude, remove_plugin(CLAUDE));
    // Codex and Gemini CLI exit with 0 when the server isn't there,
    // Antigravity with 1; each says so in its own words.
    let server = |done: bool| {
        if done {
            "MCP server removed"
        } else {
            "MCP server was not added"
        }
    };
    if let Some(codex) = program("codex") {
        let removed = removed(
            &codex,
            &["mcp", "remove", NAME],
            says("No MCP server named"),
        );
        report.line("Codex", removed.map(|done| server(done).into()));
    }
    if let Some(gemini) = program("gemini") {
        let args = ["mcp", "remove", "--scope", "user", NAME];
        let removed = removed(&gemini, &args, says("not found"));
        report.line("Gemini CLI", removed.map(|done| server(done).into()));
    }
    let agy = program("agy").map(|agy| -> Result<String, String> {
        let done = removed(&agy, &["mcp", "remove", NAME], says("not found"))?;
        run(&agy, &["plugin", "uninstall", NAME])?;
        if let Some(file) = agy_settings().filter(|f| f.is_file()) {
            allow_agy(&file, false)?;
        }
        Ok(format!("{}, plugin removed", server(done)))
    });
    report.with_folder("Antigravity", agy, remove_plugin(ANTIGRAVITY));
    if let Some(file) = cursor().filter(|f| f.is_file()) {
        let done = edit_cursor(&file, None).map(|()| "MCP server removed".into());
        report.line("Cursor", done);
    }
    if let Some(data) = data() {
        // loomgraph's own folder goes too, unless something else is in it.
        let _ = std::fs::remove_dir(data);
    }
    if !found {
        let _ = writeln!(report.text, "{NO_AGENT}");
    }
    report
}

/// Takes the plugin and its marketplace out of Claude Code. Either may be
/// gone already, which `--json` tells apart from a refusal.
fn uninstall_claude(claude: &Path) -> Result<String, String> {
    let plugin = format!("{NAME}@{NAME}");
    let uninstalled = removed(
        claude,
        &["plugin", "uninstall", &plugin, "--scope", "user", "--json"],
        failure_code("not_installed"),
    );
    let dropped = removed(
        claude,
        &["plugin", "marketplace", "remove", NAME, "--json"],
        failure_code("not_configured"),
    );
    match (uninstalled, dropped) {
        (Ok(false), Ok(false)) => Ok("plugin was not installed".into()),
        (Ok(_), Ok(_)) => Ok("plugin removed".into()),
        (Err(a), Err(b)) => Err(format!("{a}; {b}")),
        (Err(why), _) | (_, Err(why)) => Err(why),
    }
}

/// Removes the folder `install` keeps an agent's plugin in; one that isn't
/// there is no failure.
fn remove_plugin(agent: &str) -> Result<(), String> {
    let Some(dir) = data().map(|data| data.join(agent)) else {
        return Ok(());
    };
    match std::fs::remove_dir_all(&dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("can't remove {}: {e}", dir.display()))
        }
        _ => Ok(()),
    }
}

/// Writes the plugin where it will stay, as a marketplace of one, and has
/// Claude Code install it from there. Claude Code reads a plugin from a
/// folder in place, so writing the files again is all an upgrade takes.
fn install_claude(claude: &Path) -> Result<String, String> {
    let dir = data().ok_or(NO_HOME)?.join(CLAUDE);
    for (path, text) in PLUGIN {
        save(&dir.join(path), text)?;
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

/// What the user has to do so that the plugin's hooks, which run a bare
/// `loomgraph`, run `exe`: nothing when `PATH` already leads there.
fn hooks_find(exe: &Path) -> String {
    let dir = exe.parent().unwrap_or(exe).display();
    match program(NAME) {
        None => format!("; its hooks run `loomgraph`, which isn't on PATH: add {dir} to PATH"),
        Some(found) if std::fs::canonicalize(&found).ok().as_deref() != Some(exe) => format!(
            "; its hooks run `loomgraph` from PATH, which is {}, not this program: put {dir} \
             first on PATH",
            found.display()
        ),
        Some(_) => String::new(),
    }
}

/// Gives Antigravity the MCP server, leave to call its tools without asking
/// (without it `agy -p` refuses them, as it has no one to ask), and a
/// plugin in its own form: a Claude
/// Code plugin it would copy as it is, and read its `hooks.json` as hooks
/// named `description` and `hooks`. Its plugin has `plugin.json` and
/// `hooks.json` at the top. Its hooks run one after another and hold the
/// agent meanwhile, so it gets only the one that tells it of the graph: the
/// first question builds the graph, and a hook before a tool can only allow
/// or refuse it. `agy mcp add` adds or updates, and `agy plugin install`
/// replaces an earlier copy, so a second run is an upgrade.
fn install_agy(agy: &Path, server: &str) -> Result<String, String> {
    let dir = data().ok_or(NO_HOME)?.join(ANTIGRAVITY);
    let claude: Value = serde_json::from_str(MANIFEST).map_err(|e| e.to_string())?;
    let mut manifest = json!({ "name": NAME, "description": AGY_DESCRIPTION });
    for key in ["version", "author", "homepage", "repository", "license"] {
        manifest[key] = claude[key].clone();
    }
    let hooks = json!({
        NAME: {
            "SessionStart": [{
                "command": format!("{} hook session-start", quoted(server)),
                "timeout": 10,
            }]
        }
    });
    let pretty = |v: &Value| serde_json::to_string_pretty(v).map(|t| t + "\n");
    save(
        &dir.join("plugin.json"),
        &pretty(&manifest).map_err(|e| e.to_string())?,
    )?;
    save(
        &dir.join("hooks.json"),
        &pretty(&hooks).map_err(|e| e.to_string())?,
    )?;
    save(&dir.join("skills/loomgraph/SKILL.md"), AGY_SKILL)?;
    run(agy, &["mcp", "add", NAME, server, "mcp"])?;
    run(agy, &["plugin", "install", &dir.to_string_lossy()])?;
    let settings = agy_settings().ok_or(NO_HOME)?;
    allow_agy(&settings, true)?;
    Ok(format!(
        "MCP server added, plugin installed from {}, its tools allowed in {}",
        dir.display(),
        settings.display()
    ))
}

/// `path` as one word of a shell command: `sh -c` on Unix, `cmd /c` on
/// Windows.
fn quoted(path: &str) -> String {
    if cfg!(windows) {
        format!("\"{path}\"")
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// Writes `text` beside `file` and renames it over, so that a crash or a full
/// disk midway leaves the old file whole. A file reached through links, as
/// dotfile managers make them, is replaced at the end of the links, which
/// stay, and keeps its mode.
fn save(file: &Path, text: &str) -> Result<(), String> {
    let file = end_of_links(file);
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("can't create {}: {e}", parent.display()))?;
    }
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let partial = file.with_file_name(format!(".{name}.{}.partial", std::process::id()));
    write_then_rename(&partial, &file, text).map_err(|e| {
        let _ = std::fs::remove_file(&partial);
        format!("can't write {}: {e}", file.display())
    })
}

/// The mode goes on before the text, so a file only its owner may read is
/// never readable by others on the way.
fn write_then_rename(partial: &Path, file: &Path, text: &str) -> std::io::Result<()> {
    let mode = std::fs::metadata(file).ok().map(|m| m.permissions());
    let mut out = std::fs::File::create(partial)?;
    if let Some(mode) = mode {
        out.set_permissions(mode)?;
    }
    out.write_all(text.as_bytes())?;
    out.sync_all()?;
    drop(out);
    std::fs::rename(partial, file)
}

/// The file `file` leads to through its links, which may not exist yet.
fn end_of_links(file: &Path) -> PathBuf {
    let mut file = file.to_path_buf();
    // Bounded, so a loop of links ends.
    for _ in 0..40 {
        let Ok(to) = std::fs::read_link(&file) else {
            break;
        };
        file = match file.parent() {
            Some(dir) => dir.join(to),
            None => to,
        };
    }
    file
}

/// loomgraph's folder in the user's data folder, where the plugins are
/// kept.
fn data() -> Option<PathBuf> {
    let data = env_path("XDG_DATA_HOME")
        .or_else(|| env_path("LOCALAPPDATA"))
        .or_else(|| env_path("HOME").map(|h| h.join(".local/share")))?;
    Some(data.join(NAME))
}

/// Cursor's file of MCP servers, when Cursor has its folder here.
fn cursor() -> Option<PathBuf> {
    let home = env_path("HOME").or_else(|| env_path("USERPROFILE"))?;
    let dir = home.join(".cursor");
    dir.is_dir().then(|| dir.join("mcp.json"))
}

/// Puts `entry` under `mcpServers.loomgraph` in Cursor's file, or takes it
/// out with `None`.
fn edit_cursor(file: &Path, entry: Option<Value>) -> Result<(), String> {
    edit_json(file, |root| {
        let servers = root
            .entry("mcpServers")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| format!("`mcpServers` in {} is not an object", file.display()))?;
        match entry {
            Some(entry) => servers.insert(NAME.into(), entry),
            None => servers.remove(NAME),
        };
        Ok(())
    })
}

/// Antigravity's own settings, where its rules of what the agent may do
/// without asking live.
fn agy_settings() -> Option<PathBuf> {
    let home = env_path("HOME").or_else(|| env_path("USERPROFILE"))?;
    Some(home.join(".gemini/antigravity-cli/settings.json"))
}

/// Adds the rules that let Antigravity's agent call the graph's tools
/// without asking, after the user's own, or with `false` takes them out.
fn allow_agy(file: &Path, allow: bool) -> Result<(), String> {
    edit_json(file, |root| {
        let rules = root
            .entry("permissions")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| format!("`permissions` in {} is not an object", file.display()))?
            .entry("allow")
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or_else(|| format!("`permissions.allow` in {} is not a list", file.display()))?;
        let ours: Vec<Value> = TOOLS
            .iter()
            .map(|tool| Value::from(format!("mcp({NAME}/{tool})")))
            .collect();
        rules.retain(|rule| !ours.contains(rule));
        if allow {
            rules.extend(ours);
        } else if rules.is_empty() {
            // Taken out, the rules leave no empty list behind.
            if let Some(permissions) = root["permissions"].as_object_mut() {
                permissions.remove("allow");
                if permissions.is_empty() {
                    root.remove("permissions");
                }
            }
        }
        Ok(())
    })
}

/// Changes a JSON object in `file`, which may not exist yet; the rest of the
/// file keeps its content and order, and a file that isn't JSON is left as
/// it is.
fn edit_json(
    file: &Path,
    change: impl FnOnce(&mut serde_json::Map<String, Value>) -> Result<(), String>,
) -> Result<(), String> {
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
    change(root)?;
    let mut text = serde_json::to_string_pretty(&config).map_err(|e| e.to_string())?;
    text.push('\n');
    save(file, &text)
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
    let out = output(program, args)?;
    if out.status.success() {
        return Ok(());
    }
    Err(refusal(program, args, &out))
}

/// Runs an agent's command that removes something: `false` when its
/// output, as `absent` reads it, says the thing wasn't there.
fn removed(
    program: &Path,
    args: &[&str],
    absent: impl Fn(&Output) -> bool,
) -> Result<bool, String> {
    let out = output(program, args)?;
    if absent(&out) {
        return Ok(false);
    }
    if out.status.success() {
        return Ok(true);
    }
    Err(refusal(program, args, &out))
}

/// A command answering in JSON failed with `code`.
fn failure_code(code: &str) -> impl Fn(&Output) -> bool + '_ {
    move |out| {
        !out.status.success()
            && String::from_utf8_lossy(&out.stdout)
                .lines()
                .rev()
                .find_map(|line| serde_json::from_str::<Value>(line).ok())
                .is_some_and(|answer| answer["failureCode"].as_str() == Some(code))
    }
}

/// A command's words, on either stream, hold `text`.
fn says(text: &str) -> impl Fn(&Output) -> bool + '_ {
    move |out| {
        [&out.stdout, &out.stderr]
            .iter()
            .any(|said| String::from_utf8_lossy(said).contains(text))
    }
}

fn output(program: &Path, args: &[&str]) -> Result<Output, String> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("can't run {}: {e}", program.display()))
}

/// A failed command and its own words.
fn refusal(program: &Path, args: &[&str], out: &Output) -> String {
    let said = String::from_utf8_lossy(&out.stderr);
    let said = if said.trim().is_empty() {
        String::from_utf8_lossy(&out.stdout)
    } else {
        said
    };
    format!(
        "`{} {}` exited with {}: {}",
        program.file_name().unwrap_or_default().to_string_lossy(),
        args.join(" "),
        out.status,
        said.trim()
    )
}
