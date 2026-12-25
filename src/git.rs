//! Reads a repo through the `git` binary: one `rev-list` for the shape of the
//! history and one long-lived `cat-file --batch` for the objects.

use std::fmt;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use crate::error::{Error, Result};

/// An object id. Holds SHA-1 and SHA-256 ids alike.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Oid {
    bytes: [u8; 32],
    len: u8,
}

impl Oid {
    pub fn from_hex(hex: &str) -> Option<Self> {
        if hex.len() != 40 && hex.len() != 64 {
            return None;
        }
        let mut bytes = [0; 32];
        for (i, slot) in bytes.iter_mut().take(hex.len() / 2).enumerate() {
            *slot = u8::from_str_radix(hex.get(i * 2..i * 2 + 2)?, 16).ok()?;
        }
        Some(Oid {
            bytes,
            len: (hex.len() / 2) as u8,
        })
    }

    fn from_raw(raw: &[u8]) -> Self {
        let mut bytes = [0; 32];
        bytes[..raw.len()].copy_from_slice(raw);
        Oid {
            bytes,
            len: raw.len() as u8,
        }
    }

    pub fn short(&self) -> String {
        self.to_string()[..8].to_string()
    }
}

impl fmt::Display for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for b in &self.bytes[..self.len as usize] {
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

impl fmt::Debug for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self}")
    }
}

#[derive(Debug, Clone)]
pub struct Commit {
    pub oid: Oid,
    /// Indexes into the commit list, first parent first.
    pub parents: Vec<usize>,
    pub tree: Oid,
    /// Author time, unix seconds.
    pub time: i64,
    pub subject: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    Tree,
    Blob,
    /// Symlinks and submodules, which hold no lines of their own.
    Other,
}

#[derive(Debug, Clone)]
pub struct TreeEntry {
    pub name: String,
    pub kind: EntryKind,
    pub oid: Oid,
}

pub struct Repo {
    dir: PathBuf,
    // Held so the process is reaped on drop, after its stdin closes.
    child: Child,
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
}

fn command(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(dir)
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("LC_ALL", "C");
    cmd
}

impl Repo {
    pub fn open(dir: &Path) -> Result<Self> {
        // Fails with git's own message when `dir` is not a repo.
        run(dir, &["rev-parse", "--git-dir"])?;
        let mut child = command(dir)
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(Error::GitMissing)?;
        let stdin = child.stdin.take();
        let stdout = BufReader::new(child.stdout.take().expect("stdout is piped"));
        Ok(Repo {
            dir: dir.to_path_buf(),
            child,
            stdin,
            stdout,
        })
    }

    /// The repo's name: its origin's last path segment, else its directory's.
    pub fn name(&self) -> String {
        let origin = run(&self.dir, &["config", "--get", "remote.origin.url"]).unwrap_or_default();
        let origin = origin.trim().trim_end_matches('/');
        let last = origin.rsplit(['/', ':']).next().unwrap_or_default();
        let last = last.strip_suffix(".git").unwrap_or(last);
        if !last.is_empty() {
            return last.to_string();
        }
        run(&self.dir, &["rev-parse", "--show-toplevel"])
            .ok()
            .and_then(|top| {
                Path::new(top.trim())
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
            })
            .unwrap_or_else(|| "repo".to_string())
    }

    /// The repo's web address, when its origin is a forge known to have one.
    pub fn web_url(&self) -> Option<String> {
        web_url(
            run(&self.dir, &["config", "--get", "remote.origin.url"])
                .ok()?
                .trim(),
        )
    }

    /// Every commit reachable from `rev`, parents before children.
    pub fn commits(&mut self, rev: &str) -> Result<Vec<Commit>> {
        let tip = format!("{rev}^{{commit}}");
        if run(&self.dir, &["rev-parse", "--verify", "--quiet", &tip]).is_err() {
            return Err(Error::NoCommits(rev.to_string()));
        }
        // rev-list, not the commit objects, for the parents: it knows where a
        // shallow clone ends.
        let list = run(
            &self.dir,
            &["rev-list", "--topo-order", "--reverse", "--parents", &tip],
        )?;
        let mut index = std::collections::HashMap::new();
        let mut commits = Vec::new();
        for line in list.lines() {
            let mut ids = line.split(' ').map(|hex| {
                Oid::from_hex(hex).ok_or_else(|| Error::GitProtocol {
                    what: "rev-list".to_string(),
                })
            });
            let Some(oid) = ids.next().transpose()? else {
                continue;
            };
            let parents = ids
                .map(|p| p.map(|p| index.get(&p).copied()))
                .collect::<Result<Vec<Option<usize>>>>()?
                .into_iter()
                .flatten()
                .collect();
            let commit = parse_commit(oid, parents, &self.object(oid)?)?;
            index.insert(oid, commits.len());
            commits.push(commit);
        }
        Ok(commits)
    }

    /// Tags by the commit they point at.
    pub fn tags(&self) -> Result<Vec<(Oid, String)>> {
        let out = run(
            &self.dir,
            &[
                "for-each-ref",
                "refs/tags",
                "--format=%(objectname) %(*objectname) %(refname:short)",
            ],
        )?;
        Ok(out
            .lines()
            .filter_map(|line| {
                let mut parts = line.splitn(3, ' ');
                let object = parts.next()?;
                let peeled = parts.next()?;
                let name = parts.next()?;
                let hex = if peeled.is_empty() { object } else { peeled };
                Some((Oid::from_hex(hex)?, name.to_string()))
            })
            .collect())
    }

    pub fn object(&mut self, oid: Oid) -> Result<Vec<u8>> {
        let protocol = || Error::GitProtocol {
            what: oid.to_string(),
        };
        let stdin = self.stdin.as_mut().ok_or_else(protocol)?;
        writeln!(stdin, "{oid}")
            .and_then(|()| stdin.flush())
            .map_err(|_| protocol())?;
        let mut header = String::new();
        self.stdout.read_line(&mut header).map_err(|_| protocol())?;
        if header.trim_end().ends_with(" missing") {
            return Err(Error::MissingObject(oid.to_string()));
        }
        let size: usize = header
            .trim_end()
            .rsplit(' ')
            .next()
            .and_then(|n| n.parse().ok())
            .ok_or_else(protocol)?;
        // The contents, then a newline cat-file adds.
        let mut body = vec![0; size + 1];
        self.stdout.read_exact(&mut body).map_err(|_| protocol())?;
        body.pop();
        Ok(body)
    }

    pub fn tree(&mut self, oid: Oid) -> Result<Vec<TreeEntry>> {
        let raw = self.object(oid)?;
        let id_len = oid.len as usize;
        let mut entries = Vec::new();
        let mut rest = raw.as_slice();
        while !rest.is_empty() {
            let entry = parse_tree_entry(&mut rest, id_len).ok_or_else(|| Error::GitProtocol {
                what: format!("tree {oid}"),
            })?;
            entries.push(entry);
        }
        Ok(entries)
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        drop(self.stdin.take());
        let _ = self.child.wait();
    }
}

fn run(dir: &Path, args: &[&str]) -> Result<String> {
    let out = command(dir)
        .args(args)
        .output()
        .map_err(Error::GitMissing)?;
    if !out.status.success() {
        return Err(Error::Git {
            args: args.join(" "),
            stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
        });
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Builds the address from the host, owner, and repo alone, so that a token
/// in the origin's URL never ends up in a page.
fn web_url(origin: &str) -> Option<String> {
    let rest = origin.split_once("://").map_or(origin, |(_, rest)| rest);
    let (_, rest) = rest.rsplit_once('@').unwrap_or(("", rest));
    let (host, path) = rest.split_once(['/', ':'])?;
    if !matches!(host, "github.com" | "gitlab.com" | "codeberg.org") {
        return None;
    }
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_./".contains(&b);
    (path.contains('/') && path.bytes().all(plain)).then(|| format!("https://{host}/{path}"))
}

fn parse_tree_entry(rest: &mut &[u8], id_len: usize) -> Option<TreeEntry> {
    let space = rest.iter().position(|b| *b == b' ')?;
    let nul = space + rest[space..].iter().position(|b| *b == 0)?;
    let end = nul + 1 + id_len;
    let kind = match &rest[..space] {
        b"40000" => EntryKind::Tree,
        b"120000" | b"160000" => EntryKind::Other,
        _ => EntryKind::Blob,
    };
    let entry = TreeEntry {
        name: String::from_utf8_lossy(&rest[space + 1..nul]).into_owned(),
        kind,
        oid: Oid::from_raw(rest.get(nul + 1..end)?),
    };
    *rest = &rest[end..];
    Some(entry)
}

fn parse_commit(oid: Oid, parents: Vec<usize>, raw: &[u8]) -> Result<Commit> {
    let bad = || Error::GitProtocol {
        what: format!("commit {oid}"),
    };
    let text = String::from_utf8_lossy(raw);
    let (headers, message) = text.split_once("\n\n").unwrap_or((&text, ""));
    let mut tree = None;
    let mut time = None;
    for line in headers.lines() {
        if let Some(hex) = line.strip_prefix("tree ") {
            tree = tree.or_else(|| Oid::from_hex(hex));
        } else if line.starts_with("author ") {
            // author Name <email> SECONDS ZONE
            time = time.or_else(|| line.rsplit(' ').nth(1)?.parse().ok());
        }
    }
    Ok(Commit {
        oid,
        parents,
        tree: tree.ok_or_else(bad)?,
        time: time.ok_or_else(bad)?,
        subject: subject(message),
    })
}

/// The first line of the message, except for a GitHub merge commit, whose
/// first line names a branch and whose body holds the pull request's title.
fn subject(message: &str) -> String {
    let mut lines = message.lines().map(str::trim).filter(|l| !l.is_empty());
    let first = lines.next().unwrap_or("(no message)");
    if let Some(rest) = first.strip_prefix("Merge pull request #")
        && let Some(title) = lines.next()
    {
        let number = rest.split(' ').next().unwrap_or_default();
        return format!("{title} (#{number})");
    }
    first.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_merge_commit_is_named_by_its_pull_request() {
        assert_eq!(
            subject("Merge pull request #12 from someone/patch-1\n\nadd a thing\n"),
            "add a thing (#12)"
        );
        assert_eq!(subject("add a thing\n\nwith a body\n"), "add a thing");
        assert_eq!(subject("\n"), "(no message)");
    }

    #[test]
    fn a_web_address_never_carries_a_token() {
        let expected = Some("https://github.com/a/b".to_string());
        for origin in [
            "git@github.com:a/b.git",
            "ssh://git@github.com/a/b.git",
            "https://github.com/a/b",
            "https://user:secret@github.com/a/b.git/",
        ] {
            assert_eq!(web_url(origin), expected, "{origin}");
        }
        for origin in [
            "",
            "/srv/git/a/b.git",
            "https://example.com/a/b",
            "git@github.com:a",
        ] {
            assert_eq!(web_url(origin), None, "{origin}");
        }
    }

    #[test]
    fn oids_round_trip() {
        let hex = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
        let oid = Oid::from_hex(hex).unwrap();
        assert_eq!(oid.to_string(), hex);
        assert_eq!(oid.short(), "4b825dc6");
        assert!(Oid::from_hex("4b82").is_none());
        assert!(Oid::from_hex(&"z".repeat(40)).is_none());
    }
}
