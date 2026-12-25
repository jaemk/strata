use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not run git: {0}")]
    GitMissing(std::io::Error),
    #[error("git {args} failed: {stderr}")]
    Git { args: String, stderr: String },
    #[error("git sent something unexpected while reading {what}")]
    GitProtocol { what: String },
    #[error("object {0} is missing from the repo (a partial or damaged clone?)")]
    MissingObject(String),
    #[error("the pack is damaged: {0}")]
    Pack(&'static str),
    #[error("GitHub said: {0}")]
    Remote(String),
    #[error("{0} has no commits")]
    NoCommits(String),
    #[error("nothing to draw: no text files are left after the excludes")]
    NothingToDraw,
    #[error("{0} is before the first commit")]
    BeforeHistory(String),
    #[error("bad exclude pattern: {0}")]
    BadPattern(#[from] globset::Error),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
}

impl Error {
    pub fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Error::Io {
            path: path.into(),
            source,
        }
    }
}
