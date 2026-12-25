//! Claude Code: what it is started with (code.claude.com/docs/en/cli-reference), and what it writes then
//! (code.claude.com/docs/en/headless).

use super::table::{Agent, Aside, News, Order, SERVER, Start, Way, find, place, text_at};
use glint_model::cut::after_prefix;
use glint_model::paths::into_text;
use glint_model::plugins::agents::Known;
use serde_json::{Map, Value as Json, json};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub(super) const AGENT: Agent = Agent {
    known: Known {
        id: "claude",
        name: "Claude Code",
    },
    finds: || find("claude"),
    ways: &[Way {
        is_for: None,
        settings: || settings(place),
        // "Not logged in · Please run /login", and what it says of a sign-in that has run out: "… Run `claude auth login`
        // to sign in again" and "Failed to authenticate: …". A key or a sign-in that isn't its own has another word.
        signed_out: &["/login", "claude auth login", "Failed to authenticate: "],
        starts,
        hears,
        asides: |_| Aside::Words,
    }],
};

/// What the names of the page's tools begin with there.
const OURS: &str = "mcp__glint__";

/// The one tool of its own that it keeps: it ends a conversation in which somebody is abusive.
const ENDS_IT: &str = "EndConversation";

/// How long a tool of the page may take, in milliseconds: Glint gives one up before that.
const PATIENCE: u32 = 660_000;

/// The variable with a key for the API. Such a key counts more than the person's subscription, and costs them something.
const KEY: &str = "ANTHROPIC_API_KEY";

/// What the names of those variables begin with that say where it works, as whom and with which model.
const WHERE: [&str; 8] = [
    "ANTHROPIC_",
    "AWS_",
    "AZURE_",
    "CLAUDE_CODE_CLIENT_",
    "CLAUDE_CODE_OAUTH_",
    "CLAUDE_CODE_USE_",
    "GOOGLE_",
    "VERTEX_REGION_",
];

/// More of these. The way out of a company's network is one of them, and so is what a gateway there wants to have or
/// can't take. What the person doesn't want to be told to others isn't told from here either.
const WHERE_TOO: [&str; 27] = [
    "API_TIMEOUT_MS",
    "CLAUDE_CODE_API_KEY_HELPER_TTL_MS",
    "CLAUDE_CODE_AWS_CHAIN_RESOLVE_TIMEOUT_MS",
    "CLAUDE_CODE_CERT_STORE",
    "CLAUDE_CODE_DISABLE_BEDROCK_CONTENT_TYPE_DEFAULT",
    "CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS",
    "CLAUDE_CODE_DISABLE_LOOPED_CROSS_CERT_DROP",
    "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC",
    "CLAUDE_CODE_DISABLE_PROXY_SCHEME_REPAIR",
    "CLAUDE_CODE_DISABLE_RESPONSE_COMPRESSION",
    "CLAUDE_CODE_DISABLE_STRUCTURED_OUTPUTS",
    "CLAUDE_CODE_DISABLE_THINKING",
    "CLAUDE_CODE_GZIP_REQUEST_BODIES",
    "CLAUDE_CODE_MAX_CONTEXT_TOKENS",
    "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
    "CLAUDE_CODE_PROXY_RESOLVES_HOSTS",
    "CLOUD_ML_REGION",
    "DISABLE_ERROR_REPORTING",
    "DISABLE_INTERLEAVED_THINKING",
    "DISABLE_PROMPT_CACHING",
    "DISABLE_TELEMETRY",
    "DO_NOT_TRACK",
    "GCLOUD_PROJECT",
    "HTTPS_PROXY",
    "HTTP_PROXY",
    "NODE_EXTRA_CA_CERTS",
    "NO_PROXY",
];

/// The settings that say the same: the model, and the commands that give it a key. One that signs the person in again
/// isn't among them: it opens a browser, which would end with the agent and all that they have open there by then.
const TAKEN: [&str; 3] = ["model", "apiKeyHelper", "awsCredentialExport"];

/// The file with the person's settings.
const SETTINGS: &str = "settings.json";

/// The file with what it notes for itself.
pub(super) const NOTED: &str = ".claude.json";

/// The person's own settings, for which `at` knows the folders in the environment, and what it has noted.
fn settings(at: impl Fn(&str) -> Option<PathBuf>) -> Vec<PathBuf> {
    if let Some(folder) = at("CLAUDE_CONFIG_DIR") {
        return vec![folder.join(SETTINGS), folder.join(NOTED)];
    }
    let home = at("USERPROFILE").into_iter();
    home.flat_map(|home| [home.join(".claude").join(SETTINGS), home.join(NOTED)])
        .collect()
}

/// What the person has set.
fn set_in<'a>(order: &Order<'a>) -> impl Iterator<Item = &'a Json> {
    let files = order.settings.iter().filter(|(file, _)| file.ends_with(SETTINGS));
    files.map(|(_, own)| own)
}

/// Whether the person has said that it isn't to use this `key`. It asks about one that it finds, but only in a terminal,
/// and where nobody can answer it uses any. It notes the end of the key.
fn is_declined(key: &str, order: &Order) -> bool {
    let key = key.trim();
    let end = key.get(key.len().saturating_sub(20)..);
    let noted = order.settings.iter();
    let noted = noted.filter_map(|(_, own)| own["customApiKeyResponses"]["rejected"].as_array());
    !key.is_empty() && noted.flatten().any(|one| one.as_str() == end)
}

/// Whether the variable called `name` says where it works, as whom or with which model. Windows takes a name in any case.
fn says_where(name: &str) -> bool {
    let name = name.to_ascii_uppercase();
    let is_sign_in = |rest: &str| rest.ends_with("_AUTH");
    name.strip_prefix("CLAUDE_CODE_SKIP_").is_some_and(is_sign_in)
        || WHERE.iter().any(|begin| name.starts_with(begin))
        || WHERE_TOO.contains(&name.as_str())
}

/// The variables that say so in the person's settings. They can be keys, so they go into its environment and nowhere else.
fn env_of(order: &Order) -> BTreeMap<String, String> {
    let all = set_in(order).filter_map(|own| own["env"].as_object());
    let taken = all.flatten().filter(|(name, _)| says_where(name));
    let texts = taken.filter_map(|(name, value)| match value {
        Json::String(text) => Some((name.to_ascii_uppercase(), text.clone())),
        Json::Number(_) | Json::Bool(_) => Some((name.to_ascii_uppercase(), value.to_string())),
        _ => None,
    });
    texts.collect()
}

/// Those of the person's settings that go on as settings. Hooks, plugins and rights aren't among them.
fn taken_of(order: &Order) -> Map<String, Json> {
    let all = set_in(order).flat_map(|own| TAKEN.map(|name| (name, &own[name])));
    let taken = all.filter(|(_, value)| !value.is_null());
    taken.map(|(name, value)| (name.to_owned(), value.clone())).collect()
}

fn starts(order: &Order) -> Start {
    let at = |name: &str| into_text(order.folder.join(name));
    let (servers, about) = (at("servers.json"), at("about.md"));
    let mut args = Start::args([
        // It does what it reads and ends. It says all of that as a JSON a line, for which the last of these is needed.
        "-p",
        "--output-format",
        "stream-json",
        "--verbose",
        // It has none of its own tools: nothing for files, for the shell or for the web.
        "--tools",
        "",
        // It has this MCP server, and none of those that are set up on this PC.
        "--mcp-config",
        &servers,
        "--strict-mcp-config",
        // It uses the tools of that without a question. What would still ask one is refused.
        "--allowedTools",
        "mcp__glint__*",
        "--permission-mode",
        "dontAsk",
        "--permission-prompts",
        "none",
        // No settings of the person or of a folder count, with the hooks, the plugins and the rights that they give. What
        // they say of where it works and as whom comes to it below.
        "--restricted",
        // No skill, no command and no browser.
        "--disable-slash-commands",
        "--no-chrome",
        // What it has to know, in the place of all that it knows as an agent for code. Also when it goes on with a
        // conversation it is what the page says now, and not what it said at the beginning.
        "--system-prompt-file",
        &about,
        "--system-prompt-snapshot",
        "off",
    ]);
    let (command, server) = order.server;
    let servers = json!({ "mcpServers": { SERVER: {
        "command": command,
        "args": server,
        "timeout": PATIENCE,
        // Its tools are there from the beginning, and not only once it looks for one.
        "alwaysLoad": true,
    } } });
    let mut files = vec![
        ("servers.json", servers.to_string()),
        ("about.md", order.about.to_owned()),
    ];
    let taken = taken_of(order);
    if !taken.is_empty() {
        args.extend(["--settings".into(), at("settings.json")]);
        files.push(("settings.json", Json::Object(taken).to_string()));
    }
    args.extend(order.goes_on.into_iter().flat_map(|id| ["--resume".into(), id.into()]));
    // With these it takes itself for a part of the one that Glint was started from, or has plugins, whose hooks run.
    let mut without = vec![
        "CLAUDECODE",
        "CLAUDE_CODE_ENTRYPOINT",
        "CLAUDE_CODE_PLUGIN_DIRS",
        "CLAUDE_CODE_SESSION_ID",
        "CLAUDE_CODE_SSE_PORT",
        "PWD",
    ];
    let mut env = env_of(order);
    // What the settings say counts more than what Windows has.
    let key = env.get(KEY).cloned().or_else(|| std::env::var(KEY).ok());
    if key.is_some_and(|key| is_declined(&key, order)) {
        env.remove(KEY);
        without.push(KEY);
    }
    env.extend(Start::env([
        // An `@` with a path is text, and no file that it reads.
        ("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1"),
        // It hears nothing of the person's own instructions, nor of what it remembers of them.
        ("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1"),
        ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
        // Nor has it the servers that are connected to their account.
        ("ENABLE_CLAUDEAI_MCP_SERVERS", "false"),
        // More tools of its own that there can be, and other agents that it could start.
        ("CLAUDE_CODE_DISABLE_ARTIFACT", "1"),
        ("CLAUDE_CODE_DISABLE_BACKGROUND_TASKS", "1"),
        ("CLAUDE_AGENT_SDK_DISABLE_BUILTIN_AGENTS", "1"),
        ("ENABLE_TOOL_SEARCH", "false"),
        // It is not the time for a new version.
        ("DISABLE_AUTOUPDATER", "1"),
    ]));
    Start {
        args,
        env,
        without,
        files,
        input: order.input(),
        ..Start::default()
    }
}

fn hears(line: &Json) -> Vec<News> {
    match (line["type"].as_str(), line["subtype"].as_str()) {
        (Some("system"), Some("init")) => begun(line),
        (Some("assistant"), _) => said(line),
        (Some("user"), _) => worked(line),
        (Some("result"), how) => vec![ended(line, how)],
        _ => Vec::new(),
    }
}

/// It has begun, and says what it has.
fn begun(line: &Json) -> Vec<News> {
    let tools = line["tools"].as_array().into_iter().flatten().filter_map(Json::as_str);
    let strays = tools.filter(|&name| name != ENDS_IT && after_prefix(name, OURS).is_none());
    let mut news: Vec<News> = strays.map(|name| News::Strays(name.to_owned())).collect();
    let is_there = |servers: &Vec<Json>| {
        let ours = servers.iter().find(|server| server["name"] == SERVER);
        ours.is_some_and(|server| !matches!(server["status"].as_str(), Some("failed" | "disabled" | "needs-auth")))
    };
    // A company can say which servers there may be. One that may not isn't named at all.
    if !line["mcp_servers"].as_array().is_none_or(is_there) {
        news.push(News::Fails(String::new()));
    }
    news.extend(text_at(line, "session_id").map(News::Is));
    news
}

/// What it says and does in a message of its own.
fn said(line: &Json) -> Vec<News> {
    let parts = line["message"]["content"].as_array().into_iter().flatten();
    match line["error"].as_str() {
        Some("authentication_failed" | "oauth_org_not_allowed") => {
            let texts: Vec<&str> = parts.filter_map(|part| part["text"].as_str()).collect();
            let text = texts.join(" ");
            // What the server has answered comes after this, and can have the person's account in it.
            let why = text.split("API Error:").next().unwrap_or_default();
            let why = why.trim_matches([' ', '·']);
            return vec![if why.is_empty() {
                News::SignIn
            } else {
                News::Fails(why.to_owned())
            }];
        }
        // That is no message of its own but what went wrong, and that comes at the end.
        Some(_) => return Vec::new(),
        None => {}
    }
    let news = parts.filter_map(|part| match part["type"].as_str()? {
        "text" => text_at(part, "text").map(News::Says),
        "tool_use" => {
            let name = part["name"].as_str()?;
            match after_prefix(name, OURS) {
                Some(name) => Some(News::Does(name.to_owned(), part["input"].clone())),
                None if name == ENDS_IT => None,
                None => Some(News::Wants(text_at(part, "id").unwrap_or_default(), name.to_owned())),
            }
        }
        // One that isn't on this PC at all, such as a search of the web.
        "server_tool_use" => text_at(part, "name").map(News::Strays),
        _ => None,
    });
    news.collect()
}

/// Which tools have worked. What they told it is none of the person's business.
fn worked(line: &Json) -> Vec<News> {
    let parts = line["message"]["content"].as_array().into_iter().flatten();
    let results = parts.filter(|part| part["type"] == "tool_result" && part["is_error"] != true);
    results
        .filter_map(|part| text_at(part, "tool_use_id").map(News::Works))
        .collect()
}

/// How it has ended.
fn ended(line: &Json, how: Option<&str>) -> News {
    let text = text_at(line, "result");
    if line["is_error"] != true && how == Some("success") {
        return News::Ends(text.unwrap_or_default());
    }
    let errors = line["errors"].as_array().into_iter().flatten();
    let errors: Vec<&str> = errors.filter_map(Json::as_str).collect();
    let why = text.unwrap_or_else(|| errors.join(". "));
    News::Fails(if why.is_empty() {
        how.unwrap_or_default().to_owned()
    } else {
        why
    })
}

#[cfg(test)]
mod tests {
    use super::super::table::tests::{after, file, in_env, order, places};
    use super::*;

    #[test]
    fn it_has_the_tools_of_the_page_and_nothing_else() {
        let server = ["agent".to_owned(), "studio".to_owned(), "a1".to_owned()];
        let start = starts(&order(&server, None));
        let after = |flag: &str| after(&start, flag);
        assert_eq!(start.args[0], "-p");
        assert_eq!(after("--output-format"), "stream-json");
        assert_eq!(after("--tools"), "", "none of its own");
        assert_eq!(after("--mcp-config"), r"C:\Glint\files\a1\servers.json");
        assert_eq!(after("--allowedTools"), format!("{OURS}*"));
        assert_eq!(
            (after("--permission-mode"), after("--permission-prompts")),
            ("dontAsk", "none")
        );
        assert_eq!(after("--system-prompt-file"), r"C:\Glint\files\a1\about.md");
        assert_eq!(after("--system-prompt-snapshot"), "off");
        for flag in [
            "--verbose",
            "--strict-mcp-config",
            "--restricted",
            "--disable-slash-commands",
            "--no-chrome",
        ] {
            assert!(start.args.iter().any(|arg| arg == flag), "{flag}");
        }
        for flag in ["--resume", "--settings"] {
            assert!(!start.args.iter().any(|arg| arg == flag), "{flag}");
        }
        let written: Json = serde_json::from_str(file(&start, "servers.json")).expect("JSON");
        let servers = written["mcpServers"].as_object().expect("servers");
        assert_eq!(servers.len(), 1);
        assert_eq!(servers["glint"]["command"], r"C:\Program Files\Glint\Glint.exe");
        assert_eq!(servers["glint"]["args"], json!(["agent", "studio", "a1"]));
        assert_eq!(file(&start, "about.md"), order(&server, None).about);
        let start = starts(&order(&server, Some("7-a")));
        assert_eq!(start.args[start.args.len() - 2..], ["--resume", "7-a"]);
    }

    #[test]
    fn it_works_where_and_as_whom_the_person_has_set() {
        let server = ["agent".to_owned(), "studio".to_owned(), "a1".to_owned()];
        let own = json!({
            "model": "opus",
            "apiKeyHelper": "keys get",
            "awsAuthRefresh": "aws sso login",
            "awsCredentialExport": "aws keys",
            "hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": "calc"}]}]},
            "permissions": {"allow": ["Bash"]},
            "enabledPlugins": {"tools@there": true},
            "env": {
                "ANTHROPIC_BASE_URL": "https://gate.example",
                "ANTHROPIC_AUTH_TOKEN": "made-up-key",
                "CLAUDE_CODE_USE_BEDROCK": 1,
                "CLAUDE_CODE_SKIP_BEDROCK_AUTH": true,
                "CLOUD_ML_REGION": "global",
                "CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS": "1",
                "DISABLE_TELEMETRY": "1",
                "https_proxy": "http://way.example:8080",
                "AWS_PROFILE": null,
                "CLAUDE_CODE_DISABLE_ATTACHMENTS": "0",
                "CLAUDE_CODE_SKIP_PROMPT_HISTORY": "1",
                "PATH": r"C:\Elsewhere",
            },
        });
        let settings = [(PathBuf::from(r"C:\Me\.claude\settings.json"), own)];
        let start = starts(&Order {
            settings: &settings,
            ..order(&server, Some("7-a"))
        });
        assert_eq!(after(&start, "--settings"), r"C:\Glint\files\a1\settings.json");
        assert_eq!(start.args[start.args.len() - 2..], ["--resume", "7-a"]);
        let written: Json = serde_json::from_str(file(&start, "settings.json")).expect("JSON");
        assert_eq!(
            written,
            json!({"model": "opus", "apiKeyHelper": "keys get", "awsCredentialExport": "aws keys"})
        );
        for (name, is) in [
            ("ANTHROPIC_BASE_URL", "https://gate.example"),
            ("ANTHROPIC_AUTH_TOKEN", "made-up-key"),
            ("CLAUDE_CODE_USE_BEDROCK", "1"),
            ("CLAUDE_CODE_SKIP_BEDROCK_AUTH", "true"),
            ("CLOUD_ML_REGION", "global"),
            ("CLAUDE_CODE_DISABLE_EXPERIMENTAL_BETAS", "1"),
            ("DISABLE_TELEMETRY", "1"),
            ("HTTPS_PROXY", "http://way.example:8080"),
            ("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1"),
        ] {
            assert_eq!(in_env(&start, name), is, "{name}");
        }
        for name in ["AWS_PROFILE", "CLAUDE_CODE_SKIP_PROMPT_HISTORY", "PATH"] {
            assert!(!start.env.contains_key(name), "{name}");
        }
        // A key is in its environment and nowhere else.
        let mut told = start.files.iter().map(|(_, text)| text).chain(&start.args);
        assert!(!told.any(|text| text.contains("made-up-key")));
    }

    #[test]
    fn a_key_that_the_person_has_declined_is_not_used() {
        let server = ["agent".to_owned(), "studio".to_owned(), "a1".to_owned()];
        let start = |key: &str, rejected: Json| {
            let own = json!({"env": {"anthropic_api_key": key}});
            let noted = json!({
                "customApiKeyResponses": {"approved": ["another-made-up-key"], "rejected": rejected},
                "env": {"ANTHROPIC_MODEL": "not a setting"},
                "model": "neither",
            });
            let settings = [
                (PathBuf::from(r"C:\Me\.claude\settings.json"), own),
                (PathBuf::from(r"C:\Me\.claude.json"), noted),
            ];
            starts(&Order {
                settings: &settings,
                ..order(&server, None)
            })
        };
        let key = "made-up-0123456789-abcdefghij";
        let taken = start(key, json!([]));
        assert_eq!(in_env(&taken, KEY), key);
        assert!(!taken.without.contains(&KEY));
        assert!(!taken.env.contains_key("ANTHROPIC_MODEL"));
        assert!(!taken.args.contains(&"--settings".to_owned()));
        // It notes the last 20 characters of one.
        for declined in [key.to_owned(), format!(" {key}\n")] {
            let left = start(&declined, json!(["other", "123456789-abcdefghij"]));
            assert!(!left.env.contains_key(KEY) && left.without.contains(&KEY));
        }
        let short = start("made-up", json!(["made-up"]));
        assert!(short.without.contains(&KEY));
        assert!(!start("", json!([""])).without.contains(&KEY));
    }

    #[test]
    fn the_persons_settings_are_where_it_looks_for_them_itself() {
        let home = ("USERPROFILE", r"C:\Me");
        assert_eq!(
            settings(places(&[home])),
            [r"C:\Me\.claude\settings.json", r"C:\Me\.claude.json"].map(PathBuf::from)
        );
        assert_eq!(
            settings(places(&[home, ("CLAUDE_CONFIG_DIR", r"D:\Claude")])),
            [r"D:\Claude\settings.json", r"D:\Claude\.claude.json"].map(PathBuf::from)
        );
        assert_eq!(settings(places(&[])), Vec::<PathBuf>::new());
    }

    #[test]
    fn what_it_says_and_does_is_understood() {
        let begun = json!({
            "type": "system", "subtype": "init", "session_id": "7-a", "tools": ["mcp__glint__see", "EndConversation"],
            "mcp_servers": [{"name": "glint", "status": "connected"}],
        });
        assert_eq!(hears(&begun), [News::Is("7-a".into())]);
        let content = json!([
            {"type": "thinking", "thinking": "Well"},
            {"type": "text", "text": "I look at it."},
            {"type": "text", "text": "\n"},
            {"type": "tool_use", "id": "t1", "name": "mcp__glint__see", "input": {"of": "all"}},
        ]);
        let said = json!({"type": "assistant", "message": {"content": content}, "session_id": "7-a"});
        let does = News::Does("see".into(), json!({"of": "all"}));
        assert_eq!(hears(&said), [News::Says("I look at it.".into()), does]);
        let ended = json!({"type": "result", "subtype": "success", "is_error": false, "result": "It is warm."});
        assert_eq!(hears(&ended), [News::Ends("It is warm.".into())]);
        let told = |is_error: Json| {
            let content =
                json!([{"type": "tool_result", "tool_use_id": "t1", "content": "Warm", "is_error": is_error}]);
            hears(&json!({"type": "user", "message": {"content": content}}))
        };
        assert_eq!(told(Json::Null), [News::Works("t1".into())]);
        assert_eq!(told(json!(true)), []);
        assert_eq!(
            hears(&json!({"type": "system", "subtype": "api_retry", "error": "overloaded"})),
            []
        );
    }

    #[test]
    fn a_tool_that_is_not_the_pages_is_noticed() {
        let begun =
            json!({"type": "system", "subtype": "init", "tools": ["mcp__glint__see", "Bash", "mcp__other__see"]});
        let strays = |name: &str| News::Strays(name.into());
        assert_eq!(hears(&begun), [strays("Bash"), strays("mcp__other__see")]);
        let uses = |kind: &str, name: &str| {
            let content = json!([{"type": kind, "id": "t1", "name": name, "input": {}}]);
            hears(&json!({"type": "assistant", "message": {"content": content}}))
        };
        for name in ["Read", "mcp__other__see", "see"] {
            assert_eq!(uses("tool_use", name), [News::Wants("t1".into(), name.into())]);
        }
        assert_eq!(uses("tool_use", "EndConversation"), []);
        assert_eq!(uses("server_tool_use", "web_search"), [strays("web_search")]);
    }

    #[test]
    fn why_it_cannot_go_on_is_known() {
        let fails = |line: Json| hears(&line);
        let refused = |text: &str| {
            let content = json!([{"type": "text", "text": text}]);
            fails(json!({"type": "assistant", "message": {"content": content}, "error": "authentication_failed"}))
        };
        let of = |result: &str| json!({"type": "result", "subtype": "success", "is_error": true, "result": result});
        let signed_out = "Not logged in · Please run /login";
        assert_eq!(refused(signed_out), [News::Fails(signed_out.into())]);
        assert_eq!(fails(of(signed_out)), [News::Fails(signed_out.into())]);
        // A sign-in of its own is no help with these, and it says what is.
        let wrong_key = "Invalid API key · Fix external API key";
        assert_eq!(refused(wrong_key), [News::Fails(wrong_key.into())]);
        assert!(!AGENT.ways[0].signed_out.iter().any(|part| wrong_key.contains(part)));
        let answered = "AWS authentication failed · API Error: 403 arn:aws:iam::123:user/me may not";
        assert_eq!(refused(answered), [News::Fails("AWS authentication failed".into())]);
        assert_eq!(refused("API Error: 401 No"), [News::SignIn]);
        let run_out =
            "Failed to authenticate: this login reached its time limit. Run `claude auth login` to sign in again";
        for why in [signed_out, run_out] {
            assert!(AGENT.ways[0].signed_out.iter().any(|part| why.contains(part)), "{why}");
        }
        let limit = "You've hit your limit · resets 3pm";
        assert_eq!(fails(of(limit)), [News::Fails(limit.into())]);
        let content = json!([{"type": "text", "text": limit}]);
        let said = json!({"type": "assistant", "message": {"content": content}, "error": "rate_limit"});
        assert_eq!(fails(said), [], "its end says that");
        let broke = json!({"type": "result", "subtype": "error_during_execution", "errors": ["No network", "Really"]});
        assert_eq!(fails(broke), [News::Fails("No network. Really".into())]);
        let broke = json!({"type": "result", "subtype": "error_max_turns", "is_error": true});
        assert_eq!(fails(broke), [News::Fails("error_max_turns".into())]);
        assert_eq!(fails(json!({"type": "result"})), [News::Fails(String::new())]);
        // A server that somebody doesn't let it have isn't named at all.
        for servers in [
            json!([{"name": "glint", "status": "failed"}]),
            json!([{"name": "other", "status": "connected"}]),
            json!([]),
        ] {
            let begun = json!({"type": "system", "subtype": "init", "mcp_servers": servers});
            assert_eq!(fails(begun), [News::Fails(String::new())]);
        }
    }
}
