"""Makes a copy of crates/glint-studio that builds alone, for a part that is ported beside other work.

    python handover/porting/mkcopy.py <name> [folder]

The copy is <folder>/<name>, in the temp folder's glint-ports unless another is named. It takes glint-model and
glint-win from this checkout. Build it with the warm target folder, so that nothing is compiled twice:

    CARGO_TARGET_DIR=<this checkout>/target/ui cargo test --lib making::<module>
"""
import os
import re
import shutil
import sys
import tempfile

repo = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
name = sys.argv[1]
dest = os.path.join(sys.argv[2] if len(sys.argv) > 2 else os.path.join(tempfile.gettempdir(), "glint-ports"), name)
if os.path.exists(dest):
    sys.exit(f"{dest} is there already")
shutil.copytree(os.path.join(repo, "crates", "glint-studio", "src"), os.path.join(dest, "src"))
with open(os.path.join(repo, "Cargo.toml"), encoding="utf-8") as file:
    root = file.read()


def section(title):
    return re.search(r"(?ms)^\[" + re.escape(title) + r"\]\n(.*?)(?=^\[|\Z)", root).group(1).rstrip() + "\n"


def value(key):
    return re.search(r'(?m)^' + re.escape(key) + r' = "([^"]+)"', section("workspace.package")).group(1)


crates = os.path.join(repo, "crates").replace("\\", "/")
manifest = f'''[workspace]

[package]
name = "glint-studio"
version = "{value("version")}"
edition = "{value("edition")}"
rust-version = "{value("rust-version")}"
publish = false

[[bin]]
name = "glint-theme-studio"
path = "src/main.rs"

[dependencies]
serde_json = {{ version = "1.0", features = ["preserve_order"] }}
glint-model = {{ path = "{crates}/glint-model" }}
glint-win = {{ path = "{crates}/glint-win" }}

[lints.rust]
{section("workspace.lints.rust")}
[lints.clippy]
{section("workspace.lints.clippy")}
[profile.dev.package."*"]
debug = false

[profile.dev]
debug = "line-tables-only"
'''
with open(os.path.join(dest, "Cargo.toml"), "w", encoding="utf-8", newline="\n") as file:
    file.write(manifest)
for file in ("clippy.toml", "rustfmt.toml", "Cargo.lock"):
    shutil.copy(os.path.join(repo, file), os.path.join(dest, file))
# The static C runtime, as the repository has it: `pow` and `tanh` have other last digits without it.
os.makedirs(os.path.join(dest, ".cargo"))
shutil.copy(os.path.join(repo, ".cargo", "config.toml"), os.path.join(dest, ".cargo", "config.toml"))
print("made", dest)
