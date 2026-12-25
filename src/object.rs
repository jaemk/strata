//! What is read from a repo, however it is read: from a clone by [`crate::git`]
//! or out of a packfile by [`crate::pack`].

use std::fmt;
use std::rc::Rc;

use crate::error::{Error, Result};

pub type Bytes = Rc<Vec<u8>>;

/// Where the history comes from.
pub trait Repo {
    fn name(&self) -> String;

    /// The repo's web address, when it is on a forge known to have one.
    fn web_url(&self) -> Option<String>;

    /// Every commit reachable from the one to read, parents before children.
    fn commits(&mut self) -> Result<Vec<Commit>>;

    /// Tags by the commit they point at.
    fn tags(&self) -> Result<Vec<(Oid, String)>>;

    fn object(&mut self, oid: Oid) -> Result<Bytes>;

    /// A file's contents, or `None` if it was left out for its size.
    fn blob(&mut self, oid: Oid) -> Result<Option<Bytes>> {
        self.object(oid).map(Some)
    }

    fn tree(&mut self, oid: Oid) -> Result<Vec<TreeEntry>> {
        let raw = self.object(oid)?;
        let mut entries = Vec::new();
        let mut rest = raw.as_slice();
        while !rest.is_empty() {
            let entry = parse_tree_entry(&mut rest, oid.len as usize).ok_or_else(|| {
                Error::GitProtocol {
                    what: format!("tree {oid}"),
                }
            })?;
            entries.push(entry);
        }
        Ok(entries)
    }
}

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

    pub fn from_raw(raw: &[u8]) -> Self {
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

/// The parents a commit names, which a shallow clone may not have.
pub fn parent_ids(raw: &[u8]) -> Vec<Oid> {
    String::from_utf8_lossy(raw)
        .lines()
        .take_while(|line| !line.is_empty())
        .filter_map(|line| Oid::from_hex(line.strip_prefix("parent ")?))
        .collect()
}

pub fn parse_commit(oid: Oid, parents: Vec<usize>, raw: &[u8]) -> Result<Commit> {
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
    fn parents_are_read_from_the_headers_alone() {
        let (a, b) = ("a".repeat(40), "b".repeat(40));
        let raw = format!("tree {a}\nparent {a}\nparent {b}\nauthor x\n\nparent {a}\n");
        let ids: Vec<String> = parent_ids(raw.as_bytes())
            .iter()
            .map(Oid::to_string)
            .collect();
        assert_eq!(ids, [a, b]);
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
