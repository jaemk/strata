//! A repo read out of a pack, as `git upload-pack` sends it, gives the same
//! section as the same repo read from a clone.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use strata::git::Local;
use strata::history::{self, Options};
use strata::object::Repo;
use strata::pack::{About, Packed, Receiver};
use strata::page;
use strata::section::Section;

fn git(dir: &Path, args: &[&str], input: &[u8]) -> Vec<u8> {
    let mut child = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_PROTOCOL", "version=2")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_AUTHOR_NAME", "A")
        .env("GIT_AUTHOR_EMAIL", "a@example.com")
        .env("GIT_COMMITTER_NAME", "A")
        .env("GIT_COMMITTER_EMAIL", "a@example.com")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "git {args:?}");
    out.stdout
}

/// The request mono's server makes (`crates/strata/src/pack.rs` there).
fn fetch(head: &str) -> Vec<u8> {
    let mut request = Vec::new();
    let line = |text: &str| format!("{:04x}{text}", text.len() + 4);
    request.extend(line("command=fetch\n").bytes());
    request.extend(b"0001");
    for text in ["no-progress\n", "ofs-delta\n", "filter blob:limit=1000\n"] {
        request.extend(line(text).bytes());
    }
    request.extend(line(&format!("want {head}\n")).bytes());
    request.extend(line("done\n").bytes());
    request.extend(b"0000");
    request
}

fn drawn(repo: &mut dyn Repo) -> String {
    let history = history::read(repo, &Options::default(), &mut |_, _| ()).unwrap();
    page::json(&Section::new(&history, repo, true).unwrap())
}

/// Edits, a branch and its merge, a rename, tags of both kinds, a binary file,
/// and enough versions of one file for git to send them as deltas.
fn build(dir: &Path) {
    let write = |path: &str, text: &str| {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let commit = |subject: &str| {
        git(dir, &["add", "-A"], b"");
        git(dir, &["commit", "-q", "-m", subject], b"");
    };
    git(dir, &["init", "-q", "-b", "main"], b"");
    let mut lines: Vec<String> = (0..70).map(|i| format!("line {i}")).collect();
    write("src/a.txt", &lines.join("\n"));
    write("logo.png", "\0\0binary\n");
    commit("first");
    git(dir, &["tag", "v0.1"], b"");
    for round in 0..40 {
        lines[round * 7 % 70] = format!("edited in {round}");
        lines.insert(round, format!("added in {round}"));
        lines.pop();
        write("src/a.txt", &lines.join("\n"));
        commit(&format!("round {round}"));
        if round == 20 {
            git(dir, &["tag", "-a", "v0.2", "-m", "two"], b"");
            git(dir, &["checkout", "-q", "-b", "side"], b"");
            write("docs/side.md", "written on the side\nand more of it\n");
            commit("side");
            git(dir, &["checkout", "-q", "main"], b"");
        }
    }
    git(
        dir,
        &["merge", "-q", "--no-ff", "side", "-m", "take in the side"],
        b"",
    );
    git(dir, &["mv", "src/a.txt", "src/b.txt"], b"");
    commit("rename");
    git(dir, &["repack", "-q", "-a", "-d", "-f"], b"");
}

/// Asks for `HEAD` as the server does, and gives what comes back in pieces.
fn packed(dir: &Path, name: String) -> Packed {
    let head = String::from_utf8(git(dir, &["rev-parse", "HEAD"], b"")).unwrap();
    let answer = git(
        dir,
        &[
            "-c",
            "uploadpack.allowFilter=true",
            "upload-pack",
            "--stateless-rpc",
            ".",
        ],
        &fetch(head.trim()),
    );
    let mut receiver = Receiver::default();
    for piece in answer.chunks(1000) {
        receiver.push(piece).unwrap();
    }
    let tags = git(
        dir,
        &["for-each-ref", "refs/tags", "--format=%(refname:short)"],
        b"",
    );
    let tags = String::from_utf8(tags)
        .unwrap()
        .lines()
        .map(|tag| {
            let commit = git(dir, &["rev-parse", &format!("{tag}^{{commit}}")], b"");
            let commit = String::from_utf8(commit).unwrap();
            (commit.trim().to_string(), tag.to_string())
        })
        .collect();
    let about = About {
        name,
        url: None,
        head: head.trim().to_string(),
        tags,
    };
    let mut last = (0, 0);
    let packed = Packed::new(about, receiver.finish().unwrap(), &mut |done, of| {
        last = (done, of)
    });
    assert!(last.0 > 0 && last.0 == last.1, "{last:?}");
    packed.unwrap()
}

#[test]
fn a_pack_and_a_clone_give_the_same_section() {
    let dir = tempfile::Builder::new().prefix("quarry").tempdir().unwrap();
    build(dir.path());
    let mut local = Local::open(dir.path(), "HEAD").unwrap();
    let from_clone = drawn(&mut local);
    assert!(from_clone.contains("written on the side"));
    assert!(from_clone.contains(r#""releases":[[0,"0.1"],[21,"0.2"]]"#));
    let mut packed = packed(dir.path(), local.name());
    assert_eq!(drawn(&mut packed), from_clone);
}

#[test]
fn a_file_left_out_for_its_size_is_not_drawn() {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"], b"");
    std::fs::write(dir.path().join("small.txt"), "one\n").unwrap();
    std::fs::write(dir.path().join("large.txt"), "many\n".repeat(1000)).unwrap();
    git(dir.path(), &["add", "-A"], b"");
    git(dir.path(), &["commit", "-q", "-m", "first"], b"");
    let mut packed = packed(dir.path(), "x".to_string());
    let history = history::read(&mut packed, &Options::default(), &mut |_, _| ()).unwrap();
    let paths: Vec<&str> = history.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["small.txt"]);
}
