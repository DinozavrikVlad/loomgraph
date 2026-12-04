//! `accuracy compare <index.scip> <graph.json | folder>` compares one graph
//! with one SCIP index; `accuracy run [--check] [name…]` fetches and indexes
//! the projects in `projects.toml`, builds their graphs and compares them;
//! `accuracy show <index> <file>[:<line>]` lists what the index says
//! there, to see what a pair rests on: a SCIP file, or a Swift index store
//! folder with the project's folder after it.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use accuracy::{Pair, Score, compare, compare_reads, read_index};
use loomgraph::graph::Graph;
use serde::Deserialize;

const USAGE: &str = "usage:
  accuracy compare <index.scip> <graph.json | folder> [--source <folder>] [--prefix <folder/>] [--sample <n>]
  accuracy run [--check] [--reindex] [--sample <n>] [<name>…]
  accuracy show <index.scip> <file>[:<line>]
  accuracy show <index store> <project folder> <file>[:<line>]";

#[derive(Deserialize)]
struct List {
    project: Vec<Project>,
}

/// A project measured by `run`, as `projects.toml` gives it.
#[derive(Deserialize)]
struct Project {
    name: String,
    language: String,
    /// A git repository and the commit to measure; with neither, this
    /// repository as it is checked out.
    repo: Option<String>,
    commit: Option<String>,
    /// Run once in a fresh clone before indexing: `npm ci` and the like.
    setup: Option<String>,
    /// The indexer, run in the project's folder; `{out}` is the index file.
    /// A Swift build writes no SCIP: `{store}` is the folder of its index
    /// store.
    index: String,
    /// The floors `run --check` holds, as fractions.
    precision: f64,
    recall: f64,
    /// The floors of reads of constants, for a project measured by a SCIP
    /// index.
    reads_precision: Option<f64>,
    reads_recall: Option<f64>,
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("compare") => compare_one(&args[1..]),
        Some("run") => run(&args[1..]),
        Some("show") => show(&args[1..]),
        _ => Err(USAGE.to_owned()),
    };
    match result {
        Ok(code) => code,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}

/// The value after `flag`, taken out of the arguments with the flag.
fn take(args: &mut Vec<String>, flag: &str) -> Result<Option<String>, String> {
    let Some(at) = args.iter().position(|a| a == flag) else {
        return Ok(None);
    };
    if at + 1 >= args.len() {
        return Err(format!("{flag} needs a value"));
    }
    let value = args.remove(at + 1);
    args.remove(at);
    Ok(Some(value))
}

fn sample_size(args: &mut Vec<String>, default: usize) -> Result<usize, String> {
    take(args, "--sample")?.map_or(Ok(default), |n| {
        n.parse()
            .map_err(|_| format!("--sample takes a number, not {n}"))
    })
}

fn compare_one(args: &[String]) -> Result<ExitCode, String> {
    let mut args = args.to_vec();
    let prefix = take(&mut args, "--prefix")?.unwrap_or_default();
    let source = take(&mut args, "--source")?;
    let sample = sample_size(&mut args, 12)?;
    let [index, graph] = args.as_slice() else {
        return Err(USAGE.to_owned());
    };
    let index = read_index(&std::fs::read(index).map_err(|e| format!("{index}: {e}"))?)?;
    // The index's root: the folder given, or the one the graph is built of.
    let source = source.map_or_else(
        || {
            let built = Path::new(graph).join(&prefix);
            if built.is_dir() {
                built
            } else {
                PathBuf::from(".")
            }
        },
        PathBuf::from,
    );
    let graph = graph_of(Path::new(graph))?;
    let score = compare(&index, &graph, &prefix, &source);
    report(&score, &graph, sample);
    println!("-- reads of constants");
    report(
        &compare_reads(&index, &graph, &prefix, &source),
        &graph,
        sample,
    );
    Ok(ExitCode::SUCCESS)
}

/// Each occurrence the index has in a file, or on one line of it: the line
/// and columns from 1, `def` for a definition, the symbol, and the range of
/// the body a definition spans.
fn show(args: &[String]) -> Result<ExitCode, String> {
    if let [store, root, at] = args {
        return show_store(Path::new(store), Path::new(root), at);
    }
    let [index, at] = args else {
        return Err(USAGE.to_owned());
    };
    let (file, line) = file_and_line(at)?;
    let index = read_index(&std::fs::read(index).map_err(|e| format!("{index}: {e}"))?)?;
    let doc = index
        .documents
        .iter()
        .find(|d| d.relative_path == file)
        .ok_or_else(|| format!("{file}: not in the index"))?;
    for occ in &doc.occurrences {
        let Some(((row, from), (_, to))) = accuracy::place(occ) else {
            continue;
        };
        if line.is_some_and(|l| i64::from(l) != i64::from(row) + 1) {
            continue;
        }
        let def = if occ.symbol_roles & 1 != 0 {
            "def "
        } else {
            ""
        };
        let body = accuracy::body(occ).map_or_else(String::new, |((a, b), (c, d))| {
            format!(" body {}:{}-{}:{}", a + 1, b + 1, c + 1, d + 1)
        });
        println!(
            "{}:{}-{} {def}{}{body}",
            row + 1,
            from + 1,
            to + 1,
            occ.symbol
        );
    }
    Ok(ExitCode::SUCCESS)
}

/// `file[:line]` as a path and a line from 1.
fn file_and_line(at: &str) -> Result<(&str, Option<u32>), String> {
    match at.rsplit_once(':') {
        Some((file, line)) => Ok((
            file,
            Some(
                line.parse()
                    .map_err(|_| format!("{at}: the line is not a number"))?,
            ),
        )),
        None => Ok((at, None)),
    }
}

/// `show` for a Swift index store: each occurrence with its roles, the
/// kind and name of its symbol, its USR and its relations, in hex roles.
fn show_store(store: &Path, root: &Path, at: &str) -> Result<ExitCode, String> {
    let (file, line) = file_and_line(at)?;
    let root = std::fs::canonicalize(root).map_err(|e| format!("{}: {e}", root.display()))?;
    let files = accuracy::indexstore::read(store, &root)?;
    let wanted = root.join(file);
    for f in files.iter().filter(|f| f.path == wanted) {
        for occ in &f.occurrences {
            if line.is_some_and(|l| l != occ.line) {
                continue;
            }
            let relations: Vec<String> = occ
                .relations
                .iter()
                .map(|(roles, s)| format!("{roles:#x} {} {}", s.name, s.usr))
                .collect();
            println!(
                "{}:{} {:#x} k{} {} {} [{}]",
                occ.line,
                occ.column,
                occ.roles,
                occ.symbol.kind,
                occ.symbol.name,
                occ.symbol.usr,
                relations.join("; ")
            );
        }
    }
    Ok(ExitCode::SUCCESS)
}

/// A `graph.json`, or the graph of a folder built here.
fn graph_of(path: &Path) -> Result<Graph, String> {
    if path.is_dir() {
        return Ok(loomgraph::build::build(path)?.0);
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

fn percent(x: f64) -> String {
    format!("{:.1}%", x * 100.0)
}

fn report(score: &Score, graph: &Graph, sample: usize) {
    println!(
        "index pairs {}, graph pairs {}, both {}",
        score.truth.len(),
        score.ours.len(),
        score.both()
    );
    println!(
        "precision {}, recall {}; functions with a duplicate symbol, left out: {}; unmapped references {:?}; callers counted as their type {}",
        percent(score.precision()),
        percent(score.recall()),
        score.duplicates,
        score.unmapped,
        score.in_type
    );
    let by_via: Vec<String> = score
        .by_via()
        .into_iter()
        .map(|(via, (all, right))| {
            format!(
                "{} {} of {}",
                via.name(),
                percent(accuracy::ratio(right, all)),
                all
            )
        })
        .collect();
    if !by_via.is_empty() {
        println!("precision by via: {}", by_via.join(", "));
    }
    if sample == 0 {
        return;
    }
    let place = |pair: &Pair| -> String {
        score.place.get(pair).cloned().unwrap_or_else(|| {
            graph
                .nodes
                .iter()
                .find(|n| n.id == pair.0)
                .map_or_default(|n| format!("{}:{}", n.file, n.line))
        })
    };
    for (side, symbols) in &score.unmapped_symbols {
        println!("-- {side} without a node, sample:");
        let step = symbols.len().div_ceil(sample).max(1);
        for s in symbols.iter().step_by(step) {
            println!("   {s}");
        }
    }
    let only_ours: Vec<&Pair> = score.ours.difference(&score.truth).collect();
    let only_index: Vec<&Pair> = score.truth.difference(&score.ours).collect();
    for (title, pairs) in [
        ("only the graph", only_ours),
        ("only the index", only_index),
    ] {
        println!("-- {title}: {}, sample:", pairs.len());
        // Evenly spread, so the same inputs show the same sample.
        let step = pairs.len().div_ceil(sample).max(1);
        for pair in pairs.iter().step_by(step) {
            println!("   {} -> {} ({})", pair.0, pair.1, place(pair));
        }
    }
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

fn shell(command: &str, dir: &Path) -> Result<(), String> {
    let status = Command::new("sh")
        .args(["-c", command])
        .current_dir(dir)
        .status()
        .map_err(|e| format!("{command}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{command}: {status} in {}", dir.display()))
    }
}

/// The project's folder and its index, fetched and indexed when missing.
fn prepare(project: &Project, work: &Path, reindex: bool) -> Result<(PathBuf, PathBuf), String> {
    let (Some(repo), Some(commit)) = (&project.repo, &project.commit) else {
        // This repository: its code changes under the index, so it is
        // indexed on every run.
        let out = work.join(format!("{}.scip", project.name));
        let dir = workspace();
        shell(
            &project.index.replace("{out}", &out.display().to_string()),
            &dir,
        )?;
        return Ok((dir, out));
    };
    let short = &commit[..commit.len().min(12)];
    let dir = work.join(format!("{}-{short}", project.name));
    let store = project.index.contains("{store}");
    let kind = if store { "store" } else { "scip" };
    let out = work.join(format!("{}-{short}.{kind}", project.name));
    if !dir.join(".git").exists() {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        for step in [
            "git init --quiet".to_owned(),
            format!("git fetch --quiet --depth 1 {repo} {commit}"),
            "git checkout --quiet FETCH_HEAD".to_owned(),
        ] {
            shell(&step, &dir)?;
        }
    }
    // Marked outside the clone, so the graph does not read the mark; a setup
    // that failed runs again on the next run.
    let ready = work.join(format!("{}-{short}.ready", project.name));
    if let Some(setup) = &project.setup
        && !ready.exists()
    {
        shell(setup, &dir)?;
        std::fs::write(&ready, "").map_err(|e| format!("{}: {e}", ready.display()))?;
    }
    if reindex || !out.exists() {
        if store && out.exists() {
            std::fs::remove_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
        }
        let at = out.display().to_string();
        shell(
            &project.index.replace("{out}", &at).replace("{store}", &at),
            &dir,
        )?;
    }
    Ok((dir, out))
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let mut args = args.to_vec();
    let sample = sample_size(&mut args, 0)?;
    let check = args.iter().any(|a| a == "--check");
    let reindex = args.iter().any(|a| a == "--reindex");
    let names: BTreeSet<&str> = args
        .iter()
        .filter(|a| !a.starts_with("--"))
        .map(String::as_str)
        .collect();
    let list = workspace().join("accuracy/projects.toml");
    let text = std::fs::read_to_string(&list).map_err(|e| format!("{}: {e}", list.display()))?;
    let list: List = toml::from_str(&text).map_err(|e| format!("{}: {e}", list.display()))?;
    let unknown: Vec<&&str> = names
        .iter()
        .filter(|n| !list.project.iter().any(|p| p.name == **n))
        .collect();
    if !unknown.is_empty() {
        return Err(format!("no such project in projects.toml: {unknown:?}"));
    }
    let work = workspace().join("target/accuracy");
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let mut below = Vec::new();
    let mut measured = 0;
    for project in &list.project {
        if !names.is_empty() && !names.contains(project.name.as_str()) {
            continue;
        }
        let (dir, out) = prepare(project, &work, reindex)?;
        let graph = graph_of(&dir)?;
        let (score, reads) = if out.is_dir() {
            // The compiler names files by their real path.
            let root =
                std::fs::canonicalize(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            let score = accuracy::indexstore::compare(
                &accuracy::indexstore::read(&out, &root)?,
                &root,
                &graph,
            );
            (score, None)
        } else {
            let bytes = std::fs::read(&out).map_err(|e| format!("{}: {e}", out.display()))?;
            let index = read_index(&bytes)?;
            (
                compare(&index, &graph, "", &dir),
                Some(compare_reads(&index, &graph, "", &dir)),
            )
        };
        println!("== {} ({})", project.name, project.language);
        report(&score, &graph, sample);
        let mut floors = vec![
            ("precision", score.precision(), Some(project.precision)),
            ("recall", score.recall(), Some(project.recall)),
        ];
        if let Some(reads) = &reads {
            println!("-- reads of constants");
            report(reads, &graph, sample);
            floors.push((
                "reads precision",
                reads.precision(),
                project.reads_precision,
            ));
            floors.push(("reads recall", reads.recall(), project.reads_recall));
        } else if project.reads_precision.is_some() || project.reads_recall.is_some() {
            return Err(format!(
                "{}: reads are measured by a SCIP index only",
                project.name
            ));
        }
        measured += 1;
        // Floors are kept to a tenth of a percent, as the report shows them.
        let tenth = |x: f64| (x * 1000.0).round();
        for (what, got, floor) in floors {
            let Some(floor) = floor else { continue };
            if tenth(got) < tenth(floor) {
                below.push(format!(
                    "{}: {what} {} is below the floor {}",
                    project.name,
                    percent(got),
                    percent(floor)
                ));
            } else if tenth(got) > tenth(floor) + 5.0 {
                println!(
                    "   {what} is {} over the floor {}: raise it in projects.toml",
                    percent(got - floor),
                    percent(floor)
                );
            }
        }
    }
    if measured == 0 {
        return Err("no project was measured".to_owned());
    }
    if check && !below.is_empty() {
        for line in &below {
            eprintln!("{line}");
        }
        return Ok(ExitCode::FAILURE);
    }
    Ok(ExitCode::SUCCESS)
}
