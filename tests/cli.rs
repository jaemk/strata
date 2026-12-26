//! Drives the binary against small repos built here with git.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

struct Sandbox {
    dir: TempDir,
    clock: i64,
}

const DAY: i64 = 86_400;

impl Sandbox {
    fn new() -> Self {
        let sandbox = Sandbox {
            dir: tempfile::Builder::new().prefix("quarry").tempdir().unwrap(),
            // 2017-04-01
            clock: 1_491_004_800,
        };
        sandbox.git(&["init", "-q", "-b", "main"]);
        sandbox
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn git(&self, args: &[&str]) -> String {
        let date = format!("{} +0000", self.clock);
        let out = Command::new("git")
            .current_dir(self.path())
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .env("GIT_AUTHOR_NAME", "A")
            .env("GIT_AUTHOR_EMAIL", "a@example.com")
            .env("GIT_COMMITTER_NAME", "A")
            .env("GIT_COMMITTER_EMAIL", "a@example.com")
            .env("GIT_AUTHOR_DATE", &date)
            .env("GIT_COMMITTER_DATE", &date)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn commit(&mut self, subject: &str) {
        self.clock += DAY;
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--allow-empty", "-m", subject]);
    }

    fn strata(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_strata"))
            .args(args)
            .arg(self.path())
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let out = self.strata(args);
        assert!(
            out.status.success(),
            "strata {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }

    fn data(&self) -> Value {
        serde_json::from_str(&self.ok(&["data"])).unwrap()
    }

    /// Surviving lines per bed, by the subject of its commit.
    fn left(&self) -> Vec<(String, i64)> {
        let data = self.data();
        let beds = data["beds"].as_array().unwrap();
        let mut left = vec![0; beds.len()];
        for change in data["changes"].as_array().unwrap() {
            for triple in change.as_array().unwrap().chunks(3) {
                left[triple[0].as_u64().unwrap() as usize] += triple[2].as_i64().unwrap();
            }
        }
        beds.iter()
            .zip(left)
            .map(|(bed, n)| (bed["subject"].as_str().unwrap().to_string(), n))
            .collect()
    }

    fn assert_left(&self, expected: &[(&str, i64)]) {
        let left = self.left();
        let left: Vec<(&str, i64)> = left.iter().map(|(s, n)| (s.as_str(), *n)).collect();
        assert_eq!(left, expected);
    }
}

const FUNCTION: &str = "pub fn total(items: &[Item], rate: u64) -> u64 {
    let sum: u64 = items.iter().map(|item| item.price).sum();
    sum + sum * rate / 100
}
";

#[test]
fn edits_wear_away_the_bed_they_replace() {
    let mut repo = Sandbox::new();
    repo.write("src/lib.rs", "one\ntwo\nthree\nfour\n");
    repo.commit("first");
    repo.write("src/lib.rs", "one\nTWO\nthree\nfour\nfive\n");
    repo.commit("second");
    repo.write("src/lib.rs", "one\nTWO\nfive\n");
    repo.commit("third");
    repo.assert_left(&[("first", 1), ("second", 2), ("third", 0)]);
}

#[test]
fn moving_and_reformatting_keep_the_age() {
    let mut repo = Sandbox::new();
    repo.write("src/lib.rs", FUNCTION);
    repo.commit("write it");
    let indented: String = FUNCTION.lines().map(|l| format!("    {l}\n")).collect();
    repo.write("src/lib.rs", &format!("mod math {{\n{indented}}}\n"));
    repo.commit("wrap it in a module");
    repo.write("src/lib.rs", "mod math;\n");
    repo.write("src/math.rs", FUNCTION);
    repo.commit("move it to a file");
    // The one line off is a closing brace: once there are two of them, nothing
    // tells which was there first.
    repo.assert_left(&[
        ("write it", 3),
        ("wrap it in a module", 1),
        ("move it to a file", 1),
    ]);

    // Read plainly, only the last commit is left.
    let plain: Value = serde_json::from_str(&repo.ok(&["data", "--plain"])).unwrap();
    assert_eq!(plain["changes"][2].as_array().unwrap().last().unwrap(), 5);
}

#[test]
fn a_renamed_and_edited_file_keeps_its_lines() {
    let mut repo = Sandbox::new();
    repo.write("src/old.rs", "a1\nb2\n}\nc3\n}\nd4\n");
    repo.commit("first");
    repo.git(&["mv", "src/old.rs", "src/new.rs"]);
    repo.write("src/new.rs", "a1\nb2\n}\nc3!\n}\nd4\n");
    repo.commit("rename");
    repo.assert_left(&[("first", 5), ("rename", 1)]);
}

#[test]
fn a_line_moved_to_another_part_takes_its_bed_along() {
    let mut repo = Sandbox::new();
    repo.write("src/lib.rs", &format!("{FUNCTION}rest\n"));
    repo.commit("first");
    repo.write("src/lib.rs", "rest\n");
    repo.write("tools/lib.rs", FUNCTION);
    repo.commit("move");
    let data = repo.data();
    let part = |name: &str| {
        let parts = data["parts"].as_array().unwrap();
        parts.iter().position(|p| p == name).unwrap() as i64
    };
    let mut moved: Vec<(i64, i64, i64)> = data["changes"][1]
        .as_array()
        .unwrap()
        .chunks(3)
        .map(|t| {
            let [bed, part, n] = [0, 1, 2].map(|i| t[i].as_i64().unwrap());
            (bed, n, part)
        })
        .collect();
    moved.sort();
    // The first bed, not a new one, on both sides.
    assert_eq!(moved, [(0, -4, part("src")), (0, 4, part("tools"))]);
}

#[test]
fn a_merge_lays_its_branch_as_one_bed() {
    let mut repo = Sandbox::new();
    repo.write("src/lib.rs", "top\n\nmiddle\n\nbottom\n");
    repo.commit("first");
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.write("src/lib.rs", "top\nfrom side\n\nmiddle\n\nbottom\n");
    repo.write("src/side.rs", "side one\n");
    repo.commit("side one");
    repo.write("src/side.rs", "side one\nside two\n");
    repo.commit("side two");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("src/lib.rs", "top\n\nmiddle\n\nbottom\nfrom main\n");
    repo.commit("main work");
    repo.clock += DAY;
    repo.git(&[
        "merge",
        "-q",
        "--no-ff",
        "side",
        "-m",
        "Merge pull request #7 from a/side\n\nadd the side work",
    ]);
    repo.assert_left(&[
        ("first", 5),
        ("main work", 1),
        ("add the side work (#7)", 3),
    ]);

    // The lines themselves still know which commit wrote them.
    let fossils = repo.ok(&["fossils"]);
    let line = fossils.lines().find(|l| l.ends_with("side two")).unwrap();
    assert!(line.starts_with("2017-04-04 "), "{line}");
}

#[test]
fn what_is_left_adds_up_to_the_files() {
    let mut repo = Sandbox::new();
    repo.write("README.md", "a\n\nb\n");
    repo.write("src/lib.rs", FUNCTION);
    repo.write("Cargo.lock", "not counted\n");
    repo.write("logo.png", "\0\0binary\n");
    repo.commit("first");
    repo.write("src/lib.rs", "no newline at the end");
    repo.write("tests/a.rs", "one\ntwo\n");
    repo.commit("second");
    std::fs::remove_file(repo.path().join("README.md")).unwrap();
    repo.commit("third");
    let total: i64 = repo.left().iter().map(|(_, n)| n).sum();
    assert_eq!(total, 3);
}

#[test]
fn births_match_git_blame_when_read_plainly() {
    let mut repo = Sandbox::new();
    let mut lines: Vec<String> = (0..60).map(|i| format!("line {i}")).collect();
    repo.write("src/a.txt", &(lines.join("\n") + "\n"));
    repo.commit("c0");
    // A fixed walk of edits, inserts, and deletes.
    let mut seed = 7usize;
    for round in 1..25 {
        for _ in 0..3 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) % (1 << 31);
            let at = seed / 8 % lines.len();
            match seed / 3 % 3 {
                0 => lines[at] = format!("edited {round} {seed}"),
                1 => lines.insert(at, format!("added {round} {seed}")),
                _ => drop(lines.remove(at)),
            }
        }
        repo.write("src/a.txt", &(lines.join("\n") + "\n"));
        repo.commit(&format!("c{round}"));
    }
    let ours: Vec<(usize, String)> = {
        let mut found: Vec<(usize, String)> = repo
            .ok(&["fossils", "--plain", "-n", "1000"])
            .lines()
            .map(|l| {
                let mut words = l.split(' ');
                let commit = words.nth(1).unwrap().to_string();
                let place = words.next().unwrap();
                (place.rsplit(':').next().unwrap().parse().unwrap(), commit)
            })
            .collect();
        found.sort();
        found
    };
    // Full hashes, cut here: git versions differ in how long `--abbrev` makes them.
    let blame: Vec<(usize, String)> = repo
        .git(&["blame", "--root", "-s", "-l", "src/a.txt"])
        .lines()
        .zip(1..)
        .map(|(l, n)| (n, l[..8].to_string()))
        .collect();
    assert_eq!(ours, blame);
}

#[test]
fn releases_come_from_the_manifest_or_else_from_tags() {
    let mut repo = Sandbox::new();
    repo.write("Cargo.toml", "[package]\nversion = \"0.1.0\"\n");
    repo.commit("first");
    repo.write("Cargo.toml", "[package]\nversion = \"0.2.0-rc.1\"\n");
    repo.commit("rc");
    repo.write("Cargo.toml", "[package]\nversion = \"0.2.0\"\n");
    repo.commit("release");
    assert_eq!(repo.data()["releases"], serde_json::json!([[2, "0.2.0"]]));

    let mut tagged = Sandbox::new();
    tagged.write("main.c", "int main;\n");
    tagged.commit("first");
    tagged.git(&["tag", "-a", "v1.0", "-m", "one"]);
    tagged.git(&["tag", "nightly"]);
    assert_eq!(tagged.data()["releases"], serde_json::json!([[0, "1.0"]]));
}

#[test]
fn shows_the_section_and_an_earlier_one() {
    let mut repo = Sandbox::new();
    repo.write("src/lib.rs", "one\ntwo\n");
    repo.commit("first");
    repo.clock += 400 * DAY;
    repo.write("docs/a.md", "text\n");
    repo.commit("second");
    let args = ["--width", "20", "--height", "4"];
    let now = repo.ok(&args);
    assert!(
        now.contains("2017-04-02 to 2018-05-08: 3 lines, commits: 2"),
        "{now}"
    );
    assert!(now.contains("\n. 8 May 2018  : 2 Apr 2017\n"), "{now}");
    // Piped, so no color codes.
    assert!(!now.contains('\x1b'));

    let then = repo.ok(&["show", "--at", "2017-12-31", "--width", "20"]);
    assert!(then.contains("2 lines, commits: 1"), "{then}");

    let out = repo.strata(&["show", "--at", "2016-01-01"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(err, "strata: 2016-01-01 is before the first commit\n");
}

#[test]
fn excludes_leave_files_out() {
    let mut repo = Sandbox::new();
    repo.write("src/lib.rs", "one\n");
    repo.write("docs/a.md", "two\nthree\n");
    repo.commit("first");
    let data: Value = serde_json::from_str(&repo.ok(&["data", "--exclude", "docs/"])).unwrap();
    assert_eq!(data["parts"], serde_json::json!(["src"]));

    let out = repo.strata(&["data", "--exclude", "**"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("nothing to draw"), "{err}");
}

#[test]
fn no_lines_keeps_code_out_of_the_page() {
    let mut repo = Sandbox::new();
    repo.write("src/lib.rs", "let very_secret_name = 1;\n");
    repo.commit("first");
    assert!(repo.ok(&["page"]).contains("very_secret_name"));
    assert!(
        !repo
            .ok(&["page", "--no-lines"])
            .contains("very_secret_name")
    );
}

/// The crate is `git-strata`, the command is not.
#[test]
fn the_command_goes_by_its_own_name() {
    let version = Sandbox::new().ok(&["--version"]);
    assert_eq!(version, concat!("strata ", env!("CARGO_PKG_VERSION"), "\n"));
}

#[test]
fn failures_say_what_is_wrong() {
    let empty = Sandbox::new();
    let out = empty.strata(&[]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert_eq!(err, "strata: HEAD has no commits\n");

    let plain = tempfile::tempdir().unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_strata"))
        .arg(plain.path())
        .env("GIT_CEILING_DIRECTORIES", plain.path().parent().unwrap())
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("not a git repository"), "{err}");
}
