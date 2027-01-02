//! Tells which folders a project's tools make again: builds, packages and caches. A name alone is no proof. What stands beside
//! the folder or in it has to say that it is one.

use crate::signs::Signs;
use glint_plugin::fault::Done;
use glint_plugin::files::{Item, item_at};

/// How the folders of a tool are known.
struct Rule {
    /// The tool that makes them.
    by: &'static str,
    /// What they are called, in small letters.
    names: &'static [&'static str],
    /// One of these [`crate::signs`] is beside each.
    beside: Option<&'static [&'static str]>,
    /// One of these is in each.
    inside: Option<&'static [&'static str]>,
    /// Programs that somebody installed have such a folder beside such a file, too, and nothing makes theirs again. So one of
    /// these has to be beside it as well, unless Git keeps what is around it.
    locks: Option<&'static [&'static str]>,
}

impl Rule {
    const fn new(by: &'static str, names: &'static [&'static str]) -> Self {
        Self {
            by,
            names,
            beside: None,
            inside: None,
            locks: None,
        }
    }

    const fn beside(mut self, signs: &'static [&'static str]) -> Self {
        self.beside = Some(signs);
        self
    }

    const fn inside(mut self, names: &'static [&'static str]) -> Self {
        self.inside = Some(names);
        self
    }

    const fn locks(mut self, signs: &'static [&'static str]) -> Self {
        self.locks = Some(signs);
        self
    }
}

/// What a tool can make again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Made {
    /// The tool.
    pub by: &'static str,
    /// Whether it is certain without asking Git that this was made here.
    pub is_sure: bool,
}

const GRADLE: &[&str] = &[
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
];
const DOTNET: &[&str] = &["*.csproj", "*.fsproj", "*.vbproj"];

/// Files that say which packages a Python environment had. Without one of them, nobody could make it again.
const REQUIREMENTS: &[&str] = &["requirements.txt", "pyproject.toml", "setup.py", "pipfile"];

/// What the tools that run with Node write into, and what is there once they have fetched a project's packages.
const NODE: &[&str] = &[
    ".next",
    ".nuxt",
    ".output",
    ".svelte-kit",
    ".angular",
    ".expo",
    ".vite",
    ".turbo",
    ".parcel-cache",
    ".cache",
    "dist",
    "out",
    "coverage",
    "storybook-static",
];
const NODE_LOCKS: &[&str] = &[
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "bun.lockb",
];

const CMAKE: &[&str] = &[
    "build",
    "cmake-build-debug",
    "cmake-build-release",
    "cmake-build-relwithdebinfo",
];
const PYTHON_CACHES: &[&str] = &["__pycache__", ".pytest_cache", ".mypy_cache", ".ruff_cache", "htmlcov"];
const STUDIO: &[&str] = &["*.csproj", "*.fsproj", "*.vbproj", "*.vcxproj", "*.sln", "*.slnx"];

const RULES: &[Rule] = &[
    Rule::new("npm", &["node_modules"])
        .beside(&["package.json"])
        .locks(NODE_LOCKS),
    Rule::new("Node", NODE).beside(&["package.json"]).locks(NODE_LOCKS),
    Rule::new("Cargo", &["target"]).beside(&["cargo.toml"]),
    Rule::new("Maven", &["target"]).beside(&["pom.xml"]),
    Rule::new("sbt", &["target"]).beside(&["build.sbt"]),
    Rule::new("Gradle", &[".gradle", "build", ".cxx", ".externalnativebuild"]).beside(GRADLE),
    // Before .NET, whose files Unity writes beside its own.
    Rule::new("Unity", &["library", "temp", "obj", "logs"]).beside(&[r"projectsettings\"]),
    Rule::new(".NET", &["obj", "testresults"]).beside(DOTNET),
    // Old websites keep the libraries that they were given in "bin" itself.
    Rule::new(".NET", &["bin"])
        .beside(DOTNET)
        .inside(&["Debug", "Release", "x64", "x86"]),
    Rule::new("Visual Studio", &[".vs"]).beside(STUDIO),
    Rule::new("Visual C++", &["debug", "release", "x64", "arm64", "ipch"]).beside(&["*.vcxproj"]),
    Rule::new("Unreal", &["binaries", "intermediate", "deriveddatacache"]).beside(&["*.uproject"]),
    Rule::new("Godot", &[".godot", ".import"]).beside(&["project.godot"]),
    Rule::new("CMake", CMAKE).inside(&["CMakeCache.txt"]),
    // Visual Studio has a folder in it for each way to build.
    Rule::new("CMake", &["out"])
        .beside(&["cmakelists.txt"])
        .inside(&["build", "CMakeCache.txt"]),
    Rule::new("Python", &[".venv", "venv"])
        .beside(REQUIREMENTS)
        .inside(&["pyvenv.cfg"]),
    // Nothing else is called so.
    Rule::new("Python", PYTHON_CACHES),
    Rule::new("tox", &[".tox"]).beside(&["tox.ini", "pyproject.toml", "setup.cfg"]),
    Rule::new("Nox", &[".nox"]).beside(&["noxfile.py"]),
    Rule::new("PDM", &["__pypackages__"]).beside(&["pyproject.toml"]),
    Rule::new("Dart", &[".dart_tool", "build"]).beside(&["pubspec.yaml"]),
    Rule::new("Swift", &[".build"]).beside(&["package.swift"]),
    // Whole applications are given away with it, and with the file that has its versions.
    Rule::new("Composer", &["vendor"])
        .beside(&["composer.json"])
        .inside(&["autoload.php"])
        .locks(&[]),
    Rule::new("Go", &["vendor"])
        .beside(&["go.mod"])
        .inside(&["modules.txt"]),
    Rule::new("Mix", &["_build", ".elixir_ls"]).beside(&["mix.exs"]),
    Rule::new("Stack", &[".stack-work"]).beside(&["stack.yaml"]),
    Rule::new("Cabal", &["dist-newstyle"]).beside(&["*.cabal"]),
    Rule::new("Zig", &[".zig-cache", "zig-cache", "zig-out"]).beside(&["build.zig"]),
    Rule::new("Elm", &["elm-stuff"]).beside(&["elm.json"]),
    Rule::new("Terraform", &[".terraform"]).beside(&["*.tf"]),
];

/// All names that such a folder can have, in small letters. Some are those of several tools.
pub fn names() -> impl Iterator<Item = &'static str> {
    RULES.iter().flat_map(|rule| rule.names.iter().copied())
}

/// The signs that are looked for beside them.
pub fn signs() -> impl Iterator<Item = &'static str> {
    let of = |signs: Option<&'static [&'static str]>| signs.unwrap_or_default().iter().copied();
    RULES.iter().flat_map(move |rule| of(rule.beside).chain(of(rule.locks)))
}

/// What makes a `folder` again that has these signs `beside` it. There is nothing for a folder of the person's own.
pub async fn maker_of(folder: &Item, beside: &Signs) -> Done<Option<Made>> {
    let name = folder.name.to_lowercase();
    for rule in RULES {
        if !rule.names.contains(&name.as_str()) || rule.beside.is_some_and(|signs| !beside.has_any(signs)) {
            continue;
        }
        if let Some(names) = rule.inside
            && !has_one(folder, names).await?
        {
            continue;
        }
        // Some publish what they built from a repository of its own, and there can be work in that.
        if has_one(folder, &[".git"]).await? {
            return Ok(None);
        }
        return Ok(Some(Made {
            by: rule.by,
            is_sure: rule.locks.is_none_or(|signs| beside.has_any(signs)),
        }));
    }
    Ok(None)
}

async fn has_one(folder: &Item, names: &[&str]) -> Done<bool> {
    for name in names {
        if item_at(&format!(r"{}\{name}", folder.path)).await?.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}
