//! What the tests have in common: a window with a folder, and a Git that is made up.

use crate::plugin;
use glint_plugin::test::{Played, Started, Window};
use serde_json::{Value as Json, json};

/// What the plugin may do, as its `plugin.json` says it.
pub(crate) fn may() -> Json {
    json!([{ "run": ["git"] }, { "read": "chosen" }, { "write": "beside" }, { "agents": true }])
}

/// A window with the folder `D:\Site`.
pub(crate) struct Made {
    /// The window.
    pub(crate) window: Window,
}

impl Made {
    /// The folder has these files, and each has its own name in it.
    pub(crate) fn with(names: &[&str]) -> Self {
        let window = Window::open(plugin(), &may(), json!({}));
        for name in names {
            let path = format!("D:\\Site\\{name}");
            window.around.files.borrow_mut().add(&path, *name);
        }
        Self { window }
    }

    /// From now on this answers for Git. Its settings aren't among the arguments: these begin with the command.
    pub(crate) fn git(&self, mut answers: impl FnMut(&[&str], &Started) -> Played + 'static) {
        let mut programs = self.window.around.programs.borrow_mut();
        programs.add("git", move |started, _| {
            answers(&without_settings(&started.args), started)
        });
    }

    /// The commands that Git was asked for since the last time.
    pub(crate) fn asked(&self) -> Vec<String> {
        let started = std::mem::take(&mut self.window.around.programs.borrow_mut().started);
        let commands = started
            .iter()
            .map(|(_, started)| without_settings(&started.args).join(" "));
        commands
            .map(|command| command.split(' ').next().unwrap_or_default().to_owned())
            .collect()
    }
}

/// The arguments from the command on.
pub(crate) fn without_settings(args: &[String]) -> Vec<&str> {
    let mut rest = args;
    while let [first, others @ ..] = rest {
        match &**first {
            "-c" => rest = others.get(1..).unwrap_or_default(),
            "--version" => break,
            option if option.starts_with('-') => rest = others,
            _ => break,
        }
    }
    rest.iter().map(|arg| &**arg).collect()
}

/// Words as Git writes them with "-z": a NUL ends each.
pub(crate) fn ended(words: &[&str]) -> String {
    words.iter().flat_map(|word| [*word, "\0"]).collect()
}
