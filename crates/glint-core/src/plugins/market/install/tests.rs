use super::super::tests::list_of;
use super::*;
use crate::plugins::{Found, list_in, ready};
use crate::testing::Scratch;
use glint_model::plugins::Plugin;
use glint_model::plugins::market::Origin;
use glint_win::files::make_junction;
use serde_json::{Value as Json, json};
use std::sync::Mutex;

/// A folder of plugins, with a bin beside it.
struct Plugins {
    scratch: Scratch,
    recycled: Mutex<Vec<PathBuf>>,
}

impl Plugins {
    fn new(name: &str) -> Self {
        let scratch = Scratch::new(&format!("market-{name}"));
        fs::create_dir_all(scratch.path().join("plugins")).unwrap();
        Self {
            scratch,
            recycled: Mutex::default(),
        }
    }

    fn folder(&self) -> PathBuf {
        self.scratch.path().join("plugins")
    }

    fn place(&self) -> Place {
        Place::of(&self.folder(), "desk")
    }

    /// Puts the version of the plugin "desk" with this manifest and these files there, `over` what may be.
    ///
    /// # Errors
    ///
    /// As an install.
    fn put(&self, manifest: &Json, files: &[(&str, &str)], over: Over) -> Result<Agreed, Error> {
        let (list, zip) = list_of("desk", manifest, files);
        let release = Index::read(&list.to_string()).unwrap().offers.remove(0).release;
        self.place().put(&release, zip, over, |folder| self.recycle(folder))
    }

    /// Puts a version there that has nothing but its manifest and `main.js`.
    ///
    /// # Errors
    ///
    /// As an install.
    fn put_version(&self, version: &str, over: Over) -> Result<Agreed, Error> {
        self.put(
            &json!({"name": "Desk", "version": version}),
            &[("main.js", version)],
            over,
        )
    }

    /// Moves the folder at `folder` to the bin beside the plugins.
    ///
    /// # Errors
    ///
    /// When it can't be moved.
    fn recycle(&self, folder: PathBuf) -> Result<(), Error> {
        let mut recycled = self.recycled.lock().unwrap();
        fs::rename(&folder, self.scratch.path().join(format!("bin {}", recycled.len())))?;
        recycled.push(folder);
        Ok(())
    }

    fn recycled(&self) -> usize {
        self.recycled.lock().unwrap().len()
    }

    fn read(&self, path: &str) -> Option<String> {
        fs::read_to_string(self.folder().join("desk").join(path)).ok()
    }

    /// The one plugin there is.
    fn found(&self) -> Option<Found> {
        let mut found = list_in(&self.folder()).unwrap();
        assert!(found.len() < 2, "{found:?}");
        found.pop()
    }

    /// What is in Glint's own folder there.
    fn own(&self) -> Vec<String> {
        let entries = fs::read_dir(self.folder().join(OWN)).unwrap();
        let name = |entry: io::Result<fs::DirEntry>| entry.unwrap().file_name().into_string().unwrap();
        entries.map(name).collect()
    }
}

fn version(text: &str) -> Version {
    Version::read(text).unwrap()
}

#[test]
fn a_plugin_takes_its_place_and_is_known_to_be_from_the_marketplace() {
    let plugins = Plugins::new("place");
    plugins.put_version("1.0.0", Over::Nothing).unwrap();
    assert_eq!(plugins.read("main.js").as_deref(), Some("1.0.0"));
    let found = plugins.found().unwrap();
    assert_eq!(found.origin, Origin::Market(version("1.0.0")));
    assert_eq!(found.taken_back, None);
    assert_eq!(found.name(), "Desk");
    assert_eq!(plugins.own(), ["desk.json"]);
}

#[test]
fn what_was_agreed_to_with_an_install_is_not_asked_about_again() {
    let plugins = Plugins::new("agreed");
    let manifest = json!({
        "name": "Desk",
        "version": "1.0.0",
        "main": "main.js",
        "may": [{"read": "chosen", "why": "To read."}],
        "commands": [{"label": "Read", "call": "read"}, {"label": "Start", "run": "{plugin}/start.exe"}],
    });
    let files = [("main.js", "code"), ("start.exe", "program")];
    let agreed = plugins.put(&manifest, &files, Over::Nothing).unwrap();
    // It starts a program, so what is in its files is agreed to as well.
    assert!(agreed.files.is_some());
    for label in ["Read", "Start"] {
        let find = |plugin: &Plugin| plugin.command(label).cloned();
        let ready = ready(&plugins.folder(), "desk", Some(agreed.clone()), find, |_| false);
        let ready = ready.unwrap();
        assert!(ready.is_ok(), "{label} asks");
    }
}

#[test]
fn a_later_version_takes_the_place_of_one_that_nobody_changed() {
    let plugins = Plugins::new("update");
    let first = json!({"name": "Desk", "version": "1.0.0"});
    plugins
        .put(&first, &[("main.js", "1.0.0"), ("old.js", "")], Over::Nothing)
        .unwrap();
    plugins.put_version("1.1.0", Over::Unchanged).unwrap();
    assert_eq!(plugins.read("main.js").as_deref(), Some("1.1.0"));
    assert_eq!(plugins.read("old.js"), None);
    assert_eq!(plugins.found().unwrap().origin, Origin::Market(version("1.1.0")));
    assert_eq!(plugins.recycled(), 0);
    assert_eq!(plugins.own(), ["desk.json"]);
}

#[test]
fn what_somebody_changed_is_only_replaced_when_they_say_so() {
    let plugins = Plugins::new("changed");
    plugins.put_version("1.0.0", Over::Nothing).unwrap();
    fs::write(plugins.folder().join("desk/main.js"), "mine").unwrap();
    assert!(matches!(
        plugins.put_version("1.1.0", Over::Unchanged),
        Err(Error::Changed)
    ));
    assert_eq!(plugins.read("main.js").as_deref(), Some("mine"));

    plugins.put_version("1.1.0", Over::Changed).unwrap();
    assert_eq!(plugins.read("main.js").as_deref(), Some("1.1.0"));
    assert_eq!(*plugins.recycled.lock().unwrap(), [plugins.folder().join("desk")]);
    let kept = fs::read_to_string(plugins.scratch.path().join("bin 0").join("main.js"));
    assert_eq!(kept.unwrap(), "mine");
}

#[test]
fn a_folder_that_is_not_from_the_marketplace_is_left_alone() {
    let plugins = Plugins::new("own");
    fs::create_dir(plugins.folder().join("desk")).unwrap();
    fs::write(plugins.folder().join("desk/plugin.json"), "{}").unwrap();
    for over in [Over::Nothing, Over::Unchanged, Over::Changed] {
        let ended = plugins.put_version("1.0.0", over);
        assert!(
            matches!(&ended, Err(Error::Taken(id)) if id == "desk"),
            "{over:?}: {ended:?}"
        );
    }
    assert_eq!(plugins.found().unwrap().origin, Origin::Folder);
    assert_eq!(plugins.recycled(), 0);
}

#[test]
fn a_zip_with_something_else_than_the_list_says_changes_nothing() {
    let plugins = Plugins::new("else");
    let release_of = |manifest: &Json| {
        let (list, zip) = list_of("desk", manifest, &[("main.js", "another")]);
        (Index::read(&list.to_string()).unwrap().offers.remove(0).release, zip)
    };
    let (listed, _) = release_of(&json!({"name": "Desk", "version": "1.1.0"}));
    // It asks for more than the person was shown.
    let more = json!({"name": "Desk", "version": "1.1.0", "may": [{"write": "beside", "why": "To write."}]});
    let (_, zip) = release_of(&more);
    let put = |over| {
        plugins
            .place()
            .put(&listed, zip.clone(), over, |folder| plugins.recycle(folder))
    };
    assert!(matches!(put(Over::Nothing), Err(Error::NotAsListed)));
    assert_eq!(plugins.found(), None);
    assert_eq!(plugins.own(), [""; 0]);

    plugins.put_version("1.0.0", Over::Nothing).unwrap();
    assert!(matches!(put(Over::Unchanged), Err(Error::NotAsListed)));
    assert_eq!(plugins.read("main.js").as_deref(), Some("1.0.0"));
    assert_eq!(plugins.found().unwrap().origin, Origin::Market(version("1.0.0")));
    assert_eq!(plugins.own(), ["desk.json"]);
}

#[test]
fn a_plugin_that_cannot_take_its_place_leaves_the_one_that_is_there() {
    let plugins = Plugins::new("held");
    plugins.put_version("1.0.0", Over::Nothing).unwrap();
    // Somebody has a file of it open, so its folder can't be moved.
    let held = fs::File::open(plugins.folder().join("desk/main.js")).unwrap();
    assert!(matches!(
        plugins.put_version("1.1.0", Over::Unchanged),
        Err(Error::InUse(_))
    ));
    drop(held);
    assert_eq!(plugins.read("main.js").as_deref(), Some("1.0.0"));
    assert_eq!(plugins.found().unwrap().origin, Origin::Market(version("1.0.0")));
    assert_eq!(plugins.own(), ["desk.json"]);
}

#[test]
fn a_removed_plugin_can_be_had_again_from_somewhere() {
    let plugins = Plugins::new("remove");
    let clear = || plugins.place().clear(|folder| plugins.recycle(folder)).unwrap();
    // As the marketplace has it.
    plugins.put_version("1.0.0", Over::Nothing).unwrap();
    clear();
    assert_eq!((plugins.found(), plugins.recycled()), (None, 0));
    assert_eq!(plugins.own(), [""; 0]);
    // With something of somebody's own in it.
    plugins.put_version("1.0.0", Over::Nothing).unwrap();
    fs::write(plugins.folder().join("desk/notes.txt"), "mine").unwrap();
    clear();
    assert_eq!((plugins.found(), plugins.recycled()), (None, 1));
    assert_eq!(plugins.own(), [""; 0]);
    // All of it somebody's own.
    fs::create_dir(plugins.folder().join("desk")).unwrap();
    clear();
    assert_eq!((plugins.found(), plugins.recycled()), (None, 2));
    // There is nothing to remove but what is written down of it.
    plugins.put_version("1.0.0", Over::Nothing).unwrap();
    fs::remove_dir_all(plugins.folder().join("desk")).unwrap();
    clear();
    assert_eq!(plugins.own(), [""; 0]);
}

#[test]
fn of_a_link_only_the_link_goes() {
    let plugins = Plugins::new("link");
    let work = plugins.scratch.path().join("work");
    fs::create_dir(&work).unwrap();
    fs::write(work.join("plugin.json"), "{}").unwrap();
    plugins.put_version("1.0.0", Over::Nothing).unwrap();
    // Somebody works on it, elsewhere.
    fs::remove_dir_all(plugins.folder().join("desk")).unwrap();
    make_junction(&plugins.folder().join("desk"), &work).unwrap();
    assert!(matches!(
        plugins.put_version("1.1.0", Over::Unchanged),
        Err(Error::Changed)
    ));
    plugins.place().clear(|folder| plugins.recycle(folder)).unwrap();
    assert_eq!((plugins.found(), plugins.recycled()), (None, 0));
    assert!(work.join("plugin.json").exists());
}

#[test]
fn a_plugin_that_was_taken_back_says_why_until_it_is_let_go_again() {
    let plugins = Plugins::new("back");
    let command = json!({"version": "1.0.0", "commands": [{"label": "Go", "run": "a.exe"}]});
    let agreed = plugins.put(&command, &[], Over::Nothing).unwrap();
    let list = |revoked: Json| Index::read(&json!({"format": 1, "revoked": revoked}).to_string()).unwrap();
    let go = |plugin: &Plugin| plugin.command("Go").cloned();
    let ready = || ready(&plugins.folder(), "desk", Some(agreed.clone()), go, |_| false);

    take_back(
        &plugins.folder(),
        &list(json!([{"id": "desk", "versions": ["0.9.0"], "why": "It lost files."}])),
    );
    assert!(ready().unwrap().is_ok());
    take_back(
        &plugins.folder(),
        &list(json!([{"id": "desk", "why": "It sent files away."}])),
    );
    assert_eq!(
        plugins.found().unwrap().taken_back.as_deref(),
        Some("It sent files away.")
    );
    let refused = ready();
    assert!(
        matches!(&refused, Err(crate::plugins::Error::TakenBack(why)) if why == "It sent files away."),
        "{refused:?}"
    );
    take_back(&plugins.folder(), &list(json!([])));
    assert_eq!(plugins.found().unwrap().taken_back, None);
    assert!(ready().unwrap().is_ok());
}

#[test]
fn a_plugin_that_is_switched_off_stays_so_when_it_is_updated_and_not_when_it_is_removed() {
    let plugins = Plugins::new("off");
    plugins.put_version("1.0.0", Over::Nothing).unwrap();
    assert!(plugins.found().unwrap().is_on);
    let switch = |on| switch(&plugins.folder(), "desk", on).unwrap();
    // Twice, as from two windows.
    switch(false);
    switch(false);
    assert!(!plugins.found().unwrap().is_on);
    plugins.put_version("1.1.0", Over::Unchanged).unwrap();
    assert!(!plugins.found().unwrap().is_on);
    switch(true);
    switch(true);
    assert!(plugins.found().unwrap().is_on);
    switch(false);
    plugins.place().clear(|folder| plugins.recycle(folder)).unwrap();
    plugins.put_version("1.1.0", Over::Nothing).unwrap();
    assert!(plugins.found().unwrap().is_on);
}
