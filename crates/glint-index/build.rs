//! glint-index.exe's version info (resources/glint-index.rc), with the workspace version in it, as Glint.exe has its
//! own. Only the program gets it, not what links the library, and only on Windows.

use std::path::PathBuf;
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=resources/glint-index.rc");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let numbers = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
    ]
    .join(",");
    let text = env!("CARGO_PKG_VERSION");
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").unwrap_or_else(|| ".".into()));
    fs::write(
        out_dir.join("glint-version.h"),
        format!("#define GLINT_FILE_VERSION {numbers},0\n#define GLINT_VERSION_TEXT \"{text}\"\n"),
    )
    .expect("failed to write glint-version.h");

    embed_resource::compile("resources/glint-index.rc", embed_resource::ParamsIncludeDirs([out_dir]))
        .manifest_optional()
        .expect("failed to compile resources/glint-index.rc");
}
