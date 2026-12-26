use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};
use strata::error::{Error, Result};
use strata::git::Local;
use strata::history::{self, History, Options};
use strata::section::{Section, oldest_lines};
use strata::{page, term};

/// Draw a git repo's history as a geologic cross-section.
///
/// The repo's directories run left to right, and time runs from bottom to top.
/// Each commit on the main branch is a layer, as thick as the number of its
/// lines that are still in the code.
#[derive(Parser)]
#[command(name = "strata", version, args_conflicts_with_subcommands = true)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    #[command(flatten)]
    show: Show,
}

#[derive(Subcommand)]
enum Command {
    /// Draw the section in the terminal (the default)
    Show(Show),
    /// List the oldest lines still in the code
    Fossils(Fossils),
    /// Write the interactive page as one HTML file
    Page(Output),
    /// Write the page's data as JSON
    Data(Output),
}

#[derive(Args)]
struct Source {
    /// The repo, or any directory in it
    #[arg(default_value = ".")]
    repo: PathBuf,
    /// Cut the section at this commit, branch, or tag
    #[arg(long, default_value = "HEAD")]
    rev: String,
    /// Leave out paths matching this pattern (repeatable)
    #[arg(long, value_name = "GLOB")]
    exclude: Vec<String>,
    /// Count lock files, minified files, SVGs, and vendored code too
    #[arg(long)]
    all: bool,
    /// Treat a re-wrapped, re-indented, or moved line as new, as git blame does
    #[arg(long)]
    plain: bool,
}

#[derive(Args)]
struct Show {
    #[command(flatten)]
    source: Source,
    /// Draw it as it was at the end of this day
    #[arg(long, value_name = "YYYY-MM-DD")]
    at: Option<jiff::civil::Date>,
    /// Draw thickness in proportion to lines, instead of to their square root
    #[arg(long)]
    to_scale: bool,
    /// Rows to draw
    #[arg(long, value_parser = clap::value_parser!(u16).range(2..=500))]
    height: Option<u16>,
    /// Columns to draw
    #[arg(long, value_parser = clap::value_parser!(u16).range(10..=1000))]
    width: Option<u16>,
}

#[derive(Args)]
struct Fossils {
    #[command(flatten)]
    source: Source,
    /// How many lines to list
    #[arg(short = 'n', long, default_value_t = 20)]
    count: usize,
}

#[derive(Args)]
struct Output {
    #[command(flatten)]
    source: Source,
    /// Where to write it (standard output if left out)
    #[arg(short, long, value_name = "FILE")]
    output: Option<PathBuf>,
    /// Leave out the example lines, so that no code is in the file. Commit
    /// subjects and directory names still are.
    #[arg(long)]
    no_lines: bool,
}

impl Source {
    fn read(&self) -> Result<(Local, History)> {
        let mut repo = Local::open(&self.repo, &self.rev)?;
        let options = Options {
            excludes: self.exclude.clone(),
            default_excludes: !self.all,
            follow: !self.plain,
        };
        let history = history::read(&mut repo, &options, &mut |_, _| ())?;
        Ok((repo, history))
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match &cli.command {
        None => show(&cli.show),
        Some(Command::Show(args)) => show(args),
        Some(Command::Fossils(args)) => fossils(args),
        Some(Command::Page(args)) => write_out(args, page::standalone),
        Some(Command::Data(args)) => write_out(args, page::json),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("strata: {e}");
            ExitCode::FAILURE
        }
    }
}

fn show(args: &Show) -> Result<()> {
    let (mut repo, history) = args.source.read()?;
    let section = Section::new(&history, &mut repo, false)?;
    let beds = match args.at {
        None => section.beds.len(),
        Some(day) => {
            let end = jiff::tz::Offset::UTC
                .to_timestamp(day.at(23, 59, 59, 0))
                .map(|t| t.as_second())
                .unwrap_or(i64::MAX);
            match section.beds_by(end) {
                0 => return Err(Error::BeforeHistory(day.to_string())),
                n => n,
            }
        }
    };
    let size = terminal_size::terminal_size();
    let look = term::Look {
        width: args
            .width
            .or(size.map(|(w, _)| w.0.clamp(20, 160)))
            .unwrap_or(80)
            .into(),
        height: args
            .height
            .or(size.map(|(_, h)| h.0.saturating_sub(8).clamp(8, 40)))
            .unwrap_or(24)
            .into(),
        color: std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none(),
        to_scale: args.to_scale,
    };
    let lines: u64 = section
        .thickness(beds)
        .iter()
        .flatten()
        .map(|n| u64::from(*n))
        .sum();
    let last = &section.beds[beds - 1];
    let mut out = format!(
        "{}, {} to {}: {lines} lines, commits: {beds}\n\n",
        section.name,
        term::day(section.beds[0].time),
        term::day(last.time),
    );
    out.push_str(&term::draw(&section, beds, &look));
    if !args.to_scale {
        out.push_str("Thickness is the square root of the lines left (--to-scale for the lines themselves).\n");
    }
    print(&out)
}

fn fossils(args: &Fossils) -> Result<()> {
    let (mut repo, history) = args.source.read()?;
    let mut out = String::new();
    for (find, born) in oldest_lines(&history, &mut repo, args.count)? {
        let commit = &history.commits[born as usize];
        out.push_str(&format!(
            "{} {} {}:{}  {}\n",
            term::day(commit.time),
            commit.oid.short(),
            find.path,
            find.line,
            find.text
        ));
    }
    print(&out)
}

fn write_out(args: &Output, render: fn(&Section) -> String) -> Result<()> {
    let (mut repo, history) = args.source.read()?;
    let section = Section::new(&history, &mut repo, !args.no_lines)?;
    let text = render(&section);
    match &args.output {
        Some(path) => write_file(path, &text),
        None => print(&text),
    }
}

fn write_file(path: &Path, text: &str) -> Result<()> {
    std::fs::write(path, text).map_err(|e| Error::io(path, e))?;
    eprintln!("wrote {}", path.display());
    Ok(())
}

fn print(text: &str) -> Result<()> {
    match std::io::stdout().write_all(text.as_bytes()) {
        // `strata | head` closing early is not a failure.
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        other => other.map_err(|e| Error::io("standard output", e)),
    }
}
