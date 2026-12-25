//! Works out which lines of a new version are really lines of the old one.
//!
//! A line keeps its age through three things: sitting in unchanged context, a
//! change that only re-indents or re-wraps it, and a move of a whole block to
//! another place or file. Everything else is a new line.

use std::collections::HashMap;

use imara_diff::{Algorithm, Diff, InternedInput, Interner};

/// How much of a moved block has to be letters and digits before it counts as
/// moved rather than coincidentally alike. The same bar as `git blame -C`.
const MOVED_ALNUM: usize = 40;
/// A line with at least this much in it may start the search for a moved block.
const SEED_ALNUM: usize = 8;
const MAX_CANDIDATES: usize = 32;

/// Lines without their terminators, so a CRLF conversion changes nothing.
pub fn split_lines(text: &[u8]) -> Vec<&[u8]> {
    let mut lines: Vec<&[u8]> = text
        .split(|b| *b == b'\n')
        .map(|l| l.strip_suffix(b"\r").unwrap_or(l))
        .collect();
    // What follows the last newline is a line only if there is something there.
    if lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines
}

/// For each new line, the old line it continues, if any.
pub fn carry(old: &[&[u8]], new: &[&[u8]], reflowed: bool) -> Vec<Option<usize>> {
    let diff = diff(old, new);
    let mut from = vec![None; new.len()];
    let (mut o, mut n) = (0, 0);
    for hunk in diff.hunks() {
        let (before, after) = (
            hunk.before.start as usize..hunk.before.end as usize,
            hunk.after.start as usize..hunk.after.end as usize,
        );
        while n < after.start {
            from[n] = Some(o);
            o += 1;
            n += 1;
        }
        if reflowed && !before.is_empty() && !after.is_empty() {
            let kept = reflow(&old[before.clone()], &new[after.clone()]);
            for (slot, kept) in from[after.clone()].iter_mut().zip(kept) {
                *slot = kept.map(|i| before.start + i);
            }
        }
        (o, n) = (before.end, after.end);
    }
    while n < new.len() {
        from[n] = Some(o);
        o += 1;
        n += 1;
    }
    from
}

/// The share of lines two texts have in common, from 0 to 1.
pub fn similarity(a: &[&[u8]], b: &[&[u8]]) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    let mut counts: HashMap<&[u8], i32> = HashMap::new();
    for line in a {
        *counts.entry(line).or_default() += 1;
    }
    let mut shared = 0;
    for line in b {
        if let Some(n) = counts.get_mut(line)
            && *n > 0
        {
            *n -= 1;
            shared += 1;
        }
    }
    f64::from(shared) / a.len().max(b.len()) as f64
}

fn diff<'a>(old: &[&'a [u8]], new: &[&'a [u8]]) -> Diff {
    let input = interned(old.iter().copied(), new.iter().copied());
    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);
    diff
}

fn interned<'a>(
    old: impl ExactSizeIterator<Item = &'a [u8]>,
    new: impl ExactSizeIterator<Item = &'a [u8]>,
) -> InternedInput<&'a [u8]> {
    let mut input = InternedInput {
        before: Vec::with_capacity(old.len()),
        after: Vec::with_capacity(new.len()),
        interner: Interner::new(old.len() + new.len()),
    };
    input.update_before(old);
    input.update_after(new);
    input
}

/// Matches lines across a hunk whose words are the same and only their layout
/// differs. A new line continues an old one when all of its tokens come from
/// one unbroken stretch of old tokens, and every old line in that stretch
/// survived whole. Commas are ignored, since formatters add trailing ones.
fn reflow(old: &[&[u8]], new: &[&[u8]]) -> Vec<Option<usize>> {
    let old_tokens = tokens(old);
    let new_tokens = tokens(new);
    let input = interned(
        old_tokens.iter().map(|t| t.0),
        new_tokens.iter().map(|t| t.0),
    );
    let diff = Diff::compute(Algorithm::Histogram, &input);

    let mut old_line_whole = vec![true; old.len()];
    for (i, (_, line)) in old_tokens.iter().enumerate() {
        if diff.is_removed(i as u32) {
            old_line_whole[*line] = false;
        }
    }
    // Pair the unchanged tokens of both sides, in order.
    let mut unchanged = (0..old_tokens.len()).filter(|i| !diff.is_removed(*i as u32));
    let source: Vec<Option<usize>> = (0..new_tokens.len())
        .map(|i| {
            if diff.is_added(i as u32) {
                None
            } else {
                unchanged.next()
            }
        })
        .collect();

    let mut from = vec![None; new.len()];
    let mut start = 0;
    while start < new_tokens.len() {
        let line = new_tokens[start].1;
        let len = new_tokens[start..]
            .iter()
            .take_while(|t| t.1 == line)
            .count();
        let sources = &source[start..start + len];
        let unbroken = sources[0].is_some()
            && sources
                .windows(2)
                .all(|w| w[1].is_some() && w[1] == w[0].map(|i| i + 1));
        if unbroken {
            let lines = sources.iter().flatten().map(|i| old_tokens[*i].1);
            if lines.clone().all(|l| old_line_whole[l]) {
                from[line] = lines.min();
            }
        }
        start += len;
    }

    // A lone bracket matches anything. It counts only beside a real match.
    let words: Vec<bool> = new.iter().map(|l| alnum(l) > 0).collect();
    let strong: Vec<bool> = (0..new.len())
        .map(|i| words[i] && from[i].is_some())
        .collect();
    for i in 0..new.len() {
        if words[i] || from[i].is_none() {
            continue;
        }
        let before = (0..i).rev().find(|j| words[*j]).is_some_and(|j| strong[j]);
        let after = (i + 1..new.len())
            .find(|j| words[*j])
            .is_some_and(|j| strong[j]);
        if !before && !after {
            from[i] = None;
        }
    }
    from
}

fn tokens<'a>(lines: &[&'a [u8]]) -> Vec<(&'a [u8], usize)> {
    let word = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80;
    let mut out = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let mut i = 0;
        while i < line.len() {
            let len = if word(line[i]) {
                line[i..].iter().take_while(|b| word(**b)).count()
            } else {
                1
            };
            if !line[i].is_ascii_whitespace() && line[i] != b',' {
                out.push((&line[i..i + len], n));
            }
            i += len;
        }
    }
    out
}

fn alnum(line: &[u8]) -> usize {
    line.iter()
        .filter(|b| b.is_ascii_alphanumeric() || **b >= 0x80)
        .count()
}

/// The lines a commit took out, which its new lines may turn out to be.
#[derive(Default)]
pub struct Loose<'a> {
    /// `None` separates stretches that were not next to each other.
    lines: Vec<Option<(&'a [u8], u32)>>,
    used: Vec<bool>,
    by_text: HashMap<&'a [u8], Vec<usize>>,
}

impl<'a> Loose<'a> {
    /// Adds the removed lines of one file, given as (line number, text, id).
    pub fn add(&mut self, removed: impl IntoIterator<Item = (usize, &'a [u8], u32)>) {
        let mut last = None;
        for (number, text, id) in removed {
            if last.is_none_or(|l| l + 1 != number) {
                self.lines.push(None);
                self.used.push(true);
            }
            last = Some(number);
            let text = text.trim_ascii();
            self.by_text.entry(text).or_default().push(self.lines.len());
            self.lines.push(Some((text, id)));
            self.used.push(false);
        }
    }

    /// Gives the still unexplained lines of a file the ids of the removed
    /// blocks they match.
    pub fn claim(&mut self, new: &[&[u8]], ids: &mut [Option<u32>]) {
        if self.lines.is_empty() {
            return;
        }
        let mut i = 0;
        while i < new.len() {
            if ids[i].is_some() || alnum(new[i]) < SEED_ALNUM {
                i += 1;
                continue;
            }
            match self.longest_from(new, ids, i) {
                Some((start, old, len)) => {
                    for k in 0..len {
                        ids[start + k] = self.lines[old + k].map(|(_, id)| id);
                        self.used[old + k] = true;
                    }
                    i = start + len;
                }
                None => i += 1,
            }
        }
    }

    /// The longest unclaimed block through new line `seed`, as (new start, old
    /// start, length), if it is long enough to be a move.
    fn longest_from(
        &self,
        new: &[&[u8]],
        ids: &[Option<u32>],
        seed: usize,
    ) -> Option<(usize, usize, usize)> {
        let same = |n: usize, o: usize| {
            ids[n].is_none()
                && !self.used[o]
                && self.lines[o].is_some_and(|(text, _)| text == new[n].trim_ascii())
        };
        let candidates = self.by_text.get(new[seed].trim_ascii())?;
        candidates
            .iter()
            .filter(|o| !self.used[**o])
            .take(MAX_CANDIDATES)
            .map(|&o| {
                let mut ahead = 1;
                while seed + ahead < new.len()
                    && o + ahead < self.lines.len()
                    && same(seed + ahead, o + ahead)
                {
                    ahead += 1;
                }
                let mut behind = 0;
                while behind < seed && behind < o && same(seed - behind - 1, o - behind - 1) {
                    behind += 1;
                }
                (seed - behind, o - behind, ahead + behind)
            })
            .max_by_key(|(_, _, len)| *len)
            .filter(|(start, _, len)| {
                new[*start..start + len]
                    .iter()
                    .map(|l| alnum(l))
                    .sum::<usize>()
                    >= MOVED_ALNUM
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carried(old: &str, new: &str) -> Vec<Option<usize>> {
        carry(
            &split_lines(old.as_bytes()),
            &split_lines(new.as_bytes()),
            true,
        )
    }

    #[test]
    fn unchanged_lines_carry_around_an_edit() {
        assert_eq!(
            carried("a = 1\nb = 2\nc = 3\n", "a = 1\nb = 5\nnew\nc = 3\n"),
            [Some(0), None, None, Some(2)]
        );
    }

    #[test]
    fn reindenting_keeps_a_lines_age() {
        assert_eq!(
            carried(
                "start();\nfinish();\n",
                "if ready {\n    start();\n    finish();\n}\n"
            ),
            [None, Some(0), Some(1), None]
        );
    }

    #[test]
    fn wrapping_and_joining_keep_a_lines_age() {
        let joined = "call(first, second, third);\n";
        let wrapped = "call(\n    first,\n    second,\n    third,\n);\n";
        assert_eq!(carried(joined, wrapped), [Some(0); 5]);
        assert_eq!(carried(wrapped, joined), [Some(0)]);
    }

    #[test]
    fn changing_or_dropping_a_word_makes_a_new_line() {
        assert_eq!(carried("version = \"1\"\n", "version = \"2\"\n"), [None]);
        assert_eq!(carried("call(a, b);\n", "call(a);\n"), [None]);
        assert_eq!(carried("x = 1; // why\n", "x = 1;\n"), [None]);
    }

    #[test]
    fn a_bracket_alone_does_not_carry() {
        assert_eq!(
            carried("alpha {\n}\nbeta\n", "gamma [\n  }\ndelta\n"),
            [None, None, None]
        );
    }

    #[test]
    fn line_endings_do_not_matter() {
        assert_eq!(carried("a\nb", "a\r\nb\r\n"), [Some(0), Some(1)]);
        assert!(split_lines(b"").is_empty());
        assert_eq!(split_lines(b"\n").len(), 1);
    }

    #[test]
    fn a_moved_block_is_found_with_its_short_lines() {
        let removed = [
            "fn total(items: &[Item]) -> u64 {",
            "    items.iter().map(|i| i.price).sum()",
            "}",
        ];
        let mut loose = Loose::default();
        loose.add(
            removed
                .iter()
                .enumerate()
                .map(|(i, l)| (i + 10, l.as_bytes(), i as u32 + 100)),
        );
        let new: Vec<&[u8]> = [
            "mod inner {",
            "fn total(items: &[Item]) -> u64 {",
            "    items.iter().map(|i| i.price).sum()",
            "}",
            "}",
        ]
        .iter()
        .map(|l| l.as_bytes())
        .collect();
        let mut ids = vec![None; new.len()];
        loose.claim(&new, &mut ids);
        assert_eq!(ids, [None, Some(100), Some(101), Some(102), None]);

        // Each removed line is claimed once: a second copy is new.
        let mut again = vec![None; new.len()];
        loose.claim(&new, &mut again);
        assert_eq!(again, [None; 5]);
    }

    #[test]
    fn a_short_match_is_not_a_move() {
        let mut loose = Loose::default();
        loose.add([(0, b"return Ok(value);".as_slice(), 7)]);
        let mut ids = [None];
        loose.claim(&[b"return Ok(value);"], &mut ids);
        assert_eq!(ids, [None]);
    }
}
