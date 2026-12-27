//! Glint.exe: a worker when started as one, the app otherwise.
//!
//! The app is the main window, or, started as `Glint.exe --window <folder> [--at <x>,<y>] [--size <w>x<h>] [--main
//! <pid>]`, a second window of its own in secondary mode (Open in new window, a tab dragged out). That is the same
//! program, but it never writes the saved state. What it sets for itself, such as its tabs, lasts while it is open, and
//! what the main window keeps for every window, such as the pinned folders, it leaves to the main window
//! (glint-explorer's `persistence`). Started as `Glint.exe --file-dialog <window> --main <pid>`, it is a second window
//! of the same kind that stands in for another program's Open, Save As or folder dialog and ends with it
//! (`platform::file_dialog`). Started as `Glint.exe --after=<pid>`, it is the app again, once the one with that process
//! id is over (`platform::restart`). `glint_ui::run` reads the command line first (`platform::launch::begin`,
//! `platform::secondary`); a worker's command line never starts with any of these.

#![forbid(unsafe_code)]
// No console window in release builds on Windows (the debug build keeps one for its logs).
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use glint_win::memory::WipingHeap;
use std::alloc::System;

/// Windows' own heap, where what is freed while a password is typed or used goes back wiped. mimalloc listed a folder
/// of 100,000 files 9 ms faster (48 against 57 ms in `Glint.exe bench`), and held on to what was freed: 170 MB more
/// after a look at the gallery of themes.
#[global_allocator]
static HEAP: WipingHeap = WipingHeap(System);

fn main() {
    glint_core::startup::mark("main");
    // A worker answers and exits before anything of the app starts: no window, no GPUI.
    if let Some(code) = glint_core::worker() {
        std::process::exit(code);
    }
    glint_core::startup::mark("not a worker");
    let code = glint_ui::run();
    if code != 0 {
        std::process::exit(code);
    }
}
