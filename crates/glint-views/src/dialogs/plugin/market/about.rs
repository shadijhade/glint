//! The page about a plugin, which takes the place of the list: what it is for and what it looks like, and beside that what
//! it adds and what it may do.

use super::ask;
use super::icons::{Icons, Of, icon_of};
use super::large;
use super::model::{self, Changed, Coming, Known, Market, Work};
use super::rows::{By, bar, name_of, ticked, trouble};
use super::workshop::Workshop;
use crate::components::menus::plugins::{icon_named, icon_of as sign_of};
use crate::components::plugin_pages::{Way, ways};
use crate::components::settings::widgets::{self, bad};
use crate::dialogs::plugin::rights;
use crate::explorer::try_explorer;
use crate::kit::prelude::*;
use crate::kit::{page_scroll, spoken};
use crate::plugins::draw::warning;
use crate::plugins::making::{is_made, set_made};
use crate::plugins::page::picture::{Draws, Shown, Tallest};
use crate::plugins::page::text::{Text, follow};
use crate::{i18n, t, theme};
use glint_core::plugins::{Found, Given, Kind};
use glint_model::custom::{Kinds, Scope};
use glint_model::format::{Dated, dated, format_date, format_day_shared, format_size, now_ms, plural_sentence};
use glint_model::location::Location;
use glint_model::markdown::without_title;
use glint_model::paths::base_name;
use glint_model::plugins::market::{Hosted, Origin, Standing};
use glint_model::plugins::picture::{Picture as Recipe, Source};
use glint_model::plugins::{Added, Plugin, PluginCommand};
use gpui_kit::KeyDownEvent;
use std::rc::Rc;
use std::slice;

/// How wide what the plugin adds and may do is, in rems.
const BESIDE: f32 = 18.;

/// How wide the window has to be for that to stand beside the rest, in rems.
const WIDE: f32 = 58.;

/// What the marketplace has to say about a plugin, and to show of it.
type Pages = (Option<Hosted>, Vec<Hosted>);

/// The page.
pub(super) struct About {
    market: Entity<Market>,
    icons: Entity<Icons>,
    /// The plugin's.
    id: String,
    /// Whether it is shown as a plugin on this PC, and not as one that is offered.
    is_here: bool,
    /// What was fetched, or is.
    pages: Option<Pages>,
    /// What its maker wrote about it.
    text: Option<Entity<Text>>,
    /// Fetches that.
    reading: Task<()>,
    /// Its pictures, as far as they have come.
    pictures: Vec<Entity<Shown>>,
    /// Which of them is in sight.
    at: usize,
    /// Fetches them, until the last has come.
    showing: Option<Task<()>>,
    /// What the person gave the plugin while it ran, when it is on this PC.
    given: Given,
    /// Reads that.
    looking: Task<()>,
    /// What there is for whoever makes it.
    workshop: Option<Entity<Workshop>>,
    /// The keyboard's, which scrolls the page.
    pub(super) focus: FocusHandle,
    scroll: ScrollHandle,
    _subscriptions: [Subscription; 2],
}

impl About {
    pub(super) fn new(
        market: Entity<Market>,
        icons: Entity<Icons>,
        id: String,
        is_here: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscriptions = [
            cx.observe(&market, |_, _, cx| cx.notify()),
            cx.subscribe(&market, |this: &mut Self, _, _: &Changed, cx| this.fetch(cx)),
        ];
        let mut about = Self {
            market,
            icons,
            id,
            is_here,
            pages: None,
            text: None,
            reading: Task::ready(()),
            pictures: Vec::new(),
            at: 0,
            showing: None,
            given: Given::default(),
            looking: Task::ready(()),
            workshop: None,
            focus: cx.focus_handle().tab_stop(true),
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        about.fetch(cx);
        about.look_at_given(cx);
        about
    }

    /// Whether it is about the plugin called `id` on this PC.
    pub(super) fn is_of(&self, id: &str) -> bool {
        self.is_here && self.id == id
    }

    /// Whether the plugin is gone from where it was opened: from this PC, or from the marketplace.
    pub(super) fn is_gone(&self, cx: &App) -> bool {
        let known = self.market.read(cx).known(&self.id, self.is_here);
        if self.is_here {
            known.found.is_none()
        } else {
            known.offer.is_none()
        }
    }

    /// Fetches what its maker wrote about it and its pictures, unless they are those that were fetched already.
    fn fetch(&mut self, cx: &mut Context<Self>) {
        let market = self.market.read(cx);
        let backend = market.backend().clone();
        let known = market.known(&self.id, self.is_here);
        let of_offer = |offer: &glint_model::plugins::market::Offer| (offer.page.clone(), offer.pictures.clone());
        let pages = known.offer.map(of_offer).unwrap_or_default();
        if self.pages.as_ref() == Some(&pages) {
            return;
        }
        self.pages = Some(pages.clone());
        let (page, pictures) = pages;
        let (id, name, is_found) = (self.id.clone(), known.name(), known.found.is_some());
        let own = backend.clone();
        self.reading = cx.spawn(async move |this, cx| {
            let listed = match page {
                Some(page) => own.file(page).await.ok(),
                None => None,
            };
            // Without a connection, what is in its folder says as much.
            let text = match listed.and_then(|bytes| String::from_utf8(bytes).ok()) {
                None if is_found => own.page(id).await,
                text => text,
            };
            this.update(cx, |this, cx| {
                let text = text.as_deref().map(without_title);
                let text = text.filter(|text| !text.trim().is_empty());
                this.text = text.map(|text| cx.new(|cx| Text::new(text, cx)));
                cx.notify();
            })
            .ok();
        });
        self.pictures.clear();
        self.at = 0;
        let count = pictures.len();
        // All of them are asked for at once, and come into sight in their order.
        let files: Vec<_> = pictures.into_iter().map(|picture| backend.file(picture)).collect();
        let draws: Draws = Rc::new(move |picture, frame| backend.draw(picture, frame));
        let tallest: Tallest = Rc::new(|window| window.viewport_size().height * 0.5);
        self.showing = Some(cx.spawn(async move |this, cx| {
            for (n, file) in files.into_iter().enumerate() {
                let Ok(bytes) = file.await else {
                    continue;
                };
                let alt = t!("{name}, picture {n} of {count}", name = name, n = n + 1, count = count);
                let picture = Recipe {
                    from: Source::File(bytes.into()),
                    steps: Vec::new(),
                };
                let is_shown = this.update(cx, |this, cx| {
                    let (draws, tallest) = (draws.clone(), tallest.clone());
                    this.pictures
                        .push(cx.new(|cx| Shown::new(picture, alt, draws, tallest, cx)));
                    cx.notify();
                });
                if is_shown.is_err() {
                    return;
                }
            }
            this.update(cx, |this, cx| {
                this.showing = None;
                cx.notify();
            })
            .ok();
        }));
    }

    /// Reads what the person gave the plugin.
    fn look_at_given(&mut self, cx: &mut Context<Self>) {
        let market = self.market.read(cx);
        if market.known(&self.id, self.is_here).found.is_none() {
            return;
        }
        let reading = market.backend().given(self.id.clone());
        self.looking = cx.spawn(async move |this, cx| {
            let given = reading.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.given = given;
                cx.notify();
            })
            .ok();
        });
    }

    /// The plugin doesn't have `one` of this `kind` any more.
    fn take_back(&mut self, kind: Kind, one: String, window: &mut Window, cx: &mut Context<Self>) {
        let taking = self.market.read(cx).backend().take_back(self.id.clone(), kind, one);
        cx.spawn_in(window, async move |this, cx| {
            let taken = taking.await;
            this.update_in(cx, |this, window, cx| {
                if let Err(error) = taken {
                    bad(window, cx, t!("Couldn't take it back"), error.to_string());
                }
                this.look_at_given(cx);
            })
            .ok();
        })
        .detach();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let is_moved = match event.keystroke.key.as_str() {
            _ if event.keystroke.modifiers.modified() => false,
            "down" => self.scroll_by(px(48.)),
            "up" => self.scroll_by(px(-48.)),
            "home" => self.scroll_by(px(-1.0e6)),
            "end" => self.scroll_by(px(1.0e6)),
            _ => Page::of(&event.keystroke).is_some_and(|page| page_scroll(&self.scroll, page)),
        };
        if is_moved {
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Scrolls down by `dy`. Whether there was so much to scroll.
    fn scroll_by(&self, dy: Pixels) -> bool {
        let (before, most) = (self.scroll.offset(), self.scroll.max_offset().y);
        let y = (before.y - dy).max(-most).min(px(0.));
        self.scroll.set_offset(point(before.x, y));
        y != before.y
    }

    /// Opens the plugin's folder in a tab, for a look at its files.
    fn open_folder(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let making = self.market.read(cx).backend().folder();
        let id = self.id.clone();
        cx.spawn_in(window, async move |this, cx| {
            let made = making.await;
            this.update_in(cx, |_, window, cx| match made {
                Ok(folder) => {
                    window.close_dialog(cx);
                    if let Some(explorer) = try_explorer(cx) {
                        let folder = Location::from_path(folder.join(id));
                        explorer.update(cx, |explorer, cx| explorer.new_tab(Some(folder), cx));
                    }
                }
                Err(error) => bad(window, cx, t!("Couldn't open the folder"), error.to_string()),
            })
            .ok();
        })
        .detach();
    }

    /// The icon, what the plugin is called, who made it, and what can be done with it.
    fn head(&self, icon: Div, known: &Known, t: &theme::Tokens, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (name, facts) = (known.name(), self.facts(known, cx));
        let by = By::maker_of(known);
        let said = [by.map(By::words), Some(facts.clone())];
        let said: Vec<SharedString> = said.into_iter().flatten().collect();
        // A name that is as wide as all of it has the line to itself.
        let title = align_row(2.5)
            .flex_wrap()
            .gap_y(space(0.5))
            .min_w_0()
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(rems(1.375))
                    .line_height(rems(1.75))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(name.clone()),
            )
            .children(by.map(|by| by.badge(t)));
        row_start()
            .gap(space(5.))
            .child(icon)
            .child(
                col()
                    .id("market-about-head")
                    .role(Role::Heading)
                    .aria_label(spoken(name.clone()))
                    .aria_description(spoken(said.join("\n")))
                    .test_support()
                    .flex_1()
                    .min_w_0()
                    .gap(space(1.))
                    .child(title)
                    .child(div().text_color(t.muted_foreground).child(facts)),
            )
            .child(self.control(&name, known, t, cx))
    }

    /// Who made the plugin, which version it is and since when, how often it was installed, its license, and that it is
    /// in English for who has Glint in another language.
    fn facts(&self, known: &Known, cx: &App) -> SharedString {
        let Some(plugin) = known.plugin() else {
            return SharedString::default();
        };
        let about = &plugin.about;
        let mut facts: Vec<String> = Vec::new();
        facts.extend(about.author.as_ref().map(|author| {
            let author = isolate(author.clone());
            t!("By {author}", author = author).to_string()
        }));
        facts.extend(
            about
                .version
                .map(|version| t!("Version {version}", version = version).to_string()),
        );
        if let Some(offer) = known.offer {
            facts.push(released(offer.release.date));
            let count = self.market.read(cx).list().map(|list| list.counts.of(&offer.id));
            let count = usize::try_from(count.unwrap_or_default()).unwrap_or_default();
            if count > 0 {
                facts.push(plural_sentence(count, "{n} download", "{n} downloads", &[]));
            }
        }
        facts.extend(about.license.clone());
        if known.offer.is_some() && !plugin.is_translated() {
            facts.push(t!("In English").to_string());
        }
        i18n::join(&facts, i18n::Separator::Dot).into()
    }

    /// What can be done with the plugin called `name`, or what is.
    fn control(&self, name: &str, known: &Known, t: &theme::Tokens, cx: &Context<Self>) -> AnyElement {
        match self.market.read(cx).work(&self.id) {
            Some(Work::Installing(coming)) => return Self::coming(name, coming, t, cx).into_any_element(),
            Some(Work::Removing) => {
                let words = div().text_color(t.muted_foreground).child(t!("Removing"));
                return align_row(2.)
                    .child(Spinner::new().small())
                    .child(words)
                    .into_any_element();
            }
            None => {}
        }
        let get = |label: SharedString| {
            Button::new("market-about-get")
                .primary()
                .icon(IconName::Download)
                .label(label)
                .on_click(cx.listener(|this, _, window, cx| ask::get(&this.market, &this.id, window, cx)))
                .into_any_element()
        };
        match (known.standing, known.offer) {
            (Standing::Absent, Some(_)) => get(t!("Install")),
            (Standing::Outdated, Some(offer)) => get(t!("Update to {version}", version = offer.release.version)),
            (Standing::Own, Some(_)) => ticked(t!("Your own"), t).into_any_element(),
            (Standing::Installed, _) if let Some(way) = self.way(cx) => Button::new("market-about-open")
                .primary()
                .icon(way.icon)
                .label(t!("Open"))
                .on_click(cx.listener(move |_, _, window, cx| {
                    window.close_dialog(cx);
                    if let Some(explorer) = try_explorer(cx) {
                        explorer.update(cx, |explorer, cx| explorer.new_tab(Some(way.to()), cx));
                    }
                }))
                .into_any_element(),
            (Standing::Installed, Some(_)) if !self.is_here => ticked(t!("Installed"), t).into_any_element(),
            _ => div().into_any_element(),
        }
    }

    /// The way to the first page that the plugin adds, if it is on this PC and adds any.
    fn way(&self, cx: &App) -> Option<Way> {
        let explorer = try_explorer(cx)?;
        let mut plugins = explorer.read(cx).plugins().iter();
        let plugin = plugins.find(|plugin| plugin.id == self.id)?;
        ways(slice::from_ref(plugin)).into_iter().next()
    }

    /// How far the plugin called `name` has come, and the way to stop it.
    fn coming(name: &str, coming: &Coming, t: &theme::Tokens, cx: &Context<Self>) -> impl IntoElement + use<> {
        let words = match coming.part() {
            Some(_) => {
                let (done, total) = coming.bytes();
                t!(
                    "{done} of {total}",
                    done = format_size(done),
                    total = format_size(total)
                )
            }
            None => t!("Unpacking"),
        };
        let stop = Button::new("market-about-stop")
            .ghost()
            .small()
            .label(t!("Stop"))
            .on_click(cx.listener(|this, _, _, cx| this.market.read(cx).stop(&this.id)));
        let words = div()
            .flex_1()
            .min_w_0()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(words);
        col()
            .flex_none()
            .w(rems(12.))
            .gap(space(1.))
            .child(align_row(2.).child(words).child(stop))
            .child(bar("about", name, coming, cx))
    }

    /// Has the part for whoever makes it be there while the person does.
    fn has_workshop(&mut self, cx: &mut Context<Self>) {
        let is_wanted = self.is_here && is_made(&self.id, cx);
        if is_wanted == self.workshop.is_some() {
            return;
        }
        self.workshop = is_wanted.then(|| {
            let (market, id) = (self.market.clone(), self.id.clone());
            cx.new(|cx| Workshop::new(market, id, cx))
        });
    }

    /// What it is for, what it looks like, what is new and what its maker wrote.
    fn told(&self, known: &Known, t: &theme::Tokens, cx: &Context<Self>) -> Div {
        let purpose = known.plugin().and_then(Plugin::purpose);
        let purpose = purpose.map(|purpose| div().text_size(theme::size::SM).child(isolate(purpose.to_owned())));
        let told = col()
            .min_w_0()
            .gap(space(5.))
            .children(purpose)
            .children(self.workshop.clone())
            .children(self.pictured(t, cx));
        let news = known.offer.and_then(|offer| {
            let news = offer.release.news.clone()?;
            let title = t!("What's new in {version}", version = offer.release.version);
            let words = isolate(news);
            let news = col()
                .id("market-news")
                .role(Role::Group)
                .aria_label(spoken(title.clone()))
                .aria_description(spoken(words.clone()))
                .test_support()
                .gap(space(1.5))
                .child(heading(title))
                .child(div().child(words));
            Some(news)
        });
        told.children(news).children(self.text.clone())
    }

    /// The picture in sight, and the way to the others.
    fn pictured(&self, t: &theme::Tokens, cx: &Context<Self>) -> Option<impl IntoElement + use<>> {
        let Some(picture) = self.pictures.get(self.at) else {
            // Room for the first while it comes.
            let has_any = self.pages.as_ref().is_some_and(|(_, pictures)| !pictures.is_empty());
            let is_coming = has_any && self.showing.is_some();
            return is_coming.then(|| col().h(space(48.)).w_full().rounded(theme::size::RADIUS_LG).bg(t.muted));
        };
        let turn = cx.listener(|this, to: &usize, _, cx| {
            this.at = *to;
            cx.notify();
        });
        let ids = ["market-picture-before", "market-picture-next"];
        let pager = large::pager(ids, self.at, self.pictures.len(), turn, t);
        let ring = t.ring;
        let open = cx.listener(|this, _: &ClickEvent, window, cx| {
            large::open(this.pictures.clone(), this.at, window, cx);
        });
        let can_be_seen = picture.read(cx).can_be_seen(cx);
        let alt = spoken(picture.read(cx).alt().clone());
        let picture = div()
            .id("market-picture")
            .w_full()
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(transparent_black())
            .when(can_be_seen, |picture| {
                picture
                    .role(Role::Button)
                    .aria_label(t!("Show the picture larger"))
                    .aria_description(alt)
                    .tab_index(0)
                    .focus_visible(move |style| style.border_color(ring))
                    .cursor_pointer()
                    .on_click(open)
            })
            .test_support()
            .child(picture.clone());
        Some(col().w_full().gap(space(2.)).child(picture).children(pager))
    }

    /// The plugin on this PC: whether it is in use, and what is wrong with it.
    fn on_this_pc(&self, found: &Found, t: &theme::Tokens, cx: &Context<Self>) -> AnyElement {
        let name = found.plugin.as_ref().map_or(found.id.as_str(), Plugin::title);
        let name = isolate(name.to_owned());
        let mut rows = Vec::new();
        if let Some(trouble) = trouble(found) {
            let refusal = widgets::refusal(&["market-trouble", &found.id], trouble, t);
            rows.push(div().px(space(4.)).py(space(3.)).child(refusal).into_any_element());
        } else {
            let id = self.id.clone();
            let switch = widgets::toggler(cx, move |this: &mut Self, on, window, cx| {
                this.market.update(cx, |market, cx| market.switch(&id, on, window, cx));
            });
            let has_commands = found.plugin.as_ref().is_ok_and(|plugin| !plugin.commands.is_empty());
            let hint = has_commands.then(|| t!("Its commands are in the right-click menus and the command palette"));
            let row = widgets::switch_row("market-use", t!("Use it"), hint, found.is_on, false, switch, t);
            rows.push(row.into_any_element());
        }
        if found.origin == Origin::Folder {
            let id = self.id.clone();
            let making = move |on, _: &mut Window, cx: &mut App| set_made(&id, on, cx);
            let hint = t!("Glint takes each change as soon as a file is saved, and says what is wrong with it");
            let is_on = is_made(&self.id, cx);
            let row = widgets::switch_row(
                "market-made",
                t!("I'm working on it"),
                Some(hint),
                is_on,
                false,
                making,
                t,
            );
            rows.push(row.into_any_element());
        }
        let is_busy = self.market.read(cx).work(&self.id).is_some();
        let id = self.id.clone();
        let folder = widgets::quiet_button("market-open", t!("Open its folder"))
            .icon(IconName::FolderOpen)
            .on_click(cx.listener(Self::open_folder));
        let remove = widgets::quiet_button("market-remove", t!("Remove"))
            .danger()
            .disabled(is_busy)
            .on_click(cx.listener(move |this, _, window, cx| {
                model::ask_to_remove(&this.market, id.clone(), name.clone(), window, cx);
            }));
        let buttons = row_start()
            .flex_wrap()
            .gap(space(2.))
            .px(space(2.5))
            .py(space(2.))
            .child(folder)
            .child(remove);
        rows.push(buttons.into_any_element());
        let version = match found.origin {
            Origin::Market(version) => Some(t!("Version {version}", version = version)),
            Origin::Folder => None,
        };
        boxed("market-here", t!("On this PC"), version, rows, t)
    }

    /// What the person gave it while it ran, each with the way to take it back.
    fn given(&self, t: &theme::Tokens, cx: &Context<Self>) -> Option<AnyElement> {
        let row = |(number, (kind, one)): (usize, (Kind, &str))| {
            let (sign, name, of) = match kind {
                Kind::Folder | Kind::File => {
                    let sign = if kind == Kind::Folder {
                        IconName::Folder
                    } else {
                        IconName::File
                    };
                    (sign, base_name(one), isolate(one.to_owned()))
                }
                Kind::Server => (IconName::Server, one, t!("A server that it may reach")),
                Kind::Password => (IconName::KeyRound, one, t!("A password that it keeps")),
            };
            let name = isolate(name.to_owned());
            let label = t!("Take back “{name}”", name = name.clone());
            let one = one.to_owned();
            let press = cx.listener(move |this, _: &ClickEvent, window, cx| {
                this.take_back(kind, one.clone(), window, cx);
            });
            let button = widgets::icon_button(&format!("market-take-{number}"), IconName::X, label).on_click(press);
            line(("market-given", number), sign, name, of, Some(button), t)
        };
        let rows: Vec<AnyElement> = self.given.each().enumerate().map(row).collect();
        (!rows.is_empty()).then(|| boxed("market-given", t!("You gave it"), None, rows, t))
    }

    /// Where its code can be read, and where to say that something is wrong with it.
    fn links(known: &Known, cx: &Context<Self>) -> Option<Div> {
        let offer = known.offer?;
        let link = |id: &'static str, sign: IconName, label: SharedString, address: String| {
            Button::new(id)
                .ghost()
                .small()
                .icon(sign)
                .label(label)
                .on_click(cx.listener(move |_, _, window, cx| follow(&address, window, cx)))
        };
        let source = offer.source.clone();
        let source = source.map(|source| link("market-source", IconName::Code, t!("Its source code"), source));
        let report = link("market-report", IconName::Flag, t!("Report it"), offer.report_address());
        Some(col().align_start().gap(space(0.5)).children(source).child(report))
    }

    /// What it adds, what it may do, and what is on this PC.
    fn beside(&self, known: &Known, t: &theme::Tokens, cx: &Context<Self>) -> Div {
        let here = known.found.map(|found| self.on_this_pc(found, t, cx));
        let plugin = known.plugin();
        let adds = plugin.map(|plugin| {
            let each = plugin.adds().enumerate();
            let mut rows: Vec<AnyElement> = each.map(|(number, one)| adds(plugin, number, one, t)).collect();
            if plugin.adds_nothing() {
                let nothing = t!("It adds nothing that this version of Glint knows.");
                rows.push(widgets::note(nothing, t).into_any_element());
            }
            boxed("market-adds", t!("It adds"), None, rows, t)
        });
        let may = plugin.map(|plugin| {
            let may = plugin.may.iter().enumerate();
            let mut rows: Vec<AnyElement> = may
                .map(|entry| rights::permission(plugin, entry, false, t).into_any_element())
                .collect();
            let lines = plugin.commands.iter().filter(|command| command.call.is_none());
            rows.extend(lines.map(|line| {
                let name = plugin.say(&line.command.label);
                rights::command(line, name, t).into_any_element()
            }));
            rows.push(widgets::note(rights::trust(plugin, known.offer.is_some()), t).into_any_element());
            boxed("market-may", t!("It may"), None, rows, t)
        });
        col()
            .gap(space(5.))
            .children(here)
            .children(self.given(t, cx))
            .children(adds)
            .children(may)
            .children(Self::links(known, cx))
    }
}

/// When a release came out: on which day, and today when.
fn released(ms: i64) -> String {
    let (now, language) = (now_ms(), i18n::language());
    match dated(ms, now) {
        Some(Dated::Today(_)) => format_date(ms, Some(now), language),
        _ => format_day_shared(ms, now, language).to_string(),
    }
}

/// The title of a part of the page.
pub(super) fn heading(title: SharedString) -> Div {
    div()
        .text_size(theme::size::SM)
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
}

/// `rows` in a box with a title over it, and `more` at the title's end.
pub(super) fn boxed(
    id: &'static str,
    title: SharedString,
    more: Option<SharedString>,
    rows: Vec<AnyElement>,
    t: &theme::Tokens,
) -> AnyElement {
    let more = more.map(|more| {
        div()
            .flex_none()
            .text_size(theme::size::XS)
            .text_color(t.muted_foreground)
            .child(more)
    });
    col()
        .id(id)
        .role(Role::Group)
        .aria_label(title.clone())
        .test_support()
        .w_full()
        .gap(space(2.))
        .child(row_start().child(heading(title).flex_1().min_w_0()).children(more))
        .child(widgets::card(rows, t))
        .into_any_element()
}

/// What is `added` at `number`: what it is called, and where it is or what it is for.
fn adds(plugin: &Plugin, number: usize, added: Added<'_>, t: &theme::Tokens) -> AnyElement {
    let name = name_of(plugin, added);
    let (sign, of) = match added {
        Added::Command(command) => (sign_of(command), is_for(command)),
        Added::Preview(preview) => (
            IconName::Eye,
            t!("Shows {types} files", types = types_of(&preview.types)),
        ),
        Added::Thumbnails(thumbnails) => {
            let types = types_of(&thumbnails.types);
            (IconName::Images, t!("For {types}", types = types))
        }
        Added::Column(_) => (IconName::Columns3, t!("A column of the file list")),
        Added::Marks => (IconName::Tag, t!("In the file list")),
        Added::Search(search) => {
            let of = match &search.keyword {
                Some(keyword) => t!("In the command palette, after “{keyword}”", keyword = keyword),
                None => t!("In the command palette"),
            };
            (IconName::Search, of)
        }
        Added::Place(place) => {
            let sign = place.icon.as_deref().and_then(icon_named);
            (sign.unwrap_or(IconName::Blocks), t!("A page of its own"))
        }
    };
    line(("market-adds", number), sign, name, of, None, t)
}

/// A line of a box: its `sign`, what it is called, what there is to say `of` it, and a `button`.
pub(super) fn line(
    id: (&'static str, usize),
    sign: IconName,
    name: SharedString,
    of: SharedString,
    button: Option<Button>,
    t: &theme::Tokens,
) -> AnyElement {
    align_row(3.)
        .id(id)
        .role(Role::ListItem)
        .aria_label(spoken(name.clone()))
        .aria_description(spoken(of.clone()))
        .test_support()
        .w_full()
        .items_start()
        .px(space(3.))
        .py(space(2.))
        .child(
            div()
                .flex_none()
                .pt(space(0.5))
                .child(icon(sign).size_4().text_color(t.muted_foreground)),
        )
        .child(
            col().flex_1().min_w_0().child(name).child(
                div()
                    .text_size(theme::size::XS)
                    .text_color(t.muted_foreground)
                    .child(of),
            ),
        )
        .children(button)
        .into_any_element()
}

/// These extensions as they are said of files.
fn types_of(types: &[String]) -> String {
    let types: Vec<String> = types.iter().map(|ext| ext.to_uppercase()).collect();
    i18n::join(&types, i18n::Separator::Comma)
}

/// What `command` is for: these types of files, or whatever its menus are of.
fn is_for(command: &PluginCommand) -> SharedString {
    let types = types_of(&command.types);
    match (command.command.scope, command.command.kinds) {
        (_, Kinds::Any) if !types.is_empty() => t!("For {types} and folders", types = types),
        _ if !types.is_empty() => t!("For {types}", types = types),
        (Scope::Folders, _) => t!("For the folder that is open"),
        (_, Kinds::Files) => t!("For files"),
        (_, Kinds::Folders) => t!("For folders"),
        (_, Kinds::Any) => t!("For files and folders"),
    }
}

impl Render for About {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        self.has_workshop(cx);
        let of = {
            let known = self.market.read(cx).known(&self.id, self.is_here);
            Of::plugin(known.offer, known.found)
        };
        let icon = icon_of(&self.icons, of, rems(5.), window, cx);
        let is_wide = window.viewport_size().width >= theme::rem_size(cx) * WIDE;
        let this = &*self;
        let known = this.market.read(cx).known(&this.id, this.is_here);
        let is_in_the_way = known.standing == Standing::Own && !this.is_here;
        let in_the_way = is_in_the_way.then(|| {
            let words = t!(
                "There is a folder called “{name}” among your plugins already, so this one can't be installed.",
                name = isolate(this.id.clone())
            );
            warning("market-in-the-way", words, &t)
        });
        let told = this.told(&known, &t, cx);
        let beside = this.beside(&known, &t, cx);
        let both = if is_wide {
            let beside = beside.flex_none().w(rems(BESIDE));
            row_start()
                .items_start()
                .gap(space(8.))
                .child(told.flex_1())
                .child(beside)
        } else {
            col().gap(space(6.)).child(told.w_full()).child(beside.w_full())
        };
        let page = col()
            .id("market-about")
            .role(Role::Group)
            .aria_label(spoken(known.name()))
            .test_support()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .gap(space(6.))
            .px(space(9.))
            .pt(space(4.))
            .pb(space(9.))
            .child(this.head(icon, &known, &t, cx))
            .children(in_the_way)
            .child(both);
        // The scrollbar is around the page: it would scroll away with it.
        div()
            .relative()
            .w_full()
            .flex_1()
            .min_h_0()
            .child(page)
            .vertical_scrollbar(&self.scroll)
    }
}
