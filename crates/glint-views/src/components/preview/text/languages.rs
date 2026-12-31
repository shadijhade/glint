//! The languages text can be highlighted as, and the files written in them.

use glint_model::entries::FileEntry;

/// A language the editor has a grammar for.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Language {
    /// What people call it.
    pub(super) name: &'static str,
    /// What the grammars the editor carries call it, in full: their shorter names aren't all unique.
    pub(super) grammar: &'static str,
    /// The extensions of its files, set apart by spaces, in lower case.
    extensions: &'static str,
    /// The whole names of those that are known by them, set apart and written the same way.
    names: &'static str,
}

impl Language {
    const fn new(name: &'static str, extensions: &'static str) -> Self {
        Self {
            name,
            grammar: name,
            extensions,
            names: "",
        }
    }

    /// With a grammar that has another name.
    const fn by(self, grammar: &'static str) -> Self {
        Self { grammar, ..self }
    }

    /// With files that are known by their whole names.
    const fn named(self, names: &'static str) -> Self {
        Self { names, ..self }
    }

    /// The language `entry` is written in, as its name tells. None for plain text.
    pub(super) fn of(entry: &FileEntry) -> Option<&'static Self> {
        let find = |words: fn(&Self) -> &'static str, word: &str| {
            let has = |language: &&Self| words(language).split_ascii_whitespace().any(|one| one == word);
            LANGUAGES.iter().find(has)
        };
        find(|language| language.names, &entry.lower).or_else(|| find(|language| language.extensions, entry.ext()))
    }
}

/// The languages to choose from, by name.
pub(super) const LANGUAGES: &[Language] = &[
    Language::new("Ada", "adb ads"),
    Language::new("AppleScript", "applescript"),
    Language::new("AsciiDoc", "adoc asciidoc").by("AsciiDoc (Asciidoctor)"),
    Language::new("Assembly", "asm nasm").by("Assembly (x86_64)"),
    Language::new("AWK", "awk"),
    Language::new("Batch", "bat cmd").by("Batch File"),
    Language::new("BibTeX", "bib"),
    Language::new("C", "c h"),
    Language::new("C#", "cs csx"),
    Language::new("C++", "cc cpp cxx hh hpp hxx"),
    Language::new("Clojure", "clj cljc cljs edn"),
    Language::new("CMake", "cmake").named("cmakelists.txt"),
    Language::new("CoffeeScript", "coffee"),
    Language::new("Crystal", "cr"),
    Language::new("CSS", "css"),
    Language::new("D", "d"),
    Language::new("Dart", "dart"),
    Language::new("Diff", "diff patch"),
    Language::new("Dockerfile", "dockerfile").named("containerfile dockerfile"),
    Language::new("DotENV", "env").named(".env .env.example .env.local"),
    Language::new("Elixir", "ex exs"),
    Language::new("Elm", "elm"),
    Language::new("Erlang", "erl hrl"),
    Language::new("F#", "fs fsi fsx"),
    Language::new("Fish", "fish"),
    Language::new("Fortran", "f03 f08 f90 f95").by("Fortran (Modern)"),
    Language::new("Git Attributes", "gitattributes").named(".gitattributes"),
    Language::new("Git Config", "gitconfig").named(".gitconfig .gitmodules"),
    Language::new("Git Ignore", "gitignore").named(".dockerignore .gitignore .npmignore"),
    Language::new("GLSL", "frag geom glsl vert"),
    Language::new("Go", "go"),
    Language::new("GraphQL", "gql graphql"),
    // Not `dot`, which is a template of Word's.
    Language::new("Graphviz", "gv").by("Graphviz (DOT)"),
    Language::new("Groovy", "gradle groovy"),
    Language::new("Haskell", "hs"),
    Language::new("HTML", "aspx cshtml htm html razor xhtml"),
    Language::new("INI", "cfg conf desktop editorconfig inf ini reg").named(".editorconfig"),
    Language::new("Java", "java"),
    Language::new("JavaScript", "cjs js mjs"),
    Language::new("Jinja", "j2 jinja jinja2").by("Jinja2"),
    Language::new("JSON", "geojson har ipynb json json5 jsonc jsonl ndjson webmanifest")
        .named("composer.lock flake.lock"),
    Language::new("JSX", "jsx").by("TypeScriptReact"),
    Language::new("Julia", "jl"),
    Language::new("Kotlin", "kt kts"),
    Language::new("LaTeX", "cls sty tex"),
    Language::new("Less", "less"),
    Language::new("Lisp", "el lisp scm"),
    Language::new("LLVM", "ll"),
    Language::new("Log", "log").by("log"),
    Language::new("Lua", "lua"),
    Language::new("Makefile", "mak make makefile mk").named("gnumakefile makefile"),
    Language::new("Markdown", "markdown md mdown mkd mkdn"),
    Language::new("MATLAB", ""),
    Language::new("nginx", "").named("nginx.conf"),
    Language::new("Nim", "nim"),
    Language::new("Nix", "nix"),
    Language::new("NSIS", "nsh nsi"),
    Language::new("Objective-C", "m"),
    Language::new("Objective-C++", "mm"),
    Language::new("OCaml", "ml mli"),
    Language::new("Org mode", "org").by("orgmode"),
    Language::new("Pascal", "dpr lpr pas"),
    Language::new("Perl", "pl pm"),
    Language::new("PHP", "php phtml"),
    Language::new("Properties", "properties").by("Java Properties"),
    Language::new("Protocol Buffers", "proto").by("Protocol Buffer"),
    Language::new("Python", "py pyi pyw"),
    Language::new("R", "r"),
    Language::new("reStructuredText", "rst"),
    Language::new("Ruby", "gemspec rake rb").named("gemfile rakefile"),
    Language::new("Rust", "rs"),
    Language::new("Sass", "sass"),
    Language::new("Scala", "sbt scala"),
    Language::new("SCSS", "scss"),
    Language::new("Shell", "bash sh zsh").by("Bourne Again Shell (bash)"),
    Language::new("SQL", "ddl dml sql"),
    Language::new("Stylus", "styl"),
    Language::new("Svelte", "svelte"),
    Language::new("Swift", "swift"),
    Language::new("SystemVerilog", "sv svh"),
    Language::new("Tcl", "tcl"),
    Language::new("Terraform", "hcl tf tfvars"),
    Language::new("TOML", "toml").named("cargo.lock poetry.lock uv.lock"),
    Language::new("TSX", "tsx").by("TypeScriptReact"),
    Language::new("TypeScript", "cts mts ts"),
    Language::new("Verilog", "v vh"),
    Language::new("Vim script", "vim").by("VimL").named(".vimrc"),
    Language::new("Vue", "vue").by("Vue Component"),
    Language::new("WGSL", "wgsl"),
    Language::new(
        "XML",
        "config csproj fsproj manifest nuspec plist props resx rss slnx svg targets vbproj vcxproj xaml xml xsd xsl xslt",
    ),
    Language::new("YAML", "yaml yml"),
    Language::new("Zig", "zig"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::{HighlightTheme, grammar_name, highlight_code};
    use crate::testing::entry_of;
    use crate::theme;
    use glint_model::style::{Color, Style, SyntaxColors};
    use std::collections::HashSet;

    #[test]
    fn a_file_is_in_the_language_its_name_tells() {
        let files = [
            ("main.rs", Some("Rust")),
            ("MAIN.RS", Some("Rust")),
            ("program.cs", Some("C#")),
            ("run.SH", Some("Shell")),
            ("app.log", Some("Log")),
            ("data.2024.xml", Some("XML")),
            // Known by their whole names, whatever comes after a dot in them.
            ("Dockerfile", Some("Dockerfile")),
            (".env", Some("DotENV")),
            (".gitignore", Some("Git Ignore")),
            ("Cargo.lock", Some("TOML")),
            ("CMakeLists.txt", Some("CMake")),
            ("yarn.lock", None),
            ("notes.txt", None),
            ("LICENSE", None),
            ("letter.dot", None),
            ("what.zzqq", None),
        ];
        for (file, name) in files {
            let language = Language::of(&entry_of(&format!("C:\\src\\{file}")));
            assert_eq!(language.map(|language| language.name), name, "{file}");
        }
    }

    #[test]
    fn the_languages_are_by_name_and_no_file_is_in_two_of_them() {
        let names: Vec<_> = LANGUAGES.iter().map(|language| language.name.to_lowercase()).collect();
        assert!(names.is_sorted_by(|one, next| one < next), "{names:?}");
        for words in [|one: &Language| one.extensions, |one: &Language| one.names] {
            let mut seen = HashSet::new();
            for word in LANGUAGES.iter().flat_map(|one| words(one).split_ascii_whitespace()) {
                assert!(seen.insert(word), "{word} is there twice");
                assert_eq!(word, word.to_lowercase(), "names are compared in lower case");
            }
        }
    }

    /// Grammars go by several names, and a shorter one can lead to another's.
    #[test]
    fn the_editor_has_the_grammar_of_every_language() {
        for language in LANGUAGES {
            let name = language.grammar;
            assert_eq!(grammar_name(name), Some(name), "{}", language.name);
        }
        assert_eq!(grammar_name(super::super::grammar(None)), None);
    }

    /// The colors are those of the vendored kit, whose own tests never run here.
    #[test]
    fn what_a_diff_adds_and_takes_away_is_told_by_its_color() {
        let code = "@@ -1,2 +1,2 @@\n same\n-old\n+new\n";
        for theme in [HighlightTheme::default_light(), HighlightTheme::default_dark()] {
            let styles = highlight_code("diff", code, theme.as_ref());
            let color_of = |text: &str| {
                let at = code.find(text).expect("it is in there");
                let (_, style) = styles
                    .iter()
                    .find(|(range, _)| range.contains(&at))
                    .expect("all of it has a style");
                style.color
            };
            let [same, old, new] = ["same", "old", "new"].map(color_of);
            assert!(
                same.is_none() && old.is_some() && new.is_some() && old != new,
                "{styles:?}"
            );
            assert_eq!(
                [color_of("-old"), color_of("+new")],
                [old, new],
                "the signs are as their lines"
            );
        }
    }

    /// A theme that has a color for each says all that a grammar tells apart.
    #[test]
    fn a_theme_colors_macros_keys_and_the_lines_of_a_diff() {
        let color = |text: &str| Color::parse(text).expect("a color");
        let (attr, macros) = (color("#d6acff"), color("#a4ffff"));
        let (add, change, gone) = (color("#69ff94"), color("#ffffa5"), color("#ff6e6e"));
        let mut style = Style::default();
        style.palette_mut(true).syntax = Some(SyntaxColors {
            attr: Some(attr),
            macro_name: Some(macros),
            diff_add: Some(add),
            diff_mod: Some(change),
            diff_del: Some(gone),
            ..SyntaxColors::default()
        });
        let dress = theme::dress_with(true, &style);
        let code = &dress.of(theme::Region::Sheet).code;
        for (language, text, word, wanted) in [
            ("json", "{\"name\": \"glint\"}\n", "name", attr),
            ("yaml", "name: glint\n", "name", attr),
            ("toml", "name = \"glint\"\n", "name", attr),
            ("html", "<a href=\"x\">glint</a>\n", "href", attr),
            ("rust", "fn main() { println!(\"glint\"); }\n", "println", macros),
            ("diff", "@@ -1 +1 @@\n-old\n+new\n", "new", add),
            ("diff", "@@ -1 +1 @@\n-old\n+new\n", "old", gone),
            ("diff", "*** a\n--- b\n! other\n", "other", change),
        ] {
            let at = text.find(word).expect("it is in there");
            let styles = highlight_code(language, text, code.as_ref());
            let style = styles.iter().find(|(range, _)| range.contains(&at));
            let shown = style.and_then(|(_, style)| style.color).map(theme::as_color);
            assert_eq!(shown, Some(wanted), "{word} in {language}");
        }
        let plain = highlight_code(
            "json",
            "{\"name\": \"glint\"}\n",
            HighlightTheme::default_dark().as_ref(),
        );
        let of = |at: usize| {
            plain
                .iter()
                .find(|(range, _)| range.contains(&at))
                .map(|(_, style)| style.color)
        };
        assert_eq!(of(3), of(11), "in Glint's own colors a key is a text as any other");
    }
}
