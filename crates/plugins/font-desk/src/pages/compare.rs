//! Many fonts side by side with one phrase, and the poster of one.

use super::gather::{self, Loaded, MOST_SHOWN};
use crate::font::facts::{Script, weight_name};
use crate::font::license::License;
use crate::font::sort::css_of;
use crate::font::{self, Font, draw};
use glint_plugin::fault::Done;
use glint_plugin::files::Item;
use glint_plugin::letters::trimmed;
use glint_plugin::page::{Block, Leaf, Stands, View, ui};
use glint_plugin::picture::Picture;
use glint_plugin::serve::Stay;
use glint_plugin::{does, format, say};
use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;

/// What is called to go back to where the fonts were opened.
pub type Back = Rc<dyn Fn()>;

/// The licenses that are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Licenses {
    Any,
    Open,
    Commercial,
}

impl fmt::Display for Licenses {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Any => "any",
            Self::Open => "open",
            Self::Commercial => "commercial",
        })
    }
}

/// The script that is shown, or any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Scripts(Option<Script>);

impl fmt::Display for Scripts {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.0 {
            Some(script) => f.write_str(&script.name().to_lowercase()),
            None => f.write_str("any"),
        }
    }
}

/// What the person has set.
struct Set {
    phrase: String,
    search: String,
    scripts: Scripts,
    licenses: Licenses,
    only_variable: bool,
    only_mono: bool,
    is_light: bool,
}

/// Fonts beside each other.
pub struct Wall {
    stay: Stay,
    fonts: Vec<Rc<Loaded>>,
    /// How many files couldn't be read.
    failed: usize,
    back: Option<Back>,
    set: RefCell<Set>,
}

/// Compares the fonts that the person chose, or those in a folder.
pub async fn fonts(call: Stay) -> Done<Option<View>> {
    let items = gather::items_in(&call, &call.items, MOST_SHOWN).await?;
    let items = gather::some(items, || say!("No readable font files were found here"))?;
    let (fonts, failed) = gather::loaded(&call, items).await?;
    let fonts = gather::some(fonts, || say!("None of these font files could be read"))?;
    let wall = Wall::new(&call, fonts, failed, None);
    Ok(ui::view(move || wall.page()))
}

impl Wall {
    /// These `fonts` beside each other, on the page of `stay`. So many others couldn't be read. Without a way `back` it has
    /// no button for that.
    #[must_use]
    pub fn new(stay: &Stay, fonts: Vec<Rc<Loaded>>, failed: usize, back: Option<Back>) -> Rc<Self> {
        Rc::new(Self {
            stay: stay.clone(),
            fonts,
            failed,
            back,
            set: RefCell::new(Set {
                phrase: "Quick brown fox 0123".into(),
                search: String::new(),
                scripts: Scripts(None),
                licenses: Licenses::Any,
                only_variable: false,
                only_mono: false,
                is_light: false,
            }),
        })
    }

    /// A page with nothing else on it.
    #[must_use]
    pub fn page(self: &Rc<Self>) -> Leaf {
        ui::page(say!("Compare {n} fonts", n = self.fonts.len()), self.blocks())
    }

    /// The fonts that the person wants to see.
    fn shown(&self) -> Vec<Rc<Loaded>> {
        let set = self.set.borrow();
        let search = trimmed(&set.search).to_lowercase();
        let is_meant = |loaded: &&Rc<Loaded>| {
            let facts = &loaded.font.facts;
            let about = format!(
                "{} {} {} {}",
                facts.family, facts.style, facts.foundry, loaded.item.name
            );
            (search.is_empty() || about.to_lowercase().contains(&search))
                && set.scripts.0.is_none_or(|script| facts.has(script))
                && match set.licenses {
                    Licenses::Any => true,
                    Licenses::Open => facts.license.is_open(),
                    Licenses::Commercial => facts.license == License::Commercial,
                }
                && (!set.only_variable || facts.is_variable())
                && (!set.only_mono || facts.is_mono)
        };
        self.fonts.iter().filter(is_meant).cloned().collect()
    }

    /// The fonts, and what of them is shown.
    #[must_use]
    pub fn blocks(self: &Rc<Self>) -> Vec<Block> {
        let shown = self.shown();
        let count = shown.len();
        let failed = (self.failed > 0).then(|| {
            let failed = say!("{n} files could not be read as fonts.", n = self.failed);
            ui::note_in(failed, "warn")
        });
        let back = self.back.as_ref().map(|back| {
            let back = Rc::clone(back);
            let goes = does!(
                [back] || {
                    back();
                    Ok(())
                }
            );
            ui::button(say!("Back"), goes).icon("arrow-left").keys("Escape")
        });
        let me = Rc::clone(self);
        let css = (count > 0).then(|| {
            let fonts = shown.clone();
            let copies = does!([me, fonts] || { me.copies(&fonts).await });
            ui::button(say!("Copy CSS for {n} fonts", n = count), copies)
                .icon("copy")
                .main()
        });
        let mut blocks = self.fields();
        blocks.extend([
            failed.into(),
            if shown.is_empty() {
                ui::note_in(say!("No fonts match these filters."), "info")
            } else {
                self.tiles(shown)
            },
            back.into(),
            css.into(),
        ]);
        blocks
    }

    /// What the person can set.
    fn fields(self: &Rc<Self>) -> Vec<Block> {
        let (set, me) = (self.set.borrow(), Rc::clone(self));
        let phrase = ui::input(say!("Preview phrase"), &set.phrase)
            .id("compare-phrase")
            .more(
                "placeholder",
                say!("Type a headline, logo, or code snippet to test across every font…"),
            )
            .on_text(does!([me] |phrase: String| {
                me.set.borrow_mut().phrase = phrase;
                Ok(())
            }));
        let search = ui::input(say!("Filter by name"), &set.search)
            .id("compare-search")
            .more("placeholder", say!("Inter, Mono, Bold…"))
            .on_text(does!([me] |search: String| {
                me.set.borrow_mut().search = search;
                Ok(())
            }));
        let scripts = [
            (Scripts(None), say!("Any script")),
            (Scripts(Some(Script::Latin)), say!("Latin")),
            (Scripts(Some(Script::Arabic)), say!("Arabic")),
            (Scripts(Some(Script::Cyrillic)), say!("Cyrillic")),
            (Scripts(Some(Script::Greek)), say!("Greek")),
            (Scripts(Some(Script::Hebrew)), say!("Hebrew")),
            (Scripts(Some(Script::Cjk)), "CJK".into()),
        ];
        let scripts = ui::choices(say!("Script"), &set.scripts, scripts)
            .id("compare-script")
            .on_change(does!([me] |scripts: Scripts| {
                me.set.borrow_mut().scripts = scripts;
                Ok(())
            }));
        let licenses = [
            (Licenses::Any, say!("Any license")),
            (Licenses::Open, say!("Free / Open")),
            (Licenses::Commercial, say!("Commercial")),
        ];
        let licenses = ui::choices(say!("License"), &set.licenses, licenses)
            .id("compare-license")
            .on_change(does!([me] |licenses: Licenses| {
                me.set.borrow_mut().licenses = licenses;
                Ok(())
            }));
        let variable = ui::switch(say!("Variable only"), set.only_variable)
            .id("compare-var")
            .on_switch(does!([me] |is_on: bool| {
                me.set.borrow_mut().only_variable = is_on;
                Ok(())
            }));
        let mono = ui::switch(say!("Monospace only"), set.only_mono)
            .id("compare-mono")
            .on_switch(does!([me] |is_on: bool| {
                me.set.borrow_mut().only_mono = is_on;
                Ok(())
            }));
        let paper = ui::switch(say!("Light paper"), set.is_light)
            .id("compare-light")
            .on_switch(does!([me] |is_on: bool| {
                me.set.borrow_mut().is_light = is_on;
                Ok(())
            }));
        vec![
            phrase.into(),
            ui::columns(vec![vec![search.into()], vec![scripts.into()], vec![licenses.into()]]),
            ui::columns(vec![vec![variable.into()], vec![mono.into()], vec![paper.into()]]),
        ]
    }

    /// A tile for each of the fonts that are shown.
    fn tiles(self: &Rc<Self>, shown: Vec<Rc<Loaded>>) -> Block {
        let (set, me) = (self.set.borrow(), Rc::clone(self));
        ui::tiles(shown)
            .id("compare-tiles")
            .size("large")
            .more("ratio", 16.0 / 9.0)
            .stands(|one| Some(Stands::of(&one.item)))
            .picture(|one| Picture::of_bytes(draw::tile(&one.font, &set.phrase, !set.is_light).into_bytes()))
            .title(|one| format!("{} — {}", one.font.facts.family, one.font.facts.style))
            .detail(|one| {
                let facts = &one.font.facts;
                format::facts([
                    format!("{} {}", facts.weight, weight_name(facts.weight)),
                    facts.format.name(),
                    facts.license.name(),
                    format::size(one.item.size),
                ])
            })
            .entry(
                say!("Copy @font-face"),
                Some("code"),
                |_| true,
                does!([me] |one: Rc<Loaded>| { me.copies(&[one]).await }),
            )
            .entry(
                say!("Save specimen poster (PNG)"),
                Some("image"),
                |_| true,
                does!([me] |one: Rc<Loaded>| { me.saves(&one, true).await }),
            )
            .entry(
                say!("Save specimen poster (SVG)"),
                Some("file-code"),
                |_| true,
                does!([me] |one: Rc<Loaded>| { me.saves(&one, false).await }),
            )
            .into()
    }

    /// Copies the CSS of these fonts.
    async fn copies(&self, fonts: &[Rc<Loaded>]) -> Done {
        let css = css_of(fonts.iter().map(|one| (&one.item, &one.font.facts)), "./");
        self.stay.copy(&css).await?;
        self.stay.notify(&say!("Copied @font-face CSS"));
        Ok(())
    }

    /// Saves the poster of a font with the phrase beside it.
    async fn saves(&self, one: &Loaded, as_png: bool) -> Done {
        let drawn = {
            let set = self.set.borrow();
            draw::poster(&one.font, &set.phrase, !set.is_light)
        };
        save(&self.stay, &one.item, drawn, as_png).await
    }
}

/// Saves the poster that is `drawn` beside the font in `item`, and shows where it is.
async fn save(stay: &Stay, item: &Item, drawn: String, as_png: bool) -> Done {
    let (data, kind) = if as_png {
        let picture = Picture::of_bytes(drawn.into_bytes());
        (picture.encode("png", 85.0).await?, "png")
    } else {
        (drawn.into_bytes(), "svg")
    };
    let place = item.beside(&format!("{} specimen.{kind}", item.stem()))?;
    let written = place.write(&data, false).await?;
    stay.notify(&say!("Saved {name}", name = &written.name));
    stay.reveal(&written.path).await
}

/// The poster of one font, before it is saved.
struct Poster {
    call: Stay,
    item: Item,
    font: Font,
    headline: RefCell<String>,
    is_light: RefCell<bool>,
    is_png: RefCell<bool>,
}

/// Makes the poster of the font that the person chose.
pub async fn poster(call: Stay) -> Done<Option<View>> {
    let item = call.item()?;
    let font = font::open(&item, 0).await?;
    let poster = Rc::new(Poster {
        headline: RefCell::new(font.facts.family.clone()),
        is_light: RefCell::new(false),
        is_png: RefCell::new(true),
        call,
        item,
        font,
    });
    Ok(ui::view(move || poster.page()))
}

impl Poster {
    fn drawn(&self) -> String {
        draw::poster(&self.font, &self.headline.borrow(), !*self.is_light.borrow())
    }

    fn page(self: &Rc<Self>) -> Leaf {
        let (facts, me) = (&self.font.facts, Rc::clone(self));
        let headline = ui::input(say!("Headline"), &*self.headline.borrow())
            .id("poster-headline")
            .on_text(does!([me] |headline: String| {
                *me.headline.borrow_mut() = headline;
                Ok(())
            }));
        let formats = vec![
            ("png".to_owned(), "PNG (1200 × 860)".to_owned()),
            ("svg".to_owned(), say!("SVG (vector)")),
        ];
        let format = if *self.is_png.borrow() { "png" } else { "svg" };
        let format = ui::choice(say!("Output format"), format, formats)
            .id("poster-fmt")
            .on_text(does!([me] |format: String| {
                *me.is_png.borrow_mut() = format == "png";
                Ok(())
            }));
        let paper = ui::switch(say!("Light paper"), *self.is_light.borrow())
            .id("poster-light")
            .on_switch(does!([me] |is_on: bool| {
                *me.is_light.borrow_mut() = is_on;
                Ok(())
            }));
        let saves = does!(
            [me] || {
                let as_png = *me.is_png.borrow();
                save(&me.call, &me.item, me.drawn(), as_png).await?;
                me.call.close();
                Ok(())
            }
        );
        ui::page(
            say!("Specimen poster — {name}", name = &facts.family),
            vec![
                ui::picture(Picture::of_bytes(self.drawn().into_bytes()), &facts.full_name).into(),
                headline.into(),
                ui::columns(vec![vec![format.into()], vec![paper.into()]]),
                ui::button(say!("Save poster"), saves).main().icon("save").into(),
            ],
        )
    }
}
