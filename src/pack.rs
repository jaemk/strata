//! Reads a repo out of a packfile, as GitHub sends it, without git. This is
//! how the hosted page draws a repo in the visitor's own browser.
//!
//! The formats are described in git's `gitformat-pack` and `gitprotocol-v2`.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};
use serde::Deserialize;
use sha1::{Digest, Sha1};

use crate::error::{Error, Result};
use crate::object::{Bytes, Commit, Oid, Repo, parent_ids, parse_commit};

/// Contents kept unpacked, so that a chain of deltas is not followed again for
/// each object on it.
const CACHE_BYTES: usize = 128 * 1024 * 1024;
/// The largest object read. The server asks for files up to a much smaller
/// size, so past this the pack is not one it asked for.
const MAX_OBJECT: usize = 256 * 1024 * 1024;

/// Takes the pack out of the answer to a protocol v2 `fetch`, as it comes in.
#[derive(Default)]
pub struct Receiver {
    rest: Vec<u8>,
    pack: Vec<u8>,
    in_pack: bool,
    ended: bool,
}

impl Receiver {
    pub fn push(&mut self, bytes: &[u8]) -> Result<()> {
        self.rest.extend_from_slice(bytes);
        let mut at = 0;
        while !self.ended
            && let Some(digits) = self.rest.get(at..at + 4)
        {
            let len = std::str::from_utf8(digits)
                .ok()
                .and_then(|hex| usize::from_str_radix(hex, 16).ok())
                .ok_or(Error::Pack("a line has no length"))?;
            match len {
                // Flush: the end of the answer. Delimiter: between two sections.
                0 => self.ended = true,
                1..=3 => {}
                _ => {
                    let Some(line) = self.rest.get(at + 4..at + len) else {
                        break;
                    };
                    if !self.in_pack {
                        if let Some(said) = line.strip_prefix(b"ERR ") {
                            return Err(Error::Remote(said_plainly(said)));
                        }
                        self.in_pack = line.trim_ascii_end() == b"packfile";
                    } else {
                        match line.split_first() {
                            Some((1, data)) => self.pack.extend_from_slice(data),
                            Some((3, said)) => return Err(Error::Remote(said_plainly(said))),
                            // Progress, for people.
                            _ => {}
                        }
                    }
                }
            }
            at += len.max(4);
        }
        self.rest.drain(..at.min(self.rest.len()));
        Ok(())
    }

    pub fn finish(self) -> Result<Vec<u8>> {
        if !self.ended || !self.in_pack {
            return Err(Error::Pack("it ends too early"));
        }
        Ok(self.pack)
    }
}

fn said_plainly(said: &[u8]) -> String {
    crate::section::printable(said.trim_ascii())
}

#[derive(Clone, Copy)]
enum Kind {
    Commit,
    Tree,
    Blob,
    Tag,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Commit => "commit",
            Kind::Tree => "tree",
            Kind::Blob => "blob",
            Kind::Tag => "tag",
        }
    }
}

struct Entry {
    /// Where the entry starts, which is how later ones name it as their base.
    start: usize,
    /// Where its compressed data starts.
    data: usize,
    /// The size of that data once inflated: the object, or a delta to one.
    size: usize,
    kind: Kind,
    base: Option<usize>,
}

struct Pack {
    raw: Vec<u8>,
    entries: Vec<Entry>,
    by_id: HashMap<Oid, usize>,
    cache: Cache,
}

impl Pack {
    fn read(raw: Vec<u8>, progress: &mut dyn FnMut(usize, usize)) -> Result<Self> {
        let word = |at: usize| -> Option<usize> {
            let bytes = raw.get(at..at + 4)?;
            Some(u32::from_be_bytes(bytes.try_into().ok()?) as usize)
        };
        if raw.get(..4) != Some(b"PACK") || !matches!(word(4), Some(2 | 3)) {
            return Err(Error::Pack("it is not a pack"));
        }
        let count = word(8).ok_or(Error::Pack("it ends too early"))?;
        let mut pack = Pack {
            // No more than there can be, whatever the header says.
            entries: Vec::with_capacity(count.min(raw.len() / 8)),
            raw,
            by_id: HashMap::new(),
            cache: Cache::default(),
        };
        let mut at = 12;
        for done in 0..count {
            if done % 1024 == 0 {
                progress(done, count);
            }
            at = pack.entry(at)?;
        }
        // What is left is the checksum.
        if pack.raw.len() != at + 20 {
            return Err(Error::Pack("its end is not where it should be"));
        }
        progress(count, count);
        Ok(pack)
    }

    /// Reads the entry at `at` and gives the place of the next one.
    fn entry(&mut self, start: usize) -> Result<usize> {
        const EARLY: Error = Error::Pack("it ends too early");
        let mut at = start;
        let mut next = |raw: &[u8]| -> Result<u8> {
            at += 1;
            raw.get(at - 1).copied().ok_or(EARLY)
        };
        let first = next(&self.raw)?;
        let mut size = usize::from(first & 15);
        let mut shift = 4;
        let mut byte = first;
        while byte & 128 != 0 {
            byte = next(&self.raw)?;
            size |= usize::from(byte & 127)
                .checked_shl(shift)
                .ok_or(Error::Pack("an object is too large"))?;
            shift += 7;
        }
        let mut base = None;
        let kind = match first >> 4 & 7 {
            1 => Kind::Commit,
            2 => Kind::Tree,
            3 => Kind::Blob,
            4 => Kind::Tag,
            6 => {
                let mut byte = next(&self.raw)?;
                let mut back = usize::from(byte & 127);
                while byte & 128 != 0 {
                    byte = next(&self.raw)?;
                    back = (back + 1) << 7 | usize::from(byte & 127);
                }
                // The base comes first, and the entries are in order.
                let found = start
                    .checked_sub(back)
                    .and_then(|at| self.entries.binary_search_by_key(&at, |e| e.start).ok())
                    .ok_or(Error::Pack("a delta has no base"))?;
                base = Some(found);
                self.entries[found].kind
            }
            // 7 names its base by id, which the server is asked not to do.
            _ => return Err(Error::Pack("an object is of no known type")),
        };
        let (mut contents, used) = inflate(&self.raw[at..], size)?;
        if let Some(base) = base {
            contents = apply(&self.contents(base)?, &contents)?;
        }
        let mut hash = Sha1::new();
        hash.update(format!("{} {}\0", kind.name(), contents.len()));
        hash.update(&contents);
        let index = self.entries.len();
        self.entries.push(Entry {
            start,
            data: at,
            size,
            kind,
            base,
        });
        self.by_id.insert(Oid::from_raw(&hash.finalize()), index);
        self.cache.keep(index, Rc::new(contents));
        Ok(at + used)
    }

    fn contents(&mut self, index: usize) -> Result<Bytes> {
        // Down to something whole, then back up through the deltas.
        let mut chain = Vec::new();
        let mut at = index;
        let mut contents = loop {
            if let Some(kept) = self.cache.get(at) {
                break kept;
            }
            let entry = &self.entries[at];
            match entry.base {
                Some(base) => {
                    chain.push(at);
                    at = base;
                }
                None => {
                    let whole = Rc::new(inflate(&self.raw[entry.data..], entry.size)?.0);
                    self.cache.keep(at, whole.clone());
                    break whole;
                }
            }
        };
        for at in chain.into_iter().rev() {
            let entry = &self.entries[at];
            let (delta, _) = inflate(&self.raw[entry.data..], entry.size)?;
            contents = Rc::new(apply(&contents, &delta)?);
            self.cache.keep(at, contents.clone());
        }
        Ok(contents)
    }
}

/// Unpacks `size` bytes, and tells how many they were packed in.
fn inflate(packed: &[u8], size: usize) -> Result<(Vec<u8>, usize)> {
    if size > MAX_OBJECT {
        return Err(Error::Pack("an object is too large"));
    }
    let mut out = vec![0; size];
    let flags = inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER
        | inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let mut inflater = Box::<DecompressorOxide>::default();
    let (status, used, written) = decompress(&mut inflater, packed, &mut out, 0, flags);
    if status != TINFLStatus::Done || written != size {
        return Err(Error::Pack("an object does not unpack"));
    }
    Ok((out, used))
}

/// Builds an object from its base and what git says to copy and insert.
fn apply(base: &[u8], delta: &[u8]) -> Result<Vec<u8>> {
    const BAD: Error = Error::Pack("a delta does not fit its base");
    fn size(delta: &mut &[u8]) -> Option<usize> {
        let mut size = 0usize;
        for shift in (0..).step_by(7) {
            let (byte, rest) = delta.split_first()?;
            *delta = rest;
            size |= usize::from(byte & 127).checked_shl(shift)?;
            if byte & 128 == 0 {
                break;
            }
        }
        Some(size)
    }
    let mut rest = delta;
    let from = size(&mut rest).ok_or(BAD)?;
    let to = size(&mut rest).ok_or(BAD)?;
    if from != base.len() || to > MAX_OBJECT {
        return Err(BAD);
    }
    let mut out = Vec::with_capacity(to);
    while let Some((op, after)) = rest.split_first() {
        rest = after;
        if op & 128 == 0 {
            let len = usize::from(*op);
            // 0 is reserved.
            if len == 0 || len > rest.len() {
                return Err(BAD);
            }
            out.extend_from_slice(&rest[..len]);
            rest = &rest[len..];
            continue;
        }
        // Which bytes of the offset (4) and length (3) are there, lowest first.
        let mut parts = [0usize; 7];
        for (i, part) in parts.iter_mut().enumerate() {
            if op & 1 << i != 0 {
                let (byte, after) = rest.split_first().ok_or(BAD)?;
                *part = usize::from(*byte);
                rest = after;
            }
        }
        let [a, b, c, d, x, y, z] = parts;
        let at = a | b << 8 | c << 16 | d << 24;
        let len = match x | y << 8 | z << 16 {
            0 => 0x10000,
            len => len,
        };
        let copied = at.checked_add(len).and_then(|end| base.get(at..end));
        out.extend_from_slice(copied.ok_or(BAD)?);
        if out.len() > to {
            return Err(BAD);
        }
    }
    if out.len() != to {
        return Err(BAD);
    }
    Ok(out)
}

/// The contents used last, up to `CACHE_BYTES` of them.
#[derive(Default)]
struct Cache {
    kept: HashMap<usize, (Bytes, u64)>,
    bytes: usize,
    clock: u64,
}

impl Cache {
    fn get(&mut self, index: usize) -> Option<Bytes> {
        self.clock += 1;
        let (contents, used) = self.kept.get_mut(&index)?;
        *used = self.clock;
        Some(contents.clone())
    }

    fn keep(&mut self, index: usize, contents: Bytes) {
        self.clock += 1;
        self.bytes += contents.len();
        if let Some((old, _)) = self.kept.insert(index, (contents, self.clock)) {
            self.bytes -= old.len();
        }
        if self.bytes > CACHE_BYTES {
            // The older half goes at once, so this is rare.
            let mut used: Vec<u64> = self.kept.values().map(|(_, used)| *used).collect();
            let middle = used.len() / 2;
            let (_, middle, _) = used.select_nth_unstable(middle);
            let middle = *middle;
            self.kept.retain(|_, (_, used)| *used >= middle);
            self.bytes = self.kept.values().map(|(contents, _)| contents.len()).sum();
        }
    }
}

/// What the server says of the repo beside its pack.
#[derive(Debug, Deserialize)]
pub struct About {
    pub name: String,
    pub url: Option<String>,
    /// The commit to read up to, in hex.
    pub head: String,
    /// The commit and name of each tag.
    pub tags: Vec<(String, String)>,
}

pub struct Packed {
    about: About,
    pack: Pack,
}

impl Packed {
    /// `progress` is told how many of the pack's objects are read, and of how many.
    pub fn new(
        about: About,
        pack: Vec<u8>,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<Self> {
        let pack = Pack::read(pack, progress)?;
        Ok(Packed { about, pack })
    }
}

impl Repo for Packed {
    fn name(&self) -> String {
        self.about.name.clone()
    }

    fn web_url(&self) -> Option<String> {
        self.about.url.clone()
    }

    fn commits(&mut self) -> Result<Vec<Commit>> {
        let head = Oid::from_hex(&self.about.head)
            .filter(|head| self.pack.by_id.contains_key(head))
            .ok_or_else(|| Error::NoCommits(self.about.name.clone()))?;
        let mut commits = Vec::new();
        let mut index = HashMap::new();
        let mut seen = HashSet::from([head]);
        // Commits with parents still to visit, and the next of them.
        let mut open = vec![(head, parent_ids(&self.object(head)?), 0)];
        while let Some((oid, parents, next)) = open.last_mut() {
            if let Some(parent) = parents.get(*next).copied() {
                *next += 1;
                if self.pack.by_id.contains_key(&parent) && seen.insert(parent) {
                    let parents = parent_ids(&self.object(parent)?);
                    open.push((parent, parents, 0));
                }
                continue;
            }
            let oid = *oid;
            let parents = parents
                .iter()
                .filter_map(|p| index.get(p).copied())
                .collect();
            open.pop();
            index.insert(oid, commits.len());
            commits.push(parse_commit(oid, parents, &self.object(oid)?)?);
        }
        Ok(commits)
    }

    fn tags(&self) -> Result<Vec<(Oid, String)>> {
        Ok(self
            .about
            .tags
            .iter()
            .filter_map(|(hex, name)| Some((Oid::from_hex(hex)?, name.clone())))
            .collect())
    }

    fn object(&mut self, oid: Oid) -> Result<Bytes> {
        match self.pack.by_id.get(&oid) {
            Some(index) => self.pack.contents(*index),
            None => Err(Error::MissingObject(oid.to_string())),
        }
    }

    fn blob(&mut self, oid: Oid) -> Result<Option<Bytes>> {
        match self.pack.by_id.get(&oid) {
            Some(index) => self.pack.contents(*index).map(Some),
            None => Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delta_copies_and_inserts() {
        let base = b"the quick brown fox";
        // Copy 4 from 0, insert "slow", copy 10 from 9.
        let delta = [&[19, 18, 0x90, 4, 4][..], b"slow", &[0x91, 9, 10]].concat();
        assert_eq!(apply(base, &delta).unwrap(), b"the slow brown fox");
    }

    #[test]
    fn a_bad_delta_is_refused() {
        let base = b"abc";
        for delta in [
            &[][..],
            &[3],
            // Of another base.
            &[4, 1, 1, b'x'],
            // Past the end of the base.
            &[3, 9, 0x91, 1, 9],
            // Past its own end.
            &[3, 2, 5, b'x'],
            // Shorter, and longer, than it says.
            &[3, 2, 1, b'x'],
            &[3, 1, 2, b'x', b'y'],
            &[3, 1, 0],
        ] {
            assert!(apply(base, delta).is_err(), "{delta:?}");
        }
    }

    #[test]
    fn an_answer_can_come_in_any_pieces() {
        let answer = b"000dpackfile\n000a\x02hello0008\x01PAC0009\x01K1230000";
        for piece in 1..answer.len() {
            let mut receiver = Receiver::default();
            for piece in answer.chunks(piece) {
                receiver.push(piece).unwrap();
            }
            assert_eq!(receiver.finish().unwrap(), b"PACK123");
        }
        let mut cut = Receiver::default();
        cut.push(&answer[..answer.len() - 4]).unwrap();
        assert!(cut.finish().is_err());
    }

    #[test]
    fn what_the_server_refuses_is_passed_on() {
        let mut receiver = Receiver::default();
        let said = receiver.push(b"0013ERR not allowed").unwrap_err();
        assert_eq!(said.to_string(), "GitHub said: not allowed");
        let mut receiver = Receiver::default();
        let said = receiver
            .push(b"000dpackfile\n000d\x03too big\n")
            .unwrap_err();
        assert_eq!(said.to_string(), "GitHub said: too big");
    }

    #[test]
    fn a_damaged_pack_is_an_error() {
        let read = |raw: &[u8]| Pack::read(raw.to_vec(), &mut |_, _| ()).err();
        assert!(read(b"").is_some());
        assert!(read(b"PACK\0\0\0\x02\0\0\0\x01").is_some());
        assert!(read(b"PACK\0\0\0\x02\xff\xff\xff\xff").is_some());
        // A size with no end to it.
        let endless = [b"PACK\0\0\0\x02\0\0\0\x01".as_slice(), &[0xff; 40]].concat();
        assert!(read(&endless).is_some());
        // An empty pack is fine: its checksum follows at once.
        assert!(read(&[b"PACK\0\0\0\x02\0\0\0\0".as_slice(), &[0; 20]].concat()).is_none());
    }
}
