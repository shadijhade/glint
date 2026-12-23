//! Which plugins there are, for all that has something of theirs: the menus and the palette, the views of a file, the
//! columns and marks of a list, and the sidebar.

use super::backend;
use crate::kit::prelude::*;
use crate::persistence;
use glint_core::plugins::{Question, Usable};
use glint_model::plugins::value::Kind;
use glint_model::plugins::{Agreed, Column, OfPlugin, Plugin};
use std::collections::BTreeMap;
use std::sync::Arc;

/// The plugins that can be used, as they were read last, and what the person agreed to with them. Nothing waits for a
/// read: until it is in, there is what was there before.
#[derive(Default)]
pub(crate) struct Known {
    /// By name.
    plugins: Arc<[Plugin]>,
    /// Whether what runs their code is here.
    has_engine: bool,
    agreed: BTreeMap<String, Agreed>,
    /// Whether they were read at all.
    is_read: bool,
    reads: Option<Task<()>>,
    /// Whether what is being read can be too old already.
    is_late: bool,
}

impl Known {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        let mut known = Self::default();
        known.look_again(cx);
        known
    }

    /// These `plugins`, with what was `agreed` to.
    #[cfg(test)]
    pub(crate) fn of(plugins: Vec<Plugin>, agreed: BTreeMap<String, Agreed>) -> Self {
        Self {
            plugins: plugins.into(),
            has_engine: true,
            agreed,
            is_read: true,
            ..Self::default()
        }
    }

    pub(crate) fn plugins(&self) -> &Arc<[Plugin]> {
        &self.plugins
    }

    /// Whether the page of the command `label` of the plugin called `id` belongs beside the files.
    pub(crate) fn is_beside(&self, id: &str, label: &str) -> bool {
        let plugin = self.plugins.iter().find(|plugin| plugin.id == id);
        let mut commands = plugin.into_iter().flat_map(|plugin| &plugin.commands);
        commands.any(|command| command.is_beside && command.command.label == label)
    }

    /// Whether what runs the code of plugins is here, or nobody knows yet.
    pub(crate) fn has_engine(&self) -> bool {
        self.has_engine || !self.is_read
    }

    /// Whether some plugin has code that nothing here runs.
    pub(crate) fn lacks_engine(&self) -> bool {
        self.is_read && !self.has_engine && self.plugins.iter().any(|plugin| plugin.main.is_some())
    }

    /// Whether `plugin` would have to wait for what runs its code, as far as anybody knows.
    pub(crate) fn needs_engine(&self, plugin: &Plugin) -> bool {
        self.is_read && !self.has_engine && plugin.main.is_some()
    }

    /// Whether there is nothing any more to ask the person with `question`: they agreed, and what runs the plugin is here.
    pub(crate) fn has_agreed(&self, question: &Question) -> bool {
        let agreed = self.agreed.get(&question.plugin.id);
        let is_agreed = agreed.is_some_and(|agreed| agreed.covers(&question.now));
        is_agreed && (self.has_engine || !question.needs_engine)
    }

    /// Whether the person agreed to all that `plugin` asks for. Only a look at its files tells whether it is still the
    /// plugin that they agreed to, and glint-core has that before each run.
    pub(crate) fn is_agreed(&self, plugin: &Plugin) -> bool {
        let agreed = self.agreed.get(&plugin.id);
        agreed.is_some_and(|agreed| agreed.is_enough_for(plugin))
    }

    /// Whether `plugin` can do something by itself: the person agreed to it, and there is what runs it.
    pub(crate) fn may_run(&self, plugin: &Plugin) -> bool {
        self.is_agreed(plugin) && !self.needs_engine(plugin)
    }

    /// Whether the plugin of this `id` is there, and switched on.
    pub(crate) fn has(&self, id: &str) -> bool {
        self.plugins.iter().any(|plugin| plugin.id == id)
    }

    /// Whether the plugin of this `id` is there and can do something by itself.
    pub(crate) fn runs(&self, id: &str) -> bool {
        self.plugins
            .iter()
            .any(|plugin| plugin.id == id && self.may_run(plugin))
    }

    /// The plugins that the person makes, by their ids in the order of the alphabet. One of them may be none that can be
    /// used at the moment.
    pub(crate) fn in_making(&self) -> Vec<String> {
        let made = self.agreed.iter().filter(|(_, agreed)| agreed.in_making);
        made.map(|(id, _)| id.clone()).collect()
    }

    /// The column of a list that `of` names, and the plugin that it is of.
    pub(crate) fn column(&self, of: OfPlugin) -> Option<(&Plugin, &Column)> {
        let plugin = self.plugins.iter().find(|plugin| plugin.id == of.plugin())?;
        let column = plugin.columns.iter().find(|column| column.label == of.label())?;
        Some((plugin, column))
    }

    /// Whether there is such a column, or nobody knows yet.
    pub(crate) fn may_have(&self, column: OfPlugin) -> bool {
        !self.is_read || self.column(column).is_some()
    }

    /// What the `column` is called in the interface's language, and what its values are.
    pub(crate) fn about(&self, column: OfPlugin) -> (SharedString, Kind) {
        match self.column(column) {
            Some((plugin, about)) => (plugin.say(&about.label).to_owned().into(), about.kind),
            None => (column.label().into(), Kind::default()),
        }
    }

    fn has_read(&mut self, usable: Usable, cx: &mut Context<Self>) {
        let is_new = !self.is_read || self.has_engine != usable.has_engine || *self.plugins != *usable.plugins;
        if is_new {
            (self.has_engine, self.is_read) = (usable.has_engine, true);
            self.plugins = usable.plugins.into();
            cx.notify();
        }
    }

    /// Reads them again in the background, and what was agreed to at once.
    pub(crate) fn look_again(&mut self, cx: &mut Context<Self>) {
        let agreed = persistence::app(cx).map(|app| app.allowed_plugins.clone());
        let agreed = agreed.unwrap_or_default();
        if self.agreed != agreed {
            self.agreed = agreed;
            cx.notify();
        }
        self.is_late = self.reads.is_some();
        if self.is_late {
            return;
        }
        let reading = backend(cx).usable();
        self.reads = Some(cx.spawn(async move |this, cx| {
            let read = reading.await;
            this.update(cx, |known, cx| {
                known.reads = None;
                match read {
                    Ok(usable) => known.has_read(usable, cx),
                    // They stay as they were.
                    Err(error) => glint_core::crash::note(format_args!("couldn't read the plugins: {error}")),
                }
                if known.is_late {
                    known.look_again(cx);
                }
            })
            .ok();
        }));
    }
}
