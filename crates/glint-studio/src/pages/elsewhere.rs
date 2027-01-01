//! The colors of the look for other programs: what one looks like in them, and the file that it wants.

use super::put::put;
use super::said::{Said, Shown};
use super::studio::{Side, Studio};
use crate::does;
use crate::making::screens::screen_of;
use crate::making::take::{FORMS, Form, forms};
use crate::sdk::page::{Block, ui};
use crate::sdk::picture::Picture;
use crate::sdk::serve::Stay;
use crate::sdk::words::say;
use crate::t;
use std::cell::Cell;
use std::rc::Rc;

/// Where each program has its file, by what the forms are called.
fn place_of(form: &str) -> String {
    match form {
        "terminal" => t!("Open the settings as a file, and paste it among the “schemes”"),
        "vscode" => t!("Put it into the “themes” folder of an extension of your own"),
        "css" => t!("Link it from your page, and write var(--window) for a color"),
        "base16" => t!("Hundreds of programs have a builder that reads it"),
        "alacritty" => t!("Name it under “import” in alacritty.toml"),
        "ghostty" => t!("Put it into “~/.config/ghostty/themes”, and name it as “theme” in the settings"),
        "kitty" => t!("Put it into “~/.config/kitty/themes”, and choose it with “kitten themes”"),
        "wezterm" => t!("Put it into the “colors” folder beside your settings, and name it as “color_scheme”"),
        "gimp" => t!("Put it into the “palettes” folder of the program"),
        "obsidian" => {
            t!("Put it into the “.obsidian/snippets” folder of your notes, and turn it on under Appearance")
        }
        _ => t!("Open it with a plugin that reads design tokens"),
    }
}

/// The page.
struct Elsewhere {
    given: Stay,
    said: Rc<Said>,
    form: Cell<&'static Form>,
}

/// The page for the look that `said` speaks of.
#[must_use]
pub fn elsewhere(studio: &Studio, said: &Rc<Said>) -> Rc<dyn Side> {
    let [first, ..] = &FORMS;
    Rc::new(Elsewhere {
        given: studio.given().clone(),
        said: Rc::clone(said),
        form: Cell::new(first),
    })
}

impl Side for Elsewhere {
    fn blocks(self: Rc<Self>) -> Vec<Block> {
        let (me, form) = (&self, self.form.get());
        let Shown { is_dark, seen, other } = self.said.shown();
        let text = (form.write)(&self.said.theme(), &seen, is_dark, Some(&other));
        let screen = screen_of(form.id, &text, &seen).ok();
        let screen = screen.map(|screen| ui::picture(Picture::of_bytes(screen.into_bytes()), say(form.label)));
        let programs = forms().into_iter().map(|form| (form.id.to_owned(), say(form.label)));
        let saves = does!(
            [me, text] || {
                let after = format!(" {}", me.form.get().file);
                put(&me.given, &me.said.words().name, &after, async {
                    Ok(text.into_bytes())
                })
                .await
            }
        );
        vec![
            screen.into(),
            ui::choice(t!("Program"), form.id, programs.collect())
                .on_text(does!([me] |id: String| {
                    if let Some(form) = forms().into_iter().find(|form| form.id == id) {
                        me.form.set(form);
                    }
                    Ok(())
                }))
                .into(),
            ui::button(t!("Save the file"), saves).main().icon("file-down").into(),
            ui::button(t!("Copy it"), does!([me, text] || { me.given.copy(&text).await }))
                .icon("copy")
                .into(),
            ui::text(place_of(form.id)),
        ]
    }
}

#[cfg(test)]
mod tests {
    use crate::making::theme::{Theme, plain, with_colors};
    use crate::pages::begun::begun;
    use crate::pages::studio::Tab;
    use crate::sdk::test::{File, Look, Page, Window};
    use serde_json::{Value as Json, json};

    fn tide() -> Theme {
        let colors = [("accent", "#1f5f8a"), ("sheet", "#fdfeff")];
        let colors = colors.map(|(key, color)| (key, Some(color.to_owned())));
        with_colors(&plain(""), false, colors)
    }

    /// The tab to save and share on, with a theme that is called "Low Tide". The person picks `folder` when they are
    /// asked.
    fn finishing(folder: Option<&str>) -> (Window, Page) {
        let (window, page) = begun(Look::of(tide()), Some(Tab::Finish));
        window.around.files.borrow_mut().add(r"C:\Out", File::folder());
        window.around.picks.borrow_mut().push_back(folder.map(str::to_owned));
        page.fill("Name", "Low Tide");
        (window, page)
    }

    #[test]
    fn another_program_gets_the_colors_as_a_file_of_its_own_where_the_person_says() {
        let (window, page) = finishing(Some(r"C:\Out"));
        page.press("For other programs");
        page.fill("Program", "vscode");
        page.press("Save the file");
        let text = window.around.files.borrow().text(r"C:\Out\Low Tide color-theme.json");
        let theme: Json = serde_json::from_str(&text).unwrap();
        assert_eq!(theme["name"], "Low Tide");
        assert_eq!(theme["colors"]["editor.background"], "#fdfeff");
        page.press("Copy it");
        let copied: Json = serde_json::from_str(&window.around.copied.borrow()[0]).unwrap();
        assert_eq!(copied, theme);
    }

    #[test]
    fn nothing_is_written_where_the_person_picks_no_folder() {
        let (window, page) = finishing(None);
        let paths = || window.around.files.borrow().paths();
        let before = paths();
        page.press("For other programs");
        page.press("Save the file");
        assert_eq!(paths(), before);
        assert_eq!(page.notices(), [""; 0]);
    }

    #[test]
    fn a_poster_is_saved_in_the_shape_that_is_seen() {
        let (window, page) = finishing(Some(r"C:\Out"));
        page.press("A poster of it");
        page.fill("Orientation", "tall");
        page.press("Save it as a drawing");
        let svg = window.around.files.borrow().text(r"C:\Out\Low Tide.svg");
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains(r#"width="1080" height="1350""#));
    }

    #[test]
    fn a_text_is_worn_as_soon_as_it_is_a_theme_and_until_then_it_says_what_is_wrong() {
        let (window, page) = begun(Look::of(tide()), Some(Tab::Finish));
        let field = "The text of the theme";
        page.press("As a text");
        let held = page.held(field);
        page.fill(field, "{}");
        assert_eq!(window.at("/style/light/accent"), "#1f5f8a");
        assert!(!page.field(field)["wrong"].is_null());
        let text = held.as_str().unwrap().replace("#1f5f8a", "#8a5a1f");
        page.fill(field, json!(text));
        assert_eq!(window.at("/style/light/accent"), "#8a5a1f");
        page.press("Undo");
        assert_eq!(window.at("/style/light/accent"), "#1f5f8a");
    }
}
