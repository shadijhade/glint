//! "Resize and convert…": how large, in what shape and how the pictures become, with a look at one of them before and after.

use super::batch::{Outcome, make_each, reason_of};
use super::kept::Recipes;
use super::names::{About, fault_in, named, names_field};
use super::settings::{Set, first_only, format_fields, look_fields, picture_field, shape_fields, size_fields};
use crate::making::Size;
use crate::making::make::{Made, make};
use crate::making::recipe::Recipe;
use glint_plugin::fault::Done;
use glint_plugin::files::{Item, size_of};
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Block, Cell, Leaf, View, ui};
use glint_plugin::serve::Stay;
use glint_plugin::{does, format, js, say};
use std::cell::RefCell;
use std::rc::Rc;

/// What the recipe makes of the picture that is looked at, or why nothing comes of it. It is neither before that is known.
#[derive(Debug, Clone, Default)]
enum Look {
    #[default]
    Coming,
    Made(Rc<Made>),
    Trouble(String),
}

struct State {
    recipe: Recipe,
    recipes: Recipes,
    /// The name of the kept settings that are in use, as long as nothing in them is changed.
    in_use: String,
    /// The name for the settings that the person is about to keep.
    new_name: Option<String>,
    /// The picture that is looked at.
    looked: Item,
    look: Rc<RefCell<Look>>,
    outcome: Rc<RefCell<Outcome>>,
}

struct Resize {
    stay: Stay,
    state: RefCell<State>,
}

/// Opens it for the chosen pictures.
pub async fn resize(stay: Stay) -> Done<Option<View>> {
    let recipes = Recipes::read().await?;
    let state = State {
        recipe: recipes.last.clone(),
        recipes,
        in_use: String::new(),
        new_name: None,
        looked: stay.item()?,
        look: Rc::default(),
        outcome: Rc::default(),
    };
    let this = Rc::new(Resize {
        stay,
        state: RefCell::new(state),
    });
    let shown = Rc::clone(&this);
    let view: View = Rc::new(move || shown.page());
    this.stay.show(Rc::clone(&view))?;
    this.look().await?;
    Ok(Some(view))
}

impl State {
    /// Has another recipe from now on, by which nothing is made yet.
    fn follow(&mut self, recipe: Recipe, in_use: String) {
        (self.recipe, self.in_use, self.outcome) = (recipe, in_use, Rc::default());
    }
}

impl Resize {
    /// Follows the recipe for the picture that is looked at.
    async fn look(&self) -> Done {
        // When the person changes something before this is there, another one takes its place, and nobody sees it any more.
        let coming = Rc::new(RefCell::new(Look::Coming));
        let (looked, recipe) = {
            let mut state = self.state.borrow_mut();
            state.look = Rc::clone(&coming);
            (state.looked.clone(), state.recipe.clone())
        };
        let look = match make(&looked, &recipe).await {
            Ok(made) => Look::Made(Rc::new(made)),
            Err(fault) => Look::Trouble(reason_of(fault)?),
        };
        *coming.borrow_mut() = look;
        Ok(())
    }

    async fn set(&self, change: Box<dyn FnOnce(&mut Recipe)>) -> Done {
        {
            let mut state = self.state.borrow_mut();
            let mut recipe = state.recipe.clone();
            change(&mut recipe);
            state.follow(recipe, String::new());
        }
        self.look().await
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (state, items) = (self.state.borrow(), &self.stay.items);
        let this = self;
        let own = Rc::clone(self);
        let set: Set = Rc::new(move |change| {
            let this = Rc::clone(&own);
            Box::pin(async move { this.set(change).await })
        });
        let names = names_field(
            &state.recipe.names,
            does!([this] | names: String | {
                let mut state = this.state.borrow_mut();
                let (recipe, in_use) = (Recipe { names, ..state.recipe.clone() }, state.in_use.clone());
                state.follow(recipe, in_use);
                Ok(())
            }),
        );
        let recipe = &state.recipe;
        ui::page(
            say!("Resize and convert {n} pictures", n = items.len()),
            vec![
                state.outcome.borrow().shown(),
                ui::columns(vec![
                    vec![self.looked_at(&state), format_fields(recipe, items, &set), names.into()],
                    vec![
                        self.kept_field(&state),
                        size_fields(recipe, &set),
                        shape_fields(recipe, &set),
                        look_fields(recipe, &set),
                    ],
                ]),
                match &state.new_name {
                    Some(name) => self.keeping_fields(name),
                    None => self.main_buttons(&state),
                },
            ],
        )
    }

    /// The picture that is looked at, before and after.
    fn looked_at(self: &Rc<Self>, state: &State) -> Block {
        let (this, looked) = (self, &state.looked);
        let field = picture_field(
            &self.stay.items,
            looked,
            does!([this] | item: Item | {
                this.state.borrow_mut().looked = item;
                this.look().await
            }),
        );
        let look = match &*state.look.borrow() {
            Look::Coming => ui::progress(&looked.name),
            Look::Trouble(why) => ui::note_in(why, "bad"),
            Look::Made(made) => Block::Many(vec![
                first_only(looked, made.pages),
                ui::compare(made.followed.before.clone(), made.seen(), &looked.name),
                self.facts_of(state, made),
            ]),
        };
        Block::Many(vec![field, look])
    }

    fn facts_of(&self, state: &State, made: &Made) -> Block {
        let (items, looked, size) = (&self.stay.items, &state.looked, made.followed.size);
        let place = items.iter().position(|item| item.path == looked.path).unwrap_or(0);
        let about = About {
            name: looked.stem(),
            number: place + 1,
            of: items.len(),
            size,
        };
        let name = format!("{}.{}", named(&state.recipe.names, about), made.format.kind);
        ui::facts(vec![
            (say!("Before"), pixels_and_bytes(made.was, looked.size)),
            (say!("After"), pixels_and_bytes(size, size_of(&made.bytes))),
            (say!("New file"), name.into()),
        ])
    }

    /// The settings with a name, to have them again.
    fn kept_field(self: &Rc<Self>, state: &State) -> Block {
        let (this, in_use) = (self, &state.in_use);
        let mut choices = vec![(String::new(), say!("As they are now"))];
        choices.extend(state.recipes.names().map(|name| (name.to_owned(), name.to_owned())));
        if choices.len() == 1 {
            return Block::Nothing;
        }
        let field = ui::choice(say!("Settings"), in_use, choices).on_text(does!([this] | name: String | {
            {
                let mut state = this.state.borrow_mut();
                let recipe = state.recipes.of(&name).unwrap_or(&state.recipe).clone();
                state.follow(recipe, name);
            }
            this.look().await
        }));
        let forget = (!in_use.is_empty()).then(|| {
            ui::button(
                say!("Forget “{name}”", name = in_use),
                does!(
                    [this] || {
                        let recipes = {
                            let mut state = this.state.borrow_mut();
                            let name = std::mem::take(&mut state.in_use);
                            state.recipes.forget(&name);
                            state.recipes.clone()
                        };
                        recipes.keep().await
                    }
                ),
            )
        });
        Block::Many(vec![field.into(), forget.into()])
    }

    fn main_buttons(self: &Rc<Self>, state: &State) -> Block {
        let this = self;
        let left = state.outcome.borrow().left_of(&self.stay.items);
        let make = ui::button(
            say!("Make {n} pictures", n = left),
            does!([this] || { this.make_all().await }),
        );
        let keep = ui::button(
            say!("Keep these settings…"),
            does!(
                [this] || {
                    this.state.borrow_mut().new_name = Some(String::new());
                    Ok(())
                }
            ),
        );
        Block::Many(vec![
            make.main().off(fault_in(&state.recipe.names).is_some()).into(),
            keep.into(),
        ])
    }

    /// What asks for the name of settings that are to be kept.
    fn keeping_fields(self: &Rc<Self>, new_name: &str) -> Block {
        let this = self;
        let field = ui::input(say!("Keep these settings as"), new_name)
            .more("placeholder", say!("For the web"))
            .on_text(does!([this] | name: String | {
                this.state.borrow_mut().new_name = Some(name);
                Ok(())
            }));
        let keep = ui::button(
            say!("Keep"),
            does!(
                [this] || {
                    let recipes = {
                        let mut state = this.state.borrow_mut();
                        let name = state.new_name.take().unwrap_or_default();
                        let (name, recipe) = (trimmed(&name).to_owned(), state.recipe.clone());
                        state.recipes.set(&name, recipe);
                        state.in_use = name;
                        state.recipes.clone()
                    };
                    recipes.keep().await
                }
            ),
        );
        let back = ui::button(
            say!("Back"),
            does!(
                [this] || {
                    this.state.borrow_mut().new_name = None;
                    Ok(())
                }
            ),
        );
        Block::Many(vec![
            field.into(),
            keep.main().off(trimmed(new_name).is_empty()).into(),
            back.icon("arrow-left").keys("Escape").into(),
        ])
    }

    async fn make_all(&self) -> Done {
        let (recipe, recipes, outcome) = {
            let mut state = self.state.borrow_mut();
            state.recipes.last = state.recipe.clone();
            (state.recipe.clone(), state.recipes.clone(), Rc::clone(&state.outcome))
        };
        recipes.keep().await?;
        let of = self.stay.items.len();
        make_each(&self.stay, &self.stay.items, &outcome, |item, number| {
            let recipe = &recipe;
            async move {
                let made = make(&item, recipe).await?;
                let about = About {
                    name: item.stem(),
                    number: number + 1,
                    of,
                    size: made.followed.size,
                };
                let name = format!("{}.{}", named(&recipe.names, about), made.format.kind);
                item.beside(&name)?.write(&made.bytes, false).await?;
                Ok(())
            }
        })
        .await?;
        outcome.borrow().close_when_all_are_made(&self.stay);
        Ok(())
    }
}

/// How many pixels something has: "1920 × 1080".
#[must_use]
pub fn pixels_of(size: Size) -> String {
    format!("{} × {}", js::text(size.width), js::text(size.height))
}

fn pixels_and_bytes(size: Size, bytes: f64) -> Cell {
    say!("{pixels}, {size}", pixels = pixels_of(size), size = format::size(bytes)).into()
}
