//! Walks a repo's history once, oldest commit first, giving every line an id
//! when it appears and following it until it goes.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

use globset::{Glob, GlobSet, GlobSetBuilder};

use crate::error::{Error, Result};
use crate::follow::{Loose, carry, similarity, split_lines};
use crate::object::{Bytes, Commit, EntryKind, Oid, Repo};

/// Files that are generated or not the repo's own work.
const DEFAULT_EXCLUDES: &[&str] = &[
    "**/Cargo.lock",
    "**/package-lock.json",
    "**/npm-shrinkwrap.json",
    "**/yarn.lock",
    "**/pnpm-lock.yaml",
    "**/poetry.lock",
    "**/uv.lock",
    "**/Gemfile.lock",
    "**/composer.lock",
    "**/go.sum",
    "**/*.min.js",
    "**/*.min.css",
    "**/*.map",
    "**/*.svg",
    "**/node_modules/**",
    "**/vendor/**",
];

/// Above this many deleted-by-added pairs, only files that kept their name are
/// checked for being renames.
const MAX_RENAME_PAIRS: usize = 10_000;
const RENAME_SIMILARITY: f64 = 0.5;

pub struct Options {
    pub excludes: Vec<String>,
    pub default_excludes: bool,
    /// Keep a line's age when it is re-wrapped, re-indented, or moved. Without
    /// it, ages come out as in a plain `git blame`.
    pub follow: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            excludes: Vec::new(),
            default_excludes: true,
            follow: true,
        }
    }
}

/// Lines of one bed gained or lost in one directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Change {
    pub bed: u32,
    pub dir: u32,
    pub delta: i32,
}

/// A file as it stands at the end of the history.
pub struct HeadFile {
    pub path: String,
    pub dir: u32,
    pub blob: Oid,
    pub lines: Rc<[u32]>,
}

pub struct History {
    pub name: String,
    pub url: Option<String>,
    pub commits: Vec<Commit>,
    /// The first-parent chain, oldest first, as indexes into `commits`. Each
    /// of these commits lays one bed; a bed's number is its place here.
    pub mainline: Vec<usize>,
    /// What each mainline commit did to the beds, its own included.
    pub changes: Vec<Vec<Change>>,
    pub dirs: Vec<String>,
    /// The commit that wrote each line, by line id.
    pub born: Vec<u32>,
    /// The bed each line lies in, by line id.
    pub bed: Vec<u32>,
    pub files: Vec<HeadFile>,
    /// Released versions, by the bed that brought them in.
    pub releases: Vec<(u32, String)>,
}

#[derive(Clone)]
struct File {
    blob: Oid,
    lines: Rc<[u32]>,
}

type Files = HashMap<Rc<str>, File>;

/// A file a commit wrote, while its lines are still being explained.
struct Written {
    path: Rc<str>,
    blob: Oid,
    text: Bytes,
    ids: Vec<Option<u32>>,
    is_new: bool,
}

/// A file as it was before the commit, with the lines nothing has claimed.
struct Before {
    path: Rc<str>,
    blob: Oid,
    text: Bytes,
    ids: Rc<[u32]>,
    kept: Vec<bool>,
}

const UNLAID: u32 = u32::MAX;

/// `progress` is told how many commits are read, and of how many.
pub fn read(
    repo: &mut dyn Repo,
    options: &Options,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<History> {
    let commits = repo.commits()?;
    let excludes = excludes(options)?;

    let mut mainline = vec![commits.len() - 1];
    while let Some(parent) = commits[mainline[mainline.len() - 1]].parents.first() {
        mainline.push(*parent);
    }
    mainline.reverse();
    let bed_of: HashMap<usize, u32> = mainline.iter().zip(0..).map(|(c, b)| (*c, b)).collect();

    let mut children = vec![0usize; commits.len()];
    for commit in &commits {
        for parent in &commit.parents {
            children[*parent] += 1;
        }
    }

    let mut walk = Walk {
        repo,
        excludes,
        follow: options.follow,
        born: Vec::new(),
        bed: Vec::new(),
        dirs: Dirs::default(),
    };
    let mut states: HashMap<usize, Files> = HashMap::new();
    let mut changes = Vec::with_capacity(mainline.len());
    let mut versions = Versions::default();
    for (index, commit) in commits.iter().enumerate() {
        if index % 32 == 0 {
            progress(index, commits.len());
        }
        // The last child to need a state takes it instead of copying it.
        let mut parents = Vec::with_capacity(commit.parents.len());
        for parent in &commit.parents {
            children[*parent] -= 1;
            let files = if children[*parent] == 0 {
                states.remove(parent)
            } else {
                states.get(parent).cloned()
            };
            parents.push(files.unwrap_or_default());
        }
        let parent_tree = commit.parents.first().map(|p| commits[*p].tree);
        let bed = bed_of.get(&index).copied();
        let (files, delta) = walk.commit(index, commit, parent_tree, parents, bed)?;
        if let Some(bed) = bed {
            changes.push(delta);
            versions.look(walk.repo, bed, &files)?;
        }
        if children[index] > 0 || index + 1 == commits.len() {
            states.insert(index, files);
        }
    }

    let Walk {
        repo,
        born,
        bed,
        dirs,
        ..
    } = walk;
    let head = states.remove(&(commits.len() - 1)).unwrap_or_default();
    let mut files: Vec<HeadFile> = head
        .into_iter()
        .map(|(path, file)| HeadFile {
            dir: dirs.find(&path),
            path: path.to_string(),
            blob: file.blob,
            lines: file.lines,
        })
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    if born.is_empty() {
        return Err(Error::NothingToDraw);
    }

    let mut releases = versions.found;
    if releases.is_empty() {
        releases = tagged_releases(repo, &commits, &bed_of)?;
    }
    Ok(History {
        name: repo.name(),
        url: repo.web_url(),
        commits,
        mainline,
        changes,
        dirs: dirs.names,
        born,
        bed,
        files,
        releases,
    })
}

impl History {
    /// Reads the text of the files at the end of the history.
    pub fn texts(&self, repo: &mut dyn Repo) -> Result<Vec<Bytes>> {
        self.files.iter().map(|f| repo.object(f.blob)).collect()
    }
}

struct Walk<'r> {
    repo: &'r mut dyn Repo,
    excludes: GlobSet,
    follow: bool,
    born: Vec<u32>,
    bed: Vec<u32>,
    dirs: Dirs,
}

impl Walk<'_> {
    fn commit(
        &mut self,
        index: usize,
        commit: &Commit,
        parent_tree: Option<Oid>,
        mut parents: Vec<Files>,
        bed: Option<u32>,
    ) -> Result<(Files, Vec<Change>)> {
        let mut changed = Vec::new();
        self.diff_trees(parent_tree, Some(commit.tree), "", &mut changed)?;

        let mut files = if parents.is_empty() {
            Files::new()
        } else {
            parents.remove(0)
        };
        let others = parents;

        // Net change per line and directory. A line that only moved within a
        // directory cancels out.
        let mut net: HashMap<(u32, u32), i32> = HashMap::new();
        let mut written: Vec<Written> = Vec::new();
        let mut before: Vec<Before> = Vec::new();
        for (path, blob) in changed {
            let path: Rc<str> = path.into();
            let dir = self.dirs.index(&path);
            let old = files.remove(&path);
            if let Some(old) = &old {
                for id in old.lines.iter() {
                    *net.entry((*id, dir)).or_default() -= 1;
                }
            }
            // A merge that took this file whole from another parent.
            if let Some(file) = blob.and_then(|blob| {
                others
                    .iter()
                    .filter_map(|files| files.get(&path))
                    .find(|file| file.blob == blob)
            }) {
                for id in file.lines.iter() {
                    *net.entry((*id, dir)).or_default() += 1;
                }
                files.insert(path, file.clone());
                continue;
            }
            let old = match old {
                Some(old) => Some(Before {
                    path: path.clone(),
                    blob: old.blob,
                    text: self.repo.object(old.blob)?,
                    kept: vec![false; old.lines.len()],
                    ids: old.lines,
                }),
                None => None,
            };
            let text = match blob {
                Some(blob) => self.repo.blob(blob)?.map(|text| (blob, text)),
                None => None,
            };
            let text = text.filter(|(_, text)| !is_binary(text));
            if let Some((blob, text)) = text {
                let lines = split_lines(&text);
                let mut ids = vec![None; lines.len()];
                let mut old = old;
                if let Some(old) = &mut old {
                    old.fill(&lines, &mut ids, self.follow);
                }
                for file in others.iter().filter_map(|files| files.get(&path)) {
                    let text = self.repo.object(file.blob)?;
                    let from = carry(&split_lines(&text), &lines, self.follow);
                    for (id, from) in ids.iter_mut().zip(from) {
                        *id = id.or(from.map(|i| file.lines[i]));
                    }
                }
                let is_new = old.is_none() && ids.iter().all(Option::is_none);
                before.extend(old);
                written.push(Written {
                    path,
                    blob,
                    ids,
                    is_new,
                    text,
                });
            } else {
                before.extend(old);
            }
        }

        follow_renames(&mut written, &mut before, self.follow);
        if self.follow {
            let mut loose = Loose::default();
            for old in &before {
                let lines = split_lines(&old.text);
                loose.add(
                    lines
                        .into_iter()
                        .enumerate()
                        .filter(|(i, _)| !old.kept[*i])
                        .map(|(i, text)| (i, text, old.ids[i])),
                );
            }
            for file in &mut written {
                if file.ids.iter().any(Option::is_none) {
                    loose.claim(&split_lines(&file.text), &mut file.ids);
                }
            }
        }

        for file in written {
            let dir = self.dirs.index(&file.path);
            let lines: Rc<[u32]> = file
                .ids
                .into_iter()
                .map(|id| {
                    id.unwrap_or_else(|| {
                        self.born.push(index as u32);
                        self.bed.push(UNLAID);
                        self.born.len() as u32 - 1
                    })
                })
                .collect();
            for id in lines.iter() {
                *net.entry((*id, dir)).or_default() += 1;
            }
            files.insert(
                file.path,
                File {
                    blob: file.blob,
                    lines,
                },
            );
        }

        let mut delta: BTreeMap<(u32, u32), i32> = BTreeMap::new();
        if let Some(current) = bed {
            for ((id, dir), n) in net {
                if n == 0 {
                    continue;
                }
                let bed = &mut self.bed[id as usize];
                if *bed == UNLAID {
                    *bed = current;
                }
                *delta.entry((*bed, dir)).or_default() += n;
            }
        }
        let delta = delta
            .into_iter()
            .filter(|(_, n)| *n != 0)
            .map(|((bed, dir), delta)| Change { bed, dir, delta })
            .collect();
        Ok((files, delta))
    }

    /// Lists the paths that differ between two trees, with their new blob.
    fn diff_trees(
        &mut self,
        old: Option<Oid>,
        new: Option<Oid>,
        prefix: &str,
        out: &mut Vec<(String, Option<Oid>)>,
    ) -> Result<()> {
        if old == new {
            return Ok(());
        }
        // (old tree, old blob, new tree, new blob) by name. A name can go from
        // a file to a directory in one commit.
        type Sides = [Option<Oid>; 4];
        let mut names: BTreeMap<String, Sides> = BTreeMap::new();
        for (side, tree) in [(0, old), (2, new)] {
            let Some(tree) = tree else { continue };
            for entry in self.repo.tree(tree)? {
                let slot = match entry.kind {
                    EntryKind::Tree => side,
                    EntryKind::Blob => side + 1,
                    EntryKind::Other => continue,
                };
                names.entry(entry.name).or_default()[slot] = Some(entry.oid);
            }
        }
        for (name, [old_tree, old_blob, new_tree, new_blob]) in names {
            let path = format!("{prefix}{name}");
            if old_blob != new_blob && !self.excludes.is_match(&path) {
                out.push((path.clone(), new_blob));
            }
            if old_tree != new_tree {
                self.diff_trees(old_tree, new_tree, &format!("{path}/"), out)?;
            }
        }
        Ok(())
    }
}

impl Before {
    /// Fills in the ids of the lines that continue this version's.
    fn fill(&mut self, new: &[&[u8]], ids: &mut [Option<u32>], reflowed: bool) {
        let from = carry(&split_lines(&self.text), new, reflowed);
        for (id, from) in ids.iter_mut().zip(from) {
            if let Some(from) = from
                && id.is_none()
            {
                *id = Some(self.ids[from]);
                self.kept[from] = true;
            }
        }
    }
}

/// Pairs files that vanished with files that appeared, best match first.
fn follow_renames(written: &mut [Written], before: &mut [Before], reflowed: bool) {
    let gone: Vec<usize> = (0..before.len())
        .filter(|b| !written.iter().any(|w| w.path == before[*b].path))
        .collect();
    let new: Vec<usize> = (0..written.len()).filter(|w| written[*w].is_new).collect();
    let same_name_only = gone.len() * new.len() > MAX_RENAME_PAIRS;
    let mut pairs = Vec::new();
    for b in &gone {
        let old = &before[*b];
        let old_lines = split_lines(&old.text);
        for w in &new {
            let new = &written[*w];
            if same_name_only && file_name(&old.path) != file_name(&new.path) {
                continue;
            }
            let score = if old.blob == new.blob {
                2.0
            } else {
                similarity(&old_lines, &split_lines(&new.text))
            };
            if score >= RENAME_SIMILARITY {
                pairs.push((score, *b, *w));
            }
        }
    }
    pairs.sort_by(|x, y| y.0.total_cmp(&x.0).then((x.1, x.2).cmp(&(y.1, y.2))));
    let mut taken = vec![false; before.len()];
    for (_, b, w) in pairs {
        if taken[b] || !written[w].is_new {
            continue;
        }
        taken[b] = true;
        written[w].is_new = false;
        let Written { text, ids, .. } = &mut written[w];
        before[b].fill(&split_lines(text), ids, reflowed);
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn is_binary(text: &[u8]) -> bool {
    text.iter().take(8000).any(|b| *b == 0)
}

fn excludes(options: &Options) -> Result<GlobSet> {
    let mut set = GlobSetBuilder::new();
    if options.default_excludes {
        for pattern in DEFAULT_EXCLUDES {
            set.add(Glob::new(pattern)?);
        }
    }
    for pattern in &options.excludes {
        set.add(Glob::new(pattern)?);
        // `docs` and `docs/` both mean everything under docs.
        set.add(Glob::new(&format!("{}/**", pattern.trim_end_matches('/')))?);
    }
    Ok(set.build()?)
}

/// The parts of a repo: its top-level directories, one deeper inside the usual
/// monorepo ones.
#[derive(Default)]
struct Dirs {
    names: Vec<String>,
    index: HashMap<String, u32>,
}

pub const ROOT_FILES: &str = "root files";

impl Dirs {
    fn name(path: &str) -> &str {
        let mut slashes = path.match_indices('/').map(|(i, _)| i);
        let Some(first) = slashes.next() else {
            return ROOT_FILES;
        };
        if matches!(
            &path[..first],
            "crates" | "packages" | "apps" | "libs" | "modules" | "services"
        ) && let Some(second) = slashes.next()
        {
            return &path[..second];
        }
        &path[..first]
    }

    fn index(&mut self, path: &str) -> u32 {
        let name = Self::name(path);
        if let Some(i) = self.index.get(name) {
            return *i;
        }
        let i = self.names.len() as u32;
        self.names.push(name.to_string());
        self.index.insert(name.to_string(), i);
        i
    }

    fn find(&self, path: &str) -> u32 {
        self.index.get(Self::name(path)).copied().unwrap_or(0)
    }
}

/// Watches the version in the root manifest along the mainline.
#[derive(Default)]
struct Versions {
    manifest: Option<Oid>,
    last: Option<String>,
    found: Vec<(u32, String)>,
}

impl Versions {
    fn look(&mut self, repo: &mut dyn Repo, bed: u32, files: &Files) -> Result<()> {
        let Some((name, file)) = ["Cargo.toml", "package.json", "pyproject.toml"]
            .into_iter()
            .find_map(|name| files.get(name).map(|file| (name, file)))
        else {
            return Ok(());
        };
        if self.manifest == Some(file.blob) {
            return Ok(());
        }
        self.manifest = Some(file.blob);
        let text = repo.object(file.blob)?;
        let Some(version) = manifest_version(name, &String::from_utf8_lossy(&text)) else {
            return Ok(());
        };
        if self.last.as_ref() != Some(&version) {
            // The first version seen is where the repo started, not a release.
            if self.last.is_some() && is_release(&version) {
                // A version that was backed out and set again counts once.
                self.found.retain(|(_, found)| *found != version);
                self.found.push((bed, version.clone()));
            }
            self.last = Some(version);
        }
        Ok(())
    }
}

fn is_release(version: &str) -> bool {
    version.split('.').count() >= 2
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

fn manifest_version(name: &str, text: &str) -> Option<String> {
    if name.ends_with(".json") {
        let json: serde_json::Value = serde_json::from_str(text).ok()?;
        return json.get("version")?.as_str().map(str::to_string);
    }
    let mut in_package = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_package = matches!(
                line,
                "[package]" | "[workspace.package]" | "[project]" | "[tool.poetry]"
            );
        } else if in_package && let Some((key, value)) = line.split_once('=') {
            let value = value.split('#').next().unwrap_or_default().trim();
            if key.trim() == "version" && value.starts_with('"') {
                return Some(value.trim_matches('"').to_string());
            }
        }
    }
    None
}

fn tagged_releases(
    repo: &dyn Repo,
    commits: &[Commit],
    bed_of: &HashMap<usize, u32>,
) -> Result<Vec<(u32, String)>> {
    let index: HashMap<Oid, usize> = commits.iter().zip(0..).map(|(c, i)| (c.oid, i)).collect();
    let mut found: Vec<(u32, String)> = repo
        .tags()?
        .into_iter()
        .filter_map(|(oid, tag)| {
            let version = tag.strip_prefix('v').unwrap_or(&tag);
            let bed = bed_of.get(index.get(&oid)?)?;
            is_release(version).then(|| (*bed, version.to_string()))
        })
        .collect();
    found.sort();
    found.dedup_by_key(|(bed, _)| *bed);
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_come_from_the_package_table() {
        let toml = "[dependencies]\nversion = \"9.9\"\n[package]\nname = \"x\"\nversion = \"1.2.3\" # now\n";
        assert_eq!(
            manifest_version("Cargo.toml", toml).as_deref(),
            Some("1.2.3")
        );
        assert_eq!(
            manifest_version("package.json", r#"{"version":"0.4.0"}"#).as_deref(),
            Some("0.4.0")
        );
        assert_eq!(
            manifest_version("Cargo.toml", "[package]\nversion.workspace = true\n"),
            None
        );
    }

    #[test]
    fn prereleases_are_not_releases() {
        assert!(is_release("1.2.3"));
        assert!(!is_release("1.2.3-rc.1"));
        assert!(!is_release("nightly"));
        assert!(!is_release("1..3"));
    }

    #[test]
    fn parts_go_one_deeper_in_a_monorepo() {
        assert_eq!(Dirs::name("README.md"), ROOT_FILES);
        assert_eq!(Dirs::name("src/lib.rs"), "src");
        assert_eq!(Dirs::name("src/a/b.rs"), "src");
        assert_eq!(Dirs::name("crates/core/src/lib.rs"), "crates/core");
        assert_eq!(Dirs::name("crates/README.md"), "crates");
    }

    #[test]
    fn binary_files_are_told_by_a_nul() {
        assert!(is_binary(b"\x89PNG\0\0"));
        assert!(!is_binary("caf\u{e9}\n".as_bytes()));
    }
}
