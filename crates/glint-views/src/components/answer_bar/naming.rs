//! The name box, kept in step with the rows of the list.
//!
//! What is selected puts its name in the box, and what is typed to open something selects the first row that starts with
//! it, with the rest of the name after it. Either way the box stands for the rows selected, and they are the answer by
//! their paths: in a search's results a name alone says too little. A name that is typed to save a file under, or that
//! no row has, stands for itself.

use super::AnswerBar;
use super::answering::Step;
use crate::components::menus::is_disk_folder;
use crate::components::seen_listing::SeenListing;
use crate::explorer::{Explorer, Tab};
use crate::i18n::{self, Separator};
use crate::kit::prelude::*;
use crate::kit::{isolate_name, rtl_line};
use crate::t;
use glint_core::file_dialog::Asked;
use glint_model::entries::FileEntry;
use glint_model::file_dialog::{Chosen, FileKind, OwnName, Refused, Wants, completed, taken, typed_on};
use glint_model::format::{format_size, plural};
use glint_model::location::Location;
use glint_model::paths::{extension_start, into_text, is_shadow_path};
use std::path::{Path, PathBuf};

/// The name box and what it stands for.
pub(super) struct Naming {
    pub(super) input: Entity<InputState>,
    /// What the box says, as the strip knows it.
    text: String,
    /// What of it was typed: without the rest of a name that the strip put after it.
    typed: String,
    /// The box stands for the rows that are selected.
    of_rows: bool,
    /// The name of the file to save.
    own: OwnName,
    /// What the selected rows said last.
    chosen: Chosen,
    /// Whether any row is selected.
    any: bool,
    /// How much the files selected take.
    weight: u64,
    /// Where the list is.
    place: Location,
    /// What the empty box says.
    hint: SharedString,
    /// Why what was typed is no answer.
    refused: Option<SharedString>,
    /// Whether a file of the name is there already, and what that was looked up for.
    taken: bool,
    looked: Option<(SeenListing, String, FileKind)>,
}

impl Naming {
    pub(super) fn new(asked: &Asked, window: &mut Window, cx: &mut Context<AnswerBar>) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |input, cx| input.set_value(asked.name.clone(), window, cx));
        Self {
            input,
            text: asked.name.clone(),
            typed: asked.name.clone(),
            of_rows: false,
            own: OwnName::new(&asked.name),
            chosen: Chosen::Nothing,
            any: false,
            weight: 0,
            place: Location::Place(glint_model::location::Place::ThisPc),
            hint: SharedString::default(),
            refused: None,
            taken: false,
            looked: None,
        }
    }

    pub(super) fn focus(&self, wants: Wants, window: &mut Window, cx: &mut App) {
        let stem = (wants == Wants::Save).then(|| extension_start(&self.text, false));
        let end = stem.flatten().unwrap_or(self.text.len());
        self.input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.set_selected_range(0..end, cx);
        });
    }

    /// The caret may have left the rest of a name that the strip put after what was typed: all of it counts as typed
    /// then, and taking a letter off it doesn't put that letter back.
    pub(super) fn caret_moved(&mut self, cx: &App) {
        if self.typed != self.text {
            let input = self.input.read(cx);
            if input.selected_range().is_empty() && input.value().as_ref() == self.text {
                self.typed.clone_from(&self.text);
            }
        }
    }

    /// What the box says.
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// Whether the box stands for the rows that are selected.
    pub(super) fn is_of_rows(&self) -> bool {
        self.of_rows
    }

    /// Whether any row is selected, be it one the dialog doesn't ask for.
    pub(super) fn has_selected(&self) -> bool {
        self.any
    }

    /// Whether more is selected than the program takes.
    pub(super) fn is_too_many(&self) -> bool {
        self.chosen == Chosen::TooMany
    }

    /// What the empty box says, for tests.
    #[cfg(test)]
    pub(super) fn hint(&self) -> &SharedString {
        &self.hint
    }

    /// Puts `text` in the box.
    fn put(&mut self, text: &str, window: &mut Window, cx: &mut Context<AnswerBar>) {
        if self.text != text {
            self.input
                .update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
            text.clone_into(&mut self.text);
        }
        text.clone_into(&mut self.typed);
    }

    /// The box says `name`, which the program made of the one that was in it.
    pub(super) fn renamed(&mut self, name: &str, window: &mut Window, cx: &mut Context<AnswerBar>) {
        self.own = OwnName::new(name);
        self.put(name, window, cx);
    }
}

/// What the line between the strip's two ends says.
pub(super) struct Note {
    pub(super) words: SharedString,
    /// It says why something is no answer.
    pub(super) wrong: bool,
}

impl AnswerBar {
    /// The program's own dialog has `name` in its box. When that isn't the one it came with, the person typed it there
    /// before this window was up, and it goes in front of what was typed here since. Nothing changes any more once a row
    /// was chosen or the answer is on its way.
    pub fn typed_before(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let given = self.asked.name.as_str();
        let chose = self.naming.of_rows && self.naming.typed == self.naming.text;
        if name == given || chose || !matches!(self.step, Step::Naming) {
            return;
        }
        let since = if self.naming.typed == given {
            ""
        } else {
            self.naming.typed.as_str()
        };
        let (text, caret) = typed_on(given, name, since);
        self.naming.input.update(cx, |input, cx| {
            input.set_value(text, window, cx);
            input.set_selected_range(caret..caret, cx);
        });
        self.typed(window, cx);
    }

    /// The text in the box was changed by hand.
    pub(super) fn typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.naming.input.clone();
        let text = input.read(cx).value().to_string();
        // Only a name that is being written is completed: not one that is being deleted, which then is how the one
        // before it began, nor one that is changed in its middle or put together from an input method's letters.
        let grows = text.len() > self.naming.typed.len() && text.starts_with(&self.naming.typed);
        let writes = (grows || !self.naming.text.starts_with(&text))
            && input.read(cx).cursor() == text.len()
            && input
                .update(cx, |input, cx| input.marked_text_range(window, cx))
                .is_none();
        self.naming.text.clone_from(&text);
        self.naming.typed.clone_from(&text);
        self.naming.refused = None;
        self.naming.of_rows = false;
        if self.saves() {
            self.naming.own.typed(&text);
            self.select(None, cx);
        } else {
            self.complete(&text, writes, window, cx);
        }
        self.look(cx);
        self.hint(window, cx);
        cx.notify();
    }

    /// Selects the row that `text` is meant for, if there is one, and when it `writes` a name puts the rest after it.
    fn complete(&mut self, text: &str, writes: bool, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.explorer.read(cx).active_tab().and_then(|tab| {
            let (at, rest) = completed(text, tab.rows.iter())?;
            let row = tab.rows.get(at).filter(|_| writes || rest.is_empty())?;
            Some((row.path.clone(), rest.to_owned()))
        });
        let Some((path, rest)) = found else {
            self.select(None, cx);
            return;
        };
        if !rest.is_empty() {
            let whole = format!("{text}{rest}");
            self.naming.input.update(cx, |input, cx| {
                input.set_value(whole.clone(), window, cx);
                input.set_selected_range(text.len()..whole.len(), cx);
            });
            self.naming.text = whole;
        }
        self.select(Some(&path), cx);
        self.naming.of_rows = true;
    }

    /// Selects just the row of `path`, or none, as the strip's own doing: the box stays as it is.
    pub(super) fn select(&mut self, path: Option<&Path>, cx: &mut Context<Self>) {
        self.explorer.update(cx, |explorer, cx| explorer.select_only(path, cx));
        (self.naming.chosen, self.naming.any) = self.selected_says(cx);
        self.naming.weight = 0;
    }

    /// Keeps the box in step with the list, after something in it changed.
    pub(super) fn follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let place = self.explorer.read(cx).current_location().clone();
        let moved = place != self.naming.place;
        let (chosen, any) = self.selected_says(cx);
        self.naming.any = any;
        if moved || chosen != self.naming.chosen {
            self.naming.place = place;
            self.naming.refused = None;
            if matches!(self.step, Step::Replaces(_)) {
                self.keep_file(window, cx);
            }
            self.name_selected(chosen, window, cx);
        }
        self.look(cx);
        self.hint(window, cx);
        cx.notify();
    }

    /// Puts what the selected rows say in the box. When none say anything any more, what they said goes out of it, and
    /// the name of the file to save comes back.
    fn name_selected(&mut self, chosen: Chosen, window: &mut Window, cx: &mut Context<Self>) {
        let naming = &mut self.naming;
        let text = match &chosen {
            Chosen::Nothing if !naming.of_rows => {
                naming.chosen = chosen;
                return;
            }
            Chosen::Nothing if self.asked.wants == Wants::Save => naming.own.back().to_owned(),
            Chosen::Named(name) => {
                naming.own.keep();
                name.clone()
            }
            Chosen::Nothing | Chosen::Many(_) | Chosen::TooMany => String::new(),
        };
        naming.of_rows = chosen != Chosen::Nothing;
        naming.chosen = chosen;
        naming.put(&text, window, cx);
        self.naming.weight = self.with_selected(cx, |selected| {
            selected.iter().filter(|entry| !entry.dir).map(|file| file.size).sum()
        });
    }

    /// Gives the box back the name of the file to save, and empties it in another dialog: nothing is selected, and what
    /// was typed is done with.
    pub(super) fn forget_typed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.select(None, cx);
        let text = if self.saves() {
            self.naming.own.back().to_owned()
        } else {
            String::new()
        };
        self.naming.of_rows = false;
        self.naming.put(&text, window, cx);
        self.look(cx);
    }

    /// What the selected rows say, and whether there are any.
    fn selected_says(&self, cx: &App) -> (Chosen, bool) {
        self.with_selected(cx, |selected| (self.asked.wants.chosen(selected), !selected.is_empty()))
    }

    /// What `look` makes of the rows that are selected.
    fn with_selected<T>(&self, cx: &App, look: impl FnOnce(&[&FileEntry]) -> T) -> T {
        let explorer = self.explorer.read(cx);
        let selected = explorer.active_tab().map(|tab| tab.rows.chosen(&tab.selection));
        look(&selected.unwrap_or_default())
    }

    /// The first row that is selected of those the dialog asks for.
    pub(super) fn first_selected(&self, cx: &App) -> Option<PathBuf> {
        let folders = self.asked.wants == Wants::Folder;
        self.with_selected(cx, |selected| {
            let mut asked_for = selected.iter().filter(|entry| entry.dir == folders);
            asked_for.next().map(|entry| entry.path.clone())
        })
    }

    /// The folder the list shows, when a file can be saved there and opened from there by name.
    pub(super) fn folder(&self, cx: &App) -> Option<String> {
        folder_shown(self.explorer.read(cx))
    }

    /// Looks whether saving under the name in the box replaces a file of the folder shown.
    fn look(&mut self, cx: &App) {
        if !self.saves() {
            return;
        }
        let kind = self.kinds.of_names(Wants::Save);
        let explorer = self.explorer.read(cx);
        let listing = folder_shown(explorer)
            .and_then(|_| explorer.active_tab())
            .filter(|tab| tab.find.is_none())
            .and_then(Tab::shared_entries);
        let Some(entries) = listing else {
            self.naming.taken = false;
            self.naming.looked = None;
            return;
        };
        let text = &self.naming.text;
        let same = |(seen, name, of): &(SeenListing, String, FileKind)| seen.is(&entries) && name == text && of == kind;
        if self.naming.looked.as_ref().is_some_and(same) {
            return;
        }
        self.naming.taken = taken(text, kind, &entries).is_some();
        self.naming.looked = Some((SeenListing::of(&entries), text.clone(), kind.clone()));
    }

    /// Has the empty box say what belongs in it, or how many files are selected.
    fn hint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let hint = match (&self.naming.chosen, self.asked.wants) {
            (Chosen::Many(files), _) => plural(*files, "file").into(),
            (_, Wants::Folder) => {
                let explorer = self.explorer.read(cx);
                match folder_shown(explorer) {
                    Some(_) => explorer.tab_name(explorer.current_location()).into(),
                    None => t!("Folder name"),
                }
            }
            _ => t!("File name"),
        };
        if self.naming.hint != hint {
            self.naming.hint = hint.clone();
            self.naming
                .input
                .update(cx, |input, cx| input.set_placeholder(hint, window, cx));
        }
    }

    /// Says why what was typed is no answer, and selects it to be typed over.
    pub(super) fn refuse(&mut self, refused: &Refused, window: &mut Window, cx: &mut Context<Self>) {
        let name = |name: &str| isolate_name(name.to_owned());
        let words = match refused {
            Refused::NoFile(file) => t!("There is no file called {name}", name = name(file)),
            Refused::NoFolder(folder) => t!("There is no folder called {name}", name = name(folder)),
            Refused::BadName(file) => t!("A file can't be called {name}", name = name(file)),
            Refused::OneOnly => only_one(self.asked.wants),
            Refused::NotHere => match self.asked.wants {
                Wants::Open { .. } => t!("There is no file called {name}", name = name(&self.naming.text)),
                Wants::Folder => t!(
                    "This place isn't a folder that {program} can use",
                    program = self.program()
                ),
                Wants::Save => t!("A file can't be saved here: choose a folder first"),
            },
        };
        self.say_wrong(words, cx);
        self.naming.focus(Wants::Open { several: false }, window, cx);
    }

    /// Says `words`, why there is no answer yet, until something changes.
    pub(super) fn say_wrong(&mut self, words: SharedString, cx: &mut Context<Self>) {
        self.naming.refused = Some(words);
        cx.notify();
    }

    /// What the program that asks is called, for a line of words.
    pub(super) fn program(&self) -> SharedString {
        if self.asked.program_title.is_empty() {
            t!("The program")
        } else {
            isolate_name(self.asked.program_title.clone())
        }
    }

    /// What the line between the strip's two ends says while the answer is named.
    pub(super) fn naming_note(&self) -> Option<Note> {
        let naming = &self.naming;
        let quiet = |words| Note { words, wrong: false };
        if let Some(words) = naming.refused.clone() {
            return Some(Note { words, wrong: true });
        }
        match &naming.chosen {
            Chosen::TooMany => Some(quiet(only_one(self.asked.wants))),
            Chosen::Many(files) => Some(quiet(self.weighed(*files))),
            Chosen::Named(names) if names.starts_with('"') => Some(quiet(self.weighed(names.matches('"').count() / 2))),
            Chosen::Named(_) | Chosen::Nothing => {
                naming.taken.then(|| quiet(t!("A file with this name is here already")))
            }
        }
    }

    /// "3 files · 12 MB".
    fn weighed(&self, files: usize) -> SharedString {
        let facts = [plural(files, "file"), format_size(self.naming.weight)];
        rtl_line(i18n::join(&facts, Separator::Dot))
    }
}

/// That more was chosen than the program takes.
fn only_one(wants: Wants) -> SharedString {
    if wants == Wants::Folder {
        t!("Only one folder can be chosen here")
    } else {
        t!("Only one file can be opened here")
    }
}

/// The folder that `explorer` shows, as text, when it is one on a disk that takes files: not a place Glint lists itself,
/// nor somewhere in an archive or a previous version.
fn folder_shown(explorer: &Explorer) -> Option<String> {
    let place = explorer.current_location();
    let takes = is_disk_folder(place) && explorer.archive_of(None).is_none();
    let text = takes.then(|| into_text(place.to_path_buf()))?;
    (!is_shadow_path(&text)).then_some(text)
}
