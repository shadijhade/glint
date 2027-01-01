//! "Your agent": what the person wishes for is made in front of them, step by step. They can stop it, take it back,
//! answer it and go on with it, and an agent that they have connected themselves is seen at work here too.

use super::agent;
use super::session::Session;
use crate::making::theme::{is_same, plain, side_of, with_style};
use crate::pages::begun::{begun, called};
use crate::pages::studio::{Covers, Over, Studio, Tab, studio};
use crate::pages::work::Work;
use crate::sdk::fault::Fault;
use crate::sdk::run;
use crate::sdk::serve::Plugin;
use crate::sdk::test::{At, File, Look, Page, Window};
use serde_json::{Value as Json, json};
use std::cell::{Cell, RefCell};
use std::future::pending;
use std::rc::{Rc, Weak};

const WISH: &str = "What should it look like?";
const MORE: &str = "What should be different?";

/// The studio with this page open.
struct Opened {
    window: Window,
    page: Page,
    /// The look that it makes.
    work: Work,
}

/// The place of the studio, which opens with this page. The looks that are made there go into `works`.
fn place(works: Rc<RefCell<Vec<Work>>>) -> Plugin {
    Plugin::default().place("studio", move |given| {
        let works = Rc::clone(&works);
        async move {
            let covers: Covers = Box::new(move |about: Studio| {
                works.borrow_mut().push(about.work().clone());
                let title = "Your agent".to_owned();
                Box::pin(async move {
                    let side = agent(&about);
                    Ok(Over { title, side })
                })
            });
            studio(given, Some(Tab::Start), Some(covers)).await
        }
    })
}

/// The studio with this page open in a window that `begins` has got ready.
fn opened_in(begins: impl FnOnce(&Window)) -> Opened {
    let works: Rc<RefCell<Vec<Work>>> = Rc::default();
    let window = Window::new(place(Rc::clone(&works)), Look::of(plain("")), json!({}));
    begins(&window);
    let page = window.place("studio");
    let work = works.borrow_mut().pop().expect("a look is made");
    Opened { window, page, work }
}

/// The same on a PC where `does` stands in for the person's Claude Code.
fn opened<F>(does: impl Fn(String, At) -> F + 'static) -> Opened
where
    F: Future<Output = Result<String, String>> + 'static,
{
    opened_in(|window| window.glint.agents.add("claude", "Claude Code", does))
}

/// The same on a PC without an agent.
fn alone() -> Opened {
    opened_in(|_| {})
}

impl Opened {
    fn labels(&self) -> Vec<String> {
        let history = self.work.history();
        history.moments.iter().map(|moment| moment.label.clone()).collect()
    }

    /// What the agent was asked for the time with this number, and the conversation that it goes on with.
    fn asked(&self, nth: usize) -> (String, Option<String>) {
        let asked = self.window.glint.agents.asked.borrow();
        let asked = asked.get(nth).expect("it was asked");
        (asked.wish.clone(), asked.goes_on.clone())
    }
}

/// All words on the page, without what keeps them from being Markdown.
fn words(page: &Page) -> String {
    page.texts().join("\n").replace('\\', "")
}

/// Looks whether `text` has all of these, one after another.
fn tells(text: &str, parts: &[&str]) {
    let mut rest = text;
    for part in parts {
        let Some((_, after)) = rest.split_once(part) else {
            panic!("“{part}” isn't there, or not after the others: {text}")
        };
        rest = after;
    }
}

fn wishes(page: &Page, wish: &str) {
    page.fill(WISH, wish);
    page.press("Make it");
}

fn goes_on(page: &Page, words: &str) {
    page.fill(MORE, words);
    page.press("Go on");
}

/// Whether no agent is at work on the page.
fn is_over(page: &Page) -> bool {
    page.has("Something new") || page.has("Make it")
}

/// Nothing has gone wrong.
fn is_well(window: &Window) {
    assert_eq!(*window.glint.logged.borrow(), Vec::<Fault>::new());
}

fn is_plain(window: &Window) -> bool {
    is_same(&window.theme(), &plain(""))
}

/// The color of the window in the dark.
fn dark(window: &Window) -> Option<String> {
    let theme = window.theme();
    side_of(&theme, true).get("window")?.as_str().map(str::to_owned)
}

fn night() -> Json {
    json!({
        "changes": { "dark": { "window": "#0c1830" }, "corners": "round" }, "step": "Dark water", "show": "dark",
    })
}

fn lamp() -> Json {
    json!({
        "name": "lamp",
        "svg": "<svg viewBox='0 0 48 48'><circle cx='24' cy='24' r='9' fill='@green'/></svg>",
        "step": "A green lamp",
    })
}

/// An agent that makes a small theme.
async fn makes(_: String, at: At) -> Result<String, String> {
    at.says("A harbor, *then*.");
    at.call("read_guide", json!({ "topic": "start" })).await?;
    at.call("change_theme", night()).await?;
    at.call("draw", lamp()).await?;
    let ends = json!({ "name": "Pier Light", "about": "One lamp over dark water." });
    at.call("finish", ends).await?;
    Ok("Shall it rain?".into())
}

/// One that makes the night darker where it is to, and is never done.
async fn never_ends(wish: String, at: At) -> Result<String, String> {
    if wish.starts_with("Night") {
        at.call("change_theme", night()).await?;
    }
    pending().await
}

#[test]
fn what_the_person_wishes_for_is_made_step_by_step_and_all_of_it_is_taken_back_with_one_press() {
    let studio = opened(makes);
    let (window, page) = (&studio.window, &studio.page);
    assert!(!page.has("Stop"));
    page.press("Harbor at night");
    let example = page.held(WISH);
    assert!(example.as_str().is_some_and(|wish| wish.contains("harbor at night")));
    page.press("Make it");
    assert!(is_over(page));

    let (wish, before) = studio.asked(0);
    assert_eq!(window.glint.agents.asked.borrow()[0].agent, "claude");
    assert_eq!(before, None);
    assert!(wish.starts_with("A small harbor at night"));
    tells(&wish, &["no theme on yet", "light side"]);
    assert_eq!(studio.labels(), ["As it was", "Dark water", "A green lamp"]);
    let theme = window.theme();
    assert!(window.is_dark());
    assert_eq!(dark(window).as_deref(), Some("#0c1830"));
    let said = words(page);
    tells(
        &said,
        &[
            "### Pier Light",
            "Shall it rain?",
            "A harbor, *then*.",
            "“A small harbor",
        ],
    );
    tells(
        &said,
        &["> Reads how a theme is made  \n> Dark water  \n> A green lamp  \n> Gives it a name"],
    );

    page.press("Take it all back");
    assert!(is_plain(window) && !window.is_dark());
    page.press("Bring it back");
    assert!(is_same(&window.theme(), &theme));
    page.press("Save…");
    assert_eq!(page.open_tab(), "Save and share");
    is_well(window);
}

#[test]
fn an_agent_that_may_take_as_long_as_it_needs_hears_so_and_the_person_reads_first_what_that_means() {
    let studio = opened(makes);
    let page = &studio.page;
    let long = "half an hour, and uses more of your account";
    assert!(!words(page).contains(long));
    page.fill("How long may it take?", "all");
    assert!(words(page).contains(long));
    wishes(page, "A harbor");
    let (wish, _) = studio.asked(0);
    let (_, rest) = wish.split_once("as long as you need").expect("it may take its time");
    assert!(
        rest.split('.')
            .next()
            .is_some_and(|rest| rest.contains("\"masterpiece\""))
    );
    // What the person says next is about what there is, and no reason to begin all over.
    goes_on(page, "Warmer");
    assert!(!studio.asked(1).0.contains("masterpiece"));
}

fn grey(width: u32, height: u32) -> Vec<u8> {
    (0..width * height).flat_map(|_| [120, 130, 140, 255]).collect()
}

#[test]
fn the_pictures_that_the_person_shows_go_with_the_wish_and_those_that_they_have_unticked_dont() {
    let names = ["bay.jpg", "wall.png", "hill.png", "lamp.jpg", "late.jpg"];
    let paths = names.map(|name| format!("C:\\Pictures\\{name}"));
    let (said, is_broken) = (Rc::new(RefCell::new(String::new())), Rc::new(Cell::new(true)));
    let does = {
        let (said, is_broken) = (Rc::clone(&said), Rc::clone(&is_broken));
        move |_: String, at: At| {
            let (said, is_broken) = (Rc::clone(&said), Rc::clone(&is_broken));
            async move {
                *said.borrow_mut() = at.call("see_picture", json!({})).await?;
                if is_broken.get() {
                    return Err("It is asleep".to_owned());
                }
                at.call("change_theme", night()).await?;
                Ok("As in your picture.".to_owned())
            }
        }
    };
    let studio = opened_in(|window| {
        window.glint.agents.add("claude", "Claude Code", does);
        for path in &paths {
            let mut files = window.around.files.borrow_mut();
            files.add(path, File::picture(2400, 1600, grey));
        }
    });
    let page = &studio.page;
    assert!(!page.has("Stop"));
    page.drop(&paths.each_ref().map(String::as_str));
    let shown = page.list("shown");
    assert_eq!(shown.titles(), names[..4]);
    assert_eq!(shown.ticked(), [0, 1, 2, 3]);
    assert!(!page.has("Show it a picture…"));
    shown.untick(1);
    page.press("Make it");
    let (wish, _) = studio.asked(0);
    assert!(wish.starts_with("Make it look like what I show you\n"));
    tells(&wish, &["see_picture"]);
    let first = said.borrow().clone();
    tells(&first, &["1. “bay.jpg”", "2. “hill.png”", "3. “lamp.jpg”"]);
    assert!(!first.contains("wall") && !first.contains("late"));
    // Nothing has come of it, so all of it is there to be asked for again.
    assert!(words(page).contains("It is asleep"));
    assert_eq!(page.list("shown").ticked(), [0, 1, 2]);
    is_broken.set(false);
    page.press("Make it");
    assert!(words(page).contains("As in your picture."));
    assert!(page.has("Show it a picture…"));
}

#[test]
fn it_goes_on_in_the_same_conversation_until_the_person_begins_with_something_new() {
    let studio = opened(|_, at: At| async move {
        let (weather, step, says) = if at.goes_on.is_some() {
            ("none", "No rain", "It is dry now.")
        } else {
            ("rain", "Rain", "It rains.")
        };
        let changes = json!({ "changes": { "weather": weather }, "step": step });
        at.call("change_theme", changes).await?;
        Ok(says.to_owned())
    });
    let (window, page) = (&studio.window, &studio.page);
    wishes(page, "Rain");
    goes_on(page, "Less rain");
    let (wish, before) = studio.asked(1);
    assert_eq!(before.as_deref(), Some("conversation-1"));
    assert!(wish.starts_with("Less rain"));
    tells(&wish, &["goes on from the look as it is"]);
    assert_eq!(window.at("/style/weather"), Json::Null);
    tells(&words(page), &["It is dry now.", "“Less rain”", "It rains.", "“Rain”"]);
    page.press("Something new");
    wishes(page, "Snow");
    assert_eq!(studio.asked(2).1, None);
}

#[test]
fn the_same_answer_to_another_wish_is_there_too() {
    let studio = opened(|_, at: At| async move {
        at.says("Done.");
        Ok("Done.".to_owned())
    });
    let page = &studio.page;
    wishes(page, "Rain");
    goes_on(page, "More rain");
    let said = words(page);
    tells(&said, &["“More rain”", "Done.", "“Rain”"]);
    assert_eq!(said.matches("Done.").count(), 2, "each of them once");
}

#[test]
fn stop_leaves_what_is_made_and_gives_the_words_back_where_nothing_is() {
    let last: Rc<RefCell<Option<At>>> = Rc::default();
    let studio = opened({
        let last = Rc::clone(&last);
        move |wish, at| {
            *last.borrow_mut() = Some(at.clone());
            never_ends(wish, at)
        }
    });
    let (window, page) = (&studio.window, &studio.page);
    wishes(page, "Something");
    page.press("Stop");
    assert!(is_over(page));
    assert_eq!(page.held(WISH), "Something");
    wishes(page, "Night");
    assert!(studio.labels().contains(&"Dark water".to_owned()));
    page.press("Stop");
    assert!(is_over(page));
    let late: Rc<RefCell<Option<Result<String, String>>>> = Rc::default();
    run::spawn({
        let (at, late) = (last.borrow().clone().expect("one was at work"), Rc::clone(&late));
        async move {
            let changes = json!({ "changes": { "corners": "square" }, "step": "Late" });
            *late.borrow_mut() = Some(at.call("change_theme", changes).await);
        }
    });
    window.glint.settle();
    assert_eq!(late.take(), Some(Err("The agent was stopped".to_owned())));
    assert_eq!(studio.labels().last().map(String::as_str), Some("Dark water"));
    assert_eq!(window.at("/style/corners"), "round");
    // It knows nothing of the conversation that was stopped.
    goes_on(page, "Go on, please");
    let (wish, _) = studio.asked(2);
    assert!(wish.starts_with("Go on, please"));
    tells(&wish, &["“Night”", "was stopped"]);
    is_well(window);
}

#[test]
fn an_agent_that_fails_says_why_and_leaves_the_look_as_it_was_at_its_last_step() {
    let studio = opened(|_, at: At| async move {
        at.call("change_theme", night()).await?;
        Err("Claude Code has reached its limit until 5 PM".to_owned())
    });
    let (window, page) = (&studio.window, &studio.page);
    wishes(page, "Night");
    assert!(page.says("Claude Code has reached its limit until 5 PM"));
    assert_eq!(page.held(MORE), "Night");
    assert_eq!(dark(window).as_deref(), Some("#0c1830"));
    page.press("Take it all back");
    assert!(is_plain(window));
}

fn asks(question: &str) -> Json {
    json!({
        "question": question,
        "looks": [
            { "name": "Dawn", "changes": { "corners": "square" } },
            { "name": "Dusk", "changes": { "corners": "round" }, "show": "dark" },
        ],
    })
}

#[test]
fn the_person_takes_one_of_the_looks_that_they_are_asked_about_or_says_what_else() {
    let heard: Rc<RefCell<Vec<String>>> = Rc::default();
    let studio = opened({
        let heard = Rc::clone(&heard);
        move |_, at: At| {
            let heard = Rc::clone(&heard);
            async move {
                for question in ["Early or late?", "And now?"] {
                    let told = at.call("let_them_choose", asks(question)).await?;
                    heard.borrow_mut().push(told);
                }
                Ok(String::new())
            }
        }
    });
    let (window, page) = (&studio.window, &studio.page);
    wishes(page, "A day");
    assert!(words(page).contains("### Early or late?"));
    page.list("choices").tick(1);
    assert_eq!(window.at("/style/corners"), "round");
    assert!(window.is_dark());
    assert!(words(page).contains("And now?"));
    page.fill("Or say what you would rather have", "Noon");
    page.press("Say it");
    assert!(is_over(page));
    let heard = heard.borrow();
    tells(&heard[0], &["They took “Dusk”"]);
    tells(&heard[1], &["They took none of them", "“Noon”"]);
    assert_eq!(studio.labels(), ["As it was", "Dusk"]);
    let said: Vec<String> = words(page).split_whitespace().map(str::to_owned).collect();
    let told = "“Noon” “I take Dusk” > Asks you: And now? “A day” > Asks you: Early or late?";
    tells(&said.join(" "), &[told]);
}

#[test]
fn a_question_can_still_be_answered_once_the_agent_has_ended() {
    let studio = opened(|wish: String, at: At| async move {
        if wish.starts_with("A day") {
            run::spawn(async move {
                let _ = at.call("let_them_choose", asks("Early or late?")).await;
            });
        }
        run::sleep(1.0).await;
        Ok("Tell me which.".to_owned())
    });
    let (window, page) = (&studio.window, &studio.page);
    wishes(page, "A day");
    assert!(!is_over(page));
    window.pass(1.0);
    assert!(is_over(page));
    page.list("choices").tick(1);
    assert_eq!(window.at("/style/corners"), "round");
    assert!(!page.lists().contains(&"choices".to_owned()));
    assert_eq!(window.glint.agents.asked.borrow().len(), 1);
    page.press("Go on");
    let (wish, before) = studio.asked(1);
    assert!(wish.starts_with("I take Dusk\n"));
    assert_eq!(before.as_deref(), Some("conversation-1"));
    is_well(window);
}

/// Where the handles are on the wheel, and how light they are.
fn handles(page: &Page) -> Vec<Json> {
    let blocks = page.blocks();
    let wheel = blocks.iter().find(|block| block["surface"]["kind"] == "wheel");
    let handles = wheel.expect("a wheel")["surface"]["handles"].as_array().cloned();
    handles.unwrap_or_default()
}

#[test]
fn what_the_person_and_an_agent_change_at_the_same_moment_stays_and_the_tab_that_is_open_knows_of_it() {
    let studio = opened(makes);
    let (window, page) = (&studio.window, &studio.page);
    page.press("Back");
    page.tab("Colors");
    let before = handles(page);
    let changes = json!({ "dark": { "accent": "#ffaa00", "window": "#201008" } });
    let uses = window.begins(
        "Cursor",
        "change_theme",
        &json!({ "changes": changes, "step": "Amber" }),
    );
    page.press("See it in the dark");
    uses.said().expect("the look is changed");
    assert!(window.is_dark());
    let theme = window.theme();
    assert_eq!(side_of(&theme, true)["accent"], "#ffaa00");
    // The page would paint the window again with old ones.
    let after = handles(page);
    assert_ne!(after, before);
    window.pass(400.0);
    let notices = page.notices();
    assert!(
        notices[0].starts_with("Cursor begins to change the look"),
        "{notices:?}"
    );
    page.press("Undo");
    assert!(is_plain(window));
    let look = Look {
        is_dark: true,
        ..Look::of(theme)
    };
    let (_, other) = begun(look, Some(Tab::Colors));
    assert_eq!(after, handles(&other), "as in a studio that begins with this look");
}

#[test]
fn whenever_the_person_presses_something_while_an_agent_changes_the_look_both_stays() {
    let studio = alone();
    let (window, page) = (&studio.window, &studio.page);
    for moments in 0..40 {
        let corners = if moments % 2 == 1 { "round" } else { "square" };
        let is_dark = !window.is_dark();
        let changes = json!({ "changes": { "corners": corners }, "step": "Corners" });
        let uses = window.begins("Cursor", "change_theme", &changes);
        for _ in 0..moments {
            let _ = window.glint.step();
        }
        page.press(if is_dark {
            "See it in the dark"
        } else {
            "See it in the light"
        });
        uses.said().expect("the look is changed");
        assert_eq!(window.at("/style/corners"), corners, "{moments}");
        assert_eq!(window.is_dark(), is_dark, "{moments}");
    }
}

#[test]
fn who_opens_the_studio_again_finds_what_was_said_and_goes_on_in_the_same_conversation() {
    let studio = opened(makes);
    let (window, page) = (&studio.window, &studio.page);
    wishes(page, "A harbor");
    let theme = window.theme();
    page.fill(MORE, "More fog");
    page.close();

    let again = window.place("studio");
    tells(
        &words(&again),
        &["### Pier Light", "Shall it rain?", "> Dark water", "“A harbor”"],
    );
    again.press("Take it all back");
    assert!(is_plain(window));
    again.press("Bring it back");
    assert!(is_same(&window.theme(), &theme));
    // What they were writing is there too.
    again.press("Go on");
    assert!(is_over(&again));
    let (wish, before) = studio.asked(1);
    assert_eq!(before.as_deref(), Some("conversation-1"));
    assert!(wish.starts_with("More fog\n"));
    again.press("Something new");
    again.close();
    assert!(window.place("studio").has("Make it"));
    is_well(window);
}

#[test]
fn nothing_of_a_studio_that_is_closed_stays_in_memory() {
    let held: Rc<RefCell<Vec<Weak<Session>>>> = Rc::default();
    let plugin = Plugin::default().place("studio", {
        let held = Rc::clone(&held);
        move |given| {
            let held = Rc::clone(&held);
            async move {
                let covers: Covers = Box::new(move |about: Studio| {
                    held.borrow_mut().push(Rc::downgrade(&about.session()));
                    let title = "Your agent".to_owned();
                    Box::pin(async move {
                        let side = agent(&about);
                        Ok(Over { title, side })
                    })
                });
                studio(given, Some(Tab::Start), Some(covers)).await
            }
        }
    });
    let window = Window::new(plugin, Look::of(plain("")), json!({}));
    window.glint.agents.add("claude", "Claude Code", makes);
    let page = window.place("studio");
    window
        .uses("Cursor", "change_theme", &night())
        .expect("the look is changed");
    page.press("Stop");
    page.press("Something new");
    wishes(&page, "A harbor");
    page.press("Back");
    for tab in page.tabs() {
        page.tab(&tab);
    }
    page.close();
    window.pass(10.0 * 60_000.0);
    let held = held.borrow();
    assert_eq!(held.iter().filter(|session| session.upgrade().is_some()).count(), 0);
    assert_eq!(held.len(), 1);
}

#[test]
fn with_another_look_on_the_studio_knows_nothing_more_of_what_was_said_about_the_last_one() {
    let studio = opened(makes);
    let (window, page) = (&studio.window, &studio.page);
    wishes(page, "A harbor");
    page.close();
    let moss = with_style(&plain(""), [("corners", Some(json!("square")))]);
    window.wear(&called("Moss", &moss), None);
    let again = window.place("studio");
    assert!(again.has("Make it") && !again.has("Go on"));
}

#[test]
fn an_agent_that_was_cut_off_goes_on_from_there_and_one_that_had_done_nothing_is_asked_again() {
    let studio = opened(never_ends);
    let (window, page) = (&studio.window, &studio.page);
    wishes(page, "Something");
    page.close();
    let second = window.place("studio");
    assert_eq!(second.held(WISH), "Something");
    assert!(!words(&second).contains("was stopped"));

    wishes(&second, "Night");
    assert_eq!(dark(window).as_deref(), Some("#0c1830"));
    second.close();
    let third = window.place("studio");
    let cut = "Claude Code was stopped as the studio closed";
    tells(&words(&third), &[cut, "> Dark water"]);
    goes_on(&third, "Go on, please");
    // It knows nothing of the conversation that was cut off.
    let (wish, before) = studio.asked(2);
    assert_eq!(before, None);
    assert!(wish.starts_with("Go on, please"));
    tells(&wish, &["“Night”", "was stopped"]);
    assert!(!words(&third).contains("as the studio closed"));
    is_well(window);
}

#[test]
fn an_agent_that_the_person_has_connected_is_seen_at_work_and_does_nothing_more_once_it_is_stopped() {
    let studio = opened(makes);
    let (window, page) = (&studio.window, &studio.page);
    let asks = |tool: &str, input: Json| window.uses("Cursor", tool, &input).expect("it hears something");
    asks("change_theme", night());
    assert!(words(page).contains("> Dark water"));
    page.press("Stop");
    assert!(asks("draw", lamp()).contains("The person has pressed Stop"));
    assert_eq!(window.at("/style/stickers"), Json::Null);
    page.press("Let Cursor go on");
    asks("draw", lamp());
    asks("finish", json!({ "name": "Pier Light", "about": "One lamp." }));
    tells(&words(page), &["### Pier Light", "Say it to Cursor in its own window"]);
    page.press("Take it all back");
    assert!(is_plain(window));
    window.has("Cursor", false);
    is_well(window);
}

#[test]
fn who_has_closed_the_studio_hears_in_a_corner_of_the_window_that_the_agent_is_done() {
    let studio = opened(makes);
    let (window, page) = (&studio.window, &studio.page);
    for is_seen in [true, false] {
        page.is_seen(is_seen);
        wishes(page, "Dark water");
        window.pass(400.0);
        let told: &[&str] = if is_seen { &[] } else { &["Claude Code is done"] };
        assert_eq!(page.notices(), told);
        page.press("Something new");
    }
}

#[test]
fn without_an_agent_there_are_the_ways_to_one_and_what_a_program_needs_is_copied_with_one_press() {
    let studio = alone();
    let (window, page) = (&studio.window, &studio.page);
    page.press("Claude Code");
    assert!(window.around.opened.borrow()[0].starts_with("https:"));
    page.press("Search again");
    assert_eq!(page.notices().len(), 1);
    page.press("Connect another agent");
    page.fill("The program with your agent", "cursor");
    page.press("Copy it");
    assert!(words(page).contains(".cursor"));
    let copied: Json = serde_json::from_str(&window.around.copied.borrow()[0]).expect("JSON");
    let command = copied["mcpServers"]["theme-studio"]["command"].as_str();
    assert!(command.is_some_and(|command| command.ends_with("Glint.exe")));
    assert!(page.has("Copied"));
    window.has("Cursor", true);
    assert!(words(page).contains("Connected: Cursor"));
}
