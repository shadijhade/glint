use super::*;
use crate::custom::Problem as OfACommand;
use crate::custom::{CustomCommand, Kinds, LONGEST_LINE, Repeat, Scope, Target, runs};
use crate::i18n::{Language, speaking};
use std::path::Path;

/// A manifest with `commands`, the inside of its list.
fn manifest(commands: &str) -> String {
    format!(r#"{{"commands": [{commands}]}}"#)
}

fn plugin(commands: &str) -> Plugin {
    Plugin::read("picture-tools", &manifest(commands)).unwrap_or_else(|fault| panic!("{commands}: {fault:?}"))
}

fn fault(commands: &str) -> Fault {
    Plugin::read("picture-tools", &manifest(commands)).expect_err(commands)
}

/// What is wrong with the one command `command`, as it is with one of the person's own.
fn problem(command: &str) -> OfACommand {
    match fault(command) {
        Fault::In {
            part: Part::Command,
            number: 1,
            problem: Problem::Command(problem),
        } => problem,
        other => panic!("{command}: {other:?}"),
    }
}

fn labels(plugin: &Plugin) -> Vec<&str> {
    plugin.commands.iter().map(|of| of.command.label.as_str()).collect()
}

#[test]
fn a_manifest_is_read_as_the_docs_have_it() {
    let text = r#"{
        "name": "Picture  tools",
        "commands": [{
            "label": "Resize to half",
            "types": ["png", ".JPG", "*.jpeg"],
            "run": "powershell.exe -NoProfile -File {plugin}/half.ps1 {paths}",
            "repeat": "once",
            "icon": "wrench"
        }, {
            "label": "Open a prompt here",
            "scope": "folders",
            "run": "cmd.exe /K cd {folder}"
        }]
    }"#;
    // As Windows' Notepad saves it, with a mark before the text.
    let read = Plugin::read("picture-tools", &format!("\u{FEFF}{text}")).expect("a manifest without a fault");
    assert_eq!(
        (read.id.as_str(), read.name.as_str()),
        ("picture-tools", "Picture tools")
    );
    assert_eq!(labels(&read), ["Resize to half", "Open a prompt here"]);
    let resize = read.command("Resize to half").expect("it was read");
    assert_eq!(resize.types, ["png", "jpg", "jpeg"]);
    assert_eq!(
        resize.command,
        CustomCommand {
            id: "Resize to half".into(),
            label: "Resize to half".into(),
            program: "powershell.exe".into(),
            args: ["-NoProfile", "-File", "{plugin}/half.ps1", "{paths}"]
                .map(Into::into)
                .into(),
            scope: Scope::Items,
            kinds: Kinds::Files,
            icon: Some("wrench".into()),
            repeat: Repeat::Once,
            enabled: true,
        }
    );
    assert_eq!(read.commands[1].command.scope, Scope::Folders);
    assert!(
        read.command("resize to half").is_none(),
        "a command goes by its exact label"
    );
}

/// The plugin people start from, which docs/plugins.md shows whole.
#[test]
fn the_example_in_the_docs_is_a_plugin() {
    let example = include_str!("../../../../docs/plugins/picture-tools/plugin.json");
    let read = Plugin::read("picture-tools", example).expect("a manifest without a fault");
    assert_eq!(
        (read.name.as_str(), labels(&read)),
        ("Picture tools", vec!["Resize to half"])
    );
    let page = include_str!("../../../../docs/plugins.md");
    assert!(page.contains(example.trim_end()), "the page shows another one");
}

#[test]
fn a_plugin_that_says_no_name_is_called_as_its_folder_is() {
    for name in ["", r#""name": null,"#, r#""name": "  ","#] {
        let text = format!(r#"{{{name} "commands": [{{"label": "A", "run": "a.exe"}}]}}"#);
        assert_eq!(
            Plugin::read("tools", &text).map(|plugin| plugin.name),
            Ok("tools".into())
        );
    }
}

#[test]
fn keys_of_a_later_version_are_left_alone() {
    let text = r#"{"themes": [{"dark": true}], "commands": [{"label": "A", "run": "a.exe", "column": 1}]}"#;
    let read = Plugin::read("a", text).expect("a plugin");
    assert_eq!((read.commands.len(), read.adds_nothing()), (1, false));
    // One that has nothing for this version is no broken plugin.
    let later = Plugin::read("a", r#"{"themes": [{"dark": true}]}"#).expect("a plugin");
    assert!(later.adds_nothing());
}

#[test]
fn what_a_plugin_adds_is_listed_with_its_names() {
    let text = r#"{
        "main": "main.ts",
        "search": [{"label": "S", "call": "a"}],
        "marks": [{"call": "a"}, {"call": "b"}],
        "columns": [{"label": "Col", "call": "a"}],
        "places": [{"label": "P", "call": "a"}],
        "previews": [{"label": "V", "call": "a", "types": ["pdf"]}],
        "commands": [{"label": "C", "call": "a"}, {"label": "D", "call": "b"}]
    }"#;
    let read = Plugin::read("a", text).expect("a plugin");
    let labels: Vec<_> = read.adds().map(Added::label).collect();
    assert_eq!(
        labels,
        [Some("C"), Some("D"), Some("V"), Some("P"), Some("Col"), None, Some("S")]
    );
}

#[test]
fn what_is_wrong_in_the_json_is_said_with_its_place() {
    let said = |text: &str| match Plugin::read("a", text) {
        Err(Fault::Json(said)) => said,
        other => panic!("{text}: {other:?}"),
    };
    assert_eq!(said("{\n  \"name\": \"A\",\n}"), "trailing comma at line 3 column 1");
    assert_eq!(
        said(r#"{"commands": [{"run": "a.exe"}]}"#),
        "missing field `label` at line 1 column 30"
    );
    let scope = said(r#"{"commands": [{"label": "A", "run": "a.exe", "scope": "files"}]}"#);
    assert!(
        scope.starts_with("unknown variant `files`, expected one of `items`"),
        "{scope}"
    );
}

#[test]
fn a_command_that_cannot_be_kept_is_named_by_its_place() {
    let two = r#"{"label": "Convert", "run": "a.exe"}, {"label": " CONVERT", "run": "b.exe"}"#;
    assert_eq!(
        fault(two),
        Fault::In {
            part: Part::Command,
            number: 2,
            problem: Problem::Command(OfACommand::DuplicateLabel)
        }
    );
    assert_eq!(problem(r#"{"label": " ", "run": "a.exe"}"#), OfACommand::EmptyLabel);
    assert_eq!(problem(r#"{"label": "A", "run": ""}"#), OfACommand::EmptyProgram);
    assert_eq!(
        problem(r#"{"label": "A", "run": "a.exe {plugins}"}"#),
        OfACommand::UnknownToken("plugins".into())
    );
    assert_eq!(
        problem(r#"{"label": "A", "run": "{plugins}/a.exe"}"#),
        OfACommand::UnknownToken("plugins".into())
    );
    assert_eq!(
        problem(r#"{"label": "A", "run": "{path} {plugin}"}"#),
        OfACommand::ProgramHasToken("path".into())
    );
    let many = iter::repeat_n(r#"{"label": "A", "run": "a.exe"}"#, MOST_COMMANDS + 1);
    assert_eq!(
        fault(&many.collect::<Vec<_>>().join(",")),
        Fault::TooMany(Part::Command)
    );
}

/// The person is asked to allow the line as it is drawn.
#[test]
fn a_line_that_would_draw_as_another_is_refused() {
    for (written, hidden) in [
        ("\\u202E", '\u{202E}'),
        ("\\u2066", '\u{2066}'),
        ("\\u200F", '\u{200F}'),
        ("\\n", '\n'),
        ("\\u2028", '\u{2028}'),
        ("\\u0000", '\0'),
        // Drawn as nothing at all, some of them written as two units.
        ("\\u200B", '\u{200B}'),
        ("\\u00AD", '\u{AD}'),
        ("\\u034F", '\u{34F}'),
        ("\\uFEFF", '\u{FEFF}'),
        ("\\uFE0F", '\u{FE0F}'),
        ("\\uDB40\\uDC41", '\u{E0041}'),
        // No characters.
        ("\\uFFFF", '\u{FFFF}'),
        ("\\u1CBB", '\u{1CBB}'),
        // Drawn as a space, and no space for whoever parts the line.
        ("\\u00A0", '\u{A0}'),
        ("\\u3000", '\u{3000}'),
        ("\\u3164", '\u{3164}'),
        ("\\u2800", '\u{2800}'),
    ] {
        assert_eq!(
            problem(&format!(r#"{{"label": "A", "run": "a.exe {written} b"}}"#)),
            OfACommand::HiddenCharacter(hidden)
        );
    }
    assert_eq!(
        plugin(r#"{"label": "A", "run": "a.exe\tb.png größe.png 大小.png हिंदी.png gro\u0308ße.png 𞤀.png 🖼.png"}"#)
            .commands[0]
            .command
            .args,
        [
            "b.png",
            "größe.png",
            "大小.png",
            "हिंदी.png",
            "gro\u{308}ße.png",
            "𞤀.png",
            "🖼.png"
        ],
        "letters, marks and pictures"
    );
}

/// What comes after a gap as wide as the question would be on another row of it, out of sight.
#[test]
fn a_wide_gap_in_a_line_is_refused() {
    let command = |gap: &str| format!(r#"{{"label": "A", "run": "cmd.exe /C a.cmd{gap}& b.cmd"}}"#);
    let widest = plugin(&command(&" ".repeat(8)));
    assert_eq!(widest.commands[0].command.args, ["/C", "a.cmd        & b.cmd"]);
    for gap in [" ".repeat(9), "\\t".repeat(9), " \\t".repeat(5)] {
        assert_eq!(problem(&command(&gap)), OfACommand::WideGap, "{gap:?}");
    }
}

/// Nobody would be asked again once such a file has changed.
#[test]
fn a_line_that_leads_to_what_is_not_checked_is_refused() {
    let command = |run: &str| format!(r#"{{"label": "A", "run": "{run}"}}"#);
    for (run, path) in [
        ("{plugin}/readme.txt:tool.exe {path}", "{plugin}/readme.txt:tool.exe"),
        ("{plugin}:tool.exe", "{plugin}:tool.exe"),
        (
            r#"\"{plugin}/my notes.txt:tool.exe\" {path}"#,
            "{plugin}/my notes.txt:tool.exe",
        ),
        ("a.exe --with={plugin}/lib/../.git/a.dll", "{plugin}/lib/../.git/a.dll"),
        (r"{plugin}\\.GIT. \\a.exe", r"{plugin}\.GIT."),
        ("{plugin}/git~1/a.exe", "{plugin}/git~1/a.exe"),
        (
            r#"cmd.exe /C echo a:b & \"{plugin}\\.g^it\\a.cmd\" {path}"#,
            r"{plugin}\.git\a.cmd",
        ),
    ] {
        assert_eq!(problem(&command(run)), OfACommand::Unread(path.into()), "{run}");
    }
    for run in [
        "{plugin}/a.exe C:/b.txt https://example.com",
        "{plugin}/.github/a.exe {plugin}/git/~1 .git",
        "docker.exe run --rm -v {plugin}:/plugin -v {folder}:/work python:3 python /plugin/tag.py",
        r"cmd.exe /C {plugin}\\a.cmd D:\\b",
    ] {
        assert_eq!(plugin(&command(run)).commands.len(), 1, "{run}");
    }
}

/// A quote inside a word is gone from the line that is drawn. Here it hides the switch after which Command Prompt
/// keeps names whole.
#[test]
fn a_line_runs_as_it_is_drawn() {
    for run in [
        r#"cmd.exe /\"\"Cecho {path}"#,
        r#"C:/Windows/\"cmd\".exe /Cecho {path}"#,
    ] {
        let read = plugin(&format!(r#"{{"label": "A", "run": "{run}"}}"#));
        let command = &read.commands[0].command;
        assert_eq!(command.args, ["/C", "echo {path}"], "{run}");
        assert!(command.command_line().ends_with("cmd.exe /C echo {path}"), "{run}");
    }
}

#[test]
fn a_line_has_an_end_and_so_has_what_is_wrong_with_it() {
    let line = |length: usize| format!(r#"{{"label": "A", "run": "a.exe {}"}}"#, "ב".repeat(length - 6));
    assert_eq!(plugin(&line(LONGEST_LINE)).commands.len(), 1);
    assert_eq!(problem(&line(LONGEST_LINE + 1)), OfACommand::LongLine);
    let long = "x".repeat(10_000);
    let OfACommand::NotAnExtension(said) =
        problem(&format!(r#"{{"label": "A", "run": "a.exe", "types": ["{long}."]}}"#))
    else {
        panic!("it is no extension")
    };
    assert_eq!(said.chars().count(), LONGEST_LABEL);
    let Fault::Json(said) = fault(&format!(r#"{{"label": "A", "run": "a.exe", "scope": "{long}"}}"#)) else {
        panic!("it is no scope")
    };
    assert_eq!(said.chars().count(), LONGEST_FAULT);
    assert!(said.contains(" at line 1 column "), "{said}");
}

#[test]
fn a_type_is_what_comes_after_the_last_dot_of_a_name() {
    for written in ["", ".", "*", "*.*", "tar.gz", "png, jpg", "png;jpg", "a/b"] {
        assert_eq!(
            problem(&format!(r#"{{"label": "A", "run": "a.exe", "types": ["{written}"]}}"#)),
            OfACommand::NotAnExtension(written.into())
        );
    }
    let read = plugin(r#"{"label": "A", "run": "a.exe", "types": [" .ÄÖ ", "7Z", "c++"]}"#);
    assert_eq!(read.commands[0].types, ["äö", "7z", "c++"]);
}

/// Whatever the folder is called, it stays inside the argument or the program it was written in.
#[test]
fn a_plugins_folder_is_filled_in_in_its_program_and_its_arguments() {
    let read = plugin(
        r#"{"label": "Own", "run": "{plugin}/tool.exe --in {plugin}/a.txt {path}"},
           {"label": "Prompt", "run": "cmd.exe /C \"{plugin}\\run.cmd\" {name}"},
           {"label": "Terminal", "run": "wt.exe -d {plugin}"}"#,
    );
    let folder = Path::new(r"C:\my {path}; plugins\R&D");
    let target = [Target {
        path: r"D:\a b.txt".into(),
        is_folder: false,
    }];
    let run = |label: &str| {
        let command = &read.command(label).expect("it was read").command;
        let mut runs = runs(command, &target, Some(folder)).expect("few enough runs");
        assert_eq!(runs.len(), 1, "{label}");
        (command.program_in(Some(folder)), runs.remove(0))
    };
    let (program, own) = run("Own");
    assert_eq!(program, r"C:\my {path}; plugins\R&D/tool.exe");
    assert_eq!(own.args, ["--in", r"C:\my {path}; plugins\R&D/a.txt", r"D:\a b.txt"]);
    let (program, prompt) = run("Prompt");
    assert_eq!(program, "cmd.exe");
    // Command Prompt takes the outer quotes off a line that starts with one.
    assert_eq!(prompt.prompt_line, r#"""C:\my {path}; plugins\R&D\run.cmd" "a b.txt"""#);
    let (_, terminal) = run("Terminal");
    assert_eq!(terminal.args, ["-d", r"C:\my {path}\; plugins\R&D"]);
}

/// A command of the person's own has no plugin: the word in braces is what it was before there were any.
#[test]
fn a_persons_own_command_has_no_plugin_to_fill_in() {
    assert_eq!(
        custom::read_command_line("a.exe {plugin}"),
        Err(OfACommand::UnknownToken("plugin".into()))
    );
    let by_hand = CustomCommand {
        program: "{plugin}.exe".into(),
        args: vec!["{plugin}".into()],
        ..CustomCommand::default()
    };
    let target = [Target {
        path: r"D:\a.txt".into(),
        is_folder: false,
    }];
    let runs = runs(&by_hand, &target, None).expect("few enough runs");
    assert_eq!(runs[0].args, ["{plugin}"]);
    assert_eq!(by_hand.program_in(None), "{plugin}.exe");
}

/// What is wrong with the one entry `part` of `may` or of the commands of a plugin that has code.
fn wrong(parts: &str) -> (Part, Problem) {
    match Plugin::read("a", &format!(r#"{{"main": "main.ts", {parts}}}"#)) {
        Err(Fault::In {
            part,
            number: 1,
            problem,
        }) => (part, problem),
        other => panic!("{parts}: {other:?}"),
    }
}

fn version(text: &str) -> Version {
    Version::read(text).expect(text)
}

#[test]
fn a_plugin_says_what_it_is() {
    let text = r#"{
        "$schema": "https://example.com/plugin.schema.json",
        "name": "PDF Desk",
        "version": "1.4.0",
        "description": " Put the pages of a PDF  in order ",
        "author": "Somebody",
        "license": "MIT",
        "glint": "0.27",
        "categories": ["documents", "of a later version", "order"],
        "main": "src/main.ts",
        "may": [{"read": "chosen", "why": "To show the pages"}, {"write": "beside", "why": "To save the new PDF"}],
        "commands": [{"label": "Arrange pages", "types": ["pdf"], "call": "arrange", "icon": "file"}]
    }"#;
    let read = Plugin::read_by(version("0.27.0"), "pdf-desk", text).expect("a plugin");
    assert_eq!(
        read.about,
        About {
            version: Version::read("1.4.0"),
            description: Some("Put the pages of a PDF in order".into()),
            author: Some("Somebody".into()),
            license: Some("MIT".into()),
            categories: vec![Category::Documents, Category::Order],
        }
    );
    assert_eq!(read.main.as_deref(), Some("src/main.ts"));
    assert_eq!(
        read.may.iter().map(|it| it.reason.as_str()).collect::<Vec<_>>(),
        ["To show the pages", "To save the new PDF"]
    );
    let arrange = &read.commands[0];
    assert_eq!(
        (arrange.call.as_deref(), arrange.types.as_slice()),
        (Some("arrange"), &["pdf".to_owned()][..])
    );
    assert_eq!(arrange.command.scope, Scope::Items, "it is for files");
    assert!(!read.starts_programs(), "its code starts none");
}

/// Of what a later version can have, this one says that it is for a later version, and not that it is wrong.
#[test]
fn a_plugin_for_a_later_glint_says_so_before_anything_else() {
    let text = r#"{"glint": "0.29", "main": "a.wasm", "commands": [{"label": "A", "scope": "everywhere"}]}"#;
    let read = |glint| Plugin::read_by(version(glint), "a", text);
    assert_eq!(read("0.28.3"), Err(Fault::NeedsGlint(version("0.29.0"))));
    assert!(
        matches!(read("0.29.0"), Err(Fault::Json(_))),
        "for this one it is wrong"
    );
    for (key, written) in [("glint", "soon"), ("version", "1.0"), ("version", "1.0.0-beta")] {
        assert_eq!(
            Plugin::read("a", &format!(r#"{{"{key}": "{written}"}}"#)),
            Err(Fault::NotAVersion {
                key,
                written: written.into()
            })
        );
    }
}

#[test]
fn code_is_a_file_in_the_plugins_own_folder() {
    let main = |main: &str| Plugin::read("a", &format!(r#"{{"main": "{main}"}}"#)).map(|plugin| plugin.main);
    for file in ["main.ts", "main.js", "src/start.mjs", "größe.ts"] {
        assert_eq!(main(file), Ok(Some(file.into())));
    }
    for elsewhere in [
        "",
        ".ts",
        "main",
        "main.exe",
        "main.TS",
        "../main.ts",
        "a/../../main.ts",
        "/main.ts",
        "C:/main.ts",
        "a//main.ts",
        ".git/main.ts",
        "nul.ts",
        "a:b.ts",
        "https://example.com/main.ts",
    ] {
        assert_eq!(main(elsewhere), Err(Fault::NotCode(elsewhere.into())), "{elsewhere}");
    }
    assert_eq!(main("a\\u202Est.ts"), Err(Fault::NotCode("a\u{202E}st.ts".into())));
    // In JSON, a backslash is two.
    let up = r"a\\..\\..\\main.ts";
    assert_eq!(main(up), Err(Fault::NotCode(up.replace(r"\\", r"\"))));
}

#[test]
fn a_command_runs_a_line_or_calls_the_code() {
    let command = |inside: &str| wrong(&format!(r#""commands": [{{"label": "A"{inside}}}]"#));
    let of_a_command = |problem| (Part::Command, problem);
    assert_eq!(command(""), of_a_command(Problem::NotOneWay));
    assert_eq!(
        command(r#", "run": "a.exe", "call": "a""#),
        of_a_command(Problem::NotOneWay)
    );
    for no_name in ["", "a b", "a.b", "a-b", "1a", "ä", "a()"] {
        assert_eq!(
            command(&format!(r#", "call": "{no_name}""#)),
            of_a_command(Problem::NotAFunction(no_name.into()))
        );
    }
    let without_code = Plugin::read("a", r#"{"commands": [{"label": "A", "call": "a"}]}"#);
    assert_eq!(
        without_code,
        Err(Fault::In {
            part: Part::Command,
            number: 1,
            problem: Problem::NoCode
        })
    );
    let both = r#"{"main": "a.js", "commands": [{"label": "A", "call": "a_1"}, {"label": "B", "run": "b.exe"}]}"#;
    let both = Plugin::read("a", both).expect("a plugin");
    assert!(both.starts_programs(), "by its second command");
}

#[test]
fn what_a_plugin_may_do_is_read_with_the_place_of_what_is_wrong() {
    assert_eq!(
        wrong(r#""may": [{"read": "chosen"}]"#),
        (Part::Permission, Problem::NoReason)
    );
    let git = Plugin::read(
        "a",
        r#"{"main": "a.js", "may": [{"run": ["git"], "why": "To read the log"}]}"#,
    );
    assert!(git.expect("a plugin").starts_programs());
    let many = vec![r#"{"plan": true, "why": "a"}"#; MOST_PERMISSIONS + 1].join(",");
    assert_eq!(
        Plugin::read("a", &format!(r#"{{"may": [{many}]}}"#)),
        Err(Fault::TooMany(Part::Permission))
    );
}

#[test]
fn a_plugin_speaks_the_languages_it_has_words_for() {
    let read = Plugin::read(
        "a",
        r#"{"words": {
            "de": {"Shrink": "Verkleinern", "Turn": "Dre\u202Ehen", "Cut": " "},
            "pt": {"Shrink": "Reduzir"},
            "ar": {"Shrink": "PDF أصغر من 10 MB", "Turn": "تدوير"}
        }}"#,
    )
    .expect("a plugin");
    let say = |language, text| speaking(language, || read.say(text).to_owned());
    assert_eq!(say(Language::En, "Shrink"), "Shrink");
    assert_eq!(say(Language::De, "Shrink"), "Verkleinern");
    assert_eq!(say(Language::PtBr, "Shrink"), "Reduzir");
    assert_eq!(say(Language::Pl, "Shrink"), "Shrink");
    for not_said in ["Turn", "Cut", "Another"] {
        assert_eq!(say(Language::De, not_said), not_said);
    }
    let speaks = [Language::En, Language::De, Language::PtBr, Language::Pl]
        .map(|language| speaking(language, || read.is_translated()));
    assert_eq!(speaks, [true, true, true, false]);
    assert_eq!(
        say(Language::Ar, "Shrink"),
        "\u{200F}PDF أصغر من \u{202A}10 MB\u{202C}",
        "it is read from the right"
    );
    assert_eq!(say(Language::Ar, "Turn"), "تدوير");
}

/// The marketplace reads manifests with a reader of its own, in JavaScript: glint-plugins, `tools/lib/manifest.mjs`. Both
/// are tried on the same cases, and nothing that it takes may be refused here.
#[test]
fn what_the_marketplace_takes_runs_here() {
    #[derive(Deserialize)]
    struct Cases {
        base: serde_json::Map<String, serde_json::Value>,
        cases: Vec<Case>,
    }
    #[derive(Deserialize)]
    struct Case {
        name: String,
        glint: bool,
        market: bool,
        set: serde_json::Map<String, serde_json::Value>,
    }
    let text = include_str!("../../../glint-core/plugin-sdk/test/manifests.json");
    let Cases { base, cases } = serde_json::from_str(text).expect("the cases are JSON");
    for Case {
        name,
        glint,
        market,
        set,
    } in cases
    {
        assert!(glint || !market, "{name}: the marketplace takes it, and Glint doesn't");
        let mut manifest = base.clone();
        manifest.extend(set);
        manifest.retain(|_, value| !value.is_null());
        let read = Plugin::read("data-peek", &serde_json::Value::Object(manifest).to_string());
        assert_eq!(read.is_ok(), glint, "{name}: {read:?}");
    }
}

#[test]
fn a_program_of_its_own_is_an_exe_in_the_plugins_folder_with_a_signature() {
    let read = |native: &str| {
        let manifest = format!(r#"{{"native": {native}, "commands": [{{"label": "Go", "call": "go"}}]}}"#);
        Plugin::read("a", &manifest)
    };
    let plugin = read(r#"{"exe": "Studio.EXE", "sig": " RWQ= "}"#).expect("a plugin");
    let native = Native {
        exe: "Studio.EXE".into(),
        sig: "RWQ=".into(),
    };
    assert_eq!(plugin.native, Some(native));
    // Its commands call it, and nothing has to be downloaded to run it.
    assert!(plugin.has_code() && !plugin.needs_engine() && plugin.main.is_none());
    for elsewhere in [
        "",
        ".exe",
        "studio",
        "studio.dll",
        "studio.exe ",
        "../studio.exe",
        "bin/studio.exe",
        "C:/studio.exe",
        "nul.exe",
        "st\u{202e}udio.exe",
    ] {
        let read = read(&format!(r#"{{"exe": "{elsewhere}", "sig": "RWQ="}}"#));
        assert!(matches!(read, Err(Fault::NotAProgram(_))), "{elsewhere}: {read:?}");
    }
    let long = "R".repeat(LONGEST_SIGNATURE + 1);
    for sig in [String::new(), "  ".into(), long] {
        let read = read(&format!(r#"{{"exe": "studio.exe", "sig": "{sig}"}}"#));
        assert_eq!(read, Err(Fault::NotSigned), "{sig}");
    }
    assert_eq!(read(r#"{"exe": "studio.exe"}"#), Err(Fault::NotSigned));
    assert!(matches!(read(r#""studio.exe""#), Err(Fault::Json(_))));
    // One that has a file of code for an older Glint too runs its program here.
    let both =
        Plugin::read("a", r#"{"main": "main.ts", "native": {"exe": "a.exe", "sig": "RWQ="}}"#).expect("a plugin");
    assert!(both.has_code() && !both.needs_engine());
    let code = Plugin::read("a", r#"{"main": "main.ts"}"#).expect("a plugin");
    assert!(code.has_code() && code.needs_engine());
    let none = Plugin::read("a", "{}").expect("a plugin");
    assert!(!none.has_code() && !none.needs_engine());
}

/// An editor opens the file there.
#[test]
fn a_manifest_with_a_fault_says_where_that_is() {
    let place = |manifest: &str| Plugin::read("a", manifest).expect_err("a fault").place();
    assert_eq!(place("{\n    \"name\": \"A\",\n}"), Some((3, 1)));
    assert_eq!(place(""), Some((1, 1)), "there is no line before it");
    assert_eq!(
        place(r#"{"glint": "99.0"}"#),
        None,
        "nothing is wrong with how it is written"
    );
}
