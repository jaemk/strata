//! Draws a git repo's history as a geologic cross-section.
//!
//! This is what the `strata` command and the `@jaemk/strata` npm package are made of. It has
//! what those two need, and any 0.x release can change it. Without the default feature `cli` it
//! leaves out the dependencies of the command.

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
