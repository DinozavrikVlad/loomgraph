//! Keeps a project's graph in step with its files. `query`, `explain`,
//! `path`, `view` and the MCP server build the graph when it is missing and
//! again when a file was added, removed or changed since, so an agent never
//! has to run `build` first.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Instant, UNIX_EPOCH};

use rayon::prelude::*;

use crate::build::{OUT_DIR, Summary, Walk, build_from, reads, walk};
use crate::cache::{self, Cache};
use crate::graph::{FORMAT, Graph};

/// The graph's file under the output folder.
pub const GRAPH: &str = "graph.json";
/// Next to the graph: what the files and this program looked like when it
/// was built.
const STAMP: &str = "stamp";
/// Next to the graph: the file a build holds locked.
const LOCK: &str = "lock";
/// Next to the graph: what its build left unread, a path to a line. Kept
/// apart so the graph's bytes stay those of the tree.
const UNREAD: &str = "unread";

/// A graph built because the one on disk was missing or stale.
#[derive(Debug)]
pub struct Built {
    pub graph: Graph,
    pub summary: Summary,
    pub seconds: f64,
    /// Where it was written.
    pub path: PathBuf,
}

/// The project `start` belongs to: the nearest folder at or above it that
/// holds a graph or a `.git`. Outside both, which folder to read is the
/// caller's choice: `loomgraph build <folder>`. Nor is the home folder, or
/// one above it, ever a project on its own: under git, as a repository of
/// settings makes it, it would take in every folder outside a repository,
/// and the first question there would read the whole home.
///
/// # Errors
/// No such folder, or it is the home folder or holds it.
pub fn project(start: &Path) -> Result<PathBuf, String> {
    let start = std::path::absolute(start).map_err(|e| e.to_string())?;
    let home = home();
    let found = start
        .ancestors()
        .find(|dir| dir.join(OUT_DIR).join(GRAPH).is_file() || dir.join(".git").exists())
        .ok_or_else(|| {
            format!(
                "{} is not in a git repository and has no {OUT_DIR}/{GRAPH} above it: \
                 run `loomgraph build <folder>`",
                start.display()
            )
        })?;
    if let Some(home) = home
        && std::fs::canonicalize(found).is_ok_and(|dir| home.starts_with(dir))
    {
        return Err(format!(
            "{} is the home folder or holds it, and loomgraph doesn't build its graph on its \
             own: run `loomgraph build <folder>` for the folder you mean, then run the command \
             in that folder, or pass its graph with `--graph` where the command takes it",
            found.display()
        ));
    }
    Ok(found.to_path_buf())
}

/// The user's home folder, as the system names it, resolved.
fn home() -> Option<PathBuf> {
    ["HOME", "USERPROFILE"]
        .iter()
        .filter_map(std::env::var_os)
        .find(|v| !v.is_empty())
        .and_then(|v| std::fs::canonicalize(v).ok())
}

/// A fingerprint of the tree as `build` reads it: every file's path, the
/// size and time of change of each file it reads, what the walk left
/// unread, and this program. A file added, removed or saved changes it; so
/// does a new loomgraph, which may read the same files differently. A log
/// that grows, which the build never reads, does not.
///
/// # Errors
/// `root` can't be walked.
pub fn stamp(root: &Path) -> Result<String, String> {
    let Walk {
        files: paths,
        unread,
    } = walk(root)?;
    let marks: Vec<Option<(u64, u128)>> = paths
        .par_iter()
        .map(|path| {
            reads(path).then(|| {
                std::fs::metadata(root.join(path)).map_or((0, 0), |m| (m.len(), changed(&m)))
            })
        })
        .collect();
    let mut hash = Fnv::default();
    hash.write(PROGRAM.as_bytes());
    for (path, mark) in paths.iter().zip(marks) {
        hash.write(path.as_bytes());
        hash.write(&[0]);
        if let Some((len, time)) = mark {
            hash.write(&len.to_le_bytes());
            hash.write(&time.to_le_bytes());
        }
    }
    for path in &unread {
        hash.write(path.as_bytes());
        hash.write(&[0]);
    }
    // The model's answers are part of the graph, though they live in the
    // output folder that the walk above skips.
    let (len, time) = std::fs::metadata(root.join(OUT_DIR).join(crate::about::STORE))
        .map_or((0, 0), |m| (m.len(), changed(&m)));
    hash.write(&len.to_le_bytes());
    hash.write(&time.to_le_bytes());
    Ok(format!("{:016x}\n", hash.0))
}

/// This program as the stamp knows it: its version, the graph format and
/// the size and time of its file, so a rebuilt binary with the same
/// version still counts as new. Read once: a server that outlives an
/// upgrade keeps telling its graphs apart from the new binary's.
static PROGRAM: LazyLock<String> = LazyLock::new(|| {
    let exe = std::env::current_exe()
        .and_then(std::fs::metadata)
        .map_or((0, 0), |m| (m.len(), changed(&m)));
    format!("{} {FORMAT} {} {}", env!("CARGO_PKG_VERSION"), exe.0, exe.1)
});

fn changed(meta: &std::fs::Metadata) -> u128 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos())
}

/// FNV-1a: the same bytes give the same stamp on any machine and in any
/// version of Rust, which the standard hasher doesn't promise.
struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
    }
}

/// The FNV-1a hash of `text`: the same on any machine and in any version.
pub(crate) fn hash(text: &str) -> u64 {
    let mut hash = Fnv::default();
    hash.write(text.as_bytes());
    hash.0
}

/// The graph of `root`, built first when it is missing or stale. Returns
/// its path and, when it was built now, what the build gave.
///
/// # Errors
/// `root` can't be walked, or the graph can't be written.
pub fn ensure(root: &Path) -> Result<(PathBuf, Option<Built>), String> {
    let path = root.join(OUT_DIR).join(GRAPH);
    if current(root)? {
        return Ok((path, None));
    }
    // Two builds at once are the usual case: the plugin's refresh at the
    // start of a session and the first question. The second waits for the
    // first and, if no file changed meanwhile, takes its graph.
    let _lock = lock(root)?;
    if current(root)? {
        return Ok((path, None));
    }
    let built = build_now(root)?;
    Ok((built.path.clone(), Some(built)))
}

/// Builds the graph of `root` whether or not it is current.
///
/// # Errors
/// `root` can't be walked, or the graph can't be written.
pub fn rebuild(root: &Path) -> Result<Built, String> {
    let _lock = lock(root)?;
    build_now(root)
}

/// What the last build of `root` left unread, as its summary names them;
/// empty when it left nothing or no build wrote the list.
#[must_use]
pub fn unread(root: &Path) -> Vec<String> {
    let path = root.join(OUT_DIR).join(UNREAD);
    if !regular(&path) {
        return vec![];
    }
    // A path to a line: 16 MiB is some 100 000 paths.
    crate::graph::read_capped(&path, 16 << 20)
        .map_or_else(|_| vec![], |text| text.lines().map(str::to_owned).collect())
}

/// Whether the graph on disk was built from the files as they are now.
/// Only files of the output folder's own are taken: a clone can carry a
/// link there to anything, `/dev/zero` included, and one that isn't a file
/// counts as missing, so the build writes a file over its name.
fn current(root: &Path) -> Result<bool, String> {
    let out = root.join(OUT_DIR);
    let kept = read_stamp(&out.join(STAMP));
    Ok(kept == stamp(root)? && regular(&out.join(GRAPH)))
}

/// The stamp at `path`, or nothing when it isn't a regular file. Past the
/// length of a stamp it is not read: it would not match anyway.
fn read_stamp(path: &Path) -> String {
    let mut text = String::new();
    if regular(path)
        && let Ok(file) = std::fs::File::open(path)
    {
        let _ = file.take(64).read_to_string(&mut text);
    }
    text
}

/// Whether `path` is a regular file and not a link.
fn regular(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_file())
}

/// Holds the project's build to this process until the file is dropped.
/// The system lets go of it when the process ends, a crash included.
fn lock(root: &Path) -> Result<std::fs::File, String> {
    let out = folder(root)?;
    let path = out.join(LOCK);
    not_a_link(&path)?;
    let file = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)
        .map_err(|e| format!("can't open {}: {e}", path.display()))?;
    file.lock()
        .map_err(|e| format!("can't lock {}: {e}", path.display()))?;
    Ok(file)
}

/// Builds and writes, with the lock held: the graph and its stamp come
/// from one build, never from two.
fn build_now(root: &Path) -> Result<Built, String> {
    let started = Instant::now();
    // Taken before the files are read: one saved during the build makes
    // the next question build again rather than trust a graph without it.
    let stamp = stamp(root)?;
    let kept = folder(root)?.join(cache::FILE);
    // A link or anything else that isn't a file of the folder's own counts
    // as no last build, as for the graph.
    let last = if regular(&kept) {
        Cache::load(&kept, &PROGRAM)
    } else {
        Cache::default()
    };
    let (graph, summary, lines) = build_from(root, last)?;
    let path = write(root, &graph, &summary.skipped, &stamp)?;
    replace(&kept, &cache::text(&PROGRAM, &lines))?;
    Ok(Built {
        graph,
        summary,
        seconds: started.elapsed().as_secs_f64(),
        path,
    })
}

/// The output folder of `root`, with a `.gitignore` that keeps it out of
/// git, as a cache that can be built again.
///
/// # Errors
/// `root` is not a folder: it is never created. Or the output folder is a
/// link: a cloned repository can carry one to anywhere, and nothing is
/// written through it.
pub(crate) fn folder(root: &Path) -> Result<PathBuf, String> {
    if !root.is_dir() {
        return Err(format!("no folder {}", root.display()));
    }
    let out = root.join(OUT_DIR);
    not_a_link(&out)?;
    std::fs::create_dir_all(&out).map_err(|e| format!("can't create {}: {e}", out.display()))?;
    let ignore = out.join(".gitignore");
    // Anything at the name, a link included, is left as it is.
    if std::fs::symlink_metadata(&ignore).is_err() {
        replace(&ignore, "*\n")?;
    }
    Ok(out)
}

/// An error when `path` is a symbolic link.
fn not_a_link(path: &Path) -> Result<(), String> {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!(
            "{} is a link, and loomgraph writes only to files of its own: remove the link",
            path.display()
        ));
    }
    Ok(())
}

/// Writes `graph`, what its build left `unread` and its `stamp` under
/// `root`.
fn write(root: &Path, graph: &Graph, unread: &[String], stamp: &str) -> Result<PathBuf, String> {
    let out = folder(root)?;
    let path = out.join(GRAPH);
    replace(&path, &graph.to_json())?;
    let mut list = String::new();
    for path in unread {
        list.push_str(path);
        list.push('\n');
    }
    replace(&out.join(UNREAD), &list)?;
    // After the graph: a stamp that outlives a failed write would vouch
    // for the old graph.
    replace(&out.join(STAMP), stamp)?;
    Ok(path)
}

/// Writes next to `path` and renames over it, so a reader never sees half a
/// file. The name is this write's own, of its process and its turn in it:
/// two writes at once never share a file. A link at `path` is replaced, not
/// followed: the rename takes the name itself.
pub(crate) fn replace(path: &Path, text: &str) -> Result<(), String> {
    static TURN: AtomicUsize = AtomicUsize::new(0);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let turn = TURN.fetch_add(1, Ordering::Relaxed);
    let partial = path.with_file_name(format!(".{name}.{}.{turn}.partial", std::process::id()));
    // Whatever holds the name, a link a clone carried included, goes, and
    // the file is made new: a write never follows a link out of the folder.
    let _ = std::fs::remove_file(&partial);
    std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(&partial)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .and_then(|()| std::fs::rename(&partial, path))
        .map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            format!("can't write {}: {e}", path.display())
        })
}
