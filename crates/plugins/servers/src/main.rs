//! `glint-servers.exe`: the code of the plugin "Servers & Buckets". Glint starts it and talks to it over its standard input
//! and output; started by anybody else, it waits for a conversation that never comes, and ends with their input.

use std::process::ExitCode;

fn main() -> ExitCode {
    glint_plugin::start::run(glint_servers::plugin())
}
