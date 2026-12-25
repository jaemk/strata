//! `strata.wasm`, which `web/strata.js` calls: it hands over git's answer as it
//! comes in, then asks for the section.
//!
//! Bytes go through two buffers: `input` makes room for the caller to write
//! to, and `output` is what the last call left to read.
//!
//! Empty for other targets, which have no page to import `progress` from.

#![cfg(target_family = "wasm")]

use std::cell::RefCell;

use strata::error::Result;
use strata::history::{self, Options};
use strata::pack::{About, Packed, Receiver};
use strata::page;
use strata::section::Section;

#[derive(Default)]
struct Site {
    input: Vec<u8>,
    output: Vec<u8>,
    receiver: Receiver,
}

thread_local! {
    static SITE: RefCell<Site> = RefCell::default();
}

#[link(wasm_import_module = "page")]
unsafe extern "C" {
    /// Stage 0 is reading the pack's objects, stage 1 its commits.
    safe fn progress(stage: u32, done: usize, of: usize);
}

/// Room for `len` bytes, which the next call takes.
#[unsafe(no_mangle)]
pub extern "C" fn input(len: usize) -> *mut u8 {
    SITE.with_borrow_mut(|site| {
        site.input.clear();
        site.input.resize(len, 0);
        site.input.as_mut_ptr()
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn output() -> *const u8 {
    SITE.with_borrow(|site| site.output.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn output_len() -> usize {
    SITE.with_borrow(|site| site.output.len())
}

/// Takes a piece of the answer. Like `draw`, it returns whether it worked, and
/// if not the output says why.
#[unsafe(no_mangle)]
pub extern "C" fn receive() -> bool {
    SITE.with_borrow_mut(|site| {
        let received = site.receiver.push(&site.input);
        settle(site, received.map(|()| Vec::new()))
    })
}

/// Takes what the server said about the repo, as JSON, and leaves the section
/// of the pack received, also as JSON.
#[unsafe(no_mangle)]
pub extern "C" fn draw() -> bool {
    SITE.with_borrow_mut(|site| {
        let about = serde_json::from_slice(&site.input);
        let receiver = std::mem::take(&mut site.receiver);
        let drawn = match about {
            Ok(about) => section(about, receiver).map(String::into_bytes),
            Err(e) => {
                site.output = e.to_string().into_bytes();
                return false;
            }
        };
        settle(site, drawn)
    })
}

fn settle(site: &mut Site, result: Result<Vec<u8>>) -> bool {
    let worked = result.is_ok();
    site.output = result.unwrap_or_else(|e| e.to_string().into_bytes());
    worked
}

fn section(about: About, receiver: Receiver) -> Result<String> {
    let mut repo = Packed::new(about, receiver.finish()?, &mut |done, of| {
        progress(0, done, of);
    })?;
    let history = history::read(&mut repo, &Options::default(), &mut |done, of| {
        progress(1, done, of);
    })?;
    Ok(page::json(&Section::new(&history, &mut repo, true)?))
}
