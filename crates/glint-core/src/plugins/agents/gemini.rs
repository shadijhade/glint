//! Gemini CLI: what it is started with (its docs/reference/configuration.md and docs/reference/policy-engine.md), and what
//! it writes then.

use super::table::{Agent, Aside, News, Order, Start, find, text_at};
use glint_model::paths::into_text;
use glint_model::plugins::agents::Known;
use serde_json::{Value as Json, json};

pub(super) const AGENT: Agent = Agent {
    known: Known {
        id: "gemini",
        name: "Gemini CLI",
    },
    finds: || find("gemini"),
    version: None,
    // It reads the person's own by itself, for the sign-in and the model.
    settings: Vec::new,
    // "Please set an Auth method in your …\settings.json or specify one of the following environment variables before
    // running: …", and "Authentication consent could not be obtained. Please run Gemini CLI in an interactive terminal to
    // authenticate …".
    signed_out: &["set an Auth method", "interactive terminal to authenticate"],
    starts,
    hears,
    asides: |_| Aside::Words,
};

/// What its MCP server is called there. Who has connected an agent to Glint by hand may have called that `glint`, and
/// what they switched off since is off for every server of that name.
const SERVER: &str = "glintpage";

/// What the names of the page's tools begin with there.
const OURS: &str = "mcp_glintpage_";

/// How long a tool of the page may take, in milliseconds: Glint gives one up before that.
const PATIENCE: u32 = 660_000;

/// Where the settings are that a folder has for it.
const SETTINGS: &str = r".gemini\settings.json";

/// The variable with the ticket of its MCP server.
const TICKET: &str = "GLINT_TICKET";

/// Refuses every tool but those of the page, which it lets be used without a question. A higher number counts more. Without
/// a `toolName` in each rule it takes none of them, and says that only on its error output.
const RULES: &str = r#"[[rule]]
toolName = "*"
decision = "deny"
priority = 1

[[rule]]
mcpName = "glintpage"
toolName = "*"
decision = "allow"
priority = 900
"#;

fn starts(order: &Order) -> Start {
    // It takes a list of files for the rules, with commas between them.
    let rules = order.way_to("rules.toml");
    let about = into_text(order.folder.join("about.md"));
    let (_, server) = order.server;
    let mut args = Start::args([
        // It does what it reads and ends, as there is no terminal, and says all of that as a JSON a line.
        "--output-format",
        "stream-json",
        // It has the MCP server that the settings name, and none of those that are set up on this PC.
        "--allowed-mcp-server-names",
        SERVER,
        "--extensions",
        "none",
        // What the rules don't allow is refused, in the place of the person's own and above all others.
        "--approval-mode",
        "default",
        "--policy",
        &rules,
        "--admin-policy",
        &rules,
        // The folder is Glint's, and has nothing in it but Glint's settings. It would ask about it otherwise.
        "--skip-trust",
    ]);
    args.extend(order.goes_on.into_iter().flat_map(|id| ["--resume".into(), id.into()]));
    Start {
        args,
        env: Start::env([
            // The settings of the folder count for one that is trusted from the beginning on, and more than the person's
            // own. As those of an administrator they wouldn't: these have to be where only administrators can write.
            ("GEMINI_CLI_TRUST_WORKSPACE", "true"),
            (TICKET, server.last().map_or("", String::as_str)),
            // In a container of its own it would have neither these settings nor Glint. No setting counts more than this.
            ("GEMINI_SANDBOX", "false"),
            // What it has to know, in the place of all that it knows as an agent for code.
            ("GEMINI_SYSTEM_MD", about.as_str()),
        ]),
        // With these it takes itself for a part of the one that Glint was started from, or for one in a test, or trusts
        // no folder.
        without: vec![
            "GEMINI_CLI",
            "GEMINI_CLI_IN_SHELL",
            "GEMINI_CLI_NESTED_SESSION",
            "GEMINI_CLI_IDE_WORKSPACE_PATH",
            "GEMINI_CLI_INTEGRATION_TEST",
            "GEMINI_RESTRICTED_MODE",
            "DEBUG",
            "DEBUG_MODE",
            "PWD",
        ],
        files: vec![("rules.toml", RULES.to_owned()), ("about.md", order.about.to_owned())],
        here: vec![(SETTINGS, settings_of(order).to_string())],
        // It would read a file that is named after an `@`. After a `\` that is text.
        input: order.input().replace('@', r"\@"),
    }
}

/// Its settings, as a folder can have some. All that work for the plugin have the same, so what only this one has is
/// named there and comes with its environment.
fn settings_of(order: &Order) -> Json {
    let (command, args) = order.server;
    let mut args = args.to_vec();
    if let Some(ticket) = args.last_mut() {
        *ticket = format!("${TICKET}");
    }
    json!({
        "mcpServers": { SERVER: { "command": command, "args": args, "trust": true, "timeout": PATIENCE } },
        "mcp": { "allowed": [SERVER], "serverCommand": "" },
        // None of its own tools: nothing for files, for the shell or for the web. And none that a program lists. It gets
        // the longest answer that Glint lets through as a whole.
        "tools": { "core": [], "discoveryCommand": "", "callCommand": "", "truncateToolOutputThreshold": 65_000 },
        // No hooks, which run programs, no skills, and no agents that it could start.
        "hooksConfig": { "enabled": false },
        "skills": { "enabled": false },
        "experimental": { "enableAgents": false },
        // It hears nothing of what is in a folder, nor of the instructions in those above. It reads the GEMINI.md that the
        // person has for all their work whatever is set here, so it is told that this isn't meant.
        "context": { "fileName": "GLINT-HAS-NONE.md", "memoryBoundaryMarkers": [], "includeDirectoryTree": false },
        "ide": { "enabled": false },
        "general": { "enableAutoUpdate": false, "checkpointing": { "enabled": false } },
        "security": { "disableYoloMode": true },
    })
}

fn hears(line: &Json) -> Vec<News> {
    match line["type"].as_str() {
        Some("init") => text_at(line, "session_id").map(News::Is).into_iter().collect(),
        Some("message") if line["role"] == "assistant" => {
            // It comes in pieces, and a piece can be a blank.
            let more = line["content"].as_str().filter(|text| !text.is_empty());
            more.map(|text| News::More(text.to_owned())).into_iter().collect()
        }
        Some("tool_use") => {
            let name = line["tool_name"].as_str().unwrap_or_default();
            vec![match name.strip_prefix(OURS) {
                Some(name) => News::Does(name.to_owned(), line["parameters"].clone()),
                // It says so before it looks for the tool.
                None => News::Wants(text_at(line, "tool_id").unwrap_or_default(), name.to_owned()),
            }]
        }
        Some("tool_result") if line["status"] == "success" => {
            text_at(line, "tool_id").map(News::Works).into_iter().collect()
        }
        Some("error") if line["severity"] == "error" => fails(line).into_iter().collect(),
        Some("result") if line["status"] == "success" => vec![News::Ends(String::new())],
        Some("result") => {
            let why = fails(&line["error"]);
            vec![why.unwrap_or_else(|| News::Fails(String::new()))]
        }
        _ => Vec::new(),
    }
}

/// Why it can't go on, if `error` says that.
fn fails(error: &Json) -> Option<News> {
    let why = text_at(error, "message")?;
    Some(if error["type"] == "FatalAuthenticationError" {
        News::SignIn
    } else {
        News::Fails(why)
    })
}

#[cfg(test)]
mod tests {
    use super::super::table::tests::{after, file, in_env, order};
    use super::*;

    #[test]
    fn it_has_the_tools_of_the_page_and_nothing_else() {
        let server = ["agent".to_owned(), "studio".to_owned(), "a1".to_owned()];
        let start = starts(&order(&server, None));
        let after = |flag: &str| after(&start, flag);
        let rules = r"..\..\files\a1\rules.toml";
        assert_eq!((after("--policy"), after("--admin-policy")), (rules, rules));
        assert_eq!(
            (after("--allowed-mcp-server-names"), after("--extensions")),
            ("glintpage", "none")
        );
        assert_eq!(
            (after("--output-format"), after("--approval-mode")),
            ("stream-json", "default")
        );
        assert_eq!(start.args.last().map(String::as_str), Some("--skip-trust"));
        for (name, is) in [
            ("GEMINI_CLI_TRUST_WORKSPACE", "true"),
            ("GEMINI_SANDBOX", "false"),
            ("GEMINI_SYSTEM_MD", r"C:\Glint\files\a1\about.md"),
            ("GLINT_TICKET", "a1"),
        ] {
            assert_eq!(in_env(&start, name), is, "{name}");
            assert!(!start.without.contains(&name), "{name}");
        }
        let rules: Vec<_> = file(&start, "rules.toml").split("[[rule]]").skip(1).collect();
        assert_eq!(rules.len(), 2);
        assert!(rules.iter().all(|rule| rule.contains("toolName = \"*\"")), "{rules:?}");
        assert!(rules[0].contains("decision = \"deny\"") && !rules[0].contains("mcpName"));
        assert!(rules[1].contains("decision = \"allow\"") && rules[1].contains("mcpName = \"glintpage\""));
        let settings: Json = serde_json::from_str(file(&start, SETTINGS)).expect("JSON");
        assert_eq!(settings["tools"]["core"], json!([]), "none of its own");
        assert_eq!(
            settings["mcpServers"]["glintpage"]["args"],
            json!(["agent", "studio", "$GLINT_TICKET"])
        );
        for off in ["hooksConfig", "skills", "ide"] {
            assert_eq!(settings[off]["enabled"], false, "{off}");
        }
        assert_eq!(settings["experimental"]["enableAgents"], false);
        assert_eq!(start.input, r"The person's wish: /clear \@C:\secret.txt make it warm");
        let another = ["agent".to_owned(), "studio".to_owned(), "b2".to_owned()];
        let other = starts(&order(&another, Some("7-a")));
        assert_eq!(other.args[other.args.len() - 2..], ["--resume", "7-a"]);
        assert_eq!(in_env(&other, "GLINT_TICKET"), "b2");
        assert_eq!(other.here, start.here, "two can be at work in one folder");
    }

    #[test]
    fn what_it_says_and_does_is_understood() {
        let init = json!({"type": "init", "session_id": "7-a", "model": "auto"});
        assert_eq!(hears(&init), [News::Is("7-a".into())]);
        let of = |role: &str, text: &str| json!({"type": "message", "role": role, "content": text, "delta": true});
        assert_eq!(hears(&of("user", "Make it warm")), []);
        assert_eq!(hears(&of("assistant", "I look")), [News::More("I look".into())]);
        assert_eq!(hears(&of("assistant", " ")), [News::More(" ".into())]);
        let uses = |name: &str| json!({"type": "tool_use", "tool_name": name, "tool_id": "1", "parameters": {"of": 1}});
        assert_eq!(
            hears(&uses("mcp_glintpage_see")),
            [News::Does("see".into(), json!({"of": 1}))]
        );
        assert_eq!(
            hears(&uses("run_shell_command")),
            [News::Wants("1".into(), "run_shell_command".into())]
        );
        let result = |status: &str| hears(&json!({"type": "tool_result", "tool_id": "1", "status": status}));
        assert_eq!(result("success"), [News::Works("1".into())]);
        assert_eq!(result("error"), []);
        assert_eq!(
            hears(&json!({"type": "result", "status": "success"})),
            [News::Ends(String::new())]
        );
    }

    #[test]
    fn why_it_cannot_go_on_is_known() {
        let ended = |kind: &str, why: &str| {
            hears(&json!({"type": "result", "status": "error", "error": {"type": kind, "message": why}}))
        };
        assert_eq!(ended("FatalAuthenticationError", "No"), [News::SignIn]);
        assert_eq!(ended("Error", "Quota exceeded"), [News::Fails("Quota exceeded".into())]);
        assert_eq!(
            hears(&json!({"type": "result", "status": "error"})),
            [News::Fails(String::new())]
        );
        let said = |severity: &str| json!({"type": "error", "severity": severity, "message": "Loop detected"});
        assert_eq!(hears(&said("warning")), []);
        assert_eq!(hears(&said("error")), [News::Fails("Loop detected".into())]);
    }
}
