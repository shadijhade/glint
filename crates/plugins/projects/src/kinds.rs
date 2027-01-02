//! Tells what kind of project is in a folder, by the files that its tools want there.

use crate::signs::Signs;

/// The [`crate::signs`] of each kind. Where a folder has the signs of several, the first of them counts. An engine writes the
/// files of a language beside its own, and many projects have a package.json only for their tools.
const KINDS: [(&str, &[&str]); 20] = [
    ("Unity", &[r"projectsettings\"]),
    ("Unreal", &["*.uproject"]),
    ("Godot", &["project.godot"]),
    ("Rust", &["cargo.toml"]),
    ("Go", &["go.mod"]),
    (".NET", &["*.csproj", "*.fsproj", "*.vbproj"]),
    ("C++", &["*.vcxproj", "cmakelists.txt", "meson.build"]),
    ("Dart", &["pubspec.yaml"]),
    ("Swift", &["package.swift", "podfile"]),
    (
        "Java",
        &[
            "pom.xml",
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
        ],
    ),
    ("Scala", &["build.sbt"]),
    ("PHP", &["composer.json"]),
    ("Ruby", &["gemfile", "*.gemspec"]),
    ("Elixir", &["mix.exs"]),
    ("Haskell", &["stack.yaml", "*.cabal"]),
    ("Zig", &["build.zig"]),
    ("Elm", &["elm.json"]),
    ("Python", &["pyproject.toml", "setup.py", "requirements.txt", "pipfile"]),
    ("Terraform", &["*.tf"]),
    ("Node", &["package.json"]),
];

/// These write projects of other kinds below their own, for each system that they build for.
const ENGINES: [&str; 4] = ["Unity", "Unreal", "Godot", "Dart"];

/// A solution has projects of .NET or of C++ below it, and these say which.
const SOLUTIONS: [&str; 2] = ["*.sln", "*.slnx"];

/// What is looked at of the folders below one is only so deep below it: what is farther down is in a test or an example.
const NEAR: usize = 2;

/// All signs of a project.
pub fn signs() -> impl Iterator<Item = &'static str> {
    let each = KINDS.iter().flat_map(|(_, signs)| signs.iter().copied());
    each.chain(SOLUTIONS)
}

/// Whether a folder with these signs has a project of some kind in it.
#[must_use]
pub fn is_code(signs: &Signs) -> bool {
    kind_of(signs).is_some() || signs.has_any(&SOLUTIONS)
}

/// The kind of what has these signs in its folder.
#[must_use]
pub fn kind_of(signs: &Signs) -> Option<&'static str> {
    let first = KINDS.iter().find(|(_, each)| signs.has_any(each));
    first.map(|(kind, _)| *kind)
}

/// What a project is made with, from the kinds of the folders in it and how deep they are: that of the outermost one, and the
/// one that most of the others have.
#[must_use]
pub fn main_kinds(mut each: Vec<(&'static str, usize)>) -> Vec<&'static str> {
    let order = |kind: &str| KINDS.iter().position(|(other, _)| *other == kind);
    each.sort_by_key(|(kind, depth)| (*depth, order(kind)));
    let Some((&(first, outermost), others)) = each.split_first() else {
        return Vec::new();
    };
    if ENGINES.contains(&first) {
        return vec![first];
    }
    let mut groups: Vec<(&str, usize)> = Vec::new();
    for &(kind, depth) in others {
        if kind == first || depth > outermost + NEAR {
            continue;
        }
        match groups.iter_mut().find(|(other, _)| *other == kind) {
            Some((_, count)) => *count += 1,
            None => groups.push((kind, 1)),
        }
    }
    // Of as many, the first stays first.
    groups.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let second = groups.first().map(|(kind, _)| *kind);
    [first].into_iter().chain(second).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_project_is_made_with_what_is_outermost_and_with_what_most_others_are() {
        assert_eq!(main_kinds(Vec::new()), Vec::<&str>::new());
        assert_eq!(main_kinds(vec![("Node", 1), ("Rust", 1)]), ["Rust", "Node"]);
        assert_eq!(
            main_kinds(vec![("Python", 2), ("Node", 3), ("Node", 3), ("Go", 1), ("Python", 9)]),
            ["Go", "Node"]
        );
        assert_eq!(main_kinds(vec![("Java", 3), ("Dart", 1), ("Swift", 3)]), ["Dart"]);
        assert_eq!(main_kinds(vec![("Rust", 1), ("Elm", 9)]), ["Rust"]);
    }
}
