//! `glint-models.exe`, the code of the plugin Models. Glint starts it, and talks to it over its standard input and
//! output.

use std::process::ExitCode;

fn main() -> ExitCode {
    glint_plugin::start::run(glint_models::plugin())
}
