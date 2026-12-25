//! Draws a git repo's history as a geologic cross-section.

pub mod error;
pub mod follow;
#[cfg(not(target_family = "wasm"))]
pub mod git;
pub mod history;
pub mod object;
pub mod pack;
pub mod page;
pub mod section;
pub mod term;
