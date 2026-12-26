//! Sending a plugin in to the marketplace. Glint looks at it as the marketplace does, puts it into one file, and opens the
//! form on GitHub that the file goes into. Where the file lies is on the clipboard then, for the window in which the browser
//! asks for it: GitHub takes nothing but pictures from the clipboard itself. Nothing leaves this PC before whoever made the
//! plugin sends that form off, and they need nothing for it but an account there.

use super::about::boxed;
use super::model::Market;
use super::rows::above_buttons;
use crate::clipboard::copy_text;
use crate::components::settings::widgets;
use crate::explorer::try_explorer;
use crate::kit::prelude::*;
use crate::plugins::making::{self, Changed, Fault, Making, making};
use crate::plugins::{Engine, engine, known};
use crate::{core_bridge, dialogs, i18n, t, theme};
use glint_core::plugins::Error;
use glint_model::format::plural_sentence;
use glint_model::paths::into_text;
use glint_model::plugins::check::{Looked, Step, Wrong};
use glint_model::plugins::market::send_address;
use glint_model::plugins::{MANIFEST, Plugin, Version};
use std::iter::from_fn;
use std::path::PathBuf;

/// How wide the dialog is.
const WIDTH: Pixels = px(560.);

/// How many rems of its height are beside the steps: its title, its buttons and the sentences above those.
const OTHER_REMS: f32 = 16.;

/// How many faults of a step are shown.
const MOST_FAULTS: usize = 10;

/// Looks at the plugin called `id`, and has the person send it in.
pub(super) fn open(market: Entity<Market>, id: String, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| Submit::new(market, id, cx));
    dialogs::show(window, cx, t!("Send it to the marketplace"), WIDTH, view);
}

/// The dialog.
struct Submit {
    market: Entity<Market>,
    making: Entity<Making>,
    engine: Entity<Engine>,
    id: String,
    /// The plugin as it was when it was looked at last, if its manifest could be read.
    plugin: Option<Plugin>,
    /// What was looked at so far.
    steps: Vec<Looked>,
    stage: Stage,
    /// Why it couldn't be looked at, or put into a file.
    trouble: Option<SharedString>,
    scrolled: ScrollHandle,
    _subscriptions: [Subscription; 2],
}

/// How far it is.
enum Stage {
    /// Glint looks at it.
    Looks { _hears: Task<()>, _ends: Task<()> },
    /// Glint has, or couldn't.
    Looked,
    /// It is put into a file.
    Packs { _packs: Task<()> },
    /// Its file is made, and the form is open.
    Goes {
        file: PathBuf,
        /// Whether its path is on the clipboard.
        is_copied: bool,
    },
}

impl Submit {
    fn new(market: Entity<Market>, id: String, cx: &mut Context<Self>) -> Self {
        let (making, engine) = (making(cx), engine(cx));
        let subscriptions = [
            cx.subscribe(&making, |this: &mut Self, _, Changed(id), cx| {
                if *id == this.id && matches!(this.stage, Stage::Looks { .. } | Stage::Looked) {
                    this.look(cx);
                }
            }),
            cx.observe(&engine, |this, engine, cx| {
                // What looks at it has come.
                let waits = matches!(this.stage, Stage::Looked) && this.steps.is_empty();
                if waits && !engine.read(cx).comes() {
                    this.look(cx);
                }
                cx.notify();
            }),
        ];
        let mut submit = Self {
            market,
            making,
            engine,
            id,
            plugin: None,
            steps: Vec::new(),
            stage: Stage::Looked,
            trouble: None,
            scrolled: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        submit.look(cx);
        submit
    }

    /// Looks at all that the marketplace looks at.
    fn look(&mut self, cx: &mut Context<Self>) {
        let backend = self.making.read(cx).backend().clone();
        let found = backend.found(self.id.clone());
        let (made, heard) = core_bridge::stream();
        let looking = backend.check(self.id.clone(), &Step::ALL, made);
        (self.steps, self.trouble) = (Vec::new(), None);
        let rest = heard.clone();
        self.stage = Stage::Looks {
            _hears: cx.spawn(async move |this, cx| {
                let plugin = found.await.and_then(|found| found.plugin.ok());
                let mut told = this.update(cx, |this, cx| {
                    this.plugin = plugin;
                    cx.notify();
                });
                while let (Ok(()), Ok(looked)) = (told, heard.recv().await) {
                    told = this.update(cx, |this, cx| {
                        this.steps.push(looked);
                        cx.notify();
                    });
                }
            }),
            _ends: cx.spawn(async move |this, cx| {
                let how = looking.await;
                this.update(cx, |this, cx| {
                    this.steps.extend(from_fn(|| rest.try_recv().ok()));
                    this.stage = Stage::Looked;
                    // The card of what is missing says that itself.
                    let trouble = how.err().filter(|error| !matches!(error, Error::NoEngine));
                    this.trouble = trouble.map(|error| error.to_string().into());
                    cx.notify();
                })
                .ok();
            }),
        };
        cx.notify();
    }

    fn version(&self) -> Option<Version> {
        self.plugin.as_ref()?.about.version
    }

    /// What is wrong with its version, when the marketplace has this one already or a later one.
    fn is_old(&self, cx: &App) -> Option<Wrong> {
        let there = self.market.read(cx).offer(&self.id)?.release.version;
        let version = self.version()?;
        (version <= there).then(|| Wrong {
            text: t!(
                "The marketplace has version {version} of it. Give this one a higher number.",
                version = there
            )
            .to_string(),
            file: Some(MANIFEST.to_owned()),
            line: None,
            column: None,
        })
    }

    /// Whether all of it was looked at, and nothing is wrong.
    fn is_fine(&self, cx: &App) -> bool {
        let has_all = matches!(self.stage, Stage::Looked) && self.trouble.is_none() && !self.steps.is_empty();
        has_all && self.steps.iter().all(|looked| looked.faults.is_empty()) && self.is_old(cx).is_none()
    }

    /// Puts the plugin into a file, and the path of that onto the clipboard, and opens the form that it goes into.
    fn pack(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if !self.is_fine(cx) {
            return;
        }
        let packing = self.making.read(cx).backend().pack(self.id.clone());
        let packs = cx.spawn(async move |this, cx| {
            let packed = packing.await;
            this.update(cx, |this, cx| {
                match packed {
                    Ok(file) => {
                        let is_copied = copy_text(cx, into_text(file.clone())).is_ok();
                        this.stage = Stage::Goes { file, is_copied };
                        this.open_form(cx);
                    }
                    Err(error) => {
                        this.stage = Stage::Looked;
                        this.trouble = Some(error.to_string().into());
                    }
                }
                cx.notify();
            })
            .ok();
        });
        self.stage = Stage::Packs { _packs: packs };
        cx.notify();
    }

    /// Opens the form in the browser. What is known of the plugin is filled in.
    fn open_form(&self, cx: &App) {
        if let Some(version) = self.version() {
            cx.open_url(&send_address(&self.id, version));
        }
    }

    /// Shows the plugin's file in its folder, from where it can be dragged into the form.
    fn show_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Stage::Goes { file, .. }, Some(explorer)) = (&self.stage, try_explorer(cx)) else {
            return;
        };
        let file = file.clone();
        window.close_all_dialogs(cx);
        explorer.update(cx, |explorer, cx| explorer.reveal_in_app(&file, cx).detach());
    }

    /// The things that are looked at, as far as that is.
    fn looks(&self, t: &theme::Tokens, cx: &App) -> AnyElement {
        let is_looking = matches!(self.stage, Stage::Looks { .. });
        let made = |step: Step| self.steps.iter().find(|looked| looked.step == step);
        let next = Step::ALL.into_iter().find(|step| made(*step).is_none());
        let old = self.is_old(cx);
        let rows = Step::ALL.into_iter().filter_map(|step| match made(step) {
            Some(looked) => {
                let old = old.iter().filter(|_| step == Step::Manifest);
                let faults: Vec<&Wrong> = looked.faults.iter().chain(old).collect();
                Some(self.made_step(looked, &faults, t))
            }
            // The others come after it, and some not at all.
            None => is_looking.then(|| step_to_come(step, Some(step) == next, t)),
        });
        let title = t!("What the marketplace checks");
        boxed("submit-steps", title, None, rows.collect(), t)
    }

    /// A step that was made, with what is wrong.
    fn made_step(&self, looked: &Looked, faults: &[&Wrong], t: &theme::Tokens) -> AnyElement {
        let title = title_of(looked.step);
        let (sign, color) = if faults.is_empty() {
            (IconName::CircleCheck, t.success)
        } else {
            (IconName::CircleX, t.destructive)
        };
        let count = faults.len();
        let says: Option<SharedString> = match looked.passed {
            _ if count > 0 => Some(plural_sentence(count, "{n} fault", "{n} faults", &[]).into()),
            Some(passed) => Some(plural_sentence(passed, "{n} test passed", "{n} tests passed", &[]).into()),
            None => None,
        };
        let shown = faults.iter().take(MOST_FAULTS).enumerate();
        let shown = shown.map(|(nth, wrong)| self.fault(looked.step, nth, wrong, t));
        let more = count.saturating_sub(MOST_FAULTS);
        let small = || div().text_size(theme::size::XS).text_color(t.muted_foreground);
        let more = (more > 0).then(|| {
            let words = plural_sentence(more, "And {n} more fault", "And {n} more faults", &[]);
            small().ps(5.5).child(words)
        });
        let head = align_row(2.5)
            .child(icon(sign).size_4().flex_none().text_color(color))
            .child(div().flex_1().min_w_0().child(title.clone()))
            .children(says.clone().map(|says| small().flex_none().child(says)));
        col()
            .id(widgets::id(&["submit-step", looked.step.id()]))
            .role(Role::ListItem)
            .aria_label(title)
            .aria_description(says.unwrap_or_else(|| t!("Nothing is wrong")))
            .test_support()
            .w_full()
            .gap(space(1.))
            .px(space(3.))
            .py(space(2.))
            .child(head)
            .children(shown)
            .children(more)
            .into_any_element()
    }

    /// Something that is `wrong`, the `nth` of its step. A press opens the file that it is in.
    fn fault(&self, step: Step, nth: usize, wrong: &Wrong, t: &theme::Tokens) -> impl IntoElement + use<> {
        let (over, ring) = (t.accent, t.ring);
        let (id, spot) = (self.id.clone(), wrong.spot());
        let words = isolate(Fault::from(wrong).why);
        div()
            .id(widgets::id(&["submit-fault", step.id(), &nth.to_string()]))
            .role(if spot.is_some() { Role::Button } else { Role::ListItem })
            .aria_label(words.clone())
            .test_support()
            .w_full()
            // Under the step's title, behind its sign.
            .ps(5.5)
            .pe(1.)
            .py(space(0.5))
            .rounded(theme::size::RADIUS)
            .border_1()
            .border_color(transparent_black())
            .text_size(theme::size::XS)
            .when_some(spot, |fault, spot| {
                fault
                    .tab_index(0)
                    .hover(move |style| style.bg(over))
                    .focus_visible(move |style| style.border_color(ring))
                    .cursor_pointer()
                    .on_click(move |_, window, cx| making::edit(&id, Some(spot.clone()), window, cx))
            })
            .child(words)
    }

    /// What there is to say under that, and to do.
    fn foot(&self, t: &theme::Tokens, cx: &Context<Self>) -> Div {
        let author = self.plugin.as_ref().and_then(|plugin| plugin.about.author.clone());
        let (is_fine, is_packed) = (self.is_fine(cx), matches!(self.stage, Stage::Packs { .. }));
        let words = (is_fine || is_packed).then(|| {
            let words = t!(
                "Glint puts the plugin into one file and opens a form on GitHub that it goes into. You need an account there, which is free. What you send is for everyone to see: the code, the page about it and the name “{author}”. Somebody looks at it before it's in the marketplace.",
                author = isolate(author.unwrap_or_default())
            );
            says("submit-tells", words, t.muted_foreground)
        });
        let open = Button::new("submit-go")
            .primary()
            .label(t!("Open the form"))
            .loading(is_packed)
            .disabled(!is_fine)
            .on_click(cx.listener(|this, _, window, cx| this.pack(window, cx)));
        col()
            .gap(space(4.))
            .children(words)
            .child(dialogs::last_line([dialogs::cancel_button("submit-cancel"), open]))
    }

    /// That, once the form is open.
    fn goes(is_copied: bool, t: &theme::Tokens, cx: &Context<Self>) -> Div {
        let words = if is_copied {
            t!(
                "The form is open in your browser. Press the box under “The file” there, then Ctrl+V and Enter in the window that it opens: the path of the plugin's file is on the clipboard. Then send the form off."
            )
        } else {
            t!(
                "The form is open in your browser. Drag the plugin's file into the box under “The file” there, and send the form off."
            )
        };
        let show = Button::new("submit-show")
            .ghost()
            .label(t!("Show the file"))
            .on_click(cx.listener(|this, _, window, cx| this.show_file(window, cx)));
        let again = Button::new("submit-again")
            .outline()
            .label(t!("Open the form again"))
            .on_click(cx.listener(|this, _, _, cx| this.open_form(cx)));
        let done = Button::new("submit-done")
            .primary()
            .label(t!("Done"))
            .on_click(|_, window, cx| window.close_dialog(cx));
        col()
            .gap(space(4.))
            .child(says("submit-goes", words, t.foreground))
            .child(dialogs::last_line(vec![show, again, done]))
    }

    /// What looks at plugins, while it isn't here.
    fn lacks(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if known(cx).read(cx).has_engine() {
            return None;
        }
        let engine = self.engine.read(cx);
        let button = (!engine.comes()).then(|| {
            Button::new("submit-engine")
                .outline()
                .label(t!("Download"))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.engine.update(cx, Engine::fetch);
                }))
        });
        Some(engine.card(button, cx).into_any_element())
    }
}

fn title_of(step: Step) -> SharedString {
    i18n::translate(step.title())
}

/// A `step` that comes, or is made now.
fn step_to_come(step: Step, is_made: bool, t: &theme::Tokens) -> AnyElement {
    let title = title_of(step);
    let sign = if is_made {
        Spinner::new().small().into_any_element()
    } else {
        let color = t.muted_foreground.opacity(0.5);
        icon(IconName::Circle).size_4().text_color(color).into_any_element()
    };
    align_row(2.5)
        .id(widgets::id(&["submit-step", step.id()]))
        .role(Role::ListItem)
        .aria_label(title.clone())
        .aria_description(if is_made { t!("Looking…") } else { t!("Not yet") })
        .test_support()
        .w_full()
        .px(space(3.))
        .py(space(2.))
        .child(div().flex_none().size_4().child(sign))
        .child(div().text_color(t.muted_foreground).child(title))
        .into_any_element()
}

/// A few sentences under the steps.
fn says(id: &'static str, words: SharedString, color: Hsla) -> impl IntoElement {
    div()
        .id(id)
        .role(Role::Status)
        .aria_label(words.clone())
        .test_support()
        .text_color(color)
        .child(words)
}

impl Render for Submit {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::tokens(cx).clone();
        let is_fine = self.is_fine(cx);
        dialogs::main_action(cx, is_fine, Self::pack);
        let lacks = self.lacks(cx);
        let looks = lacks.is_none().then(|| {
            let looks = self.looks(&t, cx);
            above_buttons(looks, OTHER_REMS, &self.scrolled, window)
        });
        let trouble = self.trouble.clone();
        let foot = match &self.stage {
            Stage::Goes { is_copied, .. } => Self::goes(*is_copied, &t, cx),
            _ => self.foot(&t, cx),
        };
        col()
            .id("submit")
            .role(Role::Group)
            .aria_label(t!("Send it to the marketplace"))
            .test_support()
            .gap(space(4.))
            .pt(space(1.5))
            .text_size(theme::size::SM)
            // The dialog layer is outside the workspace's tree, so the start-aligned text is set here too.
            .text_start()
            .children(lacks)
            .children(looks)
            .children(trouble.map(|why| widgets::refusal(&["submit-trouble"], why, &t)))
            .child(foot)
    }
}
