use super::*;

const COMMANDS: [&str; 11] = [
    "Back",
    "Up",
    "Find",
    "Refresh",
    "Open",
    "Rename",
    "Menu",
    "OtherPane",
    "Themes",
    "MatchCase",
    "FindInPreview",
];

const KEYS: [(&str, Area, &str); 19] = [
    ("Back", Area::Window, "alt-left"),
    ("Up", Area::Window, "alt-up"),
    ("Up", Area::Files, "ctrl-backspace"),
    ("Find", Area::Window, "ctrl-f"),
    ("Find", Area::Window, "f3"),
    ("Refresh", Area::Window, "f5"),
    ("Refresh", Area::Window, "ctrl-r"),
    ("Open", Area::Files, "enter"),
    ("Rename", Area::Files, "f2"),
    ("Menu", Area::Files, "shift-f10"),
    ("Menu", Area::Files, "menu"),
    ("OtherPane", Area::Window, "f6"),
    ("OtherPane", Area::Files, "tab"),
    ("MatchCase", Area::SearchBox, "alt-c"),
    ("Open", Area::QuickLook, "enter"),
    ("QuickLookLeft", Area::QuickLook, "left"),
    ("Menu", Area::Preview, "shift-f10"),
    ("Menu", Area::Preview, "menu"),
    ("FindInPreview", Area::Preview, "ctrl-f"),
];

/// Glint's own table, on a keyboard that sends for keys what `sent` says.
fn table(sent: impl Fn(&Keys) -> Keys + 'static) -> Own {
    let keys = KEYS.map(|(command, area, stroke)| OwnKeys {
        command,
        area,
        keys: Keys::of_stroke(stroke),
    });
    Own::new(COMMANDS.to_vec(), keys.to_vec(), sent)
}

fn own() -> Own {
    table(Clone::clone)
}

fn keys(text: &str) -> Keys {
    Keys::try_from(text.to_owned()).expect("keys")
}

fn chosen(json: &str) -> Shortcuts {
    serde_json::from_str(json).expect("shortcuts")
}

fn saved(chosen: &Shortcuts) -> String {
    serde_json::to_string(chosen).expect("it is written")
}

/// The keys of `command` with where they are heard.
fn heard(own: &Own, chosen: &Shortcuts, command: &str) -> Vec<(Area, String)> {
    let all = own.in_use(chosen).into_iter();
    all.filter(|in_use| in_use.command == command)
        .map(|in_use| (in_use.area, in_use.keys.to_string()))
        .collect()
}

fn assigned(own: &Own, chosen: &Shortcuts, command: &str) -> Assigned {
    let mut all = own.assigned(chosen).into_iter();
    all.find(|assigned| assigned.command == command).expect("a command")
}

fn shown(own: &Own, chosen: &Shortcuts, command: &str) -> String {
    let keys = assigned(own, chosen, command).keys;
    keys.iter().map(ToString::to_string).collect::<Vec<_>>().join(", ")
}

fn is_changed(own: &Own, chosen: &Shortcuts, command: &str) -> bool {
    assigned(own, chosen, command).is_changed
}

#[test]
fn with_nothing_changed_glints_own_table_is_in_use() {
    let all = own().in_use(&Shortcuts::default());
    assert_eq!(all.len(), KEYS.len());
    for (at, (in_use, (command, area, stroke))) in all.iter().zip(KEYS).enumerate() {
        assert_eq!((in_use.command, in_use.area, in_use.own), (command, area, Some(at)));
        assert_eq!(in_use.keys.stroke(), stroke);
    }
}

#[test]
fn a_changed_command_has_the_keys_a_person_gave_it_and_they_do_nothing_else() {
    let own = own();
    let chosen = chosen(r#"{"Back": ["F5", "Alt+A"]}"#);
    assert_eq!(shown(&own, &chosen, "Back"), "F5, Alt+A");
    // It is where the command was, and a menu shows the first.
    assert_eq!(
        own.in_use(&chosen).first().map(|first| first.keys.stroke()),
        Some("f5".to_owned())
    );
    // Refresh gives way without being changed.
    assert_eq!(shown(&own, &chosen, "Refresh"), "Ctrl+R");
    assert!(is_changed(&own, &chosen, "Refresh") && is_changed(&own, &chosen, "Back"));
    assert!(!is_changed(&own, &chosen, "Find"));
    let commands: Vec<&str> = own.assigned(&chosen).iter().map(|assigned| assigned.command).collect();
    assert_eq!(commands, COMMANDS);
}

#[test]
fn keys_that_edit_text_are_heard_in_the_files_alone() {
    let own = own();
    let chosen = chosen(r#"{"Back": ["Backspace", "Ctrl+Z", "Ctrl+Enter", "Alt+A"], "OtherPane": ["Tab", "Space"]}"#);
    let files = |keys: &str| (Area::Files, keys.to_owned());
    assert_eq!(
        heard(&own, &chosen, "Back"),
        [
            files("Backspace"),
            files("Ctrl+Z"),
            files("Ctrl+Enter"),
            (Area::Window, "Alt+A".to_owned())
        ]
    );
    assert_eq!(heard(&own, &chosen, "OtherPane"), [files("Tab"), files("Space")]);
    // Tab is Glint's own for it.
    let tab = own.in_use(&chosen).into_iter().find(|in_use| in_use.keys.key == "tab");
    assert_eq!(tab.and_then(|tab| tab.own), Some(12));
}

#[test]
fn a_command_is_heard_with_its_new_keys_in_each_place_it_was() {
    let own = own();
    let chosen = chosen(r#"{"Open": ["Ctrl+O", "Space"], "Menu": ["Menu"]}"#);
    let at = |area, keys: &str| (area, keys.to_owned());
    // Space does something else in Quick Look.
    assert_eq!(
        heard(&own, &chosen, "Open"),
        [
            at(Area::Files, "Ctrl+O"),
            at(Area::QuickLook, "Ctrl+O"),
            at(Area::Files, "Space")
        ]
    );
    assert_eq!(
        heard(&own, &chosen, "Menu"),
        [at(Area::Files, "Menu"), at(Area::Preview, "Menu")]
    );
}

#[test]
fn a_part_of_the_window_has_its_own_keys_beside_the_windows() {
    let own = own();
    let chosen = chosen(r#"{"Themes": ["Ctrl+F"]}"#);
    assert_eq!(shown(&own, &chosen, "Find"), "F3");
    assert_eq!(shown(&own, &chosen, "FindInPreview"), "Ctrl+F");
    assert_eq!(own.owners(&Shortcuts::default(), "Themes", &keys("Ctrl+F")), ["Find"]);
    // A command that is heard in both can meet two others.
    assert_eq!(
        own.owners(&Shortcuts::default(), "Menu", &keys("Ctrl+F")),
        ["Find", "FindInPreview"]
    );
}

#[test]
fn keys_without_a_command_and_commands_without_keys() {
    let own = own();
    assert_eq!(shown(&own, &Shortcuts::default(), "Themes"), "");
    let chosen = chosen(r#"{"Themes": ["Alt+Y"], "Rename": [], "FromLater": ["Alt+Q"]}"#);
    assert_eq!(heard(&own, &chosen, "Themes"), [(Area::Window, "Alt+Y".to_owned())]);
    assert_eq!(own.in_use(&chosen).last().map(|last| last.command), Some("Themes"));
    assert_eq!(shown(&own, &chosen, "Rename"), "");
    assert!(is_changed(&own, &chosen, "Rename"));
    // What a later version of Glint has saved stays.
    assert_eq!(
        saved(&chosen),
        r#"{"FromLater":["Alt+Q"],"Rename":[],"Themes":["Alt+Y"]}"#
    );
}

#[test]
fn a_file_written_by_hand_is_read_as_far_as_it_can_be() {
    let own = own();
    let written = chosen(
        r#"{"Back": "alt+a", "Refresh": ["Hyper+R", 5], "Up": ["Escape"], "Rename": ["F2", "Q", "F9"], "Find": ["F9"],
            "QuickLookLeft": ["Alt+B"]}"#,
    );
    assert_eq!(shown(&own, &written, "Back"), "Alt+A");
    // Nothing that can be used is said of these.
    assert_eq!(shown(&own, &written, "Refresh"), "F5, Ctrl+R");
    assert_eq!(shown(&own, &written, "Up"), "Alt+Up, Ctrl+Backspace");
    // Of two that were given the same keys, the first in the table has them.
    assert_eq!(shown(&own, &written, "Find"), "F9");
    assert_eq!(shown(&own, &written, "Rename"), "F2");
    // No one changes how Quick Look goes from file to file.
    assert_eq!(
        heard(&own, &written, "QuickLookLeft"),
        [(Area::QuickLook, "Left".to_owned())]
    );
    assert!(serde_json::from_str::<Shortcuts>(r#"["Alt+A"]"#).is_err());
}

#[test]
fn keys_are_given_and_taken_and_put_back() {
    let own = own();
    let mut chosen = Shortcuts::default();
    own.give(&mut chosen, "Back", &keys("Alt+A"), Some(&keys("Alt+Left")));
    own.give(&mut chosen, "Back", &keys("F5"), None);
    assert_eq!(saved(&chosen), r#"{"Back":["Alt+A","F5"]}"#);
    // From a command that a person gave them to, they are taken. One of Glint's own gives way by itself.
    own.give(&mut chosen, "Find", &keys("Alt+A"), Some(&keys("F3")));
    assert_eq!(saved(&chosen), r#"{"Back":["F5"],"Find":["Ctrl+F","Alt+A"]}"#);
    own.take(&mut chosen, "Find", &keys("Ctrl+F"));
    own.take(&mut chosen, "Find", &keys("Alt+A"));
    assert_eq!(saved(&chosen), r#"{"Back":["F5"],"Find":[]}"#);
    // Refresh was never changed, and has its F5 back all the same.
    own.put_back(&mut chosen, "Refresh");
    assert_eq!(saved(&chosen), r#"{"Back":[],"Find":[]}"#);
    assert_eq!(shown(&own, &chosen, "Refresh"), "F5, Ctrl+R");
    own.put_back(&mut chosen, "Find");
    own.give(&mut chosen, "Back", &keys("Alt+Left"), None);
    assert!(chosen.is_empty(), "Glint's own keys are nothing to save");
}

#[test]
fn what_a_command_cannot_have_is_refused_with_the_reason() {
    let own = own();
    let refusals = [
        ("Space", None),
        ("Tab", None),
        ("Backspace", None),
        ("Shift+Delete", None),
        ("Alt+Left", None),
        ("Ctrl+Alt+Shift+Up", None),
        ("Ctrl+Alt+Space", None),
        ("Ctrl+Tab", None),
        ("F10", None),
        ("Shift+Space", Some(Refusal::Typed)),
        ("Down", Some(Refusal::Moves)),
        ("Ctrl+Shift+Home", Some(Refusal::Moves)),
        ("Escape", Some(Refusal::Glints)),
        ("Shift+Tab", Some(Refusal::Glints)),
        ("Ctrl+Space", Some(Refusal::Glints)),
        ("Alt+Shift+Down", Some(Refusal::Glints)),
        ("Alt+F4", Some(Refusal::Windows)),
        ("Ctrl+Escape", Some(Refusal::Windows)),
        ("Alt+Tab", Some(Refusal::Windows)),
        ("Ctrl+Alt+Delete", Some(Refusal::Windows)),
    ];
    for (pressed, refusal) in refusals {
        assert_eq!(own.refusal("Back", &keys(pressed)), refusal, "{pressed}");
    }
    // A letter alone never comes out of a file, but it does from the keyboard.
    assert_eq!(own.refusal("Back", &Keys::of_stroke("shift-q")), Some(Refusal::Typed));
    for (pressed, refusal) in [
        ("Alt+X", None),
        ("F9", None),
        ("Space", Some(Refusal::Edits)),
        ("Ctrl+V", Some(Refusal::Edits)),
        ("Ctrl+Backspace", Some(Refusal::Edits)),
    ] {
        assert_eq!(own.refusal("MatchCase", &keys(pressed)), refusal, "{pressed}");
    }
    assert_eq!(own.refusal("Open", &keys("Enter")), None);
}

#[test]
fn two_ways_to_write_one_press_are_the_same_keys() {
    // A French keyboard has & where others have 1, and 1 with Shift.
    let own = table(|keys| match (keys.shift, keys.key.as_str()) {
        (true, "&") => Keys {
            shift: false,
            key: "1".to_owned(),
            ..keys.clone()
        },
        _ => keys.clone(),
    });
    let mut chosen = chosen(r#"{"Back": ["Ctrl+1"]}"#);
    let pressed = Keys::of_stroke("ctrl-shift-&");
    assert_eq!(own.owners(&chosen, "Up", &pressed), ["Back"]);
    own.give(&mut chosen, "Up", &pressed, Some(&keys("Alt+Up")));
    assert_eq!(saved(&chosen), r#"{"Back":[],"Up":["Ctrl+Shift+&","Ctrl+Backspace"]}"#);
}

#[test]
fn one_file_is_laid_over_another() {
    let mut here = chosen(r#"{"Back": ["Alt+A"], "Up": ["Alt+W"]}"#);
    here.lay_over(&chosen(r#"{"Up": [], "Find": ["F9"]}"#));
    assert_eq!(saved(&here), r#"{"Back":["Alt+A"],"Find":["F9"],"Up":[]}"#);
}
