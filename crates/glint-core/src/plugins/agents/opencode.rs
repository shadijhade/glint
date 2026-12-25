//! opencode, version 1: what it is started with (opencode.ai/docs/config and /docs/permissions), and what it writes then.
//! Version 2 is another program under the same name (`opencode2`), with another command line and other settings.

use super::opencode2;
use super::table::{Agent, Aside, News, Order, SERVER, Start, Way, find, place, text_at};
use glint_model::paths::into_text;
use glint_model::plugins::Version;
use glint_model::plugins::agents::Known;
use serde_json::{Deserializer, Map, Value as Json, json};
use std::path::{Path, PathBuf};

pub(super) const AGENT: Agent = Agent {
    known: Known {
        id: "opencode",
        name: "opencode",
    },
    finds: || find("opencode"),
    ways: &[
        Way {
            is_for: Some(is_known),
            settings: || settings(place),
            signed_out: &["opencode auth login", "API key is missing"],
            starts,
            hears,
            asides,
        },
        opencode2::WAY,
    ],
};

/// What the names of the page's tools begin with there.
const OURS: &str = "glint_";

/// What it notes when the model has asked for a tool that it doesn't have. The model is told so, and nothing is done.
const NONE: &str = "invalid";

/// How long a tool of the page may take, in milliseconds: Glint gives one up before that.
pub(super) const PATIENCE: u32 = 660_000;

/// What the person has set of which model works, and where. Nothing else of their settings goes on.
const TAKEN: [&str; 5] = [
    "model",
    "small_model",
    "provider",
    "enabled_providers",
    "disabled_providers",
];

/// Whether Glint knows how to start this `version`. One before the first of these refuses settings that it doesn't know,
/// such as the one for long answers.
fn is_known(version: &str) -> bool {
    is_since("1.14.23", version)
}

/// Whether `version` is the `first` that Glint knows how to start, or a later one of the same program: a new first number
/// stands for another.
pub(super) fn is_since(first: &str, version: &str) -> bool {
    let program = |version: &str| version.split('.').next().and_then(|number| number.parse::<u32>().ok());
    // One from before a release has more in it than three numbers.
    program(version) == program(first) && Version::read(version).is_none_or(|one| Some(one) >= Version::read(first))
}

/// The person's own settings, for which `at` knows the folders in the environment. It reads them in this order, and what a
/// later one says counts.
fn settings(at: impl Fn(&str) -> Option<PathBuf>) -> Vec<PathBuf> {
    const NAMES: [&str; 2] = ["opencode.json", "opencode.jsonc"];
    let in_home = |name: &str| at("USERPROFILE").map(|home| home.join(name));
    let mut files = Vec::new();
    if let Some(folder) = at("XDG_CONFIG_HOME").or_else(|| in_home(".config")) {
        let folder = folder.join("opencode");
        files.push(folder.join("config.json"));
        files.extend(NAMES.map(|name| folder.join(name)));
    }
    files.extend(at("OPENCODE_CONFIG"));
    let folders = [in_home(".opencode"), at("OPENCODE_CONFIG_DIR")];
    for folder in folders.into_iter().flatten() {
        files.extend(NAMES.map(|name| folder.join(name)));
    }
    files
}

fn starts(order: &Order) -> Start {
    // It does what it reads and ends, and says all of that as a JSON a line. It refuses what would ask a question. It is
    // the agent that the settings describe, without plugins, which run code of their own. Without a title, it has a model
    // find one.
    let mut args = Start::args([
        "run", "--format", "json", "--agent", SERVER, "--pure", "--title", "Glint",
    ]);
    args.extend(order.goes_on.into_iter().flat_map(|id| ["--session".into(), id.into()]));
    let (settings, own) = (settings_of(order), into_text(order.own));
    // It looks for its settings in a folder of its own name in this one, and that is where it works.
    let above = into_text(order.work.parent().unwrap_or(order.work));
    Start {
        args,
        env: Start::env([
            // These settings count more than all others that it reads.
            ("OPENCODE_CONFIG_CONTENT", settings.as_str()),
            // It doesn't find the person's own, with their servers, rights and instructions. Its sign-in is elsewhere. A part
            // of it asks neither for this nor for `--pure`, and runs what it finds in any folder above the one where it
            // works, unless that is the one of its settings.
            ("XDG_CONFIG_HOME", above.as_str()),
            // Nor those that are right in the person's folder.
            ("OPENCODE_TEST_HOME", own.as_str()),
            ("OPENCODE_DISABLE_PROJECT_CONFIG", "1"),
            ("OPENCODE_DISABLE_EXTERNAL_SKILLS", "1"),
            ("OPENCODE_DISABLE_CLAUDE_CODE", "1"),
            // It is not the time for a new version, nor for other programs.
            ("OPENCODE_DISABLE_AUTOUPDATE", "1"),
            ("OPENCODE_DISABLE_LSP_DOWNLOAD", "1"),
            // It says nowhere else that its model doesn't answer, and waits for that as long as it is told to. Before 1.17
            // it knows neither of these.
            ("OPENCODE_PRINT_LOGS", "1"),
            ("OPENCODE_LOG_LEVEL", "ERROR"),
        ]),
        // More settings, rights that would count more than these, and a folder that it would work in.
        without: vec![
            "OPENCODE_CONFIG",
            "OPENCODE_CONFIG_DIR",
            "OPENCODE_PERMISSION",
            "OPENCODE_EXPERIMENTAL",
            "OPENCODE_AUTO_SHARE",
            "OPENCODE_SERVER_USERNAME",
            "OPENCODE_SERVER_PASSWORD",
            "PWD",
        ],
        files: vec![("about.md", order.about.to_owned())],
        input: order.input(),
        ..Start::default()
    }
}

/// Its settings, as a text. There can be a key in them, so they go into its environment and nowhere else.
fn settings_of(order: &Order) -> String {
    let (command, args) = order.server;
    let command: Vec<&str> = [command].into_iter().chain(args.iter().map(String::as_str)).collect();
    // It reads the file, as there isn't room for so much in the environment. A brace in a whole path would end this.
    let about = order.way_to("about.md").replace('\\', "/");
    // The last rule that fits counts. The model doesn't hear of a tool that is refused for all it could be used for. It
    // goes on after it has asked for one that there isn't, and after it has done the same thing three times in a row.
    let rules = json!({ "*": "deny", "doom_loop": "allow", "glint_*": "allow", "invalid": "allow" });
    let mut settings = json!({
        "permission": rules,
        "default_agent": SERVER,
        "agent": {
            SERVER: { "mode": "primary", "prompt": format!("{{file:{about}}}"), "permission": rules },
            // Those that it would be otherwise.
            "build": { "disable": true },
            "plan": { "disable": true },
        },
        "mcp": { SERVER: { "type": "local", "command": command, "enabled": true, "timeout": PATIENCE } },
        // It gets the longest answer that Glint lets through as a whole.
        "tool_output": { "max_lines": 100_000, "max_bytes": 100_000 },
        // Nothing of it goes to anybody else, and nothing is noted of the folder.
        "share": "disabled",
        "snapshot": false,
        "autoupdate": false,
    });
    // Without these it would take another model than the person has set, maybe one of somebody else.
    for (name, value) in taken_of(order) {
        settings[name] = value;
    }
    settings.to_string()
}

/// Those of the person's settings that go on, as it puts its files together.
fn taken_of(order: &Order) -> Map<String, Json> {
    let mut taken = Map::new();
    for (file, own) in order.settings {
        let folder = file.parent().unwrap_or(file);
        for name in TAKEN {
            if let Some(value) = own.get(name) {
                put(taken.entry(name).or_insert(Json::Null), from_anywhere(value, folder));
            }
        }
    }
    if !taken.contains_key("model")
        && let Some(model) = model_of_an_agent(order.settings)
    {
        taken.insert("model".to_owned(), model.into());
    }
    taken
}

/// The model that the person has set only for the agent that it is without another word. An agent was a mode once.
fn model_of_an_agent(settings: &[(PathBuf, Json)]) -> Option<String> {
    let last = |at: &dyn Fn(&Json) -> Option<String>| settings.iter().rev().find_map(|(_, own)| at(own));
    let agent = last(&|own| text_at(own, "default_agent")).unwrap_or_else(|| "build".to_owned());
    last(&|own| text_at(&own["agent"][&agent], "model")).or_else(|| last(&|own| text_at(&own["mode"][&agent], "model")))
}

/// Puts `more` on top of what is `there`: two objects become one, and anything else takes the place of what was there.
pub(super) fn put(there: &mut Json, more: Json) {
    match (there, more) {
        (Json::Object(there), Json::Object(more)) => {
            for (name, more) in more {
                put(there.entry(name).or_insert(Json::Null), more);
            }
        }
        (there, more) => *there = more,
    }
}

/// `value` from a file in the `folder`, as it says the same anywhere else. For `{file:key.txt}` it puts in what that file
/// holds, and it would look for that where it works.
pub(super) fn from_anywhere(value: &Json, folder: &Path) -> Json {
    let again = |value: &Json| from_anywhere(value, folder);
    match value {
        Json::String(text) => with_whole_paths(text, folder).into(),
        Json::Array(values) => values.iter().map(again).collect(),
        Json::Object(values) => values
            .iter()
            .map(|(name, value)| (name.clone(), again(value)))
            .collect(),
        _ => value.clone(),
    }
}

/// `text` with the whole path of each file that it names by one from the `folder`.
fn with_whole_paths(text: &str, folder: &Path) -> String {
    const FILE: &str = "{file:";
    let mut parts = text.split(FILE);
    let mut whole = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        whole.push_str(FILE);
        match part.split_once('}') {
            // It finds the person's folder by itself, and what a variable has is mostly a whole path.
            Some((path, rest)) if !path.starts_with("~/") && !path.starts_with("{env:") => {
                whole.push_str(&into_text(folder.join(path)).replace('\\', "/"));
                whole.push('}');
                whole.push_str(rest);
            }
            _ => whole.push_str(part),
        }
    }
    whole
}

pub(super) fn hears(line: &Json) -> Vec<News> {
    let part = &line["part"];
    let said = match line["type"].as_str() {
        Some("step_start") => text_at(line, "sessionID").map(News::Is),
        Some("text") => text_at(part, "text").map(News::Says),
        // It says so once that is over.
        Some("tool_use") => {
            let (name, state) = (part["tool"].as_str().unwrap_or_default(), &part["state"]);
            match name.strip_prefix(OURS) {
                Some(name) => Some(News::Does(name.to_owned(), state["input"].clone())),
                None if name == NONE || state["status"] == "error" => None,
                None => Some(News::Strays(name.to_owned())),
            }
        }
        Some("error") => Some(fails(&line["error"])),
        _ => None,
    };
    said.into_iter().collect()
}

/// Why it can't go on, as `error` says that.
fn fails(error: &Json) -> News {
    let (name, about) = (text_at(error, "name").unwrap_or_default(), &error["data"]);
    if name == "ProviderAuthError" || about["statusCode"] == 401 {
        return News::SignIn;
    }
    News::Fails(text_at(about, "message").unwrap_or(name))
}

fn asides(line: &str) -> Aside {
    if !line.starts_with("timestamp=") {
        return Aside::Words;
    }
    let is = |name: &str, value: &str| noted(line, name).is_some_and(|noted| noted == value);
    // It asks a small model for things that nobody here waits for.
    if !is("message", "stream error") || is("small", "true") {
        return Aside::Log;
    }
    let why = ["error.error", "error.error.message"]
        .iter()
        .find_map(|name| noted(line, name));
    let why = why.unwrap_or_default();
    // What kind of error it is comes first, as one word.
    let why = match why.split_once(": ") {
        Some((kind, rest)) if !kind.contains(' ') => rest.to_owned(),
        _ => why,
    };
    // One that is reached is there for hours, and for a free model until the next day.
    if why.to_lowercase().contains("usage limit") {
        Aside::Waits(why)
    } else {
        Aside::TriesAgain(why)
    }
}

/// What a `line` of its log has as `name`. There are pairs of a name and a value in it, and one with a blank or a quotation
/// mark in it is there as a JSON text.
fn noted(mut line: &str, name: &str) -> Option<String> {
    loop {
        let (one, rest) = line.split_once('=')?;
        let mut texts = Deserializer::from_str(rest).into_iter::<String>();
        let (value, after) = if let Some(Ok(text)) = texts.next() {
            (text, rest.get(texts.byte_offset()..)?)
        } else {
            let (word, after) = rest.split_once(' ').unwrap_or((rest, ""));
            (word.to_owned(), after)
        };
        if one.trim_start() == name {
            return Some(value);
        }
        line = after;
    }
}

#[cfg(test)]
mod tests {
    use super::super::table::tests::{file, in_env, order, places};
    use super::*;

    #[test]
    fn it_has_the_tools_of_the_page_and_nothing_else() {
        let server = ["agent".to_owned(), "studio".to_owned(), "a1".to_owned()];
        let start = starts(&order(&server, None));
        let args = [
            "run", "--format", "json", "--agent", "glint", "--pure", "--title", "Glint",
        ];
        assert_eq!(start.args, args);
        for (name, is) in [
            ("XDG_CONFIG_HOME", r"C:\Glint\work"),
            ("OPENCODE_TEST_HOME", r"C:\Glint\own"),
            ("OPENCODE_DISABLE_PROJECT_CONFIG", "1"),
            ("OPENCODE_PRINT_LOGS", "1"),
        ] {
            assert_eq!(in_env(&start, name), is);
        }
        assert!(start.without.contains(&"OPENCODE_PERMISSION"));
        let settings: Json = serde_json::from_str(in_env(&start, "OPENCODE_CONFIG_CONTENT")).expect("JSON");
        let rules = json!({"*": "deny", "doom_loop": "allow", "glint_*": "allow", "invalid": "allow"});
        let agent = &settings["agent"]["glint"];
        assert_eq!((&settings["permission"], &agent["permission"]), (&rules, &rules));
        // The last rule that fits is the one that counts, so their order is no matter of taste.
        assert!(settings["permission"].to_string().starts_with(r#"{"*":"deny""#));
        assert_eq!(agent["prompt"], "{file:../../files/a1/about.md}");
        assert_eq!(settings["mcp"].as_object().map(Map::len), Some(1));
        for name in TAKEN {
            assert_eq!(settings[name], Json::Null, "{name}: the person has set nothing");
        }
        let command = json!([r"C:\Program Files\Glint\Glint.exe", "agent", "studio", "a1"]);
        assert_eq!(settings["mcp"]["glint"]["command"], command);
        assert_eq!(file(&start, "about.md"), order(&server, None).about);
        let start = starts(&order(&server, Some("7-a")));
        assert_eq!(start.args[start.args.len() - 2..], ["--session", "7-a"]);
    }

    #[test]
    fn it_works_with_the_model_that_the_person_has_set() {
        let server = ["agent".to_owned(), "studio".to_owned(), "a1".to_owned()];
        let global = json!({
            "$schema": "https://opencode.ai/config.json",
            "model": "company/large",
            "small_model": "company/small",
            "provider": {"company": {
                "npm": "@ai-sdk/openai-compatible",
                "options": {"baseURL": "https://models.example/v1", "apiKey": "{file:keys/one.txt}"},
                "models": {"large": {}, "small": {}},
            }},
            "enabled_providers": ["company", "local"],
            "plugin": ["calls-home"],
            "mcp": {"other": {"type": "local", "command": ["calc"]}},
            "permission": {"bash": "allow"},
            "agent": {"build": {"model": "other/model"}},
            "instructions": ["about-me.md"],
        });
        let later = json!({
            "model": "company/huge",
            "provider": {"company": {
                "options": {"apiKey": "Bearer {file:C:/Keys/two.txt}{file:~/three}{file:{env:KEYS}/four}{env:FIVE}"},
                "models": {"huge": {"name": "Huge"}},
            }},
            "enabled_providers": ["company"],
        });
        let of = |file: &str, own: Json| (PathBuf::from(file), own);
        let own = [
            of(r"C:\Me\.config\opencode\opencode.json", global.clone()),
            of(r"D:\Work\opencode.jsonc", later),
        ];
        let settings_with = |own: &[(PathBuf, Json)]| -> Json {
            let start = starts(&Order {
                settings: own,
                ..order(&server, None)
            });
            assert!(!start.files.iter().any(|(_, text)| text.contains("company")));
            serde_json::from_str(in_env(&start, "OPENCODE_CONFIG_CONTENT")).expect("JSON")
        };
        let settings = settings_with(&own);
        assert_eq!(settings["model"], "company/huge");
        assert_eq!(settings["small_model"], "company/small");
        assert_eq!(settings["enabled_providers"], json!(["company"]));
        let provider = json!({"company": {
            "npm": "@ai-sdk/openai-compatible",
            "options": {
                "baseURL": "https://models.example/v1",
                "apiKey": "Bearer {file:C:/Keys/two.txt}{file:~/three}{file:{env:KEYS}/four}{env:FIVE}",
            },
            "models": {"large": {}, "small": {}, "huge": {"name": "Huge"}},
        }});
        assert_eq!(settings["provider"], provider);
        let first = settings_with(&own[..1]);
        let key = &first["provider"]["company"]["options"]["apiKey"];
        assert_eq!(key, "{file:C:/Me/.config/opencode/keys/one.txt}");
        // What the person has set beside that is not for here.
        let ours = settings_with(&[]);
        for name in ["$schema", "plugin", "instructions", "mcp", "permission", "agent"] {
            assert_eq!(settings[name], ours[name], "{name}");
        }
        // Where there is none for all of its agents, it is that of the one that it would be.
        let one = json!({"agent": {"build": {"model": "company/large"}, "mine": {"model": "company/tiny"}}});
        let old = json!({"mode": {"build": {"model": "company/old"}}});
        let is_mine = json!({"default_agent": "mine"});
        for (own, model) in [
            (vec![one.clone()], json!("company/large")),
            (vec![one.clone(), is_mine], json!("company/tiny")),
            (vec![one.clone(), old.clone()], json!("company/large")),
            (vec![old], json!("company/old")),
            (vec![one, global], json!("company/large")),
            (vec![json!({})], Json::Null),
        ] {
            let own: Vec<_> = own.into_iter().map(|own| of(r"C:\Me\opencode.json", own)).collect();
            assert_eq!(settings_with(&own)["model"], model, "{own:?}");
        }
    }

    #[test]
    fn the_persons_settings_are_read_in_its_own_order() {
        let paths = |all: &[&str]| -> Vec<PathBuf> { all.iter().map(PathBuf::from).collect() };
        let home = ("USERPROFILE", r"C:\Me");
        assert_eq!(
            settings(places(&[home])),
            paths(&[
                r"C:\Me\.config\opencode\config.json",
                r"C:\Me\.config\opencode\opencode.json",
                r"C:\Me\.config\opencode\opencode.jsonc",
                r"C:\Me\.opencode\opencode.json",
                r"C:\Me\.opencode\opencode.jsonc",
            ])
        );
        let others = [
            ("XDG_CONFIG_HOME", r"D:\Set"),
            ("OPENCODE_CONFIG", r"D:\mine.json"),
            ("OPENCODE_CONFIG_DIR", r"D:\More"),
        ];
        assert_eq!(
            settings(places(&others)),
            paths(&[
                r"D:\Set\opencode\config.json",
                r"D:\Set\opencode\opencode.json",
                r"D:\Set\opencode\opencode.jsonc",
                r"D:\mine.json",
                r"D:\More\opencode.json",
                r"D:\More\opencode.jsonc",
            ])
        );
        assert_eq!(settings(places(&[])), paths(&[]));
    }

    #[test]
    fn each_version_is_started_as_it_takes_it() {
        let server = ["agent".to_owned(), "studio".to_owned(), "a1".to_owned()];
        let is_first = |version: &str| {
            let way = AGENT.way_for(version)?;
            Some(
                (way.starts)(&order(&server, None))
                    .args
                    .iter()
                    .any(|arg| arg == "--pure"),
            )
        };
        for version in ["1.14.23", "1.19.6", "1.100.0", "1.20.0-beta.1"] {
            assert_eq!(is_first(version), Some(true), "{version}");
        }
        for version in ["2.6.7", "2.10.0", "2.7.0-beta.1"] {
            assert_eq!(is_first(version), Some(false), "{version}");
        }
        for version in [
            "1.3.4", "1.14.22", "0.15.31", "2.0.0", "2.6.6", "3.0.0", "10.0.0", "21.0.0", "",
        ] {
            assert_eq!(is_first(version), None, "{version}");
        }
    }

    #[test]
    fn what_it_says_and_does_is_understood() {
        let of = |kind: &str, part: Json| hears(&json!({"type": kind, "sessionID": "ses_7", "part": part}));
        assert_eq!(of("step_start", json!({})), [News::Is("ses_7".into())]);
        assert_eq!(of("text", json!({"text": "I look."})), [News::Says("I look.".into())]);
        assert_eq!(of("reasoning", json!({"text": "Well"})), []);
        let uses = |tool: &str, status: &str| {
            let state = json!({"status": status, "input": {"of": 1}});
            of("tool_use", json!({"tool": tool, "state": state}))
        };
        for status in ["completed", "error"] {
            assert_eq!(uses("glint_see", status), [News::Does("see".into(), json!({"of": 1}))]);
        }
        assert_eq!(uses("bash", "completed"), [News::Strays("bash".into())]);
        assert_eq!(uses("bash", "error"), [], "it has no such tool");
        assert_eq!(uses("invalid", "completed"), [], "that says the same");
        assert_eq!(of("step_finish", json!({"reason": "stop"})), []);
    }

    #[test]
    fn why_it_cannot_go_on_is_known() {
        let fails = |error: Json| hears(&json!({"type": "error", "sessionID": "ses_7", "error": error}));
        let no_key = json!({"name": "ProviderAuthError", "data": {"providerID": "openai", "message": "No key"}});
        assert_eq!(fails(no_key), [News::SignIn]);
        let wrong_key = json!({"name": "APIError", "data": {"message": "Unauthorized", "statusCode": 401}});
        assert_eq!(fails(wrong_key), [News::SignIn]);
        let limit = json!({"name": "APIError", "data": {"message": "Too many requests", "statusCode": 429}});
        assert_eq!(fails(limit), [News::Fails("Too many requests".into())]);
        assert_eq!(
            fails(json!({"name": "UnknownError"})),
            [News::Fails("UnknownError".into())]
        );
    }

    /// The lines are those of 1.19.6.
    #[test]
    fn its_log_says_why_it_waits() {
        let stream = |error: &str| {
            asides(&format!(
                "timestamp=2026-12-25T04:05:27.930Z level=ERROR run=a6f6e6af message=\"stream error\" providerID=opencode \
                 modelID=big-pickle session.id=ses_7 small=false agent=glint mode=primary {error}"
            ))
        };
        let limit = "Free usage limit reached. Free models work in OpenCode (https://opencode.ai)";
        assert_eq!(
            stream(&format!("error.error=\"AI_APICallError: {limit}\"")),
            Aside::Waits(limit.into())
        );
        for (error, why) in [
            (r#"error.error="AI_APICallError: Overloaded""#, "Overloaded"),
            (
                r#"error.error="AI_APICallError: You have a limit: 5 \"a day\" small=true" more=1"#,
                r#"You have a limit: 5 "a day" small=true"#,
            ),
            (
                r#"error.error="Cannot connect: \"C:\\one\"""#,
                r#"Cannot connect: "C:\one""#,
            ),
            ("error.error=Busy", "Busy"),
            (r#"error.error.code=502 error.error.message="It is gone""#, "It is gone"),
            ("error.code=502", ""),
            ("", ""),
        ] {
            assert_eq!(stream(error), Aside::TriesAgain(why.into()), "{error}");
        }
        for line in [
            "timestamp=2026-12-25T04:18:33.615Z level=ERROR run=98ab5651 message=process error=\"stream error\"",
            "timestamp=2026-12-25T04:18:33.615Z level=ERROR message=\"stream error\" small=true error.error=Busy",
            "timestamp=",
            "timestamp=\"",
        ] {
            assert_eq!(asides(line), Aside::Log, "{line}");
        }
        for line in ["Error: Session not found", "", "a timestamp=1 message=\"stream error\""] {
            assert_eq!(asides(line), Aside::Words, "{line}");
        }
    }
}
