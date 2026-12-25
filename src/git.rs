//! Reads a clone through the `git` binary: one `rev-list` for the shape of the
//! history and one long-lived `cat-file --batch` for the objects.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::rc::Rc;

use crate::error::{Error, Result};
use crate::object::{Bytes, Commit, Oid, Repo, parse_commit};

pub struct Local {
    dir: PathBuf,
    rev: String,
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

impl Local {
    /// The repo at `dir`, to be read up to `rev`.
    pub fn open(dir: &Path, rev: &str) -> Result<Self> {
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
        Ok(Local {
            dir: dir.to_path_buf(),
            rev: rev.to_string(),
            child,
            stdin,
            stdout,
        })
    }
}

impl Repo for Local {
    /// Its origin's last path segment, else its directory's.
    fn name(&self) -> String {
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

    fn web_url(&self) -> Option<String> {
        web_url(
            run(&self.dir, &["config", "--get", "remote.origin.url"])
                .ok()?
                .trim(),
        )
    }

    fn commits(&mut self) -> Result<Vec<Commit>> {
        let tip = format!("{}^{{commit}}", self.rev);
        if run(&self.dir, &["rev-parse", "--verify", "--quiet", &tip]).is_err() {
            return Err(Error::NoCommits(self.rev.clone()));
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

    fn tags(&self) -> Result<Vec<(Oid, String)>> {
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

    fn object(&mut self, oid: Oid) -> Result<Bytes> {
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
        Ok(Rc::new(body))
    }
}

impl Drop for Local {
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
