//! The programs with an agent in them that the person connects by hand: what each of them has to be told, and where that
//! goes.

use crate::making::js;
use serde_json::{Value as Json, json};

/// What an agent starts to get to the studio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Way {
    /// The program.
    pub command: String,
    /// What it is given.
    pub args: Vec<String>,
}

/// A program that the person connects.
pub struct Program {
    /// What it is known by.
    pub id: &'static str,
    /// What it is called, in each language the same. The one without a name stands for all others.
    pub name: Option<&'static str>,
    /// The file that the text goes into.
    pub file: Option<&'static str>,
    /// What one chooses there to have that file opened.
    pub menu: Option<&'static str>,
    /// What the text is written in: "json" or "toml". Without it, it is typed in a terminal.
    pub language: Option<&'static str>,
    write: fn(&Way) -> String,
}

impl Program {
    /// The text that leads it to the studio by this `way`.
    #[must_use]
    pub fn write(&self, way: &Way) -> String {
        (self.write)(way)
    }
}

/// For how many seconds a tool can take, where one has to say that: the person may think about what they choose.
const PATIENCE: u32 = 600;

fn servers(server: &Json) -> String {
    js::stringify_pretty(&json!({ "mcpServers": { "theme-studio": server } }), 2)
}

/// What most of them have in their settings.
fn usual(Way { command, args }: &Way) -> String {
    servers(&json!({ "command": command, "args": args }))
}

/// What is typed in a terminal: the words by which a program takes something in, and what that is.
fn typed(takes: &str, Way { command, args }: &Way) -> String {
    format!("{takes} \"{command}\" {}", args.join(" "))
}

/// All of them.
pub static PROGRAMS: [Program; 9] = [
    Program {
        id: "claude-desktop",
        name: Some("Claude Desktop"),
        file: Some(r"%APPDATA%\Claude\claude_desktop_config.json"),
        menu: Some("Settings > Developer > Edit Config"),
        language: Some("json"),
        write: usual,
    },
    Program {
        id: "claude-code",
        name: Some("Claude Code"),
        file: None,
        menu: None,
        language: None,
        write: |way| typed("claude mcp add --scope user theme-studio", way),
    },
    Program {
        id: "codex",
        name: Some("Codex"),
        file: Some(r"%USERPROFILE%\.codex\config.toml"),
        menu: None,
        language: Some("toml"),
        write: |Way { command, args }| {
            let command = js::stringify(&json!(command));
            let args = js::stringify(&json!(args));
            format!("[mcp_servers.theme-studio]\ncommand = {command}\nargs = {args}\ntool_timeout_sec = {PATIENCE}")
        },
    },
    Program {
        id: "cursor",
        name: Some("Cursor"),
        file: Some(r"%USERPROFILE%\.cursor\mcp.json"),
        menu: None,
        language: Some("json"),
        write: usual,
    },
    Program {
        id: "gemini",
        name: Some("Gemini CLI"),
        file: None,
        menu: None,
        language: None,
        write: |way| {
            let patience = PATIENCE * 1000;
            typed(
                &format!("gemini mcp add --scope user --timeout {patience} theme-studio"),
                way,
            )
        },
    },
    Program {
        id: "antigravity",
        name: Some("Antigravity"),
        file: Some(r"%USERPROFILE%\.gemini\config\mcp_config.json"),
        menu: None,
        language: Some("json"),
        write: usual,
    },
    Program {
        id: "opencode",
        name: Some("opencode"),
        file: None,
        menu: None,
        language: None,
        // PowerShell can keep a -- to itself that has no quotes.
        write: |way| typed("opencode mcp add theme-studio --global \"--\"", way),
    },
    Program {
        id: "vs-code",
        name: Some("VS Code"),
        file: Some(r"%USERPROFILE%\.copilot\mcp-config.json"),
        menu: None,
        language: Some("json"),
        write: |Way { command, args }| {
            servers(&json!({ "type": "stdio", "command": command, "args": args, "tools": ["*"] }))
        },
    },
    Program {
        id: "other",
        name: None,
        file: None,
        menu: None,
        language: Some("json"),
        write: usual,
    },
];
