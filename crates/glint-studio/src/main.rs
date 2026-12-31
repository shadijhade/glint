//! `glint-theme-studio.exe`: the code of the plugin "Theme Studio". Glint starts it and talks to it over its standard
//! input and output; started by anybody else, it waits for a conversation that never comes, and ends with their input.

use std::process::ExitCode;

fn main() -> ExitCode {
    match glint_studio::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // The standard output is Glint's alone. What goes here is in the plugin's log.
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
