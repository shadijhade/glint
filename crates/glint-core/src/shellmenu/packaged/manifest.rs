//! What a package's manifest says of the commands that its apps add to File Explorer's menu.

use crate::doctext::formats::attribute;
use glint_win::shell::CommandClass;
use quick_xml::events::Event;

/// An app of a package that has commands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct App {
    /// Its name as the manifest gives it, which may be the name of a text elsewhere (`ms-resource:`).
    pub(super) name: Option<String>,
    /// Its commands, in the order of their ids, as File Explorer has them.
    pub(super) commands: Vec<Registered>,
}

/// A command that an app has registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Registered {
    pub(super) class: CommandClass,
    /// Its id among the app's.
    id: String,
    /// What it is for.
    kinds: Vec<Kind>,
}

/// A kind of items that a command is for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// Any file.
    AnyFile,
    /// The files with this extension, in lower case with its dot.
    Extension(String),
    /// Folders.
    Folder,
    /// Drives.
    Drive,
    /// The empty space in a folder.
    Space,
}

/// What a menu is for, as the kinds tell it apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Item {
    /// A file, with its extension in lower case and its dot when it has one.
    File(Option<String>),
    /// A folder.
    Folder,
    /// A drive.
    Drive,
    /// The empty space in a folder.
    Space,
}

impl Kind {
    /// The kind that a manifest names. `None` for the empty space of the desktop.
    fn from_name(name: &str) -> Option<Self> {
        match name {
            "*" => Some(Self::AnyFile),
            "Directory" => Some(Self::Folder),
            "Drive" => Some(Self::Drive),
            r"Directory\Background" => Some(Self::Space),
            _ => name.starts_with('.').then(|| Self::Extension(name.to_lowercase())),
        }
    }

    fn has(&self, item: &Item) -> bool {
        match (self, item) {
            (Self::AnyFile, Item::File(_))
            | (Self::Folder, Item::Folder)
            | (Self::Drive, Item::Drive)
            | (Self::Space, Item::Space) => true,
            (Self::Extension(extension), Item::File(Some(of))) => extension == of,
            _ => false,
        }
    }
}

impl Registered {
    /// Whether the command is for all of `items`.
    pub(super) fn is_for(&self, items: &[Item]) -> bool {
        !items.is_empty() && items.iter().all(|item| self.kinds.iter().any(|kind| kind.has(item)))
    }
}

/// The apps with commands in the package whose manifest is `xml`. None when it can't be read.
pub(super) fn apps(xml: &str) -> Vec<App> {
    // Most packages have none, and some of those have long manifests.
    if !xml.contains("fileExplorerContextMenus") {
        return Vec::new();
    }
    let mut reader = quick_xml::Reader::from_str(xml);
    let mut apps = Vec::new();
    let (mut name, mut commands) = (None, Vec::<Registered>::new());
    let mut kind = None;
    loop {
        match reader.read_event() {
            Ok(Event::Start(element) | Event::Empty(element)) => match element.local_name().into_inner() {
                "Application" => (name, commands) = (None, Vec::new()),
                "VisualElements" => name = attribute(&element, "DisplayName"),
                "ItemType" => kind = attribute(&element, "Type").and_then(|name| Kind::from_name(&name)),
                "Verb" => {
                    let class = attribute(&element, "Clsid").and_then(|id| CommandClass::from_id(&id));
                    let (Some(class), Some(kind)) = (class, kind.clone()) else {
                        continue;
                    };
                    if let Some(known) = commands.iter_mut().find(|command| command.class == class) {
                        known.kinds.push(kind);
                    } else {
                        let id = attribute(&element, "Id").unwrap_or_default();
                        commands.push(Registered {
                            class,
                            id,
                            kinds: vec![kind],
                        });
                    }
                }
                _ => {}
            },
            Ok(Event::End(element)) if element.local_name().into_inner() == "Application" && !commands.is_empty() => {
                commands.sort_by(|a, b| a.id.cmp(&b.id));
                apps.push(App {
                    name: name.take(),
                    commands: std::mem::take(&mut commands),
                });
            }
            Ok(Event::Eof) => return apps,
            Ok(_) => {}
            Err(_) => return Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCAN: &str = "585E64E1-BDAF-4F47-956F-078F56069684";
    const INSIGHT: &str = "898C4767-C038-447C-A4CE-C8605E22D4DC";

    /// A package of one app, as an antivirus has it: two commands for files and folders, given in no order.
    fn antivirus() -> String {
        let verbs = format!(
            r#"<desktop5:Verb Id="2FileInsight" Clsid="{INSIGHT}" /><desktop5:Verb Id="1Scan" Clsid="{SCAN}"/>"#
        );
        format!(
            r#"<?xml version="1.0" encoding="utf-8"?>
<Package xmlns="http://schemas.microsoft.com/appx/manifest/foundation/windows10">
  <Identity Name="Antivirus" Publisher="CN=Somebody" Version="1.0.0.1" />
  <Applications>
    <Application Id="App" Executable="a.exe" EntryPoint="Windows.FullTrustApplication">
      <uap:VisualElements DisplayName="An &amp; Antivirus" Square150x150Logo="a.png"/>
      <Extensions>
        <desktop4:Extension Category="windows.fileExplorerContextMenus">
          <desktop4:FileExplorerContextMenus>
            <desktop5:ItemType Type="Directory">{verbs}</desktop5:ItemType>
            <desktop5:ItemType Type="*">{verbs}</desktop5:ItemType>
            <desktop5:ItemType Type="Directory\Background">
              <desktop5:Verb Id="3Settings" Clsid="97262D78-178C-4969-819D-464073C2E05D"/>
            </desktop5:ItemType>
            <desktop5:ItemType Type="DesktopBackground">
              <desktop5:Verb Id="4Wallpaper" Clsid="97262D78-178C-4969-819D-464073C2E05E"/>
            </desktop5:ItemType>
          </desktop4:FileExplorerContextMenus>
        </desktop4:Extension>
      </Extensions>
    </Application>
  </Applications>
</Package>"#
        )
    }

    fn file(extension: &str) -> Item {
        Item::File(Some(extension.into()))
    }

    #[test]
    fn an_apps_commands_are_read_with_what_they_are_for() {
        // As a file that begins with a byte order mark.
        let apps = apps(&format!("\u{feff}{}", antivirus()));
        let [app] = apps.as_slice() else {
            panic!("one app: {apps:?}");
        };
        assert_eq!(app.name.as_deref(), Some("An & Antivirus"));
        let ids: Vec<&str> = app.commands.iter().map(|command| command.id.as_str()).collect();
        assert_eq!(ids, ["1Scan", "2FileInsight", "3Settings"], "none of the desktop's");
        let [scan, .., settings] = app.commands.as_slice() else {
            panic!("several commands");
        };
        assert!(settings.is_for(&[Item::Space]) && !settings.is_for(&[Item::Folder]));
        assert!(!scan.is_for(&[Item::Space]));
        assert_eq!(Some(scan.class), CommandClass::from_id(SCAN));
        assert!(scan.is_for(&[Item::Folder, file(".txt"), Item::File(None)]));
        assert!(!scan.is_for(&[Item::Folder, Item::Drive]), "not for every item");
        assert!(!scan.is_for(&[]));
    }

    #[test]
    fn an_extension_is_the_same_in_capitals() {
        let xml = antivirus().replace("Type=\"*\"", "Type=\".TXT\"");
        let apps = apps(&xml);
        let scan = &apps
            .first()
            .expect("the app")
            .commands
            .first()
            .expect("the scan")
            .clone();
        assert!(scan.is_for(&[file(".txt"), Item::Folder]));
        assert!(!scan.is_for(&[file(".png")]) && !scan.is_for(&[Item::File(None)]));
    }

    #[test]
    fn each_app_has_its_own_name_and_commands() {
        let app = |name: &str, verb: &str| {
            format!(
                r#"<Application Id="{name}"><Extensions><Extension Category="windows.fileExplorerContextMenus">
                <ItemType Type="Drive">{verb}</ItemType></Extension></Extensions>
                <VisualElements DisplayName="{name}"/></Application>"#
            )
        };
        let xml = format!(
            "<Package><Applications>{}{}{}</Applications></Package>",
            app("One", &format!(r#"<Verb Id="A" Clsid="{SCAN}"/>"#)),
            app("None", ""),
            app(
                "Two",
                &format!(r#"<Verb Id="A" Clsid="{INSIGHT}"/><Verb Id="B" Clsid="no class"/>"#)
            ),
        );
        let apps = apps(&xml);
        let names: Vec<_> = apps
            .iter()
            .map(|app| (app.name.as_deref(), app.commands.len()))
            .collect();
        assert_eq!(names, [(Some("One"), 1), (Some("Two"), 1)]);
        assert!(
            apps.iter()
                .all(|app| app.commands.iter().all(|command| command.is_for(&[Item::Drive])))
        );
    }

    #[test]
    fn a_manifest_without_commands_or_one_that_is_broken_has_none() {
        assert_eq!(apps("<Package><Applications/></Package>"), []);
        let whole = antivirus();
        let (broken, _) = whole.split_at(whole.find("</Extensions>").expect("its end"));
        assert_eq!(apps(&format!("{broken}</Nothing>")), []);
    }
}
