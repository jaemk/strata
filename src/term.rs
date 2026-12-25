//! Draws the section in a terminal, two rows of ground to a character.

use std::fmt::Write;

use jiff::civil::Date;

use crate::section::{Age, MAX_AGES, Section, weights};

/// The colors of the geologic time scale (CGMW), youngest first: Quaternary
/// down to Ordovician. Each age of the repo takes one.
pub const COLORS: [(u8, u8, u8); MAX_AGES] = [
    (249, 249, 127),
    (255, 230, 25),
    (253, 154, 82),
    (127, 198, 78),
    (52, 178, 201),
    (129, 43, 146),
    (240, 64, 40),
    (103, 165, 153),
    (203, 140, 55),
    (179, 225, 182),
    (0, 146, 112),
];

/// The same ages without color.
const GLYPHS: &[u8; MAX_AGES] = b".:-=+*%#@&$";

pub struct Look {
    pub width: usize,
    pub height: usize,
    pub color: bool,
    /// Draw thickness in proportion to lines, instead of to their square root.
    pub to_scale: bool,
}

/// The UTC day of a commit's time, which can be anything at all.
pub fn day(time: i64) -> Date {
    let time = jiff::Timestamp::from_second(time).unwrap_or(jiff::Timestamp::UNIX_EPOCH);
    jiff::tz::Offset::UTC.to_datetime(time).date()
}

/// Draws the section as it stood after the first `beds` commits.
pub fn draw(section: &Section, beds: usize, look: &Look) -> String {
    let parts = section.parts.len();
    let thickness = section.thickness(beds);
    let scaled: Vec<Vec<f64>> = thickness
        .iter()
        .map(|parts| {
            parts
                .iter()
                .map(|n| match look.to_scale {
                    true => f64::from(*n),
                    false => f64::from(*n).sqrt(),
                })
                .collect()
        })
        .collect();
    // Colors go by age, the newest of all first, so that a year looks the same
    // in an earlier section.
    let newest = section.ages.len() - 1;
    let ages: Vec<usize> = (0..section.beds.len())
        .map(|bed| (newest - section.age_of(bed)) % COLORS.len())
        .collect();

    // The top of every bed at every column, in half-character rows.
    let mut tallest: f64 = 0.0;
    let columns: Vec<Vec<f64>> = (0..look.width)
        .map(|x| {
            let at = weights((x as f64 + 0.5) / look.width as f64, parts);
            let mut top = 0.0;
            let tops: Vec<f64> = scaled
                .iter()
                .map(|bed| {
                    top += at.iter().map(|(p, w)| bed[*p] * w).sum::<f64>();
                    top
                })
                .collect();
            tallest = tallest.max(top);
            tops
        })
        .collect();
    let rows = look.height * 2;
    let unit = tallest / rows as f64;
    // The bed at the middle of a half-row, counted from the bottom.
    let bed_at = |x: usize, row: usize| {
        let depth = (row as f64 + 0.5) * unit;
        let bed = columns[x].partition_point(|top| *top <= depth);
        (bed < beds).then_some(bed)
    };

    let mut out = String::new();
    for line in (0..look.height).rev() {
        let mut row = String::new();
        for x in 0..look.width {
            let (low, high) = (bed_at(x, line * 2), bed_at(x, line * 2 + 1));
            if look.color {
                match (high, low) {
                    (Some(h), Some(l)) => {
                        let (h, l) = (shade(h, ages[h]), shade(l, ages[l]));
                        let _ = write!(
                            row,
                            "\x1b[38;2;{};{};{};48;2;{};{};{}m\u{2580}",
                            h.0, h.1, h.2, l.0, l.1, l.2
                        );
                    }
                    (None, Some(l)) => {
                        let l = shade(l, ages[l]);
                        let _ = write!(row, "\x1b[0;38;2;{};{};{}m\u{2584}", l.0, l.1, l.2);
                    }
                    _ => row.push_str("\x1b[0m "),
                }
            } else {
                row.push(low.map_or(' ', |l| GLYPHS[ages[l]] as char));
            }
        }
        if look.color {
            out.push_str(&row);
            out.push_str("\x1b[0m\n");
        } else {
            out.push_str(row.trim_end());
            out.push('\n');
        }
    }
    out.push_str(&labels(&section.parts, look.width));
    out.push('\n');
    let laid = section.age_of(beds.max(1) - 1);
    out.push_str(&legend(&section.ages[..=laid], newest, look.color));
    out
}

/// Neighboring beds of one age get slightly different shades, so that they
/// can be told apart.
fn shade(bed: usize, age: usize) -> (u8, u8, u8) {
    let (r, g, b) = COLORS[age];
    let k = [1.0, 0.86, 0.94, 0.8][bed % 4];
    let dim = |c: u8| (f64::from(c) * k) as u8;
    (dim(r), dim(g), dim(b))
}

fn labels(parts: &[String], width: usize) -> String {
    let slot = width / parts.len().max(1);
    let mut out = String::new();
    for part in parts {
        let room = slot.saturating_sub(1);
        let mut name = part.as_str();
        if name.chars().count() > room {
            // The last directory of a path says the most.
            name = name.rsplit('/').next().unwrap_or(name);
        }
        let name: String = name.chars().take(room).collect();
        let _ = write!(out, "{name:^slot$}");
    }
    out.trim_end().to_string() + "\n"
}

fn legend(ages: &[Age], newest: usize, color: bool) -> String {
    let mut out = String::new();
    for (i, age) in ages.iter().enumerate().rev() {
        let look = (newest - i) % COLORS.len();
        let (r, g, b) = COLORS[look];
        if color {
            let _ = write!(out, "\x1b[48;2;{r};{g};{b}m  \x1b[0m {}  ", age.name);
        } else {
            let _ = write!(out, "{} {}  ", GLYPHS[look] as char, age.name);
        }
    }
    out.trim_end().to_string() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::section::Bed;

    fn section() -> Section {
        let bed = |id: &str, time| Bed {
            id: id.to_string(),
            time,
            subject: String::new(),
        };
        let age = |name: &str, first| Age {
            name: name.to_string(),
            short: name.to_string(),
            first,
        };
        Section {
            name: "x".to_string(),
            url: None,
            head: "b".to_string(),
            parts: vec!["docs".to_string(), "src".to_string()],
            beds: vec![bed("a", 1_550_000_000), bed("b", 1_590_000_000)],
            ages: vec![age("2019", 0), age("2020", 1)],
            changes: vec![vec![0, 0, 4, 0, 1, 8], vec![0, 1, -4, 1, 1, 4]],
            releases: Vec::new(),
            finds: Vec::new(),
        }
    }

    const PLAIN: Look = Look {
        width: 16,
        height: 4,
        color: false,
        to_scale: true,
    };

    #[test]
    fn beds_stack_oldest_at_the_bottom() {
        let out = draw(&section(), 2, &PLAIN);
        let rows: Vec<&str> = out.lines().collect();
        // docs is half as high as src, with the slope between them.
        assert_eq!(rows[0], "        ........");
        assert_eq!(rows[2], "::::::::::::::::");
        assert_eq!(rows[3], "::::::::::::::::");
        assert_eq!(rows[4], "  docs    src");
        assert_eq!(rows[6], ". 2020  : 2019");
    }

    #[test]
    fn an_earlier_section_has_only_the_beds_laid_by_then() {
        let out = draw(&section(), 1, &PLAIN);
        // In the glyph it has in the later section too.
        assert!(!out.contains('.'));
        assert!(out.ends_with("\n: 2019\n"));
        assert_eq!(section().beds_by(1_560_000_000), 1);
        assert_eq!(section().beds_by(0), 0);
    }

    #[test]
    fn long_part_names_are_cut_to_their_last_directory() {
        let parts = ["crates/spinner".to_string(), "src".to_string()];
        assert_eq!(labels(&parts, 32), " crates/spinner       src\n");
        assert_eq!(labels(&parts, 16), "spinner   src\n");
        assert_eq!(labels(&parts, 10), "spin  src\n");
    }

    #[test]
    fn days_are_utc() {
        assert_eq!(day(1_491_004_800).to_string(), "2017-04-01");
        assert_eq!(day(1_491_004_799).to_string(), "2017-03-31");
        assert_eq!(day(i64::MAX).to_string(), "1970-01-01");
    }
}
