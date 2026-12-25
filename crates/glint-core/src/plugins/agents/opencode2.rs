//! opencode, version 2: what it is started with (opencode.ai/docs, "Config", "Permissions" and "Policies"), and what it
//! writes then. It has the name of version 1 (`opencode`), and the person's sign-in and settings at the same places.

use super::opencode::{self, PATIENCE, from_anywhere, is_since, put};
use super::table::{Aside, News, Order, SERVER, Start, TICKET, Way, place, text_at};
use glint_model::paths::into_text;
use serde_json::{Map, Value as Json, json};
use std::path::PathBuf;
use std::time::Duration;

pub(super) const WAY: Way = Way {
    is_for: Some(is_known),
    settings: || settings(place),
    signed_out: &["No model is available"],
    starts,
    hears,
    // Its log goes into a file of its own.
    asides: |_| Aside::Words,
};

/// What the person has set of the places where models are. Beside the model itself, and who may give them one, nothing else
/// of their settings goes on. It also takes what version 1 does.
const TAKEN: [&str; 3] = ["provider", "providers", "identities"];

/// Whether Glint knows how to start this `version`.
fn is_known(version: &str) -> bool {
    is_since("2.6.7", version)
}

/// The person's own settings, for which `at` knows the folders in the environment. It reads them in this order, and what a
/// later one says counts.
fn settings(at: impl Fn(&str) -> Option<PathBuf>) -> Vec<PathBuf> {
    let files_in = |folder: PathBuf| ["opencode.json", "opencode.jsonc"].map(|name| folder.join(name));
    let in_home = |name: &str| at("USERPROFILE").map(|home| home.join(name));
    let of_all = || {
        let folder = at("XDG_CONFIG_HOME").or_else(|| in_home(".config"))?;
        Some(folder.join("opencode"))
    };
    let mut files = Vec::new();
    // Another folder takes the place of its own.
    files.extend(at("OPENCODE_CONFIG_DIR").or_else(of_all).into_iter().flat_map(files_in));
    files.extend(at("OPENCODE_CONFIG"));
    files.extend(in_home(".opencode").into_iter().flat_map(files_in));
    files
}

fn starts(order: &Order) -> Start {
    // It does what it reads and ends, and says all of that as a JSON a line. It refuses what would ask a question. It is
    // the agent that the settings describe. The one that runs on this PC for the person's own windows has other settings,
    // and isn't asked. Without a title it has a model find one. The conversation is put away with those that are over: it
    // isn't among the person's own, and the model of the last of these is the one that it takes where none is set.
    let mut args = Start::args([
        "run",
        "--standalone",
        "--format",
        "json",
        "--agent",
        SERVER,
        "--title",
        "Glint",
        "--archived",
    ]);
    let model = model_of(order.settings);
    // Where one that the settings name isn't there, it takes another without a word, but not where it is named here. What a
    // variable or a file holds is put in only in the settings.
    let is_whole = |model: &&String| !model.contains('{');
    args.extend(
        model
            .iter()
            .filter(is_whole)
            .flat_map(|model| ["--model".into(), model.clone()]),
    );
    args.extend(order.goes_on.into_iter().flat_map(|id| ["--session".into(), id.into()]));
    let settings = settings_of(order, model);
    let ticket = order.server.1.last().map_or("", String::as_str);
    let (work, own) = (into_text(order.work), into_text(order.own));
    Start {
        args,
        env: Start::env([
            // These settings count more than all others that it reads, but for those of who runs this PC.
            ("OPENCODE_CONFIG_CONTENT", settings.as_str()),
            (TICKET, ticket),
            // It doesn't find the person's own, with their servers, rights, plugins and instructions. Its sign-in is
            // elsewhere.
            ("OPENCODE_CONFIG_DIR", work.as_str()),
            // Nor those that are right in the person's folder, nor what is above the folder where it works.
            ("OPENCODE_TEST_HOME", own.as_str()),
            ("OPENCODE_CONFIG_PROJECT_DISABLE", "1"),
            ("OPENCODE_DISABLE_CLAUDE_CODE", "1"),
            // It is not the time for a new version.
            ("OPENCODE_DISABLE_AUTOUPDATE", "1"),
        ]),
        // More settings and more that it could do, programs that it would be instead, a password for a server of the
        // person's, and what would have its server write its log to Glint.
        without: vec![
            "OPENCODE_CONFIG",
            "OPENCODE_CLI_CONFIG_CONTENT",
            "OPENCODE_FLAGS",
            "OPENCODE_SIMULATE",
            "OPENCODE_SSH_ASKPASS_PORT",
            "OPENCODE_PTY_HANDOFF",
            "OPENCODE_PASSWORD",
            "OPENCODE_SERVER_PASSWORD",
            "OPENCODE_PRINT_LOGS",
        ],
        files: vec![("about.md", order.about.to_owned())],
        input: order.input(),
        ..Start::default()
    }
}

/// Its settings, as a text, with the `model` that the person has set. There can be a key in them, so they go into its
/// environment and nowhere else.
fn settings_of(order: &Order, model: Option<String>) -> String {
    // Its model begins after two seconds, whether the tools are there by then or not. But it remembers those of a server
    // that it has started in just this way before. So the ticket isn't here, and with other tools it is another server.
    let (command, args) = order.server;
    let args = args.split_last().map_or(args, |(_ticket, args)| args);
    let command: Vec<&str> = [command].into_iter().chain(args.iter().map(String::as_str)).collect();
    let tools = blake3::hash(json!(order.tools).to_string().as_bytes()).to_hex();
    // It reads the file, as there isn't room for so much in the environment. A brace in a whole path would end this.
    let about = order.way_to("about.md").replace('\\', "/");
    // The last rule that fits counts. The model doesn't hear of a tool that is refused for all it could be used for.
    let rules = json!([
        { "action": "*", "resource": "*", "effect": "deny" },
        { "action": "glint_*", "resource": "*", "effect": "allow" },
    ]);
    let server = json!({
        "type": "local",
        "command": command,
        "environment": { "GLINT_TOOLS": tools.as_str() },
        // Each tool of the page is one of the model's. It would have one instead that runs code, with these in it.
        "codemode": false,
        // It would be started twice, to find out whether it knows a later one.
        "protocol": "legacy",
        "timeout": { "execution": PATIENCE },
    });
    let mut settings = json!({
        "permissions": rules,
        "default_agent": SERVER,
        "agents": {
            SERVER: { "mode": "primary", "system": format!("{{file:{about}}}"), "permissions": rules },
            // Those that it would be otherwise.
            "build": { "disabled": true },
            "plan": { "disabled": true },
        },
        "mcp": { "servers": { SERVER: server } },
        // Those run code of their own. Its own parts are plugins too, such as each provider.
        "plugins": ["-*", "opencode.*"],
        // What the person has it do at some time is for one that has their settings.
        "automations": false,
        // Where an organization has it try out things, one of these reads all conversations once a day.
        "experimental": { "all_flags": false },
        // It gets the longest answer that Glint lets through as a whole.
        "tool_output": { "max_lines": 100_000, "max_bytes": 100_000 },
        // Nothing of it goes to anybody else, and nothing is noted of the folder.
        "share": "disabled",
        "snapshots": false,
    });
    // Without these it would take another model than the person has set, maybe one of somebody else.
    for (name, value) in taken_of(order.settings) {
        settings[name] = value;
    }
    if let Some(model) = model {
        settings["agents"][SERVER]["model"] = model.into();
    }
    settings.to_string()
}

/// Those of the person's `settings` that go on, as it puts its files together.
fn taken_of(settings: &[(PathBuf, Json)]) -> Map<String, Json> {
    let mut taken = Map::new();
    for (file, own) in settings {
        let folder = file.parent().unwrap_or(file);
        for name in TAKEN {
            if let Some(value) = own.get(name) {
                put(taken.entry(name).or_insert(Json::Null), from_anywhere(value, folder));
            }
        }
    }
    // Of these all count, and those of the first file most: what comes last in here has the last word.
    let (mut refused, mut policies) = (Vec::new(), Vec::new());
    for (_, own) in settings.iter().rev() {
        if let Some(only) = own.get("enabled_providers") {
            taken.insert("enabled_providers".into(), only.clone());
        }
        let list = |of: &Json| of.as_array().cloned().unwrap_or_default();
        refused.extend(list(&own["disabled_providers"]));
        let all = [list(&own["experimental"]["policies"]), list(&own["policies"])].concat();
        policies.extend(all.into_iter().filter(is_of_models));
    }
    taken.extend([
        ("disabled_providers".into(), refused.into()),
        ("policies".into(), policies.into()),
    ]);
    taken
}

/// Whether a `policy` of the person's is about who may give them a model.
fn is_of_models(policy: &Json) -> bool {
    let about = policy["resource"].as_str().unwrap_or_default();
    match policy["action"].as_str() {
        Some("provider.use") => true,
        // With one of these in front, it is an old one about something else. That could take the page's tools away.
        Some("integration.use") => !["mcp:", "skill:", "plugin:"].iter().any(|kind| about.starts_with(kind)),
        _ => false,
    }
}

/// The model that the person has set, as it is on a command line: that of all agents, or else of the one that it is without
/// another word.
fn model_of(settings: &[(PathBuf, Json)]) -> Option<String> {
    let last = |at: &dyn Fn(&Json) -> Option<String>| {
        settings.iter().rev().find_map(|(file, own)| {
            let model = at(own)?;
            let model = from_anywhere(&model.into(), file.parent().unwrap_or(file));
            model.as_str().map(str::to_owned)
        })
    };
    last(&|own| model_in(&own["model"])).or_else(|| {
        let of_agent = settings.iter().rev().find_map(|(_, own)| text_at(own, "default_agent"));
        let agent = of_agent.unwrap_or_else(|| "build".to_owned());
        let kinds = ["agents", "agent", "mode"];
        last(&|own| kinds.iter().find_map(|kind| model_in(&own[kind][&agent]["model"])))
    })
}

/// The model that `set` names, as "provider/model" or "provider/model#variant".
fn model_in(set: &Json) -> Option<String> {
    if let Some(text) = set.as_str() {
        return Some(text.to_owned());
    }
    let (provider, model) = (text_at(set, "providerID")?, text_at(set, "model")?);
    let variant = text_at(set, "variant").map(|variant| format!("#{variant}"));
    Some(format!("{provider}/{model}{}", variant.unwrap_or_default()))
}

fn hears(line: &Json) -> Vec<News> {
    match line["type"].as_str() {
        Some("retry") => vec![tries_again(line)],
        Some("error") => vec![fails(&line["error"])],
        // It writes all else as version 1 does.
        _ => opencode::hears(line),
    }
}

/// Its model didn't answer, and it asks that again at the time that is in the `line`.
fn tries_again(line: &Json) -> News {
    let why = text_at(&line["error"], "message").unwrap_or_default();
    let (now, then) = (line["timestamp"].as_u64(), line["nextRetryAt"].as_u64());
    let after = then.zip(now).map(|(then, now)| then.saturating_sub(now));
    News::TriesAgain(why, Duration::from_millis(after.unwrap_or_default()))
}

/// Why it can't go on, as `error` says that.
fn fails(error: &Json) -> News {
    let kind = text_at(error, "type").unwrap_or_default();
    // Who is signed in can be refused something too, and is told what.
    if kind == "provider.auth" && error["status"] != 403 {
        return News::SignIn;
    }
    News::Fails(text_at(error, "message").unwrap_or(kind))
}

#[cfg(test)]
mod tests {
    use super::super::table::tests::{after, file, in_env, order, places};
    use super::*;
    use glint_model::plugins::agents::Tool;
    use std::slice;

    /// Its settings where the person has these `own` ones, and what else it is started with.
    fn started_with(own: &[(PathBuf, Json)]) -> (Json, Start) {
        let server = ["agent".to_owned(), "studio".to_owned(), "a1".to_owned()];
        let start = starts(&Order {
            settings: own,
            ..order(&server, None)
        });
        let settings = serde_json::from_str(in_env(&start, "OPENCODE_CONFIG_CONTENT"));
        (settings.expect("JSON"), start)
    }

    fn of(file: &str, own: Json) -> (PathBuf, Json) {
        (PathBuf::from(file), own)
    }

    #[test]
    fn it_has_the_tools_of_the_page_and_nothing_else() {
        let (settings, start) = started_with(&[]);
        let args = [
            "run",
            "--standalone",
            "--format",
            "json",
            "--agent",
            "glint",
            "--title",
            "Glint",
            "--archived",
        ];
        assert_eq!(start.args, args);
        for (name, is) in [
            ("OPENCODE_CONFIG_DIR", r"C:\Glint\work\it"),
            ("OPENCODE_TEST_HOME", r"C:\Glint\own"),
            ("OPENCODE_CONFIG_PROJECT_DISABLE", "1"),
            ("OPENCODE_DISABLE_CLAUDE_CODE", "1"),
        ] {
            assert_eq!(in_env(&start, name), is);
        }
        for name in ["OPENCODE_CONFIG", "OPENCODE_FLAGS"] {
            assert!(start.without.contains(&name), "{name}");
        }
        let rules = json!([
            {"action": "*", "resource": "*", "effect": "deny"},
            {"action": "glint_*", "resource": "*", "effect": "allow"},
        ]);
        let agent = &settings["agents"]["glint"];
        assert_eq!((&settings["permissions"], &agent["permissions"]), (&rules, &rules));
        assert_eq!(agent["system"], "{file:../../files/a1/about.md}");
        assert_eq!(agent["model"], Json::Null, "the person has set none");
        assert_eq!(settings["plugins"], json!(["-*", "opencode.*"]));
        let servers = settings["mcp"]["servers"].as_object().expect("a list");
        assert_eq!(servers.len(), 1);
        let command = json!([r"C:\Program Files\Glint\Glint.exe", "agent", "studio"]);
        assert_eq!(servers["glint"]["command"], command);
        assert_eq!(in_env(&start, "GLINT_TICKET"), "a1");
        assert_eq!(servers["glint"]["codemode"], false, "it could run code");
        assert_eq!(file(&start, "about.md"), order(&[], None).about);
        let start = starts(&order(&[], Some("7-a")));
        assert_eq!(after(&start, "--session"), "7-a");
    }

    #[test]
    fn it_knows_its_server_again_by_the_tools_of_the_page() {
        let see = Tool {
            name: "see".into(),
            about: "Shows it.".into(),
            takes: None,
            reads: true,
        };
        let server = |ticket: &str, tools: &[Tool]| {
            let server = ["agent", "studio", ticket].map(String::from);
            let start = starts(&Order {
                tools,
                ..order(&server, None)
            });
            let settings: Json = serde_json::from_str(in_env(&start, "OPENCODE_CONFIG_CONTENT")).expect("JSON");
            settings["mcp"].clone()
        };
        let first = server("a1", slice::from_ref(&see));
        assert_eq!(first, server("b2", slice::from_ref(&see)));
        let reads = false;
        assert_ne!(first, server("a1", &[Tool { reads, ..see }]));
    }

    #[test]
    fn it_works_with_the_model_that_the_person_has_set() {
        let first = json!({
            "$schema": "https://opencode.ai/config.json",
            "model": "company/large",
            "provider": {"company": {"options": {"apiKey": "{file:keys/one.txt}"}}},
            "providers": {"local": {"settings": {"apiKey": "a"}, "models": {"small": {}}}},
            "identities": {"work": {"issuer": "https://login.example"}},
            "agents": {"build": {"model": "other/model"}},
            "mcp": {"servers": {"other": {"type": "local", "command": ["calc"]}}},
            "permissions": [{"action": "shell", "resource": "*", "effect": "allow"}],
            "plugins": ["calls-home"],
            "instructions": ["about-me.md"],
            "automations": true,
            "experimental": {"home_memory": true},
        });
        let later = json!({
            "model": {"providerID": "company", "model": "huge", "variant": "high"},
            "providers": {"local": {"settings": {"apiKey": "{file:C:/Keys/two.txt}"}}},
        });
        let own = [
            of(r"C:\Me\.config\opencode\opencode.json", first),
            of(r"D:\Work\opencode.jsonc", later),
        ];
        let (settings, start) = started_with(&own);
        assert_eq!(after(&start, "--model"), "company/huge#high");
        assert_eq!(settings["agents"]["glint"]["model"], "company/huge#high");
        let key = &settings["provider"]["company"]["options"]["apiKey"];
        assert_eq!(key, "{file:C:/Me/.config/opencode/keys/one.txt}");
        let local = json!({"settings": {"apiKey": "{file:C:/Keys/two.txt}"}, "models": {"small": {}}});
        assert_eq!(settings["providers"]["local"], local);
        assert_eq!(settings["identities"]["work"]["issuer"], "https://login.example");
        let (only_file, on_line) = (&start.files[..], start.args.join(" "));
        assert!(only_file.iter().all(|(_, text)| !text.contains("Keys")) && !on_line.contains("Keys"));
        // What the person has set beside that is not for here.
        let (ours, _) = started_with(&[]);
        for name in [
            "$schema",
            "mcp",
            "permissions",
            "plugins",
            "instructions",
            "automations",
            "experimental",
        ] {
            assert_eq!(settings[name], ours[name], "{name}");
        }
        assert_eq!(settings["agents"]["build"], ours["agents"]["build"]);
    }

    #[test]
    fn the_model_of_one_agent_counts_where_there_is_none_for_all() {
        let one = json!({"agents": {"build": {"model": "company/large"}, "mine": {"model": "company/tiny"}}});
        let old = json!({"agent": {"build": {"model": "company/old"}}, "mode": {"build": {"model": "company/older"}}});
        let is_mine = json!({"default_agent": "mine"});
        for (own, model) in [
            (vec![one.clone()], Some("company/large")),
            (vec![one.clone(), is_mine], Some("company/tiny")),
            (vec![old], Some("company/old")),
            (vec![json!({"model": "company/huge"}), one], Some("company/huge")),
            (vec![json!({"model": {"model": "huge"}})], None),
            (vec![json!({})], None),
        ] {
            let own: Vec<_> = own.into_iter().map(|own| of(r"C:\Me\opencode.json", own)).collect();
            assert_eq!(model_of(&own).as_deref(), model, "{own:?}");
        }
        // It puts in what a variable or a file holds only where it reads its settings.
        let (settings, start) = started_with(&[of(r"C:\Me\opencode.json", json!({"model": "{file:model.txt}"}))]);
        assert_eq!(settings["agents"]["glint"]["model"], "{file:C:/Me/model.txt}");
        assert!(!start.args.iter().any(|arg| arg == "--model"));
    }

    /// Its own free models are there for everybody who hasn't refused them.
    #[test]
    fn nobody_gives_it_a_model_whom_the_person_refuses() {
        let policy =
            |action: &str, about: &str, effect: &str| json!({"action": action, "resource": about, "effect": effect});
        let first = json!({
            "enabled_providers": ["company"],
            "disabled_providers": ["opencode"],
            "policies": [policy("provider.use", "other", "deny"), policy("tool.use", "shell:*", "deny")],
        });
        let later = json!({
            "enabled_providers": ["other"],
            "disabled_providers": ["local"],
            "experimental": {"policies": [policy("integration.use", "mcp:*", "deny")]},
            "policies": [policy("provider.use", "other", "allow"), policy("integration.use", "https://a.example", "deny")],
        });
        let own = [of(r"C:\Me\opencode.json", first), of(r"D:\Work\opencode.json", later)];
        let (settings, _) = started_with(&own);
        assert_eq!(settings["enabled_providers"], json!(["company"]));
        assert_eq!(settings["disabled_providers"], json!(["local", "opencode"]));
        let policies = [
            policy("provider.use", "other", "allow"),
            policy("integration.use", "https://a.example", "deny"),
            policy("provider.use", "other", "deny"),
        ];
        assert_eq!(settings["policies"], json!(policies));
        let (settings, _) = started_with(&[]);
        assert_eq!(
            settings["enabled_providers"],
            Json::Null,
            "an empty list would refuse all"
        );
    }

    #[test]
    fn the_persons_settings_are_read_in_its_own_order() {
        let paths = |all: &[&str]| -> Vec<PathBuf> { all.iter().map(PathBuf::from).collect() };
        assert_eq!(
            settings(places(&[("USERPROFILE", r"C:\Me")])),
            paths(&[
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
        let of_all = [r"D:\Set\opencode\opencode.json", r"D:\Set\opencode\opencode.jsonc"];
        assert_eq!(settings(places(&others[..1])), paths(&of_all));
        let instead = [r"D:\More\opencode.json", r"D:\More\opencode.jsonc", r"D:\mine.json"];
        assert_eq!(settings(places(&others)), paths(&instead));
        assert_eq!(settings(places(&[])), paths(&[]));
    }

    #[test]
    fn what_it_says_and_does_is_understood() {
        let of = |kind: &str, part: Json| hears(&json!({"type": kind, "sessionID": "ses_7", "part": part}));
        assert_eq!(
            of("step_start", json!({"type": "step-start"})),
            [News::Is("ses_7".into())]
        );
        assert_eq!(of("text", json!({"text": "I look."})), [News::Says("I look.".into())]);
        let uses = |tool: &str, state: Json| of("tool_use", json!({"tool": tool, "state": state}));
        let done = json!({"status": "completed", "input": {"of": 1}, "output": "Red"});
        assert_eq!(
            uses("glint_see", done.clone()),
            [News::Does("see".into(), json!({"of": 1}))]
        );
        assert_eq!(uses("shell", done), [News::Strays("shell".into())]);
        let none = json!({"status": "error", "input": {}, "error": "No tool named \"shell\" is currently available."});
        assert_eq!(uses("shell", none), [], "it has no such tool");
        assert_eq!(of("step_finish", json!({"reason": "stop"})), []);
        assert_eq!(
            hears(&json!({"type": "background_wait", "sessionID": "ses_7", "jobs": []})),
            []
        );
    }

    #[test]
    fn why_it_waits_or_cannot_go_on_is_known() {
        let line =
            |kind: &str, error: Json| json!({"type": kind, "timestamp": 1_000, "sessionID": "ses_7", "error": error});
        let mut busy = line(
            "retry",
            json!({"type": "provider.internal", "message": "Overloaded", "status": 503}),
        );
        assert_eq!(hears(&busy), [News::TriesAgain("Overloaded".into(), Duration::ZERO)]);
        busy["nextRetryAt"] = 3_500.into();
        let after = Duration::from_millis(2_500);
        assert_eq!(hears(&busy), [News::TriesAgain("Overloaded".into(), after)]);
        let fails = |error: Json| hears(&line("error", error));
        for no_key in [
            json!({"type": "provider.auth", "message": "Unauthorized", "status": 401}),
            json!({"type": "provider.auth", "message": "There is no key"}),
        ] {
            assert_eq!(fails(no_key), [News::SignIn]);
        }
        let refused = json!({"type": "provider.auth", "message": "Not in your country", "status": 403});
        assert_eq!(fails(refused), [News::Fails("Not in your country".into())]);
        let limit = json!({"type": "provider.quota", "message": "Usage limit reached", "status": 429});
        assert_eq!(fails(limit), [News::Fails("Usage limit reached".into())]);
        assert_eq!(fails(json!({"type": "aborted"})), [News::Fails("aborted".into())]);
    }
}
