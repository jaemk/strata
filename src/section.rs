//! The cross-section: a history boiled down to beds and how thick each one is
//! in each part of the repo, at any point in time.

use std::collections::HashMap;

use jiff::ToSpan;
use jiff::civil::{Date, Weekday};
use serde::Serialize;

use crate::error::Result;
use crate::follow::split_lines;
use crate::history::History;
use crate::object::Repo;
use crate::term;

/// Parts that never held this share of the repo's lines are drawn together.
const SMALL_PART: f64 = 0.02;
const MAX_PARTS: usize = 7;
const OTHER: &str = "other";
/// Surviving lines kept per bed as examples.
const FINDS_PER_BED: usize = 4;
const MAX_TEXT: usize = 160;

#[derive(Debug, Serialize)]
pub struct Bed {
    /// Short commit id.
    pub id: String,
    /// Author time in unix seconds, never earlier than the bed below.
    pub time: i64,
    pub subject: String,
}

/// A stretch of time whose beds are drawn alike: a year for a repo that is
/// years old, down to a day for one that is days old.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Age {
    pub name: String,
    /// The name without what the ones around it make clear.
    pub short: String,
    /// Its first bed. It lasts until the next age's.
    pub first: u32,
}

/// The ages there are colors for.
pub const MAX_AGES: usize = 11;

/// A line from an old bed that is still in the code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Find {
    pub bed: u32,
    pub part: u32,
    pub path: String,
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Serialize)]
pub struct Section {
    pub name: String,
    /// Where the repo is on the web, if its origin is a known forge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The commit the section was cut at.
    pub head: String,
    pub parts: Vec<String>,
    pub beds: Vec<Bed>,
    /// Oldest first.
    pub ages: Vec<Age>,
    /// Per mainline commit, flat triples of bed, part, and lines gained or lost.
    pub changes: Vec<Vec<i32>>,
    /// Bed and version of each release.
    pub releases: Vec<(u32, String)>,
    pub finds: Vec<Find>,
}

impl Section {
    /// `with_lines` controls whether any of the repo's text goes in.
    pub fn new(history: &History, repo: &mut dyn Repo, with_lines: bool) -> Result<Self> {
        let (parts, part_of) = parts(history);
        let mut latest = i64::MIN;
        let beds: Vec<Bed> = history
            .mainline
            .iter()
            .map(|c| {
                let commit = &history.commits[*c];
                latest = latest.max(commit.time);
                Bed {
                    id: commit.oid.short(),
                    time: latest,
                    subject: printable(commit.subject.as_bytes()),
                }
            })
            .collect();
        let changes = history
            .changes
            .iter()
            .map(|changes| {
                let mut merged: HashMap<(u32, u32), i32> = HashMap::new();
                for c in changes {
                    *merged.entry((c.bed, part_of[c.dir as usize])).or_default() += c.delta;
                }
                let mut merged: Vec<_> = merged.into_iter().filter(|(_, n)| *n != 0).collect();
                merged.sort();
                merged
                    .into_iter()
                    .flat_map(|((bed, part), n)| [bed as i32, part as i32, n])
                    .collect()
            })
            .collect();
        let finds = if with_lines {
            finds(history, repo, &part_of)?
        } else {
            Vec::new()
        };
        Ok(Section {
            name: history.name.clone(),
            url: history.url.clone(),
            head: history.commits[history.commits.len() - 1].oid.short(),
            parts,
            ages: ages(&beds),
            beds,
            changes,
            releases: history.releases.clone(),
            finds,
        })
    }

    /// Lines per bed and part once the first `beds` commits have landed.
    pub fn thickness(&self, beds: usize) -> Vec<Vec<u32>> {
        let mut lines = vec![vec![0i64; self.parts.len()]; self.beds.len()];
        for change in self.changes.iter().take(beds).flat_map(|c| c.chunks(3)) {
            lines[change[0] as usize][change[1] as usize] += i64::from(change[2]);
        }
        lines
            .into_iter()
            .map(|parts| parts.into_iter().map(|n| n.max(0) as u32).collect())
            .collect()
    }

    /// Which age a bed is of, counted from the oldest.
    pub fn age_of(&self, bed: usize) -> usize {
        self.ages.partition_point(|a| a.first as usize <= bed) - 1
    }

    /// How many beds had been laid by the end of a moment in time.
    pub fn beds_by(&self, time: i64) -> usize {
        self.beds.partition_point(|b| b.time <= time)
    }
}

/// Splits the beds by the smallest unit of time that does not need more ages
/// than there are colors.
fn ages(beds: &[Bed]) -> Vec<Age> {
    let days: Vec<Date> = beds.iter().map(|b| term::day(b.time)).collect();
    let units: [fn(Date) -> (String, String); 5] = [
        |day| (dated(day, "%-d %b %Y"), dated(day, "%-d %b")),
        |day| {
            let monday = day.saturating_sub(day.weekday().since(Weekday::Monday).days());
            (dated(monday, "Week of %-d %b %Y"), dated(monday, "%-d %b"))
        },
        |day| (dated(day, "%b %Y"), dated(day, "%b")),
        |day| {
            let quarter = (day.month() + 2) / 3;
            (format!("Q{quarter} {}", day.year()), format!("Q{quarter}"))
        },
        |day| (dated(day, "%Y"), dated(day, "%Y")),
    ];
    let mut ages: Vec<Age> = Vec::new();
    for unit in units {
        ages.clear();
        for (day, first) in days.iter().zip(0..) {
            let (name, short) = unit(*day);
            if ages.last().is_none_or(|age| age.name != name) {
                ages.push(Age { name, short, first });
            }
        }
        if ages.len() <= MAX_AGES {
            break;
        }
    }
    ages
}

fn dated(day: Date, format: &str) -> String {
    day.strftime(format).to_string()
}

/// Puts parts, given biggest first, so that the ground slopes down from the
/// biggest to both sides, further to the left than to the right. The page has
/// its title over the low ground there.
fn arrange(big: Vec<usize>) -> Vec<usize> {
    let mut order = std::collections::VecDeque::new();
    for (i, part) in big.into_iter().enumerate() {
        if i % 3 == 1 {
            order.push_back(part);
        } else {
            order.push_front(part);
        }
    }
    order.into()
}

/// Names the parts to draw and maps each directory to one.
fn parts(history: &History) -> (Vec<String>, Vec<u32>) {
    let mut now = vec![0i64; history.dirs.len()];
    let mut peak = now.clone();
    let mut peak_total = 0;
    for changes in &history.changes {
        for c in changes {
            now[c.dir as usize] += i64::from(c.delta);
        }
        for (peak, now) in peak.iter_mut().zip(&now) {
            *peak = (*peak).max(*now);
        }
        peak_total = peak_total.max(now.iter().sum());
    }
    let mut big: Vec<usize> = (0..now.len())
        .filter(|d| peak[*d] as f64 >= SMALL_PART * peak_total as f64 && peak[*d] > 0)
        .collect();
    big.sort_by_key(|d| (std::cmp::Reverse(peak[*d]), *d));
    big.truncate(MAX_PARTS);
    let has_other = (0..now.len()).any(|d| peak[d] > 0 && !big.contains(&d));

    let mut order: Vec<Option<usize>> = arrange(big).into_iter().map(Some).collect();
    if has_other {
        order.push(None);
    }
    let names = order
        .iter()
        .map(|d| d.map_or(OTHER.to_string(), |d| printable(history.dirs[d].as_bytes())))
        .collect();
    let other = order.len().saturating_sub(1);
    let part_of = (0..now.len())
        .map(|d| order.iter().position(|o| *o == Some(d)).unwrap_or(other) as u32)
        .collect();
    (names, part_of)
}

/// Picks the most telling surviving lines of each bed.
fn finds(history: &History, repo: &mut dyn Repo, part_of: &[u32]) -> Result<Vec<Find>> {
    let texts = history.texts(repo)?;
    let mut best: Vec<Vec<(usize, Find)>> = vec![Vec::new(); history.mainline.len()];
    for (file, text) in history.files.iter().zip(&texts) {
        for (number, (line, id)) in split_lines(text).iter().zip(file.lines.iter()).enumerate() {
            let words = line.iter().filter(|b| b.is_ascii_alphanumeric()).count();
            // Too short says nothing. Past 60 it only gets harder to read.
            if words < 6 {
                continue;
            }
            let score = words.min(60);
            let bed = history.bed[*id as usize];
            let kept = &mut best[bed as usize];
            if kept.len() == FINDS_PER_BED && kept[FINDS_PER_BED - 1].0 >= score {
                continue;
            }
            let at = kept.partition_point(|(s, _)| *s >= score);
            kept.insert(
                at,
                (
                    score,
                    Find {
                        bed,
                        part: part_of[file.dir as usize],
                        path: printable(file.path.as_bytes()),
                        line: number + 1,
                        text: printable(line.trim_ascii()),
                    },
                ),
            );
            kept.truncate(FINDS_PER_BED);
        }
    }
    Ok(best.into_iter().flatten().map(|(_, find)| find).collect())
}

/// Every surviving line, oldest first, that has some words in it.
pub fn oldest_lines(
    history: &History,
    repo: &mut dyn Repo,
    count: usize,
) -> Result<Vec<(Find, u32)>> {
    let texts = history.texts(repo)?;
    let mut all = Vec::new();
    for (f, (file, text)) in history.files.iter().zip(&texts).enumerate() {
        for (number, (line, id)) in split_lines(text).iter().zip(file.lines.iter()).enumerate() {
            if line.iter().filter(|b| b.is_ascii_alphanumeric()).count() >= 3 {
                let born = history.born[*id as usize];
                all.push((history.commits[born as usize].time, f, number, *id));
            }
        }
    }
    all.sort_unstable();
    all.truncate(count);
    Ok(all
        .into_iter()
        .map(|(_, f, number, id)| {
            let file = &history.files[f];
            let text = split_lines(&texts[f])[number];
            (
                Find {
                    bed: history.bed[id as usize],
                    part: file.dir,
                    path: printable(file.path.as_bytes()),
                    line: number + 1,
                    text: printable(text.trim_ascii()),
                },
                history.born[id as usize],
            )
        })
        .collect())
}

/// Text from a repo made safe to print: control characters become spaces, and
/// it is cut to a readable length.
pub fn printable(text: &[u8]) -> String {
    let text = String::from_utf8_lossy(text);
    let mut out: String = text
        .chars()
        .map(|c| if is_unsafe(c) { ' ' } else { c })
        .take(MAX_TEXT)
        .collect();
    if text.chars().count() > MAX_TEXT {
        out.push_str("...");
    }
    out
}

/// Control characters, and the ones that reorder the text around them.
fn is_unsafe(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// How far apart the sides of each part's flat middle are, as a share of the
/// distance between the middles of two neighbors. The rest is slope.
const FLAT: f64 = 0.4;

/// How much each part counts at a place along the section, `x` from 0 to 1.
/// At most two neighbors count, and the weights add up to 1.
pub fn weights(x: f64, parts: usize) -> [(usize, f64); 2] {
    let at = x * parts as f64 - 0.5;
    if at <= 0.0 || parts < 2 {
        return [(0, 1.0), (0, 0.0)];
    }
    let left = (at as usize).min(parts - 1);
    if left == parts - 1 {
        return [(left, 1.0), (left, 0.0)];
    }
    let t = ((at - left as f64 - FLAT / 2.0) / (1.0 - FLAT)).clamp(0.0, 1.0);
    let t = t * t * (3.0 - 2.0 * t);
    [(left, 1.0 - t), (left + 1, t)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weights_add_up_and_meet_in_the_middle() {
        for i in 0..=100 {
            let [(a, wa), (b, wb)] = weights(f64::from(i) / 100.0, 4);
            assert!((wa + wb - 1.0).abs() < 1e-9);
            assert!(a < 4 && b < 4);
        }
        assert_eq!(weights(0.0, 4)[0], (0, 1.0));
        assert_eq!(weights(1.0, 4)[0], (3, 1.0));
        assert_eq!(weights(0.25, 4), [(0, 0.5), (1, 0.5)]);
        assert_eq!(weights(0.7, 1)[0], (0, 1.0));
    }

    fn ages_of(days: &[i64]) -> Vec<(String, u32)> {
        // Counted from Thursday 2026-01-01.
        let beds: Vec<Bed> = days
            .iter()
            .map(|d| Bed {
                id: String::new(),
                time: 1_767_225_600 + d * 86_400,
                subject: String::new(),
            })
            .collect();
        ages(&beds).into_iter().map(|a| (a.name, a.first)).collect()
    }

    #[test]
    fn ages_get_longer_with_the_history() {
        let named = |ages: &[(&str, u32)]| -> Vec<(String, u32)> {
            ages.iter().map(|(n, f)| (n.to_string(), *f)).collect()
        };
        assert_eq!(
            ages_of(&[0, 0, 1]),
            named(&[("1 Jan 2026", 0), ("2 Jan 2026", 2)])
        );
        let weeks: Vec<i64> = (0..20).collect();
        assert_eq!(
            ages_of(&weeks),
            named(&[
                ("Week of 29 Dec 2025", 0),
                ("Week of 5 Jan 2026", 4),
                ("Week of 12 Jan 2026", 11),
                ("Week of 19 Jan 2026", 18),
            ])
        );
        let months: Vec<i64> = (0..100).collect();
        assert_eq!(ages_of(&months)[3], ("Apr 2026".to_string(), 90));
        let quarters: Vec<i64> = (0..700).collect();
        assert_eq!(ages_of(&quarters)[1], ("Q2 2026".to_string(), 90));
        let years: Vec<i64> = (0..5000).collect();
        assert_eq!(ages_of(&years)[1], ("2027".to_string(), 365));
    }

    #[test]
    fn the_biggest_part_is_right_of_the_middle() {
        assert_eq!(arrange(vec![0, 1, 2, 3, 4, 5, 6]), [6, 5, 3, 2, 0, 1, 4]);
        assert_eq!(arrange(vec![0]), [0]);
    }

    #[test]
    fn repo_text_cannot_drive_the_terminal() {
        assert_eq!(printable(b"a\x1b[2Jb\tc"), "a [2Jb c");
        assert_eq!(printable("x\u{202e}y".as_bytes()), "x y");
        assert_eq!(printable(&[b'a'; 200]).len(), MAX_TEXT + 3);
    }
}
